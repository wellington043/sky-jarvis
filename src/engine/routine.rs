//! Routines reuse the ordinary speech queue and the public query cache.
use super::*;
use crate::{
    routines::{Action, Book, Clock, Item, Routine},
    settings,
};
use std::sync::mpsc::{RecvTimeoutError, TryRecvError};

#[derive(Default, Clone)]
pub struct Presentation {
    pub title: String,
    pub serial: u64,
    pub blocks: Vec<crate::routines::Block>,
    pub preview: bool,
    pub index: usize,
    pub steps: Vec<Option<Item>>,
    pub active: bool,
    pub note: String,
}
#[derive(Default)]
struct State {
    config: Option<(Book, Settings)>,
    controls: Option<Sender<Action>>,
    view: Presentation,
}
#[derive(Default)]
pub(super) struct Hub {
    state: Mutex<State>,
    pub(super) feed: sky_orb::Feed,
    pub(super) shutdown: AtomicBool,
    pub(super) testing: AtomicBool,
}

impl Hub {
    pub(super) fn running(&self) -> bool {
        self.state.lock().unwrap().controls.is_some()
    }
    pub(super) fn action(&self, control: Action) {
        if let Some(tx) = &self.state.lock().unwrap().controls {
            let _ = tx.send(control);
        }
    }
}
impl Engine {
    pub fn presenting(&self) -> bool {
        self.signals.hub.running()
    }
    pub fn routine_feed(&self) -> sky_orb::Feed {
        self.signals.hub.feed.clone()
    }
    pub fn presentation(&self) -> Presentation {
        self.signals.hub.state.lock().unwrap().view.clone()
    }
    pub fn set_routines(&self, book: &Book, prefs: &Settings) {
        self.signals.hub.state.lock().unwrap().config = Some((book.clone(), prefs.clone()));
    }
    pub fn control_routine(&self, action: Action) {
        self.signals.hub.action(action);
    }
    pub fn run_routine(&self, r: &Routine, prefs: &Settings, preview: bool) -> Result<()> {
        self.session()
            .begin_routine(r.clone(), prefs.clone(), preview)
    }
    pub fn clock_worker(&self) {
        let mut s = self.session();
        thread::spawn(move || {
            let mut last = None;
            let mut history: Vec<(u32, u16)> =
                settings::read("routine-times.json").unwrap_or_default();
            while !s.signals.hub.shutdown.load(SeqCst) {
                let clock = Clock::now();
                let key = (clock.date, clock.minute);
                if last != Some(key) {
                    last = Some(key);
                    let found = {
                        let state = s.signals.hub.state.lock().unwrap();
                        state.config.as_ref().and_then(|(b, p)| {
                            b.items
                                .iter()
                                .find(|r| r.due(clock))
                                .map(|r| (r.clone(), p.clone()))
                        })
                    };
                    if let Some((item, prefs)) = found
                        && !history.contains(&key)
                    {
                        s.id = s.signals.generation.load(SeqCst);
                        history.retain(|(date, _)| *date == clock.date);
                        history.push(key);
                        if let Err(e) = settings::write("routine-times.json", &history)
                            .and_then(|()| s.begin_routine(item, prefs, false))
                        {
                            s.send(Event::Error(format!("Rotina agendada não iniciada. {e}")));
                        }
                    }
                }
                thread::sleep(Duration::from_secs(2));
            }
        });
    }
}
impl Session {
    pub(super) fn routine_voice(&self, text: &str, prefs: &Settings) -> bool {
        let hub = &self.signals.hub;
        if hub.running() {
            if let Some(act) = crate::routines::action(text) {
                hub.action(act);
                return true;
            }
            return false;
        }
        let item = hub
            .state
            .lock()
            .unwrap()
            .config
            .as_ref()
            .and_then(|(book, current)| {
                book.find(text, &prefs.wake)
                    .map(|r| (r.clone(), current.clone()))
            });
        let Some((item, current)) = item else {
            return false;
        };
        if let Err(e) = self.begin_routine(item, current, false) {
            self.send(Event::Error(e.to_string()));
        }
        true
    }
    fn begin_routine(&self, r: Routine, prefs: Settings, preview: bool) -> Result<()> {
        self.launch(r, prefs, preview, |text| crate::fish::stream(text, true))
    }
    fn launch(
        &self,
        r: Routine,
        prefs: Settings,
        preview: bool,
        prepare: impl Fn(&str) -> Result<crate::fish::Stream> + Send + 'static,
    ) -> Result<()> {
        r.validate(&prefs.wake)?;
        ensure!(
            self.signals.dialog.load(SeqCst) == 0,
            "Finalize a resposta de WhatsApp antes da rotina."
        );
        let hub = &self.signals.hub;
        ensure!(
            self.active() && !hub.testing.load(SeqCst),
            "Finalize o treino ou o teste antes de iniciar."
        );
        let mut state = hub.state.lock().unwrap();
        ensure!(state.controls.is_none(), "Há uma rotina em execução.");
        ensure!(
            !self.signals.playing.load(SeqCst),
            "Aguarde o fim da leitura."
        );
        let (tx, rx) = mpsc::channel();
        state.controls = Some(tx);
        state.view = Presentation {
            title: r.phrase.clone(),
            serial: state.view.serial.wrapping_add(1),
            blocks: r.steps.clone(),
            preview,
            index: 0,
            steps: vec![None; r.steps.len()],
            active: true,
            note: String::new(),
        };
        drop(state);
        let s = self.clone();
        self.send(Event::Status(format!("{} em andamento.", r.phrase)));
        thread::spawn(move || {
            let finished = s.present(&r, &prefs, preview, rx, prepare);
            let hub = &s.signals.hub;
            let mut state = hub.state.lock().unwrap();
            hub.feed.show(None);
            state.controls = None;
            state.view.active = false;
            let msg = if finished {
                "Rotina concluída."
            } else {
                "Rotina interrompida."
            };
            if !finished {
                state.view.note = msg.into();
            }
            s.send(Event::Status(if state.view.note.is_empty() {
                msg.into()
            } else {
                state.view.note.clone()
            }));
        });
        Ok(())
    }

