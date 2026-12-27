//! A one-way Google Calendar connection. No secret is loaded into the editor.
use crate::{paint::*, ui::fit};
use eframe::egui::*;
use sky_jarvis::{calendar, settings::Settings};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use zeroize::{Zeroize, Zeroizing};

pub struct Form {
    pub visible: bool,
    pub connected: bool,
    input: String,
    confirm: bool,
    result: Option<Receiver<Result<usize, String>>>,
    message: String,
    error: bool,
}
impl Drop for Form {
    fn drop(&mut self) {
        self.input.zeroize();
    }
}
fn line_text(ui: &Ui, x: f32, y: f32, w: f32, s: &str, size: f32, color: Color32) {
    let g = fit(ui, s, size, w, color);
    ui.painter().galley(pos2(x, y - g.size().y / 2.), g, color);
}
impl Form {
    pub fn new() -> Self {
        Self {
            visible: std::env::args_os().any(|a| a == "--calendar")
                || cfg!(feature = "screenshot")
                    && std::env::var_os("SKY_JARVIS_CALENDAR").is_some(),
            connected: calendar::connected(),
            input: String::new(),
            confirm: false,
            result: None,
            message: String::new(),
            error: false,
        }
    }
    fn submit(&mut self) {
        self.confirm = false;
        let secret = Zeroizing::new(std::mem::take(&mut self.input));
        let (tx, rx) = mpsc::channel();
        self.result = Some(rx);
        std::thread::spawn(move || {
            let outcome = if secret.is_empty() {
                calendar::today().map(|c| calendar::count(&c))
            } else {
                calendar::connect(&secret)
            };
            let _ = tx.send(outcome.map_err(|e| e.to_string()));
        });
    }
    pub fn tick(&mut self) {
        let Some(rx) = &self.result else {
            return;
        };
        let outcome = match rx.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("Conexão interrompida. Tente novamente.".into()),
        };
        self.result = None;
        self.connected = calendar::connected();
        self.error = outcome.is_err();
        self.message = match outcome {
            Ok(0) => "Conectada. Nenhum compromisso restante hoje.".into(),
            Ok(1) => "Conectada. Ainda há um compromisso hoje.".into(),
            Ok(n) => format!("Conectada. {n} compromissos restantes hoje."),
            Err(e) => e,
        };
    }
    pub fn show(&mut self, ui: &mut Ui, area: Rect, prefs: &mut Settings) {
        let (x, y, w) = (area.left(), area.top(), area.width());
        let half = (w - 18.) / 2.;
        let a = x + 24.;
        let b = x + half + 42.;
        let col = half - 48.;
        title(ui, x, y + 111., "Google Agenda", 23., INK);
        if button(
            ui,
            r(x + w - 204., y + 91., 204., 40.),
            "Voltar às rotinas",
            Icon::List,
            PALE,
            WHITE,
        ) {
            self.input.zeroize();
            self.visible = false;
            self.confirm = false;
        }
        card(ui, r(x, y + 149., half, 449.));
        card(ui, r(x + half + 18., y + 149., half, 449.));
        title(ui, a, y + 189., "Conectar sua agenda", 20., INK);
        icon(
            ui.painter(),
            pos2(a + col - 14., y + 189.),
            Icon::Shield,
            23.,
            GREEN,
        );
        for (i, (main, hint)) in [
            (
                "Abra as configurações do Google Agenda",
                "Use a conta que contém os seus eventos.",
            ),
            (
                "Escolha uma agenda",
                "Procure “Configurações das minhas agendas”.",
            ),
            (
                "Clique em “Integrar agenda”",
                "Copie o endereço secreto no formato iCal.",
            ),
            (
                "Cole o endereço no campo ao lado",
                "Use “Salvar e testar” para verificar o acesso.",
            ),
        ]
        .iter()
        .enumerate()
        {
            let cy = y + 245. + i as f32 * 65.;
            let c = pos2(a + 15., cy);
            ui.painter().circle_filled(c, 15., PALE);
            ui.painter().text(
                c,
                Align2::CENTER_CENTER,
                (i + 1).to_string(),
                strong(14.),
                ACCENT,
            );
            line_text(ui, a + 43., cy - 10., col - 43., main, 15.5, INK);
            line_text(ui, a + 43., cy + 12., col - 43., hint, 14., MUTED);
        }
        line(ui, a, y + 484., col);
        if button(
            ui,
            r(a, y + 519., col, 47.),
            "Abrir Google Agenda",
            Icon::Chevron,
            PALE,
            WHITE,
        ) {
            ui.ctx().open_url(OpenUrl::new_tab(
                "https://calendar.google.com/calendar/u/0/r/settings",
            ));
        }
        title(ui, b, y + 189., "Acesso de leitura", 20., INK);
        let (status, color) = if self.connected {
            ("Conectada", GREEN)
        } else {
            ("Sem conexão", MUTED)
        };
        ui.painter().text(
            pos2(b + col, y + 189.),
            Align2::RIGHT_CENTER,
            status,
            strong(14.),
            color,
        );
        txt(
            ui,
            b,
            y + 232.,
            "Endereço secreto no formato iCal",
            15.,
            MUTED,
        );
        let busy = self.result.is_some();
        ui.add_enabled_ui(!busy, |ui| {
            let hint = if self.connected {
                "Salvo no Windows · cole outro para trocar"
            } else {
                "Cole aqui o endereço privado do Google"
            };
            let input = field(
                ui,
                r(b, y + 252., col, 42.),
                TextEdit::singleline(&mut self.input)
                    .password(true)
                    .hint_text(hint)
                    .char_limit(4096)
                    .id_salt("calendar-secret"),
            );
            if input.changed() {
                self.message.clear();
                self.confirm = false;
            }
            line_text(
                ui,
                b,
                y + 318.,
                col,
                "O Windows protege o endereço. Não o compartilhe.",
                14.,
                MUTED,
            );
            line(ui, b, y + 344., col);
            toggle(
                ui,
                r(b, y + 355., col, 36.),
                "Narrar compromissos",
                &mut prefs.calendar_speak,
            );
            ui.add_enabled_ui(prefs.calendar_speak, |ui| {
                toggle(
                    ui,
                    r(b, y + 400., col, 36.),
                    "Permitir horários e títulos na Fish Audio",
                    &mut prefs.calendar_online,
                );
            });
            let mode = if !prefs.calendar_speak {
                "Somente cartões. A agenda não será narrada."
            } else if prefs.calendar_online && prefs.online {
                "Fish Audio ativa. Eventos privados ficam sem título."
            } else {
                "Voz local do Windows. Os eventos ficam neste PC."
            };
            line_text(ui, b, y + 457., col, mode, 14., ACCENT);
        });
        let (notice, tint) = if busy {
            ("Conferindo a agenda sem reproduzir som…", ACCENT)
        } else if self.message.is_empty() {
            ("A verificação não usa a Fish Audio.", MUTED)
        } else {
            (self.message.as_str(), if self.error { RED } else { GREEN })
        };
        line_text(ui, b, y + 493., col, notice, 14., tint);
        if busy {
            return;
        }
        let width = if self.connected {
            (col - 12.) / 2.
        } else {
            col
        };
        if self.connected
            && button(
                ui,
                r(b, y + 519., width, 47.),
                if self.confirm {
                    "Confirmar"
                } else {
                    "Desconectar"
                },
                Icon::Delete,
                PALE,
                RED,
            )
        {
            if self.confirm {
                self.input.zeroize();
                self.message = match calendar::remove() {
                    Ok(()) => {
                        self.connected = false;
                        self.error = false;
                        "Endereço removido deste computador.".into()
                    }
                    Err(e) => {
                        self.error = true;
                        e.to_string()
                    }
                };
                self.confirm = false;
                return;
            }
            self.confirm = true;
        }
        let test = self.connected && self.input.is_empty();
        let primary = if self.confirm {
            "Cancelar"
        } else if test {
            "Testar conexão"
        } else {
            "Salvar e testar"
        };
        if button(
            ui,
            r(b + col - width, y + 519., width, 47.),
            primary,
            Icon::Check,
            ACCENT,
            WHITE,
        ) {
            if self.confirm {
                self.confirm = false;
            } else if !test && self.input.trim().is_empty() {
                self.message = "Cole o endereço secreto do Google Agenda.".into();
                self.error = true;
            } else {
                self.submit();
            }
        }
    }
}
