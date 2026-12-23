// (1.8.7) Settings › Show on the taskbar (taskbarStrip, off by default): what the Nova strip on
// the taskbar says, decided here; the drawing is nova-render/src/taskbar.rs and the place
// nova-sys/src/taskbar.rs.
//
// When it shows: while the island is closed — the pill at rest or the thin line over a
// browser's tabs, the closed island also shows on the taskbar. Opened (hover, pinned, a card
// or scene up, being dragged) the strip hides until it closes again; it also follows the
// island's own visibility (Core::shown): hidden by the user, or a full-screen app in front
// while Hide in full screen is on, hides the strip too — with that switch off the strip, like
// the island, stays over full screen. No free taskbar slot (auto-hide, side taskbar, icons
// covering it) hides it as well. Turning the switch off closes the strip at once
// (set_enabled, from features_changed); on, it appears on the next system line (~500 ms, plus
// the slot search's first pass). Nothing is created while it's off: the slot thread spawns on
// the first line after it's turned on, the strip window on its first show.
//
// What shows, first that applies:
//   1. an Agpeya hour has just come (its first 30 s)   "صلاة السادسة"
//   2. media playing (unless an hour is 3 min away or less)   the bars or ▶, the title, the time reached
//   3. the next hour within 4 h, in turns with 4 every 15 s (its last 3 min: the hour only)                        "السادسة بعد 25 د" over its filling background
//   4. otherwise                                  CPU and RAM
// Called with each nova-sys line (every 500 ms): nothing else wakes for it.
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{atomic::Ordering, Arc, Mutex},
    time::Instant,
};

use nova_render::{
    clock::{self, Now},
    taskbar::{self as strip, Content, Look, Mood, Place},
};
use serde_json::Value;

use crate::App;

const CAME_S: i32 = 30;
const HOUR_FIRST_S: i32 = 3 * 60;
const HOUR_SOON_S: i32 = 4 * 3600;
const TURN_S: u64 = 15;

struct State {
    slot: Arc<Mutex<Option<nova_sys::taskbar::Slot>>>,
    cpu: (u64, u64),
    perf: (u32, u32),
    perf_at: Instant,
    /// the media's position as last reported, and when (its time goes on from there while it plays)
    pos: (String, f64, Instant),
    shown: bool,
    /// today's coffee: until when it shows (the day's first use of the PC, 10 min)
    coffee_until: Option<Instant>,
}

thread_local! {
    static ST: RefCell<Option<State>> = const { RefCell::new(None) };
    static TEST_T0: std::cell::OnceCell<Instant> = const { std::cell::OnceCell::new() };
}

