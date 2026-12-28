//! Private stdio worker. Qwen3-TTS runs here so that driver failures and
//! cancellation do not bring down the panel or its local wake listener.
use anyhow::{Context, Result, ensure};
use libloading::os::windows::Library;
use sky_jarvis::qwen::{CODEC, PERSONAL, TALKER, check_models, directory, personal};
use std::{
    ffi::{CStr, CString, c_char, c_void},
    io::{self, BufRead, Write},
    ptr,
};
type Str = *const c_char;
type ContextPtr = *mut c_void;
type Chunk = unsafe extern "C" fn(*const f32, i32, *mut c_void) -> bool;

// qwentts.cpp f7e9ad5, src/qwen.h, QT_ABI_VERSION 6. Validate the exact
// upstream revision *before* passing any struct to its initializers.
#[repr(C)]
struct Init {
    abi: i32,
    talker: Str,
    codec: Str,
    fa: bool,
    clamp: bool,
    batch: i32,
    duration: f32,
    device: Str,
}
#[repr(C)]
struct Params {
    abi: i32,
    text: Str,
    lang: Str,
    instruct: Str,
    speaker: Str,
    reference: *const f32,
    len: i32,
    transcript: Str,
    seed: i64,
    limit: i32,
    temperature: f32,
    top_k: i32,
    top_p: f32,
    penalty: f32,
    sub_temp: f32,
    sub_k: i32,
    sub_p: f32,
    dump: Str,
    cancel: Option<unsafe extern "C" fn(*mut c_void) -> bool>,
    cancel_data: *mut c_void,
    chunk: Option<Chunk>,
    chunk_data: *mut c_void,
    embedding: *const f32,
    dim: i32,
    codes: *const i32,
    frames: i32,
}
#[repr(C)]
struct Audio {
    samples: *mut f32,
    count: i32,
    rate: i32,
    channels: i32,
}

