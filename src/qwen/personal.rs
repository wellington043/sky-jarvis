//! The private Windows profile and the optional redistributable voice use
//! separate files. Packaging only accepts an explicit source directory.
use crate::{fish::dpapi, settings};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{fs, io::Read, path::Path};
use zeroize::Zeroizing;

const FILE: &str = "personal-voice.dat";
const BUNDLE: &str = "jarvis.sjvoice";
pub const BUNDLE_MISSING: &str =
    "Timbre Jarvis indisponível. Reinstale a opção Jarvis ou escolha outro timbre.";
pub const UNAVAILABLE: &str =
    "Voz pessoal indisponível. Reinstale o perfil ou escolha outro timbre.";

#[derive(Serialize, Deserialize, PartialEq)]
pub struct Sampling {
    pub seed: u32,
    pub temp: f32,
    pub sub_temp: f32,
}

#[derive(Serialize, Deserialize, PartialEq)]
pub struct Personal {
    version: u8,
    pub speaker: Vec<u8>,
    pub codes: Vec<u8>,
    pub transcript: String,
    pub sampling: Sampling,
}

fn limited(path: &Path, max: u64) -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    fs::File::open(path)?.take(max + 1).read_to_end(&mut buf)?;
    ensure!(
        !buf.is_empty() && buf.len() as u64 <= max,
        "Tamanho de perfil inválido."
    );
    Ok(buf)
}

impl Personal {
    fn validate(&self) -> Result<()> {
        ensure!(self.version == 1, "Versão de perfil incompatível.");
        ensure!(
            self.speaker.len() == 8192
                && self
                    .speaker
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|v| f32::from_le_bytes(*v).abs() <= 1000.)
                && self.speaker.iter().any(|v| *v != 0),
            "Vetor de voz inválido."
        );
        // One 80 ms reference frame contains sixteen packed 11-bit codes.
        ensure!(
            self.codes.len().is_multiple_of(22) && (13..=150).contains(&(self.codes.len() / 22)),
            "Referência de voz inválida."
        );
        ensure!(
            !self.transcript.trim().is_empty()
                && self.transcript.len() <= 768
                && !self.transcript.contains(char::is_control),
            "Transcrição de referência inválida."
        );
        ensure!(
            [self.sampling.temp, self.sampling.sub_temp]
                .iter()
                .all(|v| (0.1..=1.5).contains(v)),
            "Parâmetros de voz inválidos."
        );
        Ok(())
    }

    fn open(data: &[u8]) -> Result<Self> {
        let bytes = dpapi(data, false)?;
        Self::decode(&bytes)
    }

    fn decode(bytes: &[u8]) -> Result<Self> {
        let profile: Self = serde_json::from_slice(bytes)?;
        profile.validate()?;
        Ok(profile)
    }
}

pub fn load() -> Result<Personal> {
    let bytes = limited(&settings::home().join(FILE), 65536).context(UNAVAILABLE)?;
    Personal::open(&bytes).context(UNAVAILABLE)
}

pub fn bundled() -> Result<Personal> {
    read_bundle(&super::folder()?).context(BUNDLE_MISSING)
}

fn read_bundle(dir: &Path) -> Result<Personal> {
    Personal::decode(&limited(&dir.join(BUNDLE), 65536)?)
}

pub fn for_timbre(index: usize) -> Result<Personal> {
    match index {
        super::PERSONAL => load(),
        super::JARVIS => bundled(),
        _ => anyhow::bail!("Timbre indisponível."),
    }
}

fn from_directory(dir: &Path) -> Result<Personal> {
    // Filenames are fixed. Ignore any paths supplied by the manifest.
    let profile = Personal {
        version: 1,
        speaker: limited(&dir.join("jarvis.spk"), 8192)?,
        codes: limited(&dir.join("jarvis.rvq"), 22 * 150)?,
        transcript: String::from_utf8(limited(&dir.join("jarvis.txt"), 768)?)?
            .trim()
            .to_owned(),
        sampling: serde_json::from_slice(&limited(&dir.join("parametros.json"), 4096)?)?,
    };
    profile.validate()?;
    Ok(profile)
}

