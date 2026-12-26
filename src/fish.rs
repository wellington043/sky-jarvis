//! Fish Audio settings are separate from preferences, screenshots and Git.
use crate::settings;
use anyhow::{Context, Result, bail, ensure};
use std::{env, fs, io::Read, path::Path, time::Duration};
use windows::{
    Win32::{
        Foundation::{HLOCAL, LocalFree},
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
    },
    core::PCWSTR,
};
use zeroize::{Zeroize, Zeroizing};

const FILE: &str = "fish.dat";
const READ_ERROR: &str =
    "Não consegui abrir a chave salva. Insira a chave novamente ou remova a configuração.";
const MISSING: &str = "Em Voz e leitura, insira a chave da Fish Audio e clique em Salvar.";

// The form receives only the state and reference. It never loads a saved key into a widget.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Missing,
    Saved,
    Environment,
    Unreadable,
}
pub fn status() -> (Source, String) {
    match read(&settings::home().join(FILE)) {
        Ok(Some(c)) => (Source::Saved, c.voice),
        Ok(None) => match from_env() {
            Ok(c) => (Source::Environment, c.voice),
            Err(_) => (Source::Missing, String::new()),
        },
        Err(_) => (Source::Unreadable, String::new()),
    }
}
pub fn save(key: &str, voice: &str) -> Result<()> {
    save_to(&settings::home().join(FILE), key, voice)
}
pub fn remove() -> Result<()> {
    remove_from(&settings::home().join(FILE))
}

struct Credentials {
    key: Zeroizing<String>,
    voice: String,
}
impl Credentials {
    fn new(key: &str, voice: &str) -> Result<Self> {
        let (key, voice) = (key.trim(), voice.trim());
        ensure!(!key.is_empty(), MISSING);
        ensure!(
            key.len() <= 2048 && key.bytes().all(|b| b.is_ascii_graphic()),
            "Cole apenas a chave da API, sem espaços nem o prefixo Bearer."
        );
        ensure!(
            voice.len() <= 128
                && voice
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')),
            "Use o ID da voz sem o endereço do site."
        );
        Ok(Self {
            key: Zeroizing::new(key.to_owned()),
            voice: voice.to_owned(),
        })
    }
    fn request(&self, text: &str) -> serde_json::Value {
        let mut body = serde_json::json!({"text":text,"format":"pcm","sample_rate":24000,"latency":"balanced","chunk_length":110});
        if !self.voice.is_empty() {
            body["reference_id"] = self.voice.as_str().into();
        }
        body
    }
}
fn from_env() -> Result<Credentials> {
    let key = Zeroizing::new(env::var("FISH_AUDIO_API_KEY").unwrap_or_default());
    Credentials::new(&key, &env::var("FISH_AUDIO_VOICE_ID").unwrap_or_default())
}

fn save_to(path: &Path, key: &str, voice: &str) -> Result<()> {
    let credentials = if key.is_empty() {
        let saved = read(path)?.context(MISSING)?;
        Credentials::new(&saved.key, voice)?
    } else {
        Credentials::new(key, voice)?
    };
    let payload = Zeroizing::new(serde_json::to_vec(&(
        credentials.key.as_str(),
        credentials.voice.as_str(),
    ))?);
    let sealed = dpapi(&payload, true).context("O Windows não conseguiu proteger a chave.")?;
    fs::create_dir_all(path.parent().context("Pasta indisponível.")?)?;
    settings::atomic(path, &sealed)
}
fn remove_from(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => bail!("Não consegui remover a configuração da Fish Audio."),
    }
}
fn read(path: &Path) -> Result<Option<Credentials>> {
    let file = match fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => bail!(READ_ERROR),
    };
    let mut data = vec![];
    file.take(16385)
        .read_to_end(&mut data)
        .context(READ_ERROR)?;
    ensure!((1..=16384).contains(&data.len()), READ_ERROR);
    let bytes = dpapi(&data, false).context(READ_ERROR)?;
    let (key, voice): (String, String) = serde_json::from_slice(&bytes).context(READ_ERROR)?;
    Ok(Some(Credentials::new(&Zeroizing::new(key), &voice)?))
}

