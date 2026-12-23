// The Agpeya schedule: the seven fixed hours, in order, in the snapshot shape the island,
// the strip and the widgets read. (This file held the prayer-times parity tests against
// prayer.js; the calculation is gone, so what is pinned now is the fixed schedule itself.)
use nova_prayer::{agpeya_day, Day, HOURS};
use serde_json::json;

#[test]
fn the_seven_hours() {
    let got: Vec<(&str, &str)> = HOURS.iter().map(|(k, _, _, at)| (*k, *at)).collect();
    assert_eq!(
        got,
        [
            ("prime", "06:00"),
            ("terce", "09:00"),
            ("sext", "12:00"),
            ("none", "15:00"),
            ("vespers", "18:00"),
            ("compline", "21:00"),
            ("midnight", "00:00"),
        ]
    );
    // every hour has its Arabic name and its transliteration
    assert!(HOURS.iter().all(|(_, ar, tr, _)| !ar.is_empty() && !tr.is_empty()));
}

#[test]
fn a_days_snapshot() {
    assert_eq!(
        agpeya_day(Day { y: 2026, m: 12, d: 23 }),
        json!({
            "date": "2026-12-23",
            "times": {
                "prime": "06:00", "terce": "09:00", "sext": "12:00", "none": "15:00",
                "vespers": "18:00", "compline": "21:00", "midnight": "00:00",
            },
        })
    );
}
