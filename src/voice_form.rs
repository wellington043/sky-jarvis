//! Optional offline voice. No model download until the user requests it.
use crate::paint::*;
use eframe::egui::*;
use sky_jarvis::{qwen, settings::Settings};
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicU32, Ordering},
    mpsc::{self, Receiver, TryRecvError},
};

pub fn provider(ui: &mut Ui, a: f32, top: f32, prefs: &mut Settings) {
    let mut source = if prefs.qwen { 2 } else { prefs.online as usize };
    tabs(
        ui,
        "provider",
        r(a, top + 181., 530., 48.),
        &[
            ("Windows", Icon::Sound),
            ("Fish Audio", Icon::Wave),
            ("Jarvis Offline", Icon::Shield),
        ],
        &mut source,
    );
    prefs.online = source == 1;
    prefs.qwen = source == 2;
}

pub fn status(keep_warm: bool, state: qwen::LoadState) -> &'static str {
    use qwen::LoadState::*;
    match state {
        Loading => "Carregando o modelo neste PC. Você já pode usar o painel.",
        Failed => "Não foi possível preparar a voz. Clique em Ouvir exemplo para tentar novamente.",
        Ready if keep_warm => "Jarvis Offline pronto. O modelo está na memória.",
        Idle if keep_warm => "O modelo é carregado em segundo plano ao abrir o Sky Jarvis.",
        _ => {
            "O modelo será carregado a cada leitura. Ative Manter na memória para antecipar o carregamento."
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Profiles {
    personal: bool,
    bundled: bool,
    identical: bool,
}
impl Profiles {
    fn detect() -> Self {
        let personal = qwen::personal::load().ok();
        let bundled = qwen::personal::bundled().ok();
        Self {
            personal: personal.is_some(),
            bundled: bundled.is_some(),
            identical: personal.is_some() && personal == bundled,
        }
    }
    fn available(self, index: usize) -> bool {
        match index {
            qwen::PERSONAL => self.personal,
            qwen::JARVIS => self.bundled,
            _ => index < qwen::TIMBRES.len(),
        }
    }
}

fn timbres(ui: &mut Ui, rect: Rect, selected: &mut usize, profiles: Profiles) {
    let mut options = vec![
        (qwen::TIMBRES[0], Icon::Sound),
        (qwen::TIMBRES[1], Icon::Wave),
        (qwen::TIMBRES[2], Icon::Play),
    ];
    let mut ids = vec![0, 1, 2];
    if profiles.bundled || *selected == qwen::JARVIS {
        options.push(("Jarvis", Icon::Shield));
        // Retain the saved Windows profile if it is the same voice as the package.
        ids.push(if profiles.identical && *selected == qwen::PERSONAL {
            qwen::PERSONAL
        } else {
            qwen::JARVIS
        });
    }
    if !profiles.identical && (profiles.personal || *selected == qwen::PERSONAL) {
        options.push(("Pessoal", Icon::Sound));
        ids.push(qwen::PERSONAL);
    }
    let mut slot = ids.iter().position(|i| i == selected).unwrap_or(0);
    tabs(ui, "qwen-timbre", rect, &options, &mut slot);
    *selected = ids[slot];
}

#[derive(Default)]
pub struct Form {
    profiles: OnceLock<Profiles>,
    task: Option<Receiver<Result<(), String>>>,
    progress: Arc<AtomicU32>,
}
impl Form {
    pub fn downloading(&self) -> bool {
        self.task.is_some()
    }
    pub fn poll(&mut self) -> Option<Result<String, String>> {
        let result = match self.task.as_ref()?.try_recv() {
            Ok(r) => r.map(|_| "Jarvis Offline instalado. Clique em Ouvir exemplo.".to_owned()),
            Err(TryRecvError::Disconnected) => {
                Err("O download foi interrompido. Tente novamente.".into())
            }
            Err(TryRecvError::Empty) => return None,
        };
        self.task = None;
        Some(result)
    }
    fn install(&mut self) {
        let (tx, rx) = mpsc::channel();
        self.progress.store(0, Ordering::Relaxed);
        let percent = self.progress.clone();
        self.task = Some(rx);
        std::thread::spawn(move || {
            let result = qwen::install(|p| percent.store((p * 100.) as u32, Ordering::Relaxed));
            let _ = tx.send(result.map_err(|e| e.to_string()));
        });
    }
    pub fn draw(&mut self, ui: &mut Ui, a: f32, w: f32, top: f32, prefs: &mut Settings) -> bool {
        let width = w - 56.;
        let available = qwen::available();
        let ready = qwen::installed() && available;
        let installing = self.downloading();
        title(ui, a, top + 265., "Qwen3-TTS 1.7B", 17., INK);
        if available && !installing {
            let profiles = *self.profiles.get_or_init(Profiles::detect);
            let extras = profiles.personal || profiles.bundled || prefs.timbre >= qwen::PERSONAL;
            let span = if extras { 530. } else { 436. };
            timbres(ui, r(a, top + 287., span, 46.), &mut prefs.timbre, profiles);
            let missing = !profiles.available(prefs.timbre);
            let info = if missing {
                "Timbre ausente. Reinstale a voz ou escolha outro."
            } else if !ready {
                "Escolha o timbre e baixe o modelo uma vez   ·   2,44 GB   ·   Hugging Face"
            } else if prefs.timbre == qwen::PERSONAL && !profiles.identical {
                "Perfil pessoal   ·   24 kHz   ·   Local"
            } else if prefs.timbre >= qwen::PERSONAL {
                "Jarvis   ·   Português do Brasil   ·   24 kHz   ·   Local"
            } else {
                "Português   ·   24 kHz   ·   Local"
            };
            txt(
                ui,
                a + 170.,
                top + 265.,
                info,
                14.,
                if missing { RED } else { MUTED },
            );
            if !ready {
                if !missing
                    && button(
                        ui,
                        r(a + width - 202., top + 287., 202., 46.),
                        "Baixar modelo",
                        Icon::Download,
                        ACCENT,
                        WHITE,
                    )
                {
                    self.install();
                }
                return false;
            }
            toggle(
                ui,
                r(a + span + 29., top + 290., width - span - 29., 40.),
                "Manter na memória",
                &mut prefs.keep_warm,
            );
            if button(
                ui,
                r(a + width - 125., top + 247., 125., 36.),
                "Verificar",
                Icon::Check,
                PALE,
                INK,
            ) {
                self.install();
            }
            return !missing && !self.downloading();
        } else if !available {
            txt(
                ui,
                a,
                top + 309.,
                "Extraia o pacote completo com o motor de voz e instale o driver Vulkan da GPU.",
                15.,
                RED,
            );
        } else {
            let p = self.progress.load(Ordering::Relaxed);
            let label = if p == 100 || p == 0 {
                "Verificando arquivos…".into()
            } else {
                format!("Baixando modelo   ·   {p}%")
            };
            txt(ui, a, top + 303., label, 15., INK);
            ui.painter()
                .rect_filled(r(a, top + 329., width, 5.), 3., LINE);
            ui.painter()
                .rect_filled(r(a, top + 329., width * p as f32 / 100., 5.), 3., ACCENT);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn status_distinguishes_loading_ready_and_retry() {
        use qwen::LoadState::*;
        assert!(status(true, Loading).contains("Carregando"));
        assert!(status(true, Ready).contains("pronto"));
        assert!(status(false, Idle).contains("a cada leitura"));
        assert!(status(true, Failed).contains("Ouvir exemplo"));
    }

    #[test]
    fn optional_timbres_keep_stable_ids_on_clean_and_existing_installs() {
        for (personal, bundled, identical, initial, expected) in [
            (false, false, false, 0, 2),
            (true, false, false, 0, qwen::PERSONAL),
            (false, true, false, 0, qwen::JARVIS),
            (true, true, true, qwen::PERSONAL, qwen::PERSONAL),
            (true, true, false, 0, qwen::PERSONAL),
        ] {
            let profiles = Profiles {
                personal,
                bundled,
                identical,
            };
            let ctx = Context::default();
            theme(&ctx);
            let mut selected = initial;
            let pos = pos2(472., 36.);
            for events in [
                vec![],
                vec![Event::PointerMoved(pos)],
                vec![Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                }],
                vec![Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                }],
            ] {
                let _ = ctx.run(
                    RawInput {
                        screen_rect: Some(r(0., 0., 960., 680.)),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().show(ctx, |ui| {
                            timbres(ui, r(12., 12., 530., 46.), &mut selected, profiles);
                        });
                    },
                );
            }
            assert_eq!(selected, expected);
        }
    }

    #[test]
    fn switching_tabs_is_exclusive_and_remembers_windows_voice() {
        let ctx = Context::default();
        theme(&ctx);
        let mut prefs = Settings {
            online: true,
            voice: "Local".into(),
            ..Default::default()
        };
        let click = |prefs: &mut Settings, x| {
            let pos = pos2(x, 205.);
            for events in [
                vec![],
                vec![Event::PointerMoved(pos)],
                vec![Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                }],
                vec![Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                }],
            ] {
                let _ = ctx.run(
                    RawInput {
                        screen_rect: Some(r(0., 0., 960., 680.)),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().show(ctx, |ui| {
                            provider(ui, 28., 0., prefs);
                        });
                    },
                );
            }
        };
        click(&mut prefs, 473.);
        assert!(prefs.qwen && !prefs.online);
        click(&mut prefs, 300.);
        assert!(!prefs.qwen && prefs.online);
        click(&mut prefs, 95.);
        assert!(!prefs.qwen && !prefs.online);
        assert_eq!(prefs.voice, "Local");
    }
}
