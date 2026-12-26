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
            explain: false,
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
    pub fn header(&mut self, ui: &mut Ui, engine: &Engine, x: f32, w: f32) -> bool {
        let ctl = r(x + w - 195., 37., 195., 42.);
        if self.busy {
            txt(ui, x, 89., "Aguarde a confirmação do Windows.", 16., MUTED);
            title(
                ui,
                ctl.left() + 19.,
                57.,
                "Verificando acesso…",
                15.,
                ACCENT,
            );
            return true;
        }
        match self.state {
            Access::Required => {
                txt(
                    ui,
                    x,
                    89.,
                    "O Windows exige autorização para controlar o Skydive.",
                    16.,
                    MUTED,
                );
                if button(ui, ctl, "Autorizar acesso", Icon::Shield, ACCENT, WHITE) {
                    self.explain = true;
                }
            }
            Access::Authorized => {
                txt(
                    ui,
                    x,
                    89.,
                    "Controle do Skydive autorizado até fechar o painel.",
                    16.,
                    GREEN,
                );
                if button(ui, ctl, "Encerrar acesso", Icon::Shield, PALE, ACCENT) {
                    self.busy = true;
                    engine.disconnect();
                }
            }
            Access::Unknown => {
                txt(
                    ui,
                    x,
                    89.,
                    "Não foi possível verificar o acesso à janela do Skydive.",
                    16.,
                    MUTED,
                );
                if button(ui, ctl, "Verificar acesso", Icon::Shield, PALE, ACCENT) {
                    engine.inspect_access();
                }
            }
            _ => return false,
        }
        true
    }
    pub fn dialog(&mut self, ctx: &Context, engine: &Engine) {
        if !self.explain || self.state != Access::Required {
            return;
        }
        let modal=Modal::new(Id::new("access-consent")).show(ctx,|ui|{
            ui.set_width(460.);
            ui.spacing_mut().item_spacing=vec2(10.,12.);
            ui.add_space(5.);
            ui.label(RichText::new("Permitir o controle do Skydive?").font(strong(21.)).color(INK));
            ui.label("O Skydive tem permissões mais altas. Para focar a entrada e controlar o microfone, o Windows precisa da sua confirmação.");
            ui.label(RichText::new("sky-jarvis-access.exe").font(strong(16.)).color(ACCENT));
            ui.label("Só o auxiliar recebe a permissão. Ele verifica os controles sem ligar o microfone. O acesso termina ao fechar o painel ou clicar em Encerrar acesso.");
            ui.label(RichText::new("Você pode continuar treinando e testando sua voz sem autorizar.").size(14.).color(MUTED));
            let (row,_)=ui.allocate_exact_size(vec2(460.,44.),Sense::hover());
            if button(ui,r(row.left(),row.top(),172.,42.),"Agora não",Icon::Stop,BG,MUTED){self.explain=false;}
            if button(ui,r(row.right()-260.,row.top(),260.,42.),"Solicitar ao Windows",Icon::Shield,ACCENT,WHITE){self.request(engine);}
            ui.add_space(4.);
        });
        if modal.should_close() {
            self.explain = false;
        }
    }
}
