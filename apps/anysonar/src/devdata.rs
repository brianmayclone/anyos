//! Per-device telemetry that outlives a session: the TCP observations behind
//! the OS guess, the fetched web pages, and a latency/availability time
//! series. Stored in its own bounded file (`devices.json`, mode 0600, atomic
//! rename) so `state.json` keeps its small size limit. Keyed by MAC address.

use crate::devid::Page;
use crate::osfp::Syn;
use crate::scan::{self, Device, Phase};
use crate::util::{self, Lock};
use anyos_std::{format, json::Value, String, Vec};
use core::sync::atomic::{AtomicBool, Ordering};

/// Minutes between two samples of one device.
pub const SAMPLE_MIN: u32 = 10;
/// Samples kept per device (7 days at 10 minutes).
pub const MAX_SAMPLES: usize = 1008;
const MAX_DEVS: usize = 512;
const MAX_BYTES: usize = 6 * 1024 * 1024;
const MAX_EVIDENCE: usize = 12;
const MAX_PAGES: usize = 8;
const BODY_KEEP: usize = 600;

/// Sample codes: 0 = offline, 1 = online without latency, n >= 2 = (rtt in 100 µs) + 2.
pub const S_OFF: u32 = 0;
pub const S_ON: u32 = 1;

pub fn code_rtt_us(code: u32) -> Option<u32> {
    if code >= 2 { Some((code - 2) * 100) } else { None }
}

#[derive(Clone)]
pub struct Rec {
    pub key: String,
    pub ip: core::net::IpAddr,
    /// Minute (see `now_min`) of the last update.
    pub last: u32,
    pub evidence: Vec<Syn>,
    pub pages: Vec<Page>,
    /// (minute, code), oldest first.
    pub samples: Vec<(u32, u32)>,
}

impl Default for Rec {
    fn default() -> Self { Self { key: String::new(), ip: crate::address::UNRESOLVED, last: 0, evidence: Vec::new(), pages: Vec::new(), samples: Vec::new() } }
}

static DB: Lock<Vec<Rec>> = Lock::new(Vec::new());
static PATH: Lock<String> = Lock::new(String::new());
static IO: Lock<()> = Lock::new(());
static DIRTY: AtomicBool = AtomicBool::new(false);
static LOCKED: AtomicBool = AtomicBool::new(false);
static ERROR: Lock<String> = Lock::new(String::new());

pub fn dirty() -> bool {
    DIRTY.load(Ordering::Acquire)
}
pub fn error() -> String {
    ERROR.lock().clone()
}

/// Minutes since 1970 from the RTC, 0 if unavailable.
pub fn now_min() -> u32 {
    let mut t = [0u8; 8];
    if anyos_std::sys::time(&mut t) == u32::MAX {
        return 0;
    }
    let y = u16::from_le_bytes([t[0], t[1]]) as i64;
    let (m, d) = (t[2] as i64, t[3] as i64);
    if y < 2000 || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return 0;
    }
    // Days from civil (Howard Hinnant).
    let yy = if m <= 2 { y - 1 } else { y };
    let era = yy.div_euclid(400);
    let yoe = yy - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    ((days * 1440 + t[4] as i64 * 60 + t[5] as i64).max(0)) as u32
}

/// Local hour of the day of a minute index, for chart labels.
pub fn hour_of(min: u32) -> u32 {
    anyos_std::timezone::local(min as i64 * 60).hour as u32
}
pub fn label(min: u32) -> String {
    format!("{:02}:{:02}", (min / 60) % 24, min % 60)
}
/// "Mo", "Di", … of a minute index (1970-01-01 was a Thursday).
pub fn weekday(min: u32) -> &'static str {
    ["Do", "Fr", "Sa", "So", "Mo", "Di", "Mi"][((min / 1440) % 7) as usize]
}

// ── JSON ────────────────────────────────────────────────────────────────────

