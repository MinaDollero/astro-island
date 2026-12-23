//! The licence check against the panel (astro-licence worker): one POST with the key and a
//! hashed machine id, a signed reply, and the features map in that reply gates the paid
//! switches. With no key (or an invalid one) the panel may answer with a free trial
//! anchored to this machine on the server (`reason: "trial"`, then `"trial_over"`); the
//! app sends an empty key for that, runs no trial clock of its own, and with no
//! successful call there is no trial. The free split below (Phone Link free, the rest
//! Pro) is only the no-reply default — a
//! verified reply's map replaces it whole, so the panel can change the split without a
//! rebuild. A verified reply is cached (licence.json) and trusted offline for 7 days; after
//! that the paid switches close but nothing is deleted — saved feature prefs, themes and
//! favourites stay, gating happens at use. A bad or missing signature is never cached and
//! never trusted.
//!
//! The signing secret ships in the app (updater::LICENCE_SECRET, next to FEED), so it is not
//! a secret from users: it stops a fake server handing a patched app a made-up answer
//! without also carrying the key. The machine GUID itself never leaves the PC, only its
//! SHA-256.
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, RwLock},
};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::ctx::{now_ms, Ctx, Wake};

pub const ENDPOINT: &str = "https://astro-licence.minoooobetroos.workers.dev/licence";
/// Every feature id the panel can gate, alphabetical (the signed string's order).
pub const FEATURE_IDS: [&str; 6] = [
    "bluetooth",
    "gaming",
    "oneclick",
    "phonelink",
    "taskbar",
    "themes",
];
/// The split with no key / no verified reply: Phone Link free, the rest Pro.
pub fn default_features() -> BTreeMap<String, bool> {
    FEATURE_IDS
        .iter()
        .map(|id| (id.to_string(), *id == "phonelink"))
        .collect()
}
/// Themes that stay free whatever the map says, so the island always has its own look:
/// the current default and the original. Every other theme is the paid "themes" feature.
pub const FREE_THEMES: [&str; 2] = ["madar", "original"];

const EVERY_MS: u64 = 6 * 60 * 60 * 1000;
const GRACE_MS: i64 = 7 * 24 * 60 * 60 * 1000;
const FILE: &str = "licence.json";

/// The effective map right now, read at use by the gated features (gaming strip, taskbar
/// strip, Phone Link, theme choice). Defaults until a verified reply says otherwise.
static ENTITLED: RwLock<Option<BTreeMap<String, bool>>> = RwLock::new(None);

pub fn allowed(id: &str) -> bool {
    ENTITLED
        .read()
        .unwrap()
        .as_ref()
        .unwrap_or(&default_features())
        .get(id)
        .copied()
        .unwrap_or(false)
}

