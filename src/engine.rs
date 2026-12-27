//! Audio and automation run away from the UI. A generation invalidates in-flight work.
mod routine;
mod whatsapp;
use crate::{
    audio::{self, Signature},
    commands::{Command, classify, clean},
    model::{self, Recognizer},
    queries::{self, Answer, Query},
    reader,
    settings::FollowUp,
    settings::{Settings, Training},
    skydive, speech,
    turn::Turn,
};
use anyhow::{Context, Result, bail, ensure};
pub use routine::Presentation;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::SeqCst},
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Mode {
    Live,
    Test,
    Train,
}
pub enum Event {
    Notices(crate::messages::windows_feed::Batch),
    Dictation(u64, Instant, String),
    Reading(reader::State),
    Voice(speech::Stage),
    Access(skydive::Access),
    AccessResult(Result<&'static str, String>),
    Looking(Query),
    Answer(Answer),
    LookupError(String),
    Ready,
    Done,
    Sample(Signature, String),
    Test(String, Command, u128, bool),
    Status(String),
    Error(String),
    Installed(Result<(), String>),
    Voices(Vec<String>),
    Devices(Vec<String>),
}
#[derive(Default)]
struct Signals {
    dialog: AtomicU64,
    hub: routine::Hub,
    generation: AtomicU64,
    voice: AtomicU64,
    level: AtomicU32,
    progress: AtomicU32,
    playing: AtomicBool,
    audible: AtomicBool,
    recovery: Mutex<Option<Recovery>>,
    bridge: skydive::Bridge,
    control: Mutex<()>,
    requested: AtomicU64,
    lookup: AtomicU64,
    service: queries::Service,
    turn: Mutex<Option<Turn>>,
}
impl Signals {
    fn finish(&self, ticket: Option<u64>) {
        if let Some(id) = ticket
            && let Some(t) = self.turn.lock().unwrap().as_mut()
        {
            t.finished(id, Instant::now());
        }
    }
}
#[derive(Clone)]
struct Session {
    id: u64,
    signals: Arc<Signals>,
    tx: Sender<(u64, Event)>,
    speech: mpsc::SyncSender<Utterance>,
}
// Retain only the most recent failed online passage, in RAM, for manual replay.
struct Recovery {
    job: Utterance,
    error: String,
    at: Instant,
}
impl Recovery {
    fn valid(&self, ticket: u64) -> bool {
        self.job.ticket == ticket && self.at.elapsed() < Duration::from_secs(90)
    }
}
struct Utterance {
    routine: Option<crate::fish::RoutineAudio>,
    completion: Option<Sender<Result<()>>>,
    turn: Option<u64>,
    ticket: u64,
    text: String,
    prefs: Settings,
}
impl Drop for Utterance {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.text);
    }
}
impl Session {
    fn active(&self) -> bool {
        self.signals.generation.load(SeqCst) == self.id
    }
    fn send(&self, event: Event) {
        let _ = self.tx.send((self.id, event));
    }
    fn say(&self, text: String, prefs: &Settings) {
        self.enqueue(text, prefs, None);
    }

    fn reply(&self, text: String, prefs: &Settings) {
        if !self.active() {
            return;
        }
        let turn = self
            .signals
            .turn
            .lock()
            .unwrap()
            .as_mut()
            .filter(|a| a.ticket == self.signals.requested.load(SeqCst))
            .map(|a| {
                a.fragment(&text, Instant::now());
                a.ticket
            });
        self.enqueue(text, prefs, turn);
    }

    fn enqueue(&self, text: String, prefs: &Settings, turn: Option<u64>) {
        let ticket = self.signals.voice.load(SeqCst);
        if !self.active()
            || self
                .speech
                .try_send(Utterance {
                    routine: None,
                    completion: None,
                    ticket,
                    text,
                    prefs: prefs.clone(),
                    turn,
                })
                .is_err()
        {
            self.signals.finish(turn);
            if self.active() {
                self.send(Event::Error("A fila de leitura está cheia.".into()));
            }
        }
    }

