//! Read one Google Calendar iCal feed. No event bodies are cached or sent to speech.
use crate::{
    commands, fish, model,
    routines::{Block, Item},
    settings,
};
use anyhow::{Context, Result, bail, ensure};
use chrono::{DateTime, Duration, Local, NaiveDate, NaiveDateTime, TimeZone};
use ical::{IcalParser, property::Property};
use rrule::{RRule, RRuleSet, Tz, Unvalidated};
use std::{collections::HashSet, fs, io::Read};
use zeroize::Zeroizing;
const FILE: &str = "calendar.dat";
const INVALID: &str = "Use o endereço secreto iCal do Google Agenda.";
const UNREADABLE: &str = "Não consegui interpretar a agenda. Confira o endereço iCal.";
const LIMIT: u64 = 12 * 1024 * 1024;
type Moment = DateTime<Tz>;

pub fn connected() -> bool {
    settings::home().join(FILE).is_file()
}
pub fn remove() -> Result<()> {
    let path = settings::home().join(FILE);
    if path.exists() {
        fs::remove_file(path).map_err(|_| anyhow::anyhow!("Não consegui desconectar a agenda."))?;
    }
    Ok(())
}
fn validate(secret: &str) -> Result<()> {
    ensure!(
        secret.len() < 4096 && !secret.chars().any(|c| c.is_whitespace() || c.is_control()),
        INVALID
    );
    let url = url::Url::parse(secret).map_err(|_| anyhow::anyhow!(INVALID))?;
    ensure!(
        url.scheme() == "https"
            && url.host_str() == Some("calendar.google.com")
            && url.username().is_empty()
            && url.password().is_none()
            && url.port().is_none()
            && url.query().is_none()
            && url.fragment().is_none(),
        INVALID
    );
    let parts: Vec<_> = url.path().split('/').collect();
    ensure!(
        matches!(parts.as_slice(),["","calendar","ical",id,key,"basic.ics"]
        if !id.is_empty()&&key.strip_prefix("private-").is_some_and(|value|value.len()>=16&&value.bytes().all(|c|c.is_ascii_alphanumeric()||c==b'-'||c==b'_'))),
        INVALID
    );
    Ok(())
}
fn download(secret: &str) -> Result<Vec<Item>> {
    validate(secret)?;
    let request = model::https()?
        .redirects(0)
        .timeout(std::time::Duration::from_secs(10))
        .build();
    let response = request
        .get(secret)
        .set("Accept", "text/calendar")
        .call()
        .map_err(|_| {
            anyhow::anyhow!("Google Agenda indisponível. Confira a conexão e o endereço secreto.")
        })?;
    ensure!(
        response.status() == 200,
        "O Google recusou a conexão. Confira o endereço secreto."
    );
    let mut bytes = Zeroizing::new(Vec::new());
    response
        .into_reader()
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| anyhow::anyhow!("Leitura da agenda interrompida."))?;
    ensure!(
        bytes.len() as u64 <= LIMIT,
        "Agenda acima do limite de 12 MB."
    );
    parse(&bytes, Local::now().with_timezone(&Tz::LOCAL)).map_err(|_| anyhow::anyhow!(UNREADABLE))
}
pub fn today() -> Result<Vec<Item>> {
    let path = settings::home().join(FILE);
    ensure!(connected(), "Conecte o Google Agenda em Rotinas.");
    let secret = fs::read(path)
        .ok()
        .and_then(|b| fish::dpapi(&b, false).ok())
        .context("Reconecte a agenda neste usuário do Windows.")?;
    download(std::str::from_utf8(&secret).map_err(|_| anyhow::anyhow!(INVALID))?)
}
pub fn connect(secret: &str) -> Result<usize> {
    let secret = secret.trim();
    let cards = download(secret)?;
    let data = fish::dpapi(secret.as_bytes(), true)
        .map_err(|_| anyhow::anyhow!("O Windows não conseguiu proteger a agenda."))?;
    let dir = settings::home();
    fs::create_dir_all(&dir)?;
    settings::atomic(&dir.join(FILE), &data)
        .map_err(|_| anyhow::anyhow!("Não consegui salvar a conexão."))?;
    Ok(count(&cards))
}
pub fn count(cards: &[Item]) -> usize {
    cards
        .iter()
        .filter(|c| c.stamp != "Sem compromissos")
        .count()
}
fn prop<'a>(list: &'a [Property], key: &str) -> Option<&'a Property> {
    list.iter().find(|p| p.name.eq_ignore_ascii_case(key))
}
fn text<'a>(list: &'a [Property], key: &str) -> &'a str {
    prop(list, key)
        .and_then(|p| p.value.as_deref())
        .unwrap_or_default()
}
fn time_at(raw: &str, p: &Property, zone: Tz) -> Result<Moment> {
    let tz = if raw.ends_with('Z') {
        Tz::UTC
    } else if let Some(name) = p
        .params
        .iter()
        .flatten()
        .find(|(k, _)| k == "TZID")
        .and_then(|(_, v)| v.first())
    {
        Tz::Tz(
            name.trim_matches('"')
                .parse()
                .map_err(|_| anyhow::anyhow!(UNREADABLE))?,
        )
    } else {
        zone
    };
    let date = if raw.len() == 8 {
        NaiveDate::parse_from_str(raw, "%Y%m%d")?
            .and_hms_opt(0, 0, 0)
            .context(UNREADABLE)?
    } else {
        NaiveDateTime::parse_from_str(raw.trim_end_matches('Z'), "%Y%m%dT%H%M%S")?
    };
    tz.from_local_datetime(&date).earliest().context(UNREADABLE)
}
fn at(p: &Property, zone: Tz) -> Result<Moment> {
    time_at(p.value.as_deref().context(UNREADABLE)?, p, zone)
}
fn private(props: &[Property]) -> bool {
    matches!(
        text(props, "CLASS").to_uppercase().as_str(),
        "PRIVATE" | "CONFIDENTIAL"
    )
}
fn summary(props: &[Property], hidden: bool) -> String {
    if hidden {
        return "Compromisso privado".into();
    }
    let raw = text(props, "SUMMARY")
        .replace("\\n", " ")
        .replace("\\N", " ")
        .replace("\\,", ",")
        .replace("\\;", ";")
        .replace("\\\\", "\\");
    let title = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty()
        || title.contains("://")
        || title.contains("meet.google.com")
        || commands::speakable(&title, false).is_none()
    {
        "Compromisso".into()
    } else {
        title.chars().take(125).collect()
    }
}
struct Event {
    start: Moment,
    end: Moment,
    all_day: bool,
    title: String,
}
fn parse(bytes: &[u8], now: Moment) -> Result<Vec<Item>> {
    let zone = now.timezone();
    let day = now.date_naive();
    let midnight = |d: NaiveDate| {
        zone.from_local_datetime(&d.and_hms_opt(0, 0, 0)?)
            .earliest()
    };
    let from = midnight(day).context(UNREADABLE)?;
    let until = midnight(day.succ_opt().context(UNREADABLE)?).context(UNREADABLE)?;
    let mut parser = IcalParser::new(bytes);
    let cal = parser.next().context(UNREADABLE)??;
    ensure!(
        parser.next().is_none() && text(&cal.properties, "VERSION") == "2.0",
        UNREADABLE
    );
    let mut overrides = HashSet::new();
    let mut restricted = HashSet::new();
    for event in &cal.events {
        let props = &event.properties;
        let uid = text(props, "UID");
        if let Some(key) = prop(props, "RECURRENCE-ID") {
            overrides.insert((uid, at(key, zone)?.timestamp()));
        } else if private(props) {
            restricted.insert(uid);
        }
    }
    let mut list = Vec::new();
    let mut seen = HashSet::new();
    for event in &cal.events {
        let props = &event.properties;
        if text(props, "STATUS").eq_ignore_ascii_case("CANCELLED") {
            continue;
        }
        let uid = text(props, "UID");
        ensure!(!uid.is_empty(), UNREADABLE);
        let p = prop(props, "DTSTART").context(UNREADABLE)?;
        let start = at(p, zone)?;
        if start >= until {
            continue;
        }
        let all_day = text(props, "DTSTART").len() == 8;
        let end = if let Some(q) = prop(props, "DTEND") {
            at(q, zone)?
        } else if let Some(q) = prop(props, "DURATION") {
            start
                .checked_add_signed(duration(q.value.as_deref().context(UNREADABLE)?)?)
                .context(UNREADABLE)?
        } else if all_day {
            start + Duration::days(1)
        } else {
            start
        };
        let span = end - start;
        ensure!(span >= Duration::zero(), UNREADABLE);
        let mut dates = vec![start];
        if prop(props, "RRULE").is_some() || prop(props, "RDATE").is_some() {
            let mut rules = RRuleSet::new(start).rdate(start);
            for r in props {
                if r.name == "RRULE" {
                    let rule = r
                        .value
                        .as_deref()
                        .context(UNREADABLE)?
                        .parse::<RRule<Unvalidated>>()?;
                    rules = rules.rrule(rule.validate(start)?);
                } else if r.name == "EXDATE" || r.name == "RDATE" {
                    for t in r.value.as_deref().context(UNREADABLE)?.split(',') {
                        let d = time_at(t, r, start.timezone())?;
                        rules = if r.name == "EXDATE" {
                            rules.exdate(d)
                        } else {
                            rules.rdate(d)
                        };
                    }
                }
            }
            let instances = rules
                .after(from.checked_sub_signed(span).context(UNREADABLE)?)
                .before(until)
                .all(2048);
            ensure!(!instances.limited, UNREADABLE);
            dates = instances.dates;
        }
        for d in dates {
            let key = (uid, d.timestamp());
            if prop(props, "RECURRENCE-ID").is_none() && overrides.contains(&key) {
                continue;
            }
            let start = d.with_timezone(&zone);
            let end = start.checked_add_signed(span).context(UNREADABLE)?;
            if start >= until || start < now && end <= now || !seen.insert(key) {
                continue;
            }
            let title = summary(props, private(props) || restricted.contains(uid));
            list.push(Event {
                start,
                end,
                all_day,
                title,
            });
        }
    }
    ensure!(list.len() <= 512, UNREADABLE);
    Ok(as_cards(list, now))
}

