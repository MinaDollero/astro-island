//! The Agpeya hours (the Coptic book of hours): seven fixed clock times, the same every day
//! and everywhere — Prime 6:00, Terce 9:00, Sext 12:00, None 15:00, Vespers 18:00,
//! Compline 21:00, Midnight 00:00. No astronomical calculation and no location: the island,
//! the taskbar strip and the desktop widgets all read the one schedule this crate writes
//! (nova-services prayer.rs, prayer-cache.json). The crate keeps its old name (nova-prayer)
//! and its date/zone helpers (icu, tz), which the calendar and screenshot services also use;
//! the prayer-time calculation, its methods and the Hijri conversion are gone.
pub mod icu;
pub mod tz;

use serde_json::{json, Value};

/// The seven hours: (key in the snapshot's "times", Arabic name, transliteration, "HH:MM"
/// local clock). Midnight is 00:00, the end of the day it closes.
pub const HOURS: &[(&str, &str, &str, &str)] = &[
    ("prime", "باكر", "Prime", "06:00"),
    ("terce", "الثالثة", "Terce", "09:00"),
    ("sext", "السادسة", "Sext", "12:00"),
    ("none", "التاسعة", "None", "15:00"),
    ("vespers", "الغروب", "Vespers", "18:00"),
    ("compline", "النوم", "Compline", "21:00"),
    ("midnight", "نصف الليل", "Midnight", "00:00"),
];

/// One day's hours in the snapshot shape every consumer reads:
/// { "date": "2026-12-23", "times": { "prime": "06:00", …, "midnight": "00:00" } }
pub fn agpeya_day(day: Day) -> Value {
    let times: serde_json::Map<String, Value> = HOURS.iter().map(|(k, _, _, at)| (k.to_string(), json!(at))).collect();
    json!({
        "date": format!("{}-{:02}-{:02}", day.y, day.m, day.d),
        "times": times,
    })
}

// ---- days and zones ----
/// Days since 1970-01-01 for a civil date; the month/day may overflow like Date.UTC's.
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let (y, m) = (y + (m - 1).div_euclid(12), (m - 1).rem_euclid(12) + 1);
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468 + (d - 1)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Day {
    pub y: i32,
    pub m: u32,
    pub d: u32,
}

/// The calendar date in `zone` for a moment (ms since 1970).
pub fn day_in(zone: &str, ms: f64) -> Option<Day> {
    wall(zone, ms).map(|f| Day { y: f.year, m: f.month, d: f.day })
}

/// Local time in `zone`. ICU's tz data (frozen at 2022g) has the full history; Windows' own zone
/// data is kept current by Windows Update but only knows recent years. So: ICU before 2023, Windows
/// from 2023 on (ICU when Windows doesn't know the zone).
pub fn wall(zone: &str, ms: f64) -> Option<icu::Fields> {
    const Y2023: f64 = 1_672_531_200_000.0;
    if ms < Y2023 {
        return icu::fields(zone, ms).or_else(|| tz::local(zone, ms));
    }
    tz::local(zone, ms).or_else(|| icu::fields(zone, ms))
}

pub fn next_day(day: Day) -> Day {
    let ms = (days_from_civil(day.y as i64, day.m as i64, day.d as i64 + 1) * 86_400_000) as f64;
    let f = icu::fields("UTC", ms).expect("UTC");
    Day { y: f.year, m: f.month, d: f.day }
}

/// Wall-clock fields as if they were UTC, in ms (for offsets and local -> UTC).
pub fn wall_ms(f: &icu::Fields) -> f64 {
    (days_from_civil(f.year as i64, f.month as i64, f.day as i64) * 86_400_000) as f64 + (f.hour * 3600 + f.minute * 60 + f.second) as f64 * 1000.0
}

/// The UTC moment of a wall-clock time in `zone` (ms as if UTC). Like Temporal's "compatible"
/// choice: in a repeated hour the earlier moment, in a skipped hour the time moved forward.
pub fn local_to_utc(zone: &str, wall: f64) -> Option<f64> {
    let offset = |utc: f64| self::wall(zone, utc).map(|f| wall_ms(&f) - utc);
    let before = offset(wall - 86_400_000.0)?;
    let after = offset(wall + 86_400_000.0)?;
    let fits = |o: f64| self::wall(zone, wall - o).map(|f| wall_ms(&f)) == Some(wall);
    match (fits(before), fits(after)) {
        (true, true) => Some((wall - before).min(wall - after)),
        (true, false) => Some(wall - before),
        (false, true) => Some(wall - after),
        // a skipped hour: keep the offset from before the change, which lands after it
        (false, false) => Some(wall - before),
    }
}
