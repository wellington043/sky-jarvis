//! Select recent g1 Tecnologia headlines by feed position and age.
use crate::{
    commands::clean,
    model,
    routines::{Block, Item},
};
use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Local, Utc};
use std::{
    collections::HashSet,
    io::Read,
    sync::Mutex,
    time::{Duration, Instant},
};
use xml::reader::{EventReader, XmlEvent};

const FEED: &str = "https://g1.globo.com/rss/g1/tecnologia/";
const MAX_STORIES: usize = 3;

#[derive(Default)]
struct Entry {
    title: String,
    link: String,
    date: String,
    category: String,
}
struct Story {
    title: String,
    link: String,
    date: DateTime<Utc>,
    terms: HashSet<String>,
    score: i64,
}
fn parse(bytes: &[u8], now: DateTime<Utc>) -> Result<Vec<Story>> {
    ensure!(
        !bytes
            .windows(9)
            .any(|s| s.eq_ignore_ascii_case(b"<!DOCTYPE")),
        "Feed inválido."
    );
    let mut list = vec![];
    let mut depth = 0usize;
    let mut field = String::new();
    let mut entry = Entry::default();
    let mut order = 0;
    for event in EventReader::new(bytes) {
        match event? {
            XmlEvent::StartElement { name, .. } => {
                if depth == 0 {
                    if name.local_name == "item" {
                        depth = 1;
                        entry = Entry::default();
                    }
                } else {
                    depth += 1;
                    if depth == 2 {
                        field = name.local_name;
                    }
                }
            }
            XmlEvent::Characters(t) | XmlEvent::CData(t) if depth == 2 => match field.as_str() {
                "title" => entry.title.push_str(&t),
                "link" => entry.link.push_str(&t),
                "pubDate" => entry.date.push_str(&t),
                "category" => {
                    entry.category.push_str(&t);
                    entry.category.push(' ');
                }
                _ => {}
            },
            XmlEvent::EndElement { .. } if depth > 0 => {
                depth -= 1;
                if depth != 0 {
                    continue;
                }
                order += 1;
                let Ok(url) = url::Url::parse(entry.link.trim()) else {
                    continue;
                };
                if url.scheme() != "https"
                    || url.host_str() != Some("g1.globo.com")
                    || !url.username().is_empty()
                    || url.password().is_some()
                    || url.port().is_some()
                {
                    continue;
                }
                let Ok(date) = DateTime::parse_from_rfc2822(entry.date.trim()) else {
                    continue;
                };
                let date = date.to_utc();
                let age = (now - date).num_minutes();
                if !(-15..=4320).contains(&age) {
                    continue;
                }
                let title = entry
                    .title
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .replace("&amp;", "&")
                    .replace("&quot;", "\"")
                    .replace("&#8211;", "–");
                let topic = clean(&format!("{} {} {}", entry.category, url.path(), title));
                if !(12..=180).contains(&title.chars().count())
                    || title.contains(['<', '>'])
                    || [
                        "oferta",
                        "cupom",
                        "desconto",
                        "patrocinado",
                        "publicidade",
                        "horoscopo",
                        "promocao",
                        "achados",
                        "apostas",
                    ]
                    .iter()
                    .any(|w| topic.contains(w))
                {
                    continue;
                }
                let terms = clean(&title)
                    .split_whitespace()
                    .filter(|w| {
                        w.len() >= 3
                            && !matches!(
                                *w,
                                "com"
                                    | "uma"
                                    | "mais"
                                    | "para"
                                    | "por"
                                    | "dos"
                                    | "das"
                                    | "como"
                                    | "que"
                                    | "sem"
                                    | "sobre"
                                    | "seu"
                                    | "sua"
                                    | "nos"
                                    | "tem"
                                    | "veja"
                                    | "esta"
                            )
                    })
                    .map(str::to_owned)
                    .collect();
                list.push(Story {
                    title,
                    link: url.into(),
                    date,
                    terms,
                    score: 800 - order * 13 - age.max(0) / 5,
                });
            }
            _ => {}
        }
    }
    Ok(list)
}
fn same(a: &Story, b: &Story) -> bool {
    let common = a.terms.intersection(&b.terms).count();
    a.link == b.link
        || clean(&a.title) == clean(&b.title)
        || (common >= 3 && common * 2 >= a.terms.len().min(b.terms.len()))
}
fn rank(mut items: Vec<Story>) -> Result<Vec<Item>> {
    items.sort_by_key(|s| std::cmp::Reverse(s.score));
    let mut selected = Vec::with_capacity(MAX_STORIES);
    for story in items {
        if selected.iter().any(|s| same(s, &story)) {
            continue;
        }
        selected.push(story);
        if selected.len() == MAX_STORIES {
            break;
        }
    }
    let count = selected.len();
    ensure!(
        count > 0,
        "Nenhuma notícia recente disponível no g1 Tecnologia."
    );
    let mut cards = Vec::with_capacity(count);
    let source = Block::News.title();
    for (index, s) in selected.into_iter().enumerate() {
        // Use the same introduction for local playback and the continuous Fish report.
        let mut speech = match (index, count) {
            (0, 1) => format!("No {source}, "),
            (0, _) => format!("Agora, as notícias do {source}. "),
            (1, 3) => "Em outra notícia, ".into(),
            _ => "E para fechar, ".into(),
        };
        speech.push_str(&s.title);
        if !speech.ends_with(['.', '?', '!', '…']) {
            speech.push('.');
        }
        let stamp = format!(
            "{} · {} de {count}",
            s.date.with_timezone(&Local).format("%d/%m às %H:%M"),
            index + 1
        );
        cards.push(Item {
            block: Block::News,
            value: source.into(),
            detail: s.title,
            stamp,
            speech,
            link: Some(s.link),
            failed: false,
        });
    }
    Ok(cards)
}
fn fetch() -> Result<Vec<Story>> {
    let response = model::https()?
        .redirects(0)
        .timeout(Duration::from_secs(8))
        .build()
        .get(FEED)
        .set("Accept", "application/rss+xml, application/xml, text/xml")
        .call()?;
    ensure!(response.status() == 200, "Fonte indisponível.");
    let mut bytes = Vec::new();
    response
        .into_reader()
        .take(3_000_001)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 3_000_000, "Feed muito grande.");
    parse(&bytes, Utc::now())
}
pub fn headlines() -> Result<Vec<Item>> {
    static CACHE: Mutex<Option<(Instant, Vec<Item>)>> = Mutex::new(None);
    if let Some((at, items)) = &*CACHE.lock().unwrap()
        && at.elapsed() < Duration::from_secs(600)
    {
        return Ok(items.clone());
    }
    let stories = fetch().context("Não foi possível consultar o g1 Tecnologia.")?;
    let result = rank(stories)?;
    if result.len() == MAX_STORIES {
        *CACHE.lock().unwrap() = Some((Instant::now(), result.clone()));
    }
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filters_old_unsafe_and_duplicate_headlines() {
        let mut feed = "<rss><channel>".to_string();
        for (i, (title, host, year)) in [
            ("Novo processador chega ao Brasil", "g1.globo.com", 2026),
            (
                "<![CDATA[Novo processador chega ao Brasil!]]>",
                "g1.globo.com",
                2026,
            ),
            ("Conteúdo fora do domínio permitido", "example.org", 2026),
            ("Uma notícia do ano passado", "g1.globo.com", 2025),
            ("Cupom para comprar computador", "g1.globo.com", 2026),
            ("Robôs ajudam no cultivo de frutas", "g1.globo.com", 2026),
            ("Software livre ganha espaço", "g1.globo.com", 2026),
            ("Outra notícia de tecnologia", "g1.globo.com", 2026),
        ]
        .iter()
        .enumerate()
        {
            feed.push_str(&format!("<item><title>{title}</title><link>https://{host}/noticia/{i}</link><pubDate>01 Mar {year} 10:00:00 +0000</pubDate></item>"));
        }
        feed.push_str("</channel></rss>");
        let stories = parse(feed.as_bytes(), "2026-03-01T12:00:00Z".parse().unwrap()).unwrap();
        assert_eq!(stories.len(), 5);
        let cards = rank(stories).unwrap();
        assert_eq!(cards.len(), 3);
        assert!(cards[1].detail.starts_with("Robôs"));
        assert!(cards[2].stamp.ends_with("3 de 3"));
        assert!(
            cards[0]
                .speech
                .starts_with("Agora, as notícias do g1 Tecnologia.")
        );
        for card in &cards[1..] {
            assert!(!card.speech.contains("g1"));
            assert_eq!(card.value, "g1 Tecnologia");
            assert!(card.speech.contains(&card.detail));
        }
        assert!(rank(vec![]).is_err());
    }
    #[test]
    fn partial_selection_never_fills_from_another_site() {
        let now = "2026-03-01T12:00:00Z".parse().unwrap();
        let mut feed = String::from("<rss><channel>");
        for host in [
            "canaltech.com.br",
            "tecnoblog.net",
            "g1.globo.com.example.org",
            "g1.globo.com",
        ] {
            feed.push_str(&format!("<item><title>Destaque publicado por {host}</title><link>https://{host}/noticia/1</link><pubDate>01 Mar 2026 10:00:00 +0000</pubDate></item>"));
        }
        feed.push_str("</channel></rss>");
        let cards = rank(parse(feed.as_bytes(), now).unwrap()).unwrap();
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].value, "g1 Tecnologia");
        assert_eq!(
            cards[0].link.as_deref(),
            Some("https://g1.globo.com/noticia/1")
        );
        assert!(cards[0].speech.starts_with("No g1 Tecnologia, "));
        assert!(cards[0].stamp.ends_with("1 de 1"));
    }
    #[test]
    #[ignore = "Public g1 Tecnologia feed, no audio"]
    fn live_headlines() {
        let cards = headlines().unwrap();
        assert!((1..=MAX_STORIES).contains(&cards.len()));
        for c in cards {
            assert_eq!(c.value, "g1 Tecnologia");
            assert!(c.link.unwrap().starts_with("https://g1.globo.com/"));
            println!("{} {}", c.value, c.stamp);
        }
    }
}
