//! Local Qwen3-TTS. The GPU runtime lives in a dedicated, non-elevated
//! process. Its only transport is a private pair of inherited pipes.
use crate::{
    model,
    settings::{self, Settings},
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs,
    io::{Read, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        Mutex,
        mpsc::{self, Receiver, RecvTimeoutError},
    },
    time::{Duration, Instant},
};

pub mod personal;
pub const TIMBRES: [&str; 3] = ["Clássico", "Grave", "Direto"];
pub const PERSONAL: usize = TIMBRES.len();
// Preserve index 3 for existing DPAPI-protected profiles.
pub const JARVIS: usize = PERSONAL + 1;
pub const TALKER: &str = "qwen-talker-1.7b-base-Q8_0.gguf";
pub const CODEC: &str = "qwen-tokenizer-12hz-BF16.gguf";
const SOURCE: &str = "https://huggingface.co/Serveurperso/Qwen3-TTS-GGUF/resolve/b7ee2e8c7459c3bea99da23e3d178125a7d1713c";
const FILES: [(&str, u64, &str); 2] = [
    (
        TALKER,
        2079448256,
        "4b9a33a236908dd9435a42f7a396e38038329d053b704342a6413c08544c4fda",
    ),
    (
        CODEC,
        358980384,
        "cc04d7352ff4cb339435cdccf59cf38e6e92f3cf789bc94a6a1b467093bafa18",
    ),
];
pub fn directory() -> PathBuf {
    settings::home().join("models").join("qwen3-tts")
}
pub fn installed() -> bool {
    let dir = directory();
    FILES
        .iter()
        .all(|(name, len, _)| fs::metadata(dir.join(name)).is_ok_and(|f| f.len() == *len))
}
pub fn install(progress: impl Fn(f32)) -> Result<()> {
    model::download(&directory(), SOURCE, &FILES, progress)
}
pub fn check_models(dir: &Path) -> Result<()> {
    ensure!(
        FILES
            .iter()
            .all(|(file, size, hash)| model::valid(&dir.join(file), *size, hash)),
        "Modelo incompleto. Reinstale o Qwen3-TTS em Voz e leitura."
    );
    Ok(())
}
fn folder() -> Result<PathBuf> {
    let mut path = std::env::current_exe()?;
    path.pop();
    #[cfg(test)]
    if let Some(target) = path
        .ancestors()
        .find(|p| p.ends_with("release") || p.ends_with("debug"))
    {
        return Ok(target.to_owned());
    }
    Ok(path)
}
pub fn available() -> bool {
    folder().is_ok_and(|dir| {
        dir.join("sky-jarvis-voice.exe").is_file() && dir.join("sky-qwen.dll").is_file()
    })
}

// Short passages keep time-to-first-audio and the model's context bounded.
// Never split UTF-8 or drop a word when breaking very long answers.
fn chunks(mut input: &str) -> Vec<&str> {
    let mut parts = vec![];
    while let Some((limit, _)) = input.char_indices().nth(245) {
        let window = &input[..limit];
        let cut = window
            .char_indices()
            .rev()
            .find(|(i, c)| {
                *i >= 65
                    && matches!(c, '.' | '?' | '!' | '\n')
                    && input[*i + 1..].starts_with(char::is_whitespace)
            })
            .map(|(i, _)| i + 1)
            .or_else(|| window.rfind(char::is_whitespace).filter(|i| *i > 0))
            .unwrap_or(limit);
        let (s, rest) = input.split_at(cut);
        if !s.trim().is_empty() {
            parts.push(s)
        }
        input = rest;
    }
    if !input.trim().is_empty() {
        parts.push(input)
    }
    parts
}

fn read_frame(r: &mut impl Read) -> Result<Vec<f32>> {
    let mut header = [0; 4];
    r.read_exact(&mut header)?;
    let n = u32::from_le_bytes(header) as usize;
    ensure!(n <= 24000 * 10, "Bloco de voz inválido.");
    let mut raw = vec![0; n * 4];
    r.read_exact(&mut raw)?;
    let pcm: Vec<_> = raw
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    ensure!(
        pcm.iter().all(|s| s.is_finite()),
        "A voz local retornou áudio inválido."
    );
    Ok(pcm)
}

