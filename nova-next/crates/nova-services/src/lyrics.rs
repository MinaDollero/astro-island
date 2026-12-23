//! Synced song lyrics, fetched from public lyrics sources in a fixed order:
//!   1. Megalobiz  (synced LRC, strong Arabic catalogue)
//!   2. SyncLRC    (synced LRC in the search response)
//!   3. arablyrics (Arabic text only; paired with timing from a timed source)
//!   4. LRCLIB     (synced or plain)
//!   5. Genius     (text only, last resort; paired with LRCLIB timing if it aligns)
//!
//! The order is sequential on purpose: a synced hit ends the search, so no later
//! source is called and nobody's rate budget is spent for nothing. Text without
//! timing (arablyrics, Genius) is paired onto timing from a source that matched
//! the same track only when the line counts line up (within max(3, 20%)); when
//! they don't, the text scrolls proportionally across the duration instead of
//! being misaligned line by line. Arabic text is preferred over a transliterated
//! SyncLRC result for an Arabic track, again only when the counts align.
//!
//! Everything here blocks: `fetch` does network I/O through nova_core::http
//! (WinHTTP, 8 s timeout per request) and may sleep in the per-source throttle.
//! Call it from a worker thread (the router's `later` pattern), never the UI
//! thread, so playback never waits on lyrics.
//!
//! Rate limits: each source gets a minimum interval between calls (2.2 s, under
//! the 30/min anonymous limits; arablyrics 1 s, it is a plain web site). A 429
//! arms a fixed 60 s cooldown for that source, during which it is skipped
//! entirely and the next source serves. nova_core::http does not expose
//! response headers, so a server's Retry-After cannot be read here; the fixed
//! cooldown is the honest substitute until http grows a headers field.
//!
//! Results are cached in memory only (last 5 tracks), keyed by normalised
//! title|artist. Nothing is written to disk.

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

const TIMEOUT_MS: i32 = 8000;
const CACHE_CAP: usize = 5;
const COOLDOWN: Duration = Duration::from_secs(60);

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Lyrics for one track as JSON for the page:
/// `{ status, synced, lines: [{t, text}], attribution, url, source, lang,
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
/// - attribution: Arabic credit line for the view; url: the lyric's own page
///   when the source has one ("" otherwise); source: machine name of the
///   text source ("megalobiz" | "synclrc" | "arablyrics" | "lrclib" | "genius").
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

