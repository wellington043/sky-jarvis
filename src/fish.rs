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
pub(crate) fn dpapi(bytes: &[u8], protect: bool) -> Result<Zeroizing<Vec<u8>>> {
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
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
type Audio = Box<dyn Read + Send + Sync>;
#[derive(Clone, Copy)]
enum Problem {
    Timeout,
    Dns,
    Connect,
    Io,
    Http(u16),
    Content,
    Empty,
    Proxy,
}
impl Problem {
    fn from_io(error: &std::io::Error) -> Self {
        use std::io::ErrorKind::*;
        match error.kind() {
            TimedOut | WouldBlock => Self::Timeout,
            ConnectionAborted | ConnectionRefused | ConnectionReset | BrokenPipe | NotConnected => {
                Self::Connect
            }
            _ => Self::Io,
        }
    }
    fn from_http(error: ureq::Error) -> Self {
        use std::error::Error;
        match error {
            ureq::Error::Status(code, _) => Self::Http(code),
            ureq::Error::Transport(error) => match error.kind() {
                ureq::ErrorKind::Dns => Self::Dns,
                ureq::ErrorKind::ProxyConnect
                | ureq::ErrorKind::ProxyUnauthorized
                | ureq::ErrorKind::InvalidProxyUrl => Self::Proxy,
                _ => error
                    .source()
                    .and_then(|s| s.downcast_ref::<std::io::Error>())
                    .map(Self::from_io)
                    .unwrap_or(Self::Connect),
            },
        }
    }
    fn transient(self) -> bool {
        matches!(
            self,
            Self::Timeout
                | Self::Connect
                | Self::Io
                | Self::Empty
                | Self::Http(408 | 500 | 502 | 503 | 504)
        )
    }
    fn message(self) -> String {
        let detail = match self {
            Self::Timeout => "A Fish Audio não enviou áudio a tempo.",
            Self::Dns => "Não foi possível localizar api.fish.audio. Verifique o DNS.",
            Self::Proxy => "O proxy bloqueou o acesso à Fish Audio.",
            Self::Connect => "Não foi possível estabelecer ou manter a conexão com a Fish Audio.",
            Self::Io => "A conexão com a Fish Audio foi interrompida.",
            Self::Content => "A Fish Audio retornou um formato de áudio inesperado.",
            Self::Empty => "A Fish Audio devolveu áudio vazio.",
            Self::Http(401 | 403) => "Confira a chave e o acesso à voz.",
            Self::Http(402) => "Confira o saldo da conta.",
            Self::Http(400 | 404 | 422) => "Confira o ID da voz e o modelo.",
            Self::Http(429) => "Limite de uso atingido. Aguarde antes de tentar novamente.",
            Self::Http(413) => "Texto longo demais para o modelo.",
            Self::Http(500..=599) => "O serviço está temporariamente indisponível.",
            Self::Http(_) => "O serviço recusou a solicitação.",
        };
        if let Self::Http(code) = self {
            format!("Fish Audio · HTTP {code}. {detail}")
        } else {
            detail.into()
        }
    }
}

fn request(
    credentials: &Credentials,
    text: &str,
    attempt: u32,
) -> std::result::Result<Audio, Problem> {
    let header = Zeroizing::new(format!("Bearer {}", credentials.key.as_str()));
    let client = crate::model::https()
        .map_err(|_| Problem::Connect)?
        .redirects(0)
        .timeout_connect(Duration::from_secs(6))
        .timeout_write(Duration::from_secs(6))
        .timeout_read(Duration::from_secs(if attempt == 1 { 6 } else { 18 }))
        .build();
    let response = client
        .post("https://api.fish.audio/v1/tts")
        .set("model", "s3-pro-free")
        .set("Authorization", &header)
        .set("Content-Type", "application/json")
        .set("Accept", "audio/pcm")
        .send_string(&credentials.request(text).to_string())
        .map_err(Problem::from_http)?;
    if response.status() != 200 {
        return Err(Problem::Http(response.status()));
    }
    if !matches!(
        response.content_type(),
        "audio/pcm" | "audio/x-pcm" | "audio/raw" | "application/octet-stream"
    ) {
        return Err(Problem::Content);
    }
    Ok(response.into_reader())
}

pub(crate) enum Packet {
    Retry,
    Pcm(Vec<f32>),
    End(Result<()>),
}

// The second attempt is only valid before we hand off the first PCM sample.
// An interrupted stream is never replayed over audio already heard.
fn transfer(
    mut open: impl FnMut(u32) -> std::result::Result<Audio, Problem>,
    mut send: impl FnMut(Packet) -> bool,
    live: impl Fn() -> bool,
    delay: impl Fn(),
) -> Result<()> {
    for attempt in 1..=2 {
        if !live() {
            return Ok(());
        }
        let mut started = false;
        let failure = match open(attempt) {
            Err(e) => e,
            Ok(mut source) => {
                let mut buf = [0; 8192];
                let (mut carry, mut total) = (0, 0);
                loop {
                    if !live() {
                        return Ok(());
                    }
                    match source.read(&mut buf[carry..]) {
                        Ok(0) if !started => break Problem::Empty,
                        Ok(0) if carry != 0 => break Problem::Io,
                        Ok(0) => return Ok(()),
                        Err(e) => break Problem::from_io(&e),
                        Ok(n) => {
                            total += n;
                            ensure!(total <= 6_000_000, "Resposta de áudio excedeu o limite.");
                            let end = n + carry;
                            let samples: Vec<_> = buf[..end]
                                .as_chunks::<2>()
                                .0
                                .iter()
                                .map(|b| i16::from_le_bytes(*b) as f32 / 32768.)
                                .collect();
                            carry = end % 2;
                            if carry == 1 {
                                buf[0] = buf[end - 1];
                            }
                            if !samples.is_empty() {
                                if !live() || !send(Packet::Pcm(samples)) {
                                    return Ok(());
                                }
                                started = true;
                            }
                        }
                    }
                }
            }
        };
        if !live() {
            return Ok(());
        }
        if started {
            bail!("A transmissão da Fish Audio parou durante a leitura. O trecho não foi repetido.")
        }
        if attempt == 2 || !failure.transient() {
            let suffix = if attempt == 2 {
                " Duas tentativas realizadas."
            } else {
                ""
            };
            bail!("{}{suffix}", failure.message());
        }
        if !send(Packet::Retry) {
            return Ok(());
        }
        delay();
    }
    Ok(())
}

pub(crate) struct Stream {
    pub packets: mpsc::Receiver<Packet>,
    live: Arc<AtomicBool>,
}
impl Drop for Stream {
    fn drop(&mut self) {
        self.live.store(false, Ordering::Release);
    }
}

pub(crate) fn stream(text: &str) -> Result<Stream> {
    let credentials = match read(&settings::home().join(FILE))? {
        Some(saved) => saved,
        None => from_env()?,
    };
    let (tx, packets) = mpsc::sync_channel(6);
    let live = Arc::new(AtomicBool::new(true));
    let running = live.clone();
    let text = text.to_owned();
    std::thread::Builder::new()
        .name("fish-stream".into())
        .spawn(move || {
            let result = transfer(
                |n| request(&credentials, &text, n),
                |packet| tx.send(packet).is_ok(),
                || running.load(Ordering::Acquire),
                || std::thread::sleep(Duration::from_millis(350)),
            );
            let _ = tx.send(Packet::End(result));
        })?;
    Ok(Stream { packets, live })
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
#[cfg(test)]
mod stream_tests {
    use super::*;
    use std::io::{self, Cursor};
    fn run<F>(open: F) -> (Vec<Packet>, Result<()>)
    where
        F: FnMut(u32) -> std::result::Result<Audio, Problem>,
    {
        let mut sent = vec![];
        let result = transfer(
            open,
            |p| {
                sent.push(p);
                true
            },
            || true,
            || {},
        );
        (sent, result)
    }
    #[test]
    fn first_byte_timeout_retries_once_and_keeps_odd_bytes() {
        let (packets, result) = run(|attempt| {
            if attempt == 1 {
                return Err(Problem::Timeout);
            }
            Ok(Box::new(
                Cursor::new(vec![0u8]).chain(Cursor::new(vec![64, 0, 128])),
            ))
        });
        result.unwrap();
        assert!(matches!(packets.first(), Some(Packet::Retry)));
        let audio: Vec<_> = packets
            .iter()
            .filter_map(|p| {
                if let Packet::Pcm(v) = p {
                    Some(v.as_slice())
                } else {
                    None
                }
            })
            .flatten()
            .copied()
            .collect();
        assert_eq!(audio, vec![0.5, -1.0]);
    }
    #[test]
    fn no_duplicate_audio_when_stream_breaks() {
        struct Broken;
        impl Read for Broken {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::ErrorKind::TimedOut.into())
            }
        }
        let mut count = 0;
        let (p, result) = run(|_| {
            count += 1;
            Ok(Box::new(Cursor::new(vec![0, 65]).chain(Broken)))
        });
        assert!(result.is_err());
        assert_eq!(count, 1);
        assert_eq!(p.len(), 1);
        assert!(matches!(p.first(), Some(Packet::Pcm(_))));
    }
    #[test]
    fn retry_budget_and_permanent_errors() {
        for (issue, expected) in [
            (Problem::Timeout, 2),
            (Problem::Http(503), 2),
            (Problem::Http(401), 1),
            (Problem::Http(429), 1),
            (Problem::Http(400), 1),
            (Problem::Http(402), 1),
            (Problem::Http(403), 1),
        ] {
            let mut count = 0;
            let (_, r) = run(|_| {
                count += 1;
                Err(issue)
            });
            assert!(r.is_err());
            assert_eq!(count, expected);
        }
    }
    #[test]
    fn cancelling_a_retry_prevents_a_new_request() {
        let live = std::cell::Cell::new(true);
        let mut count = 0;
        transfer(
            |_| {
                count += 1;
                Err(Problem::Timeout)
            },
            |_| true,
            || live.get(),
            || live.set(false),
        )
        .unwrap();
        assert_eq!(count, 1);
    }
    #[test]
    fn distinguishes_timeout_from_generic_io() {
        let err = ureq::Error::from(io::Error::from(io::ErrorKind::TimedOut));
        assert!(matches!(Problem::from_http(err), Problem::Timeout));
    }
}
