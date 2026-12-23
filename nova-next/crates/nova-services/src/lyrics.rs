//! Synced song lyrics from two sources, in order:
//!   1. LRCLIB (syncedLyrics timing when present, plainLyrics otherwise;
//!      search fallback when the exact get misses over spelling)
//!   2. Genius (text only; paired onto LRCLIB timing when the line counts
//!      align, otherwise proportional across the duration)
//!
//! (v13: the other four sources were removed at the user's request.
//! Arabic coverage is thinner for it - see the release note - but the
//! matching below is unchanged: hamza/alef/ة/ى variants
//! fold together, transliteration variants (Tamally/Tamali, Ma'ak/Maak)
//! compare equal, feat./remix/live/remaster suffixes are stripped, LRCLIB
//! search retries title-only for an Arabic-script artist, and a small
//! alias table maps famous Arabic artists to their Latin spellings so a
//! same-title cover by somebody else does not win. Duration guards stay:
//! a wrong lyric is still worse than none.)
//!
//! Untimed text (LRCLIB plain, Genius) scrolls proportionally across the
//! duration. Those times are estimates, and the attribution says so
//! (مزامنة تقريبية): the centre line of the three-line window is where the
//! estimate puts the track, not a claim that line is being sung now.
//! `synced` in the payload is true only for real timed lines.
//!
//! Everything here blocks: `fetch` does network I/O through nova_core::http
//! (WinHTTP, 4 s timeout per request) and may sleep in the per-source
//! throttle. Call it from a worker thread (the router's `later` pattern),
//! never the UI thread, so playback never waits on lyrics. LRCLIB runs
//! first; Genius is spawned only once LRCLIB has resolved without a usable
//! timed hit (or with a transliterated timed hit for an Arabic track, where
//! Genius may hold the Arabic text to pair onto that timing), so its
//! requests are not spent when LRCLIB already won. Worst case is bounded:
//! the race gives up at 5.5 s and the translation search at 1.5 s after
//! that, so `fetch` returns within ~7 s even if both sources hang (loser
//! threads are detached and their answers dropped). A cache hit is
//! immediate.
//!
//! Rate limits: each source gets a 2.2 s minimum interval between calls. A
//! 429 arms a fixed 60 s cooldown for that source, during which it is
//! skipped entirely. nova_core::http does not expose response headers, so
//! a server's Retry-After cannot be read here; the fixed cooldown is the
//! honest substitute until http grows a headers field.
//!
//! Results are cached in memory (last 50 tracks) and on disk
//! (lyrics-cache.json in the data folder, 7-day TTL, same cap), keyed by
//! normalised title|artist. The disk format is versioned (v2): entries
//! cached from the removed sources are dropped on load, not served.

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

const TIMEOUT_MS: i32 = 4000;
const CACHE_CAP: usize = 50;
const CACHE_TTL_SECS: i64 = 7 * 24 * 3600;
/// Disk-cache format version. v1 entries may hold lyrics from sources that
/// no longer exist; they are dropped on load.
const CACHE_VERSION: i64 = 2;
/// Race deadline; after this the best answer so far wins.
const RACE_DEADLINE: Duration = Duration::from_millis(5500);
/// How long a plain/proportional answer waits for Genius to beat it.
const PLAIN_GRACE: Duration = Duration::from_millis(1500);
/// Translation search budget after the original is ready, so the language
/// switch never delays the first line by more than this.
const TRANSLATION_BUDGET: Duration = Duration::from_millis(1500);
const COOLDOWN: Duration = Duration::from_secs(60);

///    kind: "original", translation: null | { lines, attribution, url,
///    source, lang, kind: "published-translation", synced } }`
/// lang is the song's language ("ar" | "en" | "other"); translation is a
/// published translation into the other of Arabic/English when one is found
/// and explicitly labelled as a translation by its source - never a machine
/// translation, and never a transliteration passed off as one.
/// - status: "ok" | "not-found" | "instrumental" | "no-track"
/// - synced: true when line times come from a timed source; false when they
///   are proportional estimates (or absent).
/// - lines[].t: seconds from track start, or null when the duration is
///   unknown and no timed source matched (the UI then just lists the lines).
///   Proportional lines carry estimated times spread across the duration.
/// - attribution: Arabic credit line for the view (proportional timing is
///   labelled مزامنة تقريبية there); url: the lyric's own page when the
///   source has one ("" otherwise); source: "lrclib" | "genius".
///
/// Blocking (network + throttle sleeps): worker thread only.
pub fn fetch(title: &str, artist: &str, dur_secs: f64) -> Value {
    let (title, artist) = clean_track(title, artist);
    if title.is_empty() {
        return result("no-track", false, Vec::new(), "", "", "");
    }
    let dur = if dur_secs.is_finite() && dur_secs > 0.0 {
        dur_secs
    } else {
        0.0
    };
    let key = format!("{}|{}", normalise(&title), normalise(&artist));
    if let Some(hit) = cache_get(&key) {
        return hit;
    }
    let mut out = fetch_inner(&title, &artist, dur);
    attach_translation(&mut out, &title, &artist, dur);
    // Only cache answers worth keeping: a not-found may just be a source
    // having a bad minute, and the next play of the track should retry.
    if out["status"] == "ok" || out["status"] == "instrumental" {
        cache_put(key, out.clone());
    }
    out
}

// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// LRCLIB first, Genius second
// ---------------------------------------------------------------------------

enum Cand {
    Lrc(Option<TimedHit>),
    Genius(Option<TextHit>),
}

#[derive(Default)]
struct Race {
    lrc: Option<Option<TimedHit>>,
    genius: Option<Option<TextHit>>,
    genius_spawned: bool,
}

impl Race {
    fn all_resolved(&self) -> bool {
        self.lrc.is_some() && (!self.genius_spawned || self.genius.is_some())
    }
    fn instrumental(&self) -> bool {
        matches!(&self.lrc, Some(Some(t)) if t.instrumental)
    }
    /// LRCLIB resolved and Genius is worth spawning: no timed hit, or a
    /// transliterated timed hit for an Arabic track (Genius may hold the
    /// Arabic text to pair onto that timing).
    fn genius_worth_it(&self, arabic_track: bool) -> bool {
        match &self.lrc {
            None => false,
            Some(None) => true,
            Some(Some(hit)) => {
                hit.timed.is_empty()
                    || (arabic_track && !hit.timed.iter().any(|l| has_arabic(&l.text)))
            }
        }
    }
}

