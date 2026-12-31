use std::time::{Duration, Instant};

use crate::auth::Outcome;
use crate::password::Password;

/// The field hides when it is empty and untouched for this long, like hyprlock's fade_on_empty.
const IDLE_HIDE: Duration = Duration::from_millis(1000);
/// A failure message stays this long, unless a key clears it first.
const FAIL_SHOW: Duration = Duration::from_millis(4000);
pub const FADE: Duration = Duration::from_millis(180);
pub const DOT_POP: Duration = Duration::from_millis(140);
pub const SHAKE: Duration = Duration::from_millis(420);

#[derive(Clone, Debug, PartialEq)]
pub enum Key {
    Submit,
    Backspace,
    Clear,
    Text(String),
    /// Shift, arrows and so on. They still wake the field.
    Other,
}

pub enum Action {
    None,
    Redraw,
    /// Check this password. The field shows a busy state until `finish` runs.
    Check(Password),
}

pub struct Field {
    pub password: Password,
    checking: Option<Instant>,
    /// Dot count of the password under check. The password itself has moved to the auth thread.
    checked_dots: usize,
    fail: Option<(Instant, String)>,
    attempts: u32,
    pub caps: bool,
    last_key: Option<Instant>,
    dot_at: Option<Instant>,
    shown: Fade,
}

/// What the field looks like at one moment. The renderer draws only from this.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub alpha: f32,
    pub dots: usize,
    /// Size of the newest dot, from 0 to 1, while it pops in.
    pub newest: f32,
    /// Seconds since the check started, while PAM runs.
    pub checking: Option<f32>,
    /// From 0 to 1 while the field shakes after a failure.
    pub shake: Option<f32>,
    pub failed: bool,
    pub caps: bool,
    pub message: Option<String>,
}

impl Field {
    pub fn new(now: Instant) -> Field {
        Field {
            password: Password::new(),
            checking: None,
            checked_dots: 0,
            fail: None,
            attempts: 0,
            caps: false,
            last_key: None,
            dot_at: None,
            shown: Fade::new(false, now),
        }
    }

    pub fn key(&mut self, key: Key, now: Instant) -> Action {
        if self.checking.is_some() {
            return Action::None;
        }
        self.last_key = Some(now);
        if !matches!(key, Key::Other) {
            self.fail = None;
        }
        match key {
            Key::Submit if !self.password.is_empty() => {
                self.checking = Some(now);
                self.checked_dots = self.password.chars();
                self.update(now);
                return Action::Check(self.password.take());
            }
            Key::Backspace => {
                self.password.pop();
            }
            Key::Clear => self.password.clear(),
            Key::Text(t) => {
                if self.password.push(&t) {
                    self.dot_at = Some(now);
                }
            }
            Key::Submit | Key::Other => {}
        }
        self.update(now);
        Action::Redraw
    }

    pub fn ask_again(&mut self) {
        self.checking = None;
    }

    pub fn finish(&mut self, outcome: Outcome, now: Instant) {
        self.checking = None;
        if outcome.ok {
            return;
        }
        self.attempts += 1;
        let text = match outcome.message {
            Some(m) => m,
            None if self.attempts > 1 => format!("Wrong password ({})", self.attempts),
            None => "Wrong password".to_string(),
        };
        self.fail = Some((now, text));
        self.last_key = Some(now);
        self.update(now);
    }

    /// Applies timeouts. Returns true when the field should start a new animation.
    pub fn update(&mut self, now: Instant) -> bool {
        if self.fail.as_ref().is_some_and(|(at, _)| now.duration_since(*at) >= FAIL_SHOW) {
            self.fail = None;
        }
        let recent = self.last_key.is_some_and(|t| now.duration_since(t) < IDLE_HIDE);
        let want = !self.password.is_empty() || self.checking.is_some() || self.fail.is_some() || recent;
        self.shown.set(want, now)
    }

    /// True while something moves, so the next frame must be drawn.
    pub fn animating(&self, now: Instant) -> bool {
        let within = |t: Option<Instant>, d: Duration| t.is_some_and(|t| now.duration_since(t) < d);
        self.shown.moving(now)
            || self.checking.is_some()
            || within(self.dot_at, DOT_POP)
            || within(self.fail.as_ref().map(|f| f.0), SHAKE)
    }