    fn query(&self, query: Query, prefs: &Settings, spoken: bool) {
        let prefs = prefs.clone();
        let s = self.clone();
        let id = self.signals.lookup.fetch_add(1, SeqCst) + 1;
        let voice = self.signals.voice.load(SeqCst);
        s.send(Event::Looking(query));
        thread::spawn(move || {
            let result = s
                .signals
                .service
                .lookup(query, prefs.city.as_ref(), !spoken);
            if !s.active() || s.signals.lookup.load(SeqCst) != id {
                return;
            }
            match result {
                Ok(answer) => {
                    if spoken && prefs.speak_queries && s.signals.voice.load(SeqCst) == voice {
                        s.say(answer.speech.clone(), &prefs);
                    }
                    s.send(Event::Answer(answer));
                }
                Err(e) => s.send(Event::LookupError(e.to_string())),
            }
        });
    }

    fn activity(&self) {
        let mut turn = self.signals.turn.lock().unwrap();
        if self.active()
            && let Some(t) = turn.as_mut()
        {
            t.activity(Instant::now());
        }
    }

    fn supervise(&self, ticket: u64, pid: u32) {
        let active = || self.active() && self.signals.requested.load(SeqCst) == ticket;
        while active() {
            thread::sleep(Duration::from_millis(400));
            if !active() {
                break;
            }
            let target = skydive::composer().ok().flatten().map(|(_, p)| p);
            let listening = skydive::listening(pid);
            if target != Some(pid) || !matches!(listening, Ok(true)) {
                if active() && listening.is_err() {
                    self.send(Event::Error(
                        "Não consegui verificar o microfone. Confira o Skydive.".into(),
                    ));
                }
                break;
            }
            let due = || {
                self.signals
                    .turn
                    .lock()
                    .unwrap()
                    .as_ref()
                    .is_some_and(|t| t.ticket == ticket && t.due(Instant::now()).is_some())
            };
            if !due() {
                continue;
            }
            let Ok(_lock) = self.signals.control.lock() else {
                return;
            };
            let valid = || active() && due();
            if !valid() {
                continue;
            }
            let result = self.signals.bridge.control(skydive::Action::Mute, valid);
            if active() {
                if result.is_err() && !due() {
                    continue;
                }
                self.send(match result {
                    Ok(_) => Event::Status(
                        "Skydive silenciado automaticamente. A escuta local continua.".into(),
                    ),
                    Err(e) => Event::Error(format!("Falha ao silenciar o Skydive. {e}")),
                });
            }
            break;
        }
        let mut turn = self.signals.turn.lock().unwrap();
        if turn.as_ref().is_some_and(|t| t.ticket == ticket) {
            *turn = None;
        }
    }
    fn act(&self, cmd: Command, follow_up: FollowUp, idle_seconds: u32) {
        if !self.active() {
            return;
        }
        let s = self.clone();
        // Serialize UI Automation and keep the most recent pending command.
        // In particular, a stop issued during startup must not be discarded.
        let ticket = s.signals.requested.fetch_add(1, SeqCst) + 1;
        let owned = self.signals.turn.lock().unwrap().take().map(|t| t.pid);
        s.send(Event::Status(
            if cmd == Command::Wake {
                "Focando a entrada do Skydive…"
            } else {
                "Silenciando o Skydive…"
            }
            .into(),
        ));
        thread::spawn(move || {
            let Ok(_lock) = s.signals.control.lock() else {
                return;
            };
            let current = || s.active() && s.signals.requested.load(SeqCst) == ticket;
            if !current() {
                return;
            }
            let action = match cmd {
                Command::Wake => skydive::Action::Wake,
                Command::Mute => skydive::Action::Mute,
                Command::Other => return,
            };
            let result = speech::in_apartment(|| s.signals.bridge.control(action, || s.active()));
            let _ = s.tx.send((0, Event::Access(s.signals.bridge.status())));
            if !current() {
                return;
            }
            let outcome = match result {
                Ok(done) => done,
                Err(e) => {
                    s.send(Event::Error(e.to_string()));
                    return;
                }
            };
            s.send(Event::Status(outcome.message.into()));
            if action == skydive::Action::Wake
                && follow_up != FollowUp::Always
                && let Ok(Some((_, pid))) = skydive::composer()
                && (outcome.opened || owned == Some(pid))
            {
                let mut turn = s.signals.turn.lock().unwrap();
                if !current() {
                    return;
                }
                *turn = Some(Turn::start(
                    ticket,
                    pid,
                    follow_up,
                    idle_seconds,
                    Instant::now(),
                ));
                drop(turn);
                drop(_lock);
                if let Err(e) = speech::in_apartment(|| {
                    s.supervise(ticket, pid);
                    Ok(())
                }) {
                    s.send(Event::Error(e.to_string()));
                }
            }
        });
    }
}
pub struct Engine {
    signals: Arc<Signals>,
    tx: Sender<(u64, Event)>,
    rx: Receiver<(u64, Event)>,
    speech: mpsc::SyncSender<Utterance>,
    model: Arc<Mutex<Option<Recognizer>>>,
}
impl Default for Engine {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        let signals = Arc::new(Signals::default());
        signals.generation.store(1, SeqCst);
        let (speech, jobs) = mpsc::sync_channel::<Utterance>(3);
        let state = signals.clone();
        let events = tx.clone();
        thread::spawn(move || {
            while let Ok(mut job) = jobs.recv() {
                if job.ticket != state.voice.load(SeqCst) {
                    state.finish(job.turn);
                    continue;
                }
                state.recovery.lock().unwrap().take();
                state.playing.store(true, SeqCst);
                let result = speech::in_apartment(|| {
                    speech::play(
                        &job.text,
                        &job.prefs,
                        &state.voice,
                        job.ticket,
                        job.routine.take(),
                        |stage| {
                            if state.voice.load(SeqCst) == job.ticket {
                                state.audible.store(stage == speech::Stage::Playing, SeqCst);
                                let _ = events.send((0, Event::Voice(stage)));
                            }
                        },
                    )
                });
                state.audible.store(false, SeqCst);
                state.playing.store(false, SeqCst);
                state.finish(job.turn.take());
                if let Some(tx) = job.completion.take() {
                    if state.voice.load(SeqCst) == job.ticket {
                        let _ = tx.send(result);
                    }
                    continue;
                }
                if state.voice.load(SeqCst) == job.ticket {
                    match result {
                        Ok(()) => {
                            let _ = events.send((0, Event::Voice(speech::Stage::Complete)));
                        }
                        Err(e) => {
                            let message = e.to_string();
                            if job.prefs.online {
                                *state.recovery.lock().unwrap() = Some(Recovery {
                                    job,
                                    error: message.clone(),
                                    at: Instant::now(),
                                });
                            }
                            let _ = events.send((0, Event::Reading(reader::State::Failure)));
                            let _ = events.send((0, Event::Error(message)));
                        }
                    }
                }
            }
        });
        let engine = Self {
            signals,
            tx,
            rx,
            speech,
            model: Arc::default(),
        };
        engine.refresh();
        engine
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        self.signals.hub.shutdown.store(true, SeqCst);
        self.stop();
    }
}
impl Engine {
    fn session(&self) -> Session {
        Session {
            id: self.signals.generation.load(SeqCst),
            signals: self.signals.clone(),
            tx: self.tx.clone(),
            speech: self.speech.clone(),
        }
    }
    pub fn inspect_access(&self) {
        let s = self.session();
        thread::spawn(move || {
            let _ = s.tx.send((0, Event::Access(s.signals.bridge.status())));
        });
    }
    pub fn authorize(&self) {
        let s = self.session();
        thread::spawn(move || {
            let result =
                speech::in_apartment(|| s.signals.bridge.authorize()).map_err(|e| e.to_string());
            let _ = s.tx.send((0, Event::Access(s.signals.bridge.status())));
            let _ = s.tx.send((0, Event::AccessResult(result)));
        });
    }
    pub fn disconnect(&self) {
        let s = self.session();
        thread::spawn(move || {
            s.signals.bridge.disconnect();
            let _ = s.tx.send((0, Event::Access(s.signals.bridge.status())));
            let _ = s.tx.send((
                0,
                Event::AccessResult(Ok("Acesso encerrado. O auxiliar foi desconectado.")),
            ));
        });
    }
    pub fn refresh(&self) {
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send((0, Event::Devices(audio::devices())));
            let _ = tx.send((
                0,
                Event::Voices(speech::in_apartment(speech::voices).unwrap_or_default()),
            ));
        });
    }
    pub fn poll(&self) -> Option<Event> {
        while let Ok((id, e)) = self.rx.try_recv() {
            if id == 0 || self.signals.generation.load(SeqCst) == id {
                return Some(e);
            }
        }
        None
    }
    pub fn level(&self) -> f32 {
        f32::from_bits(self.signals.level.load(SeqCst))
    }
    pub fn progress(&self) -> f32 {
        f32::from_bits(self.signals.progress.load(SeqCst))
    }
    pub fn playing(&self) -> bool {
        self.signals.playing.load(SeqCst)
    }
    pub fn failure(&self) -> Option<String> {
        let mut slot = self.signals.recovery.lock().unwrap();
        let stored = slot.as_ref()?;
        if stored.valid(self.signals.voice.load(SeqCst)) {
            return Some(stored.error.clone());
        }
        slot.take();
        None
    }
    pub fn forget(&self) {
        self.signals.recovery.lock().unwrap().take();
    }
    pub fn replay(&self, local: bool) {
        let Some(failed) = self.signals.recovery.lock().unwrap().take() else {
            return;
        };
        if !failed.valid(self.signals.voice.load(SeqCst)) {
            return;
        }
        let mut job = failed.job;
        if local {
            job.prefs.online = false;
        }
        if self.speech.try_send(job).is_err() {
            let _ = self
                .tx
                .send((0, Event::Error("A fila de leitura está cheia.".into())));
        }
    }
    pub fn silence(&self) {
        self.control_routine(crate::routines::Action::Stop);
        self.signals.voice.fetch_add(1, SeqCst);
        self.forget();
    }
    pub fn preview(&self, prefs: &Settings) {
        self.silence();
        self.session().say(
            if prefs.qwen {"Boa noite, senhor. Seus sistemas estão operacionais. Devo preparar o resumo para amanhã?"}else{"Olá! A voz está configurada. Tudo pronto para começar."}.into(),
            prefs,
        );
    }
    pub fn query(&self, query: Query, prefs: &Settings) {
        self.session().query(query, prefs, false);
    }
    pub fn speak_answer(&self, a: &Answer, prefs: &Settings) {
        self.silence();
        self.session().say(a.speech.clone(), prefs);
    }
    pub fn mute(&self) {
        self.session().act(Command::Mute, FollowUp::Always, 15);
    }
    pub fn stop(&self) {
        self.dialog_key(0);
        self.signals.hub.testing.store(false, SeqCst);
        self.signals.generation.fetch_add(1, SeqCst);
        self.signals.turn.lock().unwrap().take();
        self.silence();
        self.signals.level.store(0, SeqCst);
    }
    pub fn install(&self) {
        self.signals.progress.store(0, SeqCst);
        let s = self.session();
        thread::spawn(move || {
            let result = model::install(|pct| s.signals.progress.store(pct.to_bits(), SeqCst));
            let _ =
                s.tx.send((0, Event::Installed(result.map_err(|e| e.to_string()))));
        });
    }
    pub fn start(&self, mode: Mode, prefs: Settings, training: Training) {
        self.stop();
        self.signals.hub.testing.store(mode != Mode::Live, SeqCst);
        let s = self.session();
        let model = self.model.clone();
        thread::spawn(move || {
            let result = listen(&s, mode, prefs, training, model);
            if let Err(err) = result {
                s.send(Event::Error(err.to_string()));
            }
            s.send(Event::Done);
        });
    }
}

