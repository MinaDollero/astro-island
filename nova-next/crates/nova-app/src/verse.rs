//! A random Bible verse on the island at the times Settings › Bible lists
//! (pages/views/verse.js; the schedule lives in verse-schedule.json, below). The verse comes
//! from psalia.com: its 365-reading pool (ar/data/verse-readings.json — the file the
//! random-verse page itself draws from client-side; the server-rendered page always
//! carries the same first reading), kept on disk for a day (psalia-pool.json in the data
//! folder, below) so a restart doesn't re-download ~800 KB, quoted exactly as published,
//! with reference,
//! translation and read-in-context / whole-chapter links. The pool is whole-Bible
//! (365 readings across 52 books; Psalms are 85 of them) and the pick is uniform across
//! the whole pool — nothing filters it to Psalms. Fallbacks stay whole-Bible too: a stale
//! disk-cached pool, then the static page's one reading, then no verse at all. The older
//! st-takla.org psalm pages are NOT a verse fallback any more (they would quietly make
//! fallback days Psalms-only); they remain only as the Psalms player's text source
//! (fetch_psalm_verses, windows-1256, parsed psalms cached in memory, at most CACHE_CAP).
//! The passage reader (verse-chapter) fetches psalia's per-book JSON
//! (ar/data/{CODE}.json) and serves one chapter, cached in memory. No verse is ever made
//! up: a page that doesn't parse the way
//! the verified markup does yields nothing, and that slot simply shows no verse. The island
//! prefetches one verse ahead, so the slot itself never waits on the network.
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
    time::{SystemTime, UNIX_EPOCH},
};

use serde_json::{json, Value};

/// Parsed psalms kept in memory; the oldest goes when a new one arrives past this.
const CACHE_CAP: usize = 10;
/// Chapters kept for the passage reader; the oldest goes past this.
const CHAPTER_CACHE_CAP: usize = 10;
/// One descriptive request per uncached psalm, never on the UI thread (router.rs `later`).
const USER_AGENT: &str = "AstroIsland/1.0 (desktop verse; +https://st-takla.org)";
const PSALIA_URL: &str = "https://www.psalia.com/ar/random-bible-verse/";
/// The pool the page itself draws from (verse-tools.js fetches it client-side; the
/// server-rendered page always carries the same first reading, so a fresh GET of the
/// page is NOT a fresh verse — verified live). 365 readings, ~800 KB, cached in memory
/// per run and on disk for POOL_CACHE_TTL_SECS (below).
const PSALIA_POOL_URL: &str = "https://www.psalia.com/ar/data/verse-readings.json";
/// The pool's disk cache in the data folder (nova_core::settings::dir): the raw response
/// bytes exactly as fetched, so the parser sees the same input online or off and no
/// wrapper/re-serialisation can drift from what psalia published. Its age is the file's
/// mtime — no sidecar or fetched-at field to keep in sync.
const POOL_CACHE_FILE: &str = "psalia-pool.json";
/// How long the disk cache is served without touching the network. A day: the pool is a
/// fixed set of readings, so this only bounds how stale a changed pool can be, while a
/// restart within the day costs one disk read instead of an ~800 KB download.
const POOL_CACHE_TTL_SECS: u64 = 24 * 60 * 60;
const PSALIA_UA: &str = "AstroIsland/1.0 (desktop verse; +https://www.psalia.com)";
const TIMEOUT_MS: i32 = 8_000;
/// A psalm page is ~150 KB; anything far bigger is not the page we asked for.
const MAX_BYTES: usize = 2 * 1024 * 1024;

#[derive(Default)]
struct Cache {
    /// psalm number -> its verses, (verse number, text) in published order
    psalms: HashMap<u32, Vec<(u32, String)>>,
    /// insertion order, for evicting the oldest past CACHE_CAP
    order: Vec<u32>,
    /// chapters fetched for the passage reader, (book code, chapter) -> payload
    chapters: HashMap<(String, u32), Value>,
    chapter_order: Vec<(String, u32)>,
    /// the psalia verse shown last, by its code ("PSA:46:10")
    last_code: Option<String>,
    /// psalia's 365-reading pool, loaded once per run (fresh disk cache or network)
    pool: Option<Vec<PsaliaVerse>>,
}

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

fn with_cache<R>(f: impl FnOnce(&mut Cache) -> R) -> R {
    let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(Cache::default))
}

/// A small xorshift64* seeded from the system time (and a counter, so two calls in the same
/// nanosecond still differ). No `rand` dependency for picking a verse.
fn next_random() -> u64 {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mut x = nanos
        ^ COUNTER
            .fetch_add(0x9E37_79B9_7F4A_7C15, Ordering::Relaxed)
            .wrapping_mul(0xBF58_476D_1CE4_E5B9)
        ^ (std::process::id() as u64) << 32;
    if x == 0 {
        x = 0x2545_F491_4F6C_DD1D;
    }
    for _ in 0..3 {
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
    }
    x.wrapping_mul(0x2545_F491_4F6C_DD1D)
}

/// 0..n (n > 0), from the high bits.
fn below(n: usize) -> usize {
    ((next_random() >> 32) as usize).wrapping_mul(n) >> 32
}

/// Fetches and parses one psalm page. Worker thread only (blocking HTTP).
fn fetch_psalm(n: u32) -> Option<Vec<(u32, String)>> {
    let url = crate::psalms::source_url(n as i64)?;
    let headers = format!("User-Agent: {USER_AGENT}\r\nAccept: text/html\r\n");
    let r = nova_core::http::request("GET", &url, &headers, None, TIMEOUT_MS).ok()?;
    if !r.ok() || r.body.len() > MAX_BYTES {
        nova_core::log::info(&format!(
            "verse: psalm {n} page not usable (HTTP {})",
            r.status
        ));
        return None;
    }
    let verses = parse_verses(&decode_cp1256(&r.body));
    if verses.len() < 2 {
        nova_core::log::info(&format!("verse: psalm {n} page did not parse"));
        return None;
    }
    Some(verses)
}

