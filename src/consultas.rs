//! Public data cards. Only explicit user searches send a city name.
use crate::{paint::*, ui::fit};
use eframe::egui::*;
use sky_jarvis::{
    engine::Engine,
    queries::{self, Answer, City, Currency, Query},
    settings::{FollowUp, Settings},
};
use std::{
    sync::mpsc::{self, Receiver},
    thread,
};

#[derive(Default)]
pub struct Panel {
    city: String,
    editing: bool,
    results: Vec<City>,
    search: Option<Receiver<Result<Vec<City>, String>>>,
    error: String,
    weather: Option<Answer>,
    price: Option<Answer>,
    loading: Option<Query>,
}
fn label(ui: &Ui, x: f32, y: f32, w: f32, text: &str, size: f32, color: Color32) {
    let g = fit(ui, text, size, w, color);
    ui.painter().galley(pos2(x, y - g.size().y / 2.), g, color);
}
impl Panel {
    pub fn loading(&mut self, q: Option<Query>) {
        self.loading = q;
    }
    pub fn answer(&mut self, a: Answer) {
        self.loading = None;
        match a.query {
            Query::Weather { .. } => self.weather = Some(a),
            Query::Rate(_) => self.price = Some(a),
        }
    }
    fn search(&mut self) {
        let input = self.city.clone();
        let (tx, rx) = mpsc::channel();
        self.results.clear();
        self.error.clear();
        self.search = Some(rx);
        thread::spawn(move || {
            let _ = tx.send(queries::search(&input).map_err(|e| e.to_string()));
        });
    }
    fn picker(&mut self, ui: &mut Ui, rect: Rect, prefs: &mut Settings, engine: &Engine) {
        let x = rect.left() + 22.;
        let w = rect.width() - 44.;
        let y = rect.top();
        if let Some(rx) = &self.search
            && let Ok(results) = rx.try_recv()
        {
            self.search = None;
            match results {
                Ok(cities) => self.results = cities,
                Err(e) => self.error = e,
            }
        }
        let resp = field(
            ui,
            r(x, y + 57., w - 118., 39.),
            TextEdit::singleline(&mut self.city)
                .char_limit(75)
                .hint_text("Nome do município"),
        );
        if resp.changed() {
            self.results.clear();
            self.error.clear();
            self.search = None;
        }
        if self.search.is_none() {
            if button(
                ui,
                r(x + w - 108., y + 57., 108., 39.),
                "Buscar",
                Icon::Chevron,
                ACCENT,
                BG,
            ) || (resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
            {
                self.search();
            }
        } else {
            txt(ui, x + w - 100., y + 76., "Buscando…", 15., MUTED);
        }
        if !self.results.is_empty() {
            txt(ui, x, y + 119., "Confirme sua cidade e estado", 14., MUTED);
            let mut selected = None;
            ui.scope_builder(UiBuilder::new().max_rect(r(x, y + 136., w, 108.)), |ui| {
                ScrollArea::vertical()
                    .id_salt("cidades")
                    .max_height(108.)
                    .show(ui, |ui| {
                        for city in &self.results {
                            if ui
                                .add_sized(
                                    [w - 12., 31.],
                                    Button::new(RichText::new(city.label()).color(INK).size(15.))
                                        .corner_radius(10)
                                        .fill(PALE),
                                )
                                .clicked()
                            {
                                selected = Some(city.clone());
                            }
                        }
                    });
            });
            if let Some(city) = selected {
                prefs.city = Some(city);
                self.editing = false;
                self.results.clear();
                self.weather = None;
                engine.query(Query::Weather { tomorrow: false }, prefs);
            }
        } else {
            if self.error.is_empty() {
                txt(
                    ui,
                    x,
                    y + 132.,
                    "Busque sua cidade no Brasil e confirme o estado.",
                    15.,
                    INK,
                );
                txt(
                    ui,
                    x,
                    y + 160.,
                    "A previsão usa as coordenadas da cidade.",
                    15.,
                    MUTED,
                );
            } else {
                label(ui, x, y + 134., w, &self.error, 15., RED);
            }
            if prefs.city.is_some()
                && button(
                    ui,
                    r(x, y + 192., 134., 36.),
                    "Cancelar",
                    Icon::Reset,
                    PALE,
                    INK,
                )
            {
                self.editing = false;
                self.search = None;
                self.error.clear();
            }
        }
    }
    fn card(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        weather: bool,
        prefs: &mut Settings,
        engine: &Engine,
        locked: bool,
    ) {
        card(ui, rect);
        let x = rect.left() + 22.;
        let w = rect.width() - 44.;
        let y = rect.top();
        let (heading, provider, symbol, tint) = if weather {
            ("Clima", "Open-Meteo", Icon::Cloud, ACCENT)
        } else {
            ("Cotações", "AwesomeAPI", Icon::Chart, GREEN)
        };
        icon(ui.painter(), pos2(x + 11., y + 31.), symbol, 23., tint);
        title(ui, x + 32., y + 31., heading, 20., INK);
        ui.painter().text(
            pos2(x + w, y + 31.),
            Align2::RIGHT_CENTER,
            provider,
            FontId::proportional(14.),
            MUTED,
        );
        if weather && (self.editing || prefs.city.is_none()) {
            if locked {
                txt(
                    ui,
                    x,
                    y + 105.,
                    "Escolha uma cidade para usar a previsão.",
                    16.,
                    INK,
                );
                txt(
                    ui,
                    x,
                    y + 141.,
                    "Pause a escuta para configurar o clima.",
                    15.,
                    MUTED,
                );
            } else {
                self.picker(ui, rect, prefs, engine);
            }
            return;
        }
        let pending = self
            .loading
            .filter(|query| matches!(query, Query::Weather { .. }) == weather);
        let result = if weather { &self.weather } else { &self.price };
        if let Some(city) = prefs.city.as_ref().filter(|_| weather) {
            label(ui, x, y + 75., w - 108., &city.label(), 16., INK);
            if !locked
                && pending.is_none()
                && button(
                    ui,
                    r(x + w - 96., y + 58., 96., 34.),
                    "Trocar",
                    Icon::Reset,
                    PALE,
                    INK,
                )
            {
                self.editing = true;
                self.city.clear();
                self.results.clear();
                self.error.clear();
            }
        } else if let Some(a) = result {
            title(
                ui,
                x,
                y + 75.,
                format!("{}  ·  {}", a.query.title(), a.detail),
                16.,
                INK,
            );
        } else {
            txt(
                ui,
                x,
                y + 75.,
                "Última cotação de compra em reais",
                16.,
                INK,
            );
        }
        if let Some(query) = pending {
            title(
                ui,
                x,
                y + 128.,
                format!("Consultando {}…", query.title().to_lowercase()),
                18.,
                ACCENT,
            );
        } else if let Some(a) = result {
            label(ui, x, y + 117., w - 118., &a.value, 30., WHITE);
            if button(
                ui,
                r(x + w - 100., y + 99., 100., 35.),
                "Ouvir",
                Icon::Sound,
                PALE,
                INK,
            ) {
                engine.speak_answer(a, prefs);
            }
            let note = if weather {
                a.detail.clone()
            } else {
                "Confira a data da última atualização.".into()
            };
            label(ui, x, y + 157., w, &note, 15., INK);
            let stamp = if weather {
                format!("{}   ·   {}", a.query.title(), a.stamp)
            } else {
                format!("Atualização   ·   {}", a.stamp)
            };
            txt(ui, x, y + 182., stamp, 14., MUTED);
        } else {
            title(
                ui,
                x,
                y + 122.,
                if weather {
                    "Consulte a previsão"
                } else {
                    "Selecione uma moeda"
                },
                20.,
                WHITE,
            );
            let hint = if weather {
                "vai chover amanhã?"
            } else {
                "quanto está o dólar?"
            };
            label(
                ui,
                x,
                y + 160.,
                w,
                &format!("“{}, {hint}”", prefs.wake),
                16.,
                MUTED,
            );
        }
        let count = if weather { 2 } else { 3 };
        let bw = (w - 10. * (count - 1) as f32) / count as f32;
        for i in 0..count {
            let (q, text) = if weather {
                (
                    Query::Weather { tomorrow: i == 1 },
                    if i == 0 { "Hoje" } else { "Amanhã" },
                )
            } else {
                let c = Currency::ALL[i];
                (Query::Rate(c), c.label())
            };
            let selected = result.as_ref().is_some_and(|a| a.query == q);
            if button(
                ui,
                r(x + i as f32 * (bw + 10.), y + 201., bw, 37.),
                text,
                if selected { Icon::Reset } else { Icon::Chevron },
                if selected { ACCENT } else { PALE },
                INK,
            ) && self.loading.is_none()
            {
                engine.query(q, prefs);
            }
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        prefs: &mut Settings,
        engine: &Engine,
        locked: bool,
    ) {
        let x = area.left();
        let w = area.width();
        let top = area.top();
        let half = (w - 18.) / 2.;
        let voice = if prefs.online {
            "Fish Audio"
        } else {
            "Windows"
        };
        title(ui, x, top + 111., "Consultas diretas", 22., INK);
        ui.add_enabled_ui(!locked, |ui| {
            toggle(
                ui,
                r(x + w - 274., top + 91., 274., 40.),
                &format!("Responder por voz · {voice}"),
                &mut prefs.speak_queries,
            );
        });
        for (i, weather) in [true, false].into_iter().enumerate() {
            ui.push_id(("lookup", i), |ui| {
                self.card(
                    ui,
                    r(x + i as f32 * (half + 18.), top + 142., half, 257.),
                    weather,
                    prefs,
                    engine,
                    locked,
                );
            });
        }
        let y = top + 416.;
        card(ui, r(x, y, w, 181.));
        let a = x + 24.;
        title(ui, a, y + 34., "Microfone do Skydive", 19., INK);
        txt(ui, a, y + 65., "Depois da resposta", 15., MUTED);
        let choices = [FollowUp::AfterReply, FollowUp::Questions, FollowUp::Always];
        let mut current = choices
            .iter()
            .position(|m| prefs.follow_up == *m)
            .unwrap_or(0);
        ui.add_enabled_ui(!locked, |ui| {
            tabs(
                ui,
                "follow",
                r(x + w - 610., y + 21., 586., 48.),
                &[
                    ("Silenciar", Icon::Mute),
                    ("Só se perguntar", Icon::Mic),
                    ("Sempre ouvir", Icon::Wave),
                ],
                &mut current,
            );
            prefs.follow_up = choices[current];
            line(ui, a, y + 87., w - 48.);
            let always = prefs.follow_up == FollowUp::Always;
            title(
                ui,
                a,
                y + 116.,
                "Tempo sem atividade",
                15.5,
                if always { MUTED } else { INK },
            );
            ui.add_enabled_ui(!always, |ui| {
                slider(
                    ui,
                    r(a + 228., y + 99., w - 278., 34.),
                    "Tempo sem atividade",
                    &mut prefs.idle_seconds,
                    5..=90,
                    5.,
                    " s",
                );
            });
        });
        let hint = match prefs.follow_up {
            FollowUp::Always => {
                "Diga “Parar” para silenciar o Skydive. O Sky Jarvis continua aguardando sua chamada."
            }
            _ if !prefs.read => {
                "Leitura automática desligada. O microfone será silenciado apenas por inatividade."
            }
            FollowUp::AfterReply => {
                "Silencia depois da leitura ou por inatividade. O Sky Jarvis continua aguardando sua chamada."
            }
            FollowUp::Questions => {
                "Se a resposta terminar em pergunta, o Skydive aguarda sua fala até o limite de inatividade."
            }
        };
        label(ui, a, y + 154., w - 48., hint, 14.5, MUTED);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    struct Screen {
        ctx: Context,
        panel: Panel,
        prefs: Settings,
        engine: Engine,
    }
    impl Screen {
        fn draw(&mut self, events: Vec<Event>, locked: bool) {
            let _ = self.ctx.run(
                RawInput {
                    screen_rect: Some(r(0., 0., 980., 680.)),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        self.panel.show(
                            ui,
                            r(20., 0., 928., 620.),
                            &mut self.prefs,
                            &self.engine,
                            locked,
                        )
                    });
                },
            );
        }
        fn click(&mut self, x: f32, y: f32, locked: bool) {
            let pos = pos2(x, y);
            self.draw(vec![Event::PointerMoved(pos)], locked);
            for pressed in [true, false] {
                self.draw(
                    vec![Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    }],
                    locked,
                );
            }
        }
        fn check_answer(&mut self, query: Query) {
            use sky_jarvis::engine::Event as Message;
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(12) {
                match self.engine.poll() {
                    Some(Message::Answer(a)) => {
                        assert_eq!(a.query, query);
                        self.panel.answer(a);
                        return;
                    }
                    Some(Message::LookupError(e)) => panic!("{e}"),
                    Some(Message::Voice(_)) => panic!("manual lookup started voice playback"),
                    _ => thread::sleep(Duration::from_millis(40)),
                }
            }
            panic!("lookup timed out");
        }
    }

