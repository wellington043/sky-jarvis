use crate::paint::*;
use eframe::egui::*;
use sky_jarvis::{
    engine::Engine,
    skydive::{Access, Bridge},
};
use std::time::{Duration, Instant};

pub struct Permission {
    pub state: Access,
    pub busy: bool,
    explain: bool,
    request_once: bool,
    checked: Instant,
}
impl Permission {
    pub fn new() -> Self {
        Self {
            state: Bridge::default().status(),
            busy: false,
            explain: cfg!(feature = "screenshot")
                && std::env::var_os("SKY_JARVIS_DIALOG").is_some(),
            request_once: std::env::args_os().any(|arg| arg == "--request-skydive-access"),
            checked: Instant::now(),
        }
    }
    pub fn tick(&mut self, engine: &Engine) {
        if self.request_once {
            self.request_once = false;
            if self.state == Access::Required {
                self.request(engine)
            }
        }
        if !self.busy && self.checked.elapsed() > Duration::from_secs(5) {
            self.checked = Instant::now();
            engine.inspect_access()
        }
    }
    fn request(&mut self, engine: &Engine) {
        self.explain = false;
        self.busy = true;
        engine.authorize();
    }
    pub fn header(&mut self, ui: &mut Ui, engine: &Engine, ctl: Rect) {
        if self.busy {
            txt(
                ui,
                ctl.left() + 14.,
                ctl.center().y,
                "Verificando acesso…",
                15.,
                ACCENT,
            );
            return;
        }
        let (label, info, fg) = match self.state {
            Access::Required => (
                "Autorizar acesso",
                "O Windows exige autorização para controlar o Skydive.",
                INK,
            ),
            Access::Authorized => (
                "Encerrar acesso",
                "Controle autorizado até fechar o painel.",
                GREEN,
            ),
            Access::Unknown => (
                "Verificar acesso",
                "Não foi possível verificar o acesso à janela.",
                MUTED,
            ),
            Access::Closed => (
                "Skydive fechado",
                "Abra o Skydive para usar os comandos de voz.",
                MUTED,
            ),
            Access::Ready => (
                "Skydive pronto",
                "O Skydive está no mesmo nível de permissão.",
                GREEN,
            ),
        };
        if matches!(self.state, Access::Closed | Access::Ready) {
            let text = ui.painter().layout_no_wrap(label.into(), strong(15.), fg);
            let pos = pos2(
                ctl.right() - text.size().x,
                ctl.center().y - text.size().y / 2.,
            );
            ui.painter().galley(pos, text, fg);
            ui.painter()
                .circle_filled(pos2(pos.x - 14., ctl.center().y), 4., fg);
        } else if button(ui, ctl, label, Icon::Shield, PALE, fg) {
            match self.state {
                Access::Required => self.explain = true,
                Access::Authorized => {
                    self.busy = true;
                    engine.disconnect();
                }
                Access::Unknown => engine.inspect_access(),
                _ => {}
            }
        }
        ui.interact(ctl, Id::new("permission-info"), Sense::hover())
            .on_hover_text(info);
    }
    pub fn dialog(&mut self, ctx: &Context, engine: &Engine) {
        if !self.explain || self.state != Access::Required {
            return;
        }
        let frame = Frame::new()
            .fill(Color32::from_rgb(21, 38, 67))
            .stroke(Stroke::new(1_f32, Color32::from_white_alpha(87)))
            .corner_radius(26)
            .inner_margin(26);
        let id = Id::new("access-consent");
        let area = Modal::default_area(id).fade_in(!cfg!(feature = "screenshot"));
        let modal = Modal::new(id).area(area).frame(frame).show(ctx, |ui| {
            ui.set_width(460.);
            ui.spacing_mut().item_spacing=vec2(10.,14.);
            ui.label(RichText::new("Permitir o controle do Skydive?").font(strong(23.)).color(INK));
            ui.label("O Skydive tem permissões mais altas. O Windows precisa da sua confirmação para focar a entrada e controlar o microfone.");
            ui.label(RichText::new("sky-jarvis-access.exe").font(strong(16.)).color(ACCENT));
            ui.label("Só o auxiliar recebe a permissão. Ele verifica os controles sem ligar o microfone. O acesso termina ao fechar o painel ou clicar em Encerrar acesso.");
            ui.label(RichText::new("Você pode treinar e testar sua voz sem autorizar o acesso.").size(14.).color(MUTED));
            ui.add_space(3.);
            let (row,_)=ui.allocate_exact_size(vec2(460.,48.),Sense::hover());
            if button(ui,r(row.left(),row.top(),177.,48.),"Agora não",Icon::Stop,PALE,MUTED) {self.explain=false;}
            if button(ui,r(row.right()-273.,row.top(),273.,48.),"Solicitar ao Windows",Icon::Shield,ACCENT,WHITE){self.request(engine);}
        });
        if modal.should_close() {
            self.explain = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_opens_explanation_and_escape_dismisses_without_requesting_access() {
        let ctx = Context::default();
        theme(&ctx);
        let engine = Engine::default();
        let mut dialog = Permission {
            state: Access::Required,
            explain: false,
            request_once: false,
            busy: false,
            checked: Instant::now(),
        };
        let bounds = r(800., 29., 170., 40.);
        let render = |dialog: &mut Permission, events: Vec<Event>| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(r(0., 0., 1050., 710.)),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| dialog.header(ui, &engine, bounds));
                    dialog.dialog(ctx, &engine);
                },
            );
        };
        render(&mut dialog, vec![]);
        for pressed in [true, false] {
            let pos = bounds.center();
            render(
                &mut dialog,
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
        render(&mut dialog, vec![]);
        assert!(dialog.explain);
        assert!(!dialog.busy);
        render(
            &mut dialog,
            vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert!(!dialog.explain);
        assert!(!dialog.busy);
    }
}
