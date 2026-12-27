//! Session-bound poller and typed handoff. Never dispatch demo or stale notices.
use super::*;
use crate::messages::{
    Dialog, Stage,
    windows_feed::{Batch, Monitor, unchanged},
};
use windows::Win32::{Foundation::HANDLE, System::StationsAndDesktops::*};

fn private_desktop() -> bool {
    // No private speech on the lock/consent desktop or during a Skydive turn.
    unsafe {
        let Ok(d) = OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS) else {
            return false;
        };
        let mut name = [0u16; 32];
        let ok = GetUserObjectInformationW(
            HANDLE(d.0),
            UOI_NAME,
            Some(name.as_mut_ptr().cast()),
            64,
            None,
        )
        .is_ok();
        let _ = CloseDesktop(d);
        ok && String::from_utf16_lossy(name.split(|v| *v == 0).next().unwrap_or(&[]))
            .eq_ignore_ascii_case("default")
    }
}
fn free() -> bool {
    private_desktop()
        && match skydive::composer() {
            Ok(None) => true,
            Ok(Some((_, pid))) => matches!(skydive::listening(pid), Ok(false)),
            Err(_) => false,
        }
}

impl Session {
    pub(super) fn monitor(&self, prefs: &Settings) {
        let opt = prefs.whatsapp.clone();
        if !opt.enabled {
            return;
        }
        let session = self.clone();
        thread::spawn(move || {
            let result = speech::in_apartment(|| {
                let mut monitor = Monitor::default();
                while session.active() {
                    let blocked = opt.silent(crate::routines::Clock::now().minute) || !free();
                    let packet = monitor.scan(&opt, blocked).unwrap_or_else(|_| {
                        monitor = Monitor::default();
                        Batch {
                            fresh: vec![],
                            live: Default::default(),
                            available: false,
                            blocked: true,
                        }
                    });
                    session.send(Event::Notices(packet));
                    thread::sleep(Duration::from_millis(1350));
                }
                Ok(())
            });
            if result.is_err() {
                session.send(Event::Error(
                    "O Windows não iniciou o leitor de notificações.".into(),
                ));
            }
        });
    }
}
impl Engine {
    pub fn dialog_key(&self, key: u64) {
        self.signals.dialog.store(key, SeqCst);
    }
    pub fn announce(&self, text: String, prefs: &Settings) -> Receiver<Result<()>> {
        let (tx, rx) = mpsc::channel();
        let mut voice = prefs.clone();
        voice.online = prefs.whatsapp.online && prefs.online;
        let ticket = self.signals.voice.load(SeqCst);
        let _ = self.speech.try_send(Utterance {
            turn: None,
            ticket,
            text,
            prefs: voice,
            completion: Some(tx),
            routine: None,
        });
        rx
    }
    pub fn dispatch(
        &self,
        d: &Dialog,
        prefs: &Settings,
        key: u64,
    ) -> Receiver<Result<&'static str, String>> {
        let (tx, rx) = mpsc::channel();
        if d.stage != Stage::Working
            || d.demo
            || key == 0
            || Instant::now() >= d.until
            || !prefs.whatsapp.allows(d.notice.source)
        {
            let _ = tx.send(Err("Sem confirmação válida.".into()));
            return rx;
        }
        let opts = prefs.whatsapp.clone();
        let n = d.notice.clone();
        let draft = d.draft.clone();
        let s = self.session();
        let start = Instant::now();
        thread::spawn(move || {
            let result = speech::in_apartment(|| {
                let valid = || {
                    s.active()
                        && s.signals.dialog.load(SeqCst) == key
                        && start.elapsed() < Duration::from_secs(12)
                };
                let _guard = s
                    .signals
                    .control
                    .lock()
                    .map_err(|_| anyhow::anyhow!("Reabra o painel."))?;
                ensure!(
                    valid() && free() && !opts.silent(crate::routines::Clock::now().minute),
                    "Silencie o Skydive e confira o WhatsApp."
                );
                ensure!(
                    unchanged(&n, &opts),
                    "A notificação mudou ou sumiu. Confira a conversa."
                );
                let reply = skydive::Reply::new(n.source.channel(), &n.sender, &draft)?;
                s.signals.bridge.reply(&reply, valid)
            })
            .map_err(|e| e.to_string());
            let _ = tx.send(result);
        });
        rx
    }
}