struct Worker {
    child: Child,
    tx: ChildStdin,
    rx: Receiver<Vec<f32>>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Worker {
    fn spawn() -> Result<Self> {
        ensure!(
            available(),
            "O componente de voz está ausente. Extraia o pacote completo do Sky Jarvis."
        );
        ensure!(
            installed(),
            "Baixe o modelo do Jarvis Offline em Voz e leitura."
        );
        let mut child = Command::new(folder()?.join("sky-jarvis-voice.exe"))
            .current_dir(folder()?)
            .creation_flags(0x08000000)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("Não foi possível iniciar o Jarvis Offline.")?;
        let tx = child.stdin.take().context("Falha no canal de texto.")?;
        let mut output = child.stdout.take().context("Falha no canal de áudio.")?;
        let (pcm, rx) = mpsc::sync_channel(8);
        std::thread::spawn(move || {
            while let Ok(block) = read_frame(&mut output) {
                if pcm.send(block).is_err() {
                    break;
                }
            }
        });
        Ok(Self { child, tx, rx })
    }
    fn speak(
        &mut self,
        text: &str,
        timbre: usize,
        current: impl Fn() -> bool,
        mut send: impl FnMut(&[f32]) -> Result<()>,
    ) -> Result<bool> {
        let normalized = zeroize::Zeroizing::new(spoken(text));
        for part in chunks(&normalized) {
            if !current() {
                return Ok(false);
            }
            let request = zeroize::Zeroizing::new(serde_json::to_vec(&(timbre, part.trim()))?);
            self.tx.write_all(&request)?;
            self.tx.write_all(b"\n")?;
            self.tx.flush()?;
            let mut last = Instant::now();
            let mut received = false;
            loop {
                if !current() {
                    return Ok(false);
                }
                match self.rx.recv_timeout(Duration::from_millis(25)) {
                    Ok(b) if b.is_empty() => {
                        ensure!(received, "O Qwen não retornou voz.");
                        break;
                    }
                    Ok(b) => {
                        send(&b)?;
                        received = true;
                        last = Instant::now();
                    }
                    Err(RecvTimeoutError::Timeout) => ensure!(
                        last.elapsed() < Duration::from_secs(90),
                        "O Jarvis Offline demorou demais. Verifique a GPU."
                    ),
                    Err(RecvTimeoutError::Disconnected) => bail!(
                        "O Jarvis Offline parou. Confira o modelo, a memória e o driver Vulkan."
                    ),
                }
            }
        }
        Ok(true)
    }
}
// Serialize access to the worker pipe, including the silent startup pass.
static STREAM: Mutex<()> = Mutex::new(());

// The panel only needs this short-lived lock. A stream borrows the worker
// while in flight and puts it back unless a release invalidated its generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadState {
    Idle,
    Loading,
    Ready,
    Failed,
}

struct Control {
    worker: Option<Worker>,
    generation: u64,
    state: LoadState,
}
static CONTROL: Mutex<Control> = Mutex::new(Control {
    worker: None,
    generation: 0,
    state: LoadState::Idle,
});

fn control() -> std::sync::MutexGuard<'static, Control> {
    CONTROL.lock().unwrap_or_else(|err| err.into_inner())
}

pub fn load_state() -> LoadState {
    control().state
}

pub fn release() {
    let mut ctl = control();
    ctl.generation = ctl.generation.wrapping_add(1);
    ctl.state = LoadState::Idle;
    // An active reader finishes its sentence and retires the worker itself.
    let retired = ctl.worker.take();
    drop(ctl);
    drop(retired);
}

fn should_prepare(prefs: &Settings) -> bool {
    prefs.qwen && !prefs.online && prefs.keep_warm && prefs.timbre <= JARVIS
}

