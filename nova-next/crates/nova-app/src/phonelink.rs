//! Phone Link: phone notifications over the home Wi-Fi, the desktop half.
//!
//! The wire format is fixed by the already-built Android app and matched exactly here:
//! the phone opens a TCP connection to this PC on port 47823, sends one line of JSON,
//! reads one line back, and closes. No persistent connection, no framing beyond the
//! newline.
//!   pairing:      {"pair":"<4 digit code>","name":"<phone model>"}
//!                 -> {"ok":true} when the code matches the one the island is showing,
//!                    otherwise {"ok":false}
//!   notification: {"app":"...","title":"...","text":"...","when":<ms>,"code":"<paired code>"}
//!                 -> {"ok":true} when accepted, otherwise {"ok":false}
//!
//! Off by default (`phoneLink` feature): nothing listens until it is switched on, since
//! this opens a port. The first listen triggers the Windows Firewall prompt; it has to be
//! allowed or the phone cannot reach the PC. A bind failure (port already in use, say)
//! is kept in the snapshot and shown on the Phone Link page, never silent.
//!
//! Honest limits: the code travels in plain text on the LAN (the fixed format has no
//! TLS), and four digits is a small space. Pairing attempts are rate-limited with a
//! lockout, failed replies are throttled, and only the code's SHA-256 hash is stored
//! (phonelink.json) — but anyone on the same network who captures a notification can
//! replay its code. Notifications themselves live in memory only (newest first, cap 50,
//! oldest dropped past the cap) and are never written to disk.
//!
//! Connection state is last-seen based, because there is no persistent connection to
//! observe: "unpaired" (nothing paired yet), "never-seen" (paired, but no message since
//! — pairing itself counts as seen, so this is the state after a restart), "connected"
//! (a message arrived within the last 15 minutes), "silent" (seen before, quiet since,
//! with the last-seen time — the phone may be off this network, or simply quiet).

