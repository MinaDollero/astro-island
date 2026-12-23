//! Which parts of the island are on (features.js). Edited in the Settings window, applied live by the
//! island. Same keys, defaults, ranges and choices, in the same order, so features.json is the same file.
use serde_json::{json, Map, Value};

use crate::{json::js_round, settings::Store};

/// (key, default), in features.js order: the order features.json is written in.
pub fn defaults() -> Map<String, Value> {
    let list: &[(&str, Value)] = &[
        // expanded tabs
        ("tabMedia", json!(true)),
        ("tabApps", json!(true)),
        ("tabShelf", json!(true)),
        ("tabPrayer", json!(true)), // the Agpeya tab (key kept from the prayer-times days; the label says Agpeya)
        ("tabTimer", json!(true)),
        ("tabSystem", json!(true)),
        // idle pill slides
        ("slideClock", json!(true)),
        ("slideStats", json!(true)),
        ("slidePrayer", json!(true)), // next Agpeya hour on the closed island (key kept, as tabPrayer)
        ("slideNet", json!(false)), // (1.8.7) ↓ ↑ and the ping on the closed island
        // live activities
        ("mediaPill", json!(true)),
        ("mediaTitle", json!(true)),
        ("trackPeek", json!(true)),
        ("autoMuteAds", json!(false)), // best-effort ad auto-mute (admute.rs): a metadata heuristic, off until asked - it can guess wrong
        ("artworkBg", json!(false)), // experimental: island background glow from the album-art palette (renderer.js extractPalette), off until asked
        // notifications
        ("kbdToast", json!(true)),
        ("capsToast", json!(true)),
        ("hudVolume", json!(true)),
        ("hudBrightness", json!(true)),
        ("battery", json!(true)),
        ("bibleVerse", json!(true)), // a random Bible verse (psalia.com) at the scheduled times (verse-schedule.json); renamed from verseAtPrayer (load() migrates the saved value)
        // IDM Nova
        ("downloads", json!(true)),
        ("dlToasts", json!(true)),
        ("folderDownloads", json!(true)), // browser downloads, seen in the download folders
        // window
        ("hideFullscreen", json!(true)),
        ("autoUpdate", json!(true)), // download new versions from GitHub and offer a restart on the island
        // take the right third of the browser's address bar (1.8.7: off Settings, and turned into
        // the thin line on load; the code stays until it's removed for good)
        ("addrIsland", json!(false)),
        ("browserLine", json!(true)),   // (1.8.7) a thin line over the browser's tabs (the default); off: stay in place
        ("taskbarStrip", json!(false)), // (1.8.7) the closed island (pill or thin line) also shows as a strip on the taskbar (display only); off until asked
        ("islandZoom", json!(100)),     // island size, percent (75-200): the page's zoom and the window scale together, so the page stays 640x320 CSS px
        // performance (the battery saver turns all three on while the battery is low)
        ("noBlur", json!(false)), // solid island, no screen capture at all
        ("noAnimations", json!(false)),
        ("glassFreeze", json!(false)), // capture the screen only while the island is open
        ("batterySaver", json!(false)),
        ("batterySaverAt", json!(20)), // percent
        ("news", json!(true)),         // plugins, updates and news from the Nova team (news.json on GitHub)
        ("theme", json!("madar")),     // the island's look (themes.css; 1.8.7: Madar for new users)
        ("prefsLang", json!("en")),    // the Settings window in English or Arabic (1.8: "en" | "ar")
        ("clock24", json!(false)),     // times in 24 hours on the island and the widgets (1.8; off: 12 hours)
        // System tab
        ("clipboardHistory", json!(true)),
        // copied image / screenshot -> toast; on the Shelf by itself for a while, or "Add to Shelf"
        ("screenshotToast", json!(true)),
        ("shotAutoShelf", json!(true)),
        ("shotShelfMinutes", json!(20)),
        // mic / camera in use
        ("privacyDots", json!(true)),
        // other apps' notifications on the island (1.8; they hold messages, so off until asked)
        ("appNotify", json!(false)),
        ("doNotDisturb", json!(false)), // stop every notification reaching the island (local + Phone Link); gaming silences on top of this, via notify_gate
        ("oneClick", json!(false)), // opens on click, not on hover (licence: oneclick)
        ("bluetooth", json!(false)), // Bluetooth devices page in Settings (licence: bluetooth); off = no enumeration
        ("phoneLink", json!(false)), // phone notifications over the LAN (phonelink.rs, port 47823): off until asked, it opens a port
        // Gaming page: a top-centre click-through stats strip while a game is in front
        ("gamingMode", json!(false)), // start automatically when a game comes to the foreground
        ("gamingStripSize", json!("balanced")), // slim | balanced | wide: what the strip shows
        ("gamingTransparency", json!(5)), // percent: the strip background only, text stays readable
        ("gamingLowOverhead", json!(true)), // refresh the strip every two seconds instead of every second
        ("gamingCpuTemp", json!(true)), // CPU temperature from Libre Hardware Monitor (balanced/wide, every 5 s)
        ("gamingQuietPlay", json!(true)), // silence alerts while a game is in front
        // Apps tab: apps with a window open come first (1.8)
        ("appsRunningFirst", json!(true)),
        // companion
        ("netToasts", json!(true)),
        ("slowNetToast", json!(true)), // (1.8.7) "Internet is slow" when the ping stays over 200 ms for a minute
        ("welcomeBack", json!(true)),
        ("morningBrief", json!(true)),
        ("wellbeing", json!(true)),
        ("smartClipboard", json!(true)),
        ("novaEyes", json!(true)),
        ("novaFocus", json!(true)),  // Nova with her headband at focus start / end
        ("water", json!(false)),     // the Drop reminds you to drink (off until turned on: 1.8.1)
        ("waterEvery", json!(60)),   // minutes at the computer between glasses
        ("waterGoal", json!(8)),     // glasses a day (~2 L)
        ("celebrate", json!(true)),
        // upcoming meetings (iCal link in calendar.json)
        ("meetings", json!(true)),
        // focus sessions (Pomodoro)
        ("focusMin", json!(25)),
        ("breakMin", json!(5)),
        ("longBreakMin", json!(15)),
    ];
    list.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
}

