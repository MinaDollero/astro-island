//! The default speaker's volume and mute (Audio in NovaHelper.cs). The device is looked up on
//! every call, so switching to headphones is followed without any extra work.
//! Below that, per-app mute for auto-mute ads (admute.rs): the audio sessions of one process
//! name (a browser's audio lives in its child processes, all with the browser's exe name), muted
//! and restored through ISimpleAudioVolume - the same sessions the Windows volume mixer shows.
use windows::{
    core::{GUID, Interface},
    Win32::{
        Media::Audio::{eMultimedia, eRender, Endpoints::IAudioEndpointVolume, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator},
        System::Com::{CoCreateInstance, CLSCTX_ALL},
    },
};

fn endpoint() -> windows::core::Result<IAudioEndpointVolume> {
    unsafe {
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let dev = en.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
        dev.Activate(CLSCTX_ALL, None)
    }
}

pub fn volume() -> windows::core::Result<f32> {
    unsafe { endpoint()?.GetMasterVolumeLevelScalar() }
}

pub fn muted() -> windows::core::Result<bool> {
    unsafe { Ok(endpoint()?.GetMute()?.as_bool()) }
}

pub fn set_volume(v: f32) -> windows::core::Result<()> {
    unsafe { endpoint()?.SetMasterVolumeLevelScalar(v, &GUID::zeroed()) }
}

pub fn set_mute(m: bool) -> windows::core::Result<()> {
    unsafe { endpoint()?.SetMute(m, &GUID::zeroed()) }
}

/// One audio session's exact state before we muted it, so it can be put back as it was.
#[derive(Clone, Copy, Debug)]
pub struct SavedSession {
    pub pid: u32,
    pub volume: f32,
    pub muted: bool,
}

/// Every audio session on the default output belonging to a process with this exe name
/// (no extension, any case): (pid, volume control). Our own process is never included.
/// Sessions are re-enumerated on every call: they come and go with tabs and devices, and a
/// saved interface pointer would outlive the session it belonged to.
fn app_sessions(proc_name: &str) -> Vec<(u32, ISimpleAudioVolume)> {
    let own = std::process::id();
    let look = || -> windows::core::Result<Vec<(u32, ISimpleAudioVolume)>> {
        let mut out = Vec::new();
        unsafe {
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let dev = en.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
            let mgr: IAudioSessionManager2 = dev.Activate(CLSCTX_ALL, None)?;
            let list = mgr.GetSessionEnumerator()?;
            for i in 0..list.GetCount()? {
                let Ok(s) = list.GetSession(i) else { continue };
                let Ok(c) = s.cast::<IAudioSessionControl2>() else { continue };
                let Ok(pid) = c.GetProcessId() else { continue };
                if pid == 0 || pid == own || !crate::win::process_name(pid).eq_ignore_ascii_case(proc_name) {
                    continue;
                }
                if let Ok(v) = s.cast::<ISimpleAudioVolume>() {
                    out.push((pid, v));
                }
            }
        }
        Ok(out)
    };
    look().unwrap_or_default()
}

/// Mute every audio session of `proc_name`, returning each one's exact previous volume and
/// mute for restore_app. Empty when the app has no session on the default output right now
/// (the caller retries next tick: the session can appear a moment after the metadata does).
pub fn mute_app(proc_name: &str) -> Vec<SavedSession> {
    let mut saved = Vec::new();
    for (pid, v) in app_sessions(proc_name) {
        unsafe {
            let (Ok(volume), Ok(muted)) = (v.GetMasterVolume(), v.GetMute()) else { continue };
            if v.SetMute(true, &GUID::zeroed()).is_ok() {
                saved.push(SavedSession { pid, volume, muted: muted.as_bool() });
            }
        }
    }
    saved
}

/// Put back exactly what mute_app saved, session by session. A pid whose session is gone
/// (tab closed, browser exited) needs nothing: a gone session is not muted any more. If the
/// user changed the app's volume in the mixer while it was muted, this overwrites that with
/// the pre-ad value - the price of restoring exactly, and the ad is short.
pub fn restore_app(saved: &[SavedSession]) {
    if saved.is_empty() {
        return;
    }
    // the process name isn't kept: match on pid alone, across all sessions
    let look = || -> windows::core::Result<()> {
        unsafe {
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let dev = en.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
            let mgr: IAudioSessionManager2 = dev.Activate(CLSCTX_ALL, None)?;
            let list = mgr.GetSessionEnumerator()?;
            for i in 0..list.GetCount()? {
                let Ok(s) = list.GetSession(i) else { continue };
                let Ok(c) = s.cast::<IAudioSessionControl2>() else { continue };
                let Ok(pid) = c.GetProcessId() else { continue };
                let Some(want) = saved.iter().find(|x| x.pid == pid) else { continue };
                if let Ok(v) = s.cast::<ISimpleAudioVolume>() {
                    let _ = v.SetMasterVolume(want.volume, &GUID::zeroed());
                    let _ = v.SetMute(want.muted, &GUID::zeroed());
                }
            }
        }
        Ok(())
    };
    let _ = look();
}
