//! Optional offline voice. No model download until the user requests it.
use crate::paint::*;
use eframe::egui::*;
use sky_jarvis::{qwen, settings::Settings};
use std::sync::{
    Arc,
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

#[derive(Default)]
pub struct Form {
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
        let ready = qwen::installed() && qwen::available();
        let installing = self.downloading();
        title(ui, a, top + 265., "Qwen3-TTS 1.7B", 17., INK);
        if ready && !installing {
            txt(
                ui,
                a + 170.,
                top + 265.,
                "Português   ·   24 kHz   ·   Local",
                14.,
                MUTED,
            );
            tabs(
                ui,
                "qwen-timbre",
                r(a, top + 287., 436., 46.),
                &[
                    (qwen::TIMBRES[0], Icon::Sound),
                    (qwen::TIMBRES[1], Icon::Wave),
                    (qwen::TIMBRES[2], Icon::Play),
                ],
                &mut prefs.timbre,
            );
            toggle(
                ui,
                r(a + 465., top + 290., width - 465., 40.),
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
        } else if !qwen::available() {
            txt(
                ui,
                a,
                top + 309.,
                "Extraia o pacote completo com o motor de voz e instale o driver Vulkan da GPU.",
                15.,
                RED,
            );
        } else if installing {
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
        } else {
            txt(
                ui,
                a + 170.,
                top + 265.,
                "2,44 GB   ·   Hugging Face",
                14.,
                MUTED,
            );
            txt(
                ui,
                a,
                top + 310.,
                "Instale uma vez para narrar sem internet ou chave de API.",
                15.,
                MUTED,
            );
            if button(
                ui,
                r(a + width - 202., top + 287., 202., 46.),
                "Baixar modelo",
                Icon::Download,
                ACCENT,
                WHITE,
            ) {
                self.install();
            }
        }
        ready && !self.downloading()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
