use crate::audio::Signature;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

pub fn home() -> PathBuf {
    env::var_os("SKY_JARVIS_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(
                env::var_os("LOCALAPPDATA").unwrap_or_else(|| env::temp_dir().into_os_string()),
            )
            .join("SkyJarvis")
            .join("community")
        })
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FollowUp {
    #[default]
    AfterReply,
    Questions,
    Always,
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub whatsapp: crate::messages::Options,
    pub device: String,
    pub volume: u16,
    pub rate: f64,
    pub voice: String,
    pub online: bool,
    pub qwen: bool,
    pub timbre: usize,
    pub keep_warm: bool,
    pub read: bool,
    pub marked: bool,
    pub floating_orb: bool,
    pub city: Option<crate::queries::City>,
    pub follow_up: FollowUp,
    pub idle_seconds: u32,
    pub speak_queries: bool,
    pub calendar_online: bool,
    pub calendar_speak: bool,
    pub wake: String,
    pub sensitivity: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            whatsapp: Default::default(),
            device: String::new(),
            volume: 85,
            rate: 1.,
            voice: String::new(),
            online: false,
            qwen: false,
            timbre: 0,
            keep_warm: true,
            read: false,
            marked: true,
            floating_orb: true,
            city: None,
            follow_up: FollowUp::default(),
            idle_seconds: 15,
            speak_queries: true,
            calendar_online: false,
            calendar_speak: true,
            wake: "Jarvis".into(),
            sensitivity: 0.009,
        }
    }
}
impl Settings {
    pub fn provider(&self) -> &'static str {
        if self.qwen {
            "Jarvis Offline"
        } else if self.online {
            "Fish Audio"
        } else {
            "Windows"
        }
    }
    pub fn load() -> Self {
        let mut s: Self = read("preferences.json").unwrap_or_default();
        s.sensitivity = s.sensitivity.clamp(0.002, 0.04);
        s.rate = s.rate.clamp(0.75, 1.5);
        s.volume = s.volume.min(100);
        s.online &= !s.qwen;
        if s.timbre > crate::qwen::JARVIS {
            s.timbre = 0;
        }
        s.city = s.city.filter(|c| c.valid());
        s.idle_seconds = s.idle_seconds.clamp(5, 90);
        if !valid_name(&s.wake) {
            s.wake = "Jarvis".into();
        }
        s
    }
    pub fn save(&self) -> Result<()> {
        write("preferences.json", self)
    }
}

pub fn valid_name(text: &str) -> bool {
    (2..=22).contains(&text.trim().chars().count())
        && text.chars().all(|c| c.is_alphabetic() || c == ' ')
        && !matches!(
            crate::commands::clean(text).as_str(),
            "parar"
                | "pare"
                | "encerrar"
                | "chega"
                | "silenciar"
                | "pare de ouvir"
                | "pare de escutar"
                | "parar de ouvir"
        )
}

#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Training {
    pub name: String,
    pub samples: Vec<Signature>,
}
impl Training {
    pub fn load(name: &str) -> Self {
        read::<Self>("profile.json")
            .filter(|p| {
                p.name == name
                    && p.samples.len() <= 5
                    && p.samples.iter().all(|s| !s.is_empty() && s.len() <= 180)
            })
            .unwrap_or_else(|| Self {
                name: name.into(),
                samples: vec![],
            })
    }
    pub fn save(&self) -> Result<()> {
        write("profile.json", self)
    }
    pub fn clear(&mut self) -> Result<()> {
        let path = home().join("profile.json");
        if path.exists() {
            fs::remove_file(path)?;
        }
        self.samples.clear();
        Ok(())
    }
}

pub(crate) fn read<T: serde::de::DeserializeOwned>(file: &str) -> Option<T> {
    let path = home().join(file);
    if fs::metadata(&path).ok()?.len() > 2_000_000 {
        return None;
    }
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}
pub(crate) fn write(file: &str, data: &impl Serialize) -> Result<()> {
    let dir = home();
    fs::create_dir_all(&dir)?;
    atomic(&dir.join(file), &serde_json::to_vec_pretty(data)?)
}
pub(crate) fn atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension("partial");
    fs::write(&tmp, bytes).context("Não foi possível salvar os ajustes")?;
    fs::rename(tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod orb_tests {
    use super::*;

    #[test]
    fn orb_is_enabled_for_existing_profiles_and_remembers_opt_out() {
        let mut prefs: Settings = serde_json::from_str(r#"{"volume":33,"read":true}"#).unwrap();
        assert!(prefs.floating_orb && prefs.read);
        prefs.floating_orb = false;
        let restored: Settings =
            serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
        assert!(!restored.floating_orb && restored.read);
        assert_eq!(restored.volume, 33);
    }
}