/// Number settings and their allowed range.
fn range(key: &str) -> Option<(f64, f64)> {
    Some(match key {
        "focusMin" => (5.0, 120.0),
        "breakMin" => (1.0, 60.0),
        "longBreakMin" => (5.0, 60.0),
        "waterEvery" => (15.0, 240.0),
        "waterGoal" => (4.0, 16.0),
        "shotShelfMinutes" => (5.0, 1440.0),
        "batterySaverAt" => (10.0, 100.0),
        "islandZoom" => (75.0, 200.0),
        "gamingTransparency" => (0.0, 80.0),
        _ => return None,
    })
}

/// Settings that are one of a fixed list.
pub const THEMES: &[&str] = &["original", "bakka", "outline", "midnight", "forest", "snow", "cat", "galaxy", "aurora", "ocean", "nody", "lava", "retro", "madar", "liquid", "liquid-live"];
/// Themes without glass: no screen capture behind them. "liquid" is the blur-free Liquid Glass
/// (a frosted look painted in CSS, so it also works with noBlur on); "liquid-live" is the real
/// see-through one and is deliberately absent here, so the glass capture runs for it.
pub const SOLID_THEMES: &[&str] = &["bakka", "midnight", "forest", "cat", "galaxy", "aurora", "ocean", "nody", "lava", "retro", "madar", "liquid"];

/// Keeps only known keys with values of the right type (numbers rounded and clamped to their range).
pub fn pick(obj: &Value, defaults: &Map<String, Value>) -> Map<String, Value> {
    let mut out = Map::new();
    let Some(obj) = obj.as_object() else { return out };
    for k in crate::json::js_key_order(obj) {
        let v = &obj[k];
        if !defaults.contains_key(k) {
            continue;
        }
        if k == "theme" {
            if v.as_str().is_some_and(|s| THEMES.contains(&s)) {
                out.insert(k.clone(), v.clone());
            }
        } else if k == "gamingStripSize" {
            if v.as_str().is_some_and(|s| matches!(s, "slim" | "balanced" | "wide")) {
                out.insert(k.clone(), v.clone());
            }
        } else if k == "prefsLang" {
            if v.as_str().is_some_and(|s| s == "en" || s == "ar") {
                out.insert(k.clone(), v.clone());
            }
        } else if let Some((lo, hi)) = range(k) {
            if let Some(n) = v.as_f64().filter(|n| n.is_finite()) {
                out.insert(k.clone(), json!(js_round(n).max(lo).min(hi)));
            }
        } else if v.is_boolean() {
            out.insert(k.clone(), v.clone());
        }
    }
    out
}