struct Profile {
    transcript: CString,
    sampling: Option<personal::Sampling>,
    embedding: Vec<f32>,
    codes: Vec<i32>,
}
impl Profile {
    fn load(text: &CStr, speaker: &[u8], packed: &[u8]) -> Self {
        let embedding = speaker
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| f32::from_le_bytes(*c))
            .collect();
        // 16 little-endian 11-bit codebook values per 80 ms frame.
        assert_eq!(packed.len() % 22, 0);
        let mut codes = Vec::new();
        let (mut value, mut bits) = (0i32, 0);
        for b in packed {
            value |= i32::from(*b) << bits;
            bits += 8;
            if bits >= 11 {
                codes.push(value & 2047);
                value >>= 11;
                bits -= 11;
            }
        }
        Self {
            transcript: text.to_owned(),
            sampling: None,
            embedding,
            codes,
        }
    }
}
fn profiles() -> [Profile; PERSONAL] {
    [
Profile::load(c"Bom dia, senhor. Já organizei sua agenda e verifiquei a previsão do tempo. Tudo pronto para começar.",include_bytes!("../../voices/classic.spk"),include_bytes!("../../voices/classic.rvq")),
Profile::load(c"Bom dia, senhor. Já verifiquei seus compromissos. Está tudo sob controle, como de costume.",include_bytes!("../../voices/deep.spk"),include_bytes!("../../voices/deep.rvq")),
Profile::load(c"Bom dia, senhor. Os sistemas estão prontos e a sua agenda está em ordem. Por onde começamos?",include_bytes!("../../voices/direct.spk"),include_bytes!("../../voices/direct.rvq")),
    ]
}
// The runtime guarantees a live mono PCM slice for the duration of the
// callback. The completion marker is emitted separately after qt_synthesize.
unsafe extern "C" fn audio(samples: *const f32, n: i32, _data: *mut c_void) -> bool {
    if n == 0 {
        return true;
    }
    if samples.is_null() || !(1..=240000).contains(&n) {
        return false;
    }
    let bytes = unsafe { std::slice::from_raw_parts(samples.cast::<u8>(), n as usize * 4) };
    let mut out = io::stdout().lock();
    out.write_all(&n.to_le_bytes())
        .and_then(|_| out.write_all(bytes))
        .and_then(|_| out.flush())
        .is_ok()
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    if let Some(action) = args.next() {
        let dir = args.next().context("Informe a pasta do perfil.")?;
        if action == "--package-profile" {
            let output = args.next().context("Informe a pasta de destino.")?;
            ensure!(args.next().is_none(), "Comando inválido.");
            return personal::package(dir.as_ref(), output.as_ref());
        }
        ensure!(
            action == "--install-profile" && args.next().is_none(),
            "Comando inválido."
        );
        return personal::install(std::path::Path::new(&dir));
    }
    let dir = directory();
    check_models(&dir)?;
    let path = |name: &str| -> Result<CString> {
        Ok(CString::new(
            dir.join(name).to_str().context("Caminho inválido.")?,
        )?)
    };
    let talker = path(TALKER)?;
    let codec = path(CODEC)?;
    let file = std::env::current_exe()?.with_file_name("sky-qwen.dll");
    let voices = profiles();
    // Load only the packaged library and Windows system dependencies. Model
    // paths and profile buffers outlive the context and every blocking call.
    unsafe {
        let lib = Library::load_with_flags(file, 0x00000800)?;
        let version = lib.get::<unsafe extern "C" fn() -> Str>(b"qt_version\0")?;
        ensure!(
            CStr::from_ptr(version())
                .to_bytes()
                .starts_with(b"f7e9ad5 "),
            "Biblioteca incompatível."
        );
        let defaults = lib.get::<unsafe extern "C" fn(*mut Init)>(b"qt_init_default_params\0")?;
        let init = lib.get::<unsafe extern "C" fn(*const Init) -> ContextPtr>(b"qt_init\0")?;
        let params = lib.get::<unsafe extern "C" fn(*mut Params)>(b"qt_tts_default_params\0")?;
        let speak = lib.get::<unsafe extern "C" fn(ContextPtr, *const Params, *mut Audio) -> i32>(
            b"qt_synthesize\0",
        )?;
        let clear = lib.get::<unsafe extern "C" fn(*mut Audio)>(b"qt_audio_free\0")?;
        let free = lib.get::<unsafe extern "C" fn(ContextPtr)>(b"qt_free\0")?;
        let mut setup: Init = std::mem::zeroed();
        defaults(&mut setup);
        ensure!(setup.abi == 6, "ABI incompatível.");
        setup.talker = talker.as_ptr();
        setup.codec = codec.as_ptr();
        let ctx = init(&setup);
        ensure!(!ctx.is_null(), "Falha ao iniciar Qwen.");
        let result = (|| -> Result<()> {
            let mut input = io::stdin().lock();
            loop {
                let mut line = zeroize::Zeroizing::new(String::new());
                if input.read_line(&mut line)? == 0 {
                    return Ok(());
                }
                ensure!(line.len() <= 4096, "Trecho muito extenso.");
                let (index, s): (usize, String) = serde_json::from_str(&line)?;
                let mut custom;
                let profile = if index >= PERSONAL {
                    let data = personal::for_timbre(index)?;
                    let transcript = CString::new(data.transcript)?;
                    custom = Profile::load(&transcript, &data.speaker, &data.codes);
                    custom.sampling = Some(data.sampling);
                    &custom
                } else {
                    voices.get(index).context("Timbre indisponível.")?
                };
                let text = CString::new(s)?;
                let mut p: Params = std::mem::zeroed();
                params(&mut p);
                p.text = text.as_ptr();
                p.lang = c"portuguese".as_ptr();
                p.limit = 525;
                if let Some(s) = &profile.sampling {
                    p.seed = i64::from(s.seed);
                    p.temperature = s.temp;
                    p.sub_temp = s.sub_temp;
                } else {
                    p.seed = 794;
                    p.temperature = 0.72;
                }
                p.transcript = profile.transcript.as_ptr();
                p.embedding = profile.embedding.as_ptr();
                p.dim = profile.embedding.len() as i32;
                p.codes = profile.codes.as_ptr();
                p.frames = (profile.codes.len() / 16) as i32;
                p.chunk = Some(audio);
                p.chunk_data = ptr::null_mut();
                let mut out: Audio = std::mem::zeroed();
                let code = speak(ctx, &p, &mut out);
                clear(&mut out);
                ensure!(code == 0, "Falha de síntese ({code}).");
                let mut stdout = io::stdout().lock();
                stdout.write_all(&0u32.to_le_bytes())?;
                stdout.flush()?;
            }
        })();
        free(ctx);
        result
    }
}
