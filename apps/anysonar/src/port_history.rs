//! Persistent port history: global log, disk persistence and JSON export.
//! The model lives in port_log.rs. Findings are remembered the moment they
//! are made: an open port marks the log "urgent" and the UI timer writes it
//! to disk within a frame or two, so even a port that was open for a few
//! seconds survives a crash or an aborted scan.
use crate::port_log::{self, Event, PortLog, PortSet, State};
use crate::util::Lock;
use anyos_std::{format, json::Value, String, Vec};
use core::sync::atomic::{AtomicBool, Ordering};

type Log = port_log::Log<crate::address::PortAddress>;
type HostLog = port_log::HostLog<crate::address::PortAddress>;

static LOG: Lock<Log> = Lock::new(Log::new());
static PATH: Lock<String> = Lock::new(String::new());
static ERROR: Lock<String> = Lock::new(String::new());
static IO: Lock<()> = Lock::new(());
static DIRTY: AtomicBool = AtomicBool::new(false);
static URGENT: AtomicBool = AtomicBool::new(false);
/// Loaded file was unreadable: never overwrite the original.
static LOCKED: AtomicBool = AtomicBool::new(false);
const MAX_BYTES: usize = 4 * 1024 * 1024;

pub fn now() -> String {
    let mut t = [0u8; 8];
    if anyos_std::timezone::local_time(&mut t) == u32::MAX {
        return String::from("Datum unbekannt");
    }
    port_log::stamp(&t)
}

pub fn init() {
    let Some(dir) = crate::store::dir() else {
        *ERROR.lock() = String::from("Kein Benutzerordner: Port-Historie wird nicht gespeichert");
        return;
    };
    let path = format!("{}/ports.json", dir);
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
            Some(v) if bytes.len() <= MAX_BYTES && matches!(v["version"].as_i64(), Some(1 | 2 | 3)) => {
                *LOG.lock() = from_json(&v);
            }
            _ => {
                LOCKED.store(true, Ordering::Release);
                *ERROR.lock() = String::from("Port-Historie unlesbar; Original bleibt erhalten");
            }
        }
    }
    *PATH.lock() = path;
}

pub fn error() -> String {
    ERROR.lock().clone()
}
pub fn dirty() -> bool {
    DIRTY.load(Ordering::Acquire)
}
/// A new finding is waiting to be written.
pub fn urgent() -> bool {
    URGENT.load(Ordering::Acquire)
}

pub fn begin_scan(ip: impl Into<core::net::IpAddr>) {
    let ip = address_key(ip.into());
    LOG.lock().begin_scan(ip, &now());
    DIRTY.store(true, Ordering::Release);
}

/// Record one probe. Open ports are flagged for immediate saving.
pub fn record(ip: impl Into<core::net::IpAddr>, port: u16, udp: bool, state: State, service: &str, banner: &str) {
    let ip = address_key(ip.into());
    crate::security::port(ip,port,udp,state,service);
    let stamp = now();
    let important = LOG.lock().record(ip, port, udp, state, &stamp, service, banner);
    DIRTY.store(true, Ordering::Release);
    if important || state == State::Open {
        URGENT.store(true, Ordering::Release);
    }
}

pub fn set_info(ip: impl Into<core::net::IpAddr>, port: u16, udp: bool, service: &str, banner: &str) {
    let ip = address_key(ip.into());
    LOG.lock().set_info(ip, port, udp, service, banner);
    crate::security::port(ip,port,udp,State::Open,service);
    DIRTY.store(true, Ordering::Release);
}

pub fn checked(ip: impl Into<core::net::IpAddr>, port: u16, udp: bool) -> bool {
    let ip = address_key(ip.into());
    LOG.lock().checked(ip, port, udp)
}

/// Ports not probed yet on this host.
pub fn unchecked(ip: impl Into<core::net::IpAddr>, ports: &[u16], udp: bool) -> Vec<u16> {
    let ip = address_key(ip.into());
    LOG.lock().unchecked(ip, ports, udp)
}

/// Log of one host only (cheap alternative to `snapshot` for per-frame use).
pub fn host(ip: impl Into<core::net::IpAddr>) -> Option<HostLog> {
    let ip = address_key(ip.into());
    LOG.lock().host(ip).cloned()
}