fn duration(value: &str) -> Result<Duration> {
    let mut s = value.strip_prefix('P').context(UNREADABLE)?;
    let mut seconds = 0i64;
    while !s.is_empty() {
        if let Some(t) = s.strip_prefix('T') {
            s = t;
            continue;
        }
        let offset = s.find(|c: char| !c.is_ascii_digit()).context(UNREADABLE)?;
        let number = s[..offset].parse::<u32>()?;
        let factor = match s.as_bytes()[offset] {
            b'W' => 604800,
            b'D' => 86400,
            b'H' => 3600,
            b'M' => 60,
            b'S' => 1,
            _ => bail!(UNREADABLE),
        };
        seconds += i64::from(number) * factor;
        ensure!(seconds < 316_224_000, UNREADABLE);
        s = &s[offset + 1..];
    }
    Ok(Duration::seconds(seconds))
}
fn as_cards(mut list: Vec<Event>, now: Moment) -> Vec<Item> {
    if list.is_empty() {
        return vec![Item {
            block: Block::Agenda,
            value: "Agenda livre".into(),
            detail: "Nenhum compromisso restante hoje.".into(),
            stamp: "Sem compromissos".into(),
            speech: "Você não tem mais compromissos hoje.".into(),
            link: None,
            failed: false,
        }];
    }
    list.sort_by_key(|e| (e.all_day, e.start < now, e.start));
    list.iter()
        .enumerate()
        .map(|(i, e)| {
            let conflict = !e.all_day
                && list
                    .iter()
                    .enumerate()
                    .any(|(j, b)| i != j && !b.all_day && b.start < e.end && e.start < b.end);
            let when = if e.all_day {
                "Dia inteiro".into()
            } else if e.start < now {
                format!("Até {}", e.end.format("%H:%M"))
            } else if e.end == e.start {
                format!("{}", e.start.format("%H:%M"))
            } else {
                format!("{} – {}", e.start.format("%H:%M"), e.end.format("%H:%M"))
            };
            let status = if conflict {
                "Horários sobrepostos"
            } else if e.all_day {
                "Dia inteiro"
            } else if e.start < now {
                "Em andamento"
            } else if i == 0 {
                "Próximo compromisso"
            } else {
                "Hoje"
            };
            let intro = if e.all_day {
                "Durante o dia".into()
            } else if e.start < now {
                format!("Em andamento até {}", e.end.format("%H:%M"))
            } else {
                format!("Às {}", e.start.format("%H:%M"))
            };
            let alert = if conflict {
                " Há sobreposição de horários."
            } else {
                ""
            };
            let lead = if i == 0 { "Na sua agenda. " } else { "" };
            Item {
                block: Block::Agenda,
                value: when,
                detail: e.title.clone(),
                stamp: format!("{status} · {} de {}", i + 1, list.len()),
                speech: format!("{lead}{intro}, {}.{alert}", e.title),
                link: None,
                failed: false,
            }
        })
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    fn now() -> Moment {
        Tz::America__Sao_Paulo
            .with_ymd_and_hms(2026, 4, 6, 8, 0, 0)
            .unwrap()
    }
    fn events(items: &[&str]) -> Vec<Item> {
        let mut calendar = "BEGIN:VCALENDAR\nVERSION:2.0\n".to_owned();
        for item in items {
            calendar.push_str(&format!("BEGIN:VEVENT\n{item}\nEND:VEVENT\n"));
        }
        calendar.push_str("END:VCALENDAR\n");
        parse(calendar.as_bytes(), now()).unwrap()
    }
    #[test]
    fn allow_only_google_private_ical() {
        let ok = "https://calendar.google.com/calendar/ical/test%40example.org/private-0000000000000000/basic.ics";
        assert!(validate(ok).is_ok());
        for bad in [
            ok.replace("https", "http"),
            ok.replace(".com/", ".com.invalid/"),
            ok.replace("private-0000000000000000", "public"),
            format!("{ok}?query"),
            ok.replace("calendar.google", "other@calendar.google"),
        ] {
            assert!(validate(&bad).is_err());
        }
    }
    #[test]
    fn time_zones_conflicts_privacy_and_all_day() {
        let v = events(&[
            "UID:1\nDTSTART;VALUE=DATE:20260406\nSUMMARY:Aniversário",
            "UID:2\nDTSTART:20260406T130000Z\nDTEND:20260406T140000Z\nSUMMARY:Planejamento\nDESCRIPTION:Detalhes sigilosos",
            "UID:3\nDTSTART;TZID=America/Sao_Paulo:20260406T103000\nDURATION:PT30M\nSUMMARY:Sigiloso\nCLASS:PRIVATE",
            "UID:4\nDTSTART:20260406T100000Z\nDURATION:PT90M\nSUMMARY:Em curso",
            "UID:5\nDTSTART:20260406T090000Z\nSUMMARY:Passado",
            "UID:6\nDTSTART:20260406T160000Z\nSUMMARY:Anotar senha 1234",
            "UID:7\nDTSTART:20260406T140000Z\nSTATUS:CANCELLED",
            "UID:8\nDTSTART:20260407T030000Z",
        ]);
        assert_eq!(count(&v), 5);
        assert_eq!(v[0].value, "10:00 – 11:00");
        assert!(v[0].stamp.contains("sobrepostos"));
        assert_eq!(v[1].detail, "Compromisso privado");
        assert_eq!(v[2].detail, "Compromisso");
        assert_eq!(v[3].value, "Até 08:30");
        assert_eq!(v[4].value, "Dia inteiro");
        assert!(
            !v.iter()
                .any(|i| i.speech.to_lowercase().contains("sigiloso"))
        );
    }
    #[test]
    fn exceptions_and_rescheduled_recurrences() {
        let recurring = "UID:x\nDTSTART;TZID=America/Sao_Paulo:20260330T090000\nRRULE:FREQ=WEEKLY;BYDAY=MO\nSUMMARY:Original";
        assert_eq!(events(&[recurring])[0].value, "09:00");
        let exception = format!("{recurring}\nEXDATE;TZID=America/Sao_Paulo:20260406T090000");
        assert_eq!(count(&events(&[&exception])), 0);
        let v = events(&[
            recurring,
            "UID:x\nRECURRENCE-ID:20260406T120000Z\nDTSTART:20260406T170000Z\nSUMMARY:Transferido",
        ]);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].value, "14:00");
        assert_eq!(
            count(&events(&[
                recurring,
                "UID:x\nRECURRENCE-ID:20260406T120000Z\nSTATUS:CANCELLED"
            ])),
            0
        );
        assert_eq!(count(&events(&[])), 0);
        assert!(parse(b"error", now()).is_err());
    }
}
