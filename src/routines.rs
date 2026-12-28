//! Local routine definitions, matching, clock and cards. No application commands.
use crate::{
    commands::{Command, classify, clean, normalized_phrase},
    queries::{self, Answer, Currency, Query},
    settings,
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use windows::Win32::System::SystemInformation::GetLocalTime;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Block {
    Greeting,
    Clock,
    Today,
    Tomorrow,
    Dollar,
    Euro,
    Bitcoin,
    News,
    Agenda,
}
impl Block {
    pub const ALL: [Self; 9] = [
        Self::Greeting,
        Self::Clock,
        Self::Today,
        Self::Dollar,
        Self::News,
        Self::Agenda,
        Self::Tomorrow,
        Self::Euro,
        Self::Bitcoin,
    ];
    pub fn title(self) -> &'static str {
        match self {
            Self::Greeting => "Saudação",
            Self::Clock => "Hora e data",
            Self::Today => "Clima de hoje",
            Self::Tomorrow => "Clima de amanhã",
            Self::Dollar => "Dólar",
            Self::Euro => "Euro",
            Self::Bitcoin => "Bitcoin",
            Self::News => "g1 Tecnologia",
            Self::Agenda => "Google Agenda",
        }
    }
    pub fn query(self) -> Option<Query> {
        Some(match self {
            Self::Greeting | Self::Clock | Self::News | Self::Agenda => return None,
            Self::Today | Self::Tomorrow => Query::Weather {
                tomorrow: self == Self::Tomorrow,
            },
            Self::Dollar => Query::Rate(Currency::Dollar),
            Self::Euro => Query::Rate(Currency::Euro),
            Self::Bitcoin => Query::Rate(Currency::Bitcoin),
        })
    }
}
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Routine {
    pub phrase: String,
    pub address: String,
    pub steps: Vec<Block>,
    pub speak: bool,
    pub scheduled: bool,
    pub time: String,
    pub days: [bool; 7],
}
impl Default for Routine {
    fn default() -> Self {
        Self {
            phrase: "Bom dia".into(),
            address: "senhor".into(),
            steps: Block::ALL[..6].to_vec(),
            speak: true,
            scheduled: false,
            time: "07:00".into(),
            days: [true, true, true, true, true, false, false],
        }
    }
}
pub fn minute(text: &str) -> Option<u16> {
    let (hours, minutes) = text.split_once(':')?;
    if hours.len() != 2
        || minutes.len() != 2
        || !hours
            .bytes()
            .chain(minutes.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let h = hours.parse::<u16>().ok()?;
    let m = minutes.parse::<u16>().ok()?;
    (h < 24 && m < 60).then_some(h * 60 + m)
}
impl Routine {
    pub fn validate(&self, wake: &str) -> Result<()> {
        let p = self.phrase.trim();
        ensure!(
            (2..=40).contains(&p.chars().count())
                && p.chars().any(char::is_alphabetic)
                && p.chars().all(|c| c.is_alphabetic() || " -".contains(c)),
            "Use uma frase curta com letras e espaços."
        );
        let spoken = format!("{wake} {p}");
        ensure!(
            clean(p) != clean(wake)
                && classify(&spoken, wake) == Command::Other
                && classify(p, wake) == Command::Other
                && queries::recognize(&spoken, wake).is_none()
                && action(p).is_none(),
            "Essa frase já é um comando. Escolha outra."
        );
        ensure!(
            self.address.chars().count() <= 24
                && self.address.chars().all(|c| c.is_alphabetic() || c == ' '),
            "Use apenas letras e espaços no tratamento."
        );
        ensure!(
            !self.steps.is_empty(),
            "Ative pelo menos um bloco da rotina."
        );
        ensure!(
            self.steps
                .iter()
                .enumerate()
                .all(|(i, s)| !self.steps[..i].contains(s)),
            "Remova blocos duplicados."
        );
        if self.scheduled {
            ensure!(
                minute(&self.time).is_some(),
                "Digite um horário válido entre 00:00 e 23:59."
            );
            ensure!(self.days.contains(&true), "Escolha algum dia da semana.");
        }
        Ok(())
    }
    pub fn due(&self, clock: Clock) -> bool {
        self.scheduled && self.days[clock.day] && minute(&self.time) == Some(clock.minute)
    }
    pub fn toggle(&mut self, b: Block) {
        if self.steps.contains(&b) {
            self.steps.retain(|s| *s != b);
        } else {
            self.steps.push(b);
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Book {
    pub items: Vec<Routine>,
}
impl Default for Book {
    fn default() -> Self {
        Self {
            items: vec![Routine::default()],
        }
    }
}
impl Book {
    pub fn load() -> Result<Self> {
        if !settings::home().join("routines.json").exists() {
            return Ok(Self::default());
        }
        let b: Self = settings::read("routines.json")
            .ok_or_else(|| anyhow::anyhow!("Não consegui abrir as rotinas salvas."))?;
        ensure!(
            !b.items.is_empty() && b.items.len() <= 32,
            "Lista de rotinas inválida."
        );
        Ok(b)
    }
    pub fn save(&self) -> Result<()> {
        settings::write("routines.json", self)
    }
    pub fn put(&mut self, slot: usize, mut item: Routine, wake: &str) -> Result<()> {
        item.phrase = item.phrase.trim().into();
        item.address = item.address.trim().into();
        item.validate(wake)?;
        ensure!(
            slot <= self.items.len() && slot < 32,
            "Limite de 32 rotinas atingido."
        );
        for (i, other) in self.items.iter().enumerate() {
            if slot == i {
                continue;
            }
            ensure!(
                normalized_phrase(&item.phrase, &clean(wake))
                    != normalized_phrase(&other.phrase, &clean(wake)),
                "Essa frase já pertence a outra rotina."
            );
            ensure!(
                !item.scheduled
                    || !other.scheduled
                    || item.time != other.time
                    || !(0..7).any(|d| item.days[d] && other.days[d]),
                "Já há outra rotina nesse horário. Ajuste o horário ou os dias."
            );
        }
        if slot == self.items.len() {
            self.items.push(item);
        } else {
            self.items[slot] = item;
        }
        Ok(())
    }
    pub fn find(&self, text: &str, wake: &str) -> Option<&Routine> {
        let name = clean(wake);
        let full = normalized_phrase(text, &name);
        // Only strip a greeting attached to the wake word. A routine can
        // itself begin with “Olá” when the wake word is at the end.
        let prefix = |p: &str| {
            p.strip_prefix(&name)
                .and_then(|v| v.strip_prefix(' '))
                .map(str::to_owned)
        };
        let command = prefix(&full)
            .or_else(|| {
                ["ei ", "oi ", "ola ", "hey "]
                    .iter()
                    .find_map(|s| full.strip_prefix(s).and_then(prefix))
            })
            .or_else(|| {
                full.strip_suffix(&name)
                    .and_then(|v| v.strip_suffix(' '))
                    .map(str::to_owned)
            })?;
        self.items
            .iter()
            .find(|r| normalized_phrase(&r.phrase, &name) == command && r.validate(wake).is_ok())
    }
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    Next,
    Repeat,
    Stop,
}
pub fn action(text: &str) -> Option<Action> {
    match clean(text).as_str() {
        "pular" | "pular bloco" | "proximo bloco" => Some(Action::Next),
        "repetir" | "repetir bloco" => Some(Action::Repeat),
        "encerrar resumo" | "parar resumo" | "encerrar rotina" | "parar rotina" => {
            Some(Action::Stop)
        }
        _ => None,
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    pub date: u32,
    pub day: usize,
    pub minute: u16,
}
impl Clock {
    pub fn now() -> Self {
        let t = unsafe { GetLocalTime() };
        Self {
            date: u32::from(t.wYear) * 10000 + u32::from(t.wMonth) * 100 + u32::from(t.wDay),
            day: (usize::from(t.wDayOfWeek) + 6) % 7,
            minute: t.wHour * 60 + t.wMinute,
        }
    }
    pub fn greeting(self) -> &'static str {
        match self.minute / 60 {
            5..=11 => "Bom dia",
            12..=17 => "Boa tarde",
            _ => "Boa noite",
        }
    }
    pub fn label(self) -> String {
        let day = [
            "Segunda-feira",
            "Terça-feira",
            "Quarta-feira",
            "Quinta-feira",
            "Sexta-feira",
            "Sábado",
            "Domingo",
        ][self.day];
        let month = [
            "janeiro",
            "fevereiro",
            "março",
            "abril",
            "maio",
            "junho",
            "julho",
            "agosto",
            "setembro",
            "outubro",
            "novembro",
            "dezembro",
        ][(self.date / 100 % 100) as usize - 1];
        format!("{day}, {} de {month}", self.date % 100)
    }
}

#[derive(Clone, Debug)]
pub struct Item {
    pub block: Block,
    pub value: String,
    pub detail: String,
    pub stamp: String,
    pub speech: String,
    pub failed: bool,
    pub link: Option<String>,
}
impl Item {
    pub fn local(block: Block, r: &Routine, now: Clock) -> Self {
        let greet = now.greeting();
        let addr = if r.address.is_empty() {
            String::new()
        } else {
            format!(", {}", r.address)
        };
        let time = format!("{:02}:{:02}", now.minute / 60, now.minute % 60);
        let (value, detail, speech) = if block == Block::Greeting {
            (
                format!("{greet}{addr}"),
                "Seu resumo está pronto para começar.".into(),
                format!("{greet}{addr}."),
            )
        } else {
            (
                time.clone(),
                now.label(),
                format!("Hoje é {}. Agora são {time}.", now.label()),
            )
        };
        Self {
            block,
            value,
            detail,
            speech,
            stamp: String::new(),
            link: None,
            failed: false,
        }
    }
    pub fn remote(block: Block, a: Result<Answer>, city: Option<&queries::City>) -> Self {
        match a {
            Ok(a) => {
                let stamp = if matches!(a.query, Query::Weather { .. }) {
                    format!(
                        "{} · {}",
                        city.map(|c| c.name.as_str()).unwrap_or_default(),
                        a.stamp
                    )
                } else {
                    a.stamp
                };
                Self {
                    block,
                    value: a.value,
                    detail: a.detail,
                    stamp,
                    speech: a.speech,
                    link: None,
                    failed: false,
                }
            }
            Err(e) => Self {
                block,
                value: "Indisponível".into(),
                detail: e.to_string(),
                stamp: String::new(),
                speech: String::new(),
                link: None,
                failed: true,
            },
        }
    }
    pub fn examples(block: Block, r: &Routine) -> Vec<Self> {
        let examples: &[(&str, &str)] = match block {
            Block::News => &[
                (
                    "Tecnologia",
                    "Novo laboratório abre espaço para a pesquisa em robótica",
                ),
                (
                    "Tecnologia",
                    "Universidades testam sensores que ajudam a economizar energia",
                ),
                (
                    "Tecnologia",
                    "Aplicativo de código aberto facilita a leitura de livros digitais",
                ),
            ],
            Block::Agenda => &[
                ("09:30 – 10:00", "Reunião de planejamento"),
                ("14:00 – 15:00", "Compromisso privado"),
            ],
            _ => return vec![Self::sample(block, r)],
        };
        examples
            .iter()
            .enumerate()
            .map(|(i, (value, detail))| Self {
                block,
                value: (*value).into(),
                detail: (*detail).into(),
                stamp: format!("Exemplo · {} de {}", i + 1, examples.len()),
                speech: String::new(),
                failed: false,
                link: None,
            })
            .collect()
    }
    pub fn sample(block: Block, r: &Routine) -> Self {
        let clock = Clock {
            date: 20260406,
            day: 0,
            minute: 450,
        };
        let (value, detail) = match block {
            Block::Greeting | Block::Clock => return Self::local(block, r, clock),
            Block::Today => ("22 °C", "Céu limpo · 17° a 27° · 10% de chuva"),
            Block::Tomorrow => ("18° a 25°", "Parcialmente nublado · 30% de chuva"),
            Block::Dollar => ("R$ 5,20", "USD/BRL · Compra"),
            Block::Euro => ("R$ 6,10", "EUR/BRL · Compra"),
            Block::Bitcoin => ("R$ 340.000", "BTC/BRL · Compra"),
            Block::News => (
                "Tecnologia",
                "Novo laboratório abre espaço para a pesquisa em robótica",
            ),
            Block::Agenda => ("09:30", "Reunião de planejamento"),
        };
        Self {
            block,
            value: value.into(),
            detail: detail.into(),
            stamp: "Dados de exemplo".into(),
            speech: String::new(),
            link: None,
            failed: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_orders_require_the_wake_word_and_an_exact_phrase() {
        let b = Book::default();
        for command in [
            "Bom dia, Jarvis!",
            "ei Járvis bom dia",
            "Jervis, bom dia",
            "Bom dia Javis",
        ] {
            assert_eq!(b.find(command, "Jarvis"), b.items.first(), "{command}");
        }
        assert!(b.find("Olá, Atlas, bom dia", "Atlas").is_some());
        for unrelated in [
            "bom dia",
            "Jarvis",
            "Bom dia, Jarvis, tudo bem?",
            "Jarvis bom",
            "Oi, bom dia",
            "Parar",
        ] {
            assert!(b.find(unrelated, "Jarvis").is_none());
        }
        assert_eq!(action("Parar"), None);
        assert_eq!(action("Repetir!"), Some(Action::Repeat));
        assert_eq!(action("próximo bloco"), Some(Action::Next));
        assert_eq!(action("Encerrar resumo"), Some(Action::Stop));
    }
    #[test]
    fn editor_rejects_collisions_and_invalid_schedules() {
        let mut b = Book::default();
        for phrase in [
            "Jarvis",
            "Bóm dia",
            "Parar",
            "quanto está o dólar",
            "Pular",
            "encerrar rotina",
            "",
        ] {
            let r = Routine {
                phrase: phrase.into(),
                ..Default::default()
            };
            assert!(b.put(1, r, "Jarvis").is_err(), "{phrase}");
        }
        let mut r = Routine {
            scheduled: true,
            ..Default::default()
        };
        let now = Clock {
            date: 20260406,
            day: 0,
            minute: 420,
        };
        assert!(r.due(now));
        assert!(!r.due(Clock { day: 6, ..now }));
        assert!(!r.due(Clock { minute: 421, ..now }));
        assert!(b.put(0, r.clone(), "Jarvis").is_ok());
        r.phrase = "Minha tarde".into();
        assert!(b.put(1, r.clone(), "Jarvis").is_err());
        r.days = [false; 7];
        assert!(r.validate("Jarvis").is_err());
        r.days[6] = true;
        b.put(1, r.clone(), "Jarvis").unwrap();
        assert_eq!(b.items.len(), 2);
        for time in ["24:00", "-1:12", "07:60", "1:10", "10:05:03"] {
            assert_eq!(minute(time), None);
        }
        assert_eq!(minute("23:59"), Some(1439));
        let json = serde_json::to_string(&b).unwrap();
        assert_eq!(serde_json::from_str::<Book>(&json).unwrap(), b);
    }
    #[test]
    fn sequence_and_personalized_greeting() {
        let mut r = Routine::default();
        for b in Block::ALL[..6].iter() {
            r.toggle(*b);
        }
        assert!(r.validate("Jarvis").is_err());
        r.toggle(Block::Euro);
        r.toggle(Block::Greeting);
        assert_eq!(r.steps, [Block::Euro, Block::Greeting]);
        let t = Clock {
            date: 20260406,
            day: 0,
            minute: 450,
        };
        assert_eq!(Item::local(Block::Greeting, &r, t).value, "Bom dia, senhor");
        r.address.clear();
        assert_eq!(
            Item::local(Block::Greeting, &r, Clock { minute: 720, ..t }).value,
            "Boa tarde"
        );
        assert_eq!(Item::local(Block::Clock, &r, t).value, "07:30");
        assert_eq!(Clock { minute: 1080, ..t }.greeting(), "Boa noite");
    }
}
