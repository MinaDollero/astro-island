//! Synced song lyrics from LRCLIB (lrclib.net) - the single source.
//! syncedLyrics gives the timing when present; plainLyrics otherwise
//! scrolls proportionally across the duration. Those proportional times
//! are estimates and the attribution says so (مزامنة تقريبية): the centre
//! line of the three-line window is where the estimate puts the track,
//! not a claim that line is being sung now. `synced` in the payload is
//! true only for real timed lines.
//!
//! With one source, match quality is the whole feature, so matching is
//! as forgiving as it can honestly be: the query is built from the
//! cleaned title/artist (clean_track strips "(Official Video)", bracketed
//! packaging and feat. tails); the exact /api/get runs first and any
//! failure falls through to /api/search artist+title, then a looser
//! title-only search as a second attempt. A search row is accepted when
//! the title is similar enough, the artist does not disagree (when that
//! can be judged - Arabic fold, transliteration variants and a small
//! alias table for famous Arabic artists), and the durations are within
//! a couple of seconds (<= 3 s: players round, and LRCLIB rows for one
//! recording vary by a second or two) - or when either side has no
//! duration at all, in which case the row is ranked on title/artist
//! alone rather than thrown away. A wrong lyric is still worse than
//! none, so the title floor and artist guard stay.
//!
//! There is no translation variant any more: LRCLIB exposes no
//! translation field, so `translation` is always null and the view's
//! language switch says لا توجد ترجمة متاحة for the other language
//! rather than machine-translating or passing off a transliteration.
//!
//! Everything here blocks: `fetch` does network I/O through
//! nova_core::http (WinHTTP) and may sleep in the throttle. Call it from
//! a worker thread (the router's `later` pattern), never the UI thread,
//! so playback never waits on lyrics. Attempts are sequential inside one
//! overall deadline (FETCH_DEADLINE, 14 s): each request's timeout is
//! trimmed to the time left, so the title-only second attempt always
//! gets its chance inside the budget and `fetch` returns within ~14 s
//! even if LRCLIB hangs on every attempt. A cache hit is immediate;
//! a typical miss answers in the gate waits plus fast 404s.
//!
//! Rate limits: a 1.1 s minimum interval between calls (at most three
//! calls per uncached track, and repeats are cached). A 429 arms a fixed
//! 60 s cooldown during which LRCLIB is skipped entirely.
//! nova_core::http does not expose response headers, so a server's
//! Retry-After cannot be read here; the fixed cooldown is the honest
//! substitute until http grows a headers field.
//!
//! Results are cached in memory (last 50 tracks) and on disk
//! (lyrics-cache.json in the data folder, 7-day TTL, same cap), keyed by
//! normalised title|artist. The disk format is versioned (v3): entries
//! cached from removed sources are dropped on load, not served.

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

/// Per-request timeout cap; trimmed to the fetch deadline's remainder.
const TIMEOUT_MS: i32 = 4500;
/// Overall budget for exact get + both searches, gate waits included.
const FETCH_DEADLINE: Duration = Duration::from_secs(14);
/// Minimum interval between LRCLIB calls.
const GATE_INTERVAL: Duration = Duration::from_millis(1100);
const CACHE_CAP: usize = 50;
const CACHE_TTL_SECS: i64 = 7 * 24 * 3600;
/// Disk-cache format version. Older entries may hold lyrics (or a
/// translation variant) from removed sources; dropped on load.
const CACHE_VERSION: i64 = 3;
const COOLDOWN: Duration = Duration::from_secs(60);
/// Accepted duration difference when both sides know theirs.
const DUR_TOLERANCE_SECS: f64 = 3.0;