    fn present(
        &self,
        r: &Routine,
        prefs: &Settings,
        preview: bool,
        controls: Receiver<Action>,
        prepare: impl Fn(&str) -> Result<crate::fish::Stream>,
    ) -> bool {
        use crate::routines::Block;
        let (data, results) = mpsc::channel();
        let hub = &self.signals.hub;
        let clock = Clock::now();
        let mut cards = vec![None; r.steps.len()];
        for (i, &block) in r.steps.iter().enumerate() {
            if preview {
                cards[i] = Some(Item::examples(block, r));
            } else if matches!(block, Block::News | Block::Agenda) {
                let tx = data.clone();
                thread::spawn(move || {
                    let result = if block == Block::News {
                        crate::news::headlines()
                    } else {
                        crate::calendar::today()
                    };
                    let group = result.unwrap_or_else(|e| vec![Item::remote(block, Err(e), None)]);
                    let _ = tx.send((i, group));
                });
            } else if let Some(q) = block.query() {
                let tx = data.clone();
                let city = prefs.city.clone();
                let signals = self.signals.clone();
                thread::spawn(move || {
                    let a = signals.service.lookup(q, city.as_ref(), false);
                    let _ = tx.send((i, vec![Item::remote(block, a, city.as_ref())]));
                });
            } else {
                cards[i] = Some(vec![Item::local(block, r, clock)]);
            }
        }
        drop(data);
        let mut index = 0;
        let mut group = 0;
        let mut slide = 0;
        let mut sound = r.speak && !preview;
        let mut consecutive_failures = 0;
        let mut fish_available = true;
        let mut ahead = None;
        let wait = || match controls.recv_timeout(Duration::from_millis(65)) {
            Ok(a) => Some(a),
            Err(RecvTimeoutError::Disconnected) => Some(Action::Stop),
            Err(RecvTimeoutError::Timeout) => {
                if self.active() {
                    None
                } else {
                    Some(Action::Stop)
                }
            }
        };
        'steps: while group < cards.len() {
            let started = Instant::now();
            {
                hub.state.lock().unwrap().view.index = index;
                hub.feed.show(None);
            }
            while cards[group].is_none() {
                for (i, item) in results.try_iter() {
                    cards[i] = Some(item);
                }
                if cards[group].is_some() {
                    break;
                }
                if started.elapsed() > Duration::from_secs(12) {
                    cards[group] = Some(vec![Item::remote(
                        r.steps[group],
                        Err(anyhow::anyhow!("Tempo de consulta esgotado.")),
                        None,
                    )]);
                    break;
                }
                match wait() {
                    Some(Action::Stop) => return false,
                    Some(Action::Next) => {
                        index += 1;
                        group += 1;
                        continue 'steps;
                    }
                    _ => {}
                }
            }
            let batch = cards[group].as_ref().unwrap();
            let group_size = batch.len();
            let item = batch[slide].clone();
            let total = {
                let mut state = hub.state.lock().unwrap();
                let v = &mut state.view;
                if slide == 0 && v.steps[index].is_none() && batch.len() > 1 {
                    v.blocks.splice(
                        index..index,
                        std::iter::repeat_n(item.block, batch.len() - 1),
                    );
                    v.steps
                        .splice(index..index, std::iter::repeat_n(None, batch.len() - 1));
                }
                v.steps[index] = Some(item.clone());
                v.steps.len()
            };
            hub.feed.show(Some(sky_orb::Card {
                title: item.block.title().into(),
                value: item.value.clone(),
                detail: item.detail.clone(),
                stamp: item.stamp.clone(),
                step: index + 1,
                total,
                preview,
                failed: item.failed,
            }));
            let shown = Instant::now();
            let ticket = self.signals.voice.load(SeqCst);
            let mut done = None;
            let mut online = false;
            let downloaded = Arc::new(AtomicBool::new(false));
            let mut prepared = ahead.take();
            if sound
                && !item.speech.is_empty()
                && self.active()
                && let Some(voice) = speech_settings(item.block, prefs)
                && (!voice.online || fish_available)
            {
                online = voice.online;
                let (tx, rx) = mpsc::channel();
                if self
                    .speech
                    .try_send(Utterance {
                        turn: None,
                        ticket,
                        text: item.speech.clone(),
                        prefs: voice,
                        completion: Some(tx),
                        routine: if online && item.block != Block::Agenda {
                            Some(crate::fish::RoutineAudio {
                                downloaded: downloaded.clone(),
                                prepared: prepared.take(),
                            })
                        } else {
                            None
                        },
                    })
                    .is_ok()
                {
                    done = Some(rx);
                } else {
                    hub.state.lock().unwrap().view.note =
                        "Fila de áudio cheia. Exibindo os cartões.".into();
                    sound = false;
                }
            }
            let duration = if done.is_some() {
                2300
            } else if preview {
                3400
            } else {
                4600
            };
            loop {
                if let Some(rx) = &done {
                    match rx.try_recv() {
                        Ok(Ok(())) => {
                            if online {
                                consecutive_failures = 0;
                            }
                            done = None;
                        }
                        Err(TryRecvError::Empty) => {}
                        Ok(Err(e)) => {
                            if online {
                                consecutive_failures += 1;
                                fish_available =
                                    consecutive_failures < 2 && crate::fish::transient(&e);
                            } else {
                                sound = false;
                            }
                            let note = if sound && fish_available {
                                format!("{} sem áudio. {e}", item.block.title())
                            } else {
                                e.to_string()
                            };
                            hub.state.lock().unwrap().view.note = note;
                            done = None;
                        }
                        Err(TryRecvError::Disconnected) => return false,
                    }
                }
                let action = wait();
                // Only after the current synthesis succeeded, while sound drains.
                // Don't request calendar text, anything beyond the next card, or
                // any audio in preview. Stop/repeat drop pending work.
                if action.is_none()
                    && sound
                    && fish_available
                    && ahead.is_none()
                    && downloaded.load(SeqCst)
                    && self.active()
                    && self.signals.voice.load(SeqCst) == ticket
                {
                    for (i, group_data) in results.try_iter() {
                        if cards[i].is_none() {
                            cards[i] = Some(group_data);
                        }
                    }
                    if let Some(text) = upcoming(&cards, group, slide) {
                        downloaded.store(false, SeqCst);
                        ahead = prepare(text).ok();
                    }
                }
                if action.is_some() && done.is_some() {
                    let _ = self.signals.voice.compare_exchange(
                        ticket,
                        ticket.wrapping_add(1),
                        SeqCst,
                        SeqCst,
                    );
                }
                match action {
                    Some(Action::Stop) => return false,
                    Some(Action::Repeat) => {
                        ahead = None;
                        continue 'steps;
                    }
                    Some(Action::Next) => break,
                    None if done.is_none() && shown.elapsed().as_millis() >= duration => break,
                    _ => {}
                }
            }
            index += 1;
            slide += 1;
            if slide == group_size {
                group += 1;
                slide = 0;
            }
        }
        true
    }
}