fn fetch_inner(title: &str, artist: &str, dur: f64) -> Value {
    let arabic_track = has_arabic(title) || has_arabic(artist);

    // 1. Megalobiz synced.
    if let Some(hit) = megalobiz(title, artist, dur) {
        return hit;
    }

    // arablyrics is fetched at most once, and only for Arabic tracks with a
    // known artist (its URLs are per-artist). `arab` is None = not tried yet,
    // Some(None) = tried and missed.
    let mut arab: Option<Option<TextHit>> = None;
    let arab_text = |arab: &mut Option<Option<TextHit>>| -> Option<TextHit> {
        if arab.is_none() {
            *arab = Some(if arabic_track && !artist.is_empty() {
                arablyrics(title, artist)
            } else {
                None
            });
        }
        arab.clone().flatten()
    };

    // 2. SyncLRC.
    let sync = synclrc(title, artist, dur);
    let mut instrumental = false;
    let mut sync_plain: Option<Vec<String>> = None;
    if let Some(s) = sync {
        instrumental = s.instrumental;
        if !s.timed.is_empty() {
            // Arabic track but the timed text is transliteration: prefer the
            // Arabic text on this timing when the line counts align.
            let timed_has_arabic = s.timed.iter().any(|l| has_arabic(&l.text));
            if arabic_track && !timed_has_arabic {
                if let Some(a) = arab_text(&mut arab) {
                    if let Some(lines) = pair(&a.lines, &s.timed) {
                        return result(
                            "ok",
                            true,
                            lines,
                            "الكلمات من arablyrics • التوقيت من SyncLRC",
                            &a.url,
                            "arablyrics",
                        );
                    }
                }
            }
            return result(
                "ok",
                true,
                s.timed,
                "الكلمات والتوقيت من SyncLRC",
                "",
                "synclrc",
            );
        }
        sync_plain = s.plain;
    }

    // 4 (fetched before 3 is settled, because arablyrics text wants its
    // timing): LRCLIB. The source *priority* is unchanged - arablyrics text
    // still outranks LRCLIB text below.
    let lrc = lrclib(title, artist, dur);
    let (lrc_timed, lrc_plain) = match &lrc {
        Some(l) => {
            instrumental = instrumental || l.instrumental;
            (l.timed.clone(), l.plain.clone())
        }
        None => (Vec::new(), None),
    };

    // 3. arablyrics text, paired with LRCLIB timing or proportional.
    if let Some(a) = arab_text(&mut arab) {
        if let Some(lines) = pair(&a.lines, &lrc_timed) {
            return result(
                "ok",
                true,
                lines,
                "الكلمات من arablyrics • التوقيت من LRCLIB",
                &a.url,
                "arablyrics",
            );
        }
        return result(
            "ok",
            false,
            proportional(&a.lines, dur),
            "الكلمات من arablyrics",
            &a.url,
            "arablyrics",
        );
    }

    // SyncLRC plain text outranks LRCLIB/Genius text; pair it with LRCLIB
    // timing when that aligns.
    if let Some(plain) = sync_plain {
        if let Some(lines) = pair(&plain, &lrc_timed) {
            return result(
                "ok",
                true,
                lines,
                "الكلمات من SyncLRC • التوقيت من LRCLIB",
                "",
                "synclrc",
            );
        }
        if lrc_timed.is_empty() {
            return result(
                "ok",
                false,
                proportional(&plain, dur),
                "الكلمات من SyncLRC",
                "",
                "synclrc",
            );
        }
        // LRCLIB timing exists but the counts don't align: fall through to
        // LRCLIB's own synced text rather than misaligning SyncLRC's.
    }

    // 4/5. LRCLIB, with Genius text paired onto its timing when that aligns
    // (Genius text is usually cleaner; its timing does not exist). Genius is
    // only called when there is LRCLIB timing to pair with or nothing else.
    if !lrc_timed.is_empty() || lrc_plain.is_none() {
        if let Some(g) = genius(title, artist) {
            if let Some(lines) = pair(&g.lines, &lrc_timed) {
                return result(
                    "ok",
                    true,
                    lines,
                    "الكلمات من Genius • التوقيت من LRCLIB",
                    &g.url,
                    "genius",
                );
            }
            if lrc_timed.is_empty() && lrc_plain.is_none() {
                return result(
                    "ok",
                    false,
                    proportional(&g.lines, dur),
                    "الكلمات من Genius",
                    &g.url,
                    "genius",
                );
            }
        }
    }
    if !lrc_timed.is_empty() {
        return result(
            "ok",
            true,
            lrc_timed,
            "الكلمات والتوقيت من LRCLIB",
            "",
            "lrclib",
        );
    }
    if let Some(plain) = lrc_plain {
        return result(
            "ok",
            false,
            proportional(&plain, dur),
            "الكلمات من LRCLIB",
            "",
            "lrclib",
        );
    }

    if instrumental {
        return result("instrumental", false, Vec::new(), "", "", "");
    }
    result("not-found", false, Vec::new(), "", "", "")
}

// ---------------------------------------------------------------------------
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
// Cache (in memory, last few tracks)
// ---------------------------------------------------------------------------

fn cache() -> &'static Mutex<VecDeque<(String, Value)>> {
    static CACHE: OnceLock<Mutex<VecDeque<(String, Value)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(VecDeque::new()))
}

fn cache_get(key: &str) -> Option<Value> {
    let mut c = cache().lock().unwrap_or_else(|e| e.into_inner());
    let pos = c.iter().position(|(k, _)| k == key)?;
    let entry = c.remove(pos)?;
    let value = entry.1.clone();
    c.push_back(entry); // most-recently-used at the back
    Some(value)
}

fn cache_put(key: String, value: Value) {
    let mut c = cache().lock().unwrap_or_else(|e| e.into_inner());
    c.retain(|(k, _)| k != &key);
    c.push_back((key, value));
    while c.len() > CACHE_CAP {
        c.pop_front();
    }
}

// ---------------------------------------------------------------------------
// Throttling + HTTP
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Source {
    Megalobiz,
    SyncLrc,
    ArabLyrics,
    LrcLib,
    Genius,
}