/// Fetch lyrics for a track from LRCLIB. Payload:
/// `{ status, synced, lines: [{t, text}], attribution, url, source,
///    lang, kind: "original", translation: null }`
/// - status: "ok" | "not-found" | "instrumental" | "no-track"
/// - synced: true when line times are real; false for proportional
///   estimates (or absent times).
/// - lines[].t: seconds from track start, or null when the duration is
///   unknown and only plain text matched.
/// - attribution: Arabic credit line (proportional timing labelled
///   مزامنة تقريبية); url: "" (LRCLIB has no per-lyric page to open);
///   source: "lrclib".
/// - lang: the song's language ("ar" | "en" | "other"), for the view's
///   language switch default. translation is always null (see above).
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
    if let Some(mut hit) = cache_get(&key) {
        attach_user(&mut hit, &title, &artist, dur);
        return hit;
    }
    let mut out = fetch_inner(&title, &artist, dur);
    annotate_lang(&mut out, &title, &artist);
    // Only cache answers worth keeping: a not-found may just be LRCLIB
    // having a bad minute, and the next play of the track should retry.
    if out["status"] == "ok" || out["status"] == "instrumental" {
        cache_put(key, out.clone());
    }
    attach_user(&mut out, &title, &artist, dur);
    out
}

/// LRCLIB, three attempts inside one deadline: exact get, artist+title
/// search, title-only search. First usable hit wins; a plain-only hit
/// from an earlier attempt is kept only if no later attempt finds timed
/// lines, so the looser searches can still upgrade the sync.
fn fetch_inner(title: &str, artist: &str, dur: f64) -> Value {
    let deadline = Instant::now() + FETCH_DEADLINE;
    let mut plain_fallback: Option<TimedHit> = None;
    let mut instrumental = false;
    for attempt in attempts(title, artist) {
        let Some(hit) = lrclib_attempt(title, artist, dur, &attempt, deadline) else {
            continue;
        };
        if !hit.timed.is_empty() {
            return result(
                "ok",
                true,
                hit.timed,
                "الكلمات والتوقيت من LRCLIB",
                "",
                "lrclib",
            );
        }
        instrumental |= hit.instrumental;
        if plain_fallback.is_none() && hit.plain.is_some() {
            plain_fallback = Some(hit);
        }
        // Keep going: a later, looser attempt may find timed lines for
        // the same recording. The deadline bounds the extra wait.
    }
    if let Some(hit) = plain_fallback {
        if let Some(plain) = hit.plain {
            return result(
                "ok",
                false,
                proportional(&plain, dur),
                "الكلمات من LRCLIB • مزامنة تقريبية",
                "",
                "lrclib",
            );
        }
    }
    if instrumental {
        return result("instrumental", false, Vec::new(), "", "", "");
    }
    result("not-found", false, Vec::new(), "", "", "")
}

/// lang/kind for the view; translation stays null (LRCLIB has none).
fn annotate_lang(out: &mut Value, title: &str, artist: &str) {
    let original = lines_from_value(out);
    out["lang"] = json!(song_lang(title, artist, &original));
    out["kind"] = json!("original");
    out["translation"] = Value::Null;
}

// ---------------------------------------------------------------------------

#[derive(Clone)]
struct Line {
    t: Option<f64>,
    text: String,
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
// Throttling + HTTP (LRCLIB only)
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Gate {
    last: Option<Instant>,
    cooldown_until: Option<Instant>,
}

fn gate_state() -> &'static Mutex<Gate> {
    // The lock is held across the throttle sleep so two worker threads
    // cannot both slip through the same interval.
    static GATE: OnceLock<Mutex<Gate>> = OnceLock::new();
    GATE.get_or_init(|| Mutex::new(Gate::default()))
}

/// Wait out the minimum interval, bounded by the fetch deadline; false
/// when in a 429 cooldown or the wait would eat the whole budget.
fn gate(deadline: Instant) -> bool {
    let mut g = gate_state().lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    if let Some(until) = g.cooldown_until {
        if now < until {
            return false;
        }
        g.cooldown_until = None;
    }
    if let Some(last) = g.last {
        let wait = GATE_INTERVAL.saturating_sub(last.elapsed());
        if !wait.is_zero() {
            if Instant::now() + wait >= deadline {
                return false;
            }
            std::thread::sleep(wait);
        }
    }
    g.last = Some(Instant::now());
    true
}

fn arm_cooldown() {
    let mut g = gate_state().lock().unwrap_or_else(|e| e.into_inner());
    g.cooldown_until = Some(Instant::now() + COOLDOWN);
}

