//! Settings › Gaming: while a game is in front, a top-centre click-through stats
//! strip (nova-render/src/gaming.rs draws it; this decides when and what).
//!
//! Detection, honestly: the foreground exe is one of the user's Additional games,
//! or it covers its whole monitor in true full screen (win::is_fullscreen — not a
//! maximized window) and isn't a browser/player/photo app. A windowed game that
//! isn't in the list won't be detected; adding its .exe is the fix, and the page
//! says so. No Makkah/prayer row here, by the user's explicit call.
//!
//! FPS is a dash, always: the only honest source is an ETW present-events session
//! (what PresentMon reads), which needs administrator rights this app doesn't
//! have. No fake number, nothing inferred from a timer. CPU and GPU temperature
//! come from one probe of Libre Hardware Monitor's WMI namespace only
//! (gaming_stats.rs), under the one temperature switch; whichever LHM does not
//! report shows a dash, never a guess, and the Settings page says why. Latency
//! is the TCP connect time to Cloudflare 1.1.1.1:443 (netspeed::ping_now, the
//! same ping the island already shows).
//!
//! Evaluated on each nova-sys line (~500 ms) on the window thread, like the
//! taskbar strip; the strip's own refresh honours Low overhead (2 s vs 1 s).
//! The LHM read runs on a worker every 5 s and is cached.
use std::{
    cell::RefCell,
    rc::Rc,
    sync::atomic::{AtomicBool, AtomicI64, Ordering},
    time::{Duration, Instant},
};

use nova_render::gaming::{self as strip, Item, Look};
use nova_sys::gaming_stats::Lhm;
use serde_json::{json, Value};

use crate::App;

const GAMES_FILE: &str = "gaming-games.json";

/// Quiet play is live right now (a game in front, Gaming mode + Quiet play on):
/// main.rs drops app-notification toasts while this holds, and the island page
/// is told ("gaming-quiet") so cards stay down too.
pub static QUIET: AtomicBool = AtomicBool::new(false);
/// A game is in front right now (for the Settings page's live strip).
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Ctrl+Alt+G hid the strip for this game session; it comes back next game.
static HIDDEN: AtomicBool = AtomicBool::new(false);
/// Last CPU / GPU temperature ×10, or a negative Lhm state: -1 not installed, -2 offline.
static CPU_TEMP: AtomicI64 = AtomicI64::new(-2);
static GPU_TEMP: AtomicI64 = AtomicI64::new(-2);

/// Full-screen apps that are not games (a video/photo fills the screen too).
const NOT_GAMES: &[&str] = &[
    "chrome",
    "msedge",
    "firefox",
    "brave",
    "opera",
    "vivaldi",
    "arc",
    "vlc",
    "mpc-hc",
    "mpc-hc64",
    "potplayer",
    "potplayermini64",
    "mpv",
    "photos",
    "microsoft.photos",
    "explorer",
    "astro-island",
    "nova-island",
    "powerpnt",
    "acrobat",
    "acrord32",
];

/// Pure detection rule, unit-tested: in the user's list, or true full screen and
/// not a known non-game.
pub fn is_game(exe: &str, fullscreen: bool, additional: &[String]) -> bool {
    let e = exe.trim().to_ascii_lowercase();
    let e = e.strip_suffix(".exe").unwrap_or(&e);
    if e.is_empty() {
        return false;
    }
    if additional.iter().any(|g| g == e) {
        return true;
    }
    fullscreen && !NOT_GAMES.contains(&e)
}

/// The user's Additional games: exe names without ".exe", lowercased, in
/// gaming-games.json (features can't hold a list).
pub fn games(app: &Rc<RefCell<App>>) -> Vec<String> {
    app.borrow()
        .core
        .store
        .load(GAMES_FILE)
        .and_then(|v| {
            v.as_array().map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
        })
        .unwrap_or_default()
}