/// The verses of a psalm, from the cache or fetched once and cached: (verse number, text) in
/// published order, None when the page can't be fetched or parsed. Shared by "verse-get"
/// (random_verse below) and "psalms-text" (router.rs: the island Psalms player's estimated
/// text sync), so both ride the one parser and the one CACHE_CAP cache. Worker thread only
/// (blocking HTTP on a miss); the lock is never held across the request.
pub fn fetch_psalm_verses(n: u32) -> Option<Vec<(u32, String)>> {
    if let Some(v) = with_cache(|c| c.psalms.get(&n).cloned()) {
        return Some(v);
    }
    let verses = fetch_psalm(n)?;
    with_cache(|c| {
        if !c.psalms.contains_key(&n) {
            c.order.push(n);
            while c.order.len() > CACHE_CAP {
                let old = c.order.remove(0);
                c.psalms.remove(&old);
            }
        }
        c.psalms.insert(n, verses.clone());
    });
    Some(verses)
}

/// Unix seconds now, 0 when the clock is before the epoch (then every cache file looks
/// future-dated and stale, so the pool is refetched rather than trusted).
fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// The disk-cached pool and whether it is still fresh, or None when there is no usable
/// cache: missing, bigger than MAX_BYTES (checked from the metadata first, so a huge
/// file is never read into memory), unreadable, or parsing to fewer than 2 readings —
/// all corrupt as far as the caller is concerned, and refetched. A stale-but-usable
/// pool is returned too, as the fallback when the refetch fails. Worker thread only.
fn read_pool_cache() -> Option<(Vec<PsaliaVerse>, bool)> {
    let path = nova_core::settings::dir().join(POOL_CACHE_FILE);
    let meta = std::fs::metadata(&path).ok()?;
    if meta.len() > MAX_BYTES as u64 {
        nova_core::log::info("verse: psalia pool cache oversized; ignoring it");
        return None;
    }
    // an mtime we can't read (or before the epoch) ages the cache out, never freshens it
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let bytes = std::fs::read(&path).ok()?;
    if bytes.len() > MAX_BYTES {
        return None; // grew between the metadata and the read
    }
    let pool = parse_psalia_pool(&bytes);
    if pool.len() < 2 {
        nova_core::log::info("verse: psalia pool cache did not parse; ignoring it");
        return None;
    }
    Some((pool, cache_fresh(mtime, now_secs(), POOL_CACHE_TTL_SECS)))
}

/// Writes the raw pool bytes to the disk cache atomically (a uniquely named tmp file,
/// synced, then renamed over the cache — the settings Store's pattern, but raw bytes
/// rather than its pretty-printed JSON Value). Only ever called with bytes that already
/// parsed to at least 2 readings within MAX_BYTES. Best-effort: a failed write is logged
/// and the pool is still served from memory; the next run simply downloads it again.
fn write_pool_cache(bytes: &[u8]) {
    static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);
    let dir = nova_core::settings::dir();
    let tmp = dir.join(format!(
        "{POOL_CACHE_FILE}.tmp-{}-{}",
        std::process::id(),
        TMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let r = std::fs::create_dir_all(&dir).and_then(|_| {
        use std::io::Write;
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        // an antivirus scanning the new file can hold it a moment (as in Store::save)
        let file = dir.join(POOL_CACHE_FILE);
        let mut last = Ok(());
        for i in 0..4 {
            last = std::fs::rename(&tmp, &file);
            if last.is_ok() {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(15 << i));
        }
        let _ = std::fs::remove_file(&tmp);
        last
    });
    if let Err(e) = r {
        nova_core::log::info(&format!("verse: psalia pool cache not written: {e}"));
    }
}

/// The pool over the network: the raw bytes (for the disk cache) and the parsed pool,
/// or None when the request fails, the body is oversized, or it parses to fewer than
/// 2 readings. Worker thread only (blocking HTTP).
fn fetch_psalia_pool_network() -> Option<(Vec<u8>, Vec<PsaliaVerse>)> {
    let headers = format!("User-Agent: {PSALIA_UA}\r\nAccept: application/json\r\n");
    let r = nova_core::http::request("GET", PSALIA_POOL_URL, &headers, None, TIMEOUT_MS).ok()?;
    if !r.ok() || r.body.len() > MAX_BYTES {
        nova_core::log::info(&format!(
            "verse: psalia pool not usable (HTTP {})",
            r.status
        ));
        return None;
    }
    let pool = parse_psalia_pool(&r.body);
    if pool.len() < 2 {
        nova_core::log::info("verse: psalia pool did not parse");
        return None;
    }
    Some((r.body, pool))
}

/// psalia's reading pool. Fallback order: memory (loaded earlier this run), then a fresh
/// disk cache (no network at all), then the network (a success refreshes the disk cache
/// and memory), then a stale disk cache when the network fails. None only when there is
/// no usable cache and the fetch fails too (the caller then tries the page itself,
/// then shows no verse). A stale pool served after a failed refetch is deliberately NOT kept in
/// memory, so the next verse slot retries the refresh instead of staying stale all run;
/// this runs only on the prefetch, never at boot and never on the UI thread, and the
/// lock is never held across the request or the disk read.
fn fetch_psalia_pool() -> Option<Vec<PsaliaVerse>> {
    if let Some(pool) = with_cache(|c| c.pool.clone()) {
        return Some(pool);
    }
    let cached = read_pool_cache();
    if let Some((pool, true)) = &cached {
        with_cache(|c| c.pool = Some(pool.clone()));
        return Some(pool.clone());
    }
    if let Some((bytes, pool)) = fetch_psalia_pool_network() {
        write_pool_cache(&bytes);
        with_cache(|c| c.pool = Some(pool.clone()));
        return Some(pool);
    }
    if let Some((pool, false)) = cached {
        nova_core::log::info("verse: psalia pool refresh failed; serving the stale cache");
        return Some(pool);
    }
    None
}

/// The random-verse page itself, parsed. Only a fallback for when the pool can't be
/// fetched: the page is static and always carries the same first reading.
fn fetch_psalia_page() -> Option<PsaliaVerse> {
    let headers = format!("User-Agent: {PSALIA_UA}\r\nAccept: text/html\r\n");
    let r = nova_core::http::request("GET", PSALIA_URL, &headers, None, TIMEOUT_MS).ok()?;
    if !r.ok() || r.body.len() > MAX_BYTES {
        return None;
    }
    parse_psalia(&String::from_utf8(r.body).ok()?)
}

fn psalia_value(v: &PsaliaVerse) -> Value {
    let mut seg = v.code.split(':');
    let (book, chapter, verse) = (seg.next(), seg.next(), seg.next());
    json!({
        "book": book,
        "chapter": chapter.and_then(|c| c.parse::<u32>().ok()),
        "verse": verse.and_then(|c| c.parse::<u32>().ok()),
        "text": v.text,
        "ref": v.reference,
        "reference": v.reference,
        "translation": v.translation,
        "code": v.code,
        "contextUrl": v.context_url,
        "chapterUrl": v.chapter_url,
        "source": "psalia",
        "url": PSALIA_URL,
    })
}

/// Uniform pick across the whole pool (no book filter anywhere), avoiding only the
/// verse shown last when there is a choice.
fn pick_index<'a>(
    len: usize,
    last_code: Option<&str>,
    code_at: impl Fn(usize) -> &'a str,
) -> usize {
    let mut i = below(len);
    if len > 1 && last_code == Some(code_at(i)) {
        i = (i + 1 + below(len - 1)) % len;
    }
    i
}

