//! The date and time the faces show: the PC's local clock, Arabic names, and the Agpeya
//! hours from prayer-cache.json (the same file the island reads; the name stays).
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::Value;
use windows::Win32::{Foundation::SYSTEMTIME, System::SystemInformation::{GetLocalTime, GetSystemTime}};

pub const DAYS: [&str; 7] = ["الأحد", "الإثنين", "الثلاثاء", "الأربعاء", "الخميس", "الجمعة", "السبت"];
pub const MONTHS: [&str; 12] = ["يناير", "فبراير", "مارس", "أبريل", "مايو", "يونيو", "يوليو", "أغسطس", "سبتمبر", "أكتوبر", "نوفمبر", "ديسمبر"];
/// The seven Agpeya hours: (key in prayer-cache.json, Arabic name). Fixed clock times —
/// Prime 6:00 … Compline 21:00, Midnight 00:00 (nova-prayer HOURS writes them).
pub const AGPEYA: [(&str, &str); 7] = [("prime", "باكر"), ("terce", "الثالثة"), ("sext", "السادسة"), ("none", "التاسعة"), ("vespers", "الغروب"), ("compline", "النوم"), ("midnight", "نصف الليل")];

/// Days since 1970-01-01 of a civil date.
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}
pub fn leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}
pub fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        2 if leap(y) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}
/// 0 = Sunday
pub fn weekday(y: i32, m: u32, d: u32) -> u32 {
    ((days_from_civil(y as i64, m as i64, d as i64) + 4).rem_euclid(7)) as u32
}

/// The local wall clock now.
#[derive(Clone, Copy)]
pub struct Now {
    pub y: i32,
    pub mo: u32,
    pub d: u32,
    /// 0 = Sunday
    pub wd: u32,
    pub h: u32,
    pub mi: u32,
    pub s: u32,
    /// UTC milliseconds since 1970 (what tasks.json keeps)
    pub utc_ms: i64,
    /// local time minus UTC, milliseconds
    pub offset_ms: i64,
}

fn ms_of(t: &SYSTEMTIME) -> i64 {
    days_from_civil(t.wYear as i64, t.wMonth as i64, t.wDay as i64) * 86_400_000 + (t.wHour as i64 * 3600 + t.wMinute as i64 * 60 + t.wSecond as i64) * 1000 + t.wMilliseconds as i64
}

impl Now {
    pub fn get() -> Now {
        let (l, u) = unsafe { (GetLocalTime(), GetSystemTime()) };
        let utc_ms = ms_of(&u);
        // whole minutes: the two reads can straddle a millisecond
        let offset_ms = ((ms_of(&l) - utc_ms) as f64 / 60_000.0).round() as i64 * 60_000;
        Now { y: l.wYear as i32, mo: l.wMonth as u32, d: l.wDay as u32, wd: l.wDayOfWeek as u32, h: l.wHour as u32, mi: l.wMinute as u32, s: l.wSecond as u32, utc_ms, offset_ms }
    }
    pub fn minutes(&self) -> i32 {
        (self.h * 60 + self.mi) as i32
    }
    /// "2026-11-09"
    pub fn date_key(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.y, self.mo, self.d)
    }
    /// The UTC milliseconds today starts and ends at (local midnight to midnight).
    pub fn today_utc(&self) -> (i64, i64) {
        let start = days_from_civil(self.y as i64, self.mo as i64, self.d as i64) * 86_400_000 - self.offset_ms;
        (start, start + 86_400_000)
    }
    /// The local time of a UTC millisecond time, as Settings › Time format says ("21:05" / "9:05 م").
    pub fn hhmm(&self, utc_ms: i64) -> String {
        let m = (utc_ms + self.offset_ms).rem_euclid(86_400_000) / 60_000;
        hm(m as u32 / 60, m as u32 % 60)
    }
}

/// Settings › General › Time format (the "clock24" feature): 24 hours, or 12 with ص / م.
static H24: AtomicBool = AtomicBool::new(false);

/// Sets the time format; true when it changed.
pub fn set_24(on: bool) -> bool {
    H24.swap(on, Ordering::Relaxed) != on
}

/// "21:05" in 24 hours, "9:05 م" in 12 (ص before noon, م after; 0:30 is "12:30 ص").
pub fn hm(h: u32, m: u32) -> String {
    hm_as(h, m, H24.load(Ordering::Relaxed))
}

