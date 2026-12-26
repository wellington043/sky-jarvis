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

pub(crate) fn normalized_phrase(text: &str, name: &str) -> String {
    let text = clean(text);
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
    words.join(" ")
}
pub fn classify(text: &str, name: &str) -> Command {
    let name = clean(name);
    if name.is_empty() {
        return Command::Other;
    }
    let phrase = normalized_phrase(text, &name);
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skip {
    Empty,
    MissingPrefix,
    Sensitive,
}

pub fn reading(input: &str, marked: bool) -> Result<String, Skip> {
    let mut text = input.trim();
    let mut prefix = false;
    if let Some((_, rest)) = text
        .split_once([':', '：'])
        .filter(|(head, _)| matches!(clean(head).as_str(), "voz" | "v0z"))
    {
        text = rest.trim();
        prefix = true;
    }
    let key = clean(text);
    if key.is_empty() {
        return Err(Skip::Empty);
    }
    if marked && !prefix {
        return Err(Skip::MissingPrefix);
    }
    if [
        "senha",
        "password",
        "chave de api",
        "chave da api",
        "api key",
        "token",
        "codigo de acesso",
        "codigo de verificacao",
        "cpf",
        "cartao de credito",
        "chave privada",
        "bearer ",
    ]
    .iter()
    .any(|word| key.contains(word))
        || text.chars().filter(char::is_ascii_digit).count() >= 11
        || text.split_whitespace().any(|word| {
            word.contains('@')
                || word.starts_with("sk-")
                || word.starts_with("ghp_")
                || word.starts_with("github_pat_")
                || (word.len() >= 28
                    && word
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '=')))
        })
    {
        return Err(Skip::Sensitive);
    }
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    Ok(line.chars().take(460).collect())
}
pub fn speakable(input: &str, marked: bool) -> Option<String> {
    reading(input, marked).ok()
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