fn clock_text(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// "السادسة بعد 2:30" above an hour, "السادسة بعد 45 د" from an hour down, "بعد ثوانٍ" its last minute.
fn hour_text(name: &str, left_s: i32) -> String {
    let mins = (left_s + 59) / 60;
    if left_s < 60 {
        format!("{name} بعد ثوانٍ")
    } else if mins <= 60 {
        format!("{name} بعد {mins} د")
    } else {
        format!("{name} بعد {}:{:02}", mins / 60, mins % 60)
    }
}

/// Every 15 s the hour's turn, then performance's (by the clock, so it doesn't drift).
fn turn_is_hour() -> bool {
    let s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    (s / TURN_S) % 2 == 0
}

/// The next Agpeya hour, and one that has just come: (name, seconds to it), (name of the one now).
fn hour_now(cache: &Value) -> (Option<(String, i32)>, Option<String>) {
    hour_at(cache, &Now::get())
}

fn hour_at(cache: &Value, now: &Now) -> (Option<(String, i32)>, Option<String>) {
    let now = *now;
    let secs = (now.h * 3600 + now.mi * 60 + now.s) as i32;
    // Midnight's min is 1440 (the day's end); it has just come at 00:00, so compare mod a day
    let came = clock::cache_day(cache, &now).and_then(|day| {
        clock::hours_of(day)
            .into_iter()
            .find(|p| (0..CAME_S).contains(&(secs - (p.min % 1440) * 60)))
            .map(|p| p.name)
    });
    let next = clock::schedule(cache, &now).and_then(|s| {
        let p = s.list.get(s.next)?;
        let at = p.min * 60 + if s.tomorrow { 86_400 } else { 0 };
        Some((p.name.clone(), at - secs))
    });
    (next, came)
}

/// The eyes' mood: asleep from midnight to 5, a coffee for the day's first 10 minutes at the PC
/// (once a day, kept across restarts in taskbar-coffee.txt), awake otherwise.
fn mood_now(s: &mut State, line: &Value) -> Mood {
    if let Some(m) = crate::arg("--test-taskbar-mood") {
        return match m.as_str() {
            "sleep" => Mood::Sleep,
            "coffee" => Mood::Coffee,
            _ => Mood::Normal,
        };
    }
    let now = Now::get();
    if now.h < 5 {
        return Mood::Sleep;
    }
    if let Some(until) = s.coffee_until {
        if Instant::now() < until {
            return Mood::Coffee;
        }
    }
    // someone at the PC, and no coffee yet today
    let at_pc = line["idle"].as_f64().is_some_and(|i| i < 60.0);
    if at_pc && s.coffee_until.is_none() {
        let file = crate::data_dir().join("taskbar-coffee.txt");
        let today = now.date_key();
        if std::fs::read_to_string(&file)
            .ok()
            .as_deref()
            .map(str::trim)
            != Some(today.as_str())
        {
            let _ = std::fs::write(&file, &today);
            s.coffee_until = Some(Instant::now() + std::time::Duration::from_secs(10 * 60));
            return Mood::Coffee;
        }
        // had it today already: not asked again until Nova starts again
        s.coffee_until = Some(Instant::now());
    }
    Mood::Normal
}

/// Settings › Show on the taskbar was just switched (main.rs features_changed): off closes
/// the strip now, not on the next system line; on wakes the slot search (once it exists) and
/// the strip itself shows on the next line if the island is closed. Creates nothing either way.
pub fn set_enabled(on: bool) {
    nova_sys::taskbar::WANTED.store(on, Ordering::Relaxed);
    if !on {
        ST.with(|st| {
            let mut st = st.borrow_mut();
            if st.as_ref().is_some_and(|s| s.shown) {
                strip::close();
                if let Some(s) = st.as_mut() {
                    s.shown = false;
                }
            }
        });
    }
}

pub fn on_line(app: &Rc<RefCell<App>>, line: &Value) {
    let (on, may_show, still, theme, hours_cache) = {
        let a = app.borrow();
        let f = &a.core.features;
        (
            f.bool("taskbarStrip") && nova_services::licence::allowed("taskbar"),
            // closed (pill or thin line) and the island itself showing: user-hidden and
            // full-screen-with-Hide-in-full-screen hide the strip with the island. The
            // full-screen state is core's (set from this same line in drain_sys), so the
            // strip and the island never disagree about it.
            a.core.is_closed() && a.core.shown(),
            f.bool("noAnimations"),
            f.get()["theme"].as_str().unwrap_or("").to_string(),
            a.prayer.snapshot(),
        )
    };
    nova_sys::taskbar::WANTED.store(on, Ordering::Relaxed);
    ST.with(|st| {
        let mut st = st.borrow_mut();
        if !on {
            if st.as_ref().is_some_and(|s| s.shown) {
                strip::close();
                if let Some(s) = st.as_mut() {
                    s.shown = false;
                }
            }
            return;
        }
        let s = st.get_or_insert_with(|| State { slot: nova_sys::taskbar::spawn(), cpu: nova_sys::sysinfo::cpu_times(), perf: (0, 0), perf_at: Instant::now() - std::time::Duration::from_secs(10), pos: (String::new(), 0.0, Instant::now()), shown: false, coffee_until: None });
        let slot = *s.slot.lock().unwrap();
        // the island opened (or hid), or there's no taskbar to sit on: hide, keeping the
        // window and the slot search so it is back the moment the island closes again
        let Some(slot) = slot.filter(|_| may_show) else {
            if s.shown {
                strip::hide();
                s.shown = false;
            }
            return;
        };
        if s.perf_at.elapsed().as_secs_f32() >= 2.0 {
            let (idle, total) = nova_sys::sysinfo::cpu_times();
            let (di, dt) = (idle.saturating_sub(s.cpu.0), total.saturating_sub(s.cpu.1));
            let cpu = if dt > 0 { (100 - (di * 100 / dt).min(100)) as u32 } else { s.perf.0 };
            let (tot, free) = nova_sys::sysinfo::memory();
            let ram = if tot > 0.0 { ((1.0 - free / tot) * 100.0).round() as u32 } else { 0 };
            s.cpu = (idle, total);
            s.perf = (cpu, ram);
            s.perf_at = Instant::now();
        }
        let (mut next, mut came) = hour_now(&hours_cache);
        // tests: --test-taskbar-hour S (an hour S seconds away; negative: it came -S s ago),
        // --test-taskbar-media "title" (a song playing)
        if let Some(t) = crate::arg("--test-taskbar-hour").and_then(|v| v.parse::<i32>().ok()) {
            let started = TEST_T0.with(|t0| *t0.get_or_init(Instant::now));
            let left = t - started.elapsed().as_secs() as i32;
            next = Some(("السادسة".into(), left));
            came = (-CAME_S < left && left <= 0).then(|| "السادسة".into());
        }
        let test_media = crate::arg("--test-taskbar-media");
        let playing = test_media.is_some() || (line["has"] == true && line["playing"] == true);
        let title = test_media.clone().unwrap_or_else(|| line["title"].as_str().unwrap_or("").trim().to_string());
        let pos = line["pos"].as_f64().unwrap_or(0.0);
        if title != s.pos.0 || (pos - s.pos.1).abs() > 0.01 {
            s.pos = (title.clone(), pos, Instant::now());
        }
        let content = if let Some(name) = came {
            Content::HourNow { text: format!("صلاة {name}") }
        } else if playing && !title.is_empty() && !next.as_ref().is_some_and(|(_, left)| *left <= HOUR_FIRST_S) {
            let app_name = line["app"].as_str().unwrap_or("").to_lowercase();
            let video = ["chrome", "msedge", "firefox", "brave", "opera", "vivaldi", "vlc", "mpc", "potplayer", "movies", "video"].iter().any(|b| app_name.contains(b));
            let at = s.pos.1 + s.pos.2.elapsed().as_secs_f64();
            Content::Media { title, time: clock_text(at), video, playing }
        // the next hour within 4 h takes turns with performance every 15 s; its last 3 min it stays
        } else if let Some((name, left)) = next.filter(|(_, left)| (0..=HOUR_SOON_S).contains(left) && (*left <= HOUR_FIRST_S || turn_is_hour())) {
            let text = hour_text(&name, left);
            Content::Hour { text, fill: 1.0 - left as f32 / HOUR_SOON_S as f32 }
        } else {
            Content::Perf { cpu: s.perf.0, ram: s.perf.1 }
        };
        let accent = if theme == "madar" { (147.0 / 255.0, 228.0 / 255.0, 200.0 / 255.0) } else { (140.0 / 255.0, 200.0 / 255.0, 1.0) };
        let place = Place { x_min: slot.x_min, x_max: slot.x_max, at_end: slot.at_end, top: slot.taskbar.top, bottom: slot.taskbar.bottom, dpi: slot.dpi };
        let mood = mood_now(s, line);
        strip::show(&place, &content, &Look { light: slot.light, accent, still }, mood);
        // --test-taskbar-card: a verse card over the strip once it's up
        if !s.shown {
            if crate::arg("--test-taskbar-card").is_some() {
                let c = serde_json::json!({ "name": "آية من المزامير", "text": "مزمور لداود. الرب راعي فلا يعوزني شيء", "ref": "مزمور 23 : 1", "ms": 60000 });
                s.shown = true;
                card(&c);
            }
        }
        s.shown = true;
    });
}

/// A verse card from the page (views/card.js diverts it here while the strip is on and the
/// island closed): over the strip. No strip showing (no taskbar slot just then) drops it —
/// the page has already given it up — so say so in the log.
pub fn card(v: &Value) {
    let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let c = strip::Card {
        kind: s("name"),
        text: s("text"),
        reference: s("ref"),
        ms: v["ms"].as_u64().unwrap_or(10_000).clamp(2_000, 120_000) as u32,
    };
    if c.text.is_empty() {
        return;
    }
    if !strip::card(&c) {
        nova_core::log::info("taskbar strip: verse card dropped, no strip showing");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn at(h: u32, mi: u32, s: u32) -> Now {
        // Friday 14 Nov 2026, Cairo (UTC+2)
        Now {
            y: 2026,
            mo: 11,
            d: 14,
            wd: 6,
            h,
            mi,
            s,
            utc_ms: 0,
            offset_ms: 2 * 3_600_000,
        }
    }

    #[test]
    fn the_agpeya_hours_on_the_strip() {
        let times = json!({ "prime": "06:00", "terce": "09:00", "sext": "12:00", "none": "15:00", "vespers": "18:00", "compline": "21:00", "midnight": "00:00" });
        let c = json!({ "today": { "date": "2026-11-14", "times": times.clone() }, "tomorrow": { "date": "2026-11-15", "times": times } });
        // past midnight: Prime 5 h 7 min away (too far for the strip)
        assert_eq!(
            hour_at(&c, &at(0, 53, 0)).0,
            Some(("باكر".into(), (6 * 60 - 53) * 60))
        );
        // 1 h 55 min before Terce
        let (next, came) = hour_at(&c, &at(7, 5, 0));
        assert_eq!((next.map(|n| n.0), came), (Some("الثالثة".into()), None));
        // Midnight's first 30 s, and Prime's
        assert_eq!(hour_at(&c, &at(0, 0, 10)).1, Some("نصف الليل".into()));
        assert_eq!(hour_at(&c, &at(0, 0, 31)).1, None);
        assert_eq!(hour_at(&c, &at(6, 0, 10)).1, Some("باكر".into()));
        // the time left: hours and minutes above an hour, minutes from an hour down
        assert_eq!(hour_text("السادسة", 150 * 60), "السادسة بعد 2:30");
        assert_eq!(hour_text("السادسة", 61 * 60), "السادسة بعد 1:01");
        assert_eq!(hour_text("السادسة", 60 * 60), "السادسة بعد 60 د");
        assert_eq!(hour_text("السادسة", 45 * 60 - 10), "السادسة بعد 45 د");
        assert_eq!(hour_text("السادسة", 30), "السادسة بعد ثوانٍ");
        // after Compline: Midnight tonight, then Prime past it
        let (next, _) = hour_at(&c, &at(22, 0, 0));
        assert_eq!(next, Some(("نصف الليل".into(), 2 * 3600)));
        let (next, _) = hour_at(&c, &at(23, 59, 0));
        assert_eq!(next.map(|n| n.0), Some("نصف الليل".into()));
    }
}
