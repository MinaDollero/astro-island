// The Psalms player's window: what it shows and what it asks for. The island does the playing
// (pages/views/psalms.js, one <audio> element streaming from st-takla.org on demand); this passes
// the window's choice to the island and the island's state back to the window. Favourites live in
// psalms.json in the data folder. Built in, always available: no plugin gates it.
use std::{cell::RefCell, rc::Rc};

use serde_json::{json, Value};

use crate::{prefs::Kind, App};

pub const COUNT: i64 = 150;

/// The Arabic ordinal of `n` (masculine, as in المزمور الأول), for 1..=150. Pure, so it is
/// unit-tested below without the app. Compound ordinals join with و, hundreds first:
/// 23 = الثالث والعشرون, 150 = المئة والخمسون.
pub fn ordinal(n: i64) -> String {
    const ONES: [&str; 10] = [
        "",
        "الأول",
        "الثاني",
        "الثالث",
        "الرابع",
        "الخامس",
        "السادس",
        "السابع",
        "الثامن",
        "التاسع",
    ];
    const TEENS: [&str; 10] = [
        "العاشر",
        "الحادي عشر",
        "الثاني عشر",
        "الثالث عشر",
        "الرابع عشر",
        "الخامس عشر",
        "السادس عشر",
        "السابع عشر",
        "الثامن عشر",
        "التاسع عشر",
    ];
    const TENS: [&str; 10] = [
        "",
        "",
        "العشرون",
        "الثلاثون",
        "الأربعون",
        "الخمسون",
        "الستون",
        "السبعون",
        "الثمانون",
        "التسعون",
    ];
    fn under_hundred(n: i64, ones: &[&str; 10], teens: &[&str; 10], tens: &[&str; 10]) -> String {
        match n {
            1..=9 => ones[n as usize].to_string(),
            10..=19 => teens[(n - 10) as usize].to_string(),
            _ if n % 10 == 0 => tens[(n / 10) as usize].to_string(),
            // 21 is الحادي والعشرون, not الأول والعشرون
            _ => format!(
                "{} و{}",
                if n % 10 == 1 {
                    "الحادي"
                } else {
                    ones[(n % 10) as usize]
                },
                tens[(n / 10) as usize]
            ),
        }
    }
    match n {
        1..=99 => under_hundred(n, &ONES, &TEENS, &TENS),
        100 => "المئة".to_string(),
        101..=150 => format!("المئة و{}", under_hundred(n - 100, &ONES, &TEENS, &TENS)),
        _ => n.to_string(),
    }
}

/// A psalm's title: المزمور الأول … المزمور المئة والخمسون.
pub fn title(n: i64) -> String {
    format!("المزمور {}", ordinal(n))
}

/// All 150 psalms, in order: [{n, title}].
pub fn list() -> Value {
    Value::Array(
        (1..=COUNT)
            .map(|n| json!({ "n": n, "title": title(n) }))
            .collect(),
    )
}

/// The psalm's page on st-takla.org, for the attribution line (the island asks, the app opens it:
/// a page link can't leave the island's own address). The number is zero-padded to two digits.
pub fn source_url(n: i64) -> Option<String> {
    (1..=COUNT).contains(&n).then(|| format!("https://st-takla.org/pub_oldtest/Arabic-Old-Testament-Books/21-Psalms/Sefr-El-Mazamir--Mazmoor-{n:02}.html"))
}

fn favorites(a: &Rc<RefCell<App>>) -> Value {
    let mut list: Vec<i64> = a
        .borrow()
        .core
        .store
        .load("psalms.json")
        .and_then(|v| v["favorites"].as_array().cloned())
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_i64().filter(|n| (1..=COUNT).contains(n)))
        .collect();
    list.sort_unstable();
    list.dedup();
    json!(list)
}

/// Everything the window shows when it opens.
pub fn data(a: &Rc<RefCell<App>>) -> Value {
    json!({ "psalms": list(), "now": a.borrow().psalms_now.clone(), "favorites": favorites(a) })
}

fn to_window(a: &Rc<RefCell<App>>, state: Value) {
    crate::prefs::send_kind(a, Kind::Psalms, "psalms-state", state);
}