/// The theme the island actually wears: the saved one while "themes" is entitled (or it is
/// a free theme), else the default look. The saved preference is never rewritten.
pub fn effective_theme(saved: &str) -> String {
    if allowed("themes") || FREE_THEMES.contains(&saved) {
        saved.to_string()
    } else {
        FREE_THEMES[0].to_string()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    pub active: bool,
    pub reason: String,
    pub expires: i64,
    pub features: BTreeMap<String, bool>,
    pub sig: String,
}

/// ASTRO-XXXX-XXXX-XXXX-XXXX, groups of four letters/digits. Returns the normalised
/// (trimmed, upper-case) key as it will be sent — the signature covers it as sent.
pub fn valid_key(raw: &str) -> Option<String> {
    let key = raw.trim().to_ascii_uppercase();
    let mut parts = key.split('-');
    if parts.next() != Some("ASTRO") {
        return None;
    }
    let groups: Vec<&str> = parts.collect();
    let ok = groups.len() == 4
        && groups
            .iter()
            .all(|g| g.len() == 4 && g.bytes().all(|b| b.is_ascii_alphanumeric()));
    ok.then_some(key)
}

/// The exact string the panel signs.
pub fn signed_string(key: &str, r: &Reply) -> String {
    let pairs: Vec<String> = FEATURE_IDS
        .iter()
        .map(|id| {
            format!(
                "{id}={}",
                r.features.get(*id).copied().unwrap_or(false) as u8
            )
        })
        .collect();
    format!(
        "v1|{key}|{}|{}|{}",
        r.active as u8,
        r.expires,
        pairs.join(",")
    )
}

/// HMAC-SHA256 (RFC 2104) over the sha2 crate already in the tree; no new dependency.
pub fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        k[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut inner = Sha256::new();
    inner.update(k.iter().map(|b| b ^ 0x36).collect::<Vec<_>>());
    inner.update(msg);
    let mut outer = Sha256::new();
    outer.update(k.iter().map(|b| b ^ 0x5c).collect::<Vec<_>>());
    outer.update(inner.finalize());
    outer.finalize().into()
}

fn hex_bytes(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let val = |b: u8| match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    };
    let clean: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::new();
    for chunk in clean.chunks(4) {
        if chunk.len() < 2 {
            return None;
        }
        let mut n = [0u8; 4];
        let mut pad = 0;
        for (i, &b) in chunk.iter().enumerate() {
            if b == b'=' {
                pad += 1;
            } else if pad > 0 {
                return None;
            } else {
                n[i] = val(b)?;
            }
        }
        if chunk.len() != 4 && pad == 0 {
            return None;
        }
        let v = (n[0] as u32) << 18 | (n[1] as u32) << 12 | (n[2] as u32) << 6 | n[3] as u32;
        out.push((v >> 16) as u8);
        if pad < 2 {
            out.push((v >> 8) as u8);
        }
        if pad < 1 {
            out.push(v as u8);
        }
    }
    Some(out)
}

/// The reply is trusted only when its signature verifies. The secret is a hex string; the
/// panel may key the HMAC with the decoded bytes or with the string itself — both derive
/// from the same shipped constant, so either is accepted and neither is weaker.
pub fn verify(key: &str, r: &Reply) -> bool {
    let Some(sig) = b64_decode(&r.sig) else {
        return false;
    };
    if sig.len() != 32 {
        return false;
    }
    let msg = signed_string(key, r);
    let secret = crate::updater::LICENCE_SECRET;
    let mut keys = vec![secret.as_bytes().to_vec()];
    if let Some(bytes) = hex_bytes(secret) {
        keys.push(bytes);
    }
    keys.iter().any(|k| {
        let mac = hmac_sha256(k, msg.as_bytes());
        mac.iter().zip(&sig).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
    })
}

pub fn parse_reply(v: &Value) -> Option<Reply> {
    let features = v.get("features")?.as_object()?;
    Some(Reply {
        active: v.get("active")?.as_bool()?,
        reason: v.get("reason")?.as_str()?.to_string(),
        expires: v.get("expires")?.as_i64()?,
        features: FEATURE_IDS
            .iter()
            .map(|id| {
                (
                    id.to_string(),
                    features.get(*id).and_then(Value::as_bool).unwrap_or(false),
                )
            })
            .collect(),
        sig: v
            .get("sig")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
    })
}

/// What the map means right now: a verified reply inside its 7-day offline grace (and not
/// past its own expiry) drives the split. `expires: 0` with `active: true` is a lifetime
/// licence — no expiry at all, never converted to a date; it follows the same 7-day
/// offline grace as any verified reply, so a lifetime key still needs a successful
/// recheck within a week of the last one or the paid switches close until it can.
/// An inactive reply (unknown / inactive / expired
/// / device_limit / trial_over) closes the paid switches but leaves the panel's free
/// marks standing, so a feature the panel calls free works even on a dead key. A trial
/// reply is the exception to the grace: it is trusted offline until the trial's own
/// server-set end and not a moment past it — the app never extends a trial locally.
/// No reply, a stale one, or a bad signature: the no-reply default.
pub fn effective(reply: Option<&(Reply, i64)>, now: i64) -> BTreeMap<String, bool> {
    let Some((r, arrived)) = reply else {
        return default_features();
    };
    if r.reason == "trial" {
        if r.active && r.expires > now {
            return r.features.clone();
        }
        return default_features();
    }
    if now - arrived > GRACE_MS || (r.expires != 0 && r.expires <= now && r.active) {
        return default_features();
    }
    if r.active {
        return r.features.clone();
    }
    let defaults = default_features();
    FEATURE_IDS
        .iter()
        .map(|id| {
            let free_marked = r.features.get(*id).copied().unwrap_or(false)
                && defaults.get(*id).copied().unwrap_or(false);
            (id.to_string(), free_marked)
        })
        .collect()
}

