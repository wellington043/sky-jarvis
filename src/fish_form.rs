use crate::paint::*;
use eframe::egui::*;
use sky_jarvis::fish::{self, Source};
use zeroize::Zeroize;

pub struct Form {
    key: String,
    voice: String,
    saved_voice: String,
    source: Source,
    confirming: bool,
}
impl Drop for Form {
    fn drop(&mut self) {
        self.key.zeroize();
    }
}
impl Form {
    pub fn new() -> Self {
        let (source, voice) = fish::status();
        Self {
            key: String::new(),
            saved_voice: voice.clone(),
            voice,
            source,
            confirming: false,
        }
    }
    pub fn dirty(&self) -> bool {
        !self.key.is_empty() || self.voice != self.saved_voice
    }
    pub fn warning(&self) -> Option<&'static str> {
        if self.dirty() {
            return Some("Salve ou descarte as alterações da Fish Audio antes de usar essa voz.");
        }
        match self.source {
            Source::Missing => Some("Cole a chave da API da Fish Audio e clique em Salvar."),
            Source::Unreadable => {
                Some("O Windows não abriu a chave salva. Insira a chave novamente.")
            }
            _ => None,
        }
    }
    pub fn reset(&mut self, ui: &Ui) {
        ui.data_mut(|data| data.remove::<text_edit::TextEditState>(Id::new("fish-api-key")));
        *self = Self::new();
    }
    pub fn draw(&mut self, ui: &mut Ui, x: f32, w: f32) -> Option<Result<&'static str, String>> {
        let a = x + 28.;
        let col = (w - 74.) * 0.5;
        let right = a + col + 18.;
        title(ui, a, 251., "Chave da API", 15., INK);
        title(ui, right, 251., "ID da voz (opcional)", 15., INK);
        let hint = match self.source {
            Source::Saved => "Chave salva · cole outra para trocar",
            Source::Environment => "Definida no ambiente",
            _ => "Cole sua chave da Fish Audio",
        };
        let changed_key = ui
            .put(
                r(a, 268., col, 39.),
                TextEdit::singleline(&mut self.key)
                    .id(Id::new("fish-api-key"))
                    .password(true)
                    .hint_text(hint)
                    .margin(Margin::symmetric(11, 8))
                    .char_limit(2049),
            )
            .changed();
        let changed_voice = ui
            .put(
                r(right, 268., col, 39.),
                TextEdit::singleline(&mut self.voice)
                    .id(Id::new("fish-voice-id"))
                    .hint_text("Cole o ID para manter a mesma voz")
                    .margin(Margin::symmetric(11, 8))
                    .char_limit(129),
            )
            .changed();
        if changed_key || changed_voice {
            self.confirming = false;
        }
        let saved = matches!(self.source, Source::Saved | Source::Unreadable);
        if button(
            ui,
            r(a, 321., 119., 38.),
            "Salvar",
            Icon::Check,
            ACCENT,
            WHITE,
        ) {
            if self.source == Source::Environment && self.key.is_empty() {
                return Some(Err(
                    "Para substituir a configuração do ambiente, cole a chave da API.".into(),
                ));
            }
            if let Err(error) = fish::save(&self.key, &self.voice) {
                return Some(Err(error.to_string()));
            }
            self.reset(ui);
            return Some(Ok(
                "Chave salva neste PC. Use Ouvir exemplo para testar a conexão.",
            ));
        }
        if self.dirty() {
            if button(
                ui,
                r(a + 129., 321., 135., 38.),
                "Descartar",
                Icon::Stop,
                BG,
                MUTED,
            ) {
                self.reset(ui);
                return Some(Ok("Alterações descartadas."));
            }
        } else if saved
            && button(
                ui,
                r(a + 129., 321., 174., 38.),
                if self.confirming {
                    "Confirmar remoção"
                } else {
                    "Remover chave"
                },
                Icon::Stop,
                BG,
                RED,
            )
        {
            if !self.confirming {
                self.confirming = true;
                return None;
            }
            if let Err(e) = fish::remove() {
                return Some(Err(e.to_string()));
            }
            self.reset(ui);
            return Some(Ok(if self.source == Source::Environment {
                "Configuração local removida. A chave do ambiente voltou a valer."
            } else {
                "Chave e ID da voz removidos deste computador."
            }));
        }
        let (status, color) = if self.dirty() {
            ("Alterações pendentes", ACCENT)
        } else {
            match self.source {
                Source::Missing => ("A chave será protegida pelo Windows", MUTED),
                Source::Saved => ("Chave protegida pelo Windows", GREEN),
                Source::Environment => ("Chave do ambiente em uso", ACCENT),
                Source::Unreadable => ("Chave salva indisponível", RED),
            }
        };
        icon(
            ui.painter(),
            pos2(right + 10., 340.),
            Icon::Shield,
            19.,
            color,
        );
        txt(ui, right + 26., 340., status, 14., color);
        txt(
            ui,
            a,
            392.,
            if self.voice.trim().is_empty() {
                "Sem o ID, a voz pode variar."
            } else {
                "O ID define a voz das respostas."
            },
            15.,
            MUTED,
        );
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    #[test]
    fn masked_entry_and_removal() {
        // Keep even a developer's configured home and environment untouched.
        let home = std::env::temp_dir().join(format!("sky-jarvis-form-{}", std::process::id()));
        if std::env::var_os("SKY_JARVIS_FORM_TEST").is_none() {
            std::fs::create_dir(&home).unwrap();
            let status = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "fish_form::tests::masked_entry_and_removal"])
                .env("SKY_JARVIS_FORM_TEST", &home)
                .env("SKY_JARVIS_HOME", &home)
                .env_remove("FISH_AUDIO_API_KEY")
                .env_remove("FISH_AUDIO_VOICE_ID")
                .status()
                .unwrap();
            assert!(status.success());
            std::fs::remove_dir(home).unwrap();
            return;
        }
        let isolated = std::path::PathBuf::from(std::env::var_os("SKY_JARVIS_FORM_TEST").unwrap());
        assert_eq!(isolated, sky_jarvis::settings::home());
        assert_eq!(isolated.parent(), Some(std::env::temp_dir().as_path()));
        assert!(isolated.read_dir().unwrap().next().is_none());
        let ctx = Context::default();
        theme(&ctx);
        let mut form = Form::new();
        let frame = |form: &mut Form, events: Vec<Event>| {
            let result = ctx.run(
                RawInput {
                    screen_rect: Some(r(0., 0., 1050., 710.)),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        if let Some(res) = form.draw(ui, 0., 780.) {
                            res.unwrap();
                        }
                    });
                },
            );
            for shape in result.shapes {
                if let Shape::Text(t) = shape.shape {
                    assert!(!t.galley.text().contains("dummy-local-entry"));
                }
            }
        };
        let click = |form: &mut Form, x, y| {
            let pos = pos2(x, y);
            for pressed in [true, false] {
                frame(
                    form,
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                );
            }
        };
        frame(&mut form, vec![]);
        click(&mut form, 95., 285.);
        frame(&mut form, vec![Event::Paste("dummy-local-entry".into())]);
        assert!(form.dirty());
        click(&mut form, 76., 337.);
        assert!(!form.dirty() && form.source == Source::Saved && form.key.is_empty());
        let mut form = Form::new();
        assert!(form.source == Source::Saved && form.key.is_empty());
        frame(&mut form, vec![]);
        click(&mut form, 224., 337.);
        assert!(form.confirming);
        frame(&mut form, vec![]);
        click(&mut form, 224., 337.);
        assert!(form.source == Source::Missing);
    }
}