fn hex(b: &[u8]) -> String {
    let mut s = String::new();
    for x in b.iter().take(64) {
        s.push_str(&format!("{:02x}", x));
    }
    s
}
fn unhex(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i + 1 < b.len() && out.len() < 64 {
        match u8::from_str_radix(&s[i..i + 2], 16) {
            Ok(v) => out.push(v),
            Err(_) => break,
        }
        i += 2;
    }
    out
}

fn syn_json(s: &Syn) -> Value {
    let mut v = Value::new_object();
    v.set("t", (s.ttl as i64).into());
    v.set("d", s.df.into());
    v.set("i", (s.ip_id as i64).into());
    v.set("w", (s.window as i64).into());
    v.set("f", (s.flags as i64).into());
    v.set("o", hex(&s.opts).into());
    v.set("l", (s.opt_len as i64).into());
    v.set("r", s.rich.into());
    v
}
fn syn_from(v: &Value) -> Option<Syn> {
    Some(Syn {
        ttl: v["t"].as_u64()?.min(255) as u8,
        df: v["d"].as_bool().unwrap_or(false),
        ip_id: v["i"].as_u64().unwrap_or(0).min(65535) as u16,
        window: v["w"].as_u64()?.min(65535) as u16,
        flags: v["f"].as_u64().unwrap_or(0).min(255) as u8,
        opts: unhex(v["o"].as_str().unwrap_or("")),
        opt_len: v["l"].as_u64().unwrap_or(0).min(64) as usize,
        rich: v["r"].as_bool().unwrap_or(false),
    })
}

fn clean(v: &Value, key: &str, max: usize) -> String {
    v[key].as_str().unwrap_or("").chars().filter(|c| !c.is_control()).take(max).collect()
}

fn page_json(p: &Page) -> Value {
    let mut v = Value::new_object();
    v.set("p", (p.port as i64).into());
    v.set("s", p.https.into());
    v.set("c", (p.status as i64).into());
    v.set("v", p.server.as_str().into());
    v.set("l", p.location.as_str().into());
    v.set("t", p.title.as_str().into());
    let body: String = p.body.chars().take(BODY_KEEP).collect();
    v.set("b", body.into());
    v.set("x", p.cert.as_str().into());
    v
}
fn page_from(v: &Value) -> Option<Page> {
    Some(Page {
        port: v["p"].as_u64().filter(|p| *p > 0 && *p <= 65535)? as u16,
        https: v["s"].as_bool().unwrap_or(false),
        status: v["c"].as_u64().unwrap_or(0).min(999) as u16,
        server: clean(v, "v", 160),
        location: clean(v, "l", 160),
        title: clean(v, "t", 160),
        body: clean(v, "b", BODY_KEEP),
        cert: clean(v, "x", 400),
    })
}

fn to_json(db: &[Rec]) -> Value {
    let mut root = Value::new_object();
    root.set("version", 1i64.into());
    let mut devs = Value::new_array();
    for r in db {
        let mut o = Value::new_object();
        o.set("key", r.key.as_str().into());
        o.set("ip", util::ip_str(&r.ip).into());
        o.set("last", (r.last as i64).into());
        let mut ev = Value::new_array();
        for s in &r.evidence {
            ev.push(syn_json(s));
        }
        o.set("ev", ev);
        let mut pg = Value::new_array();
        for p in &r.pages {
            pg.push(page_json(p));
        }
        o.set("pages", pg);
        let mut s = Value::new_array();
        for (t, c) in &r.samples {
            s.push((*t as i64).into());
            s.push((*c as i64).into());
        }
        o.set("s", s);
        devs.push(o);
    }
    root.set("devices", devs);
    root
}