/// SHA-256 of the machine id, lower-case hex. The raw GUID never leaves the PC.
pub fn fingerprint_of(machine_guid: &str) -> String {
    Sha256::digest(machine_guid.trim().as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(windows)]
fn machine_fingerprint() -> Option<String> {
    use windows::{
        core::HSTRING,
        Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ},
    };
    let mut buf = [0u16; 128];
    let mut size = (buf.len() * 2) as u32;
    let ok = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            &HSTRING::from(r"SOFTWARE\Microsoft\Cryptography"),
            &HSTRING::from("MachineGuid"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut size),
        )
    }
    .is_ok();
    if !ok {
        return None;
    }
    let guid = String::from_utf16_lossy(&buf)
        .trim_end_matches('\0')
        .trim()
        .to_string();
    (!guid.is_empty()).then(|| fingerprint_of(&guid))
}

#[cfg(not(windows))]
fn machine_fingerprint() -> Option<String> {
    None
}

#[derive(Default)]
struct Inner {
    key: Option<String>,
    /// The last verified reply and when it arrived (ms). Never an unverified one.
    reply: Option<(Reply, i64)>,
    bad_sig: bool,
    /// The last check could not reach the panel (offline, HTTP error, unreadable reply).
    unreachable: bool,
    checking: bool,
}

pub struct Licence {
    ctx: Ctx,
    inner: Mutex<Inner>,
    wake: Arc<Wake>,
    /// Told on the window thread after every state change, so gated switches re-apply.
    on_change: Arc<dyn Fn() + Send + Sync>,
}

impl Licence {
    pub fn new(ctx: Ctx, on_change: Arc<dyn Fn() + Send + Sync>) -> Arc<Licence> {
        let mut inner = Inner::default();
        if let Some(saved) = ctx.store().load(FILE) {
            inner.key = saved.get("key").and_then(Value::as_str).and_then(valid_key);
            if let (Some(reply_v), Some(arrived)) = (
                saved.get("reply"),
                saved.get("arrived").and_then(Value::as_i64),
            ) {
                // the cache is re-verified on load: a hand-edited licence.json earns
                // nothing. A trial reply was signed over the empty key as sent.
                let sent = inner.key.as_deref().unwrap_or_default();
                if let Some(reply) = parse_reply(reply_v).filter(|r| verify(sent, r)) {
                    inner.reply = Some((reply, arrived));
                }
            }
        }
        let me = Arc::new(Licence {
            ctx,
            inner: Mutex::new(inner),
            wake: Arc::new(Wake::new()),
            on_change,
        });
        me.publish();
        // startup check, then every 6 hours. With no key the check still runs (empty
        // key) because that is how the server-anchored trial is answered; with no
        // successful call there is simply no trial and the free split stands.
        let thread = me.clone();
        std::thread::spawn(move || loop {
            thread.check();
            thread.wake.sleep(EVERY_MS);
        });
        me
    }

    fn publish(&self) {
        let (map, snap) = {
            let inner = self.inner.lock().unwrap();
            (
                effective(inner.reply.as_ref(), now_ms() as i64),
                self.snapshot_locked(&inner),
            )
        };
        *ENTITLED.write().unwrap() = Some(map);
        self.ctx.send("licence", snap);
        (self.on_change)();
    }

