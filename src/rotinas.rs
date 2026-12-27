//! Local routine editor and live presentation panel.
use crate::{paint::*, ui::fit};
use eframe::egui::*;
use sky_jarvis::{
    engine::{Engine, Presentation},
    routines::{Action, Block, Book, Routine},
    settings::Settings,
};
use std::time::{Duration, Instant};

pub struct Editor {
    pub book: Book,
    calendar: crate::calendar_form::Form,
    list_start: usize,
    slot: usize,
    draft: Routine,
    confirm: bool,
    message: String,
    error: bool,
    showing: bool,
    active: bool,
    seen: u64,
    review: Option<usize>,
    pending: Option<Instant>,
    load_error: bool,
}
fn label(ui: &Ui, x: f32, y: f32, w: f32, s: &str, size: f32, c: Color32) {
    let g = fit(ui, s, size, w, c);
    ui.painter().galley(pos2(x, y - g.size().y / 2.), g, c);
}
fn small(ui: &mut Ui, rect: Rect, icon_id: Icon, name: &str) -> bool {
    let resp = ui
        .interact(rect, ui.id().with(name), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(name);
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), name));
    if resp.hovered() {
        ui.painter().rect_filled(rect, 12, PALE);
    }
    focus_ring(ui, rect, 12., &resp);
    icon(
        ui.painter(),
        rect.center(),
        icon_id,
        18.,
        if resp.hovered() { WHITE } else { ACCENT },
    );
    resp.clicked()
}
fn glyph(b: Block) -> Icon {
    match b {
        Block::News => Icon::List,
        Block::Agenda => Icon::Clock,
        Block::Greeting => Icon::Wave,
        Block::Clock => Icon::Clock,
        Block::Today | Block::Tomorrow => Icon::Cloud,
        _ => Icon::Chart,
    }
}

