//! Auto-mute ads (Settings › Island › Now playing, off by default): best-effort, and it is a
//! guess. No browser or player publishes an "this is an ad" flag in its Windows media session
//! (SMTC) - YouTube included - so detection is a heuristic over the metadata the session does
//! give: app id, title, artist/channel, duration, position. An ad usually arrives as a metadata
//! change that does not look like a new track: very short, artist empty or a different channel,
//! interrupting a long track mid-way, position back at zero. classify() scores that; only a
//! strong score mutes, and only the browser's own audio sessions (audio::mute_app), never the
//! whole system and never this app. The exact previous volume/mute of every session touched is
//! restored when track-like metadata returns, when the session goes away, when the switch is
//! turned off, or at a hard cap (90 s, or the ad's own duration + 5 s) - whichever comes first.
//! What it cannot promise: an ad longer than ~65 s with a channel name looks like a video and
//! is missed; a real short clip (a 30 s interlude, a Short) skipped to mid-track can score as
//! an ad and be muted until it ends or the cap; and if this app is killed while muted, nothing
//! is left running to restore the browser - the cap bounds the normal cases, not a crash.
//! The island's own player (the Psalms, in WebView2) is never muted: only the named browser
//! processes (and Spotify, whose ads say so) are ever touched, and our own pid is excluded.
use std::time::{Duration, Instant};

use crate::audio::{self, SavedSession};

/// What the media session says, one tick.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meta {
    pub app: String,
    pub title: String,
    pub artist: String,
    pub dur: f64,
    pub pos: f64,
    pub playing: bool,
}

impl Meta {
    fn identity(&self) -> String {
        format!("{}|{}|{}", self.app.to_lowercase(), self.title.trim().to_lowercase(), self.artist.trim().to_lowercase())
    }
}

/// The audio-session process to mute for a media-session app id, when it is one we handle.
/// Chromium browsers (Chrome, Edge, Brave, Opera, Vivaldi) publish SMTC reliably; Firefox is
/// listed so the same path works on the occasions it publishes a session at all - when it
/// doesn't, there is nothing to detect from and nothing happens. Spotify's desktop app is
/// included because its ads identify themselves (see classify).
pub fn app_proc(app: &str) -> Option<&'static str> {
    let id = app.to_lowercase();
    ["chrome", "msedge", "brave", "opera", "vivaldi", "firefox", "spotify"].iter().find(|p| id.contains(*p)).copied()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verdict {
    /// Score at or over the mute threshold.
    Ad(u32),
    /// Looks like a track (or not enough evidence): never mute.
    NotAd,
    /// Nothing to judge (paused, no duration, an app we don't handle).
    Unknown,
}

/// The score a metadata change must reach to mute. Tuned so one signal alone never does it:
/// a short duration by itself (a Short, an interlude) stays well under.
pub const MUTE_AT: u32 = 70;

/// Judge `now` against the previous tick's metadata. Pure, so the scenarios are unit-tested.
/// Only called meaningfully on an identity change; the same identity is never an ad starting
/// (music-video chapters and seeks keep title/artist/duration and only move the position).
pub fn classify(prev: Option<&Meta>, now: &Meta) -> Verdict {
    if !now.playing || app_proc(&now.app).is_none() {
        return Verdict::Unknown;
    }
    if prev.is_some_and(|p| p.identity() == now.identity()) {
        return Verdict::NotAd;
    }
    let title = now.title.trim().to_lowercase();
    let artist = now.artist.trim().to_lowercase();
    // Players that label their ads: Spotify ("Advertisement", artist "Spotify"), and the
    // occasional web player that puts it in the title. This one signal is certain enough alone.
    if title == "advertisement" || title == "ad" || title == "إعلان" || (artist == "spotify" && title.contains("advert")) {
        return Verdict::Ad(100);
    }
    if now.dur <= 0.0 {
        return Verdict::Unknown; // live stream or the player doesn't say: no evidence
    }
    let mut score = 0u32;
    if now.dur <= 35.0 {
        score += 40; // most pre/mid-roll ads are 5-30 s
    } else if now.dur <= 65.0 {
        score += 25;
    }
    if artist.is_empty() {
        score += 25; // a track or video nearly always names an artist or channel
    } else if prev.is_some_and(|p| !p.artist.trim().is_empty() && p.artist.trim().to_lowercase() != artist) {
        score += 10; // a different channel than the thing it interrupted
    }
    // Interrupted a long track well before its end: a mid-roll ad, or the user skipping.
    // (A natural track change happens at the end, so it earns nothing here.)
    if prev.is_some_and(|p| p.playing && p.dur > 90.0 && p.pos < p.dur - 8.0) {
        score += 25;
    }
    if now.pos <= 2.0 {
        score += 10; // started from zero, as ads do
    }
    if score >= MUTE_AT {
        Verdict::Ad(score)
    } else {
        Verdict::NotAd
    }
}