    fn save(&self, inner: &Inner) {
        let data = match (&inner.key, &inner.reply) {
            (key, Some((r, arrived))) => json!({
                "key": key.as_deref().unwrap_or_default(),
                "arrived": arrived,
                "reply": { "active": r.active, "reason": r.reason, "expires": r.expires, "features": r.features, "sig": r.sig },
            }),
            (Some(key), None) => json!({ "key": key }),
            _ => json!({}),
        };
        let _ = self.ctx.store().save(FILE, &data);
    }

    /// One check against the panel. Blocking: worker threads only.
    fn check(&self) {
        // the key as sent: the stored one, or empty — an empty (or invalid) key is how
        // the panel answers with this machine's trial, and the signature covers it as sent
        let stored = self.inner.lock().unwrap().key.clone();
        let key = stored.clone().unwrap_or_default();
        {
            let mut inner = self.inner.lock().unwrap();
            if inner.checking {
                return;
            }
            inner.checking = true;
        }
        let outcome = (|| -> Result<Reply, bool> {
            // Err(true): an answer arrived but its signature did not verify.
            // Err(false): the panel could not be reached or read (offline grace applies).
            let fp = machine_fingerprint().ok_or(false)?;
            let body = json!({ "key": key, "fp": fp }).to_string();
            let r = nova_core::http::request(
                "POST",
                ENDPOINT,
                "Content-Type: application/json\r\n",
                Some(body.as_bytes()),
                15000,
            )
            .map_err(|_| false)?;
            if !r.ok() || r.body.len() > 64 * 1024 {
                return Err(false);
            }
            let v: Value = serde_json::from_slice(&r.body).map_err(|_| false)?;
            let reply = parse_reply(&v).ok_or(false)?;
            if verify(&key, &reply) {
                Ok(reply)
            } else {
                Err(true)
            }
        })();
        {
            let mut inner = self.inner.lock().unwrap();
            inner.checking = false;
            // the key may have been removed or replaced while the request was out
            if inner.key == stored {
                match outcome {
                    Ok(reply) => {
                        inner.reply = Some((reply, now_ms() as i64));
                        inner.bad_sig = false;
                        inner.unreachable = false;
                        self.save(&inner);
                    }
                    Err(true) => {
                        // not licensed, not cached: the previous verified reply is dropped
                        // too, since the panel's answer for this key cannot be trusted
                        inner.reply = None;
                        inner.bad_sig = true;
                        inner.unreachable = false;
                        self.save(&inner);
                        nova_core::log::warn(
                            "[licence] reply signature did not verify; treated as not licensed",
                        );
                    }
                    Err(false) => inner.unreachable = true,
                }
            }
        }
        self.publish();
    }

    /// Activate from Settings: store the key, check now (blocking — call off the UI
    /// thread), answer with the resulting snapshot.
    pub fn activate(&self, raw: &str) -> Value {
        let Some(key) = valid_key(raw) else {
            let mut snap = self.snapshot();
            snap["error"] = json!("bad-key");
            return snap;
        };
        {
            let mut inner = self.inner.lock().unwrap();
            if inner.key.as_deref() != Some(&key) {
                inner.reply = None;
                inner.bad_sig = false;
                inner.unreachable = false;
            }
            inner.key = Some(key);
            self.save(&inner);
        }
        self.publish();
        self.check();
        self.wake.wake(); // the 6-hour clock restarts from this check
        self.snapshot()
    }

    /// Remove this device: the key and the cached reply go from this PC, and the next
    /// check (woken below) asks with an empty key, so whatever trial this machine has
    /// is answered afresh. Freeing the device on the panel itself is done in the panel
    /// (the endpoint has no such call).
    pub fn remove(&self) -> Value {
        {
            let mut inner = self.inner.lock().unwrap();
            *inner = Inner::default();
            self.save(&inner);
        }
        self.publish();
        self.wake.wake();
        self.snapshot()
    }

    pub fn snapshot(&self) -> Value {
        let inner = self.inner.lock().unwrap();
        self.snapshot_locked(&inner)
    }

