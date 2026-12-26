use crate::paint::*;
use eframe::egui::*;
use sky_jarvis::reader::State as Reading;
use sky_jarvis::speech::Stage;
use sky_jarvis::{
    commands::Command,
    engine::{Engine, Event, Mode},
    model,
    settings::{Settings, Training, valid_name},
};
use std::time::{Duration, Instant};
const SIDEBAR: f32 = 222.;
const PAGES: [(&str, &str, Icon); 4] = [
    ("Visão geral", "Controle o Skydive por voz.", Icon::Home),
    (
        "Treinar voz",
        "Personalize a chamada e teste sem abrir o Skydive.",
        Icon::Mic,
    ),
    (
        "Voz e leitura",
        "Escolha como ouvir as respostas do Skydive.",
        Icon::Sound,
    ),
    (
        "Ajustes",
        "Configure a chamada, o microfone e o modelo de voz.",
        Icon::Sliders,
    ),
];

pub struct App {
    engine: Engine,
    reading: Reading,
    voice_stage: Stage,
    voice_since: Instant,
    reading_updated: Instant,
    permission: crate::permission::Permission,
    fish: crate::fish_form::Form,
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
        let training = Training::load(&settings.wake);
        let name = settings.wake.clone();
        let page = if std::env::args_os().any(|arg| arg == "--voice-settings") {
            2
        } else if cfg!(feature = "screenshot") {
            std::env::var("SKY_JARVIS_PAGE")
                .ok()
                .and_then(|s| s.parse().ok())
                .filter(|p| *p < 4)
                .unwrap_or(0)
        } else {
            0
        };
        Self {
            engine: Engine::default(),
            reading: Reading::default(),
            voice_stage: Stage::Complete,
            voice_since: Instant::now(),
            reading_updated: Instant::now(),
            permission: crate::permission::Permission::new(),
            fish: crate::fish_form::Form::new(),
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
        while let Some(e) = self.engine.poll() {
            match e {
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
                    let result = match cmd {
                        Command::Wake if acoustic => "Chamada pelo perfil",
                        Command::Wake => "Chamada reconhecida",
                        Command::Mute => "Parada reconhecida",
                        Command::Other => "Comando não reconhecido",
                    };
                    self.message(
                        format!("{result}   ·   “{text}”   ·   {ms} ms de reconhecimento"),
                        cmd == Command::Other,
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
            self.page = 3;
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
        self.mode = Some(mode);
        self.ready = false;
        self.message("Preparando o Parakeet v3 e o microfone…", false);
        self.engine
            .start(mode, self.settings.clone(), self.training.clone());
    }
    fn stop(&mut self) {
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
    fn side(&mut self, ui: &mut Ui, height: f32) {
        let p = ui.painter();
        p.rect_filled(r(0., 0., SIDEBAR, height), 0, WHITE);
        p.vline(SIDEBAR, 0.0..=height, Stroke::new(1_f32, LINE));
        p.rect_filled(r(24., 34., 40., 40.), 12, ACCENT);
        icon(p, pos2(44., 54.), Icon::Wave, 26., WHITE);
        title(ui, 76., 53., "Sky Jarvis", 24., INK);
        title(ui, 28., 121., "PAINEL", 12., MUTED);
        for (index, (label, _, glyph)) in PAGES.iter().enumerate() {
            let y = 147. + index as f32 * 53.;
            let rect = r(16., y, SIDEBAR - 32., 45.);
            let response = ui
                .interact(rect, Id::new(("nav", index)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, *label));
            if response.clicked() {
                self.page = index;
                self.confirm = false;
            }
            let chosen = self.page == index;
            if chosen || response.hovered() || response.has_focus() {
                ui.painter()
                    .rect_filled(rect, 10, if chosen { PALE } else { BG });
            }
            let color = if chosen { ACCENT } else { MUTED };
            icon(ui.painter(), pos2(43., y + 22.), *glyph, 21., color);
            title(ui, 66., y + 22., label, 16., color);
        }
        let recovery = self.engine.failure().is_some();
        if recovery {
            let y = height - 329.;
            if button(
                ui,
                r(16., y, 190., 37.),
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
                r(16., y + 43., 190., 37.),
                "Ler no Windows",
                Icon::Sound,
                PALE,
                ACCENT,
            ) {
                self.engine.replay(true);
                self.message("Usando a voz do Windows apenas para este trecho.", false);
            }
        }
        if self.settings.read || self.engine.playing() || recovery {
            let elapsed = format!("Aguardando há {} s", self.voice_since.elapsed().as_secs());
            let (label, hint, col) = if recovery {
                ("Falha de leitura", "Trecho disponível", RED)
            } else if self.engine.playing() {
                match self.voice_stage {
                    Stage::Contacting => ("Fish Audio", elapsed.as_str(), ACCENT),
                    Stage::Retrying => ("2ª tentativa", elapsed.as_str(), ACCENT),
                    Stage::Playing => ("Reproduzindo", "Saída do Windows", GREEN),
                    Stage::Complete => ("Preparando voz", "Aguarde", ACCENT),
                }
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
            let top = height - 236.;
            ui.painter().rect_filled(r(16., top, 190., 83.), 12, BG);
            icon(ui.painter(), pos2(39., top + 27.), Icon::Sound, 18., col);
            title(ui, 56., top + 27., label, 15., col);
            txt(ui, 31., top + 56., hint, 14., MUTED);
        }
        let p = ui.painter();
        line(ui, 24., height - 131., SIDEBAR - 48.);
        p.circle_filled(
            pos2(34., height - 96.),
            5.,
            if self.installed { GREEN } else { MUTED },
        );
        title(ui, 50., height - 97., "Parakeet v3", 16., INK);
        txt(
            ui,
            50.,
            height - 73.,
            if self.downloading {
                "Instalando…"
            } else if self.installed {
                "Modelo local"
            } else {
                "Baixe em Ajustes"
            },
            14.,
            MUTED,
        );
        txt(
            ui,
            28.,
            height - 32.,
            concat!("Sky Jarvis   v", env!("CARGO_PKG_VERSION")),
            13.,
            MUTED,
        );
    }
    fn general(&mut self, ui: &mut Ui, x: f32, w: f32) {
        let a = x + 30.;
        let live = self.mode.is_some();
        hero(ui, r(x, 123., w, 222.), self.level, self.ready);
        let badge = match (self.mode, self.ready) {
            (None, _) if !self.installed => "PRIMEIRO ACESSO",
            (None, _) => "ESCUTA PAUSADA",
            (_, false) => "PREPARANDO",
            (Some(Mode::Live), _) => "ESCUTA ATIVA",
            (Some(Mode::Train), _) => "GRAVANDO AMOSTRA",
            (Some(Mode::Test), _) => "TESTE LOCAL",
        };
        ui.painter().circle_filled(
            pos2(a + 5., 159.),
            5.,
            if self.ready {
                Color32::from_rgb(96, 241, 185)
            } else {
                TINT
            },
        );
        title(ui, a + 20., 159., badge, 12.5, TINT);
        let head = if self.installed {
            format!("Diga “Ei, {}”", self.settings.wake)
        } else {
            "Prepare sua voz".into()
        };
        let size = (390. / (head.chars().count() as f32 * 0.54)).min(33.);
        title(ui, a, 201., head, size, WHITE);
        txt(
            ui,
            a,
            242.,
            if self.installed {
                "Chame o Skydive mesmo em outro aplicativo."
            } else {
                "Baixe o Parakeet v3 para reconhecer comandos."
            },
            16.,
            TINT,
        );
        if self.downloading {
            ui.put(
                r(a, 281., 320., 29.),
                ProgressBar::new(self.engine.progress()).show_percentage(),
            );
        } else if !self.installed {
            if button(
                ui,
                r(a, 274., 252., 44.),
                "Baixar modelo  ·  640 MiB",
                Icon::Download,
                WHITE,
                ACCENT,
            ) {
                self.download();
            }
        } else {
            if button(
                ui,
                r(a, 274., 164., 44.),
                if live {
                    "Pausar escuta"
                } else {
                    "Iniciar escuta"
                },
                if live { Icon::Pause } else { Icon::Play },
                WHITE,
                ACCENT,
            ) {
                if live {
                    self.stop()
                } else {
                    self.start(Mode::Live)
                }
            }
            if matches!(self.mode, None | Some(Mode::Live))
                && button(
                    ui,
                    r(a + 176., 274., 189., 44.),
                    "Silenciar Skydive",
                    Icon::Mute,
                    Color32::from_white_alpha(34),
                    WHITE,
                )
            {
                self.engine.mute()
            }
        }
        let y = 365.;
        let half = (w - 20.) * 0.5;
        for (j, (label, glyph)) in [
            ("Comandos de voz", Icon::Wave),
            ("Perfil de voz", Icon::Mic),
        ]
        .into_iter()
        .enumerate()
        {
            let left = x + j as f32 * (half + 20.);
            card(ui, r(left, y, half, 244.));
            ui.painter()
                .rect_filled(r(left + 22., y + 21., 35., 35.), 10, PALE);
            icon(
                ui.painter(),
                pos2(left + 39.5, y + 38.5),
                glyph,
                20.,
                ACCENT,
            );
            title(ui, left + 69., y + 38., label, 19., INK);
        }
        for (j, (action, phrase)) in [
            ("Ativar", self.settings.wake.as_str()),
            ("Silenciar", "Parar"),
        ]
        .into_iter()
        .enumerate()
        {
            let cy = y + 88. + 46. * j as f32;
            txt(ui, x + 24., cy, action, 15.5, MUTED);
            let label = format!("“{phrase}”");
            let size = (205. / (label.chars().count() as f32 * 0.52)).min(16.);
            ui.painter().text(
                pos2(x + half - 24., cy),
                Align2::RIGHT_CENTER,
                label,
                strong(size),
                INK,
            );
        }
        line(ui, x + 24., y + 111., half - 48.);
        if button(
            ui,
            r(x + 22., y + 180., half - 44., 42.),
            if live {
                "Ver teste e treino"
            } else {
                "Testar chamada"
            },
            if live { Icon::Arrow } else { Icon::Mic },
            PALE,
            ACCENT,
        ) {
            if live {
                self.page = 1;
            } else {
                self.start(Mode::Test)
            }
        }
        let b = x + half + 20.;
        let n = self.training.samples.len();
        title(ui, b + 24., y + 88., format!("{n} de 5 amostras"), 16., INK);
        for i in 0..5 {
            let width = (half - 64.) / 5.;
            ui.painter().rect_filled(
                r(b + 24. + i as f32 * (width + 4.), y + 111., width, 7.),
                4,
                if i < n { ACCENT } else { LINE },
            );
        }
        txt(
            ui,
            b + 24.,
            y + 143.,
            if n == 5 {
                "Perfil ativo neste computador."
            } else {
                "Treine com diferentes entonações."
            },
            15.,
            MUTED,
        );
        if button(
            ui,
            r(b + 22., y + 180., half - 44., 42.),
            match n {
                0 => "Treinar minha voz",
                5 => "Ver perfil",
                _ => "Continuar treino",
            },
            Icon::Arrow,
            PALE,
            ACCENT,
        ) {
            self.page = 1;
        }
    }
    fn train(&mut self, ui: &mut Ui, x: f32, w: f32) {
        let a = x + 28.;
        let n = self.training.samples.len();
        card(ui, r(x, 123., w, 305.));
        title(
            ui,
            a,
            161.,
            format!("Sua chamada   ·   “{}”", self.settings.wake),
            21.,
            INK,
        );
        txt(
            ui,
            a,
            195.,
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
            let cell = r(a + i as f32 * (width + 12.), 222., width, 90.);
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
                if i == n { PALE } else { BG },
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
                r(a, 346., 207., 46.),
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
                    r(a, 346., 200., 46.),
                    "Gravar amostra",
                    Icon::Mic,
                    ACCENT,
                    WHITE,
                )
            {
                self.start(Mode::Train)
            }
            if n == 5 {
                title(ui, a, 369., "Perfil ativo", 18., GREEN);
            }
            if n > 0 {
                if button(
                    ui,
                    r(x + w - 222., 346., 194., 46.),
                    if self.confirm {
                        "Confirmar exclusão"
                    } else {
                        "Apagar perfil"
                    },
                    Icon::Stop,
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
                    r(x + w - 390., 346., 158., 46.),
                    "Desfazer última",
                    Icon::Arrow,
                    BG,
                    MUTED,
                ) {
                    let old = self.training.samples.pop().unwrap();
                    if let Err(e) = self.training.save() {
                        self.training.samples.push(old);
                        self.message(e.to_string(), true);
                    }
                }
            }
        }
        card(ui, r(x, 448., w, 161.));
        title(ui, a, 485., "Teste local", 19., INK);
        txt(
            ui,
            a,
            519.,
            "Diga a chamada ou um comando de parada.",
            16.,
            MUTED,
        );
        txt(ui, a, 548., "O teste não aciona o Skydive.", 16., MUTED);
        let bw = (w - 56.) / 48.;
        for i in 0..48 {
            ui.painter().rect_filled(
                r(a + i as f32 * bw, 577., bw - 3., 9.),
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
                r(x + w - 222., 495., 194., 44.),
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
                516.,
                format!(
                    "Fale agora  ·  {} s",
                    9u64.saturating_sub(self.started.elapsed().as_secs())
                ),
                17.,
                ACCENT,
            );
        }
    }

    fn voice(&mut self, ui: &mut Ui, x: f32, w: f32) {
        let a = x + 28.;
        let b = x + w - 218.;
        let extra = if self.settings.online { 42. } else { 0. };
        card(ui, r(x, 123., w, 276. + extra));
        title(ui, a, 161., "Voz de resposta", 20., INK);
        let prefs = &mut self.settings;
        if button(
            ui,
            r(a, 183., 172., 42.),
            "Windows",
            Icon::Sound,
            if prefs.online { BG } else { PALE },
            if prefs.online { MUTED } else { ACCENT },
        ) {
            self.fish.reset(ui);
            prefs.online = false;
        }
        if button(
            ui,
            r(a + 182., 183., 172., 42.),
            "Fish Audio",
            Icon::Wave,
            if prefs.online { PALE } else { BG },
            if prefs.online { ACCENT } else { MUTED },
        ) {
            prefs.online = true;
        }
        let mut notice = None;
        if prefs.online {
            notice = self.fish.draw(ui, x, w);
        } else {
            choose(
                ui,
                "voice",
                r(a, 256., w - 277., 37.),
                &mut prefs.voice,
                &self.voices,
                "Automática · preferir português do Brasil",
            );
            txt(ui, a, 348., "Ritmo", 15., MUTED);
            ui.put(
                r(a + 62., 333., 214., 32.),
                Slider::new(&mut prefs.rate, 0.75..=1.5)
                    .step_by(0.05)
                    .fixed_decimals(2)
                    .suffix("×")
                    .trailing_fill(true),
            );
        }
        if self.engine.playing() {
            if button(
                ui,
                r(b, 183., 190., 42.),
                "Parar leitura",
                Icon::Stop,
                PALE,
                ACCENT,
            ) {
                self.engine.silence();
            }
        } else if button(
            ui,
            r(b, 183., 190., 42.),
            "Ouvir exemplo",
            Icon::Play,
            ACCENT,
            WHITE,
        ) {
            if prefs.online
                && let Some(message) = self.fish.warning()
            {
                notice = Some(Err(message.to_owned()));
            } else {
                self.engine.preview(prefs);
            }
        }
        txt(ui, x + w - 352., 348. + extra, "Volume", 15., MUTED);
        ui.put(
            r(x + w - 275., 333. + extra, 242., 32.),
            Slider::new(&mut prefs.volume, 0..=100)
                .suffix("%")
                .trailing_fill(true),
        );
        card(ui, r(x, 419. + extra, w, 190. - extra));
        title(ui, a, 457. + extra * 0.75, "Leitura automática", 20., INK);
        left_widget(
            ui,
            r(a, 481. + extra * 0.50, w - 56., 32.),
            Checkbox::new(
                &mut prefs.read,
                "Ler respostas visíveis do Skydive durante a escuta",
            ),
        );
        left_widget(
            ui,
            r(a, 518. + extra * 0.36, w - 56., 32.),
            Checkbox::new(
                &mut prefs.marked,
                "Exigir o prefixo “Voz:” e ignorar respostas comuns",
            ),
        );
        txt(
            ui,
            a,
            578.,
            if prefs.online {
                "A Fish Audio recebe o texto do exemplo e da leitura. Pode haver cobrança."
            } else {
                "O Windows reconhece o texto da janela de respostas localmente."
            },
            15.,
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
    fn settings(&mut self, ui: &mut Ui, x: f32, w: f32) {
        let a = x + 28.;
        card(ui, r(x, 123., w, 319.));
        title(ui, a, 159., "Chamada e entrada de áudio", 20., INK);
        title(ui, a, 220., "Nome de ativação", 16., INK);
        ui.put(
            r(a + 180., 201., w - 394., 38.),
            TextEdit::singleline(&mut self.name)
                .char_limit(22)
                .margin(Margin::symmetric(12, 8)),
        );
        if button(
            ui,
            r(x + w - 169., 200., 141., 39.),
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
        line(ui, a, 263., w - 56.);
        title(ui, a, 304., "Microfone", 16., INK);
        choose(
            ui,
            "device",
            r(a + 180., 285., w - 415., 37.),
            &mut self.settings.device,
            &self.devices,
            "Padrão do Windows",
        );
        if button(
            ui,
            r(x + w - 169., 284., 141., 39.),
            "Atualizar",
            Icon::Arrow,
            BG,
            ACCENT,
        ) {
            self.engine.refresh();
            self.message("Dispositivos atualizados.", false);
        }
        title(ui, a, 366., "Limiar de fala", 16., INK);
        ui.put(
            r(a + 180., 349., 267., 34.),
            Slider::new(&mut self.settings.sensitivity, 0.002..=0.04)
                .fixed_decimals(3)
                .step_by(0.001)
                .trailing_fill(true),
        );
        txt(
            ui,
            a,
            407.,
            "Reduza o limiar para captar vozes baixas. Aumente se o ruído ativar a escuta.",
            15.,
            MUTED,
        );
        card(ui, r(x, 462., w, 147.));
        title(ui, a, 500., "Parakeet TDT v3", 20., INK);
        txt(
            ui,
            a,
            536.,
            "Reconhecimento local   ·   640 MiB   ·   CPU",
            16.,
            MUTED,
        );
        txt(
            ui,
            a,
            571.,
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
                r(x + w - 260., 516., 230., 34.),
                ProgressBar::new(self.engine.progress()).show_percentage(),
            );
        } else if button(
            ui,
            r(x + w - 237., 510., 209., 46.),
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
        let rect = ui.max_rect();
        self.side(ui, rect.height());
        let w = (rect.width() - SIDEBAR - 76.).min(1024.);
        let x = SIDEBAR + (rect.width() - SIDEBAR - w) / 2.;
        let (page, subtitle, _) = PAGES[self.page];
        title(ui, x, 51., page, 30., INK);
        let override_header = self.page == 0 && self.permission.header(ui, &self.engine, x, w);
        if !override_header {
            txt(ui, x, 89., subtitle, 16., MUTED);
        }
        let tag = if self.settings.online {
            "Fish Audio"
        } else {
            "Voz local"
        };
        if self.engine.playing() && (self.page != 2 || self.mode.is_some()) {
            if button(
                ui,
                r(
                    x + w - if override_header { 390. } else { 183. },
                    36.,
                    183.,
                    42.,
                ),
                "Parar leitura",
                Icon::Stop,
                PALE,
                ACCENT,
            ) {
                self.engine.silence();
            }
        } else if !override_header {
            icon(
                ui.painter(),
                pos2(x + w - 111., 57.),
                if self.settings.online {
                    Icon::Sound
                } else {
                    Icon::Shield
                },
                20.,
                ACCENT,
            );
            title(ui, x + w - 93., 57., tag, 15., ACCENT);
        }
        let before = self.settings.clone();
        if self.page > 1 && self.mode.is_some() {
            card(ui, r(x, 123., w, 170.));
            title(ui, x + 28., 166., "Escuta em andamento", 20., INK);
            txt(
                ui,
                x + 28.,
                201.,
                "Pause a escuta local para alterar as configurações.",
                16.,
                MUTED,
            );
            if button(
                ui,
                r(x + 28., 226., 195., 42.),
                "Pausar escuta",
                Icon::Pause,
                ACCENT,
                WHITE,
            ) {
                self.stop();
            }
        } else {
            match self.page {
                0 => self.general(ui, x, w),
                1 => self.train(ui, x, w),
                2 => self.voice(ui, x, w),
                _ => self.settings(ui, x, w),
            }
        }
        if self.settings != before {
            self.engine.forget();
            if let Err(e) = self.settings.save() {
                self.message(e.to_string(), true)
            } else {
                self.message("Preferências salvas neste computador.", false);
            }
        }
        let failure = self.engine.failure();
        let color = if failure.is_some() || self.error && !self.engine.playing() {
            RED
        } else {
            MUTED
        };
        let msg = if let Some(error) = failure {
            error
        } else if self.engine.playing() && self.voice_stage == Stage::Retrying {
            "A Fish Audio não respondeu na primeira tentativa. Tentando com a mesma voz…".into()
        } else if self.engine.playing() && self.voice_stage == Stage::Contacting {
            "Aguardando o primeiro trecho de áudio da Fish Audio…".into()
        } else if self.engine.playing() && self.voice_stage == Stage::Playing {
            "Reproduzindo a resposta…".into()
        } else if self.downloading {
            format!(
                "Preparando o modelo   ·   {:.0}%",
                self.engine.progress() * 100.
            )
        } else if self.page == 2 && self.settings.online && self.fish.dirty() && !self.error {
            "Clique em Salvar para aplicar a chave e o ID da voz.".into()
        } else if !self.status.is_empty() {
            self.status.clone()
        } else if self.page == 1 {
            "Só as características acústicas são salvas. O áudio é descartado.".into()
        } else if self.page == 2 && self.settings.online {
            "Use Salvar para guardar a chave e o ID da voz neste computador.".into()
        } else if self.page > 1 {
            "As alterações são salvas automaticamente neste computador.".into()
        } else {
            "Diga “Parar” para silenciar só o Skydive. O Sky Jarvis continua escutando.".into()
        };
        icon(ui.painter(), pos2(x + 11., 648.), Icon::Info, 18., color);
        left_widget(
            ui,
            r(x + 30., 627., w - 34., 44.),
            Label::new(RichText::new(msg).size(15.).color(color))
                .wrap()
                .halign(Align::Min),
        );
    }
}
fn left_widget(ui: &mut Ui, rect: Rect, widget: impl Widget) {
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            ui.add(widget);
        },
    );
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
        self.permission.tick(&self.engine);
        CentralPanel::default()
            .frame(Frame::NONE.fill(BG))
            .show(ctx, |ui| self.draw(ui));
        self.permission.dialog(ctx, &self.engine);
        ctx.request_repaint_after(Duration::from_millis(if self.mode.is_some() {
            33
        } else {
            160
        }));
    }
}