pub fn detect(text: &str, clip: &[f32], prefs: &Settings, training: &Training) -> (Command, bool) {
    let cmd = classify(text, &prefs.wake);
    if cmd != Command::Other || training.name != prefs.wake || training.samples.len() != 5 {
        return (cmd, false);
    }
    let normalized = clean(text);
    let words: Vec<_> = normalized.split_whitespace().collect();
    let short = words.len() <= 1 || (words.len() == 2 && matches!(words[0], "ei" | "oi" | "hey"));
    if short
        && !matches!(
            normalized.as_str(),
            "nao" | "pare" | "chega" | "parou" | "para" | "silencio" | "cancelar"
        )
        && audio::signature(clip).is_some_and(|sig| audio::similar(&sig, &training.samples))
    {
        return (Command::Wake, true);
    }
    (cmd, false)
}

// A spoken prompt can contain the literal confirmation phrase. Discard its
// frames before segmentation, then start a clean clip after the speaker tail.
fn guard_frames(key: u64, audible: bool, now: Instant, echo_until: &mut Instant) -> bool {
    if audible {
        let tail = if key == 0 { 1050 } else { 360 };
        *echo_until = now + Duration::from_millis(tail);
    }
    key != 0 && now < *echo_until
}

fn listen(
    s: &Session,
    mode: Mode,
    prefs: Settings,
    training: Training,
    cache: Arc<Mutex<Option<Recognizer>>>,
) -> Result<()> {
    let mut model = cache
        .lock()
        .map_err(|_| anyhow::anyhow!("Reinicie o aplicativo para recarregar o modelo."))?;
    if !s.active() {
        return Ok(());
    }
    if model.is_none() {
        *model = Some(Recognizer::load()?);
    }
    let model = model.as_ref().unwrap();
    if !s.active() {
        return Ok(());
    }
    let (tx, rx) = mpsc::sync_channel(100);
    let _stream = audio::open(&prefs.device, tx)
        .context("Não consegui abrir o microfone. Confira as permissões do Windows.")?;
    s.send(Event::Ready);
    if mode == Mode::Live {
        s.monitor(&prefs);
    }
    if prefs.read && mode == Mode::Live {
        let worker = s.clone();
        let config = prefs.clone();
        thread::spawn(move || {
            let result = speech::in_apartment(|| {
                reader::watch(
                    config.marked,
                    || worker.active(),
                    |text| worker.reply(text, &config),
                    |state| {
                        if state == reader::State::Recognized && worker.active() {
                            worker.activity();
                        }
                        worker.send(Event::Reading(state));
                    },
                )
            });
            if let Err(e) = result {
                worker.send(Event::Reading(reader::State::Failure));
                worker.send(Event::Error(format!("Leitura indisponível. {e}")));
            }
        });
    }
    let mut detector = if mode == Mode::Train {
        audio::Segmenter::new(prefs.sensitivity)
    } else {
        audio::Segmenter::commands(prefs.sensitivity)
    };
    let mut dialog_key = 0;
    let begin = Instant::now();
    let mut echo_until = begin;
    let mut last_frame = begin;
    let mut speech_frames = 0;
    while s.active() {
        ensure!(
            mode == Mode::Live || begin.elapsed() < Duration::from_secs(9),
            "Não detectei uma frase. Confira o microfone e o limiar em Ajustes."
        );
        let frame = match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(frame) if !frame.is_empty() => frame,
            Err(mpsc::RecvTimeoutError::Timeout)
                if last_frame.elapsed() < Duration::from_secs(3) =>
            {
                continue;
            }
            _ => bail!("O microfone parou de enviar áudio."),
        };
        last_frame = Instant::now();
        let level = audio::rms(&frame);
        s.signals.level.store(level.to_bits(), SeqCst);
        let key = s.signals.dialog.load(SeqCst);
        if guard_frames(
            key,
            s.signals.audible.load(SeqCst),
            last_frame,
            &mut echo_until,
        ) {
            speech_frames = 0;
            // Force a fresh detector after playback, even for a repeated prompt.
            dialog_key = 0;
            detector = audio::Segmenter::commands(prefs.sensitivity);
            continue;
        }
        if mode == Mode::Live && Instant::now() >= echo_until && level >= prefs.sensitivity {
            speech_frames += 1;
            if speech_frames >= 4 {
                s.activity();
                speech_frames = 0;
            }
        } else {
            speech_frames = 0;
        }
        if mode == Mode::Live && key != dialog_key {
            dialog_key = key;
            detector = if key != 0 {
                audio::Segmenter::dictation(prefs.sensitivity)
            } else {
                audio::Segmenter::commands(prefs.sensitivity)
            };
        }
        let Some(clip) = detector.push(&frame) else {
            continue;
        };
        let start = Instant::now();
        let text = model.recognize(&clip);
        if !s.active() {
            break;
        }
        if mode == Mode::Train {
            let sig = audio::signature(&clip)
                .context("Fala curta ou longa demais. Repita só a chamada.")?;
            ensure!(
                classify(&text, &prefs.wake) != Command::Mute,
                "Use a chamada para treinar, sem o comando de parada."
            );
            s.send(Event::Sample(sig, text));
            break;
        }
        if mode == Mode::Live {
            if key != s.signals.dialog.load(SeqCst) {
                continue;
            }
            if key != 0 {
                let first =
                    start - Duration::from_secs_f64(clip.len() as f64 / f64::from(audio::RATE));
                if first >= echo_until {
                    if classify(&text, &prefs.wake) == Command::Mute {
                        s.act(Command::Mute, prefs.follow_up, prefs.idle_seconds);
                    } else {
                        s.send(Event::Dictation(key, first, text));
                    }
                }
                continue;
            }
        }
        // Exact presentation controls must work while the voice is playing.
        if mode == Mode::Live
            && (start >= echo_until
                || s.signals.hub.running() && crate::routines::action(&text).is_some())
            && s.routine_voice(&text, &prefs)
        {
            continue;
        }
        if mode == Mode::Live
            && !s.signals.hub.running()
            && start >= echo_until
            && let Some(q) = queries::recognize(&text, &prefs.wake)
        {
            s.query(q, &prefs, true);
            continue;
        }
        let (cmd, acoustic) = detect(&text, &clip, &prefs, &training);
        if mode == Mode::Test {
            s.send(Event::Test(
                text,
                cmd,
                start.elapsed().as_millis(),
                acoustic,
            ));
            break;
        }
        match cmd.allowed(mode == Mode::Live, start < echo_until) {
            Command::Wake if s.signals.hub.running() => {}
            Command::Other => {}
            action => s.act(action, prefs.follow_up, prefs.idle_seconds),
        }
    }
    Ok(())
}

