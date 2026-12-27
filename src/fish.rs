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
pub(crate) type Audio = Box<dyn Read + Send + Sync>;
#[derive(Clone, Copy, Debug)]
pub(crate) enum Problem {
    Scope,
    Timeout,
    Dns,
    Connect,
    Io,
    Http(u16),
    Content,
    Empty,
    Proxy,
}
impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}
impl std::error::Error for Problem {}

pub(crate) fn transient(e: &anyhow::Error) -> bool {
    e.downcast_ref::<Problem>().is_some_and(|p| p.transient())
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
            ureq::Error::Status(403, r)
                if matches!(
                    r.header("x-fish-error-code"),
                    Some("insufficient_scope" | "api_key_scope_forbidden")
                ) =>
            {
                Self::Scope
            }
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
            Self::Scope => "Fish Audio · 403. Em Voz, salve uma chave com tts:write.",
            Self::Timeout => "A Fish Audio não enviou áudio a tempo.",
            Self::Dns => "Não foi possível localizar api.fish.audio. Verifique o DNS.",
            Self::Proxy => "O proxy bloqueou o acesso à Fish Audio.",
            Self::Connect => "Não foi possível estabelecer ou manter a conexão com a Fish Audio.",
            Self::Io => "A conexão com a Fish Audio foi interrompida.",
            Self::Content => "A Fish Audio retornou um formato de áudio inesperado.",
            Self::Empty => "A Fish Audio devolveu áudio vazio.",
            Self::Http(401) => "Confira a chave da API em Voz.",
            Self::Http(403) => "Confira as permissões da chave e da voz.",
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
    // Reuse each timeout profile's connection pool. Keep the TLS configuration and origin fixed.
    static AGENTS: [std::sync::OnceLock<ureq::Agent>; 2] =
        [const { std::sync::OnceLock::new() }; 2];
    let slot = &AGENTS[usize::from(attempt > 1)];
    if slot.get().is_none() {
        let client = crate::model::https()
            .map_err(|_| Problem::Connect)?
            .redirects(0)
            .timeout_connect(Duration::from_secs(5))
            .timeout_write(Duration::from_secs(5))
            .timeout_read(Duration::from_secs(if attempt == 1 { 7 } else { 9 }))
            .build();
        let _ = slot.set(client);
    }
    let client = slot.get().ok_or(Problem::Connect)?;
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
            return Err(anyhow::Error::new(failure)
                .context(format!("{failure} Áudio parcial, sem repetição.")));
        }
        if attempt == 2 || !failure.transient() {
            let suffix = if attempt == 2 {
                " Duas tentativas realizadas."
            } else {
                ""
            };
            return Err(anyhow::Error::new(failure).context(format!("{failure}{suffix}")));
        }
        if !send(Packet::Retry) {
            return Ok(());
        }
        delay();
    }
    Ok(())
}

type Fingerprint = [u8; 32];

struct Clip {
    id: Fingerprint,
    saved: std::time::Instant,
    pcm: Zeroizing<Vec<f32>>,
}

#[derive(Default)]
struct Cache {
    entries: std::collections::VecDeque<Clip>,
}
impl Cache {
    // 12 MiB at most per process. Never persist speech or the original text.
    const CAP: usize = 3 * 1024 * 1024;
    fn get(&mut self, id: Fingerprint) -> Option<Vec<f32>> {
        self.entries
            .retain(|v| v.saved.elapsed() < Duration::from_secs(1200));
        self.entries
            .iter()
            .find(|a| a.id == id)
            .map(|a| a.pcm.to_vec())
    }
    fn put(&mut self, id: Fingerprint, pcm: Zeroizing<Vec<f32>>) {
        if pcm.is_empty() || pcm.len() > Self::CAP {
            return;
        }
        let mut total = self.entries.iter().map(|e| e.pcm.len()).sum::<usize>() + pcm.len();
        while total > Self::CAP || self.entries.len() >= 24 {
            let Some(old) = self.entries.pop_front() else {
                break;
            };
            total -= old.pcm.len();
        }
        self.entries.push_back(Clip {
            id,
            saved: std::time::Instant::now(),
            pcm,
        });
    }
}

