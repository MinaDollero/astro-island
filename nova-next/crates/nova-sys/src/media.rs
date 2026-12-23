//! Windows media sessions (SMTC): what is playing, its position, artwork, and the transport
//! commands (NovaHelper.cs). WinRT calls are awaited the way the C# helper does it: polling the
//! operation's status, giving up (and cancelling) after a timeout.
use std::time::{Duration, Instant};

use windows_future::{AsyncStatus, IAsyncInfo, IAsyncOperation};
use windows::{
    core::{Interface, RuntimeType, HSTRING},
    Media::Control::*,
    Storage::Streams::DataReader,
    Win32::System::SystemInformation::GetSystemTimeAsFileTime,
};

/// The result of a WinRT operation, or None after `ms` (the operation is then cancelled).
pub fn wait<T: RuntimeType + 'static>(op: windows::core::Result<IAsyncOperation<T>>, ms: u64) -> Option<T> {
    let op = op.ok()?;
    let until = Instant::now() + Duration::from_millis(ms);
    loop {
        match op.Status().ok()? {
            AsyncStatus::Started => {
                if Instant::now() > until {
                    if let Ok(info) = op.cast::<IAsyncInfo>() {
                        let _ = info.Cancel();
                    }
                    return None;
                }
                std::thread::sleep(Duration::from_millis(4));
            }
            AsyncStatus::Completed => return op.GetResults().ok(),
            _ => return None,
        }
    }
}

pub type Manager = GlobalSystemMediaTransportControlsSessionManager;
pub type Session = GlobalSystemMediaTransportControlsSession;

pub fn manager() -> Option<Manager> {
    wait(Manager::RequestAsync(), 8000)
}

pub fn current(mgr: Option<&Manager>) -> Option<Session> {
    mgr?.GetCurrentSession().ok()
}

/// The current session, but never our own published one (smtc_publish.rs: the Psalms on the
/// lock screen). Without this the island would show itself as "now playing" - the very thing
/// disabling WebView2's hardware media keys was for. When ours is the current session, the
/// next playing one (else any other) is shown instead, so a browser keeps the island.
pub fn current_other(mgr: Option<&Manager>) -> Option<Session> {
    let mgr = mgr?;
    let cur = mgr.GetCurrentSession().ok();
    if cur.as_ref().is_some_and(|s| !is_own(s)) {
        return cur;
    }
    let sessions = mgr.GetSessions().ok()?;
    let others: Vec<Session> = (0..sessions.Size().ok()?)
        .filter_map(|i| sessions.GetAt(i).ok())
        .filter(|s| !is_own(s))
        .collect();
    others.iter().find(|s| playing(s)).cloned().or_else(|| others.into_iter().next())
}

/// Ours: the album marker smtc_publish sets, or an app id naming this app (unpackaged apps
/// report their exe path as the id).
fn is_own(s: &Session) -> bool {
    let app = s.SourceAppUserModelId().map(|h| h.to_string_lossy()).unwrap_or_default();
    if own_app_id(&app) {
        return true;
    }
    wait(s.TryGetMediaPropertiesAsync(), 1000)
        .and_then(|p| p.AlbumTitle().ok())
        .is_some_and(|a| a.to_string_lossy() == crate::smtc_publish::ALBUM_MARKER)
}

/// The session of one app (its AppUserModelId), for the mini player hand-off.
pub fn find(mgr: Option<&Manager>, app_id: &str) -> Option<Session> {
    let sessions = mgr?.GetSessions().ok()?;
    let want = HSTRING::from(app_id);
    (0..sessions.Size().ok()?).filter_map(|i| sessions.GetAt(i).ok()).find(|s| s.SourceAppUserModelId().ok().as_ref() == Some(&want))
}

/// find(), but never our own published session: transport for a picked source must not
/// land on the Psalms session even if a pick somehow names it.
pub fn find_other(mgr: Option<&Manager>, app_id: &str) -> Option<Session> {
    find(mgr, app_id).filter(|s| !is_own(s))
}

/// A picked app id as it may arrive on the command channel (`pickapp\t<id>`): app ids can
/// contain spaces (an exe path does), so the separator is a tab and the id itself may hold
/// anything printable, bounded, with no control characters (tab/newline included).
pub fn valid_pick_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 512 && !id.chars().any(|c| c.is_control())
}

/// What the picker needs to know about one session, without the WinRT object, so the
/// pick/fallback decision below stays pure and testable off Windows.
#[derive(Clone, Debug, PartialEq)]
pub struct SessionMeta {
    pub app: String,
    pub playing: bool,
    /// Windows' current session (GetCurrentSession), when it is not our own.
    pub current: bool,
}

/// The outcome of one tick's pick/fallback decision.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Decision {
    /// Index into the session list to show and control, if any.
    pub shown: Option<usize>,
    /// The pick named a session that is no longer there: clear it, fall back to Auto,
    /// and tell the page (pickedGone) instead of switching silently.
    pub picked_gone: bool,
}

