use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Wake,
    Mute,
    Other,
}

impl Command {
    /// A test or training session must never control another application.
    pub fn allowed(self, live: bool, playing: bool) -> Self {
        if !live || (playing && self != Self::Mute) {
            Self::Other
        } else {
            self
        }
    }
}

pub fn clean(value: &str) -> String {
    value
        .nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn classify(text: &str, name: &str) -> Command {
    let text = clean(text);
    let name = clean(name);
    if name.is_empty() {
        return Command::Other;
    }
    let mut words: Vec<_> = text.split_whitespace().collect();
    if name == "jarvis" {
        for word in &mut words {
            if matches!(
                *word,
                "javis" | "jervis" | "djarvis" | "jarves" | "jarviz" | "djavis"
            ) {
                *word = "jarvis";
            }
        }
    }
    let phrase = words.join(" ");
    if matches!(
        phrase.as_str(),
        "parar" | "pare de ouvir" | "pare de escutar"
    ) {
        return Command::Mute;
    }
    let mut rest = phrase.as_str();
    if let Some(tail) = phrase.strip_prefix(&name).and_then(|s| s.strip_prefix(' ')) {
        rest = tail;
    } else if let Some(head) = phrase.strip_suffix(&name).and_then(|s| s.strip_suffix(' ')) {
        rest = head;
    }
    if rest != phrase
        && matches!(
            rest,
            "pare"
                | "para"
                | "parar"
                | "chega"
                | "tchau"
                | "encerrar"
                | "pode descansar"
                | "pare de ouvir"
                | "pare de escutar"
                | "parar de ouvir"
                | "silenciar"
        )
    {
        return Command::Mute;
    }
    if phrase == name
        || phrase == format!("{name} esta ai")
        || ["ei", "oi", "hey", "ola"]
            .iter()
            .any(|s| phrase == format!("{s} {name}"))
    {
        return Command::Wake;
    }
    Command::Other
}

pub fn speakable(input: &str, marked: bool) -> Option<String> {
    let mut text = input.trim();
    if let Some((_, rest)) = text
        .split_once(':')
        .filter(|(head, _)| matches!(clean(head).as_str(), "voz" | "v0z"))
    {
        text = rest.trim();
    } else if marked {
        return None;
    }
    let key = clean(text);
    if key.is_empty()
        || [
            "senha",
            "chave de api",
            "token",
            "codigo de acesso",
            "codigo de verificacao",
            "cpf",
        ]
        .iter()
        .any(|word| key.contains(word))
        || text.chars().filter(char::is_ascii_digit).count() >= 11
    {
        return None;
    }
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    Some(line.chars().take(460).collect())
}

/// Never read the same prefix twice when an answer grows on screen.
pub fn stable(previous: &str, next: &str) -> Option<String> {
    if clean(previous) == clean(next) {
        return None;
    }
    let text = next
        .strip_prefix(previous)
        .filter(|tail| tail.starts_with(char::is_whitespace))
        .unwrap_or(next);
    (!text.trim().is_empty()).then(|| text.trim().to_owned())
}
