use crate::paint::*;
use eframe::egui::*;
use sky_jarvis::reader::State as Reading;
use sky_jarvis::speech::Stage;
use sky_jarvis::{
    commands::Command,
    engine::{Engine, Event, Mode},
    model, qwen,
    settings::{Settings, Training, valid_name},
};
use std::time::{Duration, Instant};
const PAGES: [(&str, Icon); 7] = [
    ("Visão geral", Icon::Home),
    ("Treinar voz", Icon::Mic),
    ("Voz e leitura", Icon::Sound),
    ("Consultas", Icon::Cloud),
    ("Rotinas", Icon::List),
    ("WhatsApp", Icon::Chat),
    ("Ajustes", Icon::Sliders),
];
pub struct App {
    sky: crate::sky::Sky,
    voice_orb: VoiceOrb,
    engine: Engine,
    inbox: crate::inbox::Panel,
    routines: crate::rotinas::Editor,
    floating: Option<sky_orb::Controller>,
    reading: Reading,
    voice_stage: Stage,
    voice_since: Instant,
    reading_updated: Instant,
    permission: crate::permission::Permission,
    fish: crate::fish_form::Form,
    offline: crate::voice_form::Form,
    consultas: crate::consultas::Panel,
    settings: Settings,
    training: Training,
    devices: Vec<String>,
    voices: Vec<String>,
    page: usize,
    mode: Option<Mode>,
    ready: bool,
    installed: bool,
    downloading: bool,
    status: String,
    error: bool,
    level: f32,
    name: String,
    confirm: bool,
    started: Instant,
}
impl App {
    pub fn new(ctx: &Context) -> Self {
        theme(ctx);
        let settings = Settings::load();
        if !cfg!(any(test, feature = "screenshot")) {
            qwen::preload(&settings);
        }
        let training = Training::load(&settings.wake);
        let name = settings.wake.clone();
        let engine = Engine::default();
        let routines = crate::rotinas::Editor::new(&engine, &settings);
        let feed = engine.routine_feed();
        let page = if std::env::args_os().any(|arg| arg == "--whatsapp") {
            5
        } else if std::env::args_os()
            .any(|arg| arg == "--routines" || arg == "--routine-preview" || arg == "--calendar")
        {
            4
        } else if std::env::args_os().any(|arg| arg == "--queries") {
            3
        } else if std::env::args_os().any(|arg| arg == "--voice-settings") {
            2
        } else if cfg!(feature = "screenshot") {
            std::env::var("SKY_JARVIS_PAGE")
                .ok()
                .and_then(|s| s.parse().ok())
                .filter(|p| *p < PAGES.len())
                .unwrap_or(0)
        } else {
            0
        };
        Self {
            sky: crate::sky::Sky::new(ctx),
            voice_orb: VoiceOrb::default(),
            engine,
            inbox: crate::inbox::Panel::new(),
            routines,
            floating: if cfg!(any(test, feature = "screenshot")) || !settings.floating_orb {
                None
            } else {
                sky_orb::Controller::with_feed(true, feed).ok()
            },
            reading: Reading::default(),
            voice_stage: Stage::Complete,
            voice_since: Instant::now(),
            reading_updated: Instant::now(),
            permission: crate::permission::Permission::new(),
            fish: crate::fish_form::Form::new(),
            offline: Default::default(),
            consultas: crate::consultas::Panel::default(),
            settings,
            training,
            devices: vec![],
            voices: vec![],
            page,
            mode: None,
            ready: false,
            installed: model::installed(),
            downloading: false,
            status: String::new(),
            error: false,
            level: 0.,
            name,
            confirm: false,
            started: Instant::now(),
        }
    }
    fn message(&mut self, text: impl Into<String>, error: bool) {
        self.status = text.into();
        self.error = error;
    }
    fn events(&mut self) {
        if self.settings.floating_orb && self.floating.as_ref().is_some_and(|orb| !orb.enabled()) {
            self.settings.floating_orb = false;
            if let Err(e) = self.settings.save() {
                self.message(e.to_string(), true);
            }
        }
        while let Some(e) = self.engine.poll() {
            match e {
                Event::Notices(batch) => self.inbox.receive(batch, &self.engine),
                Event::Dictation(key, start, text) => {
                    self.inbox
                        .voice(key, start, text, &self.engine, &self.settings)
                }
                Event::Looking(q) => {
                    self.consultas.loading(Some(q));
                    self.message(format!("Consultando {}…", q.title().to_lowercase()), false);
                }
                Event::Answer(a) => {
                    self.message(
                        format!(
                            "{}   ·   {}   ·   {}   ·   {}",
                            a.query.title(),
                            a.value,
                            a.detail,
                            a.stamp
                        ),
                        false,
                    );
                    self.consultas.answer(a);
                }
                Event::LookupError(msg) => {
                    self.consultas.loading(None);
                    self.message(msg, true);
                }
                Event::Voice(stage) => {
                    self.voice_stage = stage;
                    self.voice_since = Instant::now();
                    if stage == Stage::Complete {
                        self.reading = Reading::Sent;
                        self.reading_updated = Instant::now();
                        self.message("Leitura concluída.", false);
                    }
                }
                Event::Reading(state) => {
                    if !matches!(state, Reading::WaitingWindow | Reading::WaitingText)
                        || !matches!(
                            self.reading,
                            Reading::Sensitive | Reading::MissingPrefix | Reading::Sent
                        )
                        || self.reading_updated.elapsed() > Duration::from_secs(10)
                    {
                        self.reading = state;
                        self.reading_updated = Instant::now();
                    }
                }
                Event::Access(level) => self.permission.state = level,
                Event::AccessResult(result) => {
                    self.permission.busy = false;
                    match result {
                        Ok(msg) => self.message(msg, false),
                        Err(e) => self.message(e, true),
                    }
                }
                Event::Devices(list) => self.devices = list,
                Event::Voices(list) => self.voices = list,
                Event::Ready => {
                    self.ready = true;
                    self.started = Instant::now();
                    self.message(
                        match self.mode {
                            Some(Mode::Test) => format!(
                                "Teste local ativo. Diga “{}” ou um comando de parada.",
                                self.settings.wake
                            ),
                            Some(Mode::Train) => format!(
                                "Gravando amostra. Diga “{}” e aguarde um instante.",
                                self.settings.wake
                            ),
                            _ => format!(
                                "Aguardando “{}”. Você pode minimizar esta janela.",
                                self.settings.wake
                            ),
                        },
                        false,
                    )
                }
                Event::Sample(sample, transcript) => {
                    if self.training.samples.len() < 5 {
                        self.training.samples.push(sample);
                        if let Err(e) = self.training.save() {
                            self.training.samples.pop();
                            self.message(e.to_string(), true);
                        } else {
                            let n = self.training.samples.len();
                            let detail = if transcript.is_empty() {
                                "Sem transcrição".into()
                            } else {
                                format!("Ouvi “{transcript}”")
                            };
                            self.message(
                                format!("{detail}. Amostra {n} de 5 salva neste computador."),
                                false,
                            );
                        }
                    }
                }
                Event::Test(text, cmd, ms, acoustic) => {
                    let direct = sky_jarvis::queries::recognize(&text, &self.settings.wake);
                    let routine = self
                        .routines
                        .book
                        .find(&text, &self.settings.wake)
                        .is_some();
                    let result = match cmd {
                        _ if routine => "Rotina reconhecida",
                        _ if direct.is_some() => "Consulta reconhecida",
                        Command::Wake if acoustic => "Chamada pelo perfil",
                        Command::Wake => "Chamada reconhecida",
                        Command::Mute => "Parada reconhecida",
                        Command::Other => "Comando não reconhecido",
                    };
                    self.message(
                        format!("{result}   ·   “{text}”   ·   {ms} ms de reconhecimento"),
                        cmd == Command::Other && direct.is_none() && !routine,
                    );
                }
                Event::Error(msg) => self.message(msg, true),
                Event::Status(msg) => self.message(msg, false),
                Event::Installed(result) => {
                    self.downloading = false;
                    self.installed = model::installed();
                    match result {
                        Ok(()) => self.message("Parakeet v3 pronto para uso.", false),
                        Err(msg) => self.message(msg, true),
                    }
                }
                Event::Done => {
                    self.inbox.reset(&self.engine);
                    self.consultas.loading(None);
                    self.engine.stop();
                    self.mode = None;
                    self.ready = false;
                }
            }
        }
        self.level = if self.ready {
            (self.engine.level() * 10.)
                .clamp(0., 1.)
                .max(self.level * 0.84)
        } else {
            0.
        };
    }
    fn start(&mut self, mode: Mode) {
        if self.downloading {
            return;
        }
        if !self.installed {
            self.page = 6;
            self.message("Baixe o Parakeet v3 para começar.", false);
            return;
        }
        if mode == Mode::Live
            && self.settings.read
            && self.settings.online
            && let Some(message) = self.fish.warning()
        {
            self.page = 2;
            self.message(message, true);
            return;
        }
        self.confirm = false;
        self.reading = Reading::default();
        self.consultas.loading(None);
        self.inbox.reset(&self.engine);
        self.mode = Some(mode);
        self.ready = false;
        self.message("Preparando o Parakeet v3 e o microfone…", false);
        self.engine
            .start(mode, self.settings.clone(), self.training.clone());
    }
    fn stop(&mut self) {
        self.inbox.reset(&self.engine);
        self.consultas.loading(None);
        self.engine.stop();
        self.mode = None;
        self.ready = false;
        self.message(
            "Escuta local interrompida. O microfone do Skydive tem controle próprio.",
            false,
        );
    }
    fn download(&mut self) {
        self.downloading = true;
        self.engine.install();
        self.message("Verificando arquivos do modelo…", false);
    }
    fn playback(&self) -> (&'static str, String, Color32) {
        let elapsed = format!("Aguardando há {} s", self.voice_since.elapsed().as_secs());
        let (label, hint, col) = if self.engine.failure().is_some() {
            ("Falha de leitura", "Trecho disponível", RED)
        } else if self.engine.playing() {
            match self.voice_stage {
                Stage::Local => ("Jarvis Offline", elapsed.as_str(), ACCENT),
                Stage::Contacting => ("Fish Audio", elapsed.as_str(), ACCENT),
                Stage::Retrying => ("2ª tentativa", elapsed.as_str(), ACCENT),
                Stage::Playing => ("Reproduzindo", "Saída do Windows", GREEN),
                Stage::Complete => ("Preparando voz", "Aguarde", ACCENT),
            }
        } else if !self.settings.read {
            ("Leitura desligada", "Ative em Voz e leitura", MUTED)
        } else if self.mode != Some(Mode::Live) || !self.ready {
            ("Leitura pausada", "Inicie a escuta", MUTED)
        } else {
            let state = if matches!(
                self.reading,
                Reading::Sent | Reading::Sensitive | Reading::MissingPrefix
            ) && self.reading_updated.elapsed() > Duration::from_secs(14)
            {
                Reading::WaitingText
            } else {
                self.reading
            };
            match state {
                Reading::WaitingWindow => ("Leitura ativa", "Aguardando janela", GREEN),
                Reading::WaitingText => ("Leitura ativa", "Aguardando texto", GREEN),
                Reading::MissingPrefix => ("Sem leitura", "Faltou o prefixo Voz:", RED),
                Reading::Sensitive => ("Fala bloqueada", "Dados sensíveis", RED),
                Reading::Recognized => ("Texto detectado", "Conferindo resposta", ACCENT),
                Reading::Sent => ("Texto processado", "Leitura de voz", GREEN),
                Reading::Failure => ("Leitura falhou", "Veja o aviso abaixo", RED),
            }
        };

        (label, hint.to_owned(), col)
    }