/// Which session the island shows: the picked one while it exists (playing or paused,
/// current or not), else Auto - Windows' current session, else the first playing one,
/// else the first there is (the same order current_other has always used). A pick whose
/// app id is absent from the list is gone: Auto takes over and picked_gone says so.
pub fn decide(picked: Option<&str>, sessions: &[SessionMeta]) -> Decision {
    let auto = sessions
        .iter()
        .position(|s| s.current)
        .or_else(|| sessions.iter().position(|s| s.playing))
        .or(if sessions.is_empty() { None } else { Some(0) });
    match picked {
        None => Decision { shown: auto, picked_gone: false },
        Some(id) => match sessions.iter().position(|s| s.app == id) {
            Some(i) => Decision { shown: Some(i), picked_gone: false },
            None => Decision { shown: auto, picked_gone: true },
        },
    }
}

/// One live session with everything the status line and the picker list need. The media
/// properties are fetched once here and reused for the shown session's info/artwork, so
/// listing several sessions costs no extra fetch for the one on display.
pub struct Entry {
    pub session: Session,
    pub app: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub current: bool,
    pub props: Option<GlobalSystemMediaTransportControlsSessionMediaProperties>,
}

impl Entry {
    pub fn meta(&self) -> SessionMeta {
        SessionMeta { app: self.app.clone(), playing: self.playing, current: self.current }
    }
}

/// Every session Windows reports, ours excluded, in Windows' order. None when the list
/// itself could not be read (no manager, GetSessions failed): the caller then keeps any
/// pick rather than declaring it gone on a transient failure. The picked, current and
/// playing sessions keep the longer properties wait info() always had; a merely-listed
/// paused one gets a shorter one, so one hung app cannot stall the tick once per session.
pub fn snapshot(mgr: Option<&Manager>, picked: Option<&str>) -> Option<Vec<Entry>> {
    let mgr = mgr?;
    let current_app = mgr
        .GetCurrentSession()
        .ok()
        .and_then(|s| s.SourceAppUserModelId().ok())
        .map(|h| h.to_string_lossy());
    let sessions = mgr.GetSessions().ok()?;
    let text = |f: windows::core::Result<HSTRING>| f.map(|h| h.to_string_lossy()).unwrap_or_default();
    let mut out = Vec::new();
    for i in 0..sessions.Size().ok()? {
        let Some(s) = sessions.GetAt(i).ok() else { continue };
        let app = text(s.SourceAppUserModelId());
        if app.is_empty() || own_app_id(&app) {
            continue;
        }
        let current = current_app.as_deref() == Some(app.as_str());
        let playing_now = playing(&s);
        // current/picked/playing are the sessions that can be shown this tick, so they
        // keep info()'s old wait; a merely-listed paused one gets less
        let wait_ms = if current || playing_now || picked == Some(app.as_str()) { 3000 } else { 1000 };
        let props = wait(s.TryGetMediaPropertiesAsync(), wait_ms);
        // our own published session under an app id that does not name us: the album marker
        if props.as_ref().and_then(|p| p.AlbumTitle().ok()).is_some_and(|a| a.to_string_lossy() == crate::smtc_publish::ALBUM_MARKER) {
            continue;
        }
        out.push(Entry {
            title: props.as_ref().map(|p| text(p.Title())).unwrap_or_default(),
            artist: props.as_ref().map(|p| text(p.Artist())).unwrap_or_default(),
            playing: playing_now,
            session: s,
            app,
            current,
            props,
        });
    }
    Some(out)
}

fn own_app_id(app: &str) -> bool {
    let app = app.to_ascii_lowercase();
    app.contains("nova-island") || app.contains("nova island") || app.contains("astro")
}

pub fn playing(s: &Session) -> bool {
    s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).map(|p| p == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing).unwrap_or(false)
}

/// 100 ns units since 1601, now.
fn now_ticks() -> i64 {
    let ft = unsafe { GetSystemTimeAsFileTime() };
    ((ft.dwHighDateTime as i64) << 32) | ft.dwLowDateTime as i64
}

pub struct Info {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub app: String,
    pub playing: bool,
    pub pos: f64,
    pub dur: f64,
    pub props: Option<GlobalSystemMediaTransportControlsSessionMediaProperties>,
}

/// Title, artist, position (moved on by the time since the app last reported it while playing).
pub fn info(s: &Session) -> Info {
    info_with(s, wait(s.TryGetMediaPropertiesAsync(), 3000))
}

/// info() for a snapshot entry, reusing the properties the snapshot already fetched
/// (so the picked session's title/artist/artwork are the picker's, with no second fetch).
pub fn info_entry(e: &Entry) -> Info {
    info_with(&e.session, e.props.clone())
}