/// Emit only the approved Qwen inputs. Never copy source metadata or
/// read the current user's protected profile when building a package.
pub fn package(dir: &Path, destination: &Path) -> Result<()> {
    use std::io::Write;
    let profile = from_directory(dir)?;
    let bytes = serde_json::to_vec(&profile)?;
    let mut file = fs::File::create_new(destination.join(BUNDLE))?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    ensure!(
        read_bundle(destination)? == profile,
        "Falha ao conferir o timbre."
    );
    Ok(())
}

pub fn install(dir: &Path) -> Result<()> {
    let profile = from_directory(dir)?;
    let raw = Zeroizing::new(serde_json::to_vec(&profile)?);
    let sealed = dpapi(&raw, true)?;
    let home = settings::home();
    fs::create_dir_all(&home)?;
    settings::atomic(&home.join(FILE), &sealed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Personal {
        Personal {
            version: 1,
            speaker: include_bytes!("../../voices/classic.spk").to_vec(),
            codes: include_bytes!("../../voices/classic.rvq").to_vec(),
            transcript: "Bom dia.".into(),
            sampling: Sampling {
                seed: 42,
                temp: 0.6,
                sub_temp: 0.9,
            },
        }
    }

    #[test]
    fn personal_profile_round_trips_only_as_protected_data() {
        let p = sample();
        let raw = serde_json::to_vec(&p).unwrap();
        assert!(Personal::open(&raw).is_err());
        let mut sealed = dpapi(&raw, true).unwrap();
        let restored = Personal::open(&sealed).unwrap();
        assert_eq!(restored.speaker, p.speaker);
        assert_eq!(restored.codes, p.codes);
        assert_eq!(restored.transcript, p.transcript);
        assert_eq!(restored.sampling.seed, 42);
        sealed.truncate(16);
        assert!(Personal::open(&sealed).is_err());
    }

    #[test]
    fn package_keeps_only_synthesis_fields_and_never_overwrites_a_voice() {
        let root = std::env::temp_dir().join(format!(
            "sky-jarvis-voice-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let dir = root.join("input");
        let output = root.join("output");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&dir).unwrap();
        fs::create_dir(&output).unwrap();
        let profile = sample();
        fs::write(dir.join("jarvis.spk"), &profile.speaker).unwrap();
        fs::write(dir.join("jarvis.rvq"), &profile.codes).unwrap();
        fs::write(dir.join("jarvis.txt"), &profile.transcript).unwrap();
        fs::write(
            dir.join("parametros.json"),
            r#"{"seed":42,"temp":0.6,"sub_temp":0.9,"source":"private-path"}"#,
        )
        .unwrap();
        fs::write(dir.join(FILE), b"personal-only").unwrap();
        package(&dir, &output).unwrap();
        assert!(read_bundle(&output).unwrap() == profile);
        assert_eq!(fs::read_dir(&output).unwrap().count(), 1);
        let encoded = fs::read_to_string(output.join(BUNDLE)).unwrap();
        assert!(!encoded.contains("private-path"));
        assert!(!encoded.contains("personal-only"));
        assert!(package(&dir, &output).is_err());
        fs::write(output.join(BUNDLE), b"{}").unwrap();
        assert!(read_bundle(&output).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rejects_invalid_inputs_before_passing_them_to_qwen() {
        let mut p = sample();
        p.speaker[..4].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(p.validate().is_err());
        let mut p = sample();
        p.codes.pop();
        assert!(p.validate().is_err());
        p.codes = vec![0; 22 * 151];
        assert!(p.validate().is_err());
        let mut p = sample();
        p.transcript.push('\0');
        assert!(p.validate().is_err());
        let mut p = sample();
        p.sampling.sub_temp = f32::INFINITY;
        assert!(p.validate().is_err());
    }
}