/// Prime both the weights and the first Vulkan inference. PCM is drained to
/// the normal end marker without opening a sound device or a speech job.
pub fn preload(prefs: &Settings) {
    if !should_prepare(prefs) || !available() || !installed() {
        return;
    }
    let generation = control().generation;
    let timbre = prefs.timbre;
    std::thread::spawn(move || {
        let _ = run(
            "Olá.",
            timbre,
            true,
            Some(generation),
            || control().generation == generation,
            |_| Ok(()),
        );
    });
}

pub fn synthesize(
    text: &str,
    prefs: &Settings,
    current: impl Fn() -> bool,
    send: impl FnMut(&[f32]) -> Result<()>,
) -> Result<()> {
    ensure!(
        prefs.qwen && !prefs.online && prefs.timbre <= JARVIS,
        "Selecione um timbre do Jarvis Offline."
    );
    ensure!(
        !text.trim().is_empty() && !text.contains('\0'),
        "Texto de voz inválido."
    );
    run(text, prefs.timbre, prefs.keep_warm, None, current, send)
}

fn run(
    text: &str,
    timbre: usize,
    keep_warm: bool,
    preload: Option<u64>,
    current: impl Fn() -> bool,
    send: impl FnMut(&[f32]) -> Result<()>,
) -> Result<()> {
    if !current() {
        return Ok(());
    }
    // Remember a release even if it happens while a real request is
    // waiting for the warm-up. It may still play but must not retain VRAM.
    let requested = preload.unwrap_or_else(|| control().generation);
    // The first real request can win the race with startup. In either
    // order, start just one process and never mix the two PCM streams.
    let _stream = STREAM.lock().unwrap_or_else(|e| e.into_inner());
    if !current() {
        return Ok(());
    }
    let (generation, mut worker) = {
        let mut ctl = control();
        if preload.is_some_and(|ticket| ticket != ctl.generation) {
            return Ok(());
        }
        if ctl
            .worker
            .as_mut()
            .is_some_and(|w| !matches!(w.child.try_wait(), Ok(None)))
        {
            ctl.worker.take();
        }
        if ctl.worker.is_none() {
            ctl.state = LoadState::Loading;
        } else if preload.is_some() {
            return Ok(());
        }
        (ctl.generation, ctl.worker.take())
    };
    let result = (|| -> Result<bool> {
        if timbre >= PERSONAL {
            personal::for_timbre(timbre)?;
        }
        if worker.is_none() {
            worker = Some(Worker::spawn()?);
        }
        worker.as_mut().unwrap().speak(text, timbre, current, send)
    })();
    let mut ctl = control();
    if generation == ctl.generation {
        ctl.state = match &result {
            Ok(true) if keep_warm && requested == generation => {
                ctl.worker = worker;
                LoadState::Ready
            }
            Err(_) => LoadState::Failed,
            _ => LoadState::Idle,
        };
    }
    result.map(|_| ())
}