fn from_json(v: &Value) -> Vec<Rec> {
    let mut out = Vec::new();
    for o in v["devices"].as_array().into_iter().flatten().take(MAX_DEVS) {
        let key = clean(o, "key", 17);
        if key.len() != 17 {
            continue;
        }
        let mut r = Rec { key, ip: crate::address::Target::parse(o["ip"].as_str().unwrap_or("")).map(|t|t.ip).unwrap_or(crate::address::UNRESOLVED), last: o["last"].as_u64().unwrap_or(0) as u32, ..Default::default() };
        r.evidence = o["ev"].as_array().into_iter().flatten().take(MAX_EVIDENCE).filter_map(syn_from).collect();
        r.pages = o["pages"].as_array().into_iter().flatten().take(MAX_PAGES).filter_map(page_from).collect();
        if let Some(a) = o["s"].as_array() {
            let mut prev = 0u32;
            for pair in a.chunks(2).take(MAX_SAMPLES) {
                if let (Some(t), Some(c)) = (pair[0].as_u64(), pair.get(1).and_then(|c| c.as_u64())) {
                    let t = t as u32;
                    if t >= prev {
                        r.samples.push((t, c.min(u32::MAX as u64) as u32));
                        prev = t;
                    }
                }
            }
        }
        out.push(r);
    }
    out
}

// ── Disk ────────────────────────────────────────────────────────────────────

pub fn init() {
    let Some(dir) = crate::store::dir() else {
        *ERROR.lock() = String::from("Kein Benutzerordner: Gerätedaten werden nicht gespeichert");
        return;
    };
    let path = format!("{}/devices.json", dir);
    let fd = anyos_std::fs::open(&path, 0);
    if fd != u32::MAX {
        let mut bytes = Vec::new();
        let mut chunk = [0u8; 4096];
        while bytes.len() <= MAX_BYTES {
            let n = anyos_std::fs::read(fd, &mut chunk);
            if n == 0 || n == u32::MAX {
                break;
            }
            bytes.extend_from_slice(&chunk[..(n as usize).min(chunk.len())]);
        }
        anyos_std::fs::close(fd);
        let parsed = core::str::from_utf8(&bytes).ok().and_then(|s| Value::parse(s).ok());
        match parsed {
            Some(v) if bytes.len() <= MAX_BYTES && v["version"].as_i64() == Some(1) => *DB.lock() = from_json(&v),
            _ => {
                LOCKED.store(true, Ordering::Release);
                *ERROR.lock() = String::from("Gerätedaten unlesbar; Original bleibt erhalten");
            }
        }
    }
    *PATH.lock() = path;
}

pub fn flush() {
    let _io = IO.lock();
    if !DIRTY.load(Ordering::Acquire) || LOCKED.load(Ordering::Acquire) {
        return;
    }
    let path = PATH.lock().clone();
    if path.is_empty() {
        return;
    }
    DIRTY.store(false, Ordering::Release);
    let mut dropped = 0usize;
    let json = {
        let mut json = to_json(&DB.lock()).to_json_string();
        // Over the size limit: drop the devices not seen for the longest time
        // (a tenth of them per round) instead of no longer saving anything.
        while json.len() > MAX_BYTES {
            let mut db = DB.lock();
            if db.is_empty() {
                break;
            }
            db.sort_by_key(|r| core::cmp::Reverse(r.last));
            let keep = db.len() - (db.len() / 10).max(1);
            dropped += db.len() - keep;
            db.truncate(keep);
            json = to_json(&db).to_json_string();
        }
        json
    };
    if json.len() > MAX_BYTES {
        *ERROR.lock() = String::from("Speicherlimit der Gerätedaten erreicht");
        return;
    }
    let tmp = format!("{}.tmp", path);
    if anyos_std::fs::write_bytes(&tmp, json.as_bytes()).is_ok() {
        anyos_std::fs::chmod(&tmp, 0o600);
        if anyos_std::fs::rename(&tmp, &path) == 0 {
            *ERROR.lock() = if dropped > 0 {
                format!("Speicherlimit: {} älteste Geräte aus dem Verlauf entfernt", dropped)
            } else {
                String::new()
            };
            return;
        }
    }
    *ERROR.lock() = String::from("Gerätedaten konnten nicht gespeichert werden");
    DIRTY.store(true, Ordering::Release);
}