    #[test]
    #[ignore = "consults public APIs with a synthetic profile and no audio"]
    fn button_flow() {
        let mut s = Screen {
            ctx: Context::default(),
            panel: Panel::default(),
            prefs: Settings::default(),
            engine: Engine::default(),
        };
        theme(&s.ctx);
        s.draw(vec![], false);
        s.click(620., 458., false);
        assert_eq!(s.prefs.follow_up, FollowUp::Questions);
        s.click(825., 458., true);
        assert_eq!(s.prefs.follow_up, FollowUp::Questions);
        s.click(825., 458., false);
        assert_eq!(s.prefs.follow_up, FollowUp::Always);
        s.click(434., 458., false);
        assert_eq!(s.prefs.follow_up, FollowUp::AfterReply);
        s.click(918., 111., false);
        assert!(!s.prefs.speak_queries);
        s.panel.city = "São Paulo".into();
        s.click(398., 218., false);
        let start = Instant::now();
        while s.panel.search.is_some() && start.elapsed() < Duration::from_secs(12) {
            thread::sleep(Duration::from_millis(50));
            s.draw(vec![], false);
        }
        assert!(!s.panel.results.is_empty(), "{}", s.panel.error);
        s.click(105., 291., false);
        assert!(s.prefs.city.is_some());
        s.check_answer(Query::Weather { tomorrow: false });
        s.click(320., 361., false);
        s.check_answer(Query::Weather { tomorrow: true });
        s.click(565., 361., true);
        s.check_answer(Query::Rate(Currency::Dollar));
        assert!(!s.engine.playing());
    }
}