fn hm_as(h: u32, m: u32, h24: bool) -> String {
    if h24 {
        return format!("{:02}:{:02}", h % 24, m);
    }
    let h = h % 24;
    let h12 = if h % 12 == 0 { 12 } else { h % 12 };
    format!("{h12}:{m:02} {}", if h < 12 { "ص" } else { "م" })
}

/// A "HH:MM" from prayer-cache.json in the time format (as it was when it isn't one).
pub fn show(hhmm: &str) -> String {
    match minutes(hhmm) {
        Some(m) if (0..1440).contains(&m) => hm(m as u32 / 60, m as u32 % 60),
        _ => hhmm.to_string(),
    }
}

/// The same without ص / م (where a time stands in a narrow box).
pub fn show_short(hhmm: &str) -> String {
    let s = show(hhmm);
    s.trim_end_matches([' ', 'ص', 'م']).to_string()
}

pub fn minutes(hhmm: &str) -> Option<i32> {
    let (h, m) = hhmm.split_once(':')?;
    Some(h.trim().parse::<i32>().ok()? * 60 + m.trim().parse::<i32>().ok()?)
}

/// The cache's day for today's date (the app writes today and tomorrow).
pub fn cache_day<'a>(c: &'a Value, now: &Now) -> Option<&'a Value> {
    let key = now.date_key();
    ["today", "tomorrow"].iter().map(|k| &c[*k]).find(|d| d["date"].as_str() == Some(key.as_str())).or_else(|| c.get("today"))
}

/// One Agpeya hour: its Arabic name, "HH:MM", minutes after midnight (Midnight counts as
/// 1440, the end of the day it closes, so the list runs in order and the countdown wraps
/// past it to Prime).
#[derive(Clone)]
pub struct Hour {
    pub name: String,
    pub at: String,
    pub min: i32,
}

/// A cache day's seven hours, in order.
pub fn hours_of(day: &Value) -> Vec<Hour> {
    AGPEYA
        .iter()
        .filter_map(|(k, ar)| {
            let s = day["times"][*k].as_str()?;
            let min = minutes(s)?;
            Some(Hour { name: ar.to_string(), at: s.to_string(), min: if min == 0 { 1440 } else { min } })
        })
        .collect()
}

/// The day's list, which hour is next, and the minutes left. After Midnight the next hour
/// is today's Prime (the list's first), so `tomorrow` is only for a cache whose today is
/// already over — with fixed times that is the first minutes after midnight if the file
/// still holds yesterday.
pub struct Schedule {
    pub list: Vec<Hour>,
    pub next: usize,
    pub left: i32,
    /// the list is tomorrow's
    pub tomorrow: bool,
}

pub fn schedule(c: &Value, now: &Now) -> Option<Schedule> {
    let today = cache_day(c, now)?;
    let list = hours_of(today);
    if list.len() < 7 {
        return None;
    }
    let m = now.minutes();
    if let Some(i) = list.iter().position(|p| p.min > m) {
        let left = list[i].min - m;
        return Some(Schedule { list, next: i, left, tomorrow: false });
    }
    let tom = hours_of(&c["tomorrow"]);
    let tom = if tom.len() == 7 { tom } else { list };
    let left = tom[0].min + 1440 - m;
    Some(Schedule { list: tom, next: 0, left, tomorrow: true })
}

/// The moon's age in days (0 at the new moon), from the synodic month counted from the new
/// moon of 6 Jan 2000, 18:14 UTC — close enough for the moon widget's phase and lit share.
pub fn moon_age(now: &Now) -> f32 {
    const NEW_MOON_MS: i64 = 947_182_440_000; // 2000-01-06 18:14 UTC
    const SYNODIC_MS: f64 = 29.530_588_67 * 86_400_000.0;
    ((now.utc_ms - NEW_MOON_MS) as f64).rem_euclid(SYNODIC_MS) as f32 / 86_400_000.0
}

/// "بعد 45 دقيقة", "بعد ساعتين و5 دقائق"
pub fn time_left_ar(mins: i32) -> String {
    crate::faces::time_left_ar(mins)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn twelve_and_twenty_four_hours() {
        assert_eq!(hm_as(0, 30, false), "12:30 ص");
        assert_eq!(hm_as(5, 7, false), "5:07 ص");
        assert_eq!(hm_as(12, 0, false), "12:00 م");
        assert_eq!(hm_as(21, 5, false), "9:05 م");
        assert_eq!(hm_as(21, 5, true), "21:05");
        assert_eq!(hm_as(5, 7, true), "05:07");
    }
}