impl Credentials {
    fn cache_key(&self, text: &str) -> Fingerprint {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        h.update(self.key.as_bytes());
        h.update([0]);
        h.update(self.voice.as_bytes());
        h.update([0]);
        h.update(text.as_bytes());
        h.finalize().into()
    }
}

fn render(
    pool: &mut Cache,
    key: Option<Fingerprint>,
    open: impl FnMut(u32) -> std::result::Result<Audio, Problem>,
    mut send: impl FnMut(Packet) -> bool,
    live: impl Fn() -> bool,
    delay: impl Fn(),
) -> Result<()> {
    if !live() {
        return Ok(());
    }
    if let Some(id) = key
        && let Some(samples) = pool.get(id)
    {
        send(Packet::Pcm(samples));
        return Ok(());
    }
    let mut pcm = Zeroizing::new(Vec::new());
    let mut delivered = true;
    transfer(
        open,
        |p| {
            if key.is_some()
                && let Packet::Pcm(samples) = &p
            {
                pcm.extend_from_slice(samples);
            }
            delivered = send(p);
            delivered
        },
        &live,
        delay,
    )?;
    if delivered
        && live()
        && let Some(id) = key
    {
        pool.put(id, pcm);
    }
    Ok(())
}

// Serialize synthesis even when a previous card was skipped. The lock never
// covers playback and a queued request checks its cancellation before opening.
static POOL: std::sync::LazyLock<std::sync::Mutex<Cache>> =
    std::sync::LazyLock::new(Default::default);