impl Editor {
    pub fn new(engine: &Engine, prefs: &Settings) -> Self {
        let loaded = Book::load();
        let load_error = loaded.is_err();
        let book = loaded.unwrap_or_default();
        engine.set_routines(&book, prefs);
        if !cfg!(any(test, feature = "screenshot")) {
            engine.clock_worker();
        }
        let pending = std::env::args_os()
            .any(|arg| arg == "--routine-preview")
            .then(Instant::now);
        Self {
            slot: 0,
            calendar: crate::calendar_form::Form::new(),
            list_start: 0,
            draft: book.items[0].clone(),
            book,
            confirm: false,
            message: String::new(),
            error: false,
            showing: false,
            active: false,
            seen: 0,
            review: None,
            pending,
            load_error,
        }
    }
    fn select(&mut self, i: usize) {
        self.slot = i;
        self.draft = self.book.items.get(i).cloned().unwrap_or_else(|| Routine {
            phrase: String::new(),
            ..Default::default()
        });
        self.confirm = false;
        self.message.clear();
    }
    fn dirty(&self) -> bool {
        self.book.items.get(self.slot) != Some(&self.draft)
    }
    fn save(&mut self, prefs: &Settings, engine: &Engine, delete: bool) -> anyhow::Result<()> {
        let mut updated = self.book.clone();
        if delete {
            anyhow::ensure!(
                updated.items.len() > 1 && self.slot < updated.items.len(),
                "Mantenha pelo menos uma rotina."
            );
            updated.items.remove(self.slot);
        } else {
            updated.put(self.slot, self.draft.clone(), &prefs.wake)?;
        }
        updated.save()?;
        self.book = updated;
        self.select(self.slot.min(self.book.items.len() - 1));
        engine.set_routines(&self.book, prefs);
        Ok(())
    }
    fn result(&mut self, res: anyhow::Result<()>, success: &str) {
        self.error = res.is_err();
        self.message = res
            .err()
            .map(|e| e.to_string())
            .unwrap_or_else(|| success.into());
    }
    pub fn hint(&self, prefs: &Settings) -> String {
        if self.calendar.visible && !self.showing {
            "O Google Agenda é consultado em modo de leitura. Cole o endereço apenas no campo protegido.".into()
        } else if self.showing && !self.active {
            "Clique em um item do resumo para rever o cartão sem repetir a narração.".into()
        } else if self.showing {
            "Use “Pular”, “Repetir” ou “Encerrar resumo” com a escuta local ativa.".into()
        } else if self.dirty() {
            "Salve para usar as mudanças por voz ou por horário.".into()
        } else if !self.draft.speak {
            "Narração desligada. A rotina exibirá apenas os cartões.".into()
        } else if prefs.online {
            "Os cartões acompanham uma única narração da Fish Audio. A agenda usa sua própria permissão."
                .into()
        } else {
            "A prévia usa exemplos. Executar consulta os dados e usa a voz selecionada.".into()
        }
    }
    pub fn show(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        prefs: &mut Settings,
        engine: &Engine,
        texture: TextureId,
        busy: bool,
    ) {
        self.calendar.tick();
        if busy {
            if let Some(t) = self.pending.as_mut() {
                *t = Instant::now();
            }
        } else if self
            .pending
            .is_some_and(|t| t.elapsed() > Duration::from_millis(1200))
        {
            self.pending = None;
            let res = engine.run_routine(&self.draft, prefs, true);
            self.result(res, "");
        }
        let view = engine.presentation();
        #[cfg(feature = "screenshot")]
        let view = if std::env::var_os("SKY_JARVIS_PREVIEW").is_some() {
            let list: Vec<_> = self
                .draft
                .steps
                .iter()
                .flat_map(|b| sky_jarvis::routines::Item::examples(*b, &self.draft))
                .collect();
            let index = if std::env::var_os("SKY_JARVIS_AGENDA_DEMO").is_some() {
                list.len().saturating_sub(2)
            } else {
                list.len().saturating_sub(1).min(4)
            };
            Presentation {
                title: self.draft.phrase.clone(),
                serial: 1,
                blocks: list.iter().map(|it| it.block).collect(),
                preview: true,
                index,
                active: true,
                note: String::new(),
                steps: list
                    .into_iter()
                    .enumerate()
                    .map(|(i, v)| (i <= index).then_some(v))
                    .collect(),
            }
        } else {
            view
        };
        if view.serial != self.seen {
            self.seen = view.serial;
            self.list_start = 0;
            self.review = None;
            self.showing = true;
        }
        self.active = view.active;
        self.showing |= view.active;
        if self.showing && !view.steps.is_empty() {
            self.present(ui, area, &view, engine, texture);
            return;
        }
        if self.calendar.visible {
            self.calendar.show(ui, area, prefs);
            return;
        }
        let (x, y, w) = (area.left(), area.top(), area.width());
        title(ui, x, y + 111., "Rotinas", 23., INK);
        let dirty = self.dirty();
        ui.scope_builder(
            UiBuilder::new().max_rect(r(x + 105., y + 91., w - 529., 40.)),
            |ui| {
                ui.spacing_mut().interact_size.y = 40.;
                let mut slot = self.slot;
                ui.add_enabled_ui(!dirty, |ui| {
                    ComboBox::from_id_salt("routine-picker")
                        .width(w - 529.)
                        .truncate()
                        .selected_text(
                            self.book
                                .items
                                .get(self.slot)
                                .map_or("Nova rotina", |r| &r.phrase),
                        )
                        .show_ui(ui, |ui| {
                            for (i, item) in self.book.items.iter().enumerate() {
                                ui.selectable_value(&mut slot, i, &item.phrase);
                            }
                        });
                });
                if slot != self.slot {
                    self.select(slot);
                }
            },
        );
        let edge = x + w;
        if self.load_error {
            txt(
                ui,
                edge - 393.,
                y + 111.,
                "Erro ao abrir routines.json. Edição bloqueada.",
                15.,
                RED,
            );
        } else if self.confirm {
            txt(ui, edge - 396., y + 111., "Excluir rotina?", 15., INK);
            if button(
                ui,
                r(edge - 274., y + 91., 130., 40.),
                "Cancelar",
                Icon::Reset,
                PALE,
                INK,
            ) {
                self.confirm = false;
            }
            if button(
                ui,
                r(edge - 133., y + 91., 133., 40.),
                "Confirmar",
                Icon::Delete,
                PALE,
                RED,
            ) {
                let res = self.save(prefs, engine, true);
                self.result(res, "Rotina excluída.");
            }
        } else {
            if dirty {
                if button(
                    ui,
                    r(edge - 274., y + 91., 138., 40.),
                    "Descartar",
                    Icon::Reset,
                    PALE,
                    INK,
                ) {
                    self.select(self.slot.min(self.book.items.len() - 1));
                }
            } else {
                if self.book.items.len() > 1
                    && button(
                        ui,
                        r(edge - 396., y + 91., 118., 40.),
                        "Excluir",
                        Icon::Delete,
                        PALE,
                        RED,
                    )
                {
                    self.confirm = true;
                }
                if button(
                    ui,
                    r(edge - 265., y + 91., 129., 40.),
                    "Nova",
                    Icon::Plus,
                    PALE,
                    INK,
                ) {
                    self.select(self.book.items.len());
                }
            }
            if button(
                ui,
                r(edge - 124., y + 91., 124., 40.),
                "Salvar",
                Icon::Check,
                if dirty { ACCENT } else { PALE },
                INK,
            ) {
                let res = self.save(prefs, engine, false);
                self.result(res, "Rotina salva neste computador.");
            }
        }
        let old = self.draft.clone();
        let half = (w - 18.) / 2.;
        let left = r(x, y + 149., half, 449.);
        let right = left.translate(vec2(half + 18., 0.));
        card(ui, left);
        card(ui, right);
        ui.add_enabled_ui(!self.load_error && !self.confirm, |ui| {
            self.options(ui, left, prefs);
            self.sequence(ui, right);
        });
        if old != self.draft {
            self.message.clear();
        }
        if !self.message.is_empty() {
            label(
                ui,
                x + 24.,
                y + 508.,
                half - 48.,
                &self.message,
                14.,
                if self.error { RED } else { GREEN },
            );
        } else {
            label(
                ui,
                x + 24.,
                y + 508.,
                half - 48.,
                "A prévia usa exemplos e fica sem som.",
                14.,
                MUTED,
            );
        }
        let b = (half - 60.) / 2.;
        let preview = button(
            ui,
            r(x + 24., y + 535., b, 42.),
            "Prévia",
            Icon::Wave,
            PALE,
            WHITE,
        );
        if preview
            || button(
                ui,
                r(x + 36. + b, y + 535., b, 42.),
                "Executar",
                Icon::Play,
                ACCENT,
                INK,
            )
        {
            self.pending = None;
            let res = engine.run_routine(&self.draft, prefs, preview);
            self.result(res, "");
        }
    }
    fn options(&mut self, ui: &mut Ui, rect: Rect, prefs: &Settings) {
        let (x, y, w) = (rect.left() + 24., rect.top(), rect.width() - 48.);
        let routine = &mut self.draft;
        let a = w * 0.58;
        txt(ui, x, y + 31., "Frase de ativação", 15., MUTED);
        txt(ui, x + a + 14., y + 31., "Tratamento", 15., MUTED);
        field(
            ui,
            r(x, y + 50., a, 40.),
            TextEdit::singleline(&mut routine.phrase)
                .hint_text("Bom dia")
                .char_limit(40),
        );
        field(
            ui,
            r(x + a + 14., y + 50., w - a - 14., 40.),
            TextEdit::singleline(&mut routine.address)
                .hint_text("Opcional")
                .char_limit(24),
        );
        let phrase = if routine.phrase.is_empty() {
            "Digite uma frase sem o nome da chamada.".into()
        } else {
            format!("Diga “{}, {}”", routine.phrase, prefs.wake)
        };
        label(ui, x, y + 112., w, &phrase, 15., ACCENT);
        line(ui, x, y + 137., w);
        toggle(
            ui,
            r(x, y + 149., w, 36.),
            if prefs.qwen {
                "Narrar com Jarvis Offline"
            } else if prefs.online {
                "Narrar com Fish Audio"
            } else {
                "Narrar com a voz do Windows"
            },
            &mut routine.speak,
        );
        toggle(
            ui,
            r(x, y + 195., w, 36.),
            "Agendar rotina",
            &mut routine.scheduled,
        );
        ui.add_enabled_ui(routine.scheduled, |ui| {
            field(
                ui,
                r(x, y + 247., 82., 40.),
                TextEdit::singleline(&mut routine.time)
                    .char_limit(5)
                    .hint_text("07:00"),
            );
            let d = (w - 94.) / 7.;
            for (i, day) in ["S", "T", "Q", "Q", "S", "S", "D"].iter().enumerate() {
                let c = pos2(x + 94. + d * (0.5 + i as f32), y + 267.);
                let area = Rect::from_center_size(c, vec2(d - 4., 38.));
                let name = [
                    "Segunda", "Terça", "Quarta", "Quinta", "Sexta", "Sábado", "Domingo",
                ][i];
                let hit = ui
                    .interact(area, ui.id().with(("day", i)), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(name);
                if hit.clicked() {
                    routine.days[i] = !routine.days[i];
                }
                let on = routine.days[i];
                hit.widget_info(|| {
                    WidgetInfo::selected(WidgetType::Checkbox, ui.is_enabled(), on, name)
                });
                ui.painter()
                    .circle_filled(c, 17., if on { ACCENT } else { PALE });
                ui.painter().text(
                    c,
                    Align2::CENTER_CENTER,
                    *day,
                    strong(14.),
                    if on { BG } else { INK },
                );
                focus_ring(ui, area, 17., &hit);
            }
        });
        txt(
            ui,
            x,
            y + 311.,
            "Horário local, com o Sky Jarvis aberto.",
            14.,
            MUTED,
        );
        line(ui, x, y + 335., w);
    }
    fn sequence(&mut self, ui: &mut Ui, rect: Rect) {
        let (x, y, w) = (rect.left() + 24., rect.top(), rect.width() - 48.);
        let active = &self.draft.steps;
        title(ui, x, y + 33., "Sequência", 20., INK);
        let count = active.len();
        txt(
            ui,
            x + w - 89.,
            y + 34.,
            format!("{count} de 9 ativos"),
            14.,
            ACCENT,
        );
        let mut blocks = active.clone();
        blocks.extend(Block::ALL.into_iter().filter(|b| !active.contains(b)));
        for (i, b) in blocks.into_iter().enumerate() {
            let cy = y + 67. + i as f32 * 36.;
            let on = i < count;
            if i != 0 {
                line(ui, x, cy - 18., w);
            }
            if on {
                ui.painter().circle_filled(pos2(x + 15., cy), 14., PALE);
                ui.painter().text(
                    pos2(x + 15., cy),
                    Align2::CENTER_CENTER,
                    (i + 1).to_string(),
                    strong(14.),
                    ACCENT,
                );
            } else {
                icon(ui.painter(), pos2(x + 15., cy), glyph(b), 19., MUTED);
            }
            ui.push_id(b.title(), |ui| {
                let mut enabled = on;
                toggle(
                    ui,
                    r(x + 42., cy - 17., w - 42., 34.),
                    if b == Block::News {
                        "Tecnologia · 3 notícias"
                    } else {
                        b.title()
                    },
                    &mut enabled,
                );
                if enabled != on {
                    self.draft.toggle(b);
                } else if on {
                    if i > 0
                        && small(
                            ui,
                            r(x + w - 143., cy - 16., 32., 32.),
                            Icon::Up,
                            "Mover para cima",
                        )
                    {
                        self.draft.steps.swap(i, i - 1);
                    }
                    if i + 1 < count
                        && small(
                            ui,
                            r(x + w - 105., cy - 16., 32., 32.),
                            Icon::Down,
                            "Mover para baixo",
                        )
                    {
                        self.draft.steps.swap(i, i + 1);
                    }
                }
            });
        }
        line(ui, x, y + 379., w);
        let connected = self.calendar.connected;
        let tint = if connected { GREEN } else { MUTED };
        ui.painter().circle_filled(pos2(x + 5., y + 413.), 4., tint);
        txt(
            ui,
            x + 18.,
            y + 413.,
            if connected {
                "Agenda conectada"
            } else {
                "Sem agenda"
            },
            14.,
            tint,
        );
        if button(
            ui,
            r(x + w - 202., y + 393., 202., 40.),
            if connected {
                "Gerenciar agenda"
            } else {
                "Conectar agenda"
            },
            Icon::Chevron,
            PALE,
            WHITE,
        ) {
            self.calendar.visible = true;
        }
    }

    fn present(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        v: &Presentation,
        engine: &Engine,
        texture: TextureId,
    ) {
        let (x, y, w) = (area.left(), area.top(), area.width());
        let n = v.steps.len();
        let index = self.review.unwrap_or(v.index);
        let current = v.steps[index].as_ref();
        let mode = if v.preview {
            "Prévia sem som"
        } else {
            "Rotina"
        };
        label(
            ui,
            x,
            y + 112.,
            w - 255.,
            &format!("{mode}   ·   {}", v.title),
            23.,
            INK,
        );
        if v.active {
            if button(
                ui,
                r(x + w - 168., y + 91., 168., 40.),
                "Encerrar",
                Icon::Stop,
                PALE,
                INK,
            ) {
                engine.control_routine(Action::Stop);
            }
        } else if button(
            ui,
            r(x + w - 210., y + 91., 210., 40.),
            "Voltar ao editor",
            Icon::List,
            ACCENT,
            INK,
        ) {
            self.showing = false;
        }
        let a = w * 0.53;
        let right = x + a + 18.;
        let b = w - a - 18.;
        card(ui, r(x, y + 149., a, 449.));
        card(ui, r(right, y + 149., b, 449.));
        let ax = x + 28.;
        let width = a - 56.;
        let active = current.map(|c| c.block.title()).unwrap_or("Consultando…");
        let kicker = if v.active {
            format!("{} de {}    /    {}", index + 1, n, active)
        } else if self.review.is_some() {
            format!("Revisão    /    {active}")
        } else if v.note == "Rotina interrompida." {
            "Interrompida".into()
        } else {
            "Resumo finalizado".into()
        };
        label(ui, ax, y + 196., width - 86., &kicker, 17., ACCENT);
        orb(
            ui,
            texture,
            pos2(x + a - 68., y + 218.),
            86.,
            engine.level(),
            v.active,
        );
        if let Some(item) = current {
            label(
                ui,
                ax,
                y + 297.,
                width,
                &item.value,
                42.,
                if item.failed { RED } else { WHITE },
            );
            if matches!(item.block, Block::Agenda | Block::News) {
                let p = ui.painter();
                let mut size = 18.;
                let mut g = p.layout(item.detail.clone(), strong(size), INK, width);
                while g.size().y > 77. && size > 12. {
                    size -= 1.;
                    g = p.layout(item.detail.clone(), strong(size), INK, width);
                }
                p.galley(pos2(ax, y + 323.), g, INK);
            } else {
                label(ui, ax, y + 351., width, &item.detail, 18., INK);
            }
            let stamp = if v.preview && !matches!(item.block, Block::Agenda | Block::News) {
                "Dados de exemplo"
            } else {
                &item.stamp
            };
            label(ui, ax, y + 407., width, stamp, 15., MUTED);
        } else if v.active {
            txt(ui, ax, y + 312., "Buscando dados…", 24., INK);
        } else {
            txt(ui, ax, y + 312., "Bloco sem dados", 24., MUTED);
        }
        let step = (width + 6.) / n.min(32) as f32;
        for (i, entry) in v.steps.iter().skip(index / 32 * 32).take(32).enumerate() {
            ui.painter().rect_filled(
                r(ax + i as f32 * step, y + 433., step - 6., 5.),
                3,
                if i == index % 32 && v.active {
                    ACCENT
                } else if entry.is_some() {
                    GREEN
                } else {
                    LINE
                },
            );
        }
        if let Some(link) = current.and_then(|item| item.link.as_ref()) {
            if button(
                ui,
                r(ax, y + 456., width, 38.),
                "Abrir notícia na fonte",
                Icon::Chevron,
                PALE,
                ACCENT,
            ) {
                ui.ctx().open_url(OpenUrl::new_tab(link));
            }
        } else {
            let note = if !v.note.is_empty() {
                &v.note
            } else if !v.active && v.preview {
                "Prévia concluída com dados de exemplo."
            } else if v.preview {
                "Prévia local, sem usar microfone ou créditos."
            } else {
                "Dados e horários de cada fonte aparecem no cartão."
            };
            let message = ui.painter().layout(
                note.to_owned(),
                FontId::proportional(14.),
                if v.note.is_empty() || v.note == Presentation::ESTIMATED {
                    MUTED
                } else {
                    RED
                },
                width,
            );
            ui.painter()
                .with_clip_rect(r(ax, y + 445., width, 65.))
                .galley(pos2(ax, y + 475. - message.size().y * 0.5), message, WHITE);
        }
        let bw = (width - 12.) / 2.;
        if v.active {
            if button(
                ui,
                r(ax, y + 520., bw, 46.),
                "Repetir",
                Icon::Reset,
                PALE,
                WHITE,
            ) {
                engine.control_routine(Action::Repeat);
            }
            if button(
                ui,
                r(ax + bw + 12., y + 520., bw, 46.),
                if index + 1 == n { "Concluir" } else { "Pular" },
                Icon::Chevron,
                ACCENT,
                INK,
            ) {
                engine.control_routine(Action::Next);
            }
        } else if button(
            ui,
            r(ax, y + 520., width, 46.),
            "Próximo cartão",
            Icon::Reset,
            PALE,
            INK,
        ) {
            self.review = (index + 1..n)
                .chain(0..=index)
                .find(|i| v.steps[*i].is_some());
        }
        title(ui, right + 25., y + 188., "Resumo", 19., INK);
        let visible = 6;
        if v.active || self.review.is_some() {
            self.list_start = index / visible * visible;
        }
        if n > visible {
            if !v.active
                && self.list_start > 0
                && small(
                    ui,
                    r(right + b - 174., y + 172., 32., 32.),
                    Icon::Up,
                    "Página anterior",
                )
            {
                self.list_start -= visible;
                self.review = None;
            }
            if !v.active
                && self.list_start + visible < n
                && small(
                    ui,
                    r(right + b - 52., y + 172., 32., 32.),
                    Icon::Down,
                    "Próxima página",
                )
            {
                self.list_start += visible;
                self.review = None;
            }
            let from = self.list_start;
            txt(
                ui,
                right + b - 134.,
                y + 188.,
                format!("{}–{} de {n}", from + 1, (from + visible).min(n)),
                14.,
                MUTED,
            );
        }
        let dy = (365. / n.min(visible) as f32).min(76.);
        for (i, step) in v
            .steps
            .iter()
            .enumerate()
            .skip(self.list_start)
            .take(visible)
        {
            let cy = y + 215. + dy * (0.5 + (i - self.list_start) as f32);
            let row = r(right + 13., cy - dy / 2. + 2., b - 26., dy - 4.);
            let mut hot = false;
            if !v.active && step.is_some() {
                let resp = ui
                    .interact(row, ui.id().with(("review", i)), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                if resp.clicked() {
                    self.review = Some(i);
                }
                focus_ring(ui, row, 16., &resp);
                hot = resp.hovered();
            }
            if i == index || hot {
                ui.painter().rect_filled(
                    r(right + 13., cy - dy / 2. + 2., b - 26., dy - 4.),
                    16,
                    PALE,
                );
            }
            if let Some(item) = step {
                icon(
                    ui.painter(),
                    pos2(right + 40., cy),
                    glyph(item.block),
                    21.,
                    if item.failed { RED } else { ACCENT },
                );
                let multi = matches!(item.block, Block::News | Block::Agenda);
                txt(
                    ui,
                    right + 64.,
                    cy - 10.,
                    if multi {
                        item.value.as_str()
                    } else {
                        item.block.title()
                    },
                    14.,
                    MUTED,
                );
                let content = if multi { &item.detail } else { &item.value };
                let short = if content.chars().count() > 33 {
                    format!("{}…", content.chars().take(32).collect::<String>())
                } else {
                    content.clone()
                };
                label(
                    ui,
                    right + 64.,
                    cy + 10.,
                    b - 92.,
                    &short,
                    17.,
                    if item.failed { RED } else { INK },
                );
            } else {
                let state = if i == index && v.active {
                    "Consultando…"
                } else if i < index {
                    "Pulado"
                } else if v.active {
                    "A seguir"
                } else {
                    "Não executado"
                };
                txt(
                    ui,
                    right + 33.,
                    cy,
                    format!("{}    {}    ·    {state}", i + 1, v.blocks[i].title()),
                    15.,
                    MUTED,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn editor_buttons_reorder_toggle_and_preview() {
        let engine = Engine::default();
        let mut prefs = Settings::default();
        let mut editor = Editor::new(&engine, &prefs);
        editor.book = Book::default();
        editor.load_error = false;
        editor.select(0);
        let ctx = Context::default();
        theme(&ctx);
        let mut click = |panel: &mut Editor, x: f32, y: f32| {
            let pos = pos2(x, y);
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
                        screen_rect: Some(r(0., 0., 980., 680.)),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().show(ctx, |ui| {
                            panel.show(
                                ui,
                                r(20., 0., 928., 610.),
                                &mut prefs,
                                &engine,
                                TextureId::default(),
                                false,
                            )
                        });
                    },
                );
            }
        };
        click(&mut editor, 835., 216.);
        assert_eq!(&editor.draft.steps[..2], &[Block::Clock, Block::Greeting]);
        assert_eq!(editor.draft.steps.len(), 6);
        click(&mut editor, 899., 468.);
        assert_eq!(editor.draft.steps.last(), Some(&Block::Euro));
        click(&mut editor, 421., 362.);
        assert!(editor.draft.scheduled);
        click(&mut editor, 160., 416.);
        assert!(!editor.draft.days[0]);
        click(&mut editor, 724., 112.);
        assert_eq!(editor.draft, Routine::default());
        click(&mut editor, 125., 555.);
        assert!(engine.presentation().preview);
        assert!(engine.presenting());
        click(&mut editor, 864., 110.);
        let t = Instant::now();
        while engine.presenting() {
            assert!(t.elapsed() < Duration::from_secs(2));
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!engine.playing());
    }
}