/// One GET through the gate, body capped, timeout trimmed to the time
/// left before the deadline. None on cooldown, 429 (which arms the
/// cooldown), any non-2xx, timeout, or an over-cap body: all are a miss
/// for this attempt, and the next attempt still gets its chance.
fn http_json(url: &str, deadline: Instant) -> Option<Value> {
    if !gate(deadline) {
        return None;
    }
    let left_ms = deadline
        .saturating_duration_since(Instant::now())
        .as_millis()
        .min(TIMEOUT_MS as u128) as i32;
    if left_ms <= 0 {
        return None;
    }
    let headers = "User-Agent: AstroIsland/1.0 (desktop lyrics; +https://lrclib.net)\r\nAccept: application/json\r\n";
    let resp =
        nova_core::http::request_progress("GET", url, headers, None, left_ms, &mut |got, _| {
            got <= 1_000_000
        })
        .ok()?;
    if resp.status == 429 {
        arm_cooldown();
        return None;
    }
    if !resp.ok() {
        return None;
    }
    serde_json::from_str(&resp.text()).ok()
}

fn enc(s: &str) -> String {
    nova_core::http::encode_component(s)
}

// ---------------------------------------------------------------------------
// LRCLIB attempts
// ---------------------------------------------------------------------------

/// Query variants, most precise first: exact get, artist+title search,
/// title-only, then the artist's other-script alias (Arabic title with the
/// Latin artist name and vice versa), a free-text q search (LRCLIB's q
/// indexes the messy "ARTIST - TITLE (Prod. …) | Arabic" rows the fielded
/// search misses), and the folded-Arabic title. Deduped, capped at six
/// calls inside the one deadline; a timed hit stops the walk.
enum Attempt {
    Get,
    Search(String, String), // track_name, artist_name ("" = title-only)
    Query(String),
}

fn attempts(title: &str, artist: &str) -> Vec<Attempt> {
    let mut out: Vec<Attempt> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let mut push = |a: Attempt, out: &mut Vec<Attempt>| {
        let sig = match &a {
            Attempt::Get => "get".to_string(),
            Attempt::Search(t, ar) => format!("s|{t}|{ar}"),
            Attempt::Query(q) => format!("q|{q}"),
        };
        if !seen.contains(&sig) {
            seen.push(sig);
            out.push(a);
        }
    };
    if !artist.is_empty() {
        push(Attempt::Get, &mut out);
        push(Attempt::Search(title.into(), artist.into()), &mut out);
    }
    push(Attempt::Search(title.into(), String::new()), &mut out);
    for alias in artist_aliases(artist) {
        push(Attempt::Search(title.into(), (*alias).into()), &mut out);
        push(Attempt::Query(format!("{alias} {title}")), &mut out);
    }
    if !artist.is_empty() {
        push(Attempt::Query(format!("{artist} {title}")), &mut out);
    }
    let folded = normalise(title);
    if folded != title.to_lowercase() && !folded.is_empty() {
        push(Attempt::Search(folded, String::new()), &mut out);
    }
    out.truncate(6);
    out
}

