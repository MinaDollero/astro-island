//! The one place that decides "are notifications allowed right now".
//!
//! Every notification source asks here — local app notifications (main.rs
//! drain_bus) and Phone Link (phonelink.rs) — so Do not disturb and Gaming
//! can never contradict each other through a second switch somewhere else.
//!
//! Allowed = not (Do not disturb) and not (a game is in front while Gaming
//! mode is on). Gaming silence is its own flag, set by gaming.rs from the
//! active-game state; it never writes the Do-not-disturb feature, so when
//! the game ends the previous state comes back exactly as it was.
//!
//! Duplicates: the same app + title + text inside DEDUPE_WINDOW is shown
//! once. A silenced or duplicate notification is dropped at the gate: not
//! shown, not counted, not queued for later.
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};

/// Same app+title+text inside this window is one notification, shown once.
pub const DEDUPE_WINDOW: Duration = Duration::from_secs(10);

static DO_NOT_DISTURB: AtomicBool = AtomicBool::new(false);
static GAMING_SILENCE: AtomicBool = AtomicBool::new(false);
static RECENT: Mutex<VecDeque<(String, Instant)>> = Mutex::new(VecDeque::new());

pub fn set_do_not_disturb(on: bool) {
    DO_NOT_DISTURB.store(on, Ordering::Relaxed);
}

/// Set by gaming.rs while a game is in front (Gaming mode on). Independent
/// of Do not disturb: clearing it restores whatever DND already said.
pub fn set_gaming_silence(on: bool) {
    GAMING_SILENCE.store(on, Ordering::Relaxed);
}

pub fn notifications_allowed() -> bool {
    !DO_NOT_DISTURB.load(Ordering::Relaxed) && !GAMING_SILENCE.load(Ordering::Relaxed)
}

/// The gate every source asks, with dedupe: true = show it (and remember
/// it for the window), false = drop it entirely.
pub fn should_show(app: &str, title: &str, text: &str) -> bool {
    should_show_at(app, title, text, Instant::now())
}

fn should_show_at(app: &str, title: &str, text: &str, now: Instant) -> bool {
    if !notifications_allowed() {
        return false;
    }
    let key = format!("{app}\u{1}{title}\u{1}{text}");
    let mut recent = RECENT.lock().unwrap();
    recent.retain(|(_, t)| now.duration_since(*t) < DEDUPE_WINDOW);
    if recent.iter().any(|(k, _)| *k == key) {
        return false;
    }
    recent.push_back((key, now));
    while recent.len() > 64 {
        recent.pop_front();
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    // The statics are process-wide; run the stateful checks in one test so
    // parallel tests can't flip each other's switches.
    #[test]
    fn gate_dedupe_and_gaming_restore() {
        set_do_not_disturb(false);
        set_gaming_silence(false);
        RECENT.lock().unwrap().clear();
        let t0 = Instant::now();
        assert!(should_show_at("WhatsApp", "Mina", "hi", t0));
        // same app+title+text inside 10 s: shown once
        assert!(!should_show_at(
            "WhatsApp",
            "Mina",
            "hi",
            t0 + Duration::from_secs(9)
        ));
        // different text is a different notification
        assert!(should_show_at(
            "WhatsApp",
            "Mina",
            "hello",
            t0 + Duration::from_secs(1)
        ));
        // after the window it may show again
        assert!(should_show_at(
            "WhatsApp",
            "Mina",
            "hi",
            t0 + Duration::from_secs(11)
        ));

        // Do not disturb: dropped, and not remembered as shown
        set_do_not_disturb(true);
        assert!(!notifications_allowed());
        assert!(!should_show_at("Mail", "x", "y", t0));
        set_do_not_disturb(false);
        assert!(should_show_at(
            "Mail",
            "x",
            "y",
            t0 + Duration::from_secs(1)
        ));

        // Gaming silences regardless of DND, and ending gaming restores
        // exactly the previous state (DND off here, then DND on).
        set_gaming_silence(true);
        assert!(!notifications_allowed());
        assert!(!should_show_at("Mail", "a", "b", t0));
        set_gaming_silence(false);
        assert!(notifications_allowed(), "gaming end must not leave DND on");
        set_do_not_disturb(true);
        set_gaming_silence(true);
        set_gaming_silence(false);
        assert!(
            !notifications_allowed(),
            "gaming end must not clear a real DND"
        );
        set_do_not_disturb(false);
    }
}
