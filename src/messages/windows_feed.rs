//! Windows' public listener. Only inspect the text of allowed applications.
use super::{Notice, Options, Source};
use anyhow::{Result, ensure};
use std::{
    collections::{HashSet, VecDeque, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
    time::{Duration, Instant},
};
use windows::{
    UI::Notifications::{
        KnownNotificationBindings,
        Management::{
            UserNotificationListener as Listener, UserNotificationListenerAccessStatus as Access,
        },
        NotificationKinds, UserNotification,
    },
    core::HSTRING,
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Permission {
    Allowed,
    Denied,
    Unknown,
    Unavailable,
}
fn status() -> windows::core::Result<Permission> {
    let access = Listener::Current()?.GetAccessStatus()?;
    Ok(if access == Access::Allowed {
        Permission::Allowed
    } else if access == Access::Denied {
        Permission::Denied
    } else {
        Permission::Unknown
    })
}
pub fn permission() -> Permission {
    status().unwrap_or(Permission::Unavailable)
}
pub fn request() -> Result<()> {
    if permission() != Permission::Allowed {
        // Start the request on the native UI thread. The panel polls for consent.
        let op = Listener::Current()?.RequestAccessAsync()?;
        std::thread::spawn(move || {
            let _ = crate::speech::in_apartment(|| {
                op.get()?;
                Ok(())
            });
        });
    }
    Ok(())
}
pub struct Batch {
    pub fresh: Vec<Notice>,
    pub live: HashSet<(u32, i64)>,
    pub available: bool,
    pub blocked: bool,
}
fn stamp(n: &UserNotification) -> Option<(u32, i64)> {
    Some((n.Id().ok()?, n.CreationTime().ok()?.UniversalTime))
}
fn read(n: &UserNotification, options: &Options) -> Option<Notice> {
    let (id, time) = stamp(n)?;
    let app = n.AppInfo().ok()?.AppUserModelId().ok()?.to_string();
    let source = Source::from_app(&app)?;
    if !options.allows(source) {
        return None;
    }
    let b = n
        .Notification()
        .ok()?
        .Visual()
        .ok()?
        .GetBinding(&KnownNotificationBindings::ToastGeneric().ok()?)
        .ok()?;
    let items = b.GetTextElements().ok()?;
    let mut origin = String::new();
    let mut parts = vec![];
    for i in 0..items.Size().ok()? {
        let part = items.GetAt(i).ok()?;
        let attr = part
            .Hints()
            .ok()
            .and_then(|h| h.Lookup(&HSTRING::from("placement")).ok())
            .is_some_and(|v| v == "attribution");
        let text = part.Text().ok()?.to_string();
        if attr {
            if !origin.is_empty() {
                return None;
            }
            origin = text.trim().to_string();
        } else if !text.trim().is_empty() {
            parts.push(text);
        }
    }
    Notice::parse(id, time, source, &origin, &parts)
}
pub fn unchanged(expected: &Notice, options: &Options) -> bool {
    if permission() != Permission::Allowed {
        return false;
    }
    Listener::Current()
        .and_then(|l| l.GetNotification(expected.id))
        .ok()
        .and_then(|n| read(&n, options))
        .as_ref()
        == Some(expected)
}
#[derive(Default)]
pub struct Monitor {
    prev: Option<HashSet<(u32, i64)>>,
    recent: VecDeque<(u64, Instant)>,
}
impl Monitor {
    fn once(&mut self, notice: &Notice) -> bool {
        let mut sum = DefaultHasher::new();
        (notice.sender.as_str(), notice.body.as_str()).hash(&mut sum);
        let id = sum.finish();
        self.recent
            .retain(|(_, t)| t.elapsed() < Duration::from_secs(90));
        if self.recent.iter().any(|(h, _)| *h == id) {
            return false;
        }
        if self.recent.len() >= 128 {
            self.recent.pop_front();
        }
        self.recent.push_back((id, Instant::now()));
        true
    }
    pub fn scan(&mut self, options: &Options, blocked: bool) -> Result<Batch> {
        ensure!(
            permission() == Permission::Allowed,
            "Sem permissão para acessar notificações."
        );
        let all = Listener::Current()?
            .GetNotificationsAsync(NotificationKinds::Toast)?
            .get()?;
        let mut live = HashSet::new();
        let mut fresh = Vec::new();
        let now = chrono::Utc::now().timestamp_millis();
        for i in 0..all.Size()? {
            let Ok(n) = all.GetAt(i) else {
                continue;
            };
            let Some(key) = stamp(&n) else {
                continue;
            };
            live.insert(key);
            let age = now - (key.1 / 10000 - 11644473600000);
            if !blocked
                && (-1000..=20000).contains(&age)
                && self.prev.as_ref().is_some_and(|prev| !prev.contains(&key))
                && let Some(notice) = read(&n, options)
                && self.once(&notice)
            {
                fresh.push(notice);
            }
        }
        fresh.sort_by_key(|n| n.time);
        self.prev = Some(live.clone());
        Ok(Batch {
            fresh,
            live,
            available: true,
            blocked,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_notice_across_desktop_and_web() {
        let mut m = Monitor::default();
        let mut n = Notice::demo();
        assert!(m.once(&n));
        n.source = Source::Edge;
        assert!(!m.once(&n));
        n.sender = "Bia".into();
        assert!(m.once(&n));
    }
    #[test]
    #[ignore = "Only check the listener and baseline IDs, never read notification content"]
    fn live_baseline() {
        crate::speech::in_apartment(|| {
            let mut m = Monitor::default();
            let result = m.scan(&Options::default(), true)?;
            assert!(result.fresh.is_empty());
            Ok(())
        })
        .unwrap()
    }
}