/// Channel "verse-get": one random verse as {text, ref, reference, translation, code,
/// book, chapter, verse, contextUrl, chapterUrl, source, url}. psalia's whole-Bible pool
/// is the source, picked uniformly avoiding the verse shown last; the static page (also
/// whole-Bible pool stock) is the only fallback, then null — never a Psalms-only verse.
/// Runs on a worker thread (router.rs `later`).
pub fn random_verse() -> Value {
    if let Some(pool) = fetch_psalia_pool() {
        let last = with_cache(|c| c.last_code.clone());
        let i = pick_index(pool.len(), last.as_deref(), |i| pool[i].code.as_str());
        let v = &pool[i];
        with_cache(|c| c.last_code = Some(v.code.clone()));
        return psalia_value(v);
    }
    if let Some(v) = fetch_psalia_page() {
        if with_cache(|c| c.last_code.as_deref() != Some(v.code.as_str())) {
            with_cache(|c| c.last_code = Some(v.code.clone()));
            return psalia_value(&v);
        }
    }
    Value::Null
}

/// A psalia book code as the pool spells them ("PSA", "MAT", "1JO"): 2-4 chars,
/// uppercase ASCII letters/digits, at least one letter. Anything else never reaches a URL.
pub fn valid_book_code(code: &str) -> bool {
    (2..=4).contains(&code.len())
        && code
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        && code.chars().any(|c| c.is_ascii_uppercase())
}

/// Channel "verse-chapter": one chapter of any book for the in-app passage reader,
/// {code, book, chapter, translation, verses: [{n, t}], url}, or null when the code or
/// chapter is out of range or the book can't be fetched/parsed. Fetches psalia's
/// per-book JSON once per chapter (memory cache, CHAPTER_CACHE_CAP chapters), worker
/// thread only, 8 s timeout, descriptive UA. The whole book file is downloaded (the
/// largest, Genesis, is ~380 KB) but only the asked chapter is kept.
pub fn chapter(code: &str, chapter: u32) -> Value {
    if !valid_book_code(code) || !(1..=200).contains(&chapter) {
        return Value::Null;
    }
    let key = (code.to_string(), chapter);
    if let Some(v) = with_cache(|c| c.chapters.get(&key).cloned()) {
        return v;
    }
    let url = format!("https://www.psalia.com/ar/data/{code}.json");
    let headers = format!("User-Agent: {PSALIA_UA}\r\nAccept: application/json\r\n");
    let Ok(r) = nova_core::http::request("GET", &url, &headers, None, TIMEOUT_MS) else {
        return Value::Null;
    };
    if !r.ok() || r.body.len() > MAX_BYTES {
        nova_core::log::info(&format!(
            "verse: book {code} not usable (HTTP {})",
            r.status
        ));
        return Value::Null;
    }
    let Some((book, verses)) = parse_book_chapter(&r.body, chapter) else {
        nova_core::log::info(&format!(
            "verse: book {code} chapter {chapter} did not parse"
        ));
        return Value::Null;
    };
    let v = json!({
        "code": code,
        "book": book,
        "chapter": chapter,
        "translation": "ترجمة فان دايك (AVD)",
        "verses": verses.iter().map(|(n, t)| json!({ "n": n, "t": t })).collect::<Vec<_>>(),
        "url": format!("https://www.psalia.com/ar/read/?book={code}&chapter={chapter}"),
    });
    with_cache(|c| {
        if !c.chapters.contains_key(&key) {
            c.chapter_order.push(key.clone());
            while c.chapter_order.len() > CHAPTER_CACHE_CAP {
                let old = c.chapter_order.remove(0);
                c.chapters.remove(&old);
            }
        }
        c.chapters.insert(key, v.clone());
    });
    v
}

// ---- the verse schedule (Settings › Bible): an editable list of times of day ----