fn info_with(s: &Session, props: Option<GlobalSystemMediaTransportControlsSessionMediaProperties>) -> Info {
    let playing = playing(s);
    let (mut pos, mut dur) = (0.0, 0.0);
    if let Ok(tl) = s.GetTimelineProperties() {
        pos = tl.Position().map(|t| t.Duration as f64 / 1e7).unwrap_or(0.0);
        let start = tl.StartTime().map(|t| t.Duration).unwrap_or(0);
        let end = tl.EndTime().map(|t| t.Duration).unwrap_or(0);
        dur = (end - start) as f64 / 1e7;
        if playing && dur > 0.0 {
            if let Ok(last) = tl.LastUpdatedTime() {
                pos += (now_ticks() - last.UniversalTime) as f64 / 1e7;
            }
            if pos > dur {
                pos = dur;
            }
        }
    }
    let text = |f: windows::core::Result<HSTRING>| f.map(|h| h.to_string_lossy()).unwrap_or_default();
    Info {
        title: props.as_ref().map(|p| text(p.Title())).unwrap_or_default(),
        artist: props.as_ref().map(|p| text(p.Artist())).unwrap_or_default(),
        album: props.as_ref().map(|p| text(p.AlbumTitle())).unwrap_or_default(),
        app: text(s.SourceAppUserModelId()),
        playing,
        pos,
        dur,
        props,
    }
}

/// The artwork as base64, "" when there is none (yet).
pub fn thumb(props: Option<&GlobalSystemMediaTransportControlsSessionMediaProperties>) -> String {
    let read = || -> Option<String> {
        let reference = props?.Thumbnail().ok()?;
        let stream = wait(reference.OpenReadAsync(), 3000)?;
        let size = stream.Size().ok()?;
        // (1.8.7) the size comes from the playing app: one far too big (or wrong) made the
        // allocation fail, and Rust ends the app there without a panic or a log line
        if size == 0 || size > 4 * 1024 * 1024 {
            return None;
        }
        let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0).ok()?).ok()?;
        let n = wait(reader.LoadAsync(size as u32).and_then(|op| op.cast::<IAsyncOperation<u32>>()), 3000)?;
        if n == 0 {
            return None;
        }
        let mut bytes = vec![0u8; n as usize];
        reader.ReadBytes(&mut bytes).ok()?;
        let _ = reader.Close();
        Some(base64(&bytes))
    };
    read().unwrap_or_default()
}

pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        s.push(T[(n >> 18) as usize & 63] as char);
        s.push(T[(n >> 12) as usize & 63] as char);
        s.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        s.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    s
}

/// Seconds to the 100 ns ticks SMTC wants.
pub fn ticks(sec: f64) -> i64 {
    (sec * 10_000_000.0) as i64
}

#[cfg(test)]
mod tests {
    use super::{decide, valid_pick_id, Decision, SessionMeta};

    fn meta(app: &str, playing: bool, current: bool) -> SessionMeta {
        SessionMeta { app: app.into(), playing, current }
    }

    #[test]
    fn auto_is_current_then_playing_then_first() {
        let s = [meta("spotify", true, false), meta("chrome", false, true)];
        assert_eq!(decide(None, &s), Decision { shown: Some(1), picked_gone: false });
        // current is our own session (excluded from the list): first playing, as before
        let s = [meta("spotify", false, false), meta("chrome", true, false)];
        assert_eq!(decide(None, &s).shown, Some(1));
        let s = [meta("spotify", false, false), meta("chrome", false, false)];
        assert_eq!(decide(None, &s).shown, Some(0));
        assert_eq!(decide(None, &[]), Decision { shown: None, picked_gone: false });
    }

    #[test]
    fn pick_wins_over_current_and_playing_even_paused() {
        let s = [meta("chrome", true, true), meta("spotify", false, false)];
        assert_eq!(decide(Some("spotify"), &s), Decision { shown: Some(1), picked_gone: false });
    }

    #[test]
    fn vanished_pick_falls_back_to_auto_and_says_so() {
        let s = [meta("chrome", true, true), meta("spotify", false, false)];
        assert_eq!(decide(Some("firefox"), &s), Decision { shown: Some(0), picked_gone: true });
        // nothing left at all: still gone, nothing shown
        assert_eq!(decide(Some("firefox"), &[]), Decision { shown: None, picked_gone: true });
    }

    #[test]
    fn pick_ids_may_hold_spaces_but_no_controls() {
        assert!(valid_pick_id("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"));
        assert!(valid_pick_id(r"C:\Program Files\Player\player.exe"));
        assert!(!valid_pick_id(""));
        assert!(!valid_pick_id("a\tb"));
        assert!(!valid_pick_id("a\nb"));
        assert!(!valid_pick_id(&"x".repeat(513)));
    }
}