impl Source {
    fn interval(self) -> Duration {
        match self {
            Source::ArabLyrics => Duration::from_millis(1000),
            _ => Duration::from_millis(2200),
        }
    }
    fn ua(self) -> &'static str {
        // Descriptive, per-source, as Megalobiz asks; the others get the same
        // courtesy. Genius is scraped with a browser UA or it answers 403.
        match self {
            Source::Megalobiz => "User-Agent: AstroIsland/1.0 (desktop lyrics; +https://megalobiz.com)\r\n",
            Source::SyncLrc => "User-Agent: AstroIsland/1.0 (desktop lyrics; +https://api.synclrc.dev)\r\n",
            Source::ArabLyrics => "User-Agent: AstroIsland/1.0 (desktop lyrics; +https://arablyrics.com)\r\n",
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

fn gates() -> &'static Mutex<[Gate; 5]> {
    static GATES: OnceLock<Mutex<[Gate; 5]>> = OnceLock::new();
    GATES.get_or_init(|| Mutex::new(Default::default()))
}

/// Wait out this source's minimum interval; false when it is in a 429
/// cooldown and must be skipped. The lock is held across the sleep so two
/// worker threads cannot both slip through the same interval.
fn gate(source: Source) -> bool {
    let mut g = gates().lock().unwrap_or_else(|e| e.into_inner());
    let gate = &mut g[source as usize];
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
    let mut g = gates().lock().unwrap_or_else(|e| e.into_inner());
    g[source as usize].cooldown_until = Some(Instant::now() + COOLDOWN);
}

/// One GET through the gate, body capped. None on cooldown, 429 (which arms
/// the cooldown), any non-2xx, timeout, or an over-cap body: every source
/// treats all of those the same way, as a miss.
fn http_get(source: Source, url: &str, cap: usize) -> Option<String> {
    if !gate(source) {
        return None;
    }
    let headers = format!("{}Accept: */*\r\n", source.ua());
    let resp =
        nova_core::http::request_progress("GET", url, &headers, None, TIMEOUT_MS, &mut |got, _| {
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
// 1. Megalobiz
// ---------------------------------------------------------------------------

fn megalobiz(title: &str, artist: &str, dur: f64) -> Option<Value> {
    let mut url = format!(
        "https://api.megalobiz.com/api/public/v1/search?title={}&artist={}",
        enc(title),
        enc(artist)
    );
    if dur > 0.0 {
        url.push_str(&format!("&duration={}", dur.round() as i64));
    }
    let body = http_json(Source::Megalobiz, &url)?;
    let results = body.get("results")?.as_array()?;

    // Results are not sorted by duration match, and an Arabic search can
    // return other songs by the same artist at score 0.5: accept only above
    // threshold, then best score, then smallest duration difference.
    let want_title = normalise(title);
    let mut best: Option<(f64, f64, String, String)> = None; // score, diff, lrc_url, page url
    for r in results {
        let score = r.get("score").and_then(Value::as_f64).unwrap_or(0.0);
        let diff = r
            .get("duration_diff")
            .and_then(Value::as_f64)
            .or_else(|| {
                r.get("duration")
                    .and_then(Value::as_f64)
                    .map(|d| (d - dur).abs())
            })
            .unwrap_or(f64::MAX);
        let exact_title = r
            .get("title")
            .and_then(Value::as_str)
            .map(normalise)
            .as_deref()
            == Some(&want_title);
        let accepted = if dur > 0.0 {
            diff <= 3.0 && score >= if exact_title { 0.5 } else { 0.6 }
        } else {
            score >= if exact_title { 0.8 } else { 0.85 }
        };
        if !accepted {
            continue;
        }
        let Some(lrc_url) = r
            .get("lrc_url")
            .and_then(Value::as_str)
            .filter(|u| u.starts_with("https://"))
        else {
            continue;
        };
        let page_url = r
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let better = match &best {
            None => true,
            Some((bs, bd, _, _)) => score > *bs || (score == *bs && diff < *bd),
        };
        if better {
            best = Some((score, diff, lrc_url.to_string(), page_url));
        }
    }
    let (_, _, lrc_url, page_url) = best?;
    let lrc = http_get(Source::Megalobiz, &lrc_url, 1_000_000)?;
    let lines = parse_lrc(&lrc);
    if lines.is_empty() {
        return None;
    }
    Some(result(
        "ok",
        true,
        lines,
        "الكلمات والتوقيت من Megalobiz",
        &page_url,
        "megalobiz",
    ))
}

// ---------------------------------------------------------------------------
// 2. SyncLRC
// ---------------------------------------------------------------------------

fn synclrc(title: &str, artist: &str, dur: f64) -> Option<TimedHit> {
    let q = if artist.is_empty() {
        title.to_string()
    } else {
        format!("{artist} {title}")
    };
    let url = format!(
        "https://api.synclrc.dev/search?q={}&limit=5&offset=0",
        enc(&q)
    );
    let body = http_json(Source::SyncLrc, &url)?;
    let results = body.get("results")?.as_array()?;

    let mut best: Option<(f64, f64, &Value)> = None; // title similarity, duration diff, row
    for r in results {
        // track is often "Artist - Title"; compare against both forms.
        let track = r.get("track").and_then(Value::as_str).unwrap_or("");
        let bare = track.rsplit_once(" - ").map(|(_, t)| t).unwrap_or(track);
        let sim = similarity(title, track).max(similarity(title, bare));
        let row_dur = r.get("duration").and_then(Value::as_f64).unwrap_or(0.0);
        let diff = if dur > 0.0 && row_dur > 0.0 {
            (row_dur - dur).abs()
        } else {
            f64::MAX
        };
        let accepted = if dur > 0.0 && row_dur > 0.0 {
            diff <= 3.0 && sim >= 0.6
        } else {
            sim >= 0.85
        };
        if !accepted {
            continue;
        }
        // Artist check only within one script: عمرو دياب vs "Amr Diab" shares
        // no tokens and must not reject the right song.
        let row_artist = r.get("artist").and_then(Value::as_str).unwrap_or("");
        if !artist.is_empty()
            && !row_artist.is_empty()
            && has_arabic(artist) == has_arabic(row_artist)
            && similarity(artist, row_artist) < 0.4
        {
            continue;
        }
        let better = match &best {
            None => true,
            Some((bs, bd, _)) => sim > *bs || (sim == *bs && diff < *bd),
        };
        if better {
            best = Some((sim, diff, r));
        }
    }
    let (_, _, row) = best?;
    let lyrics = row.get("lyrics");
    let timed = lyrics
        .and_then(|l| l.get("synced"))
        .and_then(Value::as_str)
        .map(parse_lrc)
        .unwrap_or_default();
    let plain = lyrics
        .and_then(|l| l.get("plain"))
        .and_then(Value::as_str)
        .map(plain_lines)
        .filter(|l| !l.is_empty());
    Some(TimedHit {
        timed,
        plain,
        instrumental: row
            .get("instrumental")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

// ---------------------------------------------------------------------------
// 3. arablyrics.com (Arabic text; deterministic URLs, no search endpoint)
// ---------------------------------------------------------------------------

fn arablyrics(title: &str, artist: &str) -> Option<TextHit> {
    let artist_slug = slugify(artist);
    let title_slug = slugify(title);
    if artist_slug.is_empty() || title_slug.is_empty() {
        return None;
    }
    let direct = format!(
        "https://arablyrics.com/artist/{}/{}/",
        enc(&artist_slug),
        enc(&title_slug)
    );
    if let Some(html) = http_get(Source::ArabLyrics, &direct, 600_000) {
        if let Some(lines) = parse_arablyrics_page(&html) {
            return Some(TextHit { lines, url: direct });
        }
    }
    // Slug spelling differs (hamza/ة/ي variants): read the artist page and
    // match its song links by folded title slug.
    let artist_url = format!("https://arablyrics.com/artist/{}/", enc(&artist_slug));
    let html = http_get(Source::ArabLyrics, &artist_url, 600_000)?;
    let want = fold(&title_slug.replace('-', " "));
    let mut contains: Option<String> = None;
    for href in hrefs(&html) {
        // /artist/{artist}/{title}/
        let parts: Vec<&str> = href.trim_matches('/').split('/').collect();
        if parts.len() != 3 || parts[0] != "artist" {
            continue;
        }
        let song_slug = percent_decode(parts[2]);
        let folded = fold(&song_slug.replace('-', " "));
        if folded == want {
            let url = format!("https://arablyrics.com{href}");
            let page = http_get(Source::ArabLyrics, &url, 600_000)?;
            let lines = parse_arablyrics_page(&page)?;
            return Some(TextHit { lines, url });
        }
        if contains.is_none()
            && (folded.contains(&want) || want.contains(&folded))
            && !folded.is_empty()
        {
            contains = Some(href);
        }
    }
    let href = contains?;
    let url = format!("https://arablyrics.com{href}");
    let page = http_get(Source::ArabLyrics, &url, 600_000)?;
    let lines = parse_arablyrics_page(&page)?;
    Some(TextHit { lines, url })
}

/// The `<div class="lyrics">` text, or None when the markup is not what we
/// expect (no such div, under two lines, or no Arabic): fail soft to the
/// next source rather than showing something wrong.
fn parse_arablyrics_page(html: &str) -> Option<Vec<String>> {
    let inner = div_inner(html, "lyrics")?;
    let lines: Vec<String> = html_to_lines(&inner)
        .into_iter()
        .filter(|l| !is_credit_line(l))
        .collect();
    if lines.len() < 2 || !lines.iter().any(|l| has_arabic(l)) {
        return None;
    }
    Some(lines)
}

fn is_credit_line(line: &str) -> bool {
    let l = line.trim();
    [
        "كلمات:",
        "كلمات :",
        "ألحان:",
        "الحان:",
        "توزيع:",
        "غناء:",
        "الشاعر:",
        "الملحن:",
        "arablyrics",
    ]
    .iter()
    .any(|p| l.starts_with(p))
}

// ---------------------------------------------------------------------------
// 4. LRCLIB
// ---------------------------------------------------------------------------

fn lrclib(title: &str, artist: &str, dur: f64) -> Option<TimedHit> {
    let mut url = format!(
        "https://lrclib.net/api/get?artist_name={}&track_name={}",
        enc(artist),
        enc(title)
    );
    if dur > 0.0 {
        url.push_str(&format!("&duration={}", dur.round() as i64));
    }
    let body = http_json(Source::LrcLib, &url)?;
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

// ---------------------------------------------------------------------------
// 5. Genius (text only; 403 from some networks, which is just a miss)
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
/// reports no artist.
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
        "hd",
        "4k",
        "mv",
    ];
    for (open, close) in [('(', ')'), ('[', ']')] {
        loop {
            let Some(start) = title.find(open) else { break };
            let Some(end_rel) = title[start..].find(close) else {
                break;
            };
            let inside = title[start + 1..start + end_rel].to_lowercase();
            if NOISE.iter().any(|w| inside.contains(w)) {
                title.replace_range(start..=start + end_rel, " ");
            } else {
                break;
            }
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
            '\u{0640}' | '\u{064B}'..='\u{0652}' | '\u{0670}' => None, // tatweel, harakat
            'أ' | 'إ' | 'آ' => Some('ا'),
            'ة' => Some('ه'),
            'ى' => Some('ي'),
            'ؤ' => Some('و'),
            'ئ' => Some('ي'),
            _ => Some(c),
        })
        .collect()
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

/// 1.0 exact (normalised), 0.8 one contains the other, else token Jaccard.
fn similarity(a: &str, b: &str) -> f64 {
    let (a, b) = (normalise(a), normalise(b));
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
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

/// arablyrics URL slug: lowercase, diacritics stripped, runs of anything that
/// is not a letter/digit become one hyphen. Arabic letters (hamza forms
/// included) are kept; the caller percent-encodes.
fn slugify(s: &str) -> String {
    let mut out = String::new();
    for c in s.to_lowercase().chars() {
        if matches!(c, '\u{0640}' | '\u{064B}'..='\u{0652}' | '\u{0670}') {
            continue;
        }
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
            if let Ok(b) = u8::from_str_radix(hex, 16) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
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
// HTML bits (arablyrics / Genius): deliberately small and fail-soft
// ---------------------------------------------------------------------------

fn hrefs(html: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(pos) = rest.find("href=\"") {
        let after = &rest[pos + 6..];
        let Some(end) = after.find('"') else { break };
        out.push(after[..end].to_string());
        rest = &after[end..];
    }
    out
}

/// Inner HTML of the first `<div class="… {class} …">`, walking nested divs
/// to the matching close. None when there is no such div.
fn div_inner(html: &str, class: &str) -> Option<String> {
    let mut rest = html;
    loop {
        let pos = rest.find("class=\"")?;
        let after = &rest[pos + 7..];
        let end = after.find('"')?;
        if after[..end].split_whitespace().any(|c| c == class) {
            let open_end = after[end..].find('>')? + end;
            let (inner, _) = div_body(&after[open_end + 1..])?;
            return Some(inner.to_string());
        }
        rest = &after[end..];
    }
}

/// Given the HTML just after a `<div …>` opening tag, return its inner HTML
/// and how many bytes it spans (inner + closing tag).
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
// None of Megalobiz/SyncLRC/LRCLIB exposes a translation field (checked
// live), and Genius is the only source here that publishes translations as
// their own pages ("Genius English Translations" / "Genius Arabic
// Translations"). So a translation is accepted only when the source itself
// labels it one - explicit marker in the result title or artist - the base
// title matches, and the fetched text really is in the target language.
// A transliteration (Arabic song in Latin letters) is not a translation,
// an alternate-language song by the same artist is not a translation, and
// nothing is machine-translated here: no published translation = null, and
// the UI says so plainly.

/// Majority script of a text: "ar", "en" (Latin), or "other".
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

fn megalobiz_translation(
    title: &str,
    artist: &str,
    dur: f64,
    target: &str,
    original: &[Line],
) -> Option<Value> {
    let label = if target == "en" {
        "English Translation"
    } else {
        "Arabic Translation"
    };
    let mut url = format!(
        "https://api.megalobiz.com/api/public/v1/search?title={}&artist={}",
        enc(&format!("{title} {label}")),
        enc(artist)
    );
    if dur > 0.0 {
        url.push_str(&format!("&duration={}", dur.round() as i64));
    }
    let body = http_json(Source::Megalobiz, &url)?;
    for r in body.get("results")?.as_array()? {
        let rt = r.get("title").and_then(Value::as_str).unwrap_or("");
        let ra = r.get("artist").and_then(Value::as_str).unwrap_or("");
        if !translation_accept(rt, ra, title, target) {
            continue;
        }
        let score = r.get("score").and_then(Value::as_f64).unwrap_or(0.0);
        let diff = r
            .get("duration_diff")
            .and_then(Value::as_f64)
            .unwrap_or(f64::MAX);
        if score < 0.6 || (dur > 0.0 && diff > 3.0) {
            continue;
        }
        let lrc_url = r.get("lrc_url").and_then(Value::as_str)?;
        let lrc = http_get(Source::Megalobiz, lrc_url, 1_000_000)?;
        let text: Vec<String> = parse_lrc(&lrc).into_iter().map(|l| l.text).collect();
        if !target_lang_ok(&text, target) {
            return None;
        }
        let page = r.get("url").and_then(Value::as_str).unwrap_or("");
        return Some(translation_value(
            text,
            original,
            dur,
            "ترجمة منشورة من Megalobiz",
            page,
            "megalobiz",
            target,
        ));
    }
    None
}

fn synclrc_translation(
    title: &str,
    artist: &str,
    dur: f64,
    target: &str,
    original: &[Line],
) -> Option<Value> {
    let label = if target == "en" {
        "English translation"
    } else {
        "Arabic translation"
    };
    let q = format!("{artist} {title} {label}");
    let url = format!(
        "https://api.synclrc.dev/search?q={}&limit=5&offset=0",
        enc(&q)
    );
    let body = http_json(Source::SyncLrc, &url)?;
    for r in body.get("results")?.as_array()? {
        let track = r.get("track").and_then(Value::as_str).unwrap_or("");
        let ra = r.get("artist").and_then(Value::as_str).unwrap_or("");
        if !translation_accept(track, ra, title, target) {
            continue;
        }
        let row_dur = r.get("duration").and_then(Value::as_f64).unwrap_or(0.0);
        if dur > 0.0 && row_dur > 0.0 && (row_dur - dur).abs() > 3.0 {
            continue;
        }
        let text = r
            .get("lyrics")
            .and_then(|l| l.get("plain"))
            .and_then(Value::as_str)
            .map(plain_lines)
            .unwrap_or_default();
        if !target_lang_ok(&text, target) {
            return None;
        }
        return Some(translation_value(
            text,
            original,
            dur,
            "ترجمة منشورة من SyncLRC",
            "",
            "synclrc",
            target,
        ));
    }
    None
}

fn lrclib_translation(
    title: &str,
    artist: &str,
    dur: f64,
    target: &str,
    original: &[Line],
) -> Option<Value> {
    let label = if target == "en" {
        "English Translation"
    } else {
        "Arabic Translation"
    };
    let mut url = format!(
        "https://lrclib.net/api/get?artist_name={}&track_name={}",
        enc(artist),
        enc(&format!("{title} ({label})"))
    );
    if dur > 0.0 {
        url.push_str(&format!("&duration={}", dur.round() as i64));
    }
    let body = http_json(Source::LrcLib, &url)?;
    let rt = body.get("trackName").and_then(Value::as_str).unwrap_or("");
    let ra = body.get("artistName").and_then(Value::as_str).unwrap_or("");
    if !translation_accept(rt, ra, title, target) {
        return None;
    }
    let text = body
        .get("plainLyrics")
        .and_then(Value::as_str)
        .map(plain_lines)
        .unwrap_or_default();
    if !target_lang_ok(&text, target) {
        return None;
    }
    Some(translation_value(
        text,
        original,
        dur,
        "ترجمة منشورة من LRCLIB",
        "",
        "lrclib",
        target,
    ))
}

/// Attach lang/kind and, for an ok result in Arabic or English, a published
/// translation into the other language when one is explicitly labelled as
/// such by its source. Sequential and throttled like the original search;
/// the whole payload (both variants) is what the cache stores, so switching
/// language in the view never refetches.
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
    let found = genius_translation(title, artist, target, &original, dur)
        .or_else(|| megalobiz_translation(title, artist, dur, target, &original))
        .or_else(|| synclrc_translation(title, artist, dur, target, &original))
        .or_else(|| lrclib_translation(title, artist, dur, target, &original));
    if let Some(t) = found {
        out["translation"] = t;
    }
}

// ---------------------------------------------------------------------------
// Tests (pure functions only; no network)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lrc_metadata_skipped_and_multi_tag() {
        let lrc = "[ar:Ed Sheeran]\n[ti:Shape of You]\n[length:03:53]\n[re:Megalobiz]\n\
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
    fn slugify_arabic_and_latin() {
        assert_eq!(slugify("عمرو دياب"), "عمرو-دياب");
        assert_eq!(slugify("تملي معاك"), "تملي-معاك");
        assert_eq!(slugify("  Shape of You! "), "shape-of-you");
        assert_eq!(slugify("أحلى دنيا"), "أحلى-دنيا");
    }

    #[test]
    fn arablyrics_div_parse() {
        let html = "<article class=\"song\"><div class=\"meta\">كلمات: فلان</div>\
                    <div class=\"lyrics\"><p>تملي معاك ولو حتى بعيد عني<br>في قلبي هواك</p>\
                    <div class=\"note\">arablyrics</div><p>تملي معاك &amp; تملي في بالي</p></div>\
                    <div class=\"more\">أغاني أخرى</div></article>";
        let lines = parse_arablyrics_page(html).expect("lyrics div parses");
        assert_eq!(lines[0], "تملي معاك ولو حتى بعيد عني");
        assert_eq!(lines[1], "في قلبي هواك");
        assert!(lines.iter().any(|l| l.contains('&')));
        assert!(!lines.iter().any(|l| l.contains("أغاني أخرى")));
        // Fail soft: no div, or no Arabic, is a miss.
        assert!(parse_arablyrics_page("<div class=\"other\">تملي معاك<br>في قلبي</div>").is_none());
        assert!(parse_arablyrics_page("<div class=\"lyrics\">hello<br>world</div>").is_none());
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
    fn percent_decode_arabic_slug() {
        assert_eq!(
            percent_decode("%D8%AA%D9%85%D9%84%D9%8A-%D9%85%D8%B9%D8%A7%D9%83"),
            "تملي-معاك"
        );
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
}