fn upcoming(cards: &[Option<Vec<Item>>], group: usize, slide: usize) -> Option<&str> {
    let current = cards.get(group)?.as_ref()?;
    let next = current
        .get(slide + 1)
        .or_else(|| cards.get(group + 1)?.as_ref()?.first())?;
    (next.block != crate::routines::Block::Agenda && !next.speech.is_empty() && !next.failed)
        .then_some(&next.speech)
}
fn speech_settings(block: crate::routines::Block, prefs: &Settings) -> Option<Settings> {
    let mut voice = prefs.clone();
    if block == crate::routines::Block::Agenda {
        if !prefs.calendar_speak {
            return None;
        }
        voice.online &= prefs.calendar_online;
    }
    Some(voice)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routines::Block;
    fn rig() -> (Engine, Receiver<Utterance>) {
        let (tx, rx) = mpsc::channel();
        let (speech, jobs) = mpsc::sync_channel(3);
        (
            Engine {
                tx,
                rx,
                speech,
                model: Arc::default(),
                signals: Arc::default(),
            },
            jobs,
        )
    }

    #[test]
    fn one_timeout_does_not_silence_the_next_card() {
        let (e, jobs) = rig();
        let r = Routine {
            steps: vec![Block::Greeting, Block::Clock],
            ..Default::default()
        };
        let prefs = Settings {
            online: true,
            ..Default::default()
        };
        e.run_routine(&r, &prefs, false).unwrap();
        let first = jobs.recv_timeout(Duration::from_secs(2)).unwrap();
        first
            .completion
            .as_ref()
            .unwrap()
            .send(Err(crate::fish::Problem::Timeout.into()))
            .unwrap();
        until(|| !e.presentation().note.is_empty());
        e.control_routine(Action::Next);
        let second = jobs
            .recv_timeout(Duration::from_secs(1))
            .expect("clock should be narrated");
        assert!(second.prefs.online);
        assert_ne!(second.text, first.text);
        e.stop();
    }

    #[test]
    fn lookahead_only_uses_the_immediate_public_card() {
        let r = Routine::default();
        let card = |b| Item::local(b, &r, Clock::now());
        let mut groups = vec![Some(vec![card(Block::Greeting)]), None];
        assert!(upcoming(&groups, 0, 0).is_none());
        groups[1] = Some(vec![card(Block::Agenda)]);
        assert!(upcoming(&groups, 0, 0).is_none());
        groups[1] = Some(vec![card(Block::Clock)]);
        assert_eq!(
            upcoming(&groups, 0, 0).unwrap(),
            groups[1].as_ref().unwrap()[0].speech
        );
        assert!(upcoming(&groups, 1, 0).is_none());
        groups[0] = Some(vec![card(Block::News), card(Block::News)]);
        groups[0].as_mut().unwrap()[1].speech = "Segunda notícia".into();
        assert_eq!(upcoming(&groups, 0, 0), Some("Segunda notícia"));
    }
    #[test]
    fn prepare_once_while_current_card_is_playing_and_promote_it_on_next() {
        use crate::fish::{Packet, spawn_stream};
        let (e, jobs) = rig();
        let (tx, warm) = mpsc::channel();
        let r = Routine {
            steps: vec![Block::Greeting, Block::Clock],
            ..Default::default()
        };
        e.session()
            .launch(
                r,
                Settings {
                    online: true,
                    ..Default::default()
                },
                false,
                move |text| {
                    tx.send(text.to_owned()).unwrap();
                    spawn_stream(None, |_| Ok(Box::new(std::io::Cursor::new(vec![0, 64]))))
                },
            )
            .unwrap();
        let first = jobs.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(warm.try_recv().is_err());
        first
            .routine
            .as_ref()
            .unwrap()
            .downloaded
            .store(true, SeqCst);
        let planned = warm.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(e.presentation().index, 0);
        e.control_routine(Action::Next);
        let mut second = jobs.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(planned, second.text);
        let ready = second.routine.take().unwrap().prepared.unwrap();
        assert!(
            matches!(ready.packets.recv_timeout(Duration::from_secs(1)),Ok(Packet::Pcm(data)) if data==vec![0.5])
        );
        e.control_routine(Action::Stop);
        until(|| !e.presenting());
        assert!(warm.try_recv().is_err());
    }

    fn until(f: impl Fn() -> bool) {
        let start = Instant::now();
        while !f() {
            assert!(start.elapsed() < Duration::from_secs(3), "Timed out");
            thread::sleep(Duration::from_millis(10));
        }
    }
    #[test]
    fn preview_and_control_never_enqueue_speech() {
        let (e, jobs) = rig();
        let r = Routine::default();
        let prefs = Settings {
            online: true,
            ..Default::default()
        };
        e.run_routine(&r, &prefs, true).unwrap();
        assert!(e.run_routine(&r, &prefs, false).is_err());
        until(|| e.presentation().steps[0].is_some());
        assert!(!e.session().routine_voice("parar", &prefs));
        assert!(e.session().routine_voice("repetir", &prefs));
        e.control_routine(Action::Next);
        until(|| e.presentation().steps[1].is_some());
        assert!(e.session().routine_voice("encerrar resumo", &prefs));
        until(|| !e.presenting());
        assert!(jobs.try_recv().is_err());
        assert_eq!(e.presentation().index, 1);
    }
    #[test]
    fn missing_city_leaves_other_cards_and_wake_listener_intact() {
        let (e, jobs) = rig();
        let b = Book {
            items: vec![Routine {
                steps: vec![Block::Today, Block::Clock],
                speak: false,
                ..Default::default()
            }],
        };
        let prefs = Settings {
            city: None,
            ..Default::default()
        };
        e.set_routines(&b, &prefs);
        let s = e.session();
        assert!(!s.routine_voice("Bom dia", &prefs));
        assert!(s.routine_voice("Bom dia, Jarvis", &prefs));
        until(|| e.presentation().steps[0].is_some());
        assert!(e.presentation().steps[0].as_ref().unwrap().failed);
        e.control_routine(Action::Next);
        until(|| e.presentation().steps[1].is_some());
        assert!(!e.presentation().steps[1].as_ref().unwrap().failed);
        e.control_routine(Action::Next);
        until(|| !e.presenting());
        assert!(s.active());
        assert!(jobs.try_recv().is_err());
    }
    #[test]
    fn repeat_cancels_old_audio_and_speech_failure_falls_back_to_cards() {
        let (e, jobs) = rig();
        let r = Routine {
            steps: vec![Block::Greeting, Block::Clock],
            ..Default::default()
        };
        let prefs = Settings::default();
        e.signals.hub.testing.store(true, SeqCst);
        assert!(e.run_routine(&r, &prefs, false).is_err());
        e.signals.hub.testing.store(false, SeqCst);
        e.run_routine(&r, &prefs, false).unwrap();
        let first = jobs.recv_timeout(Duration::from_secs(3)).unwrap();
        e.control_routine(Action::Repeat);
        let second = jobs.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(first.text, second.text);
        assert_ne!(first.ticket, second.ticket);
        second
            .completion
            .as_ref()
            .unwrap()
            .send(Err(anyhow::anyhow!("Teste")))
            .unwrap();
        until(|| e.presentation().note.contains("Teste"));
        e.control_routine(Action::Next);
        until(|| e.presentation().steps[1].is_some());
        e.stop();
        until(|| !e.presenting());
        assert!(jobs.try_recv().is_err());
    }

    #[test]
    #[ignore = "requires an empty, disposable SKY_JARVIS_HOME"]
    fn saved_schedule_survives_restart_without_firing_twice() {
        assert!(std::env::var_os("SKY_JARVIS_HOME").is_some());
        assert!(!settings::home().exists());
        let now = Clock::now();
        let b = Book {
            items: vec![Routine {
                steps: vec![Block::Clock],
                speak: false,
                scheduled: true,
                time: format!("{:02}:{:02}", now.minute / 60, now.minute % 60),
                days: [true; 7],
                ..Default::default()
            }],
        };
        b.save().unwrap();
        let prefs = Settings::default();
        let loaded = Book::load().unwrap();
        assert_eq!(b, loaded);
        let (e, _) = rig();
        e.set_routines(&loaded, &prefs);
        e.clock_worker();
        until(|| e.presenting());
        e.control_routine(Action::Stop);
        until(|| !e.presenting());
        drop(e);
        let (restarted, _) = rig();
        restarted.set_routines(&loaded, &prefs);
        restarted.clock_worker();
        thread::sleep(Duration::from_millis(350));
        assert_eq!(restarted.presentation().serial, 0);
        assert_eq!(
            settings::read::<Vec<(u32, u16)>>("routine-times.json").unwrap(),
            [(now.date, now.minute)]
        );
    }
    #[test]
    #[ignore = "public forecast and quote services with a sample city, no playback"]
    fn live_routine_cards() {
        let (engine, rx) = rig();
        let prefs = Settings {
            city: Some(queries::search("São Paulo").unwrap().remove(0)),
            ..Default::default()
        };
        let r = Routine {
            steps: Block::ALL
                .into_iter()
                .filter(|b| !matches!(b, Block::News | Block::Agenda))
                .collect(),
            speak: false,
            ..Default::default()
        };
        engine.run_routine(&r, &prefs, false).unwrap();
        for i in 0..r.steps.len() {
            let start = Instant::now();
            while engine.presentation().steps[i].is_none() {
                assert!(start.elapsed() < Duration::from_secs(14));
                thread::sleep(Duration::from_millis(40));
            }
            let item = engine.presentation().steps[i].clone().unwrap();
            assert!(
                !item.failed && !item.value.is_empty() && !item.speech.is_empty(),
                "{} {}",
                item.block.title(),
                item.detail
            );
            engine.control_routine(Action::Next);
        }
        until(|| !engine.presenting());
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn agenda_permission_is_separate_from_general_speech() {
        let mut prefs = Settings {
            online: true,
            ..Default::default()
        };
        assert!(speech_settings(Block::News, &prefs).unwrap().online);
        assert!(!speech_settings(Block::Agenda, &prefs).unwrap().online);
        prefs.calendar_online = true;
        assert!(speech_settings(Block::Agenda, &prefs).unwrap().online);
        prefs.calendar_speak = false;
        assert!(speech_settings(Block::Agenda, &prefs).is_none());
        let (e, jobs) = rig();
        let session = e.session();
        let b = Book {
            items: vec![Routine {
                steps: vec![Block::Clock],
                ..Default::default()
            }],
        };
        let new_settings = Settings {
            online: false,
            ..prefs.clone()
        };
        e.set_routines(&b, &new_settings);
        assert!(session.routine_voice("Jarvis bom dia", &prefs));
        let job = jobs.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(!job.prefs.online);
        e.control_routine(Action::Stop);
        until(|| !e.presenting());
    }
    #[test]
    fn preview_expands_news_and_agenda_once_even_on_repeat() {
        let (e, jobs) = rig();
        let r = Routine {
            steps: vec![Block::News, Block::Agenda, Block::Clock],
            ..Default::default()
        };
        e.run_routine(&r, &Settings::default(), true).unwrap();
        until(|| e.presentation().steps[0].is_some());
        e.control_routine(Action::Repeat);
        for i in 0..6 {
            until(|| e.presentation().index == i && e.presentation().steps[i].is_some());
            e.control_routine(Action::Next);
        }
        until(|| !e.presenting());
        assert_eq!(
            e.presentation().blocks,
            vec![
                Block::News,
                Block::News,
                Block::News,
                Block::Agenda,
                Block::Agenda,
                Block::Clock
            ]
        );
        assert!(jobs.try_recv().is_err());
    }
}
