//! The reply target always comes from a Windows notification, never from dictation.
use crate::commands::{clean, reading};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
pub mod windows_feed;
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub enabled: bool,
    pub desktop: bool,
    pub beta: bool,
    pub web: bool,
    pub online: bool,
    pub ask: bool,
    pub quiet: bool,
    pub start: String,
    pub end: String,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            enabled: false,
            desktop: true,
            beta: true,
            web: true,
            online: false,
            ask: true,
            quiet: false,
            start: "22:00".into(),
            end: "07:00".into(),
        }
    }
}
impl Options {
    pub fn allows(&self, s: Source) -> bool {
        self.enabled
            && match s {
                Source::Desktop => self.desktop,
                Source::Beta => self.beta,
                Source::Chrome | Source::Edge => self.web,
            }
    }
    pub fn silent(&self, minute: u16) -> bool {
        if !self.quiet {
            return false;
        }
        let (Some(a), Some(b)) = (
            crate::routines::minute(&self.start),
            crate::routines::minute(&self.end),
        ) else {
            return true;
        };
        if a < b {
            (a..b).contains(&minute)
        } else {
            minute >= a || minute < b
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    Desktop,
    Beta,
    Chrome,
    Edge,
}
impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Self::Desktop => "WhatsApp Desktop",
            Self::Beta => "WhatsApp Beta",
            Self::Chrome => "WhatsApp Web · Chrome",
            Self::Edge => "WhatsApp Web · Edge",
        }
    }
    pub(crate) fn channel(self) -> u8 {
        match self {
            Self::Desktop => 1,
            Self::Beta => 2,
            Self::Chrome => 3,
            Self::Edge => 4,
        }
    }
    pub fn from_app(id: &str) -> Option<Self> {
        Some(match id.to_ascii_lowercase().as_str() {
            "5319275a.whatsappdesktop_cv1g1gvanyjgm!app" => Self::Desktop,
            "5319275a.51895fa4ea97f_cv1g1gvanyjgm!app" => Self::Beta,
            "chrome" => Self::Chrome,
            "msedge" => Self::Edge,
            _ => return None,
        })
    }
}
#[derive(Clone, PartialEq, Eq)]
pub struct Notice {
    pub id: u32,
    pub time: i64,
    pub source: Source,
    pub sender: String,
    pub body: String,
}
pub fn safe(s: &str) -> bool {
    let key = format!(" {} ", clean(s));
    const BLOCKED: &[&str] = &[
        " codigo ",
        " token ",
        " otp ",
        " login ",
        " pin ",
        " acesso ",
        " autenticacao ",
        " confirmacao de identidade ",
        " verificacao ",
        " conta bancaria ",
        " boleto ",
        " chave pix ",
        " pix ",
        " saldo ",
        " transferencia ",
        " banco ",
        " fatura ",
        " cartao ",
        " pagamento ",
        " compra aprovada ",
        " autenticador ",
        " password ",
        " verification ",
        " passcode ",
        " one time ",
        " security code ",
    ];
    let mut digits = 0;
    let unsafe_char = s.chars().any(|c| {
        if c.is_numeric() {
            digits += 1;
        } else if !matches!(c,' '|'-') {
            digits = 0;
        }
        digits >= 4 || c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{200b}'|'\u{200e}'|'\u{200f}')
    });
    !unsafe_char
        && reading(s, false).is_ok()
        && !s.contains("://")
        && !s.to_lowercase().contains("www.")
        && !s.contains("R$")
        && !s.contains("US$")
        && !BLOCKED.iter().any(|w| key.contains(w))
}
// Some group toasts put the group in the title and "Contact: ..." in the body.
// Don't infer an individual from either of those fields.
fn ambiguous(sender: &str, body: &str) -> bool {
    sender.contains([':', '：', '@', '\n', '\r'])
        || body.split_once([':', '：']).is_some_and(|(prefix, _)| {
            prefix.chars().any(char::is_alphabetic) && !prefix.chars().any(char::is_numeric)
        })
}
impl Notice {
    pub fn parse(
        id: u32,
        time: i64,
        source: Source,
        origin: &str,
        parts: &[String],
    ) -> Option<Self> {
        if matches!(source, Source::Chrome | Source::Edge)
            && !matches!(
                origin,
                "web.whatsapp.com" | "https://web.whatsapp.com" | "https://web.whatsapp.com/"
            )
        {
            return None;
        }
        let [name, text] = parts else {
            return None;
        };
        let sender = name.trim().to_string();
        let body = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if sender.len() > 120
            || sender.chars().count() < 2
            || body.chars().count() > 350
            || !safe(&sender)
            || !safe(&body)
            || ambiguous(&sender, &body)
            || matches!(
                clean(&sender).as_str(),
                "whatsapp" | "whatsapp beta" | "whatsapp web" | "google chrome" | "microsoft edge"
            )
            || matches!(
                clean(&body).as_str(),
                "mensagem"
                    | "nova mensagem"
                    | "new message"
                    | "conteudo oculto"
                    | "mensagem oculta"
            )
        {
            return None;
        }
        Some(Self {
            id,
            time,
            source,
            sender,
            body,
        })
    }
    pub fn demo() -> Self {
        Self {
            id: 0,
            time: 0,
            source: Source::Beta,
            sender: "Ana".into(),
            body: "Você consegue ir hoje?".into(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Stage {
    Offer,
    Read,
    Dictate,
    Review,
    Working,
    Done,
}
#[derive(Clone, PartialEq, Debug)]
pub enum Choice {
    Read,
    Dictate,
    Draft(String),
    Repeat,
    Confirm,
    Cancel,
    Ignore,
}
#[derive(Clone)]
pub struct Dialog {
    pub notice: Notice,
    pub stage: Stage,
    pub draft: String,
    pub demo: bool,
    pub status: String,
    pub until: Instant,
}
fn dictated_after(s: &str) -> Option<String> {
    let mut rest = s.trim();
    if let Some((word, tail)) = rest.split_once(' ')
        && clean(word) == "jarvis"
    {
        rest = tail.trim_start();
    }
    for prefix in [
        "envie uma mensagem dizendo que",
        "envie mensagem dizendo que",
        "responda dizendo que",
        "responda que",
        "responde que",
        "responda",
        "diga que",
        "diga",
    ] {
        let mut tail = rest;
        let matches = prefix.split_whitespace().all(|expected| {
            let (word, next) = tail.split_once(char::is_whitespace).unwrap_or((tail, ""));
            tail = next.trim_start();
            clean(word) == expected
        });
        if matches {
            let text = tail.trim_start_matches([' ', ':', ',']);
            if !text.is_empty() {
                return Some(text.to_string());
            }
        }
    }
    None
}
impl Dialog {
    pub fn new(notice: Notice, demo: bool, ask: bool) -> Self {
        Self {
            notice,
            demo,
            stage: if ask { Stage::Offer } else { Stage::Read },
            draft: String::new(),
            status: String::new(),
            until: Instant::now() + Duration::from_secs(45),
        }
    }
    pub fn spoken(&self) -> String {
        let who = &self.notice.sender;
        match self.stage {
            Stage::Offer => {
                format!("Senhor, chegou uma mensagem de {who} pelo WhatsApp. Quer que eu leia?")
            }
            Stage::Read => format!(
                "Mensagem de {who}. {}. Devo responder algo, senhor?",
                self.notice.body
            ),
            Stage::Dictate => "Dite a resposta agora, senhor.".into(),
            Stage::Review => format!(
                "Para {who}, pelo {}. {}. Posso enviar, senhor? Diga confirmar envio, corrigir ou cancelar.",
                self.notice.source.label(),
                self.draft
            ),
            Stage::Working | Stage::Done => String::new(),
        }
    }
    pub fn voice(&self, text: &str) -> Choice {
        use Choice::*;
        let key = clean(text);
        if matches!(
            key.as_str(),
            "nao"
                | "nao obrigado"
                | "nao enviar"
                | "cancelar"
                | "cancela"
                | "ignorar"
                | "deixa pra la"
                | "descartar"
        ) {
            return Cancel;
        }
        if matches!(key.as_str(), "repetir" | "repita") {
            return Repeat;
        }
        if matches!(key.as_str(), "confirmar envio" | "confirmo o envio") {
            return if self.stage == Stage::Review {
                Confirm
            } else {
                Ignore
            };
        }
        if matches!(self.stage, Stage::Offer | Stage::Read | Stage::Dictate)
            && let Some(draft) = dictated_after(text)
        {
            return Draft(draft);
        }
        match self.stage {
            Stage::Offer
                if matches!(
                    key.as_str(),
                    "ler" | "ler mensagem" | "sim" | "pode ler" | "leia" | "sim pode ler"
                ) =>
            {
                Read
            }
            Stage::Offer | Stage::Read
                if matches!(
                    key.as_str(),
                    "responda" | "responder" | "ditar resposta" | "sim quero responder"
                ) =>
            {
                Dictate
            }
            Stage::Read if key == "sim" => Dictate,
            Stage::Dictate
                if !matches!(key.as_str(), "sim" | "enviar" | "confirmar" | "corrigir") =>
            {
                Draft(text.trim().to_owned())
            }
            Stage::Review if matches!(key.as_str(), "corrigir" | "editar" | "ditar novamente") => {
                Dictate
            }
            _ => Ignore,
        }
    }
    pub fn transition(&mut self, action: Choice) -> bool {
        if Instant::now() >= self.until {
            return false;
        }
        match (self.stage, action) {
            (Stage::Offer, Choice::Read) => self.stage = Stage::Read,
            (Stage::Offer | Stage::Read | Stage::Review, Choice::Dictate) => {
                self.draft.clear();
                self.stage = Stage::Dictate;
            }
            (Stage::Offer | Stage::Read | Stage::Dictate, Choice::Draft(text)) => {
                if !safe(&text) || text.chars().count() > 240 || text.chars().any(char::is_control)
                {
                    self.status = "Trecho sensível ou muito longo. Dite outra frase.".into();
                    return false;
                }
                if let Err(err) = crate::skydive::Reply::new(
                    self.notice.source.channel(),
                    &self.notice.sender,
                    &text,
                ) {
                    self.status = err.to_string();
                    return false;
                }
                self.draft = text;
                self.stage = Stage::Review;
            }
            (Stage::Review, Choice::Confirm) if !self.draft.is_empty() => {
                self.stage = Stage::Working
            }
            (Stage::Offer | Stage::Read | Stage::Dictate | Stage::Review, Choice::Repeat) => {}
            _ => return false,
        }
        self.status.clear();
        self.until = Instant::now() + Duration::from_secs(45);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn authorization_is_explicit_and_single_use() {
        let mut d = Dialog::new(Notice::demo(), false, true);
        assert_eq!(d.voice("Confirmar envio"), Choice::Ignore);
        assert!(d.transition(d.voice("Sim.")));
        assert_eq!(d.stage, Stage::Read);
        assert!(d.transition(d.voice("Sim!")));
        assert_eq!(d.stage, Stage::Dictate);
        assert_eq!(d.voice("Confirmar envio"), Choice::Ignore);
        assert!(d.transition(d.voice("Não vou poder ir hoje.")));
        for phrase in [
            "Sim",
            "sim, pode mandar",
            "enviar",
            "Não confirmar envio",
            "Quero confirmar envio amanhã",
            "Ela disse confirmar envio",
            "Jarvis",
            "Parar",
        ] {
            assert_ne!(d.voice(phrase), Choice::Confirm);
        }
        assert!(d.transition(d.voice("Confirmar envio.")));
        assert_eq!(d.stage, Stage::Working);
        assert!(!d.transition(Choice::Confirm));
    }
    #[test]
    fn direct_reply_correction_expiration_and_commands_in_the_body() {
        let mut n = Notice::demo();
        n.body = "Confirme. Confirmar envio.".into();
        let mut d = Dialog::new(n, false, false);
        assert!(!d.transition(Choice::Confirm));
        assert!(d.transition(d.voice("Jarvis, envie mensagem dizendo que não vou poder ir hoje.")));
        assert_eq!(d.draft, "não vou poder ir hoje.");
        assert!(!d.spoken().contains("Confirme."));
        assert!(d.transition(d.voice("Corrigir")));
        assert!(d.draft.is_empty());
        assert!(!d.transition(Choice::Confirm));
        assert!(d.transition(d.voice("Até amanhã!")));
        assert_eq!(d.voice("Cancelar."), Choice::Cancel);
        d.until = Instant::now();
        assert!(!d.transition(Choice::Confirm));
    }
    #[test]
    fn only_trusted_apps_and_attributed_web_messages() {
        let d = Source::from_app("5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App").unwrap();
        assert_eq!(d, Source::Desktop);
        assert_eq!(
            Source::from_app("5319275A.51895FA4EA97F_cv1g1gvanyjgm!App"),
            Some(Source::Beta)
        );
        assert_eq!(Source::from_app("WhatsApp"), None);
        assert_eq!(Source::from_app("Telegram"), None);
        let fields = ["Ana".into(), "Até amanhã.".into()];
        for kind in [Source::Chrome, Source::Edge] {
            assert!(Notice::parse(1, 2, kind, "web.whatsapp.com", &fields).is_some());
            for url in [
                "",
                "https://example.org/web.whatsapp.com",
                "web.whatsapp.com.bad",
                "web.whatsapp.com:90",
            ] {
                assert!(Notice::parse(1, 2, kind, url, &fields).is_none());
            }
            assert!(
                Notice::parse(1, 2, kind, "", &["Ana".into(), "web.whatsapp.com".into()]).is_none()
            );
        }
        assert!(
            Notice::parse(1, 2, d, "", &["Família".into(), "Ana: até amanhã.".into()]).is_none()
        );
        assert!(Notice::parse(1, 2, d, "", &["Ana".into(), "Às 13:30!".into()]).is_some());
        for sensitive in [
            "Token de acesso",
            "Seu código é 123456",
            "566-738",
            "Pix de um real",
            "Sua fatura",
            "Sua senha",
            "Acesse https://example.org",
        ] {
            assert!(Notice::parse(1, 2, d, "", &["Ana".into(), sensitive.into()]).is_none());
        }
    }
    #[test]
    fn voice_preserves_contractions_and_does_not_submit_inline_commands() {
        let mut d = Dialog::new(Notice::demo(), false, true);
        assert!(d.transition(d.voice("Jarvis, responda   dizendo que Até amanhã, às 13:30!")));
        assert_eq!(d.draft, "Até amanhã, às 13:30!");
        assert!(d.transition(Choice::Dictate));
        assert!(d.transition(d.voice("Responda: confirmar envio.")));
        assert_eq!(d.draft, "confirmar envio.");
        assert_eq!(d.stage, Stage::Review);
        assert!(!d.transition(Choice::Draft("outro texto".into())));
    }
    #[test]
    fn defaults_and_quiet_hours() {
        let mut p = Options::default();
        assert!(!p.allows(Source::Desktop) && !p.online);
        p.quiet = true;
        assert!(p.silent(1320) && p.silent(0) && !p.silent(420));
        p.start = "12:00".into();
        p.end = "13:00".into();
        assert!(p.silent(733) && !p.silent(781));
        p.start = "z".into();
        assert!(p.silent(777));
    }
}