#[cfg(test)]
mod recovery_tests {
    use super::*;

    #[test]
    fn discard_spoken_prompt_before_collecting_the_reply() {
        let end = Instant::now();
        let mut guard = end;
        assert!(guard_frames(7, true, end, &mut guard));
        assert!(guard_frames(
            7,
            false,
            end + Duration::from_millis(340),
            &mut guard
        ));
        assert!(!guard_frames(
            7,
            false,
            end + Duration::from_millis(500),
            &mut guard
        ));
        // Outside a dialogue, allow stop and routine controls during playback.
        assert!(!guard_frames(0, true, end, &mut guard));
        assert_eq!(guard, end + Duration::from_millis(1050));
    }
    #[test]
    fn only_reader_jobs_extend_the_current_skydive_turn() {
        let (tx, _) = mpsc::channel();
        let (speech, jobs) = mpsc::sync_channel(2);
        let session = Session {
            id: 0,
            signals: Arc::default(),
            tx,
            speech,
        };
        let now = Instant::now();
        *session.signals.turn.lock().unwrap() =
            Some(Turn::start(0, 1, FollowUp::AfterReply, 15, now));
        let prefs = Settings::default();
        session.say("Consulta de clima".into(), &prefs);
        assert!(jobs.recv().unwrap().turn.is_none());
        session.reply("Primeira parte.".into(), &prefs);
        session.reply("Segunda parte.".into(), &prefs);
        let due = || {
            session
                .signals
                .turn
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .due(now + Duration::from_secs(30))
        };
        session.signals.finish(jobs.recv().unwrap().turn);
        assert_eq!(due(), None);
        session.signals.finish(jobs.recv().unwrap().turn);
        assert_eq!(due(), Some(crate::turn::Reason::Reply));
        session.signals.generation.store(1, SeqCst);
        session.reply("Leitura antiga".into(), &prefs);
        assert!(jobs.try_recv().is_err());
    }