pub(crate) struct RoutineAudio {
    pub downloaded: Arc<AtomicBool>,
    pub prepared: Option<Stream>,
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

pub(crate) fn stream(text: &str, reusable: bool) -> Result<Stream> {
    let credentials = match read(&settings::home().join(FILE))? {
        Some(saved) => saved,
        None => from_env()?,
    };
    let key = reusable.then(|| credentials.cache_key(text));
    let text = Zeroizing::new(text.to_owned());
    spawn_stream(key, move |n| request(&credentials, &text, n))
}

pub(crate) fn spawn_stream(
    key: Option<Fingerprint>,
    open: impl FnMut(u32) -> std::result::Result<Audio, Problem> + Send + 'static,
) -> Result<Stream> {
    // transfer() already caps decoded audio at 3 million samples. Coalesce
    // short reads into packets of at least 960 samples, plus a final tail.
    // A prefetched clip may have no consumer yet and must never block POOL.
    let (tx, packets) = mpsc::channel();

    let live = Arc::new(AtomicBool::new(true));
    let running = live.clone();
    std::thread::Builder::new()
        .name("fish-stream".into())
        .spawn(move || {
            let mut cache = POOL.lock().unwrap_or_else(|e| e.into_inner());
            let mut pending = Vec::new();
            let result = render(
                &mut cache,
                key,
                open,
                |packet| {
                    let Packet::Pcm(samples) = packet else {
                        return tx.send(packet).is_ok();
                    };
                    if pending.is_empty() && samples.len() >= 960 {
                        return tx.send(Packet::Pcm(samples)).is_ok();
                    }
                    pending.extend(samples);
                    pending.len() < 960
                        || tx.send(Packet::Pcm(std::mem::take(&mut pending))).is_ok()
                },
                || running.load(Ordering::Acquire),
                || std::thread::sleep(Duration::from_millis(350)),
            );
            drop(cache);
            if !pending.is_empty() && running.load(Ordering::Acquire) {
                let _ = tx.send(Packet::Pcm(pending));
            }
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

    #[test]
    fn permission_error_points_to_synthesis_and_never_retries() {
        let mut attempts = 0;
        let (_, r) = run(|_| {
            attempts += 1;
            let response =
                "HTTP/1.1 403 Forbidden\r\nx-fish-error-code: insufficient_scope\r\n\r\n"
                    .parse::<ureq::Response>()
                    .unwrap();
            Err(Problem::from_http(ureq::Error::Status(403, response)))
        });
        assert_eq!(attempts, 1);
        assert!(r.unwrap_err().to_string().contains("tts:write"));
    }

    #[test]
    fn a_broken_stream_keeps_the_cause_without_replaying() {
        struct Lost;
        impl Read for Lost {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::ErrorKind::TimedOut.into())
            }
        }
        let mut calls = 0;
        let (_, err) = run(|_| {
            calls += 1;
            Ok(Box::new(Cursor::new(vec![0, 32]).chain(Lost)))
        });
        assert_eq!(calls, 1);
        assert!(err.unwrap_err().to_string().contains("tempo"));
    }

    #[test]
    fn completed_public_card_reuses_only_the_same_voice_profile() {
        let mut pool = Cache::default();
        let mut calls = 0;
        let mut play = |key: &str, voice: &str, public: bool| {
            let c = Credentials::new(key, voice).unwrap();
            let mut audio = vec![];
            render(
                &mut pool,
                public.then(|| c.cache_key("Bom dia.")),
                |_| {
                    calls += 1;
                    Ok(Box::new(Cursor::new(vec![0u8, 64, 0, 128])))
                },
                |p| {
                    if let Packet::Pcm(samples) = p {
                        audio.extend(samples)
                    }
                    true
                },
                || true,
                || {},
            )
            .unwrap();
            assert_eq!(audio, vec![0.5, -1.0]);
        };
        play("demo-a", "v1", true);
        play("demo-a", "v1", true);
        play("demo-b", "v1", true);
        play("demo-b", "v2", true);
        play("demo-b", "v2", false);
        play("demo-b", "v2", false);
        assert_eq!(calls, 5);
    }

    #[test]
    fn partial_or_cancelled_audio_never_enters_cache() {
        let mut pool = Cache::default();
        for finish in [false, true] {
            let _ = render(
                &mut pool,
                Some([7; 32]),
                |_| {
                    Ok(Box::new(Cursor::new(if finish {
                        vec![0, 64, 1]
                    } else {
                        vec![0, 64]
                    })))
                },
                |_| finish,
                || true,
                || {},
            );
        }
        let mut samples = vec![];
        render(
            &mut pool,
            Some([7; 32]),
            |_| Ok(Box::new(Cursor::new(vec![0, 128]))),
            |p| {
                if let Packet::Pcm(s) = p {
                    samples.extend(s)
                }
                true
            },
            || true,
            || {},
        )
        .unwrap();
        assert_eq!(samples, vec![-1.]);
    }

    #[test]
    fn a_long_prepared_clip_releases_the_network_before_playback() {
        // 20 seconds of PCM, over 100 reads. The next voice job must not
        // depend on anybody draining a future card's playback queue.
        let (tx, done) = mpsc::channel();
        struct Eof(mpsc::Sender<()>);
        impl Read for Eof {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                let _ = self.0.send(());
                Ok(0)
            }
        }
        let upcoming = spawn_stream(None, move |_| {
            Ok(Box::new(
                Cursor::new(vec![0; 960_000]).chain(Eof(tx.clone())),
            ))
        })
        .unwrap();
        let mut sizes = vec![];
        done.recv_timeout(Duration::from_secs(2))
            .expect("unplayed prefetched audio stalled the network worker");
        while let Ok(p) = upcoming.packets.recv_timeout(Duration::from_secs(1)) {
            if let Packet::Pcm(v) = p {
                sizes.push(v.len());
            }
        }
        assert_eq!(sizes.iter().sum::<usize>(), 480000);
    }
    #[test]
    fn replay_uses_cached_samples_without_opening_a_connection() {
        use std::time::Instant;
        let key = Credentials::new("offline-profile", "synthetic")
            .unwrap()
            .cache_key("Bom dia.");
        let pcm: Vec<u8> = (0..120000i32)
            .flat_map(|i| (i as i16).to_le_bytes())
            .collect();
        let read_all = |stream: Stream| {
            let mut output = vec![];
            loop {
                match stream.packets.recv_timeout(Duration::from_secs(3)).unwrap() {
                    Packet::Pcm(samples) => output.extend(samples),
                    Packet::End(result) => {
                        result.unwrap();
                        return output;
                    }
                    Packet::Retry => panic!("unexpected retry"),
                }
            }
        };
        let cold = read_all(
            spawn_stream(Some(key), move |_| Ok(Box::new(Cursor::new(pcm.clone())))).unwrap(),
        );
        assert_eq!(cold.len(), 120000);
        let t = Instant::now();
        let warm =
            read_all(spawn_stream(Some(key), |_| panic!("unexpected network access")).unwrap());
        let elapsed = t.elapsed();
        assert_eq!(cold, warm);
        eprintln!("5 s synthetic PCM from memory in {elapsed:?}");
    }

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