/// Metadata that means "the real thing is back": long enough to be a track/video, or a
/// middling length with an artist/channel named.
pub fn track_like(now: &Meta) -> bool {
    now.dur > 90.0 || (now.dur > 65.0 && !now.artist.trim().is_empty())
}

/// Hard cap on one mute, whatever the metadata does: the ad's own length + slack, at most 90 s.
fn cap_for(dur: f64) -> Duration {
    let secs = if dur > 0.0 { (dur + 5.0).min(90.0) } else { 90.0 };
    Duration::from_secs_f64(secs.max(10.0))
}

struct Muted {
    proc: &'static str,
    saved: Vec<SavedSession>,
    /// the identity we muted, and the one before it (its return ends the ad)
    ad_id: String,
    pre_id: Option<String>,
    since: Instant,
    cap: Duration,
}

/// The state machine, fed every media tick (~500 ms) from the nova-sys loop.
#[derive(Default)]
pub struct AdMute {
    enabled: bool,
    last: Option<Meta>,
    muted: Option<Muted>,
    /// an identity whose mute hit the cap: not muted again until the identity changes
    /// (it was probably a real short video, and muting it twice would be worse)
    given_up: Option<String>,
}

impl AdMute {
    pub fn set_enabled(&mut self, on: bool) {
        self.enabled = on;
        if !on {
            self.restore();
            self.given_up = None;
        }
    }

    pub fn is_muted(&self) -> bool {
        self.muted.as_ref().is_some_and(|m| !m.saved.is_empty())
    }

    fn restore(&mut self) {
        if let Some(m) = self.muted.take() {
            audio::restore_app(&m.saved);
        }
    }

    /// One tick: the shown session's metadata, or None when there is none (or a local player
    /// is shown instead - then we know nothing about the browser and restore, conservatively).
    pub fn observe(&mut self, now: Option<Meta>) {
        let Some(now) = now else {
            self.restore();
            self.last = None;
            self.given_up = None;
            return;
        };
        let changed = self.last.as_ref().is_none_or(|p| p.identity() != now.identity());
        if changed && self.given_up.as_deref() != Some(now.identity().as_str()) {
            self.given_up = None;
        }
        if let Some(m) = &mut self.muted {
            let back = track_like(&now) || m.pre_id.as_deref() == Some(now.identity().as_str());
            if back {
                self.restore();
            } else if m.since.elapsed() >= m.cap {
                // the cap: restore and leave this identity alone from here
                self.given_up = Some(now.identity());
                self.restore();
            } else if changed && classify(self.last.as_ref(), &now) != Verdict::NotAd {
                // a second ad straight after the first: stay muted, fresh cap for this one
                m.ad_id = now.identity();
                m.since = Instant::now();
                m.cap = cap_for(now.dur);
            } else if m.saved.is_empty() {
                // the browser's audio session wasn't there yet when the ad started; retry
                m.saved = audio::mute_app(m.proc);
            }
        }
        if self.enabled && self.muted.is_none() && changed && self.given_up.as_deref() != Some(now.identity().as_str()) {
            if let Verdict::Ad(_) = classify(self.last.as_ref(), &now) {
                if let Some(proc) = app_proc(&now.app) {
                    let saved = audio::mute_app(proc);
                    self.muted = Some(Muted {
                        proc,
                        saved,
                        ad_id: now.identity(),
                        pre_id: self.last.as_ref().map(|p| p.identity()),
                        since: Instant::now(),
                        cap: cap_for(now.dur),
                    });
                }
            }
        }
        self.last = Some(now);
    }
}