/// (1.8.7) The companion's features: no longer in Settings, always on.
pub const FIXED_ON: &[&str] = &["netToasts", "welcomeBack", "morningBrief", "wellbeing", "smartClipboard", "novaEyes", "novaFocus", "celebrate"];

/// What 1.8.7 settles whatever was saved: the companion on, and Address bar (off Settings) as
/// the thin line. The taskbar strip is a plain Settings switch now (default off, above): a
/// saved or patched true stands.
fn settle(values: &mut Map<String, Value>) {
    for k in FIXED_ON {
        values.insert(k.to_string(), json!(true));
    }
    if values.get("addrIsland") == Some(&json!(true)) {
        values.insert("addrIsland".into(), json!(false));
        values.insert("browserLine".into(), json!(true));
    }
}

pub struct Features {
    store: Store,
    defaults: Map<String, Value>,
    values: Map<String, Value>,
}

impl Features {
    /// Defaults with features.json on top (only what pick() keeps).
    pub fn load(store: Store) -> Features {
        let defaults = defaults();
        let mut values = defaults.clone();
        let saved = store.load("features.json").unwrap_or(json!({}));
        // bibleVerse was verseAtPrayer: a saved value under the old name carries over (pick()
        // drops the old key itself, so it leaves features.json on the next save)
        let mut picked = pick(&saved, &defaults);
        if !picked.contains_key("bibleVerse") {
            if let Some(v) = saved.get("verseAtPrayer").filter(|v| v.is_boolean()) {
                picked.insert("bibleVerse".into(), v.clone());
            }
        }
        for (k, v) in picked {
            values.insert(k, v);
        }
        settle(&mut values);
        Features { store, defaults, values }
    }

    pub fn get(&self) -> Value {
        Value::Object(self.values.clone())
    }

    pub fn bool(&self, key: &str) -> bool {
        self.values.get(key).and_then(Value::as_bool).unwrap_or(false)
    }

    /// Applies a patch; saves and returns true when anything valid was in it.
    pub fn set(&mut self, patch: &Value) -> bool {
        let clean = pick(patch, &self.defaults);
        if clean.is_empty() {
            return false;
        }
        for (k, v) in clean {
            self.values.insert(k, v);
        }
        settle(&mut self.values);
        let _ = self.store.save("features.json", &Value::Object(self.values.clone()));
        true
    }

    pub fn reset(&mut self) {
        self.values = self.defaults.clone();
        let _ = self.store.save("features.json", &Value::Object(self.values.clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn island_zoom_is_rounded_and_clamped() {
        let d = defaults();
        assert_eq!(d["islandZoom"], json!(100));
        for (given, kept) in [(75.0, 75.0), (125.4, 125.0), (200.0, 200.0), (10.0, 75.0), (999.0, 200.0)] {
            let picked = pick(&json!({ "islandZoom": given }), &d);
            assert_eq!(picked["islandZoom"], json!(kept), "islandZoom {given}");
        }
        // not a number: dropped, so the default (or the saved value) stands
        assert!(pick(&json!({ "islandZoom": "150" }), &d).is_empty());
    }

    #[test]
    fn taskbar_strip_is_off_by_default_but_settle_keeps_it_on() {
        let mut values = defaults();
        assert_eq!(values["taskbarStrip"], json!(false));
        // turned on in Settings: neither load()'s nor set()'s settle forces it back off
        values.insert("taskbarStrip".into(), json!(true));
        settle(&mut values);
        assert_eq!(values["taskbarStrip"], json!(true));
    }

    #[test]
    fn liquid_glass_themes_are_kept_and_classified() {
        let d = defaults();
        for id in ["liquid", "liquid-live"] {
            assert_eq!(pick(&json!({ "theme": id }), &d)["theme"], json!(id), "theme {id}");
        }
        // blur-free Liquid Glass skips the capture; the live one must not
        assert!(SOLID_THEMES.contains(&"liquid"));
        assert!(!SOLID_THEMES.contains(&"liquid-live"));
        assert_eq!(THEMES.len(), 16);
    }
}
