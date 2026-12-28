//! Per-user, bounded JSON state. Workers publish snapshots; a separate worker
//! writes a temporary file and renames it, so disk I/O stays off the frame path.
use crate::{
    scan::Device,
    util::{self, Lock, NetCfg},
};
use anyos_std::{format, json::Value, String, Vec};

struct Store {
    doc: Option<Value>,
    path: String,
    dirty: bool,
    revision: u64,
    pub error: String,
}
static ST: Lock<Store> = Lock::new(Store {
    doc: None,
    path: String::new(),
    dirty: false,
    revision: 0,
    error: String::new(),
});
static IO: Lock<()> = Lock::new(());
const MAX_BYTES: usize = 1024 * 1024;

pub fn init() {
    let mut buf = [0u8; 512];
    let n = anyos_std::process::gethomedir(anyos_std::process::getuid(), &mut buf) as usize;
    let mut st = ST.lock();
    st.path.clear();
    st.error.clear();
    st.dirty = false;
    st.revision = st.revision.wrapping_add(1);
    let mut doc = Value::new_object();
    if n > 0 && n < buf.len() {
        if let Ok(home) = core::str::from_utf8(&buf[..n]) {
            let config = format!("{}/.config", home.trim_end_matches('/'));
            let dir = format!("{}/anysonar", config);
            anyos_std::fs::mkdir(&config);
            anyos_std::fs::mkdir(&dir);
            anyos_std::fs::chmod_unix(&dir, 0o700);
            st.path = format!("{}/state.json", dir);
            let fd = anyos_std::fs::open(&st.path, 0);
            if fd != u32::MAX {
                // Read at most MAX_BYTES + 1, never trust the file's reported size.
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
                    Some(mut v)
                        if bytes.len() <= MAX_BYTES && matches!(v["version"].as_i64(), Some(1 | 2)) && v.as_object().is_some() =>
                    {
                        if v["version"].as_i64() == Some(1) {
                            let backup = format!("{}.v1.bak", st.path);
                            let old = anyos_std::fs::open(&backup, 0);
                            let backed_up = if old != u32::MAX {
                                let mut saved=Vec::new();let mut chunk=[0;4096];
                                while saved.len()<=MAX_BYTES{let n=anyos_std::fs::read(old,&mut chunk);if n==0||n==u32::MAX{break;}saved.extend_from_slice(&chunk[..(n as usize).min(chunk.len())]);}
                                anyos_std::fs::close(old);saved==bytes
                            }else{anyos_std::fs::write_bytes(&backup,&bytes).is_ok() && anyos_std::fs::chmod_unix(&backup, 0o600)==0};
                            if backed_up { migrate_v1(&mut v); st.dirty = true; }
                            else { st.error = String::from("Migration not secured; the original is kept"); }
                        }
                        doc = v
                    }
                    _ => st.error = String::from("Saved data unreadable; the original is kept"),
                }
            }
        }
    }
    if st.path.is_empty() {
        st.error = String::from("No user folder: data is not saved");
    }
    if st.error.is_empty() { doc.set("version", 2i64.into()); }
    st.doc = Some(doc);
}

/// Add identity/address fields while retaining all legacy fields and history.
pub fn migrate_v1(doc: &mut Value) {
    if doc["version"].as_i64() != Some(1) { return; }
    let mut nets = doc["networks"].clone();
    let keys: Vec<String> = nets.as_object().map(|o| o.keys().map(String::from).collect()).unwrap_or_default();
    for key in keys {
        let mut net = nets[key.as_str()].clone();
        let mut rows = net["devices"].as_array().cloned().unwrap_or_default();
        for row in &mut rows {
            if let Some(d) = Device::from_saved(row) {
                let saved = d.saved();
                row.set("device_id", format!("{}@{}", d.device_id, key).into());
                row.set("addresses", saved["addresses"].clone());
                row.set("link", saved["link"].clone());
            }
        }
        net.set("devices", Value::Array(rows)); nets.set(&key, net);
    }
    doc.set("networks", nets); doc.set("version", 2i64.into());
}