impl Drop for AdMute {
    fn drop(&mut self) {
        self.restore();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(app: &str, title: &str, artist: &str, dur: f64, pos: f64, playing: bool) -> Meta {
        Meta { app: app.into(), title: title.into(), artist: artist.into(), dur, pos, playing }
    }
    fn song() -> Meta {
        meta("Chrome", "Tamally Maak", "Amr Diab", 269.0, 120.0, true)
    }

    #[test]
    fn youtube_ad_mid_roll_mutes() {
        // 15 s, advertiser channel instead of the artist, interrupting at 2:00 of 4:29
        let ad = meta("Chrome", "Buy things now", "Some Brand", 15.0, 0.0, true);
        assert!(matches!(classify(Some(&song()), &ad), Verdict::Ad(_)));
        // and with no artist at all
        let ad = meta("MSEdge", "Buy things now", "", 30.0, 1.0, true);
        assert!(matches!(classify(Some(&song()), &ad), Verdict::Ad(_)));
    }

    #[test]
    fn youtube_ad_pre_roll_mutes() {
        // nothing before it: short + no artist + from zero is already over the line
        let ad = meta("Brave", "Buy things now", "", 15.0, 0.0, true);
        assert!(matches!(classify(None, &ad), Verdict::Ad(_)));
    }

    #[test]
    fn normal_track_change_does_not_mute() {
        let mut prev = song();
        prev.pos = 268.0; // ended naturally
        let next = meta("Chrome", "Qusad Einy", "Amr Diab", 266.0, 0.0, true);
        assert_eq!(classify(Some(&prev), &next), Verdict::NotAd);
    }

    #[test]
    fn short_track_with_artist_does_not_mute() {
        // a 45 s interlude after the previous track ended
        let mut prev = song();
        prev.pos = 268.0;
        let interlude = meta("Chrome", "Interlude", "Amr Diab", 45.0, 0.0, true);
        assert_eq!(classify(Some(&prev), &interlude), Verdict::NotAd);
    }

    #[test]
    fn chapters_and_seeks_do_not_mute() {
        // same identity, position jumps: a chapter click or a seek inside a music video
        let mut now = song();
        now.pos = 200.0;
        assert_eq!(classify(Some(&song()), &now), Verdict::NotAd);
    }

    #[test]
    fn spotify_ad_mutes_on_its_label() {
        let ad = meta("Spotify.exe", "Advertisement", "Spotify", 30.0, 0.0, true);
        assert!(matches!(classify(Some(&song()), &ad), Verdict::Ad(100)));
    }

    #[test]
    fn paused_silence_and_unknown_apps_never_mute() {
        let paused = meta("Chrome", "Buy things now", "", 15.0, 0.0, false);
        assert_eq!(classify(Some(&song()), &paused), Verdict::Unknown);
        let vlc = meta("vlc.exe", "Buy things now", "", 15.0, 0.0, true);
        assert_eq!(classify(Some(&song()), &vlc), Verdict::Unknown);
        let live = meta("Chrome", "Live stream", "Channel", 0.0, 3600.0, true);
        assert_eq!(classify(Some(&song()), &live), Verdict::Unknown);
    }

    #[test]
    fn long_ad_is_a_known_miss() {
        // a 2-minute ad with a channel name is indistinguishable from a video: not muted.
        // This is the honest limit, pinned so a threshold change has to argue with it.
        let ad = meta("Chrome", "Buy things now", "Some Brand", 120.0, 0.0, true);
        assert_eq!(classify(Some(&song()), &ad), Verdict::NotAd);
        assert!(track_like(&ad));
    }

    #[test]
    fn app_procs() {
        assert_eq!(app_proc("Chrome"), Some("chrome"));
        assert_eq!(app_proc("MSEdge"), Some("msedge"));
        assert_eq!(app_proc("Brave"), Some("brave"));
        assert_eq!(app_proc("Firefox"), Some("firefox"));
        assert_eq!(app_proc("Spotify.exe"), Some("spotify"));
        assert_eq!(app_proc("vlc.exe"), None);
    }
}
