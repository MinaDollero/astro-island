//! Publishing the island's own player (the Psalms) as a Windows media session, so the lock
//! screen and the media flyout show it with working transport buttons. This is the other half
//! of media.rs (which reads other apps' sessions): a normal window can never draw over the
//! lock screen (the secure desktop), but a published SystemMediaTransportControls session is
//! exactly what Windows shows there - title, artist, artwork and transport, nothing else
//! (no lyrics: SMTC has no field for them).
//!
//! Only the app's own playback is published. A browser session the island merely reads is
//! the browser's own session and is already on the lock screen; re-publishing it would fight
//! it. The publisher is enabled only while a psalm is loaded, and the read side (media.rs
//! `current`) skips our own session so the island never shows itself as "now playing" - the
//! reason WebView2's hardware media keys are disabled in main.rs.
//!
//! Created on the window thread with the island's HWND (GetForWindow needs a real window);
//! button presses arrive on a WinRT thread and are handed to `on_button` ("play" | "pause" |
//! "next" | "prev" | "seek:<sec>"), which must only queue work for the window thread.

use std::sync::Arc;

use windows::{
    core::{factory, Interface, HSTRING},
    Foundation::{TimeSpan, TypedEventHandler},
    Media::{
        MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls,
        SystemMediaTransportControlsButton, SystemMediaTransportControlsTimelineProperties,
    },
    Storage::Streams::{DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference},
    Win32::{Foundation::HWND, System::WinRT::ISystemMediaTransportControlsInterop},
};

/// Album title marking the session as ours, so the read side can skip it even if the
/// SourceAppUserModelId of an unpackaged app turns out to be something unexpected.
pub const ALBUM_MARKER: &str = "Astro Island · المزامير";

const ICON_PNG: &[u8] = include_bytes!("../../../../build/icon.png");

pub struct Publisher {
    controls: SystemMediaTransportControls,
    // event tokens, kept so the handlers live as long as the publisher
    _button_token: i64,
    _seek_token: i64,
    shown: Option<(String, bool)>,
}

impl Publisher {
    /// The SMTC for the island window, or None when WinRT refuses (old Windows, no session):
    /// the player then simply doesn't appear on the lock screen, nothing else changes.
    pub fn new(hwnd: isize, on_button: Arc<dyn Fn(String) + Send + Sync>) -> Option<Publisher> {
        let interop =
            factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>().ok()?;
        let controls: SystemMediaTransportControls =
            unsafe { interop.GetForWindow(HWND(hwnd as *mut _)) }.ok()?;
        let _ = controls.SetIsPlayEnabled(true);
        let _ = controls.SetIsPauseEnabled(true);
        let _ = controls.SetIsNextEnabled(true);
        let _ = controls.SetIsPreviousEnabled(true);
        let _ = controls.SetIsEnabled(false); // until a psalm is actually loaded

        let cb = on_button.clone();
        let button_token = controls
            .ButtonPressed(&TypedEventHandler::new(
                move |_,
                      args: windows::core::Ref<
                    windows::Media::SystemMediaTransportControlsButtonPressedEventArgs,
                >| {
                    if let Some(args) = args.as_ref() {
                        if let Ok(button) = args.Button() {
                            let cmd = match button {
                                SystemMediaTransportControlsButton::Play => Some("play"),
                                SystemMediaTransportControlsButton::Pause => Some("pause"),
                                SystemMediaTransportControlsButton::Next => Some("next"),
                                SystemMediaTransportControlsButton::Previous => Some("prev"),
                                _ => None,
                            };
                            if let Some(cmd) = cmd {
                                cb(cmd.to_string());
                            }
                        }
                    }
                    Ok(())
                },
            ))
            .ok()?;
        let seek_token = controls
            .PlaybackPositionChangeRequested(&TypedEventHandler::new(
                move |_,
                      args: windows::core::Ref<
                    windows::Media::PlaybackPositionChangeRequestedEventArgs,
                >| {
                    if let Some(args) = args.as_ref() {
                        if let Ok(pos) = args.RequestedPlaybackPosition() {
                            on_button(format!("seek:{}", pos.Duration as f64 / 1e7));
                        }
                    }
                    Ok(())
                },
            ))
            .unwrap_or(0);
        Some(Publisher {
            controls,
            _button_token: button_token,
            _seek_token: seek_token,
            shown: None,
        })
    }

    /// What is playing now: metadata (only rewritten when the psalm changes), status and
    /// timeline. `playing=false` with a title keeps the session up paused, as other players
    /// do; call `clear` when nothing is loaded any more.
    pub fn update(&mut self, title: &str, artist: &str, playing: bool, pos: f64, dur: f64) {
        if title.is_empty() {
            self.clear();
            return;
        }
        let _ = self.controls.SetIsEnabled(true);
        if self.shown.as_ref().map(|(t, _)| t.as_str()) != Some(title) {
            if let Ok(updater) = self.controls.DisplayUpdater() {
                let _ = updater.SetType(MediaPlaybackType::Music);
                if let Ok(music) = updater.MusicProperties() {
                    let _ = music.SetTitle(&HSTRING::from(title));
                    let _ = music.SetArtist(&HSTRING::from(artist));
                    let _ = music.SetAlbumTitle(&HSTRING::from(ALBUM_MARKER));
                }
                if let Some(art) = artwork() {
                    let _ = updater.SetThumbnail(&art);
                }
                let _ = updater.Update();
            }
        }
        let _ = self.controls.SetPlaybackStatus(if playing {
            MediaPlaybackStatus::Playing
        } else {
            MediaPlaybackStatus::Paused
        });
        if dur > 0.0 {
            if let Ok(tl) = SystemMediaTransportControlsTimelineProperties::new() {
                let span = |sec: f64| TimeSpan {
                    Duration: (sec.max(0.0) * 1e7) as i64,
                };
                let _ = tl.SetStartTime(span(0.0));
                let _ = tl.SetEndTime(span(dur));
                let _ = tl.SetMinSeekTime(span(0.0));
                let _ = tl.SetMaxSeekTime(span(dur));
                let _ = tl.SetPosition(span(pos.min(dur)));
                let _ = self.controls.UpdateTimelineProperties(&tl);
            }
        }
        self.shown = Some((title.to_string(), playing));
    }

    /// Nothing loaded: take the session down so the lock screen doesn't keep a dead psalm.
    pub fn clear(&mut self) {
        if self.shown.take().is_some() {
            let _ = self
                .controls
                .SetPlaybackStatus(MediaPlaybackStatus::Stopped);
            let _ = self.controls.SetIsEnabled(false);
            if let Ok(updater) = self.controls.DisplayUpdater() {
                let _ = updater.ClearAll();
                let _ = updater.Update();
            }
        }
    }
}

/// The app icon as the artwork. Any failure just means no artwork on the lock screen.
fn artwork() -> Option<RandomAccessStreamReference> {
    let stream = InMemoryRandomAccessStream::new().ok()?;
    let writer = DataWriter::CreateDataWriter(&stream.GetOutputStreamAt(0).ok()?).ok()?;
    writer.WriteBytes(ICON_PNG).ok()?;
    crate::media::wait(
        writer
            .StoreAsync()
            .and_then(|op| op.cast::<windows_future::IAsyncOperation<u32>>()),
        3000,
    )?;
    let _ = writer.FlushAsync();
    let _ = writer.DetachStream();
    stream.Seek(0).ok()?;
    RandomAccessStreamReference::CreateFromStream(
        &stream
            .cast::<windows::Storage::Streams::IRandomAccessStream>()
            .ok()?,
    )
    .ok()
}