/// Where the schedule lives in the data folder. Its own file: feature keys hold scalars,
/// not lists (the same reason psalm favourites have psalms.json).
pub const SCHEDULE_FILE: &str = "verse-schedule.json";
/// Most rows the list may hold; more than a verse an hour is not a schedule, it's a feed.
const SCHEDULE_CAP: usize = 24;

/// The default schedule: the seven Agpeya hours, all on — the behaviour before the list
/// became editable, now simply its starting point.
pub fn default_schedule() -> Value {
    json!([
        { "time": "06:00", "enabled": true },
        { "time": "09:00", "enabled": true },
        { "time": "12:00", "enabled": true },
        { "time": "15:00", "enabled": true },
        { "time": "18:00", "enabled": true },
        { "time": "21:00", "enabled": true },
        { "time": "00:00", "enabled": true },
    ])
}

/// A schedule as the island and Settings both read it: [{time: "HH:MM", enabled}], valid
/// 24-hour times only, duplicates merged (enabled wins), sorted, capped. Anything that
/// isn't a list of such rows normalises to the default, so a hand-edited or corrupt file
/// can never wedge the island's timer. An empty list is kept empty: the user deleted
/// every row on purpose (the master switch is bibleVerse; this is the list).
pub fn normalize_schedule(v: &Value) -> Value {
    let Some(rows) = v.as_array() else {
        return default_schedule();
    };
    let mut out: Vec<(String, bool)> = Vec::new();
    for row in rows {
        let (time, enabled) = match row {
            Value::String(t) => (t.as_str(), true),
            _ => (
                row["time"].as_str().unwrap_or(""),
                row["enabled"].as_bool().unwrap_or(true),
            ),
        };
        let Some(time) = valid_time(time) else {
            continue;
        };
        match out.iter_mut().find(|(t, _)| *t == time) {
            Some((_, e)) => *e = *e || enabled,
            None => out.push((time, enabled)),
        }
    }
    out.sort();
    out.truncate(SCHEDULE_CAP);
    Value::Array(
        out.into_iter()
            .map(|(time, enabled)| json!({ "time": time, "enabled": enabled }))
            .collect(),
    )
}

/// "H:MM" / "HH:MM" as zero-padded "HH:MM", or None when it isn't a time of day.
fn valid_time(t: &str) -> Option<String> {
    let (h, m) = t.trim().split_once(':')?;
    if h.is_empty() || h.len() > 2 || m.len() != 2 {
        return None;
    }
    let h: u32 = h.parse().ok()?;
    let m: u32 = m.parse().ok()?;
    (h < 24 && m < 60).then(|| format!("{h:02}:{m:02}"))
}

/// The saved schedule, or the Agpeya default when none is saved yet.
pub fn load_schedule(store: &nova_core::settings::Store) -> Value {
    match store.load(SCHEDULE_FILE) {
        Some(v) => normalize_schedule(&v["times"]),
        None => default_schedule(),
    }
}

/// Saves a schedule (normalised first) and answers with what was saved, so Settings and
/// the island both show the same list the file holds.
pub fn save_schedule(store: &nova_core::settings::Store, v: &Value) -> Value {
    let times = normalize_schedule(v);
    let _ = store.save(SCHEDULE_FILE, &json!({ "times": times }));
    times
}

// PURE-BEGIN: decoding, parsing and the pool cache's age decision, no I/O. Kept between these
// markers so the same code can be exercised against saved st-takla.org pages outside the
// Windows app.

/// windows-1256 for bytes 0x80..=0xFF (0x00..=0x7F are ASCII). Hand-rolled instead of an
/// `encoding_rs` dependency: the table is the whole of the encoding, the Arabic block
/// (0xC1..=0xED and friends) is exact, and the app gains no new crate for one page type.
/// Verified against the live Psalm 1/23/119/150 pages (verse 1 of each decodes as published).
#[rustfmt::skip]
const CP1256_HIGH: [char; 128] = [
    '€', 'پ', '‚', 'ƒ', '„', '…', '†', '‡', // 0x80
    'ˆ', '‰', 'ٹ', '‹', 'Œ', 'چ', 'ژ', 'ڈ', // 0x88
    'گ', '‘', '’', '“', '”', '•', '–', '—', // 0x90
    'ک', '™', 'ڑ', '›', 'œ', '\u{200c}', '\u{200d}', 'ں', // 0x98
    '\u{a0}', '،', '¢', '£', '¤', '¥', '¦', '§', // 0xa0
    '¨', '©', 'ھ', '«', '¬', '\u{ad}', '®', '¯', // 0xa8
    '°', '±', '²', '³', '´', 'µ', '¶', '·', // 0xb0
    '¸', '¹', '؛', '»', '¼', '½', '¾', '؟', // 0xb8
    'ہ', 'ء', 'آ', 'أ', 'ؤ', 'إ', 'ئ', 'ا', // 0xc0
    'ب', 'ة', 'ت', 'ث', 'ج', 'ح', 'خ', 'د', // 0xc8
    'ذ', 'ر', 'ز', 'س', 'ش', 'ص', 'ض', '×', // 0xd0
    'ط', 'ظ', 'ع', 'غ', 'ـ', 'ف', 'ق', 'ك', // 0xd8
    'à', 'ل', 'â', 'م', 'ن', 'ه', 'و', 'ç', // 0xe0
    'è', 'é', 'ê', 'ë', 'ى', 'ي', 'î', 'ï', // 0xe8
    'ً', 'ٌ', 'ٍ', 'َ', 'ô', 'ُ', 'ِ', '÷', // 0xf0
    'ّ', 'ù', 'ْ', 'û', 'ü', '\u{200e}', '\u{200f}', 'ے', // 0xf8
];

/// Decodes a windows-1256 page (the charset st-takla.org serves its psalm pages in).
pub fn decode_cp1256(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| {
            if b < 0x80 {
                b as char
            } else {
                CP1256_HIGH[(b - 0x80) as usize]
            }
        })
        .collect()
}

