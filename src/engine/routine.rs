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
impl Presentation {
    pub const ESTIMATED: &'static str = "Alguns cartões usam tempos estimados.";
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
            let finished = s.present(&r, &prefs, preview, rx);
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
        if !preview && r.speak && prefs.online {
            // Join the parallel data sources against one deadline. Missing
            // sources keep their error cards but never supply text for TTS.
            let started = Instant::now();
            let mut skip = 0;
            while cards.iter().any(Option::is_none) && started.elapsed() < Duration::from_secs(12) {
                if !self.active() {
                    return false;
                }
                match controls.try_recv() {
                    Ok(Action::Stop) | Err(TryRecvError::Disconnected) => return false,
                    Ok(Action::Next) => {
                        skip += 1;
                        if skip >= cards.len() {
                            return true;
                        }
                    }
                    _ => {}
                }
                match results.recv_timeout(Duration::from_millis(45)) {
                    Ok((i, group)) => cards[i] = Some(group),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
            let items = cards
                .into_iter()
                .enumerate()
                .skip(skip)
                .flat_map(|(i, group)| {
                    group.unwrap_or_else(|| {
                        vec![Item::remote(
                            r.steps[i],
                            Err(anyhow::anyhow!("Tempo de consulta esgotado.")),
                            None,
                        )]
                    })
                })
                .collect();
            return self.narrate_report(items, prefs, &controls);
        }
        let mut index = 0;
        let mut group = 0;
        let mut slide = 0;
        let mut sound = r.speak && !preview;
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
            let item = &batch[slide];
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
            if sound
                && !item.speech.is_empty()
                && self.active()
                && let Some(voice) = speech_settings(item.block, prefs)
            {
                let (tx, rx) = mpsc::channel();
                if self
                    .speech
                    .try_send(Utterance {
                        turn: None,
                        ticket,
                        text: item.speech.clone(),
                        prefs: voice,
                        completion: Some(tx),
                        routine: None,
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
                        Ok(Ok(())) => done = None,
                        Err(TryRecvError::Empty) => {}
                        Ok(Err(e)) => {
                            hub.state.lock().unwrap().view.note =
                                format!("Áudio interrompido. {e}");
                            sound = false;
                            done = None;
                        }
                        Err(TryRecvError::Disconnected) => return false,
                    }
                }
                let action = wait();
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
                    Some(Action::Repeat) => continue 'steps,
                    Some(Action::Next) => break,
                    None if done.is_none() && shown.elapsed().as_millis() >= duration => break,
                    _ => {}
                }
            }
            index += 1;
            slide += 1;
            if slide == batch.len() {
                group += 1;
                slide = 0;
            }
        }
        true
    }

    fn show_report_card(&self, items: &[Item], index: usize) {
        let item = &items[index];
        let hub = &self.signals.hub;
        {
            let mut state = hub.state.lock().unwrap();
            state.view.steps[index] = Some(item.clone());
            state.view.index = index;
        }
        hub.feed.show(Some(sky_orb::Card {
            title: item.block.title().into(),
            value: item.value.clone(),
            detail: item.detail.clone(),
            stamp: item.stamp.clone(),
            step: index + 1,
            total: items.len(),
            preview: false,
            failed: item.failed,
        }));
    }

    fn narrate_report(
        &self,
        items: Vec<Item>,
        prefs: &Settings,
        controls: &Receiver<Action>,
    ) -> bool {
        use crate::fish::report::Report;
        let hub = &self.signals.hub;
        {
            let mut state = hub.state.lock().unwrap();
            state.view.blocks = items.iter().map(|item| item.block).collect();
            state.view.steps = vec![None; items.len()];
            state.view.index = 0;
        }
        let (script, report) = Report::compose(&items, prefs);
        let script = zeroize::Zeroizing::new(script);
        let mut index = 0;
        let mut failed = false;
        'cards: while index < items.len() && self.active() {
            self.show_report_card(&items, index);
            let item = &items[index];
            let online = report.contains(index);
            let mut done = None;
            let mut cursor = None;
            let ticket = self.signals.voice.load(SeqCst);
            let mut after = index + 1;
            if !item.failed
                && !item.speech.is_empty()
                && let Some(voice) = speech_settings(item.block, prefs)
                && (!voice.online || online && !failed)
            {
                let (tx, rx) = mpsc::channel();
                let routine = if online {
                    let playback = report.playback(index);
                    cursor = Some(playback.position.clone());
                    after = report.run_end(index);
                    Some(playback)
                } else {
                    None
                };
                let text = if online {
                    script.to_string()
                } else {
                    item.speech.clone()
                };
                if self
                    .speech
                    .try_send(Utterance {
                        routine,
                        turn: None,
                        ticket,
                        text,
                        prefs: voice,
                        completion: Some(tx),
                    })
                    .is_ok()
                {
                    done = Some(rx);
                } else {
                    hub.state.lock().unwrap().view.note =
                        "Fila de voz cheia. Exibindo os cartões.".into();
                    failed = true;
                }
            }
            let shown = Instant::now();
            loop {
                if let Some(pos) = &cursor {
                    let now = pos.load(SeqCst);
                    if now != index && now < after {
                        index = now;
                        self.show_report_card(&items, index);
                    }
                }
                if let Some(rx) = &done {
                    match rx.try_recv() {
                        Ok(Ok(())) => {
                            if online && report.estimated() {
                                hub.state.lock().unwrap().view.note =
                                    Presentation::ESTIMATED.into();
                            }
                            index = after;
                            continue 'cards;
                        }
                        Ok(Err(e)) => {
                            if online {
                                failed = true;
                            }
                            hub.state.lock().unwrap().view.note = e.to_string();
                            done = None;
                            cursor = None;
                        }
                        Err(TryRecvError::Disconnected) => return false,
                        Err(TryRecvError::Empty) => {}
                    }
                } else if shown.elapsed() >= Duration::from_millis(3400) {
                    index += 1;
                    continue 'cards;
                }
                let action = match controls.recv_timeout(Duration::from_millis(20)) {
                    Ok(a) => a,
                    Err(RecvTimeoutError::Timeout) if self.active() => continue,
                    _ => Action::Stop,
                };
                if done.is_some() {
                    let _ = self.signals.voice.compare_exchange(
                        ticket,
                        ticket.wrapping_add(1),
                        SeqCst,
                        SeqCst,
                    );
                }
                match action {
                    Action::Stop => return false,
                    Action::Next => index += 1,
                    Action::Repeat => {}
                }
                continue 'cards;
            }
        }
        self.active()
    }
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
    fn one_report_follows_the_playhead_instead_of_the_card_timer() {
        let (e, jobs) = rig();
        let r = Routine {
            steps: vec![Block::Greeting, Block::Clock],
            ..Default::default()
        };
        e.run_routine(
            &r,
            &Settings {
                online: true,
                ..Default::default()
            },
            false,
        )
        .unwrap();
        let job = jobs.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(
            job.text.contains("Hoje é"),
            "missing second card from the combined narration"
        );
        assert_eq!(e.presentation().index, 0);
        let p = job.routine.as_ref().unwrap();
        p.position.store(1, SeqCst);
        until(|| e.presentation().index == 1);
        assert!(jobs.try_recv().is_err());
        job.completion.as_ref().unwrap().send(Ok(())).unwrap();
        until(|| !e.presenting());
        assert!(jobs.try_recv().is_err());
    }
    #[test]
    fn local_calendar_stays_between_sections_of_the_same_online_script() {
        let (e, jobs) = rig();
        let (tx, controls) = mpsc::channel();
        let session = e.session();
        let prefs = Settings {
            online: true,
            calendar_online: false,
            calendar_speak: true,
            ..Default::default()
        };
        let items = [
            (Block::Greeting, "Bom dia."),
            (Block::Agenda, "Reunião de planejamento."),
            (Block::Clock, "Hoje é sexta-feira."),
        ]
        .into_iter()
        .map(|(block, speech)| {
            let mut item = Item::sample(block, &Routine::default());
            item.speech = speech.into();
            item
        })
        .collect();
        let worker = thread::spawn(move || session.narrate_report(items, &prefs, &controls));
        let next = || jobs.recv_timeout(Duration::from_secs(2)).unwrap();
        let first = next();
        assert!(first.prefs.online && first.routine.is_some());
        assert!(first.text.contains("Hoje é") && !first.text.contains("planejamento"));
        assert!(e.presentation().steps[1].is_none());
        first.completion.as_ref().unwrap().send(Ok(())).unwrap();
        let local = next();
        assert_eq!(e.presentation().index, 1);
        assert!(!local.prefs.online && local.routine.is_none());
        assert_eq!(local.text, "Reunião de planejamento.");
        local.completion.as_ref().unwrap().send(Ok(())).unwrap();
        let last = next();
        assert_eq!(e.presentation().index, 2);
        assert!(last.prefs.online && last.routine.is_some());
        assert_eq!(first.text, last.text);
        assert!(e.presentation().steps.iter().all(Option::is_some));
        last.completion.as_ref().unwrap().send(Ok(())).unwrap();
        assert!(worker.join().unwrap());
        drop(tx);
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