    pub fn view(&self, now: Instant) -> View {
        let progress = |t: Instant, d: Duration| (now.duration_since(t).as_secs_f32() / d.as_secs_f32()).min(1.0);
        View {
            alpha: self.shown.value(now),
            dots: if self.checking.is_some() { self.checked_dots } else { self.password.chars() },
            newest: self.dot_at.map_or(1.0, |t| progress(t, DOT_POP)),
            checking: self.checking.map(|t| now.duration_since(t).as_secs_f32()),
            shake: self.fail.as_ref().map(|(t, _)| progress(*t, SHAKE)).filter(|p| *p < 1.0),
            failed: self.fail.is_some(),
            caps: self.caps,
            message: self.fail.as_ref().map(|(_, m)| m.clone()),
        }
    }
}

/// A value that eases between 0 and 1 and can turn around halfway.
struct Fade {
    from: f32,
    to: f32,
    since: Instant,
}

impl Fade {
    fn new(on: bool, now: Instant) -> Fade {
        let v = if on { 1.0 } else { 0.0 };
        Fade { from: v, to: v, since: now }
    }

    fn set(&mut self, on: bool, now: Instant) -> bool {
        let to = if on { 1.0 } else { 0.0 };
        if self.to == to {
            return false;
        }
        self.from = self.value(now);
        self.to = to;
        self.since = now;
        true
    }

    fn value(&self, now: Instant) -> f32 {
        let t = (now.duration_since(self.since).as_secs_f32() / FADE.as_secs_f32()).min(1.0);
        let eased = 1.0 - (1.0 - t).powi(3);
        self.from + (self.to - self.from) * eased
    }

    fn moving(&self, now: Instant) -> bool {
        now.duration_since(self.since) < FADE && self.from != self.to
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(t: Instant, n: u64) -> Instant {
        t + Duration::from_millis(n)
    }

    #[test]
    fn hidden_until_a_key_then_hides_when_idle() {
        let t = Instant::now();
        let mut f = Field::new(t);
        assert_eq!(f.view(t).alpha, 0.0);
        f.key(Key::Other, t);
        assert_eq!(f.view(ms(t, 500)).alpha, 1.0);
        assert!(f.update(ms(t, 1100)));
        assert_eq!(f.view(ms(t, 1400)).alpha, 0.0);
    }

    #[test]
    fn stays_visible_while_it_has_text() {
        let t = Instant::now();
        let mut f = Field::new(t);
        f.key(Key::Text("ab".into()), t);
        assert!(!f.update(ms(t, 5000)));
        assert_eq!(f.view(ms(t, 5000)).dots, 2);
    }

    #[test]
    fn submit_hands_over_the_password_and_blocks_keys() {
        let t = Instant::now();
        let mut f = Field::new(t);
        f.key(Key::Text("pw".into()), t);
        let Action::Check(p) = f.key(Key::Submit, t) else { panic!("expected a check") };
        assert_eq!(p.as_str(), "pw");
        assert!(f.password.is_empty());
        assert!(matches!(f.key(Key::Text("x".into()), t), Action::None));
        assert!(f.view(t).checking.is_some());
        assert_eq!(f.view(t).dots, 2);
    }

    #[test]
    fn empty_submit_does_nothing() {
        let t = Instant::now();
        let mut f = Field::new(t);
        assert!(matches!(f.key(Key::Submit, t), Action::Redraw));
        assert!(f.view(t).checking.is_none());
    }

    #[test]
    fn failure_counts_shakes_and_clears_on_typing() {
        let t = Instant::now();
        let mut f = Field::new(t);
        for _ in 0..2 {
            f.key(Key::Text("x".into()), t);
            f.key(Key::Submit, t);
            f.finish(Outcome { ok: false, message: None }, t);
        }
        let v = f.view(ms(t, 100));
        assert_eq!(v.message.as_deref(), Some("Wrong password (2)"));
        assert!(v.shake.is_some() && v.failed);
        assert!(f.view(ms(t, 500)).shake.is_none());
        f.key(Key::Text("y".into()), ms(t, 600));
        assert!(f.view(ms(t, 600)).message.is_none());
    }

    #[test]
    fn pam_message_wins_and_expires() {
        let t = Instant::now();
        let mut f = Field::new(t);
        f.key(Key::Text("x".into()), t);
        f.key(Key::Submit, t);
        f.finish(Outcome { ok: false, message: Some("Account locked".into()) }, t);
        assert_eq!(f.view(t).message.as_deref(), Some("Account locked"));
        f.update(ms(t, 4100));
        assert!(f.view(ms(t, 4100)).message.is_none());
    }

    #[test]
    fn backspace_and_clear() {
        let t = Instant::now();
        let mut f = Field::new(t);
        f.key(Key::Text("abc".into()), t);
        f.key(Key::Backspace, t);
        assert_eq!(f.password.as_str(), "ab");
        f.key(Key::Clear, t);
        assert!(f.password.is_empty());
    }
}