/// Choosing an .exe toggles it: in the list removes it, otherwise adds it.
/// Returns the new list. Pure list step, unit-tested.
pub fn toggle_game(mut list: Vec<String>, exe: &str) -> Vec<String> {
    let e = exe.trim().to_ascii_lowercase();
    let e = e.strip_suffix(".exe").unwrap_or(&e).to_string();
    if e.is_empty() {
        return list;
    }
    if let Some(i) = list.iter().position(|g| *g == e) {
        list.remove(i);
    } else {
        list.push(e);
        list.sort();
    }
    list
}

pub fn save_games(app: &Rc<RefCell<App>>, list: &[String]) {
    let _ = app.borrow().core.store.save(GAMES_FILE, &json!(list));
}

struct State {
    cpu: (u64, u64),
    cpu_pct: u32,
    ram_pct: u32,
    gpu: Option<u32>,
    stats_at: Instant,
    temp_at: Instant,
    ping_at: Instant,
    was_active: bool,
    shown: bool,
}

thread_local! {
    static ST: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn temp_state(slot: &AtomicI64) -> Lhm {
    match slot.load(Ordering::Relaxed) {
        -1 => Lhm::NotInstalled,
        -2 => Lhm::Offline,
        v => Lhm::Value(v as f32 / 10.0),
    }
}

fn temp_code(t: Lhm) -> i64 {
    match t {
        Lhm::NotInstalled => -1,
        Lhm::Offline => -2,
        Lhm::Value(t) => (t * 10.0).round() as i64,
    }
}

/// Kick the LHM read on a worker (WMI can take a moment); one probe fills both
/// CPU_TEMP and GPU_TEMP.
fn refresh_temp() {
    std::thread::spawn(|| {
        let temps = nova_sys::gaming_stats::lhm_temps();
        CPU_TEMP.store(temp_code(temps.cpu), Ordering::Relaxed);
        GPU_TEMP.store(temp_code(temps.gpu), Ordering::Relaxed);
    });
}

/// The stats snapshot the Settings page polls while it's open, and the strip
/// shows. FPS is null (dash): no ETW session without administrator rights.
pub fn snapshot(app: &Rc<RefCell<App>>) -> Value {
    let f = app.borrow().core.features.get();
    if f["gamingCpuTemp"] == true {
        static LAST: AtomicI64 = AtomicI64::new(0);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        if now - LAST.load(Ordering::Relaxed) >= 5 {
            LAST.store(now, Ordering::Relaxed);
            refresh_temp();
        }
    }
    let temp_json = |slot: &AtomicI64| match temp_state(slot) {
        Lhm::Value(t) => (json!(t.round()), "ok"),
        Lhm::NotInstalled => (Value::Null, "not-installed"),
        Lhm::Offline => (Value::Null, "offline"),
    };
    let (temp_v, temp_state) = temp_json(&CPU_TEMP);
    let (gpu_temp_v, gpu_temp_state) = temp_json(&GPU_TEMP);
    let ping = nova_services::netspeed::PING_MS.load(Ordering::Relaxed);
    ST.with(|st| {
        let st = st.borrow();
        let (cpu, ram, gpu) = st
            .as_ref()
            .map(|s| (s.cpu_pct, s.ram_pct, s.gpu))
            .unwrap_or((0, 0, None));
        json!({
            "active": ACTIVE.load(Ordering::Relaxed),
            "fps": Value::Null,
            "cpu": cpu,
            "gpu": gpu,
            "ram": ram,
            "latency": if ping < 0 { Value::Null } else { json!(ping) },
            "latencyHost": "1.1.1.1",
            "temp": temp_v,
            "tempState": temp_state,
            "gpuTemp": gpu_temp_v,
            "gpuTempState": gpu_temp_state,
            "tempOn": f["gamingCpuTemp"] == true,
            "games": games(app),
        })
    })
}

fn items(size: &str, s: &State, temp_on: bool) -> Vec<Item> {
    let pct = |v: Option<u32>| v.map(|n| format!("{n}%")).unwrap_or_else(|| "–".into());
    let ping = nova_services::netspeed::PING_MS.load(Ordering::Relaxed);
    let mut out = vec![
        Item {
            label: "FPS".into(),
            value: "–".into(),
        },
        Item {
            label: "CPU".into(),
            value: pct(Some(s.cpu_pct)),
        },
        Item {
            label: "GPU".into(),
            value: pct(s.gpu),
        },
    ];
    if size != "slim" {
        out.push(Item {
            label: "RAM".into(),
            value: pct(Some(s.ram_pct)),
        });
        out.push(Item {
            label: "Ping".into(),
            value: if ping < 0 {
                "–".into()
            } else {
                format!("{ping} ms")
            },
        });
        // CPU and GPU temperature: balanced and wide only, and only while the
        // temperature row is on; either one LHM does not report (not installed /
        // not running / no such sensor) is a dash, never a guess - the Settings
        // page carries the reason
        if temp_on {
            for (label, slot) in [("CPU °C", &CPU_TEMP), ("GPU °C", &GPU_TEMP)] {
                out.push(Item {
                    label: label.into(),
                    value: match temp_state(slot) {
                        Lhm::Value(t) => format!("{}°", t.round() as i64),
                        _ => "–".into(),
                    },
                });
            }
        }
    }
    out
}

/// Ctrl+Alt+G: hide the strip for this game, or bring it back.
pub fn toggle_hidden() {
    HIDDEN.store(!HIDDEN.load(Ordering::Relaxed), Ordering::Relaxed);
    if HIDDEN.load(Ordering::Relaxed) {
        strip::hide();
    }
}

/// Called with each nova-sys line (~500 ms), like taskbar::on_line.
pub fn on_line(app: &Rc<RefCell<App>>) {
    let f = app.borrow().core.features.get();
    // gated by the licence map: the saved switch stays, the strip simply never starts
    let mode = f["gamingMode"] == true && nova_services::licence::allowed("gaming");
    let (exe, _) = nova_sys::win::foreground_info();
    let active = mode && is_game(&exe, nova_sys::win::is_fullscreen(), &games(app));
    ACTIVE.store(active, Ordering::Relaxed);
    // gaming silences every notification (local + phone) through the one
    // gate, regardless of Do not disturb; ending the game clears only this
    // flag, so the previous DND state comes back exactly (notify_gate.rs)
    crate::notify_gate::set_gaming_silence(active);
    let quiet = active && f["gamingQuietPlay"] == true;
    if QUIET.swap(quiet, Ordering::Relaxed) != quiet {
        (app.borrow().core.send)("gaming-quiet", json!(quiet));
    }
    ST.with(|st| {
        let mut st = st.borrow_mut();
        let s = st.get_or_insert_with(|| State {
            cpu: nova_sys::sysinfo::cpu_times(),
            cpu_pct: 0,
            ram_pct: 0,
            gpu: None,
            stats_at: Instant::now() - Duration::from_secs(10),
            temp_at: Instant::now() - Duration::from_secs(10),
            ping_at: Instant::now() - Duration::from_secs(30),
            was_active: false,
            shown: false,
        });
        if active && !s.was_active {
            HIDDEN.store(false, Ordering::Relaxed); // a new game: the strip is back
        }
        s.was_active = active;
        // stats keep moving while the Settings page might be open too, but only
        // at the strip's pace, and only when Gaming mode is on at all
        let pace = if f["gamingLowOverhead"] == true {
            2000
        } else {
            1000
        };
        if mode && s.stats_at.elapsed().as_millis() >= pace {
            let (idle, total) = nova_sys::sysinfo::cpu_times();
            let (di, dt) = (idle.saturating_sub(s.cpu.0), total.saturating_sub(s.cpu.1));
            if dt > 0 {
                s.cpu_pct = (100 - (di * 100 / dt).min(100)) as u32;
            }
            s.cpu = (idle, total);
            let (tot, free) = nova_sys::sysinfo::memory();
            s.ram_pct = if tot > 0.0 {
                ((1.0 - free / tot) * 100.0).round() as u32
            } else {
                0
            };
            s.gpu = nova_sys::gaming_stats::gpu_percent();
            s.stats_at = Instant::now();
            if s.ping_at.elapsed() >= Duration::from_secs(10) {
                s.ping_at = Instant::now();
                std::thread::spawn(nova_services::netspeed::ping_now);
            }
        }
        // LHM every 5 s while its row is on and Gaming mode is on (the Settings
        // page shows its state even between games)
        if mode && f["gamingCpuTemp"] == true && s.temp_at.elapsed() >= Duration::from_secs(5) {
            s.temp_at = Instant::now();
            refresh_temp();
        }
        if !active || HIDDEN.load(Ordering::Relaxed) {
            if s.shown {
                strip::hide();
                s.shown = false;
            }
            return;
        }
        let Some((mon, dpi)) = nova_sys::win::foreground_monitor() else {
            return;
        };
        let size = f["gamingStripSize"].as_str().unwrap_or("balanced");
        let transparency = f["gamingTransparency"]
            .as_f64()
            .unwrap_or(5.0)
            .clamp(0.0, 80.0);
        strip::show(
            &items(size, s, f["gamingCpuTemp"] == true),
            &Look {
                bg_alpha: (1.0 - transparency / 100.0) as f32,
                dpi,
                mon,
            },
        );
        s.shown = true;
    });
}

/// Gaming mode was just switched off: the strip and quiet play end at once.
pub fn set_enabled(app: &Rc<RefCell<App>>, on: bool) {
    if !on {
        ACTIVE.store(false, Ordering::Relaxed);
        crate::notify_gate::set_gaming_silence(false);
        if QUIET.swap(false, Ordering::Relaxed) {
            (app.borrow().core.send)("gaming-quiet", json!(false));
        }
        ST.with(|st| {
            if let Some(s) = st.borrow_mut().as_mut() {
                s.shown = false;
                s.was_active = false;
            }
        });
        strip::close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detection() {
        let list = vec!["eldenring".to_string()];
        assert!(is_game("eldenring", false, &list), "listed, windowed");
        assert!(
            is_game("EldenRing.exe", false, &list),
            "case and .exe don't matter"
        );
        assert!(
            is_game("somegame", true, &[]),
            "true full screen, unknown exe"
        );
        assert!(
            !is_game("chrome", true, &[]),
            "a browser video is not a game"
        );
        assert!(!is_game("vlc", true, &[]), "a film is not a game");
        assert!(
            !is_game("somegame", false, &[]),
            "windowed and unlisted: not detected"
        );
        assert!(!is_game("", true, &[]));
        assert!(
            is_game("chrome", false, &["chrome".into()]),
            "the user's list wins"
        );
    }

    #[test]
    fn strip_items_by_size() {
        let s = State {
            cpu: (0, 0),
            cpu_pct: 42,
            ram_pct: 63,
            gpu: Some(87),
            stats_at: Instant::now(),
            temp_at: Instant::now(),
            ping_at: Instant::now(),
            was_active: false,
            shown: false,
        };
        let labels = |size: &str, temp_on: bool| {
            items(size, &s, temp_on)
                .iter()
                .map(|i| i.label.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(labels("slim", true), ["FPS", "CPU", "GPU"]);
        // Balanced/wide: CPU%, GPU% and RAM% plus both temperatures (and FPS/Ping).
        assert_eq!(
            labels("balanced", true),
            ["FPS", "CPU", "GPU", "RAM", "Ping", "CPU °C", "GPU °C"]
        );
        assert_eq!(labels("wide", true), labels("balanced", true));
        assert_eq!(
            labels("balanced", false),
            ["FPS", "CPU", "GPU", "RAM", "Ping"],
            "the temperature switch hides both temperatures together"
        );
    }

    #[test]
    fn additional_games_toggle() {
        let l = toggle_game(
            vec![],
            "C:\\Games\\EldenRing.exe".rsplit('\\').next().unwrap(),
        );
        assert_eq!(l, vec!["eldenring"]);
        let l = toggle_game(l, "eldenring.exe");
        assert!(l.is_empty(), "choosing it again removes it");
        assert_eq!(toggle_game(vec!["a".into()], "b.exe"), vec!["a", "b"]);
    }
}