/// Best answer available so far, with a quality rank and whether a
/// still-pending Genius could beat it. Every candidate here already
/// passed its source's match thresholds.
fn best_so_far(r: &Race, arabic_track: bool, dur: f64) -> Option<(Value, u8, bool)> {
    let lrc = r.lrc.as_ref().and_then(|a| a.as_ref());
    let genius = r.genius.as_ref().and_then(|a| a.as_ref());
    let genius_pending = r.genius_spawned && r.genius.is_none();
    let lrc_timed: &[Line] = lrc.map(|l| l.timed.as_slice()).unwrap_or(&[]);

    if !lrc_timed.is_empty() {
        // Arabic text from Genius onto LRCLIB's timing beats a
        // transliterated LRCLIB text for an Arabic track.
        if arabic_track && !lrc_timed.iter().any(|l| has_arabic(&l.text)) {
            if let Some(g) = genius {
                if g.lines.iter().any(|l| has_arabic(l)) {
                    if let Some(lines) = pair(&g.lines, lrc_timed) {
                        return Some((
                            result(
                                "ok",
                                true,
                                lines,
                                "الكلمات من Genius • التوقيت من LRCLIB",
                                &g.url,
                                "genius",
                            ),
                            86,
                            false,
                        ));
                    }
                }
            }
            return Some((
                result(
                    "ok",
                    true,
                    lrc_timed.to_vec(),
                    "الكلمات والتوقيت من LRCLIB",
                    "",
                    "lrclib",
                ),
                85,
                genius_pending,
            ));
        }
        return Some((
            result(
                "ok",
                true,
                lrc_timed.to_vec(),
                "الكلمات والتوقيت من LRCLIB",
                "",
                "lrclib",
            ),
            85,
            false,
        ));
    }
    // No timed hit: plain/proportional answers. LRCLIB outranks Genius
    // (it is first in the order), but a Genius answer that lands first is
    // shown rather than waiting out a hang - PLAIN_GRACE bounds the wait.
    if let Some(plain) = lrc.and_then(|l| l.plain.as_ref()) {
        return Some((
            result(
                "ok",
                false,
                proportional(plain, dur),
                "الكلمات من LRCLIB • مزامنة تقريبية",
                "",
                "lrclib",
            ),
            60,
            false,
        ));
    }
    if let Some(g) = genius {
        return Some((
            result(
                "ok",
                false,
                proportional(&g.lines, dur),
                "الكلمات من Genius • مزامنة تقريبية",
                &g.url,
                "genius",
            ),
            55,
            r.lrc.is_none(),
        ));
    }
    None
}

/// Pure race decision, unit-tested: stop when everything resolved, the
/// deadline hit, a synced hit has nothing higher pending, or a plain
/// answer has waited PLAIN_GRACE for the other source.
fn race_decide(
    best_rank: Option<u8>,
    higher_pending: bool,
    since_first_any: Option<Duration>,
    all_resolved: bool,
    deadline_hit: bool,
) -> bool {
    if all_resolved || deadline_hit {
        return true;
    }
    match best_rank {
        None => false,
        Some(rank) if rank >= 85 => !higher_pending,
        Some(_) => !higher_pending || since_first_any.map_or(false, |d| d >= PLAIN_GRACE),
    }
}

fn fetch_inner(title: &str, artist: &str, dur: f64) -> Value {
    let arabic_track = has_arabic(title) || has_arabic(artist);
    let (tx, rx) = std::sync::mpsc::channel::<Cand>();
    {
        let (tx, t, a) = (tx.clone(), title.to_string(), artist.to_string());
        std::thread::spawn(move || {
            let _ = tx.send(Cand::Lrc(lrclib(&t, &a, dur)));
        });
    }
    let start = Instant::now();
    let mut race = Race::default();
    let mut first_any: Option<Instant> = None;
    loop {
        let best = best_so_far(&race, arabic_track, dur);
        if best.is_some() {
            first_any.get_or_insert_with(Instant::now);
        }
        if !race.genius_spawned && race.genius_worth_it(arabic_track) {
            race.genius_spawned = true;
            let (tx, t, a) = (tx.clone(), title.to_string(), artist.to_string());
            std::thread::spawn(move || {
                let _ = tx.send(Cand::Genius(genius(&t, &a)));
            });
        }
        let deadline_hit = start.elapsed() >= RACE_DEADLINE;
        if race_decide(
            best.as_ref().map(|(_, rank, _)| *rank),
            best.as_ref().map_or(false, |(_, _, higher)| *higher),
            first_any.map(|t| t.elapsed()),
            race.all_resolved(),
            deadline_hit,
        ) {
            if let Some((value, _, _)) = best {
                return value;
            }
            if race.instrumental() {
                return result("instrumental", false, Vec::new(), "", "", "");
            }
            return result("not-found", false, Vec::new(), "", "", "");
        }
        let mut wait = RACE_DEADLINE.saturating_sub(start.elapsed());
        if let Some(t) = first_any {
            wait = wait.min(
                PLAIN_GRACE
                    .saturating_sub(t.elapsed())
                    .max(Duration::from_millis(1)),
            );
        }
        match rx.recv_timeout(wait.max(Duration::from_millis(1))) {
            Ok(Cand::Lrc(v)) => race.lrc = Some(v),
            Ok(Cand::Genius(v)) => race.genius = Some(v),
            Err(_) => {} // timeout: loop re-decides (grace/deadline)
        }
    }
}

// Result / line types
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct Line {
    t: Option<f64>,
    text: String,
}

#[derive(Clone)]
struct TextHit {
    lines: Vec<String>,
    url: String,
}

struct TimedHit {
    timed: Vec<Line>,
    plain: Option<Vec<String>>,
    instrumental: bool,
}

fn result(
    status: &str,
    synced: bool,
    lines: Vec<Line>,
    attribution: &str,
    url: &str,
    source: &str,
) -> Value {
    json!({
        "status": status,
        "synced": synced,
        "lines": lines.iter().map(|l| json!({ "t": l.t, "text": l.text })).collect::<Vec<_>>(),
        "attribution": attribution,
        "url": url,
        "source": source,
    })
}

/// Text lines spread evenly across the duration. With no known duration the
/// times are null and the UI lists the lines without a moving highlight.
fn proportional(text: &[String], dur: f64) -> Vec<Line> {
    let n = text.len().max(1) as f64;
    text.iter()
        .enumerate()
        .map(|(i, s)| Line {
            t: if dur > 0.0 {
                Some(dur * i as f64 / n)
            } else {
                None
            },
            text: s.clone(),
        })
        .collect()
}

/// Put text lines onto timed lines, by position, only when the counts are
/// close enough that position-mapping cannot drift a verse out of place:
/// within max(3, 20% of the larger count). None = do not pair.
fn pair(text: &[String], timed: &[Line]) -> Option<Vec<Line>> {
    if text.is_empty() || timed.is_empty() {
        return None;
    }
    let (a, b) = (text.len(), timed.len());
    let slack = (a.max(b) as f64 * 0.2).ceil() as usize;
    if a.abs_diff(b) > slack.max(3) {
        return None;
    }
    let mut out = Vec::with_capacity(a);
    let mut last = 0.0f64;
    for (i, s) in text.iter().enumerate() {
        let j = if a == 1 || b == 1 {
            0
        } else {
            (i as f64 * (b - 1) as f64 / (a - 1) as f64).round() as usize
        };
        let t = timed[j.min(b - 1)].t.unwrap_or(last).max(last);
        last = t;
        out.push(Line {
            t: Some(t),
            text: s.clone(),
        });
    }
    Some(out)
}