/// Per-user config directory (created, mode 0700), or None without a home.
pub fn dir() -> Option<String> {
    let mut buf = [0u8; 512];
    let n = anyos_std::process::gethomedir(anyos_std::process::getuid(), &mut buf) as usize;
    if n == 0 || n >= buf.len() {
        return None;
    }
    let home = core::str::from_utf8(&buf[..n]).ok()?;
    let config = format!("{}/.config", home.trim_end_matches('/'));
    let dir = format!("{}/anysonar", config);
    anyos_std::fs::mkdir(&config);
    anyos_std::fs::mkdir(&dir);
    anyos_std::fs::chmod_unix(&dir, 0o700);
    Some(dir)
}

/// Copy of everything saved in state.json (for the JSON export).
pub fn snapshot() -> Value {
    ST.lock().doc.clone().unwrap_or(Value::Null)
}

pub fn settings() -> Value {
    ST.lock()
        .doc
        .as_ref()
        .map(|d| d["settings"].clone())
        .unwrap_or(Value::Null)
}
pub fn set_settings(v: Value) {
    let mut st = ST.lock();
    if let Some(doc) = st.doc.as_mut() {
        doc.set("settings", v);
        st.dirty = true;
        st.revision = st.revision.wrapping_add(1);
    }
}
pub fn error() -> String {
    ST.lock().error.clone()
}
pub fn dirty() -> bool {
    ST.lock().dirty
}

// ── Target book: favorites of the whole app + history per input field ──────
pub const BOOK_KINDS: [&str; 10] =
    ["ports", "multi", "ping", "trace", "dns", "dns_server", "subnet", "cert", "speed", "drives"];
/// Room for everything the former lists (12 for each of 6 fields) could hold.
pub const MAX_FAV: usize = 72;
pub const MAX_HIST: usize = 8;
const MAX_ENTRY: usize = 200;

/// Trimmed entry or None when empty, too long or containing control characters.
pub fn clean_target(s: &str) -> Option<String> {
    let s = s.trim();
    if s.is_empty() || s.len() > MAX_ENTRY || s.chars().any(|c| c.is_control()) {
        return None;
    }
    Some(String::from(s))
}
fn read_list(v: &Value, cap: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for e in v.as_array().into_iter().flatten().take(cap * 2) {
        if let Some(t) = e.as_str().and_then(clean_target) {
            if !out.contains(&t) && out.len() < cap {
                out.push(t);
            }
        }
    }
    out
}
fn list_value(l: &[String]) -> Value {
    let mut a = Value::new_array();
    for t in l {
        a.push(t.as_str().into());
    }
    a
}
/// Favorites of a `targets` section. Earlier versions kept a list per field
/// (`targets.<field>.fav`); those entries follow the shared ones.
fn read_favorites(targets: &Value) -> Vec<String> {
    let mut out = read_list(&targets["favorites"], MAX_FAV);
    for kind in BOOK_KINDS {
        for t in read_list(&targets[kind]["fav"], MAX_FAV) {
            if !out.contains(&t) && out.len() < MAX_FAV {
                out.push(t);
            }
        }
    }
    out
}
fn targets_of(doc: &Value) -> Value {
    if doc["targets"].as_object().is_some() { doc["targets"].clone() } else { Value::new_object() }
}
fn write_favorites(targets: &mut Value, fav: &[String]) {
    targets.set("favorites", list_value(fav));
    for kind in BOOK_KINDS {
        if targets[kind]["fav"].as_array().is_some() {
            let hist = read_list(&targets[kind]["hist"], MAX_HIST);
            write_history(targets, kind, &hist);
            if let Some(o) = targets.as_object_mut().and_then(|o| o.get_mut(kind)).and_then(Value::as_object_mut) {
                o.remove("fav");
            }
        }
    }
}
fn write_history(targets: &mut Value, kind: &str, hist: &[String]) {
    let mut b = if targets[kind].as_object().is_some() { targets[kind].clone() } else { Value::new_object() };
    b.set("hist", list_value(hist));
    targets.set(kind, b);
}
fn edit_targets(edit: impl FnOnce(&mut Value)) {
    let mut st = ST.lock();
    if let Some(doc) = st.doc.as_mut() {
        let mut all = targets_of(doc);
        edit(&mut all);
        doc.set("targets", all);
        st.dirty = true;
        st.revision = st.revision.wrapping_add(1);
    }
}
/// Favorites shared by all input fields, oldest first.
pub fn favorites() -> Vec<String> {
    ST.lock().doc.as_ref().map(|d| read_favorites(&d["targets"])).unwrap_or_default()
}
pub fn set_favorites(fav: &[String]) {
    edit_targets(|all| write_favorites(all, fav));
}
/// History of one input field, newest first.
pub fn target_history(kind: &str) -> Vec<String> {
    ST.lock().doc.as_ref().map(|d| read_list(&d["targets"][kind]["hist"], MAX_HIST)).unwrap_or_default()
}
pub fn set_target_history(kind: &str, hist: &[String]) {
    if BOOK_KINDS.contains(&kind) {
        edit_targets(|all| write_history(all, kind, hist));
    }
}
/// Union of two target books; mine first, theirs appended while room is left.
fn merge_book(doc: &mut Value, other: &Value) -> usize {
    let mut all = targets_of(doc);
    let mut added = 0;
    let mut fav = read_favorites(&all);
    for t in read_favorites(&other["targets"]) {
        if !fav.contains(&t) && fav.len() < MAX_FAV {
            fav.push(t);
            added += 1;
        }
    }
    write_favorites(&mut all, &fav);
    for kind in BOOK_KINDS {
        let mut hist = read_list(&all[kind]["hist"], MAX_HIST);
        for t in read_list(&other["targets"][kind]["hist"], MAX_HIST) {
            if !hist.contains(&t) && !fav.contains(&t) && hist.len() < MAX_HIST {
                hist.push(t);
                added += 1;
            }
        }
        // A history entry that became a favorite is no longer listed twice.
        hist.retain(|t| !fav.contains(t));
        if !hist.is_empty() || all[kind].as_object().is_some() {
            write_history(&mut all, kind, &hist);
        }
    }
    doc.set("targets", all);
    added
}