// Normalize HH:MM in speech only, keeping dates, IDs and HH:MM:SS intact.
fn spoken(s: &str) -> String {
    fn number(n: usize, hour: bool) -> String {
        const SMALL: [&str; 20] = [
            "zero",
            "um",
            "dois",
            "três",
            "quatro",
            "cinco",
            "seis",
            "sete",
            "oito",
            "nove",
            "dez",
            "onze",
            "doze",
            "treze",
            "quatorze",
            "quinze",
            "dezesseis",
            "dezessete",
            "dezoito",
            "dezenove",
        ];
        match n {
            1 if hour => "uma".into(),
            2 if hour => "duas".into(),
            0..=19 => SMALL[n].into(),
            _ => {
                let tens = ["vinte", "trinta", "quarenta", "cinquenta"][n / 10 - 2];
                if n.is_multiple_of(10) {
                    tens.into()
                } else {
                    format!("{tens} e {}", number(n % 10, hour))
                }
            }
        }
    }
    let mut out = String::new();
    let mut from = 0;
    for (colon, _) in s.match_indices(':') {
        let Some(start) = colon.checked_sub(2) else {
            continue;
        };
        let end = colon + 3;
        let Some(stamp) = s.get(start..end) else {
            continue;
        };
        let boundary = |c: char| c.is_alphanumeric() || c == ':' || c == '_' || c == '/';
        if start < from
            || s[..start].chars().next_back().is_some_and(boundary)
            || s[end..].chars().next().is_some_and(boundary)
        {
            continue;
        }
        let b = stamp.as_bytes();
        if ![b[0], b[1], b[3], b[4]].iter().all(u8::is_ascii_digit) {
            continue;
        }
        let pair = |a: u8, b: u8| usize::from((a - b'0') * 10 + b - b'0');
        let h = pair(b[0], b[1]);
        let m = pair(b[3], b[4]);
        if h > 23 || m > 59 {
            continue;
        }
        out.push_str(&s[from..start]);
        if h == 1 || h == 0 || (h == 12 && m == 0) {
            for (before, after) in [
                ("Agora são ", "Agora é "),
                ("Às ", if h == 12 { "Ao " } else { "À " }),
                ("às ", if h == 12 { "ao " } else { "à " }),
            ] {
                if out.ends_with(before) {
                    out.truncate(out.len() - before.len());
                    out.push_str(after);
                    break;
                }
            }
        }
        match h {
            0 => out.push_str("meia-noite"),
            1 => out.push_str("uma hora"),
            12 if m == 0 => out.push_str("meio-dia"),
            _ => out.push_str(&format!("{} horas", number(h, true))),
        }
        if m == 1 {
            out.push_str(" e um minuto")
        } else if m > 0 {
            out.push_str(&format!(" e {} minutos", number(m, false)))
        }
        from = end;
    }
    out.push_str(&s[from..]);
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn startup_requires_exclusive_offline_voice_and_memory_opt_in() {
        let mut p = Settings::default();
        assert!(!should_prepare(&p));
        p.online = true;
        assert!(!should_prepare(&p));
        p.qwen = true;
        assert!(!should_prepare(&p));
        p.online = false;
        p.timbre = PERSONAL;
        assert!(should_prepare(&p));
        p.keep_warm = false;
        assert!(!should_prepare(&p));
        p.keep_warm = true;
        p.timbre = JARVIS;
        assert!(should_prepare(&p));
        p.timbre = JARVIS + 1;
        assert!(!should_prepare(&p));
    }

    #[test]
    fn stale_startup_cannot_reload_after_release() {
        let stale = control().generation.wrapping_sub(1);
        run(
            "Olá.",
            0,
            true,
            Some(stale),
            || true,
            |_| panic!("áudio inesperado"),
        )
        .unwrap();
        assert!(control().worker.is_none());
    }

    #[test]
    #[ignore = "Requires installed Qwen weights and the release worker. Silent, no playback."]
    fn startup_preload_reuses_the_process_and_does_not_leak_audio() {
        let p = Settings {
            qwen: true,
            timbre: if personal::load().is_ok() {
                PERSONAL
            } else {
                0
            },
            ..Default::default()
        };
        assert!(installed() && available());
        let started = Instant::now();
        preload(&p);
        let dispatch = started.elapsed();
        assert!(dispatch < Duration::from_secs(1));
        while load_state() != LoadState::Ready {
            assert_ne!(load_state(), LoadState::Failed);
            assert!(started.elapsed() < Duration::from_secs(100));
            std::thread::sleep(Duration::from_millis(20));
        }
        let loaded = started.elapsed();
        let pid = || control().worker.as_ref().unwrap().child.id();
        let original = pid();
        preload(&p);
        let asked = Instant::now();
        let mut first = None;
        let mut samples = 0;
        synthesize(
            "Bom dia, senhor. Seus sistemas estão prontos.",
            &p,
            || true,
            |pcm| {
                first.get_or_insert(asked.elapsed());
                samples += pcm.len();
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(pid(), original);
        eprintln!(
            "timbre={} dispatch={dispatch:?} loading={loaded:?} first={:?} duration_ms={}",
            p.timbre,
            first.unwrap(),
            samples / 24
        );
        assert!((24000..240000).contains(&samples));
        release();
        assert_eq!(load_state(), LoadState::Idle);
        assert!(control().worker.is_none());
    }

    #[test]
    fn cuts_keep_text_in_order_across_long_and_unpunctuated_inputs() {
        for input in [
            "Olá! Um, dois. O céu está azul. ".repeat(35),
            "ç".repeat(590),
        ] {
            let pieces = chunks(&input);
            assert!(!pieces.is_empty());
            assert!(
                pieces
                    .iter()
                    .all(|v| v.chars().count() <= 245 && !v.trim().is_empty())
            );
            assert_eq!(pieces.concat(), input);
        }
    }
    #[test]
    fn invalid_or_partial_audio_cannot_reach_playback() {
        for bytes in [
            vec![0, 0],
            vec![2, 0, 0, 0, 255],
            vec![255, 255, 255, 127],
            vec![1, 0, 0, 0, 0, 0, 192, 127],
        ] {
            assert!(read_frame(&mut &bytes[..]).is_err());
        }
        assert_eq!(read_frame(&mut &b"\x01\0\0\0\0\0\0?"[..]).unwrap(), [0.5]);
        assert!(read_frame(&mut &b"\0\0\0\0"[..]).unwrap().is_empty());
    }
    #[test]
    fn unavailable_model_reports_an_error_and_never_falls_back_to_windows() {
        assert!(check_models(&std::env::temp_dir().join("sky-absent-qwen-model")).is_err());
    }

    #[test]
    #[ignore = "Requires the installed Qwen models, Vulkan, and the release worker. No playback."]
    fn offline_timbres_stream_without_speakers() {
        for timbre in [0, 1, 2, 0] {
            let p = Settings {
                qwen: true,
                timbre,
                ..Default::default()
            };
            let started = Instant::now();
            let mut frames = 0;
            let mut samples = Vec::new();
            let mut first = None;
            let phrase = "Bom dia, senhor. São oito horas e quinze minutos. A temperatura em São Paulo é de vinte e três graus.";
            synthesize(
                phrase,
                &p,
                || true,
                |pcm| {
                    first.get_or_insert(started.elapsed().as_millis());
                    frames += 1;
                    samples.extend_from_slice(pcm);
                    Ok(())
                },
            )
            .unwrap();
            eprintln!(
                "timbre={timbre} first_ms={} elapsed_ms={} duration_ms={} blocks={frames}",
                first.unwrap(),
                started.elapsed().as_millis(),
                samples.len() / 24
            );
            assert!(frames > 1);
            assert!(samples.len() >= 48000 && samples.len() <= 24_000 * 24);
            assert!(samples.iter().any(|s| s.abs() > 0.05));
        }

        // Releasing VRAM while a stream holds the worker lock must let the
        // current sentence complete without retaining the worker for the next.
        let p = Settings {
            qwen: true,
            ..Default::default()
        };
        let mut delivered = 0;
        synthesize(
            "Hoje é sexta-feira. Agora são 08:15.",
            &p,
            || true,
            |pcm| {
                if delivered == 0 {
                    release();
                }
                delivered += pcm.len();
                Ok(())
            },
        )
        .unwrap();
        assert!(delivered > 24000);
        assert!(control().worker.is_none());
    }

    #[test]
    fn speak_times_in_portuguese_without_changing_dates_or_ids() {
        assert_eq!(
            spoken("Hoje, 18/09. Agora são 08:15."),
            "Hoje, 18/09. Agora são oito horas e quinze minutos."
        );
        assert_eq!(
            spoken("Das 10:30 às 11:01."),
            "Das dez horas e trinta minutos às onze horas e um minuto."
        );
        assert_eq!(spoken("Agora são 01:00."), "Agora é uma hora.");
        assert_eq!(spoken("Agora são 00:00."), "Agora é meia-noite.");
        assert_eq!(spoken("Às 12:00, revisão."), "Ao meio-dia, revisão.");
        assert_eq!(
            spoken("ID A08:00 12:55:03, 27:39, 12:61. http://site:80"),
            "ID A08:00 12:55:03, 27:39, 12:61. http://site:80"
        );
    }
}