fn lrclib_attempt(
    title: &str,
    artist: &str,
    dur: f64,
    attempt: &Attempt,
    deadline: Instant,
) -> Option<TimedHit> {
    match attempt {
        Attempt::Get => {
            let mut url = format!(
                "https://lrclib.net/api/get?artist_name={}&track_name={}",
                enc(artist),
                enc(title)
            );
            if dur > 0.0 {
                url.push_str(&format!("&duration={}", dur.round() as i64));
            }
            let body = http_json(&url, deadline)?;
            if row_score(&body, title, artist, dur).is_none() {
                return None;
            }
            lrclib_hit(&body)
        }
        Attempt::Search(t, ar) => {
            let mut url = format!("https://lrclib.net/api/search?track_name={}", enc(t));
            if !ar.is_empty() {
                url.push_str(&format!("&artist_name={}", enc(ar)));
            }
            let body = http_json(&url, deadline)?;
            lrclib_hit(pick_row(body.as_array()?, title, artist, dur)?)
        }
        Attempt::Query(q) => {
            let url = format!("https://lrclib.net/api/search?q={}", enc(q));
            let body = http_json(&url, deadline)?;
            lrclib_hit(pick_row(body.as_array()?, title, artist, dur)?)
        }
    }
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

/// Acceptance + ranking score for one LRCLIB row, None to reject. Title
/// similarity floor 0.8 (against the full track name, the part after an
/// "Artist - " prefix, and the part before a bracket, so
/// "تملي معاك (Tamally Maak)" style rows compare fairly); artist must
/// not disagree when judgeable; durations within DUR_TOLERANCE_SECS
/// when both are known, and a missing duration on either side ranks
/// the row lower instead of discarding it. Synced lines outrank plain.
fn row_score(row: &Value, title: &str, artist: &str, dur: f64) -> Option<f64> {
    let track = row.get("trackName").and_then(Value::as_str).unwrap_or("");
    // Compare against every segment of a messy row title
    // ("ARTIST - TITLE (Prod. by X) | Arabic title"): each " - "/"|" part,
    // cleaned of packaging, is a candidate name for the song.
    let mut sim = similarity(title, track);
    for seg in track.split(['|']).flat_map(|p| p.split(" - ")) {
        let (clean, _) = clean_track(seg, "");
        sim = sim
            .max(similarity(title, seg))
            .max(similarity(title, &clean));
    }
    if sim < 0.8 {
        return None;
    }
    let row_artist = row.get("artistName").and_then(Value::as_str).unwrap_or("");
    // Row artist may carry feat./collab tails; judge its head too.
    let head = row_artist
        .split([',', '&', ';'])
        .next()
        .unwrap_or(row_artist);
    let agrees = match (
        artist_agrees(artist, row_artist),
        artist_agrees(artist, head),
    ) {
        (Some(true), _) | (_, Some(true)) => Some(true),
        (Some(false), Some(false)) => Some(false),
        (a, b) => a.or(b),
    };
    if agrees == Some(false) {
        return None;
    }
    let row_dur = row.get("duration").and_then(Value::as_f64).unwrap_or(0.0);
    // Duration rule: within 3 s normally; up to 8 s only when title and
    // artist both match (LRCLIB rows for one recording vary that much -
    // e.g. Abyusif مبروك at 187 s and 191 s). Among accepted rows the
    // ranking below puts synced first, then closest duration.
    let diff = if dur > 0.0 && row_dur > 0.0 {
        let d = (row_dur - dur).abs();
        let tol = if sim >= 0.8 && agrees == Some(true) {
            8.0
        } else {
            DUR_TOLERANCE_SECS
        };
        if d > tol {
            return None;
        }
        d
    } else {
        30.0 // unknown duration: kept, ranked below any known-close row
    };
    let has_synced = row
        .get("syncedLyrics")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.trim().is_empty());
    let has_plain = row
        .get("plainLyrics")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.trim().is_empty());
    Some(
        if has_synced { 1000.0 } else { 0.0 } + if has_plain { 100.0 } else { 0.0 } - diff * 10.0
            + sim * 10.0
            + if agrees == Some(true) { 5.0 } else { 0.0 },
    )
}