pub fn snapshot() -> Log {
    LOG.lock().clone()
}

pub fn clear() {
    LOG.lock().clear();
    DIRTY.store(true, Ordering::Release);
    URGENT.store(true, Ordering::Release);
}

// ── JSON ────────────────────────────────────────────────────────────────────

fn num(n: u32) -> Value {
    (n as i64).into()
}

fn port_json(p: &PortLog) -> Value {
    let mut o = Value::new_object();
    o.set("port", num(p.port as u32));
    o.set("proto", (if p.udp { "udp" } else { "tcp" }).into());
    o.set("state", p.last_state.name().into());
    o.set("first_open", p.first_open.clone().into());
    o.set("last_open", p.last_open.clone().into());
    o.set("open_count", num(p.open_count));
    o.set("last_checked", p.last_checked.clone().into());
    o.set("service", p.service.clone().into());
    o.set("banner", p.banner.clone().into());
    let mut ev = Value::new_array();
    for e in &p.events {
        let mut eo = Value::new_object();
        eo.set("at", e.at.clone().into());
        eo.set("state", e.state.name().into());
        ev.push(eo);
    }
    o.set("events", ev);
    o
}

pub fn to_json(log: &Log) -> Value {
    let mut hosts = Value::new_array();
    for h in &log.hosts {
        let mut o = Value::new_object();
        o.set("ip", util_key(h.ip).into());
        o.set("first_scan", h.first_scan.clone().into());
        o.set("last_scan", h.last_scan.clone().into());
        o.set("scans", num(h.scans));
        o.set("tcp_checked", h.tcp_checked.to_text().into());
        o.set("udp_checked", h.udp_checked.to_text().into());
        let mut ports = Value::new_array();
        for p in &h.ports {
            ports.push(port_json(p));
        }
        o.set("ports", ports);
        hosts.push(o);
    }
    let mut root = Value::new_object();
    root.set("version", 3i64.into());
    root.set("hosts", hosts);
    root
}

fn text(v: &Value) -> String {
    v.as_str().map(|s| s.chars().take(300).collect()).unwrap_or_default()
}