pub fn network_key(cfg: &NetCfg) -> String {
    let gateway = anyos_std::net::arp_table_aged().into_iter()
        .find(|e| e.ip == cfg.gw && e.mac != [0;6] && e.mac != [255;6] && e.age_ms < 30_000)
        .map(|e| util::mac_str(&e.mac));
    let cfg6 = util::net_cfg6();
    let gateway6 = anyos_std::net::ndp_table().into_iter().find(|e| cfg6.gateway != [0;16] && e.ip == cfg6.gateway && e.interface == 1 && e.age_ms < 30_000 && e.mac != [0;6] && e.mac[0] & 1 == 0).map(|e| util::mac_str(&e.mac));
    let router = gateway.or(gateway6).unwrap_or_else(|| format!("unbestätigt:{}:{}",util::ip_str(&cfg.gw),core::net::Ipv6Addr::from(cfg6.gateway)));
    format!("link:{}:{}@{}", util::active_link(), util::mac_str(&cfg.mac), router)
}

pub fn devices(cfg: &NetCfg) -> (Vec<Device>, bool) {
    devices_in(cfg, &network_key(cfg))
}
pub fn devices_in(cfg: &NetCfg, key: &str) -> (Vec<Device>, bool) {
    let st = ST.lock();
    let Some(doc) = st.doc.as_ref() else {
        return (Vec::new(), false);
    };
    let legacy = format!("{}/{}@{}#", util::ip_str(&util::u32_ip(util::ip_u32(&cfg.ip) & util::ip_u32(&cfg.mask))), util::prefix_len(&cfg.mask), util::ip_str(&cfg.gw));
    let old_key = doc["networks"].as_object().and_then(|o| o.keys().find(|k| k.starts_with(&legacy)));
    let net = if doc["networks"][key].as_object().is_some() { &doc["networks"][key] }
        else if let Some(old) = old_key { &doc["networks"][old] } else { &Value::Null };
    let baseline = net["baseline"].as_bool().unwrap_or(false);
    let mut out = Vec::new();
    if let Some(entries) = net["devices"].as_array() {
        for entry in entries.iter().take(1024) {
            if let Some(d) = Device::from_saved(entry) {
                if key.starts_with("link:") || match d.ip { core::net::IpAddr::V4(ip) => util::ip_u32(&ip.octets()) & util::ip_u32(&cfg.mask) == util::ip_u32(&cfg.ip) & util::ip_u32(&cfg.mask), core::net::IpAddr::V6(_) => true } {
                    out.push(d);
                }
            }
        }
    }
    (out, baseline)
}
pub fn remember(cfg: &NetCfg, devices: &[Device], baseline: bool) {
    remember_in(&network_key(cfg), devices, baseline);
}
pub fn remember_in(key: &str, devices: &[Device], baseline: bool) {
    let mut arr = Value::new_array();
    for d in devices.iter().filter(|d| !d.is_self).take(1024) {
        arr.push(d.saved());
    }
    let mut net = Value::new_object();
    net.set("baseline", baseline.into());
    net.set("devices", arr);
    let mut st = ST.lock();
    if let Some(doc) = st.doc.as_mut() {
        let mut nets = doc["networks"].clone();
        if nets.as_object().is_none() {
            nets = Value::new_object();
        }
        // Networks are kept in order of last use (the current one moves to
        // the end); when the limit is reached the least recently used one
        // is dropped instead of refusing to remember the current network.
        if let Some(o) = nets.as_object_mut() {
            o.remove(key);
            while o.len() >= 16 {
                let Some(oldest) = o.keys().next().map(String::from) else { break };
                o.remove(&oldest);
            }
        }
        nets.set(&key, net);
        doc.set("networks", nets);
        st.dirty = true;
        st.revision = st.revision.wrapping_add(1);
    }
}
pub fn history(text: &str) {
    let mut st = ST.lock();
    if let Some(doc) = st.doc.as_mut() {
        let mut h = doc["health_history"].as_array().cloned().unwrap_or_default();
        h.push(text.into());
        if h.len() > 20 {
            h.remove(0);
        }
        doc.set("health_history", Value::Array(h));
        st.dirty = true;
        st.revision = st.revision.wrapping_add(1);
    }
}
const MAX_RUNS: usize = 90;
/// Persist one finished check (all networks share one bounded list).
pub fn add_run(r: &crate::health_rules::Run) {
    let mut st = ST.lock();
    if let Some(doc) = st.doc.as_mut() {
        let mut list = doc["health_runs"].as_array().cloned().unwrap_or_default();
        let mut o = Value::new_object();
        o.set("at", r.at.as_str().into());
        o.set("net", r.net.as_str().into());
        o.set("diag", r.diag.code().into());
        o.set("avg", (r.avg as i64).into());
        o.set("loss", (r.loss as i64).into());
        list.push(o);
        while list.len() > MAX_RUNS {
            list.remove(0);
        }
        doc.set("health_runs", Value::Array(list));
        st.dirty = true;
        st.revision = st.revision.wrapping_add(1);
    }
}
/// Stored checks of one network, oldest first.
pub fn runs(net: &str) -> Vec<crate::health_rules::Run> {
    let st = ST.lock();
    let Some(list) = st.doc.as_ref().and_then(|d| d["health_runs"].as_array()) else {
        return Vec::new();
    };
    list.iter()
        .filter(|o| o["net"].as_str() == Some(net))
        .filter_map(|o| {
            Some(crate::health_rules::Run {
                at: o["at"].as_str()?.into(),
                net: net.into(),
                diag: crate::health_rules::Diagnosis::from_code(o["diag"].as_str()?)?,
                avg: o["avg"].as_u64().unwrap_or(0) as u32,
                loss: o["loss"].as_u64().unwrap_or(0) as u32,
            })
        })
        .collect()
}
pub fn recent_history() -> Vec<String> {
    ST.lock()
        .doc
        .as_ref()
        .and_then(|d| d["health_history"].as_array())
        .map(|h| {
            h.iter()
                .rev()
                .take(3)
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}
// ── Per-function history (scan, ping, trace, DNS) ──────────────────────────
use crate::activity::{self, Entry};

fn read_activity(doc: &Value) -> Vec<Entry> {
    let mut out = Vec::new();
    for o in doc["activity"].as_array().into_iter().flatten().take(activity::KINDS.len() * activity::MAX_PER_KIND * 2) {
        let (Some(k), Some(at), Some(summary)) = (o["k"].as_str(), o["at"].as_str(), o["summary"].as_str()) else { continue };
        if let Some(mut e) = activity::make(k, at, o["target"].as_str().unwrap_or(""), summary, o["detail"].as_str().unwrap_or("")) {
            e.network = activity::clamp(o["network"].as_str().unwrap_or(""), 512);
            out.push(e);
        }
    }
    out
}
fn write_activity(doc: &mut Value, list: &[Entry]) {
    let mut a = Value::new_array();
    for e in list {
        let mut o = Value::new_object();
        o.set("network",e.network.as_str().into());
        o.set("k", e.kind.into());
        o.set("at", e.at.as_str().into());
        o.set("target", e.target.as_str().into());
        o.set("summary", e.summary.as_str().into());
        o.set("detail", e.detail.as_str().into());
        a.push(o);
    }
    doc.set("activity", a);
}
/// Store one finished run of a function. Silently ignored when invalid.
pub fn activity_add(kind: &str, target: &str, summary: &str, detail: &str) {
    let Some(mut e) = activity::make(kind, &util::date_label(), target, summary, detail) else { return };
    e.network=network_key(&util::net_cfg());
    let mut st = ST.lock();
    if let Some(doc) = st.doc.as_mut() {
        let mut list = read_activity(doc);
        activity::push(&mut list, e);
        write_activity(doc, &list);
        st.dirty = true;
        st.revision = st.revision.wrapping_add(1);
    }
}
/// Stored runs of one function, newest first.
pub fn activity_list(kind: &str) -> Vec<Entry> {
    let st = ST.lock();
    let Some(doc) = st.doc.as_ref() else { return Vec::new() };
    let list = read_activity(doc);
    activity::of_kind(&list, kind).into_iter().cloned().collect()
}
pub fn activity_clear(kind: &str) {
    let mut st = ST.lock();
    if let Some(doc) = st.doc.as_mut() {
        let mut list = read_activity(doc);
        activity::clear_kind(&mut list, kind);
        write_activity(doc, &list);
        st.dirty = true;
        st.revision = st.revision.wrapping_add(1);
    }
}
/// Merge the `state` section of an export from another machine: networks
/// (devices matched by MAC, the newer entry wins) and health checks. Local
/// settings are never touched. Also unions favorites and target history.
/// Returns (networks, devices, skipped networks, new targets, new history entries).
pub fn merge_state(other: &Value) -> (usize, usize, usize, usize, usize) {
    if other["version"].as_i64().map(|version|version>2).unwrap_or(false){return (0,0,0,0,0);}
    let mut st = ST.lock();
    let Some(doc) = st.doc.as_mut() else { return (0, 0, 0, 0, 0) };
    let mut nets = doc["networks"].clone();
    if nets.as_object().is_none() {
        nets = Value::new_object();
    }
    let (mut n_nets, mut n_devs, mut skipped) = (0, 0, 0);
    if let Some(theirs) = other["networks"].as_object() {
        for (key, onet) in theirs.iter().take(16) {
            if key.len() > 200 || onet.as_object().is_none() {
                continue;
            }
            let exists = nets[key].as_object().is_some();
            if !exists && nets.as_object().map(|n| n.len()).unwrap_or(0) >= 16 {
                skipped += 1;
                continue;
            }
            let mut devs = nets[key]["devices"].as_array().cloned().unwrap_or_default();
            for d in onet["devices"].as_array().into_iter().flatten().take(1024) {
                // Only entries that load as a device are taken over.
                let Some(parsed) = Device::from_saved(d) else { continue };
                let mac = util::mac_str(&parsed.mac);
                match devs.iter().position(|e| {
                    if parsed.mac==[0;6] { e["device_id"].as_str()==Some(parsed.device_id.as_str()) }
                    else { e["mac"].as_str()==Some(mac.as_str()) && e["link"].as_str().unwrap_or(parsed.link.as_str())==parsed.link }
                }) {
                    Some(i) => {
                        if d["last"].as_str().unwrap_or("") > devs[i]["last"].as_str().unwrap_or("") {
                            let keep_id=devs[i]["device_id"].as_str().map(String::from);
                            let mut merged=d.clone();
                            if let Some(id)=keep_id{merged.set("device_id",id.into());}
                            let mut addresses=devs[i]["addresses"].as_array().cloned().unwrap_or_default();
                            for address in d["addresses"].as_array().into_iter().flatten(){
                                if !addresses.iter().any(|old|old["target"].as_str()==address["target"].as_str()) && addresses.len()<crate::inventory::MAX_ADDRESSES{addresses.push(address.clone());}
                            }
                            if !addresses.is_empty(){merged.set("addresses",Value::Array(addresses));}
                            devs[i] = merged;
                        }
                    }
                    None if devs.len() < 1024 => {
                        devs.push(d.clone());
                        n_devs += 1;
                    }
                    None => {}
                }
            }
            let baseline = nets[key]["baseline"].as_bool().unwrap_or(false) || onet["baseline"].as_bool().unwrap_or(false);
            let mut net = Value::new_object();
            net.set("baseline", baseline.into());
            net.set("devices", Value::Array(devs));
            nets.set(key, net);
            n_nets += 1;
        }
    }
    doc.set("networks", nets);
    // Health checks: union by (time, network), oldest first, bounded.
    let mut runs = doc["health_runs"].as_array().cloned().unwrap_or_default();
    for r in other["health_runs"].as_array().into_iter().flatten().take(MAX_RUNS) {
        let (Some(at), Some(net)) = (r["at"].as_str(), r["net"].as_str()) else { continue };
        if crate::health_rules::Diagnosis::from_code(r["diag"].as_str().unwrap_or("")).is_none() {
            continue;
        }
        if !runs.iter().any(|e| e["at"].as_str() == Some(at) && e["net"].as_str() == Some(net)) {
            runs.push(r.clone());
        }
    }
    runs.sort_by(|a, b| a["at"].as_str().unwrap_or("").cmp(b["at"].as_str().unwrap_or("")));
    while runs.len() > MAX_RUNS {
        runs.remove(0);
    }
    doc.set("health_runs", Value::Array(runs));
    let n_targets = merge_book(doc, other);
    let mut acts = read_activity(doc);
    let n_acts = activity::merge(&mut acts, &read_activity(other));
    write_activity(doc, &acts);
    st.dirty = true;
    st.revision = st.revision.wrapping_add(1);
    (n_nets, n_devs, skipped, n_targets, n_acts)
}

pub fn flush() {
    let _io = IO.lock();
    let (path, doc, revision) = {
        let st = ST.lock();
        if !st.dirty || st.path.is_empty() || st.error.contains("original is kept") {
            return;
        }
        let Some(doc) = st.doc.as_ref() else { return };
        (st.path.clone(), doc.clone(), st.revision)
    };
    // Serialization and disk access never hold the state lock used by the UI.
    let json = doc.to_json_string();
    if json.len() > MAX_BYTES {
        ST.lock().error = String::from("Storage limit for devices reached");
        return;
    }
    let tmp = format!("{}.tmp", path);
    if anyos_std::fs::write_bytes(&tmp, json.as_bytes()).is_ok() {
        anyos_std::fs::chmod_unix(&tmp, 0o600);
        if anyos_std::fs::rename(&tmp, &path) == 0 {
            let mut st = ST.lock();
            if st.revision == revision {
                st.dirty = false;
            }
            st.error.clear();
            return;
        }
    }
    ST.lock().error = String::from("Saving failed – check the user folder");
}

/// Application-owned bounded sections share the normal atomic save worker.
pub fn section(name: &str) -> Value { ST.lock().doc.as_ref().map(|d| d[name].clone()).unwrap_or(Value::Null) }
pub fn set_section(name: &str, value: Value) {
    let mut st=ST.lock(); if let Some(doc)=st.doc.as_mut() {doc.set(name,value);st.dirty=true;st.revision=st.revision.wrapping_add(1);}
}
