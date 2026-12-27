//! The message content never enters the command parser. Only fresh local speech
//! or an explicit button press can move the current dialogue forward.
use crate::{paint::*, ui::fit};
use eframe::egui::*;
use sky_jarvis::{
    engine::{Engine, Mode},
    messages::{
        Choice, Dialog, Notice, Stage,
        windows_feed::{self, Batch, Permission},
    },
    settings::Settings,
};
use std::{
    collections::VecDeque,
    sync::mpsc::{Receiver, TryRecvError},
    time::{Duration, Instant},
};

pub struct Panel {
    current: Option<Dialog>,
    pending: VecDeque<(Instant, Notice)>,
    key: u64,
    armed: Instant,
    audio: Option<Receiver<anyhow::Result<()>>>,
    outcome: Option<Receiver<Result<&'static str, String>>>,
    audio_failed: bool,
    last: String,
    available: Option<bool>,
    access: Permission,
    polled: Instant,
    test_text: String,
}
impl Panel {
    pub fn new() -> Self {
        let current =
            if cfg!(feature = "screenshot") && std::env::var_os("SKY_JARVIS_MESSAGE").is_some() {
                let mut d = Dialog::new(Notice::demo(), true, false);
                d.transition(Choice::Draft("Não vou poder ir hoje.".into()));
                Some(d)
            } else {
                None
            };
        Self {
            current,
            pending: Default::default(),
            key: 0,
            armed: Instant::now(),
            audio: None,
            outcome: None,
            audio_failed: false,
            last: String::new(),
            available: None,
            access: windows_feed::permission(),
            polled: Instant::now(),
            test_text: "Não vou poder ir hoje.".into(),
        }
    }
    pub fn visible(&self) -> bool {
        self.current.is_some()
    }
    pub fn reset(&mut self, e: &Engine) {
        self.pending.clear();
        self.available = None;
        self.clear(e);
    }
    fn clear(&mut self, e: &Engine) {
        self.current = None;
        self.outcome = None;
        e.dialog_key(0);
        if self.audio.take().is_some() {
            e.silence();
        }
        self.audio_failed = false;
    }
    pub fn receive(&mut self, mut batch: Batch, e: &Engine) {
        self.available = Some(batch.available);
        self.pending.retain(|(t, n)| {
            !batch.blocked
                && t.elapsed() < Duration::from_secs(55)
                && batch.live.contains(&(n.id, n.time))
        });
        if let Some(d) = &self.current
            && !d.demo
            && !matches!(d.stage, Stage::Working | Stage::Done)
        {
            let changed = batch.fresh.iter().any(|n| n.sender == d.notice.sender);
            if batch.blocked || changed || !batch.live.contains(&(d.notice.id, d.notice.time)) {
                self.clear(e);
                self.last = "Aviso alterado ou indisponível. Resposta cancelada.".into();
            }
        }
        for n in batch.fresh.drain(..) {
            self.pending
                .retain(|(_, prev)| prev.sender != n.sender || prev.source != n.source);
            if self.pending.len() == 8 {
                self.pending.pop_front();
            }
            self.pending.push_back((Instant::now(), n));
        }
    }
    fn arm(&mut self, e: &Engine, prefs: &Settings) {
        let Some(d) = self.current.as_mut() else {
            return;
        };
        self.key = self.key.wrapping_add(1).max(1);
        self.audio_failed = false;
        e.dialog_key(self.key);
        self.armed = Instant::now();
        self.last.clear();
        if d.stage == Stage::Working {
            if d.demo {
                d.status = "Simulação concluída. Nenhum pedido saiu do painel.".into();
                d.stage = Stage::Done;
                e.dialog_key(0);
            } else {
                self.outcome = Some(e.dispatch(d, prefs, self.key));
            }
        } else if !d.demo {
            self.audio = Some(e.announce(d.spoken(), prefs));
        }
    }
    fn choose(&mut self, c: Choice, e: &Engine, prefs: &Settings) {
        if c == Choice::Cancel {
            self.clear(e);
            self.last = "Conversa encerrada.".into();
            return;
        }
        if self.audio.is_some() || self.outcome.is_some() {
            return;
        }
        if let Some(d) = &mut self.current
            && d.transition(c)
        {
            self.arm(e, prefs);
        }
    }
    pub fn voice(
        &mut self,
        key: u64,
        started: Instant,
        text: String,
        e: &Engine,
        prefs: &Settings,
    ) {
        if key != self.key || started < self.armed || self.audio.is_some() {
            return;
        }
        if let Some(d) = &self.current {
            let c = d.voice(&text);
            if self.audio_failed && c == Choice::Confirm {
                return;
            }
            self.choose(c, e, prefs);
        }
    }
    pub fn tick(&mut self, e: &Engine, prefs: &Settings) {
        if self.polled.elapsed() > Duration::from_secs(5) {
            self.polled = Instant::now();
            self.access = windows_feed::permission();
        }
        if let Some(d) = &mut self.current {
            if Instant::now() >= d.until {
                self.last = if d.stage == Stage::Done {
                    "Dados removidos do painel."
                } else {
                    "Tempo esgotado. Confirmação descartada."
                }
                .into();
                self.clear(e);
                return;
            }
            if let Some(rx) = &self.audio {
                match rx.try_recv() {
                    Err(TryRecvError::Empty) => return,
                    Ok(Ok(())) => {}
                    _ => {
                        self.audio_failed = true;
                        d.status = "Falha na voz. Confira o texto e use os botões.".into();
                    }
                }
                self.audio = None;
                self.armed = Instant::now() + Duration::from_millis(480);
                d.until = Instant::now()
                    + Duration::from_secs(if d.stage == Stage::Review { 25 } else { 40 });
            }
            if let Some(rx) = &self.outcome {
                d.status = match rx.try_recv() {
                    Err(TryRecvError::Empty) => return,
                    Ok(Ok(msg)) => msg.into(),
                    Ok(Err(msg)) => msg,
                    Err(_) => "Resultado incerto. Confira o Skydive.".into(),
                };
                self.outcome = None;
                d.stage = Stage::Done;
                d.until = Instant::now() + Duration::from_secs(65);
                e.dialog_key(0);
            }
            if d.stage != Stage::Done || self.pending.is_empty() {
                return;
            }
        }
        if e.playing() || e.presenting() || self.available != Some(true) {
            return;
        }
        while let Some((t, n)) = self.pending.pop_front() {
            if t.elapsed() <= Duration::from_secs(55) && prefs.whatsapp.allows(n.source) {
                self.current = Some(Dialog::new(n, false, prefs.whatsapp.ask));
                self.arm(e, prefs);
                break;
            }
        }
    }
    pub fn hint(&self, prefs: &Settings) -> String {
        if let Some(d) = &self.current {
            if d.demo {
                return "Simulação local. Os botões e o ditado de teste não enviam mensagens."
                    .into();
            }
            if d.stage == Stage::Working {
                return "Verificando se a notificação original ainda corresponde ao pedido.".into();
            }
            if d.stage == Stage::Done {
                return "Confira o resultado acima e verifique a conversa no WhatsApp.".into();
            }
            return "Diga “cancelar” para descartar a resposta. “Parar” silencia só o Skydive."
                .into();
        }
        if prefs.whatsapp.online && prefs.online {
            "Ao narrar, a Fish Audio recebe o nome, o texto lido e a resposta ditada.".into()
        } else {
            "A voz das notificações é local. O Skydive só recebe o pedido após sua confirmação."
                .into()
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        prefs: &mut Settings,
        e: &Engine,
        mode: Option<Mode>,
    ) -> bool {
        let (x, y, w) = (area.left(), area.top(), area.width());
        title(ui, x, y + 111., "WhatsApp", 23., INK);
        let demo = self.current.as_ref().is_some_and(|d| d.demo);
        let opt = &mut prefs.whatsapp;
        let active = mode == Some(Mode::Live);
        let (status, color) = if demo {
            ("Simulação", ACCENT)
        } else if !opt.enabled {
            ("Desativado", MUTED)
        } else if !active {
            ("Escuta pausada", MUTED)
        } else if self.available == Some(false) {
            ("Confira o acesso", RED)
        } else if opt.silent(sky_jarvis::routines::Clock::now().minute) {
            ("Horário silencioso", MUTED)
        } else if self.available.is_none() {
            ("Conectando…", MUTED)
        } else {
            ("Monitorando", GREEN)
        };
        ui.painter()
            .circle_filled(pos2(x + 151., y + 111.), 4., color);
        txt(ui, x + 165., y + 111., status, 15., color);
        let mut change_live = false;
        if mode.is_none() || active {
            change_live = button(
                ui,
                r(x + w - 194., y + 90., 194., 42.),
                if active {
                    "Pausar escuta"
                } else {
                    "Iniciar escuta"
                },
                if active { Icon::Pause } else { Icon::Play },
                if active { PALE } else { ACCENT },
                INK,
            );
        }
        let width = (w - 18.) * 0.48;
        let a = x + 24.;
        let col = width - 48.;
        card(ui, r(x, y + 149., width, 449.));
        let dest = r(x + width + 18., y + 149., w - width - 18., 449.);
        card(ui, dest);
        ui.add_enabled_ui(mode.is_none() && !self.visible(), |ui| {
            toggle(
                ui,
                r(a, y + 169., col, 38.),
                "Ler notificações do WhatsApp",
                &mut opt.enabled,
            );
            line(ui, a, y + 220., col);
            for (i, (title, item)) in [
                ("WhatsApp Desktop", &mut opt.desktop),
                ("WhatsApp Beta", &mut opt.beta),
                ("WhatsApp Web · Chrome e Edge", &mut opt.web),
            ]
            .into_iter()
            .enumerate()
            {
                toggle(ui, r(a, y + 231. + i as f32 * 40., col, 36.), title, item);
            }
            line(ui, a, y + 362., col);
            toggle(
                ui,
                r(a, y + 375., col, 35.),
                "Perguntar antes de ler",
                &mut opt.ask,
            );
            toggle(
                ui,
                r(a, y + 416., col, 35.),
                "Permitir leitura com a Fish Audio",
                &mut opt.online,
            );
            toggle(
                ui,
                r(a, y + 457., col, 35.),
                "Horário silencioso",
                &mut opt.quiet,
            );
            ui.add_enabled_ui(opt.quiet, |ui| {
                field(
                    ui,
                    r(a, y + 504., 88., 40.),
                    TextEdit::singleline(&mut opt.start)
                        .char_limit(5)
                        .id_salt("from"),
                );
                txt(ui, a + 102., y + 524., "até", 15., MUTED);
                field(
                    ui,
                    r(a + 138., y + 504., 88., 40.),
                    TextEdit::singleline(&mut opt.end)
                        .char_limit(5)
                        .id_salt("to"),
                );
            });
        });
        let tip = if opt.quiet
            && (sky_jarvis::routines::minute(&opt.start).is_none()
                || sky_jarvis::routines::minute(&opt.end).is_none())
        {
            "Horário inválido. Leitura suspensa."
        } else if !opt.desktop && !opt.beta && !opt.web {
            "Ative pelo menos uma origem."
        } else if self.visible() {
            "Conclua a conversa para alterar os ajustes."
        } else if mode.is_some() {
            "Pause a escuta para editar as preferências."
        } else if prefs.qwen {
            "Jarvis Offline. A narração fica neste PC."
        } else if opt.online && !prefs.online {
            "Selecione a Fish Audio em Voz para usá-la aqui."
        } else {
            "Códigos de acesso e avisos financeiros são filtrados."
        };
        label(ui, a, y + 570., col, tip, 14., MUTED);
        if self.current.is_some() {
            self.conversation(ui, dest, e, prefs, active);
        } else {
            let b = dest.left() + 25.;
            let col = dest.width() - 50.;
            title(ui, b, y + 190., "Responder por voz", 20., INK);
            icon(
                ui.painter(),
                pos2(b + col - 12., y + 190.),
                Icon::Chat,
                24.,
                GREEN,
            );
            for (i, (heading, hint)) in [
                (
                    "Ouça a nova mensagem",
                    "Diga “ler” ou “ignorar” quando o Jarvis avisar.",
                ),
                (
                    "Dite sua resposta",
                    "“Responda dizendo que não vou poder ir hoje.”",
                ),
                (
                    "Confirme uma vez",
                    "Após ouvir o nome e o texto, diga “confirmar envio”.",
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let cy = y + 247. + i as f32 * 69.;
                let c = pos2(b + 15., cy);
                ui.painter().circle_filled(c, 15., PALE);
                ui.painter().text(
                    c,
                    Align2::CENTER_CENTER,
                    (i + 1).to_string(),
                    strong(14.),
                    ACCENT,
                );
                label(ui, b + 44., cy - 12., col - 44., heading, 16., INK);
                label(ui, b + 44., cy + 11., col - 44., hint, 14., MUTED);
            }
            line(ui, b, y + 428., col);
            let ready = self.access == Permission::Allowed;
            let access = if ready {
                "Windows permitiu o acesso"
            } else {
                "Acesso às notificações pendente"
            };
            icon(
                ui.painter(),
                pos2(b + 10., y + 460.),
                Icon::Shield,
                19.,
                if ready { GREEN } else { ACCENT },
            );
            txt(ui, b + 30., y + 460., access, 15., INK);
            let info = if self.last.is_empty() {
                "O Skydive recebe o pedido somente após a confirmação."
            } else {
                &self.last
            };
            label(ui, b, y + 494., col, info, 14., MUTED);
            if !ready {
                if button(
                    ui,
                    r(b, y + 523., col, 46.),
                    "Permitir notificações",
                    Icon::Shield,
                    ACCENT,
                    INK,
                ) && (windows_feed::request().is_err() || self.access == Permission::Denied)
                {
                    self.last = "Confira a privacidade das notificações no Windows.".into();
                }
            } else if button(
                ui,
                r(b, y + 523., col, 46.),
                "Simular mensagem",
                Icon::Chat,
                PALE,
                INK,
            ) && !e.presenting()
                && !e.playing()
                && (mode.is_none() || active)
            {
                self.current = Some(Dialog::new(Notice::demo(), true, true));
                self.arm(e, prefs);
            }
        }
        change_live
    }
    fn conversation(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        e: &Engine,
        prefs: &Settings,
        active: bool,
    ) {
        let d = self.current.as_ref().unwrap();
        let x = rect.left() + 25.;
        let y = rect.top();
        let w = rect.width() - 50.;
        let who = &d.notice.sender;
        let initials = who.chars().next().unwrap_or('?').to_uppercase().to_string();
        let circle = pos2(x + 23., y + 46.);
        ui.painter().circle_filled(circle, 23., PALE);
        ui.painter()
            .text(circle, Align2::CENTER_CENTER, initials, strong(20.), GREEN);
        label(ui, x + 60., y + 34., w - 133., who, 19., INK);
        txt(ui, x + 60., y + 58., d.notice.source.label(), 14., MUTED);
        let seconds = d.until.saturating_duration_since(Instant::now()).as_secs();
        txt(
            ui,
            x + w - 52.,
            y + 45.,
            format!("{seconds} s"),
            15.,
            ACCENT,
        );
        line(ui, x, y + 90., w);
        txt(ui, x, y + 115., "Mensagem recebida", 14., MUTED);
        let body = if d.stage == Stage::Offer {
            "Quer que eu leia, senhor?"
        } else {
            &d.notice.body
        };
        paragraph(ui, r(x, y + 131., w, 68.), body);
        let label2 = match d.stage {
            Stage::Offer => "Diga “ler” ou “ignorar”.",
            Stage::Read => "Devo responder algo, senhor?",
            Stage::Dictate => "Dite uma frase de até 15 segundos.",
            Stage::Review => "Sua resposta",
            Stage::Working => "Conferindo o destinatário…",
            Stage::Done => "Resposta ditada",
        };
        title(ui, x, y + 217., label2, 16., ACCENT);
        if d.stage == Stage::Dictate && d.demo {
            field(
                ui,
                r(x, y + 244., w, 42.),
                TextEdit::singleline(&mut self.test_text).char_limit(240),
            );
        } else if !d.draft.is_empty() {
            ui.painter().rect_filled(r(x, y + 238., w, 80.), 15, PALE);
            paragraph(ui, r(x + 14., y + 248., w - 28., 60.), &d.draft);
        }
        let hint = if !d.status.is_empty() {
            &d.status
        } else if self.audio.is_some() {
            "Aguarde o fim da narração."
        } else if d.stage == Stage::Review {
            "Diga “confirmar envio”, “corrigir” ou “cancelar”."
        } else if d.demo {
            "Demonstração sem envio. Use os botões abaixo."
        } else {
            "Diga “cancelar” para encerrar a conversa."
        };
        label(
            ui,
            x,
            y + 344.,
            w,
            hint,
            14.,
            if self.audio_failed { RED } else { MUTED },
        );
        let top = y + 378.;
        let mut action = None;
        if d.stage == Stage::Done {
            if button(ui, r(x, top, w, 43.), "Fechar", Icon::Check, PALE, INK) {
                action = Some(Choice::Cancel);
            }
        } else if d.stage != Stage::Working {
            let review = d.stage == Stage::Review;
            let bw = if review {
                (w - 20.) * 0.29
            } else {
                (w - 10.) / 2.
            };
            if button(ui, r(x, top, bw, 43.), "Cancelar", Icon::Stop, PALE, INK) {
                action = Some(Choice::Cancel);
            }
            if self.audio.is_none() {
                let mut start = x + bw + 10.;
                if review {
                    if button(
                        ui,
                        r(start, top, bw, 43.),
                        "Corrigir",
                        Icon::Reset,
                        PALE,
                        INK,
                    ) {
                        action = Some(Choice::Dictate);
                    }
                    start += bw + 10.;
                }
                let (title, c) = match d.stage {
                    Stage::Offer => ("Ler", Choice::Read),
                    Stage::Read => ("Responder", Choice::Dictate),
                    Stage::Dictate if d.demo => {
                        ("Usar exemplo", Choice::Draft(self.test_text.clone()))
                    }
                    Stage::Dictate => ("Repetir", Choice::Repeat),
                    Stage::Review => (
                        if d.demo { "Simular" } else { "Confirmar envio" },
                        Choice::Confirm,
                    ),
                    _ => ("", Choice::Ignore),
                };
                if button(
                    ui,
                    r(start, top, x + w - start, 43.),
                    title,
                    Icon::Check,
                    ACCENT,
                    INK,
                ) && (d.demo || active)
                {
                    action = Some(c);
                }
            } else if button(
                ui,
                r(x + bw + 10., top, w - bw - 10., 43.),
                "Parar leitura",
                Icon::Pause,
                PALE,
                INK,
            ) {
                e.silence();
            }
        }
        if let Some(c) = action {
            self.choose(c, e, prefs);
        }
    }
}
fn label(ui: &Ui, x: f32, y: f32, w: f32, text: &str, size: f32, ink: Color32) {
    let g = fit(ui, text, size, w, ink);
    ui.painter().galley(pos2(x, y - g.size().y / 2.), g, ink);
}
fn paragraph(ui: &mut Ui, area: Rect, text: &str) {
    let p = ui.painter();
    let mut size = 17.;
    let mut galley = p.layout(text.to_owned(), strong(size), INK, area.width());
    while size > 12. && galley.size().y > area.height() {
        size -= 1.;
        galley = p.layout(text.to_owned(), strong(size), INK, area.width());
    }
    if galley.size().y > area.height() {
        ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
            ScrollArea::vertical()
                .id_salt(area.top().to_bits())
                .max_height(area.height())
                .show(ui, |ui| {
                    ui.label(RichText::new(text).color(INK).size(14.));
                });
        });
    } else {
        p.galley(area.min, galley, INK);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn demo_never_dispatches_or_replays_old_confirmation() {
        let e = Engine::default();
        let prefs = Settings::default();
        let mut p = Panel::new();
        p.current = Some(Dialog::new(Notice::demo(), true, false));
        p.arm(&e, &prefs);
        let old = p.key;
        p.voice(
            old,
            Instant::now(),
            "responda dizendo que vou sair".into(),
            &e,
            &prefs,
        );
        let new = p.key;
        assert_ne!(new, old);
        p.voice(old, Instant::now(), "confirmar envio".into(), &e, &prefs);
        assert_eq!(p.current.as_ref().unwrap().stage, Stage::Review);
        p.voice(new, Instant::now(), "confirmar envio".into(), &e, &prefs);
        assert_eq!(p.current.as_ref().unwrap().stage, Stage::Done);
        assert!(p.outcome.is_none() && !e.playing());
    }
    #[test]
    fn review_requires_a_fresh_confirmation_after_successful_speech() {
        let e = Engine::default();
        let prefs = Settings::default();
        let mut p = Panel::new();
        let mut d = Dialog::new(Notice::demo(), true, false);
        assert!(d.transition(Choice::Draft("Até amanhã!".into())));
        p.current = Some(d);
        let before = Instant::now();
        p.arm(&e, &prefs);
        p.armed = Instant::now() + Duration::from_millis(480);
        p.voice(p.key, before, "confirmar envio".into(), &e, &prefs);
        assert_eq!(p.current.as_ref().unwrap().stage, Stage::Review);
        p.armed = Instant::now();
        p.audio_failed = true;
        p.voice(p.key, Instant::now(), "confirmar envio".into(), &e, &prefs);
        assert_eq!(p.current.as_ref().unwrap().stage, Stage::Review);
        p.voice(p.key, Instant::now(), "cancelar".into(), &e, &prefs);
        assert!(!p.visible());
    }
    #[test]
    fn stale_changed_or_removed_notification_discards_review() {
        let e = Engine::default();
        for changed in [true, false] {
            let mut p = Panel::new();
            let mut n = Notice::demo();
            n.id = 8;
            let mut dialog = Dialog::new(n.clone(), false, false);
            dialog.transition(Choice::Draft("Até amanhã".into()));
            p.current = Some(dialog);
            n.id = 9;
            n.body = "Alteração".into();
            let batch = Batch {
                available: true,
                blocked: false,
                fresh: if changed { vec![n] } else { vec![] },
                live: if changed {
                    [(8, 0), (9, 0)].into()
                } else {
                    Default::default()
                },
            };
            p.receive(batch, &e);
            assert!(p.current.is_none());
        }
    }
}