    #[test]
    fn replay_is_one_time_and_respects_the_chosen_route() {
        let (tx, rx) = mpsc::channel();
        let (speech, jobs) = mpsc::sync_channel(2);
        let engine = Engine {
            signals: Arc::default(),
            tx,
            rx,
            speech,
            model: Arc::default(),
        };
        let settings = Settings {
            online: true,
            ..Default::default()
        };
        let add = || {
            *engine.signals.recovery.lock().unwrap() = Some(Recovery {
                at: Instant::now(),
                job: Utterance {
                    routine: None,
                    completion: None,
                    turn: None,
                    ticket: 0,
                    text: "Resposta simulada".into(),
                    prefs: settings.clone(),
                },
                error: "Falha simulada".into(),
            });
        };
        for local in [true, false] {
            add();
            assert!(engine.failure().is_some());
            engine.replay(local);
            engine.replay(local);
            let job = jobs.try_recv().unwrap();
            assert_eq!(job.prefs.online, !local);
            assert_eq!(job.text, "Resposta simulada");
            assert!(settings.online && jobs.try_recv().is_err());
        }
        add();
        engine.silence();
        engine.replay(false);
        assert!(jobs.try_recv().is_err() && engine.failure().is_none());
    }
    #[test]
    fn recovery_expires_and_is_bound_to_the_active_voice_ticket() {
        let mut failed = Recovery {
            job: Utterance {
                routine: None,
                completion: None,
                turn: None,
                ticket: 7,
                text: "Texto de teste".into(),
                prefs: Settings::default(),
            },
            at: Instant::now(),
            error: "Falha".into(),
        };
        assert!(failed.valid(7));
        assert!(!failed.valid(8));
        failed.at -= Duration::from_secs(91);
        assert!(!failed.valid(7));
    }
}