// Current-user DPAPI only. Never write a plaintext fallback on failure.
fn dpapi(bytes: &[u8], protect: bool) -> Result<Zeroizing<Vec<u8>>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(bytes.len())?,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: DPAPI reads input synchronously and allocates the output with LocalAlloc.
    // The output stays exclusively owned here until it is wiped and freed.
    unsafe {
        if protect {
            CryptProtectData(
                &input,
                PCWSTR::null(),
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )?;
        } else {
            CryptUnprotectData(
                &input,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )?;
        }
        ensure!(!out.pbData.is_null(), READ_ERROR);
        let buf = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let copy = Zeroizing::new(buf.to_vec());
        buf.zeroize();
        let _ = LocalFree(Some(HLOCAL(out.pbData.cast())));
        Ok(copy)
    }
}
pub(crate) fn synthesize(text: &str) -> Result<Box<dyn Read + Send + Sync>> {
    let c = match read(&settings::home().join(FILE))? {
        Some(saved) => saved,
        None => from_env()?,
    };
    let header = Zeroizing::new(format!("Bearer {}", c.key.as_str()));
    let response = crate::model::https()?
        .redirects(0)
        .timeout_read(Duration::from_secs(10))
        .build()
        .post("https://api.fish.audio/v1/tts")
        .set("model", "s3-pro-free")
        .set("Authorization", &header)
        .set("Content-Type", "application/json")
        .set("Accept", "audio/pcm")
        .send_string(&c.request(text).to_string())
        .map_err(|err| {
            anyhow::anyhow!(match err {
                ureq::Error::Status(401 | 403, _) =>
                    "A Fish Audio recusou a chave ou a permissão da conta.",
                ureq::Error::Status(402, _) => "Confira o saldo da conta Fish Audio.",
                ureq::Error::Status(400 | 404 | 422, _) =>
                    "A Fish Audio recusou a solicitação. Confira o ID da voz.",
                ureq::Error::Status(429, _) =>
                    "Limite de solicitações da Fish Audio atingido. Tente mais tarde.",
                _ => "Falha na comunicação com a Fish Audio. Confira sua conexão.",
            })
        })?;
    ensure!(
        matches!(
            response.content_type(),
            "audio/pcm" | "audio/x-pcm" | "audio/raw" | "application/octet-stream"
        ),
        "A Fish Audio não retornou PCM."
    );
    Ok(response.into_reader())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn store_replace_and_erase_fish_profile() -> Result<()> {
        let dir = std::env::temp_dir().join(format!(
            "sky-jarvis-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        let file = dir.join(FILE);
        let key = "fake-key-for-local-test";
        assert!(read(&file)?.is_none());
        assert!(save_to(&file, "", "").is_err());
        save_to(&file, key, "voice_001")?;
        let bytes = std::fs::read(&file)?;
        assert!(!bytes.windows(key.len()).any(|buf| buf == key.as_bytes()));
        assert_eq!(read(&file)?.unwrap().voice, "voice_001");
        save_to(&file, "", "other-voice")?;
        assert!(read(&file)?.unwrap().key.as_str() == key);
        assert!(save_to(&file, "invalid\nheader", "").is_err());
        assert_eq!(read(&file)?.unwrap().voice, "other-voice");
        save_to(&file, "new-example-key", "")?;
        let saved = read(&file)?.unwrap();
        assert!(saved.key.as_str() == "new-example-key");
        assert!(saved.voice.is_empty());
        std::fs::write(&file, b"not protected")?;
        assert!(read(&file).is_err());
        remove_from(&file)?;
        assert!(read(&file)?.is_none());
        std::fs::remove_dir(dir)?;
        Ok(())
    }

    #[test]
    fn only_voice_id_goes_in_the_request_body() -> Result<()> {
        let c = Credentials::new("  example-api-key  ", " voice_001 ")?;
        assert!(c.key.as_str() == "example-api-key");
        let body = c.request("Olá");
        assert_eq!(body["reference_id"], "voice_001");
        assert!(!body.to_string().contains("example-api-key"));
        let defaults = Credentials::new("example-api-key", "")?;
        assert!(defaults.request("Olá").get("reference_id").is_none());
        assert!(Credentials::new("Bearer example", "").is_err());
        assert!(Credentials::new("example", "https://example.com/voice").is_err());
        assert!(Credentials::new("  ", "voice").is_err());
        Ok(())
    }
}
