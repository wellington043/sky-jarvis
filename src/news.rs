//! Rank recent Portuguese headlines by coverage, feed position and age.
use crate::{
    commands::clean,
    model,
    routines::{Block, Item},
};
use anyhow::{Result, ensure};
use chrono::{DateTime, Local, Utc};
use std::{
    collections::HashSet,
    io::Read,
    sync::Mutex,
    time::{Duration, Instant},
};
use xml::reader::{EventReader, XmlEvent};
#[derive(Copy, Clone)]
struct Source(&'static str, &'static str, &'static str);
const SOURCES: [Source; 3] = [
    Source(
        "Canaltech",
        "canaltech.com.br",
        "https://canaltech.com.br/rss/",
    ),
    Source("Tecnoblog", "tecnoblog.net", "https://tecnoblog.net/feed/"),
    Source(
        "g1 Tecnologia",
        "g1.globo.com",
        "https://g1.globo.com/rss/g1/tecnologia/",
    ),
];
#[derive(Default)]
struct Entry {
    title: String,
    link: String,
    date: String,
    category: String,
}
struct Story {
    source: &'static str,
    title: String,
    link: String,
    date: DateTime<Utc>,
    terms: HashSet<String>,
    score: i64,
}
fn parse(source: Source, bytes: &[u8], now: DateTime<Utc>) -> Result<Vec<Story>> {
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
                    || url.host_str() != Some(source.1)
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
                    source: source.0,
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
    let mut clusters: Vec<(Story, HashSet<&str>)> = Vec::new();
    for story in items {
        if let Some((best, sources)) = clusters.iter_mut().find(|(s, _)| same(s, &story)) {
            if sources.insert(story.source) {
                best.score += 250;
            }
        } else {
            let src = story.source;
            clusters.push((story, HashSet::from([src])));
        }
    }
    ensure!(
        !clusters.is_empty(),
        "Nenhuma manchete recente disponível. Confira a conexão."
    );
    let mut used = HashSet::new();
    let mut cards = Vec::new();
    let count = clusters.len().min(3);
    for i in 1..=count {
        let (idx, _) = clusters
            .iter()
            .enumerate()
            .max_by_key(|(_, (s, _))| s.score - if used.contains(s.source) { 170 } else { 0 })
            .unwrap();
        let (s, _) = clusters.swap_remove(idx);
        used.insert(s.source);
        let prefix = if i == 1 { "Em tecnologia, " } else { "" };
        let speech = format!("{prefix}segundo o {}, {}.", s.source, s.title);
        let stamp = format!(
            "{} · {} de 3",
            s.date.with_timezone(&Local).format("%d/%m às %H:%M"),
            i
        );
        cards.push(Item {
            block: Block::News,
            value: s.source.into(),
            detail: s.title,
            stamp,
            speech,
            link: Some(s.link),
            failed: false,
        });
    }
    Ok(cards)
}
fn fetch(src: Source) -> Result<Vec<Story>> {
    let response = model::https()?
        .redirects(0)
        .timeout(Duration::from_secs(8))
        .build()
        .get(src.2)
        .set("Accept", "application/rss+xml, application/xml, text/xml")
        .call()?;
    ensure!(response.status() == 200, "Fonte indisponível.");
    let mut bytes = Vec::new();
    response
        .into_reader()
        .take(3_000_001)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 3_000_000, "Feed muito grande.");
    parse(src, &bytes, Utc::now())
}
pub fn headlines() -> Result<Vec<Item>> {
    static CACHE: Mutex<Option<(Instant, Vec<Item>)>> = Mutex::new(None);
    if let Some((at, items)) = &*CACHE.lock().unwrap()
        && at.elapsed() < Duration::from_secs(600)
    {
        return Ok(items.clone());
    }
    let jobs = SOURCES.map(|src| std::thread::spawn(move || fetch(src)));
    let stories = jobs
        .into_iter()
        .filter_map(|j| j.join().ok()?.ok())
        .flatten()
        .collect();
    let result = rank(stories)?;
    if result.len() == 3 {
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
            ("Novo processador chega ao Brasil", "tecnoblog.net", 2026),
            (
                "<![CDATA[Novo processador chega ao Brasil!]]>",
                "tecnoblog.net",
                2026,
            ),
            ("Conteúdo fora do domínio permitido", "example.org", 2026),
            ("Uma notícia do ano passado", "tecnoblog.net", 2025),
            ("Cupom para comprar computador", "tecnoblog.net", 2026),
            ("Robôs ajudam no cultivo de frutas", "tecnoblog.net", 2026),
            ("Software livre ganha espaço", "tecnoblog.net", 2026),
            ("Outra notícia de tecnologia", "tecnoblog.net", 2026),
        ]
        .iter()
        .enumerate()
        {
            feed.push_str(&format!("<item><title>{title}</title><link>https://{host}/noticia/{i}</link><pubDate>01 Mar {year} 10:00:00 +0000</pubDate></item>"));
        }
        feed.push_str("</channel></rss>");
        let stories = parse(
            SOURCES[1],
            feed.as_bytes(),
            "2026-03-01T12:00:00Z".parse().unwrap(),
        )
        .unwrap();
        assert_eq!(stories.len(), 5);
        let cards = rank(stories).unwrap();
        assert_eq!(cards.len(), 3);
        assert!(cards[1].detail.starts_with("Robôs"));
        assert!(rank(vec![]).is_err());
    }
    #[test]
    #[ignore = "Public Brazilian news feeds, no audio"]
    fn live_headlines() {
        for src in SOURCES {
            println!("{}: {:?}", src.0, fetch(src).map(|r| r.len()));
        }
        let cards = headlines().unwrap();
        assert_eq!(cards.len(), 3);
        for c in cards {
            assert!(c.link.unwrap().starts_with("https://"));
            println!("{} {}", c.value, c.stamp);
        }
    }
}