    fn general(&mut self, ui: &mut Ui, x: f32, w: f32, bottom: f32) {
        let switch = r(x + w - 170., 84., 170., 42.);
        crate::glass::pane(ui, switch, 21., crate::glass::Surface::Bar, 0.);
        toggle(
            ui,
            r(switch.left() + 14., switch.top(), 146., 42.),
            "Orb flutuante",
            &mut self.settings.floating_orb,
        );
        let cx = x + w * 0.5;
        let card_y = bottom - 180.;
        let controls = card_y - 82. - (bottom - 672.).max(0.) * 0.34;
        let available = controls - 190.;
        let cy = 91. + available * 0.5 + (available - 256.).max(0.) * 0.25;
        let diameter = (available - 24.).clamp(130., 264.);
        self.voice_orb.draw(ui, pos2(cx, cy), diameter);
        let live = self.mode.is_some();
        let badge = match (self.mode, self.ready) {
            (None, _) if !self.installed => "Primeiro acesso",
            (None, _) => "Escuta pausada",
            (_, false) => "Preparando microfone",
            (Some(Mode::Live), _) => "Escuta ativa",
            (Some(Mode::Train), _) => "Gravando amostra",
            (Some(Mode::Test), _) => "Teste local",
        };
        let p = ui.painter();
        let dot = if self.ready {
            GREEN
        } else {
            Color32::from_rgb(192, 215, 249)
        };
        let g = p.layout_no_wrap(badge.into(), strong(15.), INK);
        let point = pos2(cx - (g.size().x + 16.) * 0.5, controls - 87.);
        p.circle_filled(point, 8., dot.gamma_multiply(0.14));
        p.circle_filled(point, 4., dot);
        p.galley(point + vec2(14., -g.size().y * 0.5), g, INK);
        let head = if self.installed {
            format!("Diga “Ei, {}”", self.settings.wake)
        } else {
            "Prepare sua voz".into()
        };
        let text = fit(ui, &head, 43., w * 0.84, WHITE);
        let pos = pos2(cx - text.size().x / 2., controls - 49. - text.size().y / 2.);

        p.galley(pos, text, WHITE);
        if self.downloading {
            ui.put(
                r(cx - 170., controls + 9., 340., 30.),
                ProgressBar::new(self.engine.progress()).show_percentage(),
            );
        } else if !self.installed {
            if button(
                ui,
                r(cx - 130., controls, 260., 48.),
                "Baixar modelo  ·  640 MiB",
                Icon::Download,
                ACCENT,
                WHITE,
            ) {
                self.download();
            }
        } else {
            let normal = matches!(self.mode, None | Some(Mode::Live));
            if button(
                ui,
                r(cx - if normal { 190. } else { 87. }, controls, 174., 48.),
                if live {
                    "Pausar escuta"
                } else {
                    "Iniciar escuta"
                },
                if live { Icon::Pause } else { Icon::Play },
                ACCENT,
                WHITE,
            ) {
                if live {
                    self.stop()
                } else {
                    self.start(Mode::Live)
                }
            }
            if normal
                && button(
                    ui,
                    r(cx - 6., controls, 196., 48.),
                    "Silenciar Skydive",
                    Icon::Mute,
                    PALE,
                    WHITE,
                )
            {
                self.engine.mute();
            }
        }
        let col = (w - 32.) / 3.;
        let row = |k: f32| r(x + (col + 16.) * k, card_y, col, 180.);
        for (k, (label, glyph, tint)) in [
            ("Comandos de voz", Icon::Wave, ACCENT),
            ("Perfil de voz", Icon::Mic, Color32::from_rgb(206, 183, 255)),
            (
                "Voz e leitura",
                Icon::Sound,
                Color32::from_rgb(121, 241, 221),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let panel = row(k as f32);
            card(ui, panel);
            let pos = panel.min + vec2(32., 32.);
            icon(ui.painter(), pos, glyph, 22., tint);
            title(ui, pos.x + 22., pos.y, label, 18., INK);
        }
        let y = card_y;
        let right = x + col - 22.;
        for (j, (action, phrase)) in [
            ("Ativar", self.settings.wake.as_str()),
            ("Silenciar", "Parar"),
        ]
        .into_iter()
        .enumerate()
        {
            let cy = y + 70. + j as f32 * 29.;
            txt(ui, x + 22., cy, action, 15., MUTED);
            let t = fit(ui, &format!("“{phrase}”"), 16., col - 117., INK);
            ui.painter()
                .galley(pos2(right - t.size().x, cy - t.size().y * 0.5), t, INK);
        }
        let action = |k: f32| r(row(k).left() + 19., y + 122., col - 38., 40.);
        if button(
            ui,
            action(0.),
            if live {
                "Ver teste e treino"
            } else {
                "Testar chamada"
            },
            if live { Icon::Chevron } else { Icon::Play },
            PALE,
            INK,
        ) {
            self.page = 1;
            if !live {
                self.start(Mode::Test);
            }
        }
        let n = self.training.samples.len();
        let left = row(1.).left() + 22.;
        txt(ui, left, y + 70., format!("{n} de 5 amostras"), 15., MUTED);
        if n == 5 {
            icon(
                ui.painter(),
                pos2(left + col - 61., y + 70.),
                Icon::Check,
                19.,
                GREEN,
            );
        }
        let bar = (col - 44. - 24.) / 5.;
        for i in 0..5 {
            ui.painter().rect_filled(
                r(left + i as f32 * (bar + 6.), y + 95., bar, 6.),
                3,
                if i < n {
                    ACCENT
                } else {
                    Color32::from_white_alpha(43)
                },
            );
        }
        if button(
            ui,
            action(1.),
            match n {
                0 => "Treinar minha voz",
                5 => "Ver perfil",
                _ => "Continuar treino",
            },
            Icon::Chevron,
            PALE,
            INK,
        ) {
            self.page = 1;
        }
        let left = row(2.).left() + 22.;
        let (state, hint, tint) = self.playback();
        let provider = self.settings.provider();
        title(ui, left, y + 70., state, 15.5, tint);
        txt(
            ui,
            left,
            y + 99.,
            if self.engine.playing() || self.ready && self.settings.read {
                hint
            } else {
                format!("{provider}   ·   Volume {}%", self.settings.volume)
            },
            15.,
            MUTED,
        );
        if self.engine.playing() {
            if button(ui, action(2.), "Parar leitura", Icon::Stop, PALE, WHITE) {
                self.engine.silence();
            }
        } else if button(ui, action(2.), "Configurar voz", Icon::Sliders, PALE, INK) {
            self.page = 2;
        }
    }
    fn train(&mut self, ui: &mut Ui, x: f32, w: f32, top: f32) {
        let a = x + 28.;
        let n = self.training.samples.len();
        card(ui, r(x, top + 123., w, 305.));
        title(
            ui,
            a,
            top + 161.,
            format!("Sua chamada   ·   “{}”", self.settings.wake),
            21.,
            INK,
        );
        txt(
            ui,
            a,
            top + 195.,
            "Grave cinco vezes. Varie o ritmo, o volume e a entonação a cada amostra.",
            16.,
            MUTED,
        );
        let width = (w - 104.) / 5.;
        for (i, label) in [
            "Natural",
            "Mais suave",
            "Mais rápido",
            "Mais lento",
            "À distância",
        ]
        .iter()
        .enumerate()
        {
            let cell = r(a + i as f32 * (width + 12.), top + 222., width, 90.);
            let col = if i == n {
                ACCENT
            } else if i < n {
                GREEN
            } else {
                MUTED
            };
            ui.painter().rect(
                cell,
                12,
                if i == n {
                    PALE
                } else {
                    Color32::from_black_alpha(34)
                },
                Stroke::new(1_f32, if i == n { ACCENT } else { LINE }),
                StrokeKind::Inside,
            );
            let c = cell.center();
            if i < n {
                icon(ui.painter(), c - vec2(0., 14.), Icon::Check, 23., GREEN);
            } else {
                ui.painter().text(
                    c - vec2(0., 14.),
                    Align2::CENTER_CENTER,
                    (i + 1).to_string(),
                    strong(20.),
                    col,
                );
            }
            ui.painter().text(
                c + vec2(0., 16.),
                Align2::CENTER_CENTER,
                label,
                strong(14.),
                col,
            );
        }
        if self.mode.is_some() {
            if button(
                ui,
                r(a, top + 346., 207., 46.),
                "Parar escuta local",
                Icon::Stop,
                ACCENT,
                WHITE,
            ) {
                self.stop()
            }
        } else {
            if n < 5
                && button(
                    ui,
                    r(a, top + 346., 200., 46.),
                    "Gravar amostra",
                    Icon::Mic,
                    ACCENT,
                    WHITE,
                )
            {
                self.start(Mode::Train)
            }
            if n == 5 {
                title(ui, a, top + 369., "Perfil ativo", 18., GREEN);
            }
            if n > 0 {
                if button(
                    ui,
                    r(x + w - 222., top + 346., 194., 46.),
                    if self.confirm {
                        "Confirmar exclusão"
                    } else {
                        "Apagar perfil"
                    },
                    Icon::Delete,
                    BG,
                    RED,
                ) {
                    if self.confirm {
                        match self.training.clear() {
                            Ok(()) => self.message("Perfil apagado.", false),
                            Err(e) => self.message(e.to_string(), true),
                        }
                        self.confirm = false;
                    } else {
                        self.confirm = true;
                    }
                }
                if button(
                    ui,
                    r(x + w - 390., top + 346., 158., 46.),
                    "Desfazer última",
                    Icon::Reset,
                    BG,
                    MUTED,
                ) {
                    self.confirm = false;
                    let old = self.training.samples.pop().unwrap();
                    if let Err(e) = self.training.save() {
                        self.training.samples.push(old);
                        self.message(e.to_string(), true);
                    }
                }
            }
        }
        card(ui, r(x, top + 448., w, 161.));
        title(ui, a, top + 485., "Teste local", 19., INK);
        txt(
            ui,
            a,
            top + 519.,
            "Diga a chamada ou um comando de parada.",
            16.,
            MUTED,
        );
        txt(
            ui,
            a,
            top + 548.,
            "O teste não aciona o Skydive.",
            16.,
            MUTED,
        );
        let bw = (w - 56.) / 48.;
        for i in 0..48 {
            ui.painter().rect_filled(
                r(a + i as f32 * bw, top + 577., bw - 3., 9.),
                4,
                if (i as f32) < self.level * 48. {
                    ACCENT
                } else {
                    LINE
                },
            );
        }
        if self.mode.is_none()
            && button(
                ui,
                r(x + w - 222., top + 495., 194., 44.),
                "Testar chamada",
                Icon::Play,
                PALE,
                ACCENT,
            )
        {
            self.start(Mode::Test)
        }
        if self.ready && self.mode != Some(Mode::Live) {
            title(
                ui,
                x + w - 180.,
                top + 516.,
                format!(
                    "Fale agora  ·  {} s",
                    9u64.saturating_sub(self.started.elapsed().as_secs())
                ),
                17.,
                ACCENT,
            );
        }
    }

    fn voice(&mut self, ui: &mut Ui, x: f32, w: f32, top: f32) {
        let a = x + 28.;
        let b = x + w - 218.;
        card(ui, r(x, top + 123., w, 305.));
        title(ui, a, top + 159., "Voz de resposta", 20., INK);
        let prefs = &mut self.settings;
        let was_fish = prefs.online;
        crate::voice_form::provider(ui, a, top, prefs);
        if was_fish && !prefs.online {
            self.fish.reset(ui);
        }
        let mut notice = None;
        let mut ready = true;
        if prefs.qwen {
            ready = self.offline.draw(ui, a, w, top, prefs);
        } else if prefs.online {
            notice = self.fish.draw(ui, x, w, top);
        } else {
            title(ui, a, top + 270., "Voz do Windows", 15., INK);
            choose(
                ui,
                "voice",
                r(a + 147., top + 250., w - 203., 40.),
                &mut prefs.voice,
                &self.voices,
                "Automática · preferir português do Brasil",
            );
            txt(ui, a, top + 333., "Ritmo", 15., MUTED);
            slider(
                ui,
                r(a + 137., top + 316., w - 192., 34.),
                "Ritmo",
                &mut prefs.rate,
                0.75..=1.5,
                0.05,
                "×",
            );
        }
        if self.engine.playing() {
            if button(
                ui,
                r(b, top + 181., 190., 48.),
                "Parar leitura",
                Icon::Stop,
                PALE,
                INK,
            ) {
                self.engine.silence();
            }
        } else if ready
            && button(
                ui,
                r(b, top + 181., 190., 48.),
                "Ouvir exemplo",
                Icon::Play,
                ACCENT,
                WHITE,
            )
        {
            if prefs.online
                && let Some(message) = self.fish.warning()
            {
                notice = Some(Err(message.to_owned()));
            } else {
                self.engine.preview(prefs);
            }
        }
        txt(ui, a, top + 393., "Volume", 15., MUTED);
        slider(
            ui,
            r(a + 137., top + 376., w - 192., 34.),
            "Volume",
            &mut prefs.volume,
            0..=100,
            1.,
            "%",
        );
        card(ui, r(x, top + 444., w, 165.));
        title(ui, a, top + 473., "Leitura automática", 20., INK);
        toggle(
            ui,
            r(a, top + 491., w - 56., 36.),
            "Ler respostas visíveis do Skydive durante a escuta",
            &mut prefs.read,
        );
        toggle(
            ui,
            r(a, top + 530., w - 56., 36.),
            "Exigir o prefixo “Voz:” e ignorar respostas comuns",
            &mut prefs.marked,
        );
        txt(
            ui,
            a,
            top + 583.,
            if prefs.qwen {
                crate::voice_form::status(prefs.keep_warm, qwen::load_state())
            } else if prefs.online {
                "A Fish Audio recebe o texto do exemplo e da leitura. Pode haver cobrança."
            } else {
                "O Windows reconhece o texto da janela de respostas localmente."
            },
            14.5,
            MUTED,
        );
        match notice {
            Some(Ok(msg)) => {
                self.engine.forget();
                self.message(msg, false)
            }
            Some(Err(msg)) => self.message(msg, true),
            None => {}
        }
    }
    fn settings(&mut self, ui: &mut Ui, x: f32, w: f32, top: f32) {
        let a = x + 28.;
        card(ui, r(x, top + 123., w, 319.));
        title(ui, a, top + 159., "Chamada e entrada de áudio", 20., INK);
        title(ui, a, top + 220., "Nome de ativação", 16., INK);
        field(
            ui,
            r(a + 180., top + 200., w - 394., 40.),
            TextEdit::singleline(&mut self.name).char_limit(22),
        );
        if button(
            ui,
            r(x + w - 169., top + 200., 141., 40.),
            "Aplicar",
            Icon::Check,
            PALE,
            ACCENT,
        ) {
            let name = self.name.trim();
            if valid_name(name) {
                self.settings.wake = name.to_owned();
                self.training = Training::load(name);
                self.message(
                    "Nome atualizado. O perfil de voz é específico para cada chamada.",
                    false,
                );
            } else {
                self.message("Use de 2 a 22 letras e evite comandos de parada.", true);
            }
        }
        line(ui, a, top + 263., w - 56.);
        title(ui, a, top + 304., "Microfone", 16., INK);
        choose(
            ui,
            "device",
            r(a + 180., top + 284., w - 394., 40.),
            &mut self.settings.device,
            &self.devices,
            "Padrão do Windows",
        );
        if button(
            ui,
            r(x + w - 169., top + 284., 141., 40.),
            "Atualizar",
            Icon::Reset,
            PALE,
            ACCENT,
        ) {
            self.engine.refresh();
            self.message("Dispositivos atualizados.", false);
        }
        title(ui, a, top + 366., "Limiar de fala", 16., INK);
        slider(
            ui,
            r(a + 180., top + 349., w - 394., 34.),
            "Limiar de fala",
            &mut self.settings.sensitivity,
            0.002..=0.04,
            0.001,
            "",
        );
        txt(
            ui,
            a,
            top + 407.,
            "Reduza o limiar para captar vozes baixas. Aumente se o ruído ativar a escuta.",
            15.,
            MUTED,
        );
        card(ui, r(x, top + 462., w, 147.));
        title(ui, a, top + 500., "Parakeet TDT v3", 20., INK);
        txt(
            ui,
            a,
            top + 536.,
            "Reconhecimento local   ·   640 MiB   ·   CPU",
            16.,
            MUTED,
        );
        txt(
            ui,
            a,
            top + 571.,
            if self.installed {
                "Instalado neste computador."
            } else {
                "O download usa o Hugging Face."
            },
            15.,
            if self.installed { GREEN } else { MUTED },
        );
        if self.downloading {
            ui.put(
                r(x + w - 260., top + 516., 230., 34.),
                ProgressBar::new(self.engine.progress()).show_percentage(),
            );
        } else if button(
            ui,
            r(x + w - 237., top + 510., 209., 46.),
            if self.installed {
                "Verificar e reparar"
            } else {
                "Baixar modelo"
            },
            Icon::Download,
            PALE,
            ACCENT,
        ) {
            self.download();
        }
    }

    fn draw(&mut self, ui: &mut Ui) {
        self.sky.background(ui);
        let rect = ui.max_rect();
        let (width, h) = (rect.width(), rect.height());
        let w = (width - if width < 1010. { 56. } else { 80. }).min(1180.);
        let x = (width - w) * 0.5;
        let nav = (w - 364.).clamp(540., 704.);
        let mut pages = PAGES;
        if nav < 900. {
            pages[0].0 = "Início";
            pages[1].0 = "Treino";
            pages[2].0 = "Voz";
        }
        let logo = pos2(x + 20., 49.);
        let p = ui.painter();
        p.image(
            self.sky.orb.id(),
            Rect::from_center_size(logo, vec2(51., 51.)),
            r(0., 0., 1., 1.),
            WHITE,
        );
        icon(p, logo, Icon::Wave, 23., WHITE);
        title(ui, x + 50., 48., "Sky Jarvis", 23., INK);
        let page = self.page;
        tabs(
            ui,
            "nav",
            r((width - nav) / 2., 22., nav, 54.),
            &pages,
            &mut self.page,
        );
        if page != self.page {
            self.confirm = false;
        }
        let right = r(x + w - 170., 29., 170., 40.);
        let locked = self.page > 1 && !matches!(self.page, 4 | 5) && self.mode.is_some();
        if self.inbox.visible() && self.page != 5 {
            if button(ui, right, "Ver mensagem", Icon::Chat, ACCENT, WHITE) {
                self.page = 5;
            }
        } else if self.engine.presenting() && self.page != 4 {
            if button(ui, right, "Ver rotina", Icon::List, PALE, INK) {
                self.page = 4;
            }
        } else if self.engine.playing()
            && !matches!(self.page, 4 | 5)
            && self.page != 0
            && (self.page != 2 || locked)
        {
            if button(ui, right, "Parar leitura", Icon::Stop, PALE, INK) {
                self.engine.silence();
            }
        } else if locked {
            if button(ui, right, "Pausar escuta", Icon::Pause, ACCENT, WHITE) {
                self.stop();
            }
        } else {
            self.permission.header(ui, &self.engine, right);
        }
        if let Some(done) = self.offline.poll() {
            match done {
                Ok(msg) => {
                    self.message(msg, false);
                    qwen::preload(&self.settings);
                }
                Err(msg) => self.message(msg, true),
            }
        }
        let before = self.settings.clone();
        let top = (h - 680.) * 0.5 - 7.;
        let inner = w.min(928.);
        let left = (width - inner) * 0.5;
        match self.page {
            0 => self.general(ui, x, w, h - 72.),
            1 => self.train(ui, left, inner, top),
            5 => {
                if self.inbox.show(
                    ui,
                    r(left, top, inner, 610.),
                    &mut self.settings,
                    &self.engine,
                    self.mode,
                ) {
                    if self.mode.is_none() {
                        self.start(Mode::Live);
                    } else {
                        self.stop();
                    }
                }
            }
            4 => self.routines.show(
                ui,
                r(left, top, inner, 610.),
                &mut self.settings,
                &self.engine,
                &mut self.voice_orb,
                self.permission.busy,
            ),
            3 => self.consultas.show(
                ui,
                r(left, top, inner, 610.),
                &mut self.settings,
                &self.engine,
                locked,
            ),
            _ => {
                ui.scope(|ui| {
                    if locked {
                        ui.disable();
                        ui.set_opacity(0.88);
                    }
                    if self.page == 2 {
                        self.voice(ui, left, inner, top)
                    } else {
                        self.settings(ui, left, inner, top)
                    }
                });
            }
        }
        if self.settings != before {
            if (before.qwen, before.keep_warm) != (self.settings.qwen, self.settings.keep_warm) {
                if self.settings.qwen && self.settings.keep_warm {
                    qwen::preload(&self.settings);
                } else if before.qwen {
                    qwen::release();
                }
            }
            self.engine
                .set_routines(&self.routines.book, &self.settings);
            let enabled = self.settings.floating_orb;
            if enabled != before.floating_orb {
                if !cfg!(any(test, feature = "screenshot")) {
                    if enabled && self.floating.as_ref().is_none_or(|orb| orb.failed()) {
                        self.floating =
                            sky_orb::Controller::with_feed(true, self.engine.routine_feed()).ok();
                    } else if let Some(orb) = &self.floating {
                        orb.set_enabled(enabled);
                    }
                }
            } else {
                self.engine.forget();
            }
            if let Err(e) = self.settings.save() {
                self.message(e.to_string(), true)
            } else if enabled == before.floating_orb {
                self.message("Preferências salvas neste computador.", false);
            }
        }
        let orb_failed = self.settings.floating_orb
            && !cfg!(any(test, feature = "screenshot"))
            && self.floating.as_ref().is_none_or(|orb| orb.failed());
        let failure = self.engine.failure();
        let retry = failure.is_some();
        let color = if orb_failed || failure.is_some() || self.error && !self.engine.playing() {
            RED
        } else {
            MUTED
        };
        let msg = if let Some(error) = failure {
            error
        } else if orb_failed {
            "Falha no Orb. Feche outra instância e reative o Orb flutuante.".to_owned()
        } else if self.engine.playing() && self.voice_stage == Stage::Local {
            format!(
                "Preparando a voz neste computador   ·   {} s",
                self.voice_since.elapsed().as_secs()
            )
        } else if self.engine.playing() && self.voice_stage == Stage::Retrying {
            "Nova tentativa com a mesma voz da Fish Audio…".into()
        } else if self.engine.playing() && self.voice_stage == Stage::Contacting {
            if self.engine.presenting() {
                format!(
                    "Aguardando a narração da Fish Audio · {} s",
                    self.voice_since.elapsed().as_secs()
                )
            } else {
                "Aguardando áudio da Fish Audio…".into()
            }
        } else if self.engine.playing() && self.voice_stage == Stage::Playing {
            if self.engine.presenting() {
                "Narrando o resumo…".into()
            } else {
                "Reproduzindo a resposta…".into()
            }
        } else if self.downloading {
            format!(
                "Preparando o modelo   ·   {:.0}%",
                self.engine.progress() * 100.
            )
        } else if self.settings.qwen
            && self.settings.keep_warm
            && !self.error
            && qwen::load_state() == qwen::LoadState::Loading
        {
            "Carregando o Jarvis Offline em segundo plano…".into()
        } else if locked && !self.error {
            "Pause a escuta local para editar estas configurações.".into()
        } else if self.page == 2 && self.settings.online && self.fish.dirty() && !self.error {
            "Clique em Salvar para aplicar a chave e o ID da voz.".into()
        } else if self.page == 5 && !self.error {
            self.inbox.hint(&self.settings)
        } else if self.page == 4 && !self.error {
            self.routines.hint(&self.settings)
        } else if !self.status.is_empty() {
            self.status.clone()
        } else if self.page == 1 {
            "Só as características acústicas são salvas. O áudio é descartado.".into()
        } else if self.page == 2 && self.settings.online {
            "Use Salvar para guardar a chave e o ID da voz neste computador.".into()
        } else if self.page == 3 {
            format!(
                "Diga “{}, vai chover amanhã?” ou “{}, quanto está o dólar?”",
                self.settings.wake, self.settings.wake
            )
        } else if self.page > 1 {
            "As alterações são salvas automaticamente neste computador.".into()
        } else if self.permission.state == sky_jarvis::skydive::Access::Required {
            "Use Autorizar acesso para controlar o Skydive pelo microfone.".into()
        } else {
            "Diga “Parar” para silenciar só o Skydive. O Sky Jarvis continua escutando.".into()
        };

        let mid = h - 36.;
        let reserve = if retry {
            if button(
                ui,
                r(x + w - 372., mid - 20., 184., 40.),
                "Tentar novamente",
                Icon::Play,
                ACCENT,
                WHITE,
            ) {
                self.engine.replay(false);
                self.message("Reenviando o trecho à Fish Audio…", false);
            }
            if button(
                ui,
                r(x + w - 180., mid - 20., 180., 40.),
                "Ler no Windows",
                Icon::Sound,
                PALE,
                INK,
            ) {
                self.engine.replay(true);
                self.message("Usando a voz do Windows apenas para este trecho.", false);
            }
            386.
        } else {
            let (label, hint, col) = self.playback();
            let (text, tint) = if self.engine.playing() || self.page != 0 && self.settings.read {
                (format!("{label}  ·  {hint}"), col)
            } else {
                let model = if self.downloading {
                    "Baixando modelo"
                } else if self.installed {
                    "Parakeet v3"
                } else {
                    "Modelo pendente"
                };
                (
                    format!("{model}   ·   v{}", env!("CARGO_PKG_VERSION")),
                    if self.installed { GREEN } else { MUTED },
                )
            };
            let t = ui.painter().layout_no_wrap(text, strong(14.), MUTED);
            let pos = pos2(x + w - t.size().x, mid - t.size().y * 0.5);
            let space = t.size().x + 42.;
            ui.painter().galley(pos, t, MUTED);
            ui.painter().circle_filled(pos2(pos.x - 14., mid), 4., tint);
            space
        };
        icon(ui.painter(), pos2(x + 10., mid), Icon::Info, 18., color);
        let width = w - reserve - 28.;
        let text = ui
            .painter()
            .layout(msg.clone(), FontId::proportional(14.5), color, width);
        let area = r(x + 28., mid - 31., width, 62.);
        if text.size().y > area.height() {
            ui.interact(area, Id::new("notice"), Sense::hover())
                .on_hover_text(msg);
        }
        ui.painter().with_clip_rect(area).galley(
            pos2(area.left(), (mid - text.size().y * 0.5).max(area.top())),
            text,
            color,
        );
    }
}
pub(crate) fn fit(
    ui: &Ui,
    text: &str,
    sz: f32,
    width: f32,
    color: Color32,
) -> std::sync::Arc<Galley> {
    let layout = |size| {
        ui.painter()
            .layout_no_wrap(text.to_owned(), strong(size), color)
    };
    let initial = layout(sz);
    if initial.size().x <= width {
        initial
    } else {
        layout(sz * width / initial.size().x)
    }
}
fn choose(
    ui: &mut Ui,
    id: &str,
    rect: Rect,
    current: &mut String,
    options: &[String],
    default: &str,
) {
    ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
        ui.spacing_mut().interact_size.y = rect.height();
        ComboBox::from_id_salt(id)
            .width(rect.width())
            .truncate()
            .selected_text(if current.is_empty() {
                default
            } else {
                current.as_str()
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(current, String::new(), default);
                for name in options {
                    ui.selectable_value(current, name.clone(), name);
                }
            });
    });
}
impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.events();
        self.inbox.tick(&self.engine, &self.settings);
        self.permission.tick(&self.engine);
        CentralPanel::default()
            .frame(Frame::NONE.fill(BG))
            .show(ctx, |ui| self.draw(ui));
        #[cfg(feature = "screenshot")]
        if ctx.cumulative_pass_nr() == 0 {
            // egui measures new areas invisibly. eframe saves the first rendered buffer.
            self.permission.dialog(ctx, &self.engine);
        }
        self.permission.dialog(ctx, &self.engine);
        ctx.request_repaint_after(Duration::from_millis(
            if self.mode.is_some() || self.engine.presenting() {
                33
            } else if self.engine.playing()
                || self.downloading
                || self.offline.downloading()
                || self.permission.busy
            {
                100
            } else {
                340
            },
        ));
    }
}