// ---------------------------------------------------------------------------
// Cache (memory + disk, last 50 tracks, 7-day TTL)
// ---------------------------------------------------------------------------

type CacheEntry = (String, Value, i64); // key, payload, unix seconds stored

fn cache() -> &'static Mutex<VecDeque<CacheEntry>> {
    static CACHE: OnceLock<Mutex<VecDeque<CacheEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(disk_cache_load()))
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn cache_fresh(at: i64, now: i64) -> bool {
    at > 0 && now >= at && now - at < CACHE_TTL_SECS
}

/// lyrics-cache.json in the data folder:
/// {v: CACHE_VERSION, entries:[[key, at, payload], ...]}. A file without
/// the current version (entries may hold lyrics from removed sources), and
/// corrupt/stale entries, are dropped, never fatal.
fn disk_cache_load() -> VecDeque<CacheEntry> {
    let store = nova_core::settings::Store::new(nova_core::settings::dir());
    let Some(v) = store.load("lyrics-cache.json") else {
        return VecDeque::new();
    };
    if v.get("v").and_then(Value::as_i64) != Some(CACHE_VERSION) {
        return VecDeque::new();
    }
    let now = now_secs();
    let mut out: VecDeque<CacheEntry> = VecDeque::new();
    if let Some(entries) = v.get("entries").and_then(Value::as_array) {
        for e in entries {
            let (Some(key), Some(at), Some(payload)) = (
                e.get(0).and_then(Value::as_str),
                e.get(1).and_then(Value::as_i64),
                e.get(2),
            ) else {
                continue;
            };
            if cache_fresh(at, now)
                && (payload["status"] == "ok" || payload["status"] == "instrumental")
            {
                out.retain(|(k, _, _)| k != key);
                out.push_back((key.to_string(), payload.clone(), at));
            }
        }
    }
    while out.len() > CACHE_CAP {
        out.pop_front();
    }
    out
}

fn disk_cache_save(entries: &VecDeque<CacheEntry>) {
    let store = nova_core::settings::Store::new(nova_core::settings::dir());
    let v = json!({
        "v": CACHE_VERSION,
        "entries": entries.iter().map(|(k, payload, at)| json!([k, at, payload])).collect::<Vec<_>>()
    });
    let _ = store.save("lyrics-cache.json", &v);
}

fn cache_get(key: &str) -> Option<Value> {
    let mut c = cache().lock().unwrap_or_else(|e| e.into_inner());
    let pos = c.iter().position(|(k, _, _)| k == key)?;
    let entry = c.remove(pos)?;
    if !cache_fresh(entry.2, now_secs()) {
        return None; // stale: dropped, caller refetches
    }
    let value = entry.1.clone();
    c.push_back(entry); // most-recently-used at the back
    Some(value)
}

fn cache_put(key: String, value: Value) {
    let snapshot = {
        let mut c = cache().lock().unwrap_or_else(|e| e.into_inner());
        c.retain(|(k, _, _)| k != &key);
        c.push_back((key, value, now_secs()));
        while c.len() > CACHE_CAP {
            c.pop_front();
        }
        c.clone()
    };
    disk_cache_save(&snapshot);
}

// ---------------------------------------------------------------------------
// Throttling + HTTP
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Throttling + HTTP
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Source {
    LrcLib,
    Genius,
}

impl Source {
    fn interval(self) -> Duration {
        Duration::from_millis(2200)
    }
    fn ua(self) -> &'static str {
        // Descriptive for LRCLIB; Genius is scraped with a browser UA or
        // it answers 403.
        match self {
            Source::LrcLib => "User-Agent: AstroIsland/1.0 (desktop lyrics; +https://lrclib.net)\r\n",
            Source::Genius => {
                "User-Agent: Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0 Safari/537.36\r\n"
            }
        }
    }
}

#[derive(Default)]
struct Gate {
    last: Option<Instant>,
    cooldown_until: Option<Instant>,
}

fn gates() -> &'static [Mutex<Gate>; 2] {
    // One lock per source, held across the throttle sleep so two worker
    // threads cannot both slip through the same interval.
    static GATES: OnceLock<[Mutex<Gate>; 2]> = OnceLock::new();
    GATES.get_or_init(|| std::array::from_fn(|_| Mutex::new(Gate::default())))
}

/// Wait out this source's minimum interval; false when it is in a 429
/// cooldown and must be skipped. The lock is held across the sleep so two
/// worker threads cannot both slip through the same interval.
fn gate(source: Source) -> bool {
    let mut g = gates()[source as usize]
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let gate = &mut *g;
    let now = Instant::now();
    if let Some(until) = gate.cooldown_until {
        if now < until {
            return false;
        }
        gate.cooldown_until = None;
    }
    if let Some(last) = gate.last {
        let wait = source.interval().saturating_sub(last.elapsed());
        if !wait.is_zero() {
            std::thread::sleep(wait);
        }
    }
    gate.last = Some(Instant::now());
    true
}

fn arm_cooldown(source: Source) {
    let mut g = gates()[source as usize]
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    g.cooldown_until = Some(Instant::now() + COOLDOWN);
}

/// How long a call to this source would wait in its gate right now
/// (cooldown counts as effectively forever). Lets the translation race skip
/// a source whose throttle wait alone would blow its budget.
fn gate_wait(source: Source) -> Duration {
    let g = gates()[source as usize]
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(until) = g.cooldown_until {
        if Instant::now() < until {
            return Duration::from_secs(3600);
        }
    }
    match g.last {
        Some(last) => source.interval().saturating_sub(last.elapsed()),
        None => Duration::ZERO,
    }
}

/// One GET through the gate, body capped. None on cooldown, 429 (which arms
/// the cooldown), any non-2xx, timeout, or an over-cap body: every source
/// treats all of those the same way, as a miss.
fn http_get(source: Source, url: &str, cap: usize) -> Option<String> {
    http_get_timeout(source, url, cap, TIMEOUT_MS)
}

fn http_get_timeout(source: Source, url: &str, cap: usize, timeout_ms: i32) -> Option<String> {
    if !gate(source) {
        return None;
    }
    let headers = format!("{}Accept: */*\r\n", source.ua());
    let resp =
        nova_core::http::request_progress("GET", url, &headers, None, timeout_ms, &mut |got, _| {
            got <= cap
        })
        .ok()?;
    if resp.status == 429 {
        arm_cooldown(source);
        return None;
    }
    if !resp.ok() {
        return None;
    }
    Some(resp.text())
}

fn http_json(source: Source, url: &str) -> Option<Value> {
    serde_json::from_str(&http_get(source, url, 1_000_000)?).ok()
}

fn enc(s: &str) -> String {
    nova_core::http::encode_component(s)
}

// ---------------------------------------------------------------------------
// 1. LRCLIB
// ---------------------------------------------------------------------------