pub fn from_json(v: &Value) -> Log {
    let mut log = Log::new();
    if !matches!(v["version"].as_i64(), Some(1 | 2 | 3)) { return log; }
    let Some(hosts) = v["hosts"].as_array() else { return log };
    for h in hosts.iter().take(port_log::MAX_HOSTS) {
        let Some(ip) = h["ip"].as_str().and_then(|s| crate::address::Target::parse(s).ok()).and_then(|t| {
            let zone=match t.zone{Some(z)=>Some(crate::address::InterfaceName::new(&z)?),None=>None};Some(crate::address::PortAddress{ip:t.ip,zone})
        }) else { continue };
        let mut host = HostLog {
            ip,
            first_scan: text(&h["first_scan"]),
            last_scan: text(&h["last_scan"]),
            scans: h["scans"].as_u64().unwrap_or(0) as u32,
            tcp_checked: PortSet::from_text(h["tcp_checked"].as_str().unwrap_or("")),
            udp_checked: PortSet::from_text(h["udp_checked"].as_str().unwrap_or("")),
            ports: Vec::new(),
        };
        if let Some(ports) = h["ports"].as_array() {
            for p in ports.iter().take(131072) {
                let Some(port) = p["port"].as_u64().filter(|&n| (1..=65535).contains(&n)) else { continue };
                let events = p["events"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .take(port_log::MAX_EVENTS)
                            .filter_map(|e| {
                                Some(Event { at: text(&e["at"]), state: State::from_name(e["state"].as_str()?)? })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                host.ports.push(PortLog {
                    port: port as u16,
                    udp: p["proto"].as_str() == Some("udp"),
                    first_open: text(&p["first_open"]),
                    last_open: text(&p["last_open"]),
                    open_count: p["open_count"].as_u64().unwrap_or(1) as u32,
                    last_state: p["state"].as_str().and_then(State::from_name).unwrap_or(State::Open),
                    last_checked: text(&p["last_checked"]),
                    service: text(&p["service"]),
                    banner: text(&p["banner"]),
                    events,
                });
            }
        }
        let mut one = Log::new();
        one.hosts.push(host);
        log.merge(&one);
    }
    log
}

/// Everything anySonar has stored: port history plus devices/settings.
pub fn export_all() -> String {
    let mut root = Value::new_object();
    root.set("format", "anysonar-export".into());
    root.set("version", 1i64.into());
    root.set("exported", now().into());
    root.set("port_history", to_json(&snapshot()));
    root.set("state", crate::store::snapshot());
    root.to_json_string_pretty()
}

/// Import a file written by `export_all` and merge it into the local data.
/// Nothing is deleted or overwritten; settings stay as they are. The summary
/// is shown to the user.
pub fn import_all(bytes: &[u8]) -> Result<String, String> {
    if bytes.len() > 2 * MAX_BYTES {
        return Err(String::from("Datei zu groß für einen anySonar-Export"));
    }
    if LOCKED.load(Ordering::Acquire) {
        return Err(String::from("Lokale Port-Historie ist unlesbar – Import würde sie nicht sichern können"));
    }
    let v = core::str::from_utf8(bytes)
        .ok()
        .and_then(|s| Value::parse(s).ok())
        .ok_or_else(|| String::from("Keine gültige JSON-Datei"))?;
    if v["format"].as_str() != Some("anysonar-export") {
        return Err(String::from("Das ist kein anySonar-Export"));
    }
    if v["version"].as_i64() != Some(1) {
        return Err(String::from("Export stammt von einer neueren Version"));
    }
    if !matches!(v["port_history"]["version"].as_i64(), Some(1 | 2 | 3)) {
        return Err(String::from("Nicht unterstützte Port-Historie-Version"));
    }
    let incoming = from_json(&v["port_history"]);
    let hosts = incoming.hosts.len();
    let ports = incoming.open_ever();
    let skipped_hosts = LOG.lock().merge(&incoming);
    DIRTY.store(true, Ordering::Release);
    URGENT.store(true, Ordering::Release);
    let (nets, devs, skipped_nets, targets, acts) = crate::store::merge_state(&v["state"]);
    let mut msg = format!(
        "Importiert: {} Hosts ({} offene Ports), {} Netze ({} neue Geräte), {} Ziele, {} Verlaufseinträge",
        hosts - skipped_hosts.min(hosts),
        ports,
        nets,
        devs,
        targets,
        acts
    );
    if skipped_hosts + skipped_nets > 0 {
        msg.push_str(&format!(" · {} wegen Speicherlimit übersprungen", skipped_hosts + skipped_nets));
    }
    Ok(msg)
}

// ── Disk ────────────────────────────────────────────────────────────────────

pub fn flush() {
    let _io = IO.lock();
    if !DIRTY.load(Ordering::Acquire) || LOCKED.load(Ordering::Acquire) {
        return;
    }
    let path = PATH.lock().clone();
    if path.is_empty() {
        return;
    }
    // Clear the flags first: findings made while writing set them again.
    DIRTY.store(false, Ordering::Release);
    URGENT.store(false, Ordering::Release);
    let json = to_json(&snapshot()).to_json_string();
    if json.len() > MAX_BYTES {
        *ERROR.lock() = String::from("Speicherlimit der Port-Historie erreicht");
        return;
    }
    let tmp = format!("{}.tmp", path);
    if anyos_std::fs::write_bytes(&tmp, json.as_bytes()).is_ok() {
        anyos_std::fs::chmod(&tmp, 0o600);
        if anyos_std::fs::rename(&tmp, &path) == 0 {
            ERROR.lock().clear();
            return;
        }
    }
    DIRTY.store(true, Ordering::Release);
    *ERROR.lock() = String::from("Port-Historie konnte nicht gespeichert werden");
}


pub fn address_key(ip:core::net::IpAddr)->crate::address::PortAddress{
    let zone=if matches!(ip,core::net::IpAddr::V6(ip)if ip.is_unicast_link_local()){crate::address::InterfaceName::new(&crate::util::active_link())}else{None};
    crate::address::PortAddress{ip,zone}
}
fn util_key(key:crate::address::PortAddress)->String{key.display()}
pub fn host_key(key:crate::address::PortAddress)->Option<HostLog>{LOG.lock().host(key).cloned()}