// ── Collecting ──────────────────────────────────────────────────────────────

fn same_syn(a: &[Syn], b: &[Syn]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.ttl == y.ttl && x.window == y.window && x.flags == y.flags && x.ip_id == y.ip_id && x.opts == y.opts && x.df == y.df)
}

fn code_of(d: &Device) -> u32 {
    if !d.online {
        S_OFF
    } else if d.is_self {
        2
    } else if d.rtt_us == u32::MAX {
        S_ON
    } else {
        (d.rtt_us / 100).min(u32::MAX / 2 - 2) + 2
    }
}

/// Take a sample of every known device (at most one per `SAMPLE_MIN`) and
/// keep the observations and web pages. Cheap; call about every 30 s.
pub fn sample() {
    let now = now_min();
    if now == 0 {
        return;
    }
    let (devs, live) = {
        let st = scan::ST.lock();
        (st.devices.clone(), st.phase == Phase::Live)
    };
    let mut db = DB.lock();
    let mut changed = false;
    for d in devs.iter().filter(|d| d.mac != [0; 6] && d.mac != [255; 6]) {
        let key = d.device_id.clone();
        let i = match db.iter().position(|r| r.key == key) {
            Some(i) => i,
            None => {
                if db.len() >= MAX_DEVS {
                    // Drop the device not seen for the longest time.
                    if let Some(old) = db.iter().enumerate().min_by_key(|(_, r)| r.last).map(|(i, _)| i) {
                        db.remove(old);
                    }
                }
                db.push(Rec { key, ip: d.ip, last: now, ..Default::default() });
                changed = true;
                db.len() - 1
            }
        };
        let r = &mut db[i];
        if r.ip != d.ip {
            r.ip = d.ip;
            changed = true;
        }
        if !d.evidence.is_empty() && !same_syn(&r.evidence, &d.evidence) {
            r.evidence = d.evidence.iter().take(MAX_EVIDENCE).cloned().collect();
            changed = true;
        }
        if !d.pages.is_empty() && format!("{:?}", r.pages) != format!("{:?}", d.pages) {
            r.pages = d.pages.iter().take(MAX_PAGES).cloned().collect();
            changed = true;
        }
        // Offline samples only count while the scan state is trustworthy.
        let due = r.samples.last().map(|s| now.saturating_sub(s.0) >= SAMPLE_MIN).unwrap_or(true);
        if live && due {
            r.samples.push((now, code_of(d)));
            let extra = r.samples.len().saturating_sub(MAX_SAMPLES);
            if extra > 0 {
                r.samples.drain(..extra);
            }
            r.last = now;
            changed = true;
        }
    }
    if changed {
        DIRTY.store(true, Ordering::Release);
    }
}

/// Data of one device, if any was recorded.
pub fn get(d:&Device)->Option<Rec>{
    let legacy=util::mac_str(&d.mac);
    let mut db=DB.lock();
    if let Some(row)=db.iter_mut().find(|r|r.key==d.device_id){return Some(row.clone());}
    // Consume a legacy row once, so later contacts cannot inherit another link's telemetry.
    if let Some(row)=db.iter_mut().find(|r|r.key==legacy){row.key=d.device_id.clone();DIRTY.store(true,Ordering::Release);return Some(row.clone());}
    None
}

/// Fill in observations and pages of a device restored from `state.json`.
pub fn restore(d: &mut Device) {
    if d.mac == [0; 6] {
        return;
    }
    if let Some(r) = get(d) {
        if d.evidence.is_empty() {
            d.evidence = r.evidence;
        }
        if d.pages.is_empty() {
            d.pages = r.pages;
        }
    }
}

/// Remove the recorded data of every device.
pub fn clear() {
    DB.lock().clear();
    DIRTY.store(true, Ordering::Release);
}