fn lrclib(title: &str, artist: &str, dur: f64) -> Option<TimedHit> {
    // Exact get first; then search (artist+title, then title-only), which
    // finds rows the exact get misses over spelling: أهواك is in LRCLIB
    // under "Abdel Haleem Hafiz", unreachable by an Arabic-script get.
    let mut url = format!(
        "https://lrclib.net/api/get?artist_name={}&track_name={}",
        enc(artist),
        enc(title)
    );
    if dur > 0.0 {
        url.push_str(&format!("&duration={}", dur.round() as i64));
    }
    if let Some(body) = http_json(Source::LrcLib, &url) {
        if let Some(hit) = lrclib_hit(&body) {
            return Some(hit);
        }
    }
    // One search fallback: title-only when the artist is Arabic-script
    // (artist_name in Arabic matches nothing there), else artist+title.
    lrclib_search(title, artist, dur, has_arabic(artist))
}

fn lrclib_hit(body: &Value) -> Option<TimedHit> {
    let timed = body
        .get("syncedLyrics")
        .and_then(Value::as_str)
        .map(parse_lrc)
        .unwrap_or_default();
    let plain = body
        .get("plainLyrics")
        .and_then(Value::as_str)
        .map(plain_lines)
        .filter(|l| !l.is_empty());
    if timed.is_empty()
        && plain.is_none()
        && body.get("instrumental").and_then(Value::as_bool) != Some(true)
    {
        return None;
    }
    Some(TimedHit {
        timed,
        plain,
        instrumental: body
            .get("instrumental")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

fn lrclib_search(title: &str, artist: &str, dur: f64, title_only: bool) -> Option<TimedHit> {
    let mut url = format!("https://lrclib.net/api/search?track_name={}", enc(title));
    if !title_only && !artist.is_empty() {
        url.push_str(&format!("&artist_name={}", enc(artist)));
    }
    let body = http_json(Source::LrcLib, &url)?;
    let rows = body.as_array()?;
    let mut best: Option<(f64, bool, f64, &Value)> = None;
    for r in rows {
        let track = r.get("trackName").and_then(Value::as_str).unwrap_or("");
        let bare = track.rsplit_once(" - ").map(|(_, t)| t).unwrap_or(track);
        // "تملي معاك (Tamally Maak)" style rows: compare the part before a
        // bracket too.
        let unbracketed = bare.split(['(', '[']).next().unwrap_or(bare);
        let sim = similarity(title, track)
            .max(similarity(title, bare))
            .max(similarity(title, unbracketed));
        if sim < 0.8 {
            continue;
        }
        let row_artist = r.get("artistName").and_then(Value::as_str).unwrap_or("");
        let agrees = artist_agrees(artist, row_artist);
        if agrees == Some(false) {
            continue;
        }
        let row_dur = r.get("duration").and_then(Value::as_f64).unwrap_or(0.0);
        let diff = if dur > 0.0 && row_dur > 0.0 {
            (row_dur - dur).abs()
        } else {
            f64::MAX
        };
        if dur > 0.0 && row_dur > 0.0 && diff > 5.0 {
            continue;
        }
        let better = match &best {
            None => true,
            Some((bs, ba, bd, _)) => {
                sim > *bs
                    || (sim == *bs && agrees == Some(true) && !ba)
                    || (sim == *bs && (agrees == Some(true)) == *ba && diff < *bd)
            }
        };
        if better {
            best = Some((sim, agrees == Some(true), diff, r));
        }
    }
    lrclib_hit(best?.3)
}

// ---------------------------------------------------------------------------
// 2. Genius (text only; 403 from some networks, which is just a miss)
// ---------------------------------------------------------------------------

fn genius(title: &str, artist: &str) -> Option<TextHit> {
    let q = if artist.is_empty() {
        title.to_string()
    } else {
        format!("{artist} {title}")
    };
    let mut best: Option<(f64, String)> = None;
    for (t, _a, page) in genius_search(&q) {
        let sim = similarity(title, &t);
        if sim < 0.6 {
            continue;
        }
        if best.as_ref().map_or(true, |(bs, _)| sim > *bs) {
            best = Some((sim, page));
        }
    }
    let (_, page_url) = best?;
    let lines = genius_page(&page_url)?;
    Some(TextHit {
        lines,
        url: page_url,
    })
}

/// Genius search hits as (title, primary artist, page url).
fn genius_search(q: &str) -> Vec<(String, String, String)> {
    let url = format!("https://genius.com/api/search/multi?q={}", enc(q));
    let Some(body) = http_json(Source::Genius, &url) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let Some(sections) = body
        .get("response")
        .and_then(|r| r.get("sections"))
        .and_then(Value::as_array)
    else {
        return out;
    };
    for section in sections {
        let Some(hits) = section.get("hits").and_then(Value::as_array) else {
            continue;
        };
        for hit in hits {
            let Some(r) = hit.get("result") else { continue };
            let Some(page) = r
                .get("url")
                .and_then(Value::as_str)
                .filter(|u| u.starts_with("https://genius.com/"))
            else {
                continue;
            };
            let artist = r
                .get("primary_artist")
                .and_then(|a| a.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            out.push((
                r.get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                artist,
                page.to_string(),
            ));
        }
    }
    out
}

/// Lyric lines from a Genius song page; section headers dropped.
fn genius_page(page_url: &str) -> Option<Vec<String>> {
    let html = http_get(Source::Genius, page_url, 1_000_000)?;
    let mut lines = Vec::new();
    let mut rest = html.as_str();
    while let Some(pos) = rest.find("data-lyrics-container") {
        let after = &rest[pos..];
        let Some(open_end) = after.find('>') else {
            break;
        };
        let Some((inner, consumed)) = div_body(&after[open_end + 1..]) else {
            break;
        };
        lines.extend(html_to_lines(&inner));
        rest = &after[open_end + 1 + consumed..];
    }
    lines.retain(|l| !(l.starts_with('[') && l.ends_with(']')));
    if lines.len() < 2 {
        return None;
    }
    Some(lines)
}

// ---------------------------------------------------------------------------
// Track identification
// ---------------------------------------------------------------------------

/// Clean a player-reported title/artist: strip "(Official Video)"-style
/// suffixes, bracketed tags, feat. credits, leading track numbers and the
/// YouTube "- Topic" artist suffix; split "Artist - Title" when the player

fn clean_track(title: &str, artist: &str) -> (String, String) {
    let mut artist = artist.trim().trim_end_matches("- Topic").trim().to_string();
    let mut title = title.trim().to_string();
    if artist.is_empty() {
        if let Some((a, t)) = title.split_once(" - ") {
            if !a.trim().is_empty() && !t.trim().is_empty() {
                artist = a.trim().to_string();
                title = t.trim().to_string();
            }
        }
    }
    // Leading track number: "03. Title", "03 - Title"
    let stripped = title.trim_start_matches(|c: char| c.is_ascii_digit());
    if stripped.len() < title.len() {
        let rest = stripped.trim_start_matches(['.', '-', ' ']);
        if !rest.is_empty() {
            title = rest.to_string();
        }
    }
    // Bracketed groups that are packaging, not title: (Official Audio),
    // [Lyrics], (Video)… A bracket with none of those words stays.
    const NOISE: &[&str] = &[
        "official",
        "video",
        "audio",
        "lyrics",
        "lyric",
        "visualizer",
        "remaster",
        "remix",
        "live",
        "radio edit",
        "extended",
        "sped up",
        "slowed",
        "hd",
        "4k",
        "mv",
        "ريمكس",
        "مباشر",
        "حفلة",
        "كلمات",
    ];
    for (open, close) in [('(', ')'), ('[', ']')] {
        // Scan every bracket group: a title bracket first ("Song (Part 2)
        // [Official Video]") must not shield the packaging after it.
        let mut from = 0usize;
        loop {
            let Some(rel) = title[from..].find(open) else {
                break;
            };
            let start = from + rel;
            let Some(end_rel) = title[start..].find(close) else {
                break;
            };
            let inside = title[start + 1..start + end_rel].to_lowercase();
            if NOISE.iter().any(|w| inside.contains(w)) {
                title.replace_range(start..=start + end_rel, " ");
                from = start;
            } else {
                from = start + end_rel + 1;
            }
        }
    }
    // Trailing packaging after a dash: "Song - Remix", "Song - Live at …",
    // "Song - Remastered 2011". Only when what follows is packaging, so a
    // real subtitle survives.
    if let Some((head, tail)) = title.rsplit_once(" - ") {
        let tail_l = tail.to_lowercase();
        const TAIL_NOISE: &[&str] = &[
            "remix",
            "live",
            "remaster",
            "radio edit",
            "extended",
            "sped up",
            "slowed",
            "official",
            "ريمكس",
            "مباشر",
        ];
        if !head.trim().is_empty() && TAIL_NOISE.iter().any(|w| tail_l.starts_with(w)) {
            title = head.trim().to_string();
        }
    }
    // feat. credits, in either field, run to the end.
    for field in [&mut title, &mut artist] {
        let lower = field.to_ascii_lowercase();
        for marker in [" feat.", " feat ", " ft.", " featuring "] {
            if let Some(pos) = lower.find(marker) {
                field.truncate(pos);
                break;
            }
        }
        *field = field.split_whitespace().collect::<Vec<_>>().join(" ");
    }
    (title, artist)
}

fn has_arabic(s: &str) -> bool {
    s.chars().any(|c| {
        matches!(c as u32, 0x0600..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF)
    })
}

/// Fold Arabic spelling variants so تملي/تملى and hamza forms compare equal,
/// and strip vowel marks and tatweel.
fn fold(s: &str) -> String {
    s.chars()
        .filter_map(|c| match c {
            // tatweel, harakat, superscript alef, Qur'anic annotation marks
            '\u{0640}' | '\u{064B}'..='\u{065F}' | '\u{0670}' | '\u{06D6}'..='\u{06ED}' => None,
            'أ' | 'إ' | 'آ' | 'ٱ' => Some('ا'), // hamza/alef variants, wasla
            'ة' | 'ۃ' => Some('ه'),
            'ى' | 'ے' => Some('ي'),
            'ؤ' => Some('و'),
            'ئ' => Some('ي'),
            'ء' => None, // standalone hamza is spelled inconsistently
            '٠'..='٩' => Some(char::from_digit(c as u32 - 0x660, 10).unwrap_or(c)),
            _ => Some(c),
        })
        .collect()
}

/// Transliteration fold for Latin spellings of Arabic titles/artists:
/// apostrophes dropped (Ma'ak -> maak), doubled letters collapsed
/// (Tamally -> tamali, maak -> mak; y/i unified), common digraphs unified (kh->x is too
/// lossy; only ph->f, ou->u, ee->i, oo->u). Comparison only, never display
/// or cache keys, so collisions can only raise a similarity score that the
/// duration/artist guards still have to pass.
fn translit_fold(s: &str) -> String {
    let n = normalise(&s.replace('\'', ""));
    let mut out = String::with_capacity(n.len());
    let mut prev = '\0';
    for c in n.chars() {
        if c == prev && c.is_ascii_alphabetic() {
            continue;
        }
        out.push(c);
        prev = c;
    }
    out.replace('y', "i")
        .replace("ph", "f")
        .replace("ou", "u")
        .replace("ee", "i")
        .replace("oo", "u")
}

/// Famous Arabic artists under their Latin spellings, so an Arabic-script
/// artist can be checked against a Latin-script result row (and the other
/// way round) instead of skipping the artist check entirely - skipping it
/// is how a same-title cover by somebody else wins. Small and explicit on
/// purpose; an artist not listed here keeps the old cross-script behaviour.
fn artist_aliases(artist: &str) -> &'static [&'static str] {
    match normalise(artist).as_str() {
        "عمرو دياب" => &["amr diab", "amro diab"],
        "عبد الحليم حافظ" | "عبد الحليم" => &[
            "abdel halim hafez",
            "abdel haleem hafiz",
            "abd el halim hafez",
            "abdelhalim hafez",
        ],
        "ام كلثوم" => &["umm kulthum", "oum kalthoum", "om kalthoum", "um kalthoum"],
        "فيروز" => &["fairuz", "fayrouz", "fairouz"],
        "محمد عبد الوهاب" => &["mohamed abdel wahab", "mohammed abd el wahab"],
        "مياده الحناوي" => &["mayada el hennawy", "mayada al henawy"],
        "ورده" => &["warda"],
        "نجاه الصغيره" => &["najat al saghira", "nagat el saghira"],
        "فريد الاطرش" => &["farid al atrash", "farid el atrache"],
        "شاديه" => &["shadia", "shadiya"],
        "صباح" => &["sabah"],
        "تامر حسني" => &["tamer hosny", "tamer husny"],
        "اليسا" => &["elissa"],
        "نانسي عجرم" => &["nancy ajram"],
        "كاظم الساهر" => &["kadim al sahir", "kazem al saher"],
        "ماجد المهندس" => &["majid al mohandis"],
        "حسين الجسمي" => &["hussain al jassmi", "hussein al jasmi"],
        "شيرين عبد الوهاب" | "شيرين" => &["sherine", "shereen"],
        "انغام" => &["angham"],
        "اصاله" => &["assala", "asala"],
        "محمد منير" => &["mohamed mounir", "mohammed mounir"],
        "هاني شاكر" => &["hany shaker", "hani shaker"],
        "حكيم" => &["hakim"],
        "علي الحجار" => &["ali el haggar"],
        "مدحت صالح" => &["medhat saleh"],
        "راغب علامه" => &["ragheb alama"],
        "وائل كفوري" => &["wael kfoury"],
        "جورج وسوف" => &["george wassouf"],
        "ملحم بركات" => &["melhem barakat"],
        "زياد الرحباني" => &["ziad rahbani"],
        "مارسيل خليفه" => &["marcel khalife"],
        _ => &[],
    }
}

/// Artist agreement for a result row: Some(true/false) when it can be
/// judged (same script, or a known alias), None when cross-script and
/// unknown - the caller then leans on title + duration alone.
fn artist_agrees(artist: &str, row_artist: &str) -> Option<bool> {
    if artist.is_empty() || row_artist.is_empty() {
        return None;
    }
    if has_arabic(artist) == has_arabic(row_artist) {
        return Some(similarity(artist, row_artist) >= 0.4);
    }
    let aliases = artist_aliases(artist);
    if aliases.is_empty() {
        return None;
    }
    Some(
        aliases.iter().any(|a| {
            similarity(a, row_artist) >= 0.6 || translit_fold(a) == translit_fold(row_artist)
        }),
    )
}

/// Lowercase, folded, punctuation to spaces, whitespace collapsed: the form
/// titles/artists are compared and cache-keyed in.
fn normalise(s: &str) -> String {
    fold(&s.to_lowercase())
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// 1.0 exact (normalised, or transliteration-folded: Tamally Maak ==
/// Tamali Ma'ak), 0.8 one contains the other, else token Jaccard.
fn similarity(a: &str, b: &str) -> f64 {
    // Fold transliteration from the originals: normalise turns Ma'ak's
    // apostrophe into a space before the fold could drop it.
    let (ta0, tb0) = (translit_fold(a), translit_fold(b));
    let (a, b) = (normalise(a), normalise(b));
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    if !ta0.is_empty() && ta0 == tb0 {
        return 1.0;
    }
    if a.contains(&b) || b.contains(&a) {
        return 0.8;
    }
    let ta: Vec<&str> = a.split_whitespace().collect();
    let tb: Vec<&str> = b.split_whitespace().collect();
    let shared = ta.iter().filter(|t| tb.contains(t)).count();
    let union = ta.len() + tb.len() - shared;
    if union == 0 {
        0.0
    } else {
        shared as f64 / union as f64
    }
}

// ---------------------------------------------------------------------------
// LRC / plain text
// ---------------------------------------------------------------------------

/// Parse LRC: [mm:ss.xx] tags (several per line allowed), metadata tags
/// ([ar:], [ti:], [length:]…) skipped, [offset:±ms] applied. Lines with no
/// text are dropped; result sorted by time.
fn parse_lrc(lrc: &str) -> Vec<Line> {
    let mut offset = 0.0f64;
    let mut out: Vec<Line> = Vec::new();
    for raw in lrc.lines() {
        let mut rest = raw.trim();
        let mut times = Vec::new();
        while rest.starts_with('[') {
            let Some(end) = rest.find(']') else { break };
            let tag = &rest[1..end];
            if let Some(t) = parse_lrc_time(tag) {
                times.push(t);
            } else if let Some(ms) = tag.strip_prefix("offset:") {
                if let Ok(ms) = ms.trim().parse::<f64>() {
                    offset = ms / 1000.0;
                }
            }
            rest = rest[end + 1..].trim_start();
        }
        let text = rest.trim();
        if text.is_empty() {
            continue;
        }
        for t in times {
            out.push(Line {
                t: Some((t + offset).max(0.0)),
                text: text.to_string(),
            });
        }
    }
    out.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
    out
}

fn parse_lrc_time(tag: &str) -> Option<f64> {
    let (mm, rest) = tag.split_once(':')?;
    if mm.is_empty() || !mm.bytes().all(|b| b.is_ascii_digit()) {
        return None; // a metadata tag, not a time
    }
    let secs: f64 = rest.parse().ok()?;
    Some(mm.parse::<f64>().ok()? * 60.0 + secs)
}

fn plain_lines(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

// ---------------------------------------------------------------------------
// HTML bits (Genius): deliberately small and fail-soft
// ---------------------------------------------------------------------------

fn div_body(html: &str) -> Option<(&str, usize)> {
    let mut depth = 1usize;
    let mut i = 0usize;
    let bytes = html.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'<' {
            let tail = &html[i..];
            if tail.starts_with("</div") {
                depth -= 1;
                if depth == 0 {
                    let close_end = tail.find('>')? + 1;
                    return Some((&html[..i], i + close_end));
                }
                i += 5;
                continue;
            }
            if tail.starts_with("<div")
                && matches!(tail.as_bytes().get(4), Some(b' ' | b'>' | b'\t' | b'\n'))
            {
                depth += 1;
                i += 4;
                continue;
            }
        }
        i += 1;
    }
    None
}

/// HTML fragment to text lines: <br>/</p>/</div>/</li> break lines, script and
/// style blocks dropped, other tags stripped, entities decoded.
fn html_to_lines(html: &str) -> Vec<String> {
    let mut text = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(lt) = rest.find('<') {
        text.push_str(&rest[..lt]);
        let tag = &rest[lt..];
        let Some(gt) = tag.find('>') else { break };
        let name: String = tag[1..gt]
            .trim_start_matches('/')
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
            .to_lowercase();
        let closing = tag.starts_with("</");
        rest = &tag[gt + 1..];
        match name.as_str() {
            "script" | "style" if !closing => {
                let close = format!("</{name}");
                match find_ci(rest, &close) {
                    Some(p) => rest = &rest[p..],
                    None => rest = "",
                }
            }
            "br" => text.push('\n'),
            "p" | "div" | "li" if closing => text.push('\n'),
            _ => {}
        }
    }
    text.push_str(rest);
    plain_lines(&decode_entities(&text))
}

/// ASCII case-insensitive substring search (byte index into `hay`).
fn find_ci(hay: &str, needle: &str) -> Option<usize> {
    hay.as_bytes()
        .windows(needle.len())
        .position(|w| w.eq_ignore_ascii_case(needle.as_bytes()))
}

fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let tail = &rest[amp..];
        let Some(semi) = tail.find(';').filter(|&i| i <= 10) else {
            out.push('&');
            rest = &tail[1..];
            continue;
        };
        let entity = &tail[1..semi];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" | "#39" => Some('\''),
            "nbsp" => Some(' '),
            _ => entity
                .strip_prefix("#x")
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| entity.strip_prefix('#').and_then(|d| d.parse::<u32>().ok()))
                .and_then(char::from_u32),
        };
        match decoded {
            Some(c) => {
                out.push(c);
                rest = &tail[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

// ---------------------------------------------------------------------------
// Published translation variant (Arabic <-> English)
// ---------------------------------------------------------------------------
//
// LRCLIB exposes no translation field (checked live), and Genius is the
// source that publishes translations as their own pages ("Genius English
// Translations" / "Genius Arabic Translations"). So a translation is
// accepted only when Genius itself
// labels it one - explicit marker in the result title or artist - the base
// title matches, and the fetched text really is in the target language.
// A transliteration (Arabic song in Latin letters) is not a translation,
// an alternate-language song by the same artist is not a translation, and
// nothing is machine-translated here: no published translation = null, and
// the UI says so plainly.

fn text_lang(text: &str) -> &'static str {
    let (mut ar, mut lat) = (0usize, 0usize);
    for c in text.chars() {
        if has_arabic(&c.to_string()) {
            ar += 1;
        } else if c.is_ascii_alphabetic() {
            lat += 1;
        }
    }
    if ar == 0 && lat == 0 {
        "other"
    } else if ar >= lat {
        "ar"
    } else {
        "en"
    }
}

/// The song's language: Arabic title/artist decides it (the found text may
/// be a transliteration); otherwise the lyric text's majority script.
fn song_lang(title: &str, artist: &str, lines: &[Line]) -> &'static str {
    if has_arabic(title) || has_arabic(artist) {
        return "ar";
    }
    let joined: String = lines
        .iter()
        .map(|l| l.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    text_lang(&joined)
}

fn lines_from_value(v: &Value) -> Vec<Line> {
    v.get("lines")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .map(|l| Line {
                    t: l.get("t").and_then(Value::as_f64),
                    text: l
                        .get("text")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Explicit translation marker for the target language, in a result's title
/// or artist. Returns the title with the marker stripped, for base matching.
fn translation_base(result_title: &str, result_artist: &str, target: &str) -> Option<String> {
    let title_l = result_title.to_lowercase();
    let artist_l = result_artist.to_lowercase();
    let markers: &[&str] = if target == "en" {
        &["english translation", "genius english translations"]
    } else {
        &["arabic translation", "genius arabic translations", "ترجمة"]
    };
    let in_title = markers.iter().any(|m| title_l.contains(m));
    let in_artist = markers.iter().any(|m| artist_l.contains(m));
    if !in_title && !in_artist {
        return None;
    }
    // Strip marker phrases and brackets so the base title can be compared.
    let mut base = title_l;
    for m in [
        "(english translation)",
        "english translation",
        "(arabic translation)",
        "arabic translation",
        "ترجمة",
        "()",
        "[]",
        "-",
    ] {
        base = base.replace(m, " ");
    }
    Some(base.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// Accept a candidate translation row: explicit marker, base title matches
/// the track, and (checked by the caller on fetched text) target language.
fn translation_accept(
    result_title: &str,
    result_artist: &str,
    base_title: &str,
    target: &str,
) -> bool {
    let Some(base) = translation_base(result_title, result_artist, target) else {
        return false;
    };
    !base.is_empty() && similarity(base_title, &base) >= 0.6
}

fn target_lang_ok(lines: &[String], target: &str) -> bool {
    if lines.len() < 2 {
        return false;
    }
    text_lang(&lines.join(" ")) == target
}

fn translation_value(
    text: Vec<String>,
    original: &[Line],
    dur: f64,
    attribution: &str,
    url: &str,
    source: &str,
    target: &str,
) -> Value {
    let (lines, synced) = match pair(&text, original) {
        Some(l) => (l, true),
        None => (proportional(&text, dur), false),
    };
    let attribution = if synced {
        attribution.to_string()
    } else {
        format!("{attribution} • مزامنة تقريبية")
    };
    json!({
        "lines": lines.iter().map(|l| json!({ "t": l.t, "text": l.text })).collect::<Vec<_>>(),
        "attribution": attribution,
        "url": url,
        "source": source,
        "lang": target,
        "kind": "published-translation",
        "synced": synced,
    })
}

fn genius_translation(
    title: &str,
    artist: &str,
    target: &str,
    original: &[Line],
    dur: f64,
) -> Option<Value> {
    let label = if target == "en" {
        "English translation"
    } else {
        "Arabic translation"
    };
    let q = format!("{artist} {title} {label}");
    for (t, a, page) in genius_search(&q) {
        if !translation_accept(&t, &a, title, target) {
            continue;
        }
        let lines = genius_page(&page)?;
        if !target_lang_ok(&lines, target) {
            return None;
        }
        return Some(translation_value(
            lines,
            original,
            dur,
            "ترجمة منشورة من Genius",
            &page,
            "genius",
            target,
        ));
    }
    None
}

/// Attach lang/kind and, for an ok result in Arabic or English, a published
/// Genius translation into the other language when one is explicitly
/// labelled as such. Bounded by TRANSLATION_BUDGET; the whole payload
/// (both variants) is what the cache stores, so switching language in the
/// view never refetches.
fn attach_translation(out: &mut Value, title: &str, artist: &str, dur: f64) {
    let original = lines_from_value(out);
    let lang = song_lang(title, artist, &original);
    out["lang"] = json!(lang);
    out["kind"] = json!("original");
    out["translation"] = Value::Null;
    if out["status"] != "ok" || lang == "other" {
        return;
    }
    let target = if lang == "ar" { "en" } else { "ar" };
    // Skip when the Genius gate alone would eat the budget (it was probably
    // just used for the original); the original's first line is never held
    // up long for the other language.
    if gate_wait(Source::Genius) >= TRANSLATION_BUDGET {
        return;
    }
    let (tx, rx) = std::sync::mpsc::channel::<Option<Value>>();
    let (t, a) = (title.to_string(), artist.to_string());
    std::thread::spawn(move || {
        let _ = tx.send(genius_translation(&t, &a, target, &original, dur));
    });
    if let Ok(Some(t)) = rx.recv_timeout(TRANSLATION_BUDGET) {
        out["translation"] = t;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lrc_metadata_skipped_and_multi_tag() {
        let lrc = "[ar:Ed Sheeran]\n[ti:Shape of You]\n[length:03:53]\n[re:LRCLIB]\n\
                   [00:09.63]The club isn't the best place\n[00:11.88][01:11.88]So the bar is where I go\n\
                   [00:14.63]\nnot a lyric line\n";
        let lines = parse_lrc(lrc);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].t, Some(9.63));
        assert_eq!(lines[1].text, "So the bar is where I go");
        assert_eq!(lines[2].t, Some(71.88));
    }

    #[test]
    fn lrc_offset_applied() {
        let lines = parse_lrc("[offset:+500]\n[00:10.00]hello\n");
        assert_eq!(lines[0].t, Some(10.5));
    }

    #[test]
    fn normalise_folds_arabic() {
        assert_eq!(normalise("تملى معاك!"), normalise("تملي معاك"));
        assert_eq!(normalise("أغنيةٌ"), "اغنيه");
        assert_eq!(normalise("Shape  of—You"), "shape of you");
    }

    #[test]
    fn similarity_scores() {
        assert_eq!(similarity("تملي معاك", "تملى معاك"), 1.0);
        assert_eq!(similarity("Shape of You", "Ed Sheeran - Shape of You"), 0.8);
        assert!(similarity("Shape of You", "Perfect") < 0.4);
        assert_eq!(similarity("", "x"), 0.0);
    }

    #[test]
    fn pairing_alignment_window() {
        let timed: Vec<Line> = (0..10)
            .map(|i| Line {
                t: Some(i as f64 * 5.0),
                text: format!("t{i}"),
            })
            .collect();
        let text: Vec<String> = (0..12).map(|i| format!("s{i}")).collect();
        let paired = pair(&text, &timed).expect("12 vs 10 is within max(3, 20%)");
        assert_eq!(paired.len(), 12);
        assert_eq!(paired[0].t, Some(0.0));
        assert_eq!(paired[11].t, Some(45.0));
        assert!(paired.windows(2).all(|w| w[0].t <= w[1].t));
        let far: Vec<String> = (0..30).map(|i| format!("s{i}")).collect();
        assert!(pair(&far, &timed).is_none());
        assert!(pair(&[], &timed).is_none());
    }

    #[test]
    fn proportional_times() {
        let text = vec!["a".to_string(), "b".to_string()];
        let lines = proportional(&text, 100.0);
        assert_eq!(lines[0].t, Some(0.0));
        assert_eq!(lines[1].t, Some(50.0));
        assert_eq!(proportional(&text, 0.0)[0].t, None);
    }

    #[test]
    fn title_cleaning() {
        assert_eq!(
            clean_track("Shape of You (Official Video) [HD]", "Ed Sheeran - Topic"),
            ("Shape of You".into(), "Ed Sheeran".into())
        );
        assert_eq!(
            clean_track("عمرو دياب - تملي معاك", ""),
            ("تملي معاك".into(), "عمرو دياب".into())
        );
        assert_eq!(
            clean_track("03. Song feat. Someone", "Artist ft. Other"),
            ("Song".into(), "Artist".into())
        );
        // A bracket that is part of the title stays.
        assert_eq!(clean_track("Song (Part 2)", "A").0, "Song (Part 2)");
    }

    #[test]
    fn race_decision_grace_and_deadline() {
        let ms = Duration::from_millis;
        // Nothing yet: keep waiting unless resolved/deadline.
        assert!(!race_decide(None, true, None, false, false));
        assert!(race_decide(None, true, None, true, false));
        assert!(race_decide(None, true, None, false, true));
        // Synced LRCLIB hit, Genius pending (Arabic pairing): wait for it.
        assert!(!race_decide(Some(85), true, Some(ms(100)), false, false));
        // Synced hit, nothing higher pending: immediate.
        assert!(race_decide(Some(85), false, Some(ms(0)), false, false));
        // Plain answer: grace for the other source, then first arrival.
        assert!(!race_decide(Some(55), true, Some(ms(1000)), false, false));
        assert!(race_decide(Some(55), true, Some(ms(1500)), false, false));
        assert!(race_decide(Some(60), false, Some(ms(0)), false, false));
    }

    #[test]
    fn cache_ttl() {
        assert!(cache_fresh(1000, 1000));
        assert!(cache_fresh(1000, 1000 + CACHE_TTL_SECS - 1));
        assert!(!cache_fresh(1000, 1000 + CACHE_TTL_SECS));
        assert!(!cache_fresh(0, 1000));
        assert!(!cache_fresh(2000, 1000)); // future stamp: not fresh
    }

    #[test]
    fn language_detection() {
        let ar = vec![Line {
            t: Some(0.0),
            text: "تملي معاك ولو حتى بعيد عني".into(),
        }];
        let en = vec![Line {
            t: Some(0.0),
            text: "The club is not the best place".into(),
        }];
        assert_eq!(song_lang("تملي معاك", "عمرو دياب", &en), "ar"); // transliteration text
        assert_eq!(song_lang("Shape of You", "Ed Sheeran", &en), "en");
        assert_eq!(song_lang("Tamally Maak", "Amr Diab", &ar), "ar");
        assert_eq!(text_lang("123 !!!"), "other");
    }

    #[test]
    fn translation_acceptance_is_explicit_only() {
        // Genius translation pages: marker in title or artist, base matches.
        assert!(translation_accept(
            "Tamally Maak (English Translation)",
            "Genius English Translations",
            "Tamally Maak",
            "en"
        ));
        assert!(translation_accept(
            "Shape of You (Arabic Translation)",
            "Genius Arabic Translations",
            "Shape of You",
            "ar"
        ));
        // No marker: an alternate version / transliteration is not a translation.
        assert!(!translation_accept(
            "Tamally Maak",
            "Amr Diab",
            "Tamally Maak",
            "en"
        ));
        assert!(!translation_accept(
            "Shape of You",
            "Ed Sheeran",
            "Shape of You",
            "ar"
        ));
        // Marker but a different song: rejected.
        assert!(!translation_accept(
            "Ragea (English Translation)",
            "Genius English Translations",
            "Tamally Maak",
            "en"
        ));
        // Wrong target language marker: rejected.
        assert!(!translation_accept(
            "Shape of You (English Translation)",
            "Genius English Translations",
            "Shape of You",
            "ar"
        ));
        // Target-language check on fetched text (transliteration fails for ar).
        assert!(target_lang_ok(
            &["Always with you".into(), "even far away".into()],
            "en"
        ));
        assert!(!target_lang_ok(
            &["Tamally maak".into(), "we law hata".into()],
            "ar"
        ));
    }

    #[test]
    fn arabic_and_translit_matching() {
        // Hamza/alef/ة/ى/tatweel/diacritic spellings compare equal.
        assert_eq!(similarity("أهواك", "اهواك"), 1.0);
        assert_eq!(similarity("قارئة الفنجان", "قارئه الفنجان"), 1.0);
        assert_eq!(similarity("تملي معاك", "تمـلى معاك"), 1.0);
        assert_eq!(similarity("ٱلْحَمْد", "الحمد"), 1.0);
        // Transliteration variants.
        assert_eq!(similarity("Tamally Maak", "Tamali Ma'ak"), 1.0);
        assert_eq!(similarity("Ahwak", "Ahwaak"), 1.0);
        assert!(similarity("Tamally Maak", "Ragea") < 0.4);
        // Artist aliases across scripts; unknown cross-script is None.
        assert_eq!(
            artist_agrees("عبد الحليم حافظ", "Abdel Haleem Hafiz"),
            Some(true)
        );
        assert_eq!(artist_agrees("عبد الحليم حافظ", "Bigsam"), Some(false));
        assert_eq!(artist_agrees("عمرو دياب", "Amr Diab"), Some(true));
        assert_eq!(artist_agrees("فنان مجهول", "Someone"), None);
        assert_eq!(artist_agrees("Amr Diab", "Dakis"), Some(false));
    }

    #[test]
    fn suffix_cleaning() {
        assert_eq!(
            clean_track("Tamally Maak (Remix)", "Amr Diab").0,
            "Tamally Maak"
        );
        assert_eq!(clean_track("Song - Live at Wembley", "A").0, "Song");
        assert_eq!(clean_track("Song - Remastered 2011", "A").0, "Song");
        assert_eq!(
            clean_track("Song (Part 2) [Official Video]", "A").0,
            "Song (Part 2)"
        );
        assert_eq!(clean_track("أهواك (حفلة)", "عبد الحليم").0, "أهواك");
        // A real subtitle survives.
        assert_eq!(clean_track("Song - Part Two", "A").0, "Song - Part Two");
    }
}
