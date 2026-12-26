//! Direct, opt-in city lookup and fixed public quotes. No audio or transcript is sent.
use crate::{commands::clean, model};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    io::Read,
    sync::Mutex,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct City {
    pub name: String,
    pub state: String,
    pub latitude: f64,
    pub longitude: f64,
}
impl City {
    pub fn label(&self) -> String {
        format!("{} · {}", self.name, self.state)
    }
    pub fn valid(&self) -> bool {
        let label = |s: &str| {
            !s.trim().is_empty()
                && s.chars().count() <= 75
                && s.chars().all(|c| c.is_alphabetic() || " -.'’".contains(c))
        };
        label(&self.name)
            && label(&self.state)
            && (-90.0..=90.0).contains(&self.latitude)
            && (-180.0..=180.0).contains(&self.longitude)
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Currency {
    Dollar,
    Euro,
    Bitcoin,
}
impl Currency {
    pub const ALL: [Self; 3] = [Self::Dollar, Self::Euro, Self::Bitcoin];
    pub fn label(self) -> &'static str {
        match self {
            Self::Dollar => "Dólar",
            Self::Euro => "Euro",
            Self::Bitcoin => "Bitcoin",
        }
    }
    pub fn code(self) -> &'static str {
        match self {
            Self::Dollar => "USD",
            Self::Euro => "EUR",
            Self::Bitcoin => "BTC",
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Query {
    Weather { tomorrow: bool },
    Rate(Currency),
}

impl Query {
    pub fn title(self) -> &'static str {
        match self {
            Self::Weather { tomorrow: true } => "Clima amanhã",
            Self::Weather { .. } => "Clima hoje",
            Self::Rate(c) => c.label(),
        }
    }
}

/// Use a short allowlist so that "comprar dólar" or "pesquise clima em X"
/// cannot silently turn into a different request. No network calls here.
pub fn recognize(text: &str, wake: &str) -> Option<Query> {
    let name = clean(wake);
    if name.is_empty() {
        return None;
    }
    let words = crate::commands::normalized_phrase(text, &name);
    let mut phrase = words.as_str();
    for prefix in ["ei ", "oi ", "ola ", "hey "] {
        if let Some(rest) = phrase.strip_prefix(prefix) {
            phrase = rest;
            break;
        }
    }
    phrase = phrase
        .strip_prefix(&name)
        .and_then(|s| s.strip_prefix(' '))
        .or_else(|| phrase.strip_suffix(&name).and_then(|s| s.strip_suffix(' ')))?;
    let mut q = phrase
        .trim_start_matches("por favor ")
        .trim_end_matches(" por favor")
        .trim();
    let tomorrow = q.ends_with(" amanha");
    for suffix in [
        " para hoje",
        " de hoje",
        " hoje",
        " agora",
        " para amanha",
        " de amanha",
        " amanha",
    ] {
        if let Some(s) = q.strip_suffix(suffix) {
            q = s;
            break;
        }
    }
    for prefix in ["me diga ", "me fale ", "me diz ", "me mostre "] {
        if let Some(s) = q.strip_prefix(prefix) {
            q = s;
            break;
        }
    }
    if matches!(
        q,
        "clima"
            | "o clima"
            | "tempo"
            | "o tempo"
            | "temperatura"
            | "previsao"
            | "previsao do tempo"
            | "previsao de tempo"
            | "a previsao do tempo"
            | "qual e a previsao"
            | "qual a previsao"
            | "qual a previsao do tempo"
            | "qual e a previsao do tempo"
            | "qual o clima"
            | "qual o tempo"
            | "qual clima"
            | "como vai ser o clima"
            | "como vai ser o tempo"
            | "como vai ficar o clima"
            | "qual sera a temperatura"
            | "vai chover na minha cidade"
            | "previsao para minha cidade"
            | "qual e o clima"
            | "como esta o clima"
            | "como ta o clima"
            | "como esta o tempo"
            | "como ta o tempo"
            | "como vai estar o tempo"
            | "como vai estar o clima"
            | "como fica o tempo"
            | "como vai ficar o tempo"
            | "como sera o tempo"
            | "como sera o clima"
            | "vai chover"
            | "chove"
            | "vai fazer frio"
            | "vai fazer calor"
            | "qual a temperatura"
            | "qual e a temperatura"
            | "quantos graus"
            | "quantos graus esta fazendo"
            | "quantos graus esta"
            | "quantos graus ta fazendo"
            | "quantos graus vai fazer"
            | "qual a chance de chuva"
            | "tem previsao de chuva"
            | "previsao de chuva"
    ) {
        return Some(Query::Weather { tomorrow });
    }
    if tomorrow {
        return None;
    }
    for (name, currency) in [
        ("dolar", Currency::Dollar),
        ("dolar americano", Currency::Dollar),
        ("euro", Currency::Euro),
        ("bitcoin", Currency::Bitcoin),
        ("bit coin", Currency::Bitcoin),
        ("btc", Currency::Bitcoin),
    ] {
        let Some(head) = q.strip_suffix(name) else {
            continue;
        };
        if matches!(
            head,
            "" | "o "
                | "quanto esta o "
                | "quanto esta valendo o "
                | "a quanto esta "
                | "qual a cotacao de "
                | "qual e a cotacao de "
                | "quanto que esta o "
                | "quanto ta o "
                | "quanto esta "
                | "quanto ta "
                | "quanto vale o "
                | "quanto vale "
                | "quanto custa o "
                | "qual o valor do "
                | "qual e o valor do "
                | "qual o preco do "
                | "valor do "
                | "preco do "
                | "cotacao do "
                | "a cotacao do "
                | "cotacao de "
                | "cotacao "
                | "qual a cotacao do "
                | "qual e a cotacao do "
                | "como esta o "
                | "como ta o "
                | "a quanto esta o "
        ) {
            return Some(Query::Rate(currency));
        }
    }
    None
}

fn request(url: &str, params: &[(&str, &str)], source: &str) -> Result<Value> {
    let agent = model::https()?
        .redirects(0)
        .timeout(Duration::from_secs(9))
        .build();
    let mut req = agent.get(url).set("Accept", "application/json");
    for (key, value) in params {
        req = req.query(key, value);
    }
    let response = match req.call() {
        Err(ureq::Error::Status(429, _)) => {
            bail!("{source} atingiu o limite de consultas. Tente mais tarde.")
        }
        Err(_) => bail!("Não consegui consultar {source}. Confira sua conexão."),
        Ok(r) => r,
    };
    ensure!(
        response.status() == 200,
        "{source} indisponível. Tente mais tarde."
    );
    serde_json::from_reader(response.into_reader().take(128 * 1024))
        .with_context(|| format!("Dados inválidos de {source}."))
}

fn parse_cities(v: &Value) -> Result<Vec<City>> {
    let mut cities = vec![];
    for place in v["results"].as_array().into_iter().flatten() {
        if place["country_code"] != "BR" {
            continue;
        }
        if let (Some(name), Some(state), Some(latitude), Some(longitude)) = (
            place["name"].as_str(),
            place["admin1"].as_str(),
            place["latitude"].as_f64(),
            place["longitude"].as_f64(),
        ) {
            let city = City {
                name: name.into(),
                state: state.into(),
                latitude,
                longitude,
            };
            if city.valid()
                && !cities
                    .iter()
                    .any(|item: &City| item.name == city.name && item.state == city.state)
            {
                cities.push(city);
            }
        }
    }
    ensure!(
        !cities.is_empty(),
        "Cidade não encontrada. Digite só o nome do município."
    );
    Ok(cities)
}
pub fn search(city: &str) -> Result<Vec<City>> {
    let city = city.trim();
    ensure!(
        (2..=75).contains(&city.chars().count())
            && city
                .chars()
                .all(|c| c.is_alphabetic() || " -.'’".contains(c)),
        "Use apenas o nome da cidade, sem a UF."
    );
    parse_cities(&request(
        "https://geocoding-api.open-meteo.com/v1/search",
        &[
            ("name", city),
            ("count", "20"),
            ("language", "pt"),
            ("countryCode", "BR"),
        ],
        "Open-Meteo",
    )?)
}

#[derive(Clone, Debug)]
pub struct Answer {
    pub query: Query,
    pub value: String,
    pub detail: String,
    pub stamp: String,
    pub speech: String,
}

fn weather_code(code: u64) -> &'static str {
    match code {
        0 => "céu limpo",
        1 => "céu quase limpo",
        2 => "parcialmente nublado",
        3 => "céu nublado",
        45 | 48 => "neblina",
        51..=57 => "garoa",
        61..=67 => "chuva",
        71..=77 | 85 | 86 => "neve",
        80..=82 => "pancadas de chuva",
        95..=99 => "trovoadas",
        _ => "tempo variável",
    }
}
fn stamp(value: &Value, with_time: bool) -> Option<String> {
    let s = value.as_str()?;
    let parts: Vec<_> = s.split(['-', 'T', ' ', ':']).collect();
    if parts.len() < 3 || parts[0].len() != 4 || parts[1].len() != 2 || parts[2].len() != 2 {
        return None;
    }
    let n = |i: usize| parts.get(i)?.parse::<u32>().ok();
    if !(2000..=2100).contains(&n(0)?) || !(1..=12).contains(&n(1)?) || !(1..=31).contains(&n(2)?) {
        return None;
    }
    let mut out = format!("{:02}/{:02}/{}", n(2)?, n(1)?, n(0)?);
    if with_time {
        if n(3)? > 23 || n(4)? > 59 {
            return None;
        }
        out.push_str(&format!(" {:02}:{:02}", n(3)?, n(4)?));
    }
    Some(out)
}

fn weather(v: &Value, city: &City, tomorrow: bool) -> Option<Answer> {
    let d = &v["daily"];
    let i = usize::from(tomorrow);
    let temp = |x: &Value| {
        x.as_f64()
            .filter(|t| (-100.0..=70.0).contains(t))
            .map(|x| x.round() as i32)
    };
    let lo = temp(&d["temperature_2m_min"][i])?;
    let hi = temp(&d["temperature_2m_max"][i])?;
    if hi < lo {
        return None;
    }
    let (value, condition, when, lead) = if tomorrow {
        let c = weather_code(d["weather_code"][i].as_u64()?);
        (
            format!("{lo}° a {hi}°"),
            c,
            stamp(&d["time"][i], false)?,
            format!("Amanhã em {}, {c}.", city.name),
        )
    } else {
        let now = &v["current"];
        let t = temp(&now["temperature_2m"])?;
        let c = weather_code(now["weather_code"].as_u64()?);
        (
            format!("{t} °C"),
            c,
            stamp(&now["time"], true)?,
            format!("Em {}, agora faz {t} graus, com {c}.", city.name),
        )
    };
    let (rain, phrase) = match d["precipitation_probability_max"][i].as_u64() {
        Some(p) if p <= 100 => (
            format!("{p}% de chuva"),
            format!(" A chance de chuva chega a {p} por cento."),
        ),
        _ => ("Chuva sem dados".into(), "".into()),
    };
    let range = if tomorrow {
        String::new()
    } else {
        format!("{lo}° a {hi}° · ")
    };
    Some(Answer {
        query: Query::Weather { tomorrow },
        value,
        detail: format!("{condition} · {range}{rain}"),
        stamp: when,
        speech: format!("{lead} Mínima de {lo} e máxima de {hi} graus.{phrase}"),
    })
}

fn rate(v: &Value, c: Currency) -> Option<Answer> {
    let q = &v[format!("{}BRL", c.code())];
    if q["code"] != c.code() || q["codein"] != "BRL" {
        return None;
    }
    let price = q["bid"].as_str()?.parse::<f64>().ok()?;
    if !(0.01..1e10).contains(&price) {
        return None;
    }
    let when = stamp(&q["create_date"], true)?;
    let decimals = if c == Currency::Bitcoin { 2 } else { 4 };
    let number = format!("{price:.decimals$}").replace('.', ",");
    let stamp = when.replace(' ', " às ");
    let name = c.label();
    Some(Answer {
        query: Query::Rate(c),
        value: format!("R$ {number}"),
        detail: format!("{}/BRL · Compra", c.code()),
        stamp: when,
        speech: format!("{name} a {number} reais na compra. Cotação de {stamp}."),
    })
}

struct Cached<T> {
    key: T,
    value: Value,
    time: Instant,
}

#[derive(Default)]
pub struct Service {
    forecast: Mutex<Option<Cached<City>>>,
    rates: Mutex<Option<Cached<()>>>,
}

fn cached<T: PartialEq>(
    slot: &Mutex<Option<Cached<T>>>,
    key: T,
    ttl: u64,
    refresh: bool,
    fetch: impl FnOnce() -> Result<Value>,
) -> Result<Value> {
    let mut data = slot
        .lock()
        .map_err(|_| anyhow::anyhow!("Consulta indisponível."))?;
    if !refresh
        && let Some(entry) = data.as_ref()
        && entry.key == key
        && entry.time.elapsed() < Duration::from_secs(ttl)
    {
        return Ok(entry.value.clone());
    }
    let value = fetch()?;
    *data = Some(Cached {
        key,
        value: value.clone(),
        time: Instant::now(),
    });
    Ok(value)
}

impl Service {
    pub fn lookup(&self, query: Query, city: Option<&City>, refresh: bool) -> Result<Answer> {
        match query {
            Query::Weather { tomorrow } => {
                let city = city
                    .filter(|v| v.valid())
                    .context("Escolha sua cidade em Consultas para saber a previsão.")?;
                let v = cached(&self.forecast, city.clone(), 900, refresh, || {
                    let v = request(
                        "https://api.open-meteo.com/v1/forecast",
                        &[
                            ("latitude", &city.latitude.to_string()),
                            ("longitude", &city.longitude.to_string()),
                            ("current", "temperature_2m,weather_code"),
                            (
                                "daily",
                                "temperature_2m_max,temperature_2m_min,precipitation_probability_max,weather_code",
                            ),
                            ("timezone", "auto"),
                            ("forecast_days", "2"),
                        ],
                        "Open-Meteo",
                    )?;
                    ensure!(
                        weather(&v, city, tomorrow).is_some(),
                        "Previsão indisponível para essa data."
                    );
                    Ok(v)
                })?;
                weather(&v, city, tomorrow).context("Previsão indisponível. Tente atualizar.")
            }
            Query::Rate(c) => {
                let v = cached(&self.rates, (), 60, refresh, || {
                    let v = request(
                        "https://economia.awesomeapi.com.br/json/last/USD-BRL,EUR-BRL,BTC-BRL",
                        &[],
                        "AwesomeAPI",
                    )?;
                    ensure!(
                        rate(&v, c).is_some(),
                        "Cotação indisponível. Tente atualizar."
                    );
                    Ok(v)
                })?;
                rate(&v, c).context("Cotação indisponível. Tente atualizar.")
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn local_phrases_require_a_wake_word_and_match_the_whole_request() {
        use Currency::*;
        for (text, c) in [
            ("Ei, Jarvis! Quanto está o dólar hoje?", Dollar),
            ("Jarvis, cotação do euro", Euro),
            ("Quanto vale o bitcoin, Járvis?", Bitcoin),
        ] {
            assert_eq!(recognize(text, "Jarvis"), Some(Query::Rate(c)));
        }
        for text in [
            "Jarvis, vai chover amanhã?",
            "Ei Javis, qual a previsão do tempo para amanhã?",
            "clima amanhã, Jarvis",
        ] {
            assert_eq!(
                recognize(text, "Jarvis"),
                Some(Query::Weather { tomorrow: true })
            );
        }
        assert!(recognize("Luna, como está o tempo?", "Luna").is_some());
        for text in [
            "Jarvis",
            "Ei, Jarvis",
            "Parar",
            "Jarvis compre dólar",
            "dólar",
            "que clima",
            "Luna, clima",
            "Jarvis, clima em Santos",
            "Jarvis, mostre os documentos do dólar",
            "Jarvis, dólar amanhã",
        ] {
            assert_eq!(recognize(text, "Jarvis"), None, "{text}");
        }
    }
    #[test]
    fn no_fabricated_numbers_or_mismatched_currencies() {
        let mut data = json!({"USDBRL":{"code":"USD","codein":"BRL","bid":"5.618","create_date":"2026-01-10 14:32:00"}});
        let q = rate(&data, Currency::Dollar).unwrap();
        assert_eq!(q.value, "R$ 5,6180");
        assert_eq!(q.stamp, "10/01/2026 14:32");
        assert!(rate(&data, Currency::Euro).is_none());
        data["USDBRL"]["bid"] = json!("NaN");
        assert!(rate(&data, Currency::Dollar).is_none());
        assert!(stamp(&json!("bad"), true).is_none());
    }
    #[test]
    fn forecast_uses_explicit_city_and_separate_days() {
        let v = json!({"results":[{"name":"Belém","country_code":"BR","admin1":"Pará","latitude":-1.46,"longitude":-48.5}]});
        let city = &parse_cities(&v).unwrap()[0];
        let data = json!({"current":{"temperature_2m":27.2,"weather_code":0,"time":"2026-06-01T01:00"},"daily":{"temperature_2m_min":[14,12],"temperature_2m_max":[28,32],"precipitation_probability_max":[0,null],"weather_code":[1,95],"time":["2026-06-01","2026-06-02"]}});
        let now = weather(&data, city, false).unwrap();
        assert_eq!(now.value, "27 °C");
        assert!(now.detail.contains("0%"));
        let next = weather(&data, city, true).unwrap();
        assert!(next.speech.contains("Amanhã em Belém"));
        assert!(next.detail.contains("trovoadas"));
        assert!(!next.speech.contains("por cento"));
        assert!(Service::default().lookup(now.query, None, false).is_err());
    }
    #[test]
    fn cache_is_separate_per_location_and_can_refresh() {
        let slot: Mutex<Option<Cached<i32>>> = Mutex::default();
        for (key, refresh, expected) in [(1, false, 1), (1, false, 1), (2, false, 3), (2, true, 4)]
        {
            let n = if key == 1 && slot.lock().unwrap().is_some() {
                2
            } else {
                expected
            };
            assert_eq!(
                cached(&slot, key, 10, refresh, || Ok(json!(n))).unwrap(),
                json!(expected)
            );
        }
    }
    #[test]
    #[ignore = "calls public weather and quotation services with a sample city"]
    fn live_services() {
        let cities = search("São Paulo").unwrap();
        assert!(
            cities
                .iter()
                .any(|city| city.name == "São Paulo" && city.state == "São Paulo")
        );
        let svc = Service::default();
        for q in [
            Query::Weather { tomorrow: false },
            Query::Weather { tomorrow: true },
        ]
        .into_iter()
        .chain(Currency::ALL.map(Query::Rate))
        {
            let a = svc.lookup(q, cities.first(), false).unwrap();
            assert!(!a.speech.is_empty());
            println!("{:?} OK", q);
        }
    }
}