/// Strips tags from a fragment, keeping the text between them.
fn strip_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        match rest[i..].find('>') {
            Some(j) => rest = &rest[i + j + 1..],
            None => return out, // an unterminated tag: the rest is not text
        }
    }
    out.push_str(rest);
    out
}

/// The HTML entities a verse could carry, decoded; anything unknown is left as written.
fn decode_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let Some(j) = rest[i..].find(';').filter(|&j| j <= 10) else {
            out.push('&');
            rest = &rest[i + 1..];
            continue;
        };
        let ent = &rest[i + 1..i + j];
        let decoded = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            _ => ent
                .strip_prefix("#x")
                .or_else(|| ent.strip_prefix("#X"))
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match decoded {
            Some(c) => {
                out.push(c);
                rest = &rest[i + j + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[i + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// One verse block's (number, text), or None when the block isn't a verse. The verified markup:
/// `<p dir="rtl" align="justify"><font …>N</font><span …></span><strong><span …>TEXT</span></strong></p>`
/// The text is quoted exactly as published; only whitespace is normalised (the page wraps lines
/// mid-verse).
fn parse_block(block: &str, lower: &str) -> Option<(u32, String)> {
    // the verse number: the text of the first <font …>…</font>
    let font = lower.find("<font")?;
    let num_start = font + lower[font..].find('>')? + 1;
    let num_end = num_start + lower[num_start..].find("</font>")?;
    let number: u32 = strip_tags(&block[num_start..num_end]).trim().parse().ok()?;
    if number == 0 {
        return None;
    }
    // the verse itself: inside <strong>…</strong>
    let strong = lower.find("<strong>")? + "<strong>".len();
    let strong_end = strong + lower[strong..].find("</strong>")?;
    let text = decode_entities(&strip_tags(&block[strong..strong_end]));
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    // a verse of the Arabic Psalms: refuse anything that isn't Arabic text, rather than
    // showing whatever a changed page put in this shape
    if text.is_empty() || !text.chars().any(|c| ('\u{0600}'..='\u{06FF}').contains(&c)) {
        return None;
    }
    Some((number, text))
}

/// Every numbered verse on a psalm page, in published order. Blocks in the same shape that
/// aren't verses (the "related pages" image at the foot of the page) are skipped, as is a
/// repeated number. An empty result means the page didn't parse: no verse, never wrong text.
pub fn parse_verses(html: &str) -> Vec<(u32, String)> {
    const OPEN: &str = "<p dir=\"rtl\" align=\"justify\">";
    let lower = html.to_ascii_lowercase();
    let mut verses: Vec<(u32, String)> = Vec::new();
    let mut at = 0;
    while let Some(i) = lower[at..].find(OPEN) {
        let start = at + i + OPEN.len();
        let Some(j) = lower[start..].find("</p>") else {
            break;
        };
        let end = start + j;
        if let Some((number, text)) = parse_block(&html[start..end], &lower[start..end]) {
            if !verses.iter().any(|(n, _)| *n == number) {
                verses.push((number, text));
            }
        }
        at = end + "</p>".len();
    }
    verses
}

/// A verse from psalia.com, as published.
#[derive(Clone)]
pub struct PsaliaVerse {
    pub text: String,
    /// "المزامير 46:10" — the cite's first part
    pub reference: String,
    /// "ترجمة فان دايك (AVD)" — the cite's last part, when it carries one
    pub translation: Option<String>,
    /// data-current-verse, "PSA:46:10" (book code : chapter : verse)
    pub code: String,
    /// اقرأ المقطع في سياقه: the chapter page anchored at the verse
    pub context_url: String,
    /// اقرأ الأصحاح كاملًا: the chapter page from its start
    pub chapter_url: String,
}

/// The text of the first element carrying `attr` (e.g. data-selected-text): from the end of
/// its opening tag to its closing tag, tags stripped, entities decoded, whitespace folded.
fn attr_text(html: &str, lower: &str, attr: &str) -> Option<String> {
    let at = lower.find(attr)?;
    let start = at + lower[at..].find('>')? + 1;
    let end = start + lower[start..].find("</")?;
    let text = decode_entities(&strip_tags(&html[start..end]));
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (!text.is_empty()).then_some(text)
}

/// The value of `attr="…"` (first occurrence), entity-decoded.
fn attr_value(html: &str, lower: &str, attr: &str) -> Option<String> {
    let at = lower.find(&format!("{attr}=\""))? + attr.len() + 2;
    let end = at + html[at..].find('"')?;
    let v = decode_entities(&html[at..end]);
    (!v.trim().is_empty()).then(|| v.trim().to_string())
}

/// An href resolved against psalia.com. Only same-site paths are taken as written; an
/// absolute psalia.com URL is kept, anything else is refused (the page is not ours to
/// trust with an address the app will open).
fn resolve_psalia(href: &str) -> Option<String> {
    let href = href.trim();
    if let Some(path) = href.strip_prefix('/') {
        if path.starts_with('/') {
            return None; // protocol-relative: another host in disguise
        }
        return Some(format!("https://www.psalia.com/{path}"));
    }
    let lower = href.to_ascii_lowercase();
    (lower.starts_with("https://www.psalia.com/") || lower.starts_with("https://psalia.com/"))
        .then(|| href.to_string())
}

/// The read link the page itself offers (اقرأ الأصحاح كاملًا): the first anchor whose href
/// goes to /ar/read/ with a book and chapter. Taken from the markup, not rebuilt, so a
/// change in their URL shape doesn't break it.
fn read_href(html: &str, lower: &str) -> Option<String> {
    let mut at = 0;
    while let Some(i) = lower[at..].find("href=\"") {
        let start = at + i + "href=\"".len();
        let Some(j) = html[start..].find('"') else {
            break;
        };
        let href = decode_entities(&html[start..start + j]);
        if href.contains("/ar/read/") && href.contains("book=") && href.contains("chapter=") {
            if let Some(url) = resolve_psalia(&href) {
                return Some(url);
            }
        }
        at = start + j;
    }
    None
}

/// Parses psalia.com/ar/random-bible-verse/ (verified markup, 2026-12-23):
/// `<section … data-current-verse="PSA:46:10">…<blockquote class="kw-selected-verse">
/// <p data-selected-text>TEXT</p><cite data-selected-reference>المزامير 46:10 ·
/// الكتاب المقدس · ترجمة فان دايك (AVD)</cite></blockquote>…<a href="/ar/read/?book=PSA&
/// chapter=46#verse-10">اقرأ الأصحاح كاملًا</a>`. The passage-in-context is embedded in the
/// page itself, so the context link is the read page anchored at the verse and the chapter
/// link is the same page unanchored. A missing anchor falls back to the
/// /ar/read/?book=…&chapter=…#verse-… shape built from data-current-verse. Anything that
/// doesn't parse to Arabic text with a reference and a BOOK:CH:V code yields None.
pub fn parse_psalia(html: &str) -> Option<PsaliaVerse> {
    let lower = html.to_ascii_lowercase();
    let text = attr_text(html, &lower, "data-selected-text")?;
    if !text.chars().any(|c| ('\u{0600}'..='\u{06FF}').contains(&c)) {
        return None;
    }
    let cite = attr_text(html, &lower, "data-selected-reference")?;
    let mut parts = cite.split('·').map(str::trim).filter(|p| !p.is_empty());
    let reference = parts.next()?.to_string();
    let translation = parts.last().map(str::to_string).filter(|t| t != &reference);
    let code = attr_value(html, &lower, "data-current-verse")?;
    let mut seg = code.split(':');
    let (book, chapter, verse) = (seg.next()?, seg.next()?, seg.next()?);
    if seg.next().is_some()
        || book.is_empty()
        || !book.chars().all(|c| c.is_ascii_alphanumeric())
        || chapter.parse::<u32>().map_or(true, |n| n == 0)
        || verse.parse::<u32>().map_or(true, |n| n == 0)
    {
        return None;
    }
    let context_url = read_href(html, &lower).unwrap_or_else(|| {
        format!("https://www.psalia.com/ar/read/?book={book}&chapter={chapter}#verse-{verse}")
    });
    let chapter_url = context_url
        .split('#')
        .next()
        .unwrap_or(&context_url)
        .to_string();
    Some(PsaliaVerse {
        text,
        reference,
        translation,
        code,
        context_url,
        chapter_url,
    })
}

/// Whether a pool cache file written at `mtime_secs` is still fresh at `now_secs`: its
/// age is under `ttl_secs` (an age of exactly the TTL is stale). A future mtime — clock
/// skew, or a file copied in with its timestamps preserved — is stale, never fresh: the
/// refetch rewrites the file with a sane mtime and heals it, whereas trusting a
/// far-future mtime would pin that copy as "fresh" effectively forever. Offline, the
/// stale copy is still served (fetch_psalia_pool), so this costs at most one failed
/// refresh attempt per verse slot, not the verse.
pub fn cache_fresh(mtime_secs: u64, now_secs: u64, ttl_secs: u64) -> bool {
    mtime_secs <= now_secs && now_secs - mtime_secs < ttl_secs
}

/// psalia's reading pool (ar/data/verse-readings.json, verified live): a JSON array of
/// 365 readings, each {book, chapter, verse, reference, editionLabel, text, …}. The read links take the shape the page's own anchor and script
/// use: /ar/read/?book=PSA&chapter=46#verse-10. Readings that don't carry Arabic text, a
/// reference and a book/chapter/verse are skipped; an empty result is a parse failure.
pub fn parse_psalia_pool(bytes: &[u8]) -> Vec<PsaliaVerse> {
    let Ok(rows) = serde_json::from_slice::<Vec<Value>>(bytes) else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|r| {
            let text = r["text"]
                .as_str()?
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            let reference = r["reference"].as_str()?.trim().to_string();
            let book = r["book"].as_str()?;
            // chapter/verse are JSON numbers in the live file; accept strings too
            let num = |v: &Value| {
                v.as_u64()
                    .map(|n| n.to_string())
                    .or_else(|| v.as_str().map(str::to_string))
            };
            let chapter = num(&r["chapter"])?;
            let verse = num(&r["verse"])?;
            if text.is_empty()
                || reference.is_empty()
                || !text.chars().any(|c| ('\u{0600}'..='\u{06FF}').contains(&c))
                || book.is_empty()
                || !book.chars().all(|c| c.is_ascii_alphanumeric())
                || chapter.parse::<u32>().map_or(true, |n| n == 0)
                || verse.parse::<u32>().map_or(true, |n| n == 0)
            {
                return None;
            }
            Some(PsaliaVerse {
                text,
                reference,
                translation: r["editionLabel"]
                    .as_str()
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .map(str::to_string),
                code: format!("{book}:{chapter}:{verse}"),
                context_url: format!(
                    "https://www.psalia.com/ar/read/?book={book}&chapter={chapter}#verse-{verse}"
                ),
                chapter_url: format!(
                    "https://www.psalia.com/ar/read/?book={book}&chapter={chapter}"
                ),
            })
        })
        .collect()
}
/// One chapter from psalia's per-book JSON (ar/data/{CODE}.json, verified live for
/// PSA/MAT/JOH/REV/GEN): {"id":"MAT","name":"متى","chapters":[[{"n":1,"t":"…"},…],…]}.
/// Returns (book name, [(verse number, text)]); None when the shape, the chapter, or
/// the Arabic text isn't there — never wrong text.
pub fn parse_book_chapter(bytes: &[u8], chapter: u32) -> Option<(String, Vec<(u32, String)>)> {
    let book: Value = serde_json::from_slice(bytes).ok()?;
    let name = book["name"].as_str()?.trim().to_string();
    let rows = book["chapters"]
        .get((chapter as usize).checked_sub(1)?)?
        .as_array()?;
    let mut verses: Vec<(u32, String)> = Vec::new();
    for row in rows {
        let n = row["n"].as_u64()? as u32;
        let t = row["t"]
            .as_str()?
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if n == 0 || t.is_empty() || !t.chars().any(|c| ('\u{0600}'..='\u{06FF}').contains(&c)) {
            return None;
        }
        if !verses.iter().any(|(v, _)| *v == n) {
            verses.push((n, t));
        }
    }
    (!name.is_empty() && !verses.is_empty()).then_some((name, verses))
}
// PURE-END

#[cfg(test)]
mod tests {
    use super::{
        cache_fresh, decode_cp1256, normalize_schedule, parse_book_chapter, parse_psalia,
        parse_psalia_pool, parse_verses, pick_index, valid_book_code,
    };
    use serde_json::json;

    #[test]
    fn decodes_windows_1256_arabic() {
        // "طوبى للرجل الذي لم يسلك في مشورة الأشرار" as the Psalm 1 page carries it
        let bytes = [
            0xd8, 0xe6, 0xc8, 0xec, 0x20, 0xe1, 0xe1, 0xd1, 0xcc, 0xe1, 0x20, 0xc7, 0xe1, 0xd0,
            0xed, 0x20, 0xe1, 0xe3, 0x20, 0xed, 0xd3, 0xe1, 0xdf, 0x20, 0xdd, 0xed, 0x20, 0xe3,
            0xd4, 0xe6, 0xd1, 0xc9, 0x20, 0xc7, 0xe1, 0xc3, 0xd4, 0xd1, 0xc7, 0xd1,
        ];
        assert_eq!(
            decode_cp1256(&bytes),
            "طوبى للرجل الذي لم يسلك في مشورة الأشرار"
        );
        assert_eq!(decode_cp1256(b"Psalm 23"), "Psalm 23");
    }

    #[test]
    fn parses_the_verified_markup() {
        let page = concat!(
            "<p dir=\"rtl\" align=\"justify\"><font color=\"#000000\" style=\"font-size: 18pt\">1</font>",
            "<span style=\"font-size: 18pt\">\n</span><strong><span style=\"font-size: 18pt\">",
            "طوبى للرجل الذي لم \nيسلك في مشورة الأشرار، وفي طريق الخطاة لم يقف، وفي مجلس \n",
            "المستهزئين لم يجلس </span></strong></p>",
            "<p dir=\"rtl\" align=\"justify\"><font color=\"#000000\" style=\"font-size: 18pt\">2</font>",
            "<span style=\"font-size: 18pt\">\n</span><strong><span style=\"font-size: 18pt\">",
            "لكن في ناموس الرب \nمسرته، وفي ناموسه يلهج نهارا وليلا </span></strong></p>",
            // the foot-of-page block in the same shape: not a verse
            "<p dir=\"rtl\" align=\"justify\">\n<img border=\"0\" src=\"x.jpg\" alt=\"صفحات\"></p>",
        );
        let verses = parse_verses(page);
        assert_eq!(verses.len(), 2);
        assert_eq!(verses[0].0, 1);
        assert_eq!(
            verses[0].1,
            "طوبى للرجل الذي لم يسلك في مشورة الأشرار، وفي طريق الخطاة لم يقف، وفي مجلس المستهزئين لم يجلس"
        );
        assert_eq!(verses[1].0, 2);
        // a page in some other shape parses to nothing, never to wrong text
        assert!(parse_verses("<html><body><p>hello</p></body></html>").is_empty());
    }
    const PSALIA: &str = concat!(
        "<section class=\"kw-verse-tool\" data-current-verse=\"PSA:46:10\">",
        "<blockquote class=\"kw-selected-verse\">",
        "<p data-selected-text>كُفُّوا وَٱعْلَمُوا أَنِّي أَنَا ٱللهُ &amp; أَتَعَالَى</p>",
        "<cite data-selected-reference>المزامير 46:10 · الكتاب المقدس · ترجمة فان دايك (AVD)</cite>",
        "</blockquote>",
        "<a class=\"text-link\" href=\"/ar/read/?book=PSA&amp;chapter=46#verse-10\">اقرأ الأصحاح كاملًا</a>",
        "</section>",
    );

    #[test]
    fn parses_psalia_markup() {
        let v = parse_psalia(PSALIA).expect("verified markup parses");
        assert!(v.text.starts_with("كُفُّوا"));
        assert!(v.text.contains("& أَتَعَالَى")); // entity decoded
        assert_eq!(v.reference, "المزامير 46:10");
        assert_eq!(v.translation.as_deref(), Some("ترجمة فان دايك (AVD)"));
        assert_eq!(v.code, "PSA:46:10");
        // the anchor is taken from the page (entity-decoded, resolved), not rebuilt
        assert_eq!(
            v.context_url,
            "https://www.psalia.com/ar/read/?book=PSA&chapter=46#verse-10"
        );
        assert_eq!(
            v.chapter_url,
            "https://www.psalia.com/ar/read/?book=PSA&chapter=46"
        );
    }

    #[test]
    fn psalia_without_anchor_falls_back_to_code_shape() {
        let page = PSALIA.replace(
            "<a class=\"text-link\" href=\"/ar/read/?book=PSA&amp;chapter=46#verse-10\">اقرأ الأصحاح كاملًا</a>",
            "",
        );
        let v = parse_psalia(&page).expect("anchor is optional");
        assert_eq!(
            v.context_url,
            "https://www.psalia.com/ar/read/?book=PSA&chapter=46#verse-10"
        );
        // a foreign read link is refused and the code shape used instead
        let page = PSALIA.replace(
            "/ar/read/?book=PSA&amp;chapter=46#verse-10",
            "https://evil.example/ar/read/?book=PSA&chapter=46#verse-10",
        );
        let v = parse_psalia(&page).expect("foreign anchor refused, fallback used");
        assert!(v.context_url.starts_with("https://www.psalia.com/"));
        // changed markup parses to nothing, never to wrong text
        assert!(parse_psalia("<html><body><p>hello</p></body></html>").is_none());
        assert!(parse_psalia(&PSALIA.replace("PSA:46:10", "nonsense")).is_none());
    }

    #[test]
    fn schedule_normalises() {
        let v = normalize_schedule(&json!([
            { "time": "9:00", "enabled": false },
            { "time": "06:00", "enabled": true },
            { "time": "09:00", "enabled": true },
            { "time": "25:00", "enabled": true },
            "18:30",
            { "time": "nope" },
        ]));
        assert_eq!(
            v,
            json!([
                { "time": "06:00", "enabled": true },
                { "time": "09:00", "enabled": true },
                { "time": "18:30", "enabled": true },
            ])
        );
        assert_eq!(normalize_schedule(&json!([])), json!([])); // emptied on purpose
        assert_eq!(
            normalize_schedule(&json!("junk")).as_array().unwrap().len(),
            7
        );
    }
    #[test]
    fn parses_psalia_pool() {
        let pool = parse_psalia_pool(
            r#"[
              {"book":"PSA","chapter":46,"verse":10,"reference":"المزامير 46:10",
               "editionLabel":"الكتاب المقدس · ترجمة فان دايك (AVD)","text":"كُفُّوا وَٱعْلَمُوا"},
              {"book":"MAT","chapter":11,"verse":"28","reference":"متى 11:28",
               "editionLabel":"الكتاب المقدس · ترجمة فان دايك (AVD)","text":"تَعَالَوْا إِلَيَّ"},
              {"book":"","chapter":"0","verse":"0","reference":"","text":"junk"}
            ]"#
            .as_bytes(),
        );
        assert_eq!(pool.len(), 2);
        assert_eq!(pool[1].code, "MAT:11:28");
        assert_eq!(
            pool[1].context_url,
            "https://www.psalia.com/ar/read/?book=MAT&chapter=11#verse-28"
        );
        assert!(parse_psalia_pool(b"not json").is_empty());
    }

    #[test]
    fn parses_book_chapter_any_book() {
        let mat = r#"{"id":"MAT","name":"متى","chapters":[
          [{"n":1,"t":"كِتَابُ مِيلَادِ يَسُوعَ"},{"n":2,"t":"إِبْرَاهِيمُ وَلَدَ إِسْحَاقَ"}],
          [{"n":1,"t":"وَلَمَّا وُلِدَ يَسُوعُ"}]]}"#
            .as_bytes();
        let (name, verses) = parse_book_chapter(mat, 2).expect("chapter 2 parses");
        assert_eq!(name, "متى");
        assert_eq!(verses, vec![(1, "وَلَمَّا وُلِدَ يَسُوعُ".to_string())]);
        assert!(parse_book_chapter(mat, 3).is_none()); // past the last chapter
        assert!(parse_book_chapter(mat, 0).is_none());
        assert!(parse_book_chapter(b"not json", 1).is_none());
        assert!(valid_book_code("PSA") && valid_book_code("1JO") && valid_book_code("REV"));
        assert!(!valid_book_code("psa") && !valid_book_code("../etc") && !valid_book_code("123"));
        assert!(!valid_book_code("TOOLONG") && !valid_book_code(""));
    }

    #[test]
    fn pool_pick_is_whole_bible_unfiltered() {
        // pool parse keeps every book; the pick can land on any index (no Psalms filter)
        let pool = parse_psalia_pool(
            r#"[
              {"book":"GEN","chapter":1,"verse":1,"reference":"التكوين 1:1","text":"فِي الْبَدْءِ"},
              {"book":"PSA","chapter":23,"verse":1,"reference":"المزامير 23:1","text":"الرَّبُّ رَاعِيَّ"},
              {"book":"REV","chapter":22,"verse":5,"reference":"الرؤيا 22:5","text":"وَلاَ يَكُونُ لَيْلٌ"}
            ]"#
            .as_bytes(),
        );
        assert_eq!(pool.len(), 3);
        let mut seen = std::collections::HashSet::new();
        for _ in 0..300 {
            seen.insert(pick_index(pool.len(), None, |i| pool[i].code.as_str()));
        }
        assert_eq!(seen.len(), 3, "every pool index is reachable");
        // avoiding the last verse still reaches the others
        for _ in 0..50 {
            assert_ne!(
                pick_index(3, Some("PSA:23:1"), |i| pool[i].code.as_str()),
                1
            );
        }
    }

    #[test]
    fn pool_cache_freshness() {
        // a future mtime (clock skew) is stale, so a refetch rewrites it sane instead of
        // a far-future copy staying "fresh" forever
        let (now, ttl) = (1_800_000_000, 24 * 60 * 60);
        assert!(cache_fresh(now, now, ttl)); // just written
        assert!(cache_fresh(now - ttl + 1, now, ttl)); // a second inside the TTL
        assert!(!cache_fresh(now - ttl, now, ttl)); // exactly the TTL old: stale
        assert!(!cache_fresh(now - ttl - 1, now, ttl));
        assert!(!cache_fresh(0, now, ttl)); // unreadable/epoch mtime: stale
        assert!(!cache_fresh(now + 1, now, ttl));
        assert!(!cache_fresh(now + 365 * ttl, now, ttl));
        assert!(!cache_fresh(now, now, 0)); // a zero TTL caches nothing
    }
}
