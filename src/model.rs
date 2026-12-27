//! Parakeet TDT v3, CPU, 16 kHz. Model weights are never bundled with the app.
use crate::settings::home;
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use sherpa_onnx::{OfflineRecognizer, OfflineRecognizerConfig, OfflineTransducerModelConfig};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

const BASE: &str = "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/resolve/ed5d745623472f97cfc2e6c2916ee248798fc5a8";
const FILES: [(&str, u64, &str); 4] = [
    (
        "tokens.txt",
        93939,
        "d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d",
    ),
    (
        "decoder.int8.onnx",
        11845274,
        "0222a86147299d4dee90edf95b6d13827edb42ad8b7c9cf0b2582f030937c0b5",
    ),
    (
        "joiner.int8.onnx",
        6355277,
        "cbd02f3696e9944970111fb439d9c3fd365a80374565f13f2b9c7007d253fc98",
    ),
    (
        "encoder.int8.onnx",
        652282294,
        "1afbe69c1ffdabee94755f42e4daf1d93549131a3da11356bda84fcef0f2c479",
    ),
];
pub fn directory() -> PathBuf {
    home().join("models").join("parakeet-v3")
}
pub fn installed() -> bool {
    FILES
        .iter()
        .all(|(file, size, _)| fs::metadata(directory().join(file)).is_ok_and(|m| m.len() == *size))
}
pub(crate) fn valid(path: &Path, size: u64, digest: &str) -> bool {
    let Ok(mut f) = fs::File::open(path) else {
        return false;
    };
    if !f.metadata().is_ok_and(|m| m.len() == size) {
        return false;
    }
    let mut hash = Sha256::new();
    std::io::copy(&mut f, &mut hash).is_ok() && format!("{:x}", hash.finalize()) == digest
}
pub fn https() -> Result<ureq::AgentBuilder> {
    Ok(ureq::AgentBuilder::new()
        .https_only(true)
        .tls_connector(Arc::new(native_tls::TlsConnector::new()?))
        .timeout_connect(Duration::from_secs(12))
        .timeout_read(Duration::from_secs(40)))
}
pub fn install(progress: impl Fn(f32)) -> Result<()> {
    download(&directory(), BASE, &FILES, progress)
}

pub(crate) fn download(
    dir: &Path,
    source: &str,
    files: &[(&str, u64, &str)],
    progress: impl Fn(f32),
) -> Result<()> {
    fs::create_dir_all(dir)?;
    let total = files.iter().map(|f| f.1).sum::<u64>();
    let mut done = 0;
    let client = https()?.redirects(6).build();
    for &(name, size, digest) in files {
        let path = dir.join(name);
        if !valid(&path, size, digest) {
            let tmp = dir.join(format!("{name}.partial"));
            let url = format!("{source}/{name}");
            let mut stream = client
                .get(&url)
                .call()
                .map_err(|_| anyhow::anyhow!("Falha ao baixar {name}. Confira a conexão."))?
                .into_reader();
            let mut out = fs::File::create(&tmp)?;
            let mut buf = vec![0; 128 * 1024];
            let mut bytes = 0;
            loop {
                let n = stream.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                bytes += n as u64;
                ensure!(bytes <= size, "Tamanho inválido no download.");
                out.write_all(&buf[..n])?;
                progress((done + bytes) as f32 / total as f32);
            }
            drop(out);
            if !valid(&tmp, size, digest) {
                let _ = fs::remove_file(tmp);
                anyhow::bail!("Arquivo incompleto ou inválido. Tente novamente.");
            }
            fs::rename(tmp, path)?;
        }
        done += size;
        progress(done as f32 / total as f32);
    }
    Ok(())
}

// Windows can otherwise resolve an older onnxruntime.dll from System32.
// The prebuilt C++ API exits abruptly if it meets an incompatible runtime.
fn check_runtime() -> Result<()> {
    use windows::{
        Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW},
        core::w,
    };
    let mut path = vec![0; 32768];
    let len = unsafe {
        let module = GetModuleHandleW(w!("onnxruntime.dll"))?;
        GetModuleFileNameW(Some(module), &mut path)
    } as usize;
    let runtime = PathBuf::from(String::from_utf16(&path[..len])?);
    ensure!(
        runtime.parent() == std::env::current_exe()?.parent(),
        "Use a versão do ONNX Runtime incluída na pasta do executável."
    );
    Ok(())
}

pub struct Recognizer(OfflineRecognizer);
impl Recognizer {
    pub fn load() -> Result<Self> {
        check_runtime()?;
        let dir = directory();
        ensure!(
            FILES.iter().all(|(n, s, h)| valid(&dir.join(n), *s, h)),
            "Instale ou repare o Parakeet v3 na tela de ajustes."
        );
        let path = |n: &str| Some(dir.join(n).to_string_lossy().to_string());
        let mut cfg = OfflineRecognizerConfig::default();
        cfg.model_config.transducer = OfflineTransducerModelConfig {
            encoder: path(FILES[3].0),
            decoder: path(FILES[1].0),
            joiner: path(FILES[2].0),
        };
        cfg.model_config.tokens = path(FILES[0].0);
        cfg.model_config.model_type = Some("nemo_transducer".into());
        cfg.model_config.provider = Some("cpu".into());
        cfg.model_config.num_threads = 4;
        cfg.feat_config.sample_rate = 16000;
        cfg.feat_config.feature_dim = 80;
        Ok(Self(
            OfflineRecognizer::create(&cfg).context("Não foi possível abrir o Parakeet.")?,
        ))
    }
    pub fn recognize(&self, clip: &[f32]) -> String {
        let stream = self.0.create_stream();
        stream.accept_waveform(16000, clip);
        self.0.decode(&stream);
        stream
            .get_result()
            .map(|r| r.text.trim().to_owned())
            .unwrap_or_default()
    }
}