use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub const PORT: u16 = 47823;
const MAX_LINE: usize = 64 * 1024;
const CAP: usize = 50;
const CODE_TTL: Duration = Duration::from_secs(10 * 60);
const CONNECTED_WINDOW_MS: i64 = 15 * 60 * 1000;
/// Pairing lockout: this many failed attempts inside the window locks pairing out.
const FAIL_LIMIT: usize = 5;
const FAIL_WINDOW: Duration = Duration::from_secs(5 * 60);
const LOCKOUT: Duration = Duration::from_secs(5 * 60);
/// Failed replies are spaced at least this far apart, so guessing the code over the
/// LAN is capped at a few tries a second however many connections are opened.
const FAIL_REPLY_GAP: Duration = Duration::from_millis(200);

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// The stored form of a pairing code: a salted SHA-256, hex. Four digits can be
/// brute-forced offline from the hash, so this only keeps the code itself off disk.
fn code_hash(code: &str) -> String {
    let mut h = Sha256::new();
    h.update(b"astro-phonelink:");
    h.update(code.as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Length-checked constant-time compare for codes and hashes.
fn ct_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn valid_code(s: &str) -> bool {
    s.len() == 4 && s.bytes().all(|b| b.is_ascii_digit())
}

fn truncate(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

#[derive(Clone)]
struct Notif {
    phone: String,
    app: String,
    title: String,
    text: String,
    when: i64,
    recv: i64,
}

#[derive(Clone)]
struct Paired {
    name: String,
    hash: String,
    paired_at: i64,
    /// per-phone on/off: off silences this phone only (dropped at the gate,
    /// not shown, not counted, not queued); other phones keep arriving
    enabled: bool,
    last_seen: Option<i64>,
}

struct Inner {
    enabled: bool,
    listening: bool,
    listen_error: Option<String>,
    pending: Option<(String, Instant)>,
    phones: Vec<Paired>,
    notifs: VecDeque<Notif>,
    failures: Vec<Instant>,
    locked_until: Option<Instant>,
    last_fail_reply: Option<Instant>,
}

impl Inner {
    fn last_seen(&self) -> Option<i64> {
        self.phones.iter().filter_map(|p| p.last_seen).max()
    }

    fn state(&self) -> &'static str {
        if !self.enabled {
            return "off";
        }
        match self.last_seen() {
            _ if self.phones.is_empty() => "unpaired",
            None => "never-seen",
            Some(t) if now_ms() - t <= CONNECTED_WINDOW_MS => "connected",
            Some(_) => "silent",
        }
    }

    fn snapshot(&self) -> Value {
        let (pending_code, pending_secs) = match &self.pending {
            Some((code, until)) if *until > Instant::now() => {
                (json!(code), json!((*until - Instant::now()).as_secs()))
            }
            _ => (Value::Null, Value::Null),
        };
        let phones: Vec<Value> = self.phones.iter().map(|p| json!({
            "name": p.name, "pairedAt": p.paired_at, "enabled": p.enabled, "lastSeen": p.last_seen,
        })).collect();
        json!({
            "enabled": self.enabled,
            "listening": self.listening,
            "listenError": self.listen_error,
            "state": self.state(),
            // first phone, for older page code; "phones" is the full list
            "paired": phones.first().cloned().unwrap_or(Value::Null),
            "phones": phones,
            "lastSeen": self.last_seen(),
            "pendingCode": pending_code,
            "pendingExpiresSec": pending_secs,
            "addresses": lan_addresses(),
            "port": PORT,
            "notifications": self.notifs.iter().map(|n| json!({
                "phone": n.phone, "app": n.app, "title": n.title, "text": n.text, "when": n.when, "recv": n.recv,
            })).collect::<Vec<_>>(),
        })
    }
}

/// What one incoming line asks for, parsed and field-capped. Anything else is malformed.
enum Msg {
    Pair {
        code: String,
        name: String,
    },
    Notif {
        app: String,
        title: String,
        text: String,
        when: i64,
        code: String,
    },
}

fn parse_line(line: &str) -> Option<Msg> {
    let v: Value = serde_json::from_str(line.trim()).ok()?;
    let obj = v.as_object()?;
    if let Some(code) = obj.get("pair") {
        let code = code.as_str()?;
        if !valid_code(code) {
            return None;
        }
        let name = obj.get("name").and_then(Value::as_str).unwrap_or("Phone");
        return Some(Msg::Pair {
            code: code.to_string(),
            name: truncate(name.trim(), 80),
        });
    }
    let code = obj.get("code")?.as_str()?;
    if !valid_code(code) {
        return None;
    }
    let field = |k: &str, max: usize| {
        truncate(obj.get(k).and_then(Value::as_str).unwrap_or("").trim(), max)
    };
    let when = obj
        .get("when")
        .and_then(Value::as_i64)
        .filter(|w| *w > 0)
        .unwrap_or_else(now_ms);
    Some(Msg::Notif {
        app: field("app", 80),
        title: field("title", 200),
        text: field("text", 2000),
        when,
        code: code.to_string(),
    })
}

pub struct PhoneLink {
    inner: Arc<Mutex<Inner>>,
    store: nova_core::settings::Store,
    /// (channel, data) to the island page, through the bus.
    emit: Arc<dyn Fn(&str, Value) + Send + Sync>,
    stop: Arc<AtomicBool>,
    listener: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl PhoneLink {
    pub fn new(dir: PathBuf, emit: Arc<dyn Fn(&str, Value) + Send + Sync>) -> Arc<PhoneLink> {
        let store = nova_core::settings::Store::new(dir);
        // the remembered pairing: name + code hash only, never the code, never notifications
        // remembered pairings: names + code hashes only. The old single-phone
        // shape ({name, codeHash, pairedAt}) migrates to a one-phone list.
        let phones = store.load("phonelink.json").map(|v| {
            let one = |o: &Value| -> Option<Paired> {
                Some(Paired {
                    name: truncate(o["name"].as_str()?, 80),
                    hash: o["codeHash"].as_str()?.to_string(),
                    paired_at: o["pairedAt"].as_i64().unwrap_or(0),
                    enabled: o["enabled"].as_bool().unwrap_or(true),
                    last_seen: None,
                })
            };
            match v["phones"].as_array() {
                Some(list) => list.iter().filter_map(one).take(8).collect(),
                None => one(&v).into_iter().collect(),
            }
        }).unwrap_or_default();
        Arc::new(PhoneLink {
            inner: Arc::new(Mutex::new(Inner {
                enabled: false,
                listening: false,
                listen_error: None,
                pending: None,
                phones,
                notifs: VecDeque::new(),
                failures: Vec::new(),
                locked_until: None,
                last_fail_reply: None,
            })),
            store,
            emit,
            stop: Arc::new(AtomicBool::new(false)),
            listener: Mutex::new(None),
        })
    }

    fn publish(&self) {
        let snap = self.inner.lock().unwrap().snapshot();
        (self.emit)("phonelink", snap);
    }

    pub fn snapshot(&self) -> Value {
        self.inner.lock().unwrap().snapshot()
    }

    /// The feature switch: on starts the listener thread, off stops it and closes the
    /// port. Nothing listens while off.
    pub fn set_enabled(self: &Arc<Self>, on: bool) {
        {
            let mut inner = self.inner.lock().unwrap();
            if inner.enabled == on {
                return;
            }
            inner.enabled = on;
            if !on {
                inner.pending = None;
            }
        }
        if on {
            self.stop.store(false, Ordering::SeqCst);
            let me = self.clone();
            let handle = std::thread::Builder::new()
                .name("phonelink".into())
                .spawn(move || me.listen_loop())
                .ok();
            *self.listener.lock().unwrap() = handle;
        } else {
            self.stop.store(true, Ordering::SeqCst);
            wake_listener();
            if let Some(h) = self.listener.lock().unwrap().take() {
                let _ = h.join();
            }
            let mut inner = self.inner.lock().unwrap();
            inner.listening = false;
            inner.listen_error = None;
        }
        self.publish();
    }

    /// A fresh four-digit pairing code, shown on the Phone Link page. Valid for ten
    /// minutes, until it pairs, or until a newer code replaces it.
    pub fn new_pair_code(&self) -> Value {
        let code = gen_code();
        {
            let mut inner = self.inner.lock().unwrap();
            inner.pending = Some((code, Instant::now() + CODE_TTL));
        }
        self.publish();
        self.snapshot()
    }

    fn save_phones(&self, inner: &Inner) {
        let list: Vec<Value> = inner.phones.iter().map(|p| json!({
            "name": p.name, "codeHash": p.hash, "pairedAt": p.paired_at, "enabled": p.enabled,
        })).collect();
        let _ = self.store.save("phonelink.json", &json!({ "phones": list }));
    }

    /// Unpair one phone by name, or every phone when no name is given.
    pub fn unpair(&self, name: Option<&str>) -> Value {
        {
            let mut inner = self.inner.lock().unwrap();
            match name {
                Some(n) => inner.phones.retain(|p| p.name != n),
                None => inner.phones.clear(),
            }
            inner.pending = None;
            self.save_phones(&inner);
        }
        self.publish();
        self.snapshot()
    }

    /// Per-phone on/off: silence one phone, keep the others.
    pub fn set_phone_enabled(&self, name: &str, on: bool) -> Value {
        {
            let mut inner = self.inner.lock().unwrap();
            if let Some(p) = inner.phones.iter_mut().find(|p| p.name == name) {
                p.enabled = on;
            }
            self.save_phones(&inner);
        }
        self.publish();
        self.snapshot()
    }

    pub fn clear_notifications(&self) -> Value {
        self.inner.lock().unwrap().notifs.clear();
        self.publish();
        self.snapshot()
    }

    /// One incoming line -> the one reply line. Pure state work; the socket code in
    /// listen_loop only moves bytes.
    fn handle_line(&self, line: &str) -> bool {
        let Some(msg) = parse_line(line) else {
            return false;
        };
        let mut inner = self.inner.lock().unwrap();
        if !inner.enabled {
            return false;
        }
        match msg {
            Msg::Pair { code, name } => {
                if inner.locked_until.is_some_and(|t| t > Instant::now()) {
                    return false;
                }
                let ok = match &inner.pending {
                    Some((pending, until)) => *until > Instant::now() && ct_eq(&code, pending),
                    None => false,
                };
                if !ok {
                    record_failure(&mut inner);
                    return false;
                }
                let paired = Paired {
                    name: if name.is_empty() { "Phone".into() } else { name },
                    hash: code_hash(&code),
                    paired_at: now_ms(),
                    enabled: true,
                    last_seen: Some(now_ms()),
                };
                // several phones: pairing again replaces that phone (same
                // name or same code), a new phone joins the list (cap 8)
                inner.phones.retain(|p| p.name != paired.name && p.hash != paired.hash);
                inner.phones.push(paired);
                while inner.phones.len() > 8 {
                    inner.phones.remove(0);
                }
                self.save_phones(&inner);
                inner.pending = None;
                inner.failures.clear();
                inner.locked_until = None;
                drop(inner);
                self.publish();
                true
            }
            Msg::Notif {
                app,
                title,
                text,
                when,
                code,
            } => {
                let hash = code_hash(&code);
                let Some(idx) = inner.phones.iter().position(|p| ct_eq(&hash, &p.hash)) else {
                    record_failure(&mut inner);
                    return false;
                };
                let recv = now_ms();
                inner.phones[idx].last_seen = Some(recv);
                let phone = inner.phones[idx].name.clone();
                // per-phone off, Do not disturb, gaming silence and the 10 s
                // duplicate window all drop here: not shown, not counted,
                // not queued. The phone still gets ok (it was accepted;
                // retrying would only duplicate).
                if !inner.phones[idx].enabled
                    || !crate::notify_gate::should_show(&app, &title, &text)
                {
                    drop(inner);
                    self.publish();
                    return true;
                }
                inner.notifs.push_front(Notif {
                    phone,
                    app,
                    title,
                    text,
                    when,
                    recv,
                });
                while inner.notifs.len() > CAP {
                    inner.notifs.pop_back(); // oldest dropped past the cap
                }
                let newest = inner.notifs.front().map(|n| {
                    json!({ "phone": n.phone, "app": n.app, "title": n.title, "text": n.text, "when": n.when, "recv": n.recv })
                });
                drop(inner);
                if let Some(n) = newest {
                    (self.emit)("phonelink-notif", n);
                }
                self.publish();
                true
            }
        }
    }

    /// Spaces failed replies out (see FAIL_REPLY_GAP). Called before answering false.
    fn throttle_failure(&self) {
        let wait = {
            let mut inner = self.inner.lock().unwrap();
            let now = Instant::now();
            let wait = inner
                .last_fail_reply
                .and_then(|t| FAIL_REPLY_GAP.checked_sub(now.duration_since(t)))
                .unwrap_or(Duration::ZERO);
            inner.last_fail_reply = Some(now + wait);
            wait
        };
        if !wait.is_zero() {
            std::thread::sleep(wait);
        }
    }

    fn listen_loop(self: Arc<Self>) {
        match listener_socket() {
            Ok(sock) => {
                // switched off again before the bind finished: the wake-up connection
                // found nothing listening, so honour the stop flag here instead of
                // blocking in accept() while set_enabled(false) joins this thread
                if self.stop.load(Ordering::SeqCst) {
                    close_socket(sock);
                    return;
                }
                {
                    let mut inner = self.inner.lock().unwrap();
                    inner.listening = true;
                    inner.listen_error = None;
                }
                self.publish();
                accept_loop(&self, sock);
                close_socket(sock);
            }
            Err(e) => {
                // shown on the page, never silent: port in use, firewall, ...
                nova_core::log::error(&format!("[phonelink] cannot listen on {PORT}: {e}"));
                let mut inner = self.inner.lock().unwrap();
                inner.listening = false;
                inner.listen_error = Some(e);
                drop(inner);
                self.publish();
            }
        }
        let mut inner = self.inner.lock().unwrap();
        inner.listening = false;
    }
}

fn record_failure(inner: &mut Inner) {
    let now = Instant::now();
    inner
        .failures
        .retain(|t| now.duration_since(*t) < FAIL_WINDOW);
    inner.failures.push(now);
    if inner.failures.len() >= FAIL_LIMIT {
        inner.locked_until = Some(now + LOCKOUT);
        inner.failures.clear();
    }
}

/// Four digits from a xorshift64* seeded with the clock, the pid and a counter
/// (the same small generator verse.rs uses; no rand dependency in the app).
fn gen_code() -> String {
    use std::sync::atomic::{AtomicU64, Ordering as AOrd};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mut x = nanos
        ^ ((std::process::id() as u64) << 32)
        ^ COUNTER.fetch_add(0x9E3779B97F4A7C15, AOrd::SeqCst)
        | 1;
    for _ in 0..3 {
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
    }
    let n = (x.wrapping_mul(0x2545F4914F6CDD1D) >> 32) % 10_000;
    format!("{n:04}")
}

/// LAN IPv4 addresses to show next to the pairing code, best first: private ranges on
/// real Ethernet/Wi-Fi adapters before anything virtual or link-local.
fn rank_addresses(mut addrs: Vec<(String, u32, String)>) -> Vec<String> {
    fn score(ip: &str, if_type: u32, desc: &str) -> i32 {
        let octets: Vec<u8> = ip.split('.').filter_map(|o| o.parse().ok()).collect();
        if octets.len() != 4 || octets[0] == 127 || octets[0] == 0 {
            return -100;
        }
        let mut s = 0;
        match octets[..] {
            [192, 168, ..] => s += 40,
            [10, ..] => s += 35,
            [172, b, ..] if (16..=31).contains(&b) => s += 30,
            [169, 254, ..] => s -= 50, // link-local: no DHCP, the phone won't be here
            _ => s += 5,
        }
        match if_type {
            71 => s += 20,     // Wi-Fi
            6 => s += 15,      // Ethernet
            24 => return -100, // loopback
            _ => {}
        }
        let d = desc.to_ascii_lowercase();
        if [
            "virtual",
            "vmware",
            "hyper-v",
            "vethernet",
            "loopback",
            "tailscale",
            "wireguard",
            "vpn",
        ]
        .iter()
        .any(|k| d.contains(k))
        {
            s -= 60;
        }
        s
    }
    addrs.retain(|(ip, t, d)| score(ip, *t, d) > -100);
    addrs.sort_by_key(|(ip, t, d)| -score(ip, *t, d));
    addrs.dedup_by(|a, b| a.0 == b.0);
    addrs.into_iter().map(|(ip, _, _)| ip).take(4).collect()
}

// ---------- Winsock (blocking, own thread; no async runtime, no socket crate) ----------

#[cfg(windows)]
mod sock {
    use super::*;
    use windows::Win32::Networking::WinSock::*;

    pub type Sock = SOCKET;

    fn last_error() -> String {
        format!("Winsock error {}", unsafe { WSAGetLastError().0 })
    }

    fn ensure_wsa() {
        use std::sync::Once;
        static ONCE: Once = Once::new();
        ONCE.call_once(|| unsafe {
            let mut data = WSADATA::default();
            let _ = WSAStartup(0x0202, &mut data);
        });
    }

    fn addr_in(ip: [u8; 4], port: u16) -> SOCKADDR_IN {
        let mut a = SOCKADDR_IN::default();
        a.sin_family = AF_INET;
        a.sin_port = port.to_be();
        a.sin_addr.S_un.S_addr = u32::from_ne_bytes(ip);
        a
    }

    pub fn listener_socket() -> Result<Sock, String> {
        ensure_wsa();
        unsafe {
            let s =
                socket(AF_INET.0 as i32, SOCK_STREAM, IPPROTO_TCP.0).map_err(|_| last_error())?;
            let addr = addr_in([0, 0, 0, 0], PORT);
            if bind(
                s,
                &addr as *const SOCKADDR_IN as *const SOCKADDR,
                std::mem::size_of::<SOCKADDR_IN>() as i32,
            ) != 0
            {
                let e = last_error();
                let _ = closesocket(s);
                return Err(format!(
                    "port {PORT} could not be opened ({e}) — it may already be in use"
                ));
            }
            if listen(s, 8) != 0 {
                let e = last_error();
                let _ = closesocket(s);
                return Err(format!("port {PORT} could not listen ({e})"));
            }
            Ok(s)
        }
    }

    pub fn accept_loop(link: &Arc<PhoneLink>, listener: Sock) {
        loop {
            let conn = unsafe { accept(listener, None, None) };
            match conn {
                Ok(conn) => {
                    if link.stop.load(Ordering::SeqCst) {
                        close_socket(conn);
                        return;
                    }
                    let me = link.clone();
                    std::thread::spawn(move || serve_conn(&me, conn));
                }
                Err(_) => {
                    if link.stop.load(Ordering::SeqCst) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(200));
                }
            }
        }
    }

    fn serve_conn(link: &Arc<PhoneLink>, conn: Sock) {
        unsafe {
            for opt in [SO_RCVTIMEO, SO_SNDTIMEO] {
                let ms: u32 = 5000;
                let _ = setsockopt(conn, SOL_SOCKET, opt, Some(&ms.to_ne_bytes()));
            }
        }
        // one line, capped; a line past the cap or no newline at all is malformed
        let mut buf: Vec<u8> = Vec::new();
        let mut chunk = [0u8; 4096];
        let line = loop {
            if let Some(pos) = buf.iter().position(|b| *b == b'\n') {
                break Some(String::from_utf8_lossy(&buf[..pos]).into_owned());
            }
            if buf.len() > MAX_LINE {
                break None;
            }
            let n = unsafe { recv(conn, &mut chunk, SEND_RECV_FLAGS(0)) };
            if n <= 0 {
                // the phone closed after its line (or timed out): take what arrived
                break if buf.is_empty() {
                    None
                } else {
                    Some(String::from_utf8_lossy(&buf).into_owned())
                };
            }
            buf.extend_from_slice(&chunk[..n as usize]);
        };
        let ok = line.as_deref().is_some_and(|l| link.handle_line(l));
        if !ok {
            link.throttle_failure();
        }
        let reply: &[u8] = if ok {
            b"{\"ok\":true}\n"
        } else {
            b"{\"ok\":false}\n"
        };
        unsafe {
            let mut sent = 0;
            while sent < reply.len() {
                let n = send(conn, &reply[sent..], SEND_RECV_FLAGS(0));
                if n <= 0 {
                    break;
                }
                sent += n as usize;
            }
            let _ = shutdown(conn, SD_SEND);
        }
        close_socket(conn);
    }

    pub fn close_socket(s: Sock) {
        unsafe {
            let _ = closesocket(s);
        }
    }

    /// Unblocks accept() when the feature is switched off: a throwaway connection to
    /// ourselves, which accept_loop sees, notices the stop flag, and returns.
    pub fn wake_listener() {
        ensure_wsa();
        unsafe {
            if let Ok(s) = socket(AF_INET.0 as i32, SOCK_STREAM, IPPROTO_TCP.0) {
                let addr = addr_in([127, 0, 0, 1], PORT);
                let _ = connect(
                    s,
                    &addr as *const SOCKADDR_IN as *const SOCKADDR,
                    std::mem::size_of::<SOCKADDR_IN>() as i32,
                );
                let _ = closesocket(s);
            }
        }
    }

    pub fn lan_addresses() -> Vec<String> {
        use windows::Win32::NetworkManagement::{IpHelper::*, Ndis::IfOperStatusUp};
        ensure_wsa();
        unsafe {
            let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
            let mut size: u32 = 15 * 1024;
            let mut buf = vec![0u8; size as usize];
            let mut rc = GetAdaptersAddresses(
                AF_INET.0 as u32,
                flags,
                None,
                Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
                &mut size,
            );
            if rc == 111 {
                // ERROR_BUFFER_OVERFLOW: size now says how much is needed
                buf = vec![0u8; size as usize];
                rc = GetAdaptersAddresses(
                    AF_INET.0 as u32,
                    flags,
                    None,
                    Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
                    &mut size,
                );
            }
            if rc != 0 {
                return Vec::new();
            }
            let mut out = Vec::new();
            let mut adapter = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
            while !adapter.is_null() {
                let a = &*adapter;
                if a.OperStatus == IfOperStatusUp {
                    let desc = if a.Description.is_null() {
                        String::new()
                    } else {
                        a.Description.to_string().unwrap_or_default()
                    };
                    let mut uni = a.FirstUnicastAddress;
                    while !uni.is_null() {
                        let u = &*uni;
                        let sa = u.Address.lpSockaddr;
                        if !sa.is_null() && (*sa).sa_family == AF_INET {
                            let sin = &*(sa as *const SOCKADDR_IN);
                            let ip = sin.sin_addr.S_un.S_addr.to_ne_bytes();
                            out.push((
                                format!("{}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3]),
                                a.IfType,
                                desc.clone(),
                            ));
                        }
                        uni = u.Next;
                    }
                }
                adapter = a.Next;
            }
            rank_addresses(out)
        }
    }
}

#[cfg(windows)]
use sock::{accept_loop, close_socket, lan_addresses, listener_socket, wake_listener};

// The app only ships on Windows; these keep the pure logic testable anywhere.
#[cfg(not(windows))]
fn listener_socket() -> Result<(), String> {
    Err("Phone Link needs Windows".into())
}
#[cfg(not(windows))]
fn accept_loop(_link: &Arc<PhoneLink>, _sock: ()) {}
#[cfg(not(windows))]
fn close_socket(_sock: ()) {}
#[cfg(not(windows))]
fn wake_listener() {}
#[cfg(not(windows))]
fn lan_addresses() -> Vec<String> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link() -> Arc<PhoneLink> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static N: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "astro-phonelink-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        PhoneLink::new(dir, Arc::new(|_, _| {}))
    }

    #[test]
    fn parse_pair_and_notification() {
        match parse_line(r#"{"pair":"0123","name":"Pixel 8"}"#) {
            Some(Msg::Pair { code, name }) => {
                assert_eq!(code, "0123");
                assert_eq!(name, "Pixel 8");
            }
            _ => panic!("pair"),
        }
        match parse_line(
            r#"{"app":"WhatsApp","title":"Mina","text":"hi","when":123,"code":"0123"}"#,
        ) {
            Some(Msg::Notif {
                app, when, code, ..
            }) => {
                assert_eq!(app, "WhatsApp");
                assert_eq!(when, 123);
                assert_eq!(code, "0123");
            }
            _ => panic!("notif"),
        }
        assert!(parse_line("not json").is_none());
        assert!(parse_line(r#"{"pair":"123"}"#).is_none());
        assert!(parse_line(r#"{"pair":"abcd","name":"x"}"#).is_none());
        assert!(parse_line(r#"{"app":"a"}"#).is_none());
        assert!(parse_line("{}").is_none());
    }

    #[test]
    fn pair_then_notify_then_wrong_code() {
        let l = link();
        l.inner.lock().unwrap().enabled = true;
        // no code showing: pairing refused
        assert!(!l.handle_line(r#"{"pair":"1234","name":"Pixel"}"#));
        l.inner.lock().unwrap().pending = Some(("1234".into(), Instant::now() + CODE_TTL));
        assert!(!l.handle_line(r#"{"pair":"9999","name":"Pixel"}"#));
        assert!(l.handle_line(r#"{"pair":"1234","name":"Pixel"}"#));
        assert_eq!(l.snapshot()["state"], "connected");
        assert!(l.handle_line(r#"{"app":"A","title":"t","text":"x","when":1,"code":"1234"}"#));
        assert!(!l.handle_line(r#"{"app":"A","title":"t","text":"x","when":1,"code":"0000"}"#));
        let snap = l.snapshot();
        assert_eq!(snap["notifications"].as_array().unwrap().len(), 1);
        assert_eq!(snap["paired"]["name"], "Pixel");
    }

    #[test]
    fn cap_drops_oldest_newest_first() {
        let l = link();
        {
            let mut inner = l.inner.lock().unwrap();
            inner.enabled = true;
            inner.phones = vec![Paired {
                name: "P".into(),
                hash: code_hash("1234"),
                paired_at: 0,
                enabled: true,
                last_seen: None,
            }];
        }
        for i in 0..(CAP + 5) {
            assert!(l.handle_line(&format!(
                r#"{{"app":"A","title":"t{i}","text":"x","when":{i},"code":"1234"}}"#
            )));
        }
        let snap = l.snapshot();
        let notifs = snap["notifications"].as_array().unwrap();
        assert_eq!(notifs.len(), CAP);
        assert_eq!(notifs[0]["title"], format!("t{}", CAP + 4));
        assert_eq!(notifs[CAP - 1]["title"], "t5");
    }

    #[test]
    fn lockout_after_repeated_failures() {
        let l = link();
        {
            let mut inner = l.inner.lock().unwrap();
            inner.enabled = true;
            inner.pending = Some(("1234".into(), Instant::now() + CODE_TTL));
        }
        for _ in 0..FAIL_LIMIT {
            assert!(!l.handle_line(r#"{"pair":"9999","name":"x"}"#));
        }
        // even the right code is refused while locked out
        assert!(!l.handle_line(r#"{"pair":"1234","name":"x"}"#));
    }

    #[test]
    fn states_are_honest() {
        let l = link();
        assert_eq!(l.snapshot()["state"], "off");
        l.inner.lock().unwrap().enabled = true;
        assert_eq!(l.snapshot()["state"], "unpaired");
        {
            let mut inner = l.inner.lock().unwrap();
            inner.phones = vec![Paired {
                name: "P".into(),
                hash: code_hash("1234"),
                paired_at: 0,
                enabled: true,
                last_seen: None,
            }];
        }
        assert_eq!(l.snapshot()["state"], "never-seen");
        l.inner.lock().unwrap().phones[0].last_seen = Some(now_ms() - CONNECTED_WINDOW_MS - 1);
        assert_eq!(l.snapshot()["state"], "silent");
        l.inner.lock().unwrap().phones[0].last_seen = Some(now_ms());
        assert_eq!(l.snapshot()["state"], "connected");
    }

    #[test]
    fn addresses_ranked_private_lan_first() {
        let ranked = rank_addresses(vec![
            ("169.254.1.2".into(), 71, "Wi-Fi".into()),
            ("192.168.1.10".into(), 71, "Intel Wi-Fi".into()),
            ("10.0.0.5".into(), 6, "vEthernet (Hyper-V)".into()),
            ("127.0.0.1".into(), 24, "Loopback".into()),
            ("172.20.1.3".into(), 6, "Realtek Ethernet".into()),
        ]);
        assert_eq!(ranked[0], "192.168.1.10");
        assert!(!ranked.contains(&"127.0.0.1".to_string()));
        assert!(
            ranked.iter().position(|a| a == "172.20.1.3")
                < ranked.iter().position(|a| a == "10.0.0.5")
        );
    }

    #[test]
    fn several_phones_each_named_and_silenceable() {
        crate::notify_gate::set_do_not_disturb(false);
        crate::notify_gate::set_gaming_silence(false);
        let l = link();
        l.inner.lock().unwrap().enabled = true;
        for (code, name) in [("1111", "Pixel"), ("2222", "Galaxy")] {
            l.inner.lock().unwrap().pending = Some((code.into(), Instant::now() + CODE_TTL));
            assert!(l.handle_line(&format!(r#"{{"pair":"{code}","name":"{name}"}}"#)));
        }
        assert_eq!(l.snapshot()["phones"].as_array().unwrap().len(), 2);
        assert!(l.handle_line(r#"{"app":"A","title":"t1","text":"x","when":1,"code":"1111"}"#));
        assert!(l.handle_line(r#"{"app":"A","title":"t2","text":"x","when":2,"code":"2222"}"#));
        let snap = l.snapshot();
        assert_eq!(snap["notifications"][0]["phone"], "Galaxy");
        assert_eq!(snap["notifications"][1]["phone"], "Pixel");
        // silence one phone: its notification is dropped, the other still lands
        l.set_phone_enabled("Pixel", false);
        assert!(l.handle_line(r#"{"app":"A","title":"t3","text":"x","when":3,"code":"1111"}"#));
        assert!(l.handle_line(r#"{"app":"A","title":"t4","text":"x","when":4,"code":"2222"}"#));
        let snap = l.snapshot();
        assert_eq!(snap["notifications"].as_array().unwrap().len(), 3);
        assert_eq!(snap["notifications"][0]["title"], "t4");
        // duplicate inside the window shown once
        assert!(l.handle_line(r#"{"app":"A","title":"t4","text":"x","when":5,"code":"2222"}"#));
        assert_eq!(l.snapshot()["notifications"].as_array().unwrap().len(), 3);
        // unpair one, the other stays
        l.unpair(Some("Pixel"));
        assert_eq!(l.snapshot()["phones"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn code_is_four_digits() {
        for _ in 0..50 {
            assert!(valid_code(&gen_code()));
        }
    }
}