/// The island's psalm changed (number, title, playing, pos, dur). Also published as a
/// Windows media session (smtc_publish.rs) so the lock screen shows it with transport
/// buttons; the buttons come back as "psalms-control" events for the island's <audio>.
pub fn now(a: &Rc<RefCell<App>>, v: Value) {
    a.borrow_mut().psalms_now = v.clone();
    to_window(a, json!({ "now": v.clone() }));
    let (n, playing) = (v["n"].as_i64().unwrap_or(0), v["playing"].as_bool().unwrap_or(false));
    let title = v["title"].as_str().map(str::to_string).unwrap_or_else(|| title(n));
    let (pos, dur) = (v["pos"].as_f64().unwrap_or(0.0), v["dur"].as_f64().unwrap_or(0.0));
    let mut s = a.borrow_mut();
    if s.smtc.is_none() && (1..=COUNT).contains(&n) {
        let bus = s.bus.clone();
        let hwnd = s.core.win.hwnd.0 as isize;
        s.smtc = nova_sys::smtc_publish::Publisher::new(
            hwnd,
            std::sync::Arc::new(move |cmd: String| bus.event("psalms-control", json!(cmd))),
        );
    }
    if let Some(p) = s.smtc.as_mut() {
        if (1..=COUNT).contains(&n) {
            p.update(&title, "الأنبا تكلا هيمانوت · st-takla.org", playing, pos, dur);
        } else {
            p.clear();
        }
    }
}

/// Messages from the window (psalms/preload.js).
pub fn channel(a: &Rc<RefCell<App>>, channel: &str, args: &[Value]) -> Option<Value> {
    let arg0 = args.first().cloned().unwrap_or(Value::Null);
    match channel {
        "psalms-data" => return Some(data(a)),
        // the island plays it
        "psalms-play" => {
            let n = arg0["n"]
                .as_i64()
                .or_else(|| arg0.as_i64())
                .filter(|n| (1..=COUNT).contains(n));
            let page = a.borrow().page.clone();
            if let (Some(n), Some(p)) = (n, page) {
                p.event("psalms-play", json!({ "n": n, "title": title(n) }));
            }
        }
        "psalms-fav" => {
            let (Some(n), on) = (
                arg0.as_i64().filter(|n| (1..=COUNT).contains(n)),
                args.get(1) == Some(&json!(true)),
            ) else {
                return Some(Value::Null);
            };
            let mut list: Vec<i64> = favorites(a)
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_i64)
                .collect();
            list.retain(|x| *x != n);
            if on {
                list.push(n);
                list.sort_unstable();
            }
            let _ = a
                .borrow()
                .core
                .store
                .save("psalms.json", &json!({ "favorites": list }));
            to_window(a, json!({ "favorites": list }));
        }
        "psalms-window" => match arg0.as_str() {
            Some("close") => crate::prefs::close_kind(Kind::Psalms),
            Some("minimize") => crate::prefs::minimize_kind(Kind::Psalms),
            _ => {}
        },
        _ => return None,
    }
    Some(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::{ordinal, source_url, title};

    #[test]
    fn ordinals() {
        for (n, want) in [
            (1, "الأول"),
            (2, "الثاني"),
            (3, "الثالث"),
            (9, "التاسع"),
            (10, "العاشر"),
            (11, "الحادي عشر"),
            (12, "الثاني عشر"),
            (19, "التاسع عشر"),
            (20, "العشرون"),
            (21, "الحادي والعشرون"),
            (22, "الثاني والعشرون"),
            (23, "الثالث والعشرون"),
            (30, "الثلاثون"),
            (31, "الحادي والثلاثون"),
            (40, "الأربعون"),
            (50, "الخمسون"),
            (99, "التاسع والتسعون"),
            (100, "المئة"),
            (101, "المئة والأول"),
            (110, "المئة والعاشر"),
            (111, "المئة والحادي عشر"),
            (120, "المئة والعشرون"),
            (121, "المئة والحادي والعشرون"),
            (150, "المئة والخمسون"),
        ] {
            assert_eq!(ordinal(n), want, "{n}");
        }
        assert_eq!(title(1), "المزمور الأول");
        assert_eq!(title(23), "المزمور الثالث والعشرون");
        assert_eq!(title(150), "المزمور المئة والخمسون");
        // every number in range gets a distinct, non-numeric ordinal
        let all: Vec<String> = (1..=150).map(ordinal).collect();
        assert!(all.iter().all(|s| !s.chars().any(|c| c.is_ascii_digit())));
        let mut sorted = all.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), 150);
    }

    #[test]
    fn source_urls() {
        assert!(source_url(1).unwrap().ends_with("Mazmoor-01.html"));
        assert!(source_url(23).unwrap().ends_with("Mazmoor-23.html"));
        assert!(source_url(100).unwrap().ends_with("Mazmoor-100.html"));
        assert!(source_url(150).unwrap().ends_with("Mazmoor-150.html"));
        assert!(source_url(0).is_none() && source_url(151).is_none());
    }
}