fn pick_row<'a>(rows: &'a [Value], title: &str, artist: &str, dur: f64) -> Option<&'a Value> {
    let mut best: Option<(f64, &Value)> = None;
    for row in rows {
        let Some(score) = row_score(row, title, artist, dur) else {
            continue;
        };
        if best.as_ref().map_or(true, |(bs, _)| score > *bs) {
            best = Some((score, row));
        }
    }
    best.map(|(_, row)| row)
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
        "prod",
        "official audio",
        "official video",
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
    // "| مروان بابلو و مولوتوف - الجميزة" style tails: keep the side that
    // is not packaging when the other side is long; a short title before
    // the pipe is the song, the rest is credits.
    if let Some((head, _)) = title.split_once('|') {
        if !head.trim().is_empty() {
            title = head.trim().to_string();
        }
    }
    // feat. credits, in either field, run to the end.
    for field in [&mut title, &mut artist] {
        let lower = field.to_ascii_lowercase();
        for marker in [
            " feat.",
            " feat ",
            " ft.",
            " featuring ",
            " prod. by ",
            " prod by ",
            " produced by ",
            " مع ",
        ] {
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
        "ابيوسف" => &["abyusif"],
        "مروان بابلو" => &["marwan pablo"],
        "ويجز" => &["wegz"],
        "حمو المرشدي" => &["hamo elmorshedy", "hamo elmorshdy", "hamo el morshedy"],
        // Latin -> Arabic, so a Latin player artist judges an Arabic row.
        "abyusif" => &["أبيوسف", "ابيوسف"],
        "marwan pablo" => &["مروان بابلو"],
        "wegz" => &["ويجز"],
        "hamo elmorshedy" | "hamo elmorshdy" | "hamo el morshedy" => &["حمو المرشدي"],
        "amr diab" => &["عمرو دياب"],
        "fairuz" | "fayrouz" => &["فيروز"],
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

// ---------------------------------------------------------------------------
// User offset + line corrections (lyrics-user.json, his own file - never
// in the LRCLIB cache, so clearing that cache cannot lose them)
// ---------------------------------------------------------------------------

fn user_key(title: &str, artist: &str, dur: f64) -> String {
    format!(
        "{}|{}|{}",
        normalise(title),
        normalise(artist),
        dur.round() as i64
    )
}

fn user_store() -> nova_core::settings::Store {
    nova_core::settings::Store::new(nova_core::settings::dir())
}

fn user_load() -> Value {
    user_store()
        .load("lyrics-user.json")
        .filter(|v| v.get("v").and_then(Value::as_i64) == Some(1))
        .unwrap_or_else(|| json!({"v": 1, "tracks": {}}))
}

/// Attach this track's saved offset (seconds, + = lyrics later) and line
/// corrections ({lineIndex: text}) to a fetch payload.
fn attach_user(out: &mut Value, title: &str, artist: &str, dur: f64) {
    let all = user_load();
    let entry = all
        .get("tracks")
        .and_then(|t| t.get(user_key(title, artist, dur)));
    out["user"] = json!({
        "offset": entry.and_then(|e| e.get("offset")).and_then(Value::as_f64).unwrap_or(0.0),
        "corrections": entry.and_then(|e| e.get("corrections")).cloned().unwrap_or_else(|| json!({})),
    });
}

/// Save offset/corrections for a track (router lyrics-user-save). Offset
/// clamped to +-30 s in half-second steps; corrections capped, empty text
/// removes that line's correction. Returns the stored entry.
pub fn save_user(title: &str, artist: &str, dur: f64, offset: f64, corrections: &Value) -> Value {
    let (title, artist) = clean_track(title, artist);
    let mut all = user_load();
    let offset = (offset.clamp(-30.0, 30.0) * 2.0).round() / 2.0;
    let mut corr = serde_json::Map::new();
    if let Some(obj) = corrections.as_object() {
        for (k, v) in obj.iter().take(200) {
            if k.parse::<usize>().is_ok() {
                if let Some(text) = v.as_str().map(str::trim).filter(|t| !t.is_empty()) {
                    corr.insert(k.clone(), json!(text.chars().take(500).collect::<String>()));
                }
            }
        }
    }
    let entry = json!({"offset": offset, "corrections": corr});
    if let Some(tracks) = all.get_mut("tracks").and_then(Value::as_object_mut) {
        tracks.insert(user_key(&title, &artist, dur), entry.clone());
    }
    let _ = user_store().save("lyrics-user.json", &all);
    entry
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
    #[test]
    fn arabic_rap_aliases_and_cleaning() {
        assert_eq!(artist_agrees("أبيوسف", "Abyusif"), Some(true));
        assert_eq!(artist_agrees("Abyusif", "أبيوسف"), Some(true));
        assert_eq!(artist_agrees("مروان بابلو", "MARWAN PABLO"), Some(true));
        assert_eq!(artist_agrees("Wegz", "ويجز"), Some(true));
        assert_eq!(artist_agrees("Hamo ElMorshedy", "حمو المرشدي"), Some(true));
        assert_eq!(artist_agrees("حمو المرشدي", "Hamo ELMorshdy"), Some(true));
        assert_eq!(
            clean_track("الجميزة (Official Audio) (Prod. by Molotof)", "مروان بابلو").0,
            "الجميزة"
        );
        assert_eq!(clean_track("Song Prod. by Someone", "A").0, "Song");
        assert_eq!(clean_track("أغنية مع فنان", "A").0, "أغنية");
        // Messy LRCLIB row titles match by segment; duration-closest wins.
        let row = |track: &str, artist: &str, dur: f64| {
            json!({
            "trackName": track, "artistName": artist, "duration": dur,
            "syncedLyrics": "[00:01.00]line", "plainLyrics": "line"})
        };
        let rows = vec![
            row("Mabruk - مبروك", "Abyusif", 187.0),
            row(
                "abyusif -mabruk (prod. by abyusif) أبيوسف - مبروك",
                "abyusif",
                191.0,
            ),
        ];
        let picked = pick_row(&rows, "مبروك", "أبيوسف", 191.0).unwrap();
        assert_eq!(picked["duration"], json!(191.0));
        assert!(row_score(&rows[0], "مبروك", "أبيوسف", 191.0).is_some()); // 4 s, title+artist match
                                                                          // Attempts include the other-script artist and a q search.
        let a = attempts("مبروك", "أبيوسف");
        assert!(a.len() >= 4 && a.len() <= 6);
    }

    #[test]
    fn row_acceptance_forgiving_but_guarded() {
        let row = |track: &str, artist: &str, dur: f64, synced: bool| {
            json!({
                "trackName": track, "artistName": artist, "duration": dur,
                "syncedLyrics": if synced { "[00:01.00]line" } else { "" },
                "plainLyrics": "line",
            })
        };
        // Within a couple of seconds: accepted. Far off: rejected, even
        // for the right title/artist (a different recording/cover).
        assert!(row_score(
            &row("Tamally Maak", "Amr Diab", 271.0, true),
            "Tamally Maak",
            "Amr Diab",
            269.0
        )
        .is_some());
        assert!(row_score(
            &row("Tamally Maak", "Amr Diab", 260.0, true),
            "Tamally Maak",
            "Amr Diab",
            269.0
        )
        .is_none());
        // Missing duration on either side: kept, not thrown away.
        assert!(row_score(
            &row("Tamally Maak", "Amr Diab", 0.0, true),
            "Tamally Maak",
            "Amr Diab",
            269.0
        )
        .is_some());
        assert!(row_score(
            &row("Tamally Maak", "Amr Diab", 269.0, true),
            "Tamally Maak",
            "Amr Diab",
            0.0
        )
        .is_some());
        // Wrong artist / wrong title: rejected however close the duration.
        assert!(row_score(
            &row("Tamally Maak", "Dakis", 269.0, true),
            "Tamally Maak",
            "Amr Diab",
            269.0
        )
        .is_none());
        assert!(row_score(
            &row("Ragea", "Amr Diab", 269.0, true),
            "Tamally Maak",
            "Amr Diab",
            269.0
        )
        .is_none());
        // Ranking: known-close synced beats missing-duration and plain.
        let rows = vec![
            row("Tamally Maak", "Amr Diab", 0.0, true),
            row("Tamally Maak", "Amr Diab", 269.0, false),
            row("Tamally Maak", "Amr Diab", 270.0, true),
        ];
        let picked = pick_row(&rows, "Tamally Maak", "Amr Diab", 269.0).unwrap();
        assert_eq!(picked["duration"], json!(270.0));
        // Arabic title, Latin artist row judged through the alias table.
        assert!(row_score(
            &row("أهواك", "Abdel Haleem Hafiz", 296.0, true),
            "أهواك",
            "عبد الحليم حافظ",
            0.0
        )
        .is_some());
        assert!(row_score(
            &row("أهواك", "Bigsam", 214.0, true),
            "أهواك",
            "عبد الحليم حافظ",
            0.0
        )
        .is_none());
    }
}
