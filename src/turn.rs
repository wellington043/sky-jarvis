//! A turn belongs only to a microphone opened by this instance.
//! OCR can produce several passages. Wait for the whole queue and a quiet
//! interval, or use inactivity when no usable response reaches the reader.
use crate::settings::FollowUp;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    Reply,
    Idle,
}

#[derive(Debug)]
pub struct Turn {
    pub ticket: u64,
    pub pid: u32,
    policy: FollowUp,
    idle: Duration,
    changed: Instant,
    reply: Option<bool>,
    pending: usize,
}

impl Turn {
    pub fn start(ticket: u64, pid: u32, policy: FollowUp, idle_seconds: u32, now: Instant) -> Self {
        Self {
            ticket,
            pid,
            policy,
            idle: Duration::from_secs(idle_seconds.clamp(5, 90).into()),
            changed: now,
            reply: None,
            pending: 0,
        }
    }

    pub fn activity(&mut self, now: Instant) {
        self.changed = now;
        self.reply = None;
    }
    pub fn fragment(&mut self, text: &str, now: Instant) {
        self.pending += 1;
        self.changed = now;
        self.reply = Some(
            text.trim_end_matches(|c: char| {
                c.is_whitespace() || matches!(c, '”' | '"' | '’' | ')' | ']' | '*')
            })
            .ends_with(['?', '？']),
        );
    }
    pub fn finished(&mut self, ticket: u64, now: Instant) {
        if self.ticket == ticket && self.pending > 0 {
            self.pending -= 1;
            self.changed = now;
        }
    }
    pub fn due(&self, now: Instant) -> Option<Reason> {
        if self.policy == FollowUp::Always || self.pending > 0 {
            return None;
        }
        let elapsed = now.saturating_duration_since(self.changed);
        match self.reply {
            Some(question) if !question || self.policy == FollowUp::AfterReply => {
                (elapsed >= Duration::from_millis(2100)).then_some(Reason::Reply)
            }
            _ => (elapsed >= self.idle).then_some(Reason::Idle),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn turn(policy: FollowUp, t: Instant) -> Turn {
        Turn::start(5, 12, policy, 15, t)
    }
    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }
    #[test]
    fn never_closes_on_a_partial_reply_or_during_audio() {
        let t = Instant::now();
        let mut s = turn(FollowUp::AfterReply, t);
        s.fragment("Um trecho", t);
        s.fragment("Segundo trecho.", t);
        s.finished(5, t + secs(2));
        assert_eq!(s.due(t + secs(35)), None);
        s.finished(5, t + secs(36));
        assert_eq!(s.due(t + secs(38)), None);
        assert_eq!(s.due(t + secs(39)), Some(Reason::Reply));
        s.activity(t + secs(39));
        assert_eq!(s.due(t + secs(42)), None);
    }
    #[test]
    fn questions_wait_for_user_and_timeout_resets_after_new_speech() {
        let t = Instant::now();
        let mut s = turn(FollowUp::Questions, t);
        s.fragment("Quer continuar?”", t);
        s.finished(5, t + secs(1));
        assert_eq!(s.due(t + secs(5)), None);
        s.activity(t + secs(6));
        assert_eq!(s.due(t + secs(20)), None);
        assert_eq!(s.due(t + secs(21)), Some(Reason::Idle));
        s.fragment("Pronto.", t + secs(22));
        s.finished(2, t + secs(23));
        assert_eq!(s.due(t + secs(50)), None);
        s.finished(5, t + secs(51));
        assert_eq!(s.due(t + secs(54)), Some(Reason::Reply));
    }
    #[test]
    fn no_reading_uses_inactivity_and_always_opts_out() {
        let t = Instant::now();
        let s = turn(FollowUp::AfterReply, t);
        assert_eq!(s.due(t + secs(14)), None);
        assert_eq!(s.due(t + secs(15)), Some(Reason::Idle));
        let mut s = turn(FollowUp::Always, t);
        s.fragment("Final.", t);
        s.finished(5, t);
        assert_eq!(s.due(t + secs(500)), None);
    }
}