    fn snapshot_locked(&self, inner: &Inner) -> Value {
        let now = now_ms() as i64;
        let map = effective(inner.reply.as_ref(), now);
        let (state, reason, expires, checked) = match (&inner.key, &inner.reply) {
            (_, _) if inner.bad_sig => ("bad-signature", "", 0, 0),
            (_, None) if inner.key.is_none() => ("free", "", 0, 0),
            (_, None) => ("unchecked", "", 0, 0),
            (_, Some((r, arrived))) => {
                // a trial is judged by its own server-set end, never by the 7-day grace
                let state = if r.reason == "trial" {
                    if r.active && r.expires > now {
                        "trial"
                    } else {
                        "trial_over"
                    }
                } else if r.reason == "trial_over" {
                    "trial_over"
                } else if now - arrived > GRACE_MS {
                    "stale"
                } else if r.active && (r.expires == 0 || r.expires > now) {
                    "pro"
                } else {
                    match r.reason.as_str() {
                        "expired" => "expired",
                        "device_limit" => "device_limit",
                        "unknown" => "unknown",
                        _ => "inactive",
                    }
                };
                (state, r.reason.as_str(), r.expires, *arrived)
            }
        };
        json!({
            "hasKey": inner.key.is_some(),
            "keyHint": inner.key.as_ref().map(|k| format!("ASTRO-••••-••••-••••-{}", &k[k.len() - 4..])),
            "state": state,
            "reason": reason,
            "expires": expires,
            "features": map,
            "checkedAt": checked,
            "unreachable": inner.unreachable,
            "checking": inner.checking,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(active: bool, expires: i64, on: &[&str]) -> Reply {
        Reply {
            active,
            reason: if active {
                "ok".into()
            } else {
                "expired".into()
            },
            expires,
            features: FEATURE_IDS
                .iter()
                .map(|id| (id.to_string(), on.contains(id)))
                .collect(),
            sig: String::new(),
        }
    }

    #[test]
    fn signed_string_matches_the_briefs_example() {
        let r = reply(true, 1798129004918, &FEATURE_IDS);
        assert_eq!(
            signed_string("ASTRO-ABCD-EFGH-JKLM-NPQR", &r),
            "v1|ASTRO-ABCD-EFGH-JKLM-NPQR|1|1798129004918|bluetooth=1,gaming=1,oneclick=1,phonelink=1,taskbar=1,themes=1"
        );
    }

    #[test]
    fn hmac_matches_rfc4231() {
        // RFC 4231 test case 1
        let mac = hmac_sha256(&[0x0b; 20], b"Hi There");
        let hex: String = mac.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            hex,
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
        // test case 2
        let mac = hmac_sha256(b"Jefe", b"what do ya want for nothing?");
        let hex: String = mac.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            hex,
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn verify_accepts_a_signed_reply_and_rejects_tampering() {
        let key = "ASTRO-ABCD-EFGH-JKLM-NPQR";
        let mut r = reply(true, 1798129004918, &["gaming", "phonelink"]);
        // sign the way the panel does, with the decoded secret bytes
        let mac = hmac_sha256(
            &hex_bytes(crate::updater::LICENCE_SECRET).unwrap(),
            signed_string(key, &r).as_bytes(),
        );
        r.sig = b64_encode(&mac);
        assert!(verify(key, &r));
        let mut tampered = r.clone();
        tampered.features.insert("themes".into(), true);
        assert!(!verify(key, &tampered));
        let mut unsigned = r.clone();
        unsigned.sig = String::new();
        assert!(!verify(key, &unsigned));
        assert!(!verify("ASTRO-XXXX-XXXX-XXXX-XXXX", &r));
    }

    fn b64_encode(data: &[u8]) -> String {
        const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in data.chunks(3) {
            let b = [
                chunk[0],
                *chunk.get(1).unwrap_or(&0),
                *chunk.get(2).unwrap_or(&0),
            ];
            let v = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
            out.push(T[(v >> 18) as usize & 63] as char);
            out.push(T[(v >> 12) as usize & 63] as char);
            out.push(if chunk.len() > 1 {
                T[(v >> 6) as usize & 63] as char
            } else {
                '='
            });
            out.push(if chunk.len() > 2 {
                T[v as usize & 63] as char
            } else {
                '='
            });
        }
        out
    }

    #[test]
    fn key_format_and_fingerprint() {
        assert_eq!(
            valid_key(" astro-abcd-efgh-jklm-npqr ").as_deref(),
            Some("ASTRO-ABCD-EFGH-JKLM-NPQR")
        );
        assert_eq!(valid_key("ASTRO-ABC-EFGH-JKLM-NPQR"), None);
        assert_eq!(valid_key("XXXX-ABCD-EFGH-JKLM-NPQR"), None);
        assert_eq!(valid_key(""), None);
        // SHA-256 of "abc", the well-known vector; the GUID itself is never sent
        assert_eq!(
            fingerprint_of("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn offline_grace_and_gating_map() {
        let now = 1_800_000_000_000i64;
        // no reply: Phone Link free, the rest Pro
        let m = effective(None, now);
        assert!(m["phonelink"] && !m["gaming"] && !m["themes"] && !m["taskbar"]);
        // active reply inside grace: the panel's map, whole
        let r = reply(true, now + GRACE_MS, &["gaming", "themes", "phonelink"]);
        let m = effective(Some(&(r.clone(), now - GRACE_MS + 1)), now);
        assert!(m["gaming"] && m["themes"] && !m["taskbar"]);
        // past 7 days offline: paid closes, free stays
        let m = effective(Some(&(r, now - GRACE_MS - 1)), now);
        assert!(!m["gaming"] && m["phonelink"]);
        // device_limit: even a map full of trues unlocks nothing paid here
        let mut r = reply(false, 0, &FEATURE_IDS);
        r.reason = "device_limit".into();
        let m = effective(Some(&(r, now)), now);
        assert!(!m["gaming"] && !m["themes"] && m["phonelink"]);
        // expired by its own date inside grace
        let r = reply(true, now - 1, &FEATURE_IDS);
        let m = effective(Some(&(r, now)), now);
        assert!(!m["gaming"] && m["phonelink"]);
        // trial: paid on until the server-set end, even past the 7-day grace offline,
        // and off the moment that end passes — never extended locally
        let mut r = reply(true, now + GRACE_MS, &FEATURE_IDS);
        r.reason = "trial".into();
        let m = effective(Some(&(r.clone(), now - GRACE_MS - 1)), now);
        assert!(m["gaming"] && m["themes"]);
        let m = effective(Some(&(r, now - GRACE_MS - 1)), now + GRACE_MS);
        assert!(!m["gaming"] && m["phonelink"]);
        // lifetime: expires 0, active — the panel's map inside the same 7-day
        // offline grace, paid closes past it until a recheck succeeds
        let r = reply(true, 0, &FEATURE_IDS);
        let m = effective(Some(&(r.clone(), now - GRACE_MS + 1)), now);
        assert!(m["gaming"] && m["themes"] && m["taskbar"]);
        let m = effective(Some(&(r, now - GRACE_MS - 1)), now);
        assert!(!m["gaming"] && m["phonelink"]);
        // trial_over: paid off, free marks stand, even if the map says otherwise
        let mut r = reply(false, now - 1, &FEATURE_IDS);
        r.reason = "trial_over".into();
        let m = effective(Some(&(r, now)), now);
        assert!(!m["gaming"] && !m["themes"] && m["phonelink"]);
    }

    #[test]
    fn trial_reply_signed_over_the_empty_key_verifies() {
        let mut r = reply(true, 1798129004918, &FEATURE_IDS);
        r.reason = "trial".into();
        assert!(signed_string("", &r).starts_with("v1||1|1798129004918|"));
        let mac = hmac_sha256(
            &hex_bytes(crate::updater::LICENCE_SECRET).unwrap(),
            signed_string("", &r).as_bytes(),
        );
        r.sig = b64_encode(&mac);
        assert!(verify("", &r));
        assert!(!verify("ASTRO-ABCD-EFGH-JKLM-NPQR", &r));
    }
}
