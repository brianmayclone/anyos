//! Network discovery ("the sonar"): ARP sweep of the local subnet, ICMP
//! latency, hostname/vendor identification, a short port fingerprint and
//! afterwards a live monitor that keeps online state and latency current.

use crate::names::{self, Kind};
use crate::util::{self, Lock, NetCfg};
use crate::{ports, store};
use anyos_std::json::Value;
use anyos_std::{format, String, Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

pub const HIST: usize = 48;
static DEVICE_SERIAL: AtomicU32 = AtomicU32::new(1);
static ADDRESS_BUDGET:AtomicU32=AtomicU32::new(1024);

/// Operating-system guess of a device. A guess, never a fact: it comes from
/// TCP header features plus weaker hints (see `osfp.rs`).
#[derive(Clone)]
pub struct OsInfo {
    pub label: String,
    /// 0..=95
    pub confidence: u8,
    /// Why the guess was made (shown as detail).
    pub basis: String,
}

impl OsInfo {
    pub fn certainty(&self) -> &'static str {
        crate::osfp::certainty(self.confidence)
    }
}

/// Product guess (brand and model) from the web interface, UPnP/mDNS and
/// other hints. A guess with a percentage, never a fact.
#[derive(Clone)]
pub struct ProductInfo {
    pub name: String,
    pub kind: Kind,
    pub confidence: u8,
    pub basis: String,
    /// Management page: port and whether it speaks HTTPS.
    pub admin: Option<(u16, bool)>,
}

fn kind_of(c: crate::devid::Class) -> Kind {
    use crate::devid::Class;
    match c {
        Class::Router => Kind::Router,
        Class::Nas => Kind::Nas,
        Class::Tv => Kind::Tv,
        Class::Speaker => Kind::Speaker,
        Class::Camera => Kind::Camera,
        Class::Printer => Kind::Printer,
        Class::Iot => Kind::Iot,
        Class::Server => Kind::Server,
        Class::Console => Kind::Console,
    }
}

#[derive(Clone)]
pub struct Device {
    pub device_id: String,
    pub link: String,
    pub addresses: Vec<crate::inventory::Address>,
    pub address_choice: bool,
    pub ip: core::net::IpAddr,
    pub mac: [u8; 6],
    pub vendor: String,
    pub name: String,
    pub name_src: &'static str,
    pub rtt_us: u32,
    pub online: bool,
    pub first_seen: u32,
    pub last_seen: u32,
    pub ports: Vec<u16>,
    pub kind: Kind,
    pub is_self: bool,
    pub is_gw: bool,
    /// Recent latency samples (u32::MAX = lost), newest last.
    pub hist: Vec<u32>,
    pub sent: u32,
    pub recv: u32,
    pub named: bool,
    pub fingerprinted: bool,
    pub alias: String,
    pub model: String,
    pub services: Vec<String>,
    pub kind_override: Option<Kind>,
    pub trusted: bool,
    pub is_new: bool,
    pub remembered: bool,
    pub first_date: String,
    pub last_date: String,
    pub os: Option<OsInfo>,
    pub product: Option<ProductInfo>,
    /// Web pages behind `product`. Memory only, never persisted.
    pub pages: Vec<crate::devid::Page>,
    /// TCP header observations behind `os`. Memory only, never persisted.
    pub evidence: Vec<crate::osfp::Syn>,
}

impl Device {
    pub fn new(ip: impl Into<core::net::IpAddr>, mac: [u8; 6]) -> Self {
        let ip = ip.into();
        let now = util::now_ms();
        let mut random = [0; 16]; anyos_std::sys::random(&mut random);
        let serial = DEVICE_SERIAL.fetch_add(1, Ordering::Relaxed);
        let mut device_id=String::new();for byte in random {device_id.push_str(&format!("{:02x}",byte));}
        device_id.push_str(&format!("-{:08x}-{:08x}",now,serial));
        let link = util::active_link();
        let mut target = crate::address::Target { ip, zone: None };
        if matches!(ip, core::net::IpAddr::V6(ip) if ip.is_unicast_link_local()) { target.zone = Some(link.clone()); }
        Device {
            device_id, link, address_choice:false,
            addresses: alloc::vec![crate::inventory::Address::observed(target, "Eingabe", &util::date_label(), now)],
            ip,
            mac,
            vendor: names::vendor(&mac),
            name: String::new(),
            name_src: "",
            rtt_us: u32::MAX,
            online: true,
            first_seen: now,
            last_seen: now,
            ports: Vec::new(),
            kind: Kind::Unknown,
            is_self: false,
            is_gw: false,
            hist: Vec::new(),
            sent: 0,
            recv: 0,
            named: false,
            fingerprinted: false,
            alias: String::new(),
            model: String::new(),
            services: Vec::new(),
            kind_override: None,
            trusted: false,
            is_new: false,
            remembered: false,
            first_date: util::date_label(),
            last_date: util::date_label(),
            os: None,
            product: None,
            pages: Vec::new(),
            evidence: Vec::new(),
        }
    }

    /// Recompute the product guess from everything known and re-derive the
    /// device type. A new guess replaces the old one only if one can be made.
    pub fn refresh_product(&mut self) {
        let mut services = String::new();
        for svc in &self.services {
            services.push_str(svc);
            services.push(' ');
        }
        let ev = crate::devid::Evidence {
            vendor: &self.vendor,
            name: &self.name,
            model: &self.model,
            services: &services,
            ports: &self.ports,
            pages: &self.pages,
        };
        if let Some(id) = crate::devid::identify(&ev) {
            self.product = Some(ProductInfo {
                name: id.product,
                kind: kind_of(id.class),
                confidence: id.confidence,
                basis: id.basis,
                admin: id.admin,
            });
        }
        self.classify();
    }

    /// Add fingerprint observations and recompute the OS guess. A new guess
    /// replaces the old one only if one can be made at all.
    pub fn add_evidence(&mut self, items: Vec<crate::osfp::Syn>) {
        self.evidence.extend(items);
        let extra = self.evidence.len().saturating_sub(12);
        if extra > 0 {
            self.evidence.drain(..extra);
        }
        let mut text = String::new();
        for part in [self.name.as_str(), self.model.as_str()] {
            text.push_str(part);
            text.push(' ');
        }
        for svc in &self.services {
            text.push_str(svc);
            text.push(' ');
        }
        let hints = crate::osfp::Hints { vendor: &self.vendor, ports: &self.ports, text: &text };
        if let Some(g) = crate::osfp::guess(&self.evidence, &hints) {
            self.os = Some(OsInfo { label: g.label, confidence: g.confidence, basis: g.basis });
        }
    }

    pub fn address_label(&self) -> String {
        self.addresses.iter().find(|a| a.target.ip == self.ip)
            .map(|a| a.target.display()).unwrap_or_else(|| util::ip_str(&self.ip))
    }

    pub fn title(&self) -> String {
        if !self.alias.is_empty() {
            self.alias.clone()
        } else if let Some(p) = self.product.as_ref().filter(|p| p.confidence >= 70) {
            p.name.clone()
        } else if !self.model.is_empty() {
            if self.vendor.is_empty()
                || self.vendor.starts_with("Private")
                || self
                    .model
                    .to_ascii_lowercase()
                    .contains(&self.vendor.to_ascii_lowercase())
            {
                self.model.clone()
            } else {
                format!("{} {}", self.vendor.split(' ').next().unwrap_or(""), self.model)
            }
        } else if !self.name.is_empty() {
            self.name.clone()
        } else if !self.vendor.is_empty() && !self.vendor.starts_with("Private") {
            format!("{}-Gerät", self.vendor.split(' ').next().unwrap_or(""))
        } else {
            self.address_label()
        }
    }

    pub fn saved(&self) -> Value {
        let mut v = Value::new_object();
        v.set("device_id", self.device_id.as_str().into());
        v.set("link", self.link.as_str().into());
        let mut addresses = Value::new_array();
        for a in &self.addresses {
            let mut row = Value::new_object();
            row.set("target", a.target.display().into()); row.set("source", a.source.as_str().into());
            row.set("first", a.first.as_str().into()); row.set("last", a.last.as_str().into());
            if let Some(t) = a.temporary { row.set("temporary", t.into()); }
            addresses.push(row);
        }
        v.set("addresses", addresses);
        v.set("ip", util::ip_str(&self.ip).into());
        v.set("mac", util::mac_str(&self.mac).into());
        for (key, val) in [
            ("name", &self.name),
            ("vendor", &self.vendor),
            ("alias", &self.alias),
            ("model", &self.model),
            ("first", &self.first_date),
            ("last", &self.last_date),
        ] {
            v.set(key, val.as_str().into());
        }
        v.set("kind", (self.kind as i64).into());
        v.set(
            "override",
            self.kind_override.map(|k| (k as i64).into()).unwrap_or(Value::Null),
        );
        v.set("trusted", self.trusted.into());
        let mut services = Value::new_array();
        for svc in self.services.iter().take(24) {
            services.push(svc.as_str().into());
        }
        v.set("services", services);
        if let Some(p) = &self.product {
            v.set("product", p.name.as_str().into());
            v.set("product_kind", (p.kind as i64).into());
            v.set("product_conf", (p.confidence as i64).into());
            v.set("product_basis", p.basis.as_str().into());
            if let Some((port, tls)) = p.admin {
                v.set("admin", ((port as i64) * 2 + tls as i64).into());
            }
        }
        if let Some(os) = &self.os {
            v.set("os", os.label.as_str().into());
            v.set("os_conf", (os.confidence as i64).into());
            v.set("os_basis", os.basis.as_str().into());
        }
        let mut ports = Value::new_array();
        for p in self.ports.iter().take(128) {
            ports.push((*p as i64).into());
        }
        v.set("ports", ports);
        v
    }
    pub fn from_saved(v: &Value) -> Option<Self> {
        let ip = crate::address::Target::parse(v["ip"].as_str()?).ok()?.ip;
        let raw = v["mac"].as_str()?;
        let mut mac = [0u8; 6];
        let parts: Vec<&str> = raw.split(':').collect();
        if parts.len() != 6 {
            return None;
        }
        for i in 0..6 {
            mac[i] = u8::from_str_radix(parts[i], 16).ok()?;
        }
        let mut d = Device::new(ip, mac);
        if let Some(id) = v["device_id"].as_str().filter(|s| !s.is_empty() && s.len() <= 384) { d.device_id = String::from(id); }
        else { d.device_id = format!("legacy-{}-{}", util::mac_str(&mac), ip); }
        if let Some(link) = v["link"].as_str().filter(|s| s.len() <= 384) { d.link = String::from(link); }
        d.addresses.clear();
        if let Some(rows) = v["addresses"].as_array() {
            for row in rows.iter().take(crate::inventory::MAX_ADDRESSES) {
                if let Some(target) = row["target"].as_str().and_then(|s| crate::address::Target::parse(s).ok()) {
                    if d.addresses.iter().any(|a| a.target == target) { continue; }
                    d.addresses.push(crate::inventory::Address { target, source: row["source"].as_str().unwrap_or("gespeichert").chars().filter(|c|!c.is_control()).take(80).collect(), first: row["first"].as_str().unwrap_or("").chars().take(32).collect(), last: row["last"].as_str().unwrap_or("").chars().take(32).collect(), online: false, temporary: row["temporary"].as_bool(), seen_ms: None });
                }
            }
        }
        if d.addresses.is_empty() { d.addresses.push(crate::inventory::Address { target: crate::address::Target { ip, zone: None }, source: String::from("Migration IPv4"), first: String::new(), last: String::new(), online: false, temporary: None, seen_ms: None }); }
        let text = |key: &str| -> String {
            v[key]
                .as_str()
                .unwrap_or("")
                .chars()
                .filter(|c| !c.is_control())
                .take(160)
                .collect()
        };
        d.name = text("name");
        d.vendor = text("vendor");
        d.alias = text("alias");
        d.model = text("model");
        d.first_date = text("first");
        d.last_date = text("last");
        let product = text("product");
        if !product.is_empty() {
            let admin = v["admin"].as_u64().filter(|a| *a >= 2 && *a < 131072).map(|a| ((a / 2) as u16, a % 2 == 1));
            d.product = Some(ProductInfo {
                name: product,
                kind: Kind::from_id(v["product_kind"].as_u64().unwrap_or(0) as usize),
                confidence: v["product_conf"].as_u64().unwrap_or(0).min(95) as u8,
                basis: text("product_basis"),
                admin,
            });
        }
        let os_label = text("os");
        if !os_label.is_empty() {
            d.os = Some(OsInfo {
                label: os_label,
                confidence: v["os_conf"].as_u64().unwrap_or(0).min(95) as u8,
                basis: text("os_basis"),
            });
        }
        d.kind = Kind::from_id(v["kind"].as_u64().unwrap_or(0) as usize);
        d.kind_override = v["override"].as_u64().map(|k| Kind::from_id(k as usize));
        d.trusted = v["trusted"].as_bool().unwrap_or(false);
        d.is_new = !d.trusted && mac[0] & 2 == 0;
        d.online = false;
        d.last_seen = util::now_ms().wrapping_sub(60_000);
        d.remembered = true;
        d.name_src = "gespeichert";
        if let Some(svcs) = v["services"].as_array() {
            d.services = svcs
                .iter()
                .take(24)
                .filter_map(|s| s.as_str().map(|s| s.chars().take(160).collect()))
                .collect();
        }
        if let Some(ports) = v["ports"].as_array() {
            d.ports = ports
                .iter()
                .take(128)
                .filter_map(|p| p.as_u64().filter(|p| *p > 0 && *p <= 65535).map(|p| p as u16))
                .collect();
        }
        Some(d)
    }
    pub fn classify(&mut self) {
        let product_kind = self.product.as_ref().filter(|p| p.confidence >= 50).map(|p| p.kind);
        self.kind = self.kind_override.unwrap_or_else(|| {
            if self.is_gw {
                Kind::Router
            } else if let Some(k) = product_kind {
                k
            } else if self
                .services
                .iter()
                .any(|s| s.contains("_ipp.") || s.contains("_printer."))
            {
                Kind::Printer
            } else if self
                .services
                .iter()
                .any(|s| s.contains("_googlecast.") || s.contains("_airplay.") || s.contains("MediaRenderer"))
            {
                Kind::Tv
            } else if self
                .services
                .iter()
                .any(|s| s.contains("_smb.") || s.contains("_afpovertcp."))
            {
                Kind::Nas
            } else if self
                .services
                .iter()
                .any(|s| s.contains("_hap.") || s.contains("_matter."))
            {
                Kind::Iot
            } else {
                names::classify(&self.vendor, &self.ports, &self.name, self.is_gw)
            }
        });
    }

    pub fn loss_pct(&self) -> u32 {
        if self.sent == 0 {
            0
        } else {
            (self.sent - self.recv.min(self.sent)) * 100 / self.sent
        }
    }

    fn push_sample(&mut self, rtt: u32) {
        self.sent += 1;
        if rtt != u32::MAX {
            self.recv += 1;
            self.rtt_us = rtt;
        }
        self.hist.push(rtt);
        if self.hist.len() > HIST {
            self.hist.remove(0);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Arp,
    Ping,
    Names,
    Ports,
    Live,
    Error,
}

impl Phase {
    pub fn label(self) -> &'static str {
        match self {
            Phase::Idle => "Bereit",
            Phase::Arp => "ARP-Sweep",
            Phase::Ping => "ICMP-Ping",
            Phase::Names => "Namensauflösung",
            Phase::Ports => "Dienst-Fingerprint",
            Phase::Live => "Live-Überwachung",
            Phase::Error => "Fehler",
        }
    }

    /// Compact label for narrow status tiles.
    pub fn short(self) -> &'static str {
        match self {
            Phase::Idle => "Bereit",
            Phase::Arp => "ARP",
            Phase::Ping => "Ping",
            Phase::Names => "Namen",
            Phase::Ports => "Dienste",
            Phase::Live => "Live",
            Phase::Error => "Fehler",
        }
    }
}

pub struct State {
    pub devices: Vec<Device>,
    pub phase: Phase,
    /// 0..1000 progress of the current phase.
    pub progress: u32,
    pub status: String,
    pub cfg: NetCfg,
    pub range_start: u32,
    pub range_count: u32,
    pub started: u32,
    pub finished: u32,
    /// Activity feed for the UI (time, text), newest last.
    pub feed: Vec<(u32, String)>,
    pub rounds: u32,
    pub baseline: bool,
    pub network_key: String,
}

pub static ST: Lock<State> = Lock::new(State {
    devices: Vec::new(),
    phase: Phase::Idle,
    progress: 0,
    status: String::new(),
    cfg: NetCfg {
        ip: [0; 4],
        mask: [0; 4],
        gw: [0; 4],
        dns: [0; 4],
        mac: [0; 6],
        link: false,
    },
    range_start: 0,
    range_count: 0,
    started: 0,
    finished: 0,
    feed: Vec::new(),
    rounds: 0,
    baseline: false,
    network_key: String::new(),
});

pub static RUN: AtomicBool = AtomicBool::new(false);

static JOBS: Lock<Vec<core::net::IpAddr>> = Lock::new(Vec::new());
static JOB_IDX: AtomicU32 = AtomicU32::new(0);
static JOB_DONE: AtomicU32 = AtomicU32::new(0);
static SEQ: AtomicU32 = AtomicU32::new(0);

/// Ports probed per device to guess what it is.
const FINGER_PORTS: &[u16] = &[
    21, 22, 23, 53, 80, 135, 139, 443, 445, 515, 548, 554, 631, 1400, 1883, 3000, 3001, 3389, 5000, 5001, 5900, 8000, 8001,
    8002, 8006, 8008, 8009, 8060, 8080, 8096, 8123, 8443, 9100, 9000, 9443, 32400, 49000, 62078,
];

fn next_seq() -> u16 {
    (1000 + SEQ.fetch_add(1, Ordering::Relaxed) % 18000) as u16
}

/// ICMP echo; returns RTT in microseconds or u32::MAX.
pub fn ping_us<T: Copy + Into<core::net::IpAddr>>(ip: &T, seq: u16, timeout_ms: u32) -> u32 {
    util::ping_ip((*ip).into(), seq, timeout_ms)
}

fn feed(st: &mut State, text: String) {
    st.feed.push((util::now_ms(), text));
    if st.feed.len() > 60 {
        st.feed.remove(0);
    }
}

fn set_phase(phase: Phase, status: &str) {
    let mut st = ST.lock();
    st.phase = phase;
    st.progress = 0;
    st.status = String::from(status);
}

fn set_progress(done: u32, total: u32) {
    ST.lock().progress = if total == 0 {
        1000
    } else {
        (done * 1000 / total).min(1000)
    };
}

/// Start (or restart) discovery. Returns false if already running.
pub fn start(pool: &mut util::Pool) -> bool {
    if RUN.load(Ordering::Acquire) || pool.busy() {
        return false;
    }
    {
        let mut st = ST.lock();
        // Keep inventory visible when restarting; the coordinator reloads the current net.
        for d in &mut st.devices {
            d.online = false;
        }
        st.feed.clear();
        st.rounds = 0;
        st.started = util::now_ms();
        st.finished = 0;
    }
    RUN.store(true, Ordering::Release);
    if !pool.spawn(coordinator, "sonar") {
        RUN.store(false, Ordering::Release);
        return false;
    }
    true
}

pub fn stop() {
    RUN.store(false, Ordering::Release);
}

fn running() -> bool {
    RUN.load(Ordering::Relaxed)
}

/// Add or refresh a device seen via ARP. Returns true if it is new.
pub fn upsert(ip: impl Into<core::net::IpAddr>, mac: [u8; 6]) -> bool {
    observe(ip.into(), mac, true, 0, "ARP")
}
pub(crate) fn observe(ip: core::net::IpAddr, mac: [u8;6], confirmed: bool, age_ms: u32, source: &str) -> bool {
    let link = util::active_link();
    let target = crate::address::Target { ip, zone: if matches!(ip, core::net::IpAddr::V6(ip) if ip.is_unicast_link_local()) { Some(link.clone()) } else { None } };
    if !util::is_local_ip(ip) || ip.is_loopback() || util::validate_target(&target).is_err() || mac[0] & 1 != 0 || age_ms >= 120_000 { return false; }
    let mut st = ST.lock();
    let now = util::now_ms();
    let observed_at = now.wrapping_sub(age_ms);
    // Preserve current network observations when a provisional contact is
    // absorbed into a proven identity. Personal names and trust never transfer.
    let mut provisional = None;
    if mac != [0;6] {
        if st.devices.iter().any(|d| d.link == link && d.mac != [0;6] && d.mac != mac &&
            d.addresses.iter().any(|a| a.target == target && a.seen_ms.map(|at| now.wrapping_sub(at) < age_ms).unwrap_or(false))) {
            return false;
        }
        let proven_device = st.devices.iter().any(|d| crate::inventory::same_device(d.mac, &d.link, mac, &link, true));
        for d in &mut st.devices {
            if d.link != link || (d.mac == [0;6] && !proven_device) || d.mac == mac || d.is_self { continue; }
            if d.mac == [0;6] && proven_device {
                if let Some(address) = d.addresses.iter().find(|a| a.target == target && a.probeable(now)) {
                    provisional = Some((address.clone(), d.name.clone(), d.name_src, d.model.clone(), d.services.clone(), d.last_seen, d.last_date.clone()));
                }
            }
            d.addresses.retain(|a| a.target != target &&
                !(d.ip == ip && ip.is_ipv4() && a.target.ip.is_ipv4() && !a.probeable(now)));
            if d.ip == ip {
                if let Some(replacement) = d.addresses.iter().find(|a| a.probeable(now)).or_else(|| d.addresses.first()).map(|a| a.target.ip) {
                    d.ip = replacement;
                    d.address_choice = false;
                    d.ports.clear();
                    d.fingerprinted = false;
                }
            }
        }
        st.devices.retain(|d| !d.addresses.is_empty());
    }
    let found = st
        .devices
        .iter()
        .position(|d| crate::inventory::same_device(d.mac, &d.link, mac, &link, true))
        .or_else(|| {
            st.devices
                .iter()
                .position(|d| d.link == link && d.addresses.iter().any(|a| a.target == target) && (mac == [0; 6] || d.mac == [0; 6] || d.mac == mac))
        });
    let is_gateway = ip == core::net::IpAddr::from(st.cfg.gw) || matches!(ip, core::net::IpAddr::V6(ip) if ip.octets() == util::net_cfg6().gateway);
    if let Some(i) = found {
        let baseline = st.baseline;
        let d = &mut st.devices[i];
        if let Some(a) = d.addresses.iter_mut().find(|a| a.target == target) {
            if a.seen_ms.map(|at| now.wrapping_sub(at) > age_ms).unwrap_or(true) {
                a.last = util::date_label();
                a.seen_ms = Some(observed_at);
                a.source = String::from(source);
            }
        }
        else {
            if d.addresses.len() >= crate::inventory::MAX_ADDRESSES {
                if let Some(i) = d.addresses.iter().position(|a| !a.online && a.target.ip != d.ip) { d.addresses.remove(i); }
            }
            if d.addresses.len() < crate::inventory::MAX_ADDRESSES { d.addresses.push(crate::inventory::Address::observed(target.clone(), source, &util::date_label(), observed_at)); }
        }
        if ip.is_ipv4() {
            for a in &mut d.addresses { if a.target.ip.is_ipv4() && a.target.ip!=ip { a.seen_ms=None;a.online=false; } }
            if (!d.address_choice || d.ip.is_ipv4()) && d.ip != ip {d.ip = ip; d.ports.clear(); d.fingerprinted = false;}
        }
        if confirmed { d.last_seen = now; d.last_date = util::date_label(); d.online = true; }
        if let Some(a) = d.addresses.iter_mut().find(|a| a.target == target) { a.online |= confirmed; }
        if !d.address_choice && !d.addresses.iter().any(|a| a.target.ip == d.ip && a.probeable(now)) && d.addresses.iter().any(|a| a.target == target) {
            d.ip = ip;
            d.ports.clear();
            d.fingerprinted = false;
        }
        if let Some((observed, name, name_src, model, services, last_seen, last_date)) = provisional {
            if let Some(address) = d.addresses.iter_mut().find(|a| a.target == target) {
                let latest = observed.seen_ms.map(|at| now.wrapping_sub(at))
                    <= address.seen_ms.map(|at| now.wrapping_sub(at));
                if latest {
                    let online = address.online || observed.online;
                    *address = observed;
                    address.online = online;
                } else {
                    address.online |= observed.online;
                }
                if address.online && now.wrapping_sub(last_seen) < 12_000 {
                    d.online = true;
                    if now.wrapping_sub(last_seen) < now.wrapping_sub(d.last_seen) {
                        d.last_seen = last_seen;
                        d.last_date = last_date;
                    }
                }
                if d.name.is_empty() && !name.is_empty() {
                    d.name = name;
                    d.name_src = name_src;
                }
                if d.model.is_empty() { d.model = model; }
                for service in services {
                    if d.services.len() >= 24 { break; }
                    if !d.services.contains(&service) { d.services.push(service); }
                }
                d.refresh_product();
            }
        }
        if is_gateway && !d.is_self { d.is_gw = true; d.classify(); }
        if d.mac == [0; 6] && mac != [0; 6] {
            d.mac = mac;
            d.vendor = names::vendor(&mac);
            d.is_new = baseline && !d.trusted && mac[0] & 2 == 0;
        }
        return false;
    }
    if st.devices.len() >= 1024 {
        return false;
    }

    let mut d = Device::new(ip, mac);
    d.online = confirmed;
    if let Some(address)=d.addresses.first_mut(){address.online=confirmed;address.source=String::from(source);address.seen_ms=Some(observed_at);}
    if !confirmed { d.last_seen = now.wrapping_sub(60_000); }
    d.is_gw = is_gateway;
    d.is_new = st.baseline && mac != [0; 6] && mac[0] & 2 == 0;
    d.trusted = !st.baseline;
    if d.is_gw {
        d.kind = Kind::Router;
    }
    let label = if d.vendor.is_empty() {
        String::new()
    } else {
        format!(" · {}", d.vendor)
    };
    st.devices.push(d);
    feed(&mut st, format!("Gerät entdeckt {}{}", util::ip_str(&ip), label));
    true
}

/// Collect ARP entries refreshed within `max_age` ms inside our range.
fn collect_arp(max_age: u32) -> Vec<core::net::IpAddr> {
    let (start, count, own) = {
        let st = ST.lock();
        (st.range_start, st.range_count, st.cfg.ip)
    };
    let mut fresh = Vec::new();
    for e in anyos_std::net::arp_table_aged() {
        let v = util::ip_u32(&e.ip);
        if v < start || v >= start + count || e.ip == own || e.mac == [0; 6] || e.mac == [0xFF; 6] {
            continue;
        }
        if e.age_ms <= max_age {
            upsert(e.ip, e.mac);
            fresh.push(e.ip.into());
        }
    }
    fresh
}

fn arp_sweep_range(rounds: u32) {
    let (start, count) = {
        let st = ST.lock();
        (st.range_start, st.range_count)
    };
    let total = count * rounds;
    let mut done = 0;
    for _ in 0..rounds {
        let mut off = 0;
        while off < count && running() {
            let n = (count - off).min(32);
            anyos_std::net::arp_sweep(&util::u32_ip(start + off), n);
            off += n;
            done += n;
            set_progress(done, total);
            util::sleep(12);
        }
        util::sleep(250);
    }
}

fn run_jobs(ips: Vec<core::net::IpAddr>, worker: fn(), threads: usize) {
    let n = ips.len();
    ADDRESS_BUDGET.store(1024,Ordering::Release);
    *JOBS.lock() = ips;
    JOB_IDX.store(0, Ordering::Release);
    JOB_DONE.store(0, Ordering::Release);
    if n == 0 {
        return;
    }
    util::run_parallel(worker, threads.min(n), "sonar-w");
}

fn next_job() -> Option<core::net::IpAddr> {
    if !running() {
        return None;
    }
    let i = JOB_IDX.fetch_add(1, Ordering::AcqRel) as usize;
    JOBS.lock().get(i).copied()
}

fn job_finished() {
    let done = JOB_DONE.fetch_add(1, Ordering::AcqRel) + 1;
    let total = JOBS.lock().len() as u32;
    set_progress(done, total);
}

fn with_device(ip: core::net::IpAddr, f: impl FnOnce(&mut Device)) {
    let link = util::active_link();
    let mut st = ST.lock();
    if let Some(d) = st.devices.iter_mut().find(|d| d.link == link && d.addresses.iter().any(|a|a.target.ip==ip && a.target.zone.as_ref().map(|z| z == &link).unwrap_or(true))) {
        f(d);
    }
}

// ── Workers ─────────────────────────────────────────────────────────────────

fn ping_worker() {
    while let Some(ip) = next_job() {
        let mut best = u32::MAX;
        let mut checked = false;
        for _ in 0..2 {
            let Some(r) = probe_device(ip,700) else {break};
            checked = true;
            best = best.min(r);
            if r != u32::MAX {
                break;
            }
        }
        with_device(ip, |d| {
            if checked { d.push_sample(best); }
            if best != u32::MAX {
                d.online = true;
                d.last_seen = util::now_ms();
                d.last_date = util::date_label();
            }
        });
        job_finished();
    }
}

fn primary_probeable(ip: core::net::IpAddr) -> bool {
    let now = util::now_ms();
    let link = util::active_link();
    util::is_local_ip(ip) && ST.lock().devices.iter().any(|d| d.ip == ip && d.link == link
        && d.addresses.iter().any(|a| a.target.ip == ip && a.probeable(now) && util::validate_target(&a.target).is_ok()))
}

fn names_worker() {
    let (dns, gw) = {
        let st = ST.lock();
        (st.cfg.dns, st.cfg.gw)
    };
    let servers = if dns == gw { [dns, [0; 4]] } else { [dns, gw] };
    while let Some(ip) = next_job() {
        if !primary_probeable(ip) { job_finished(); continue; }
        let found = match ip { core::net::IpAddr::V4(v4) => names::hostname(v4.octets(), &servers), _ => util::reverse_lookup(ip,900).map(|n|(n,"DNS-PTR")) };
        with_device(ip, |d| {
            if let Some((n, src)) = found {
                d.name = n;
                d.name_src = src;
            }
            d.named = true;
        });
        job_finished();
    }
}

fn ports_worker() {
    while let Some(ip) = next_job() {
        if !primary_probeable(ip) { job_finished(); continue; }
        let mut open = Vec::new();
        for &p in FINGER_PORTS {
            if !running() {
                break;
            }
            if ports::tcp_probe_ip(ip, p, 350) == ports::Probe::Open {
                open.push(p);
            }
        }
        let is_self = ST.lock().devices.iter().any(|d| d.ip == ip && d.is_self);
        // Active OS fingerprint: a few crafted SYNs, same tier as the port scan.
        let evidence = if is_self || !running() { Vec::new() } else { match ip { core::net::IpAddr::V4(ip) => crate::osprobe::active(ip.octets(), &open, &RUN), _ => Vec::new() } };
        // Product identification: front pages of the web interfaces.
        let pages = if is_self || !running() { Vec::new() } else { crate::webid::collect(ip,&open,&RUN) };
        let mut new_kind = None;
        with_device(ip, |d| {
            d.ports = open;
            d.fingerprinted = true;
            if !d.is_self {
                if !pages.is_empty() {
                    d.pages = pages;
                }
                d.refresh_product();
                new_kind = Some(d.kind);
                if !evidence.is_empty() {
                    d.add_evidence(evidence);
                }
            } else {
                d.os = Some(OsInfo {
                    label: String::from("anyOS"),
                    confidence: 95,
                    basis: String::from("dieses Gerät"),
                });
            }
        });
        if let Some(k) = new_kind {
            if k != Kind::Unknown {
                let mut st = ST.lock();
                feed(&mut st, format!("{} erkannt: {}", util::ip_str(&ip), k.label()));
            }
        }
        job_finished();
    }
}

fn live_ping_worker() {
    while let Some(ip) = next_job() {
        let result = probe_device(ip,800);
        let now = util::now_ms();
        let mut st = ST.lock();
        let mut went = None;
        if let Some(d) = st.devices.iter_mut().find(|d| d.ip == ip) {
            let was = d.online;
            if let Some(r) = result {
                d.push_sample(r);
                if r != u32::MAX { d.last_seen = now; d.last_date = util::date_label(); }
            }
            d.online = d.is_self || now.wrapping_sub(d.last_seen) < 12_000;
            if was != d.online {
                went = Some((d.online, d.title()));
            }
        }
        if let Some((on, title)) = went {
            feed(
                &mut st,
                format!(
                    "{} {}",
                    title,
                    if on {
                        "ist wieder online"
                    } else {
                        "ist offline gegangen"
                    }
                ),
            );
        }
        drop(st);
        job_finished();
    }
}

// ── Coordinator ─────────────────────────────────────────────────────────────

fn pending(filter: fn(&Device) -> bool) -> Vec<core::net::IpAddr> {
    ST.lock().devices.iter().filter(|d| filter(d)).map(|d| d.ip).collect()
}

fn coordinator() {
    names::load_oui();
    let cfg = util::net_cfg();
    let cfg6 = util::net_cfg6();
    let link = util::active_link();
    if (cfg.ip == [0;4] && cfg6.link_local == [0;16] && cfg6.global == [0;16]) || !cfg.link {
        let mut st = ST.lock();
        st.cfg = cfg;
        st.phase = Phase::Error;
        st.status = String::from(if cfg.link {
            "Keine IPv4- oder IPv6-Adresse konfiguriert"
        } else {
            "Kein Netzwerk-Link"
        });
        drop(st);
        RUN.store(false, Ordering::Release);
        return;
    }
    // Scan range: the subnet, capped to the /24 around us for big networks.
    let ip = util::ip_u32(&cfg.ip);
    let mask = util::ip_u32(&cfg.mask);
    let (start, count) = if cfg.ip == [0;4] { (0,0) } else if mask == 0 || (!mask) > 1023 {
        ((ip & 0xFFFF_FF00) + 1, 254)
    } else {
        ((ip & mask) + 1, (!mask).saturating_sub(1).max(1))
    };
    // Resolve the gateway identity before loading the network-specific baseline.
    if cfg.ip != [0; 4] && cfg.gw != [0; 4] {
        anyos_std::net::arp_sweep(&cfg.gw, 1);
        util::sleep(250);
    }
    if cfg6.gateway != [0; 16] && running() {
        ping_us(&core::net::IpAddr::V6(cfg6.gateway.into()), next_seq(), 800);
    }
    {
        let key = store::network_key(&cfg);
        let (saved, baseline) = store::devices_in(&cfg, &key);
        let mut st = ST.lock();
        st.devices = saved.into_iter().filter(|d| d.ip != core::net::IpAddr::from(cfg.ip) && d.ip != core::net::IpAddr::V6(cfg6.global.into()) && d.ip != core::net::IpAddr::V6(cfg6.link_local.into())).map(|mut d| { crate::devdata::restore(&mut d); d }).collect();
        st.baseline = baseline;
        st.network_key = key;
        st.cfg = cfg;
        st.range_start = start;
        st.range_count = count;
        let own = if cfg.ip != [0;4] { core::net::IpAddr::from(cfg.ip) } else if cfg6.global != [0;16] { core::net::IpAddr::V6(cfg6.global.into()) } else { core::net::IpAddr::V6(cfg6.link_local.into()) };
        let mut me = Device::new(own, cfg.mac);
        for ip in [cfg6.link_local,cfg6.global].into_iter().filter(|ip| *ip != [0;16]) {
            let target = crate::address::Target { ip: core::net::IpAddr::V6(ip.into()), zone: if ip[0]==0xfe && ip[1]&0xc0==0x80 {Some(me.link.clone())} else {None} };
            if !me.addresses.iter().any(|a| a.target == target) { me.addresses.push(crate::inventory::Address::observed(target,"lokal",&util::date_label(),util::now_ms())); }
        }
        for address in &mut me.addresses { address.online = true; address.source = String::from("lokal"); }
        me.is_self = true;
        me.kind = Kind::ThisDevice;
        me.name = String::from("anyOS (dieses Gerät)");
        me.name_src = "lokal";
        me.named = true;
        me.fingerprinted = true;
        me.rtt_us = 0;
        st.devices.push(me);
        if count > 0 {
            let prefix = util::prefix_len(&cfg.mask);
            feed(&mut st, format!("Scanne {}/{} ({} Adressen)", util::ip_str(&util::u32_ip(ip & mask)), prefix, count));
        }
        if cfg6.link_local != [0; 16] || cfg6.global != [0; 16] {
            feed(&mut st, String::from("IPv6: Nachbar-Cache und Dienstsuche"));
        }
    }

    // Collect the finite neighbor candidates, ARP only when configured.
    if count > 0 {
        set_phase(Phase::Arp, "Sende ARP-Anfragen an lokale IPv4-Adressen…");
        let t0 = util::now_ms();
        arp_sweep_range(2);
        util::sleep(600);
        collect_arp(util::now_ms().wrapping_sub(t0) + 100);
    }
    // Make sure the gateway is present even if it ignored the sweep.
    if cfg.ip != [0; 4] && cfg.gw != [0; 4] && running() {
        let r = ping_us(&cfg.gw, next_seq(), 800);
        if r != u32::MAX {
            let mac = anyos_std::net::arp_table_aged()
                .iter()
                .find(|e| e.ip == cfg.gw)
                .map(|e| e.mac)
                .unwrap_or([0; 6]);
            upsert(cfg.gw, mac);
        }
    }

    collect_ndp();
    // 2. ICMP latency.
    if running() {
        set_phase(Phase::Ping, "Messe Antwortzeiten (ICMP)…");
        run_jobs(pending(|d| !d.is_self), ping_worker, 16);
    }
    // 3. Hostnames.
    if running() {
        set_phase(Phase::Names, "Löse Hostnamen auf (DNS, mDNS, NetBIOS)…");
        run_jobs(pending(|d| d.online && !d.named), names_worker, 12);
    }
    if running() {
        crate::discovery::browse();
    }
    // 4. Service fingerprint.
    if running() {
        set_phase(Phase::Ports, "Prüfe typische Dienste…");
        run_jobs(pending(|d| d.online && !d.fingerprinted), ports_worker, 16);
    }
    {
        let mut st = ST.lock();
        st.finished = util::now_ms();
        let n = st.devices.len();
        let secs = st.finished.wrapping_sub(st.started) / 1000;
        feed(&mut st, format!("Scan abgeschlossen: {} Geräte in {} s", n, secs));
        if running() && !st.baseline {
            for d in &mut st.devices {
                d.trusted = true;
                d.is_new = false;
            }
            st.baseline = true;
            feed(
                &mut st,
                String::from("Erster Scan – Geräte als Ausgangsbestand gespeichert"),
            );
        }
    }

    if running() {
        record_history();
    }
    checkpoint();
    // 5. Live monitor until stopped.
    set_phase(Phase::Live, "Überwache Geräte live");
    ST.lock().progress = 1000;
    // Passive OS fingerprinting listens to SYNs that reach this host. Root only.
    if crate::osprobe::passive_start() {
        feed(&mut ST.lock(), String::from("Passiver OS-Fingerprint aktiv (root)"));
    }
    let mut last_sweep = util::now_ms();
    while running() {
        let current = util::net_cfg();
        let current6 = util::net_cfg6();
        if !current.link || current.mac != cfg.mac || current.ip != cfg.ip || current.mask != cfg.mask || current.gw != cfg.gw
            || util::active_link() != link || current6.link_local != cfg6.link_local || current6.global != cfg6.global || current6.prefix != cfg6.prefix || current6.gateway != cfg6.gateway {
            stop();
            feed(&mut ST.lock(), String::from("Netz geändert – bitte neu scannen"));
            break;
        }
        let round_start = util::now_ms();
        // Refresh ARP for known devices; fresh replies mark them alive even
        // when they drop ICMP (e.g. Windows firewall).
        let known = pending(|d| !d.is_self);
        for ip in &known {
            if let core::net::IpAddr::V4(ip) = ip { if util::is_local(&ip.octets()) && cfg.ip != [0;4] { anyos_std::net::arp_sweep(&ip.octets(), 1); } }
        }
        // Periodically sweep the whole range to find newcomers.
        if util::now_ms().wrapping_sub(last_sweep) > 30_000 {
            if count > 0 { arp_sweep_range(1); }
            if running() {
                crate::discovery::browse();
            }
            checkpoint();
            last_sweep = util::now_ms();
        }
        util::sleep(400);
        collect_arp(util::now_ms().wrapping_sub(round_start) + 50);
        collect_ndp();
        run_jobs(pending(|d| !d.is_self), live_ping_worker, 16);
        // Identify newcomers.
        let unnamed = pending(|d| d.online && !d.named);
        if !unnamed.is_empty() {
            run_jobs(unnamed, names_worker, 8);
        }
        let unknown = pending(|d| d.online && !d.fingerprinted);
        if !unknown.is_empty() {
            run_jobs(unknown, ports_worker, 8);
        }
        for (ip, syn) in crate::osprobe::passive_tick() {
            with_device(ip.into(), |d| d.add_evidence(core::iter::once(syn).collect()));
        }
        {
            let mut st = ST.lock();
            st.rounds += 1;
            st.progress = 1000;
        }
        util::sleep_while(3000, &RUN);
    }
    crate::osprobe::passive_stop();
    checkpoint();
    let mut st = ST.lock();
    if st.phase != Phase::Error {
        st.phase = Phase::Idle;
        st.status = String::from("Gestoppt");
    }
}

static CHECKPOINT: Lock<()> = Lock::new(());
pub fn checkpoint() {
    let _save = CHECKPOINT.lock();
    let (key, devs, baseline) = {
        let st = ST.lock();
        (st.network_key.clone(), st.devices.clone(), st.baseline)
    };
    if !key.is_empty() {
        store::remember_in(&key, &devs, baseline);
    }
}
pub fn edit(ip: core::net::IpAddr, alias: &str, kind: Option<Kind>) {
    with_device(ip, |d| {
        d.alias = alias.chars().filter(|c| !c.is_control()).take(80).collect();
        d.kind_override = kind;
        if !d.is_self {
            d.classify();
        }
    });
    checkpoint();
}
pub fn trust(ip: core::net::IpAddr) {
    with_device(ip, |d| {
        d.trusted = true;
        d.is_new = false;
    });
    checkpoint();
}
pub fn discovered(ip: impl Into<core::net::IpAddr>, name: &str, model: &str, services: &[String]) {
    let ip=ip.into();record_discovery(ip,name,model,services,true);
}
pub fn discovered_from(ip:core::net::IpAddr,source:core::net::IpAddr,name:&str,model:&str,services:&[String]){
    record_discovery(ip,name,model,services,ip==source);
}
fn record_discovery(ip:core::net::IpAddr,name:&str,model:&str,services:&[String],confirmed:bool){
    if !util::is_local_ip(ip) || ip == core::net::IpAddr::from(util::net_cfg().ip)
        || matches!(ip, core::net::IpAddr::V6(ip) if [util::net_cfg6().global, util::net_cfg6().link_local].contains(&ip.octets())) {
        return;
    }
    observe(ip,[0;6],confirmed,0,"Discovery");
    with_device(ip, |d| {
        if !name.is_empty() {
            d.name = name.chars().filter(|c| !c.is_control()).take(120).collect();
            d.name_src = "Discovery";
        }
        if !model.is_empty() {
            d.model = model.chars().filter(|c| !c.is_control()).take(120).collect();
        }
        for svc in services.iter().take(24) {
            if d.services.len() < 24 && !d.services.contains(svc) {
                d.services.push(svc.clone());
            }
        }
        d.refresh_product();
    });
}
pub fn wake_observed(ip: impl Into<core::net::IpAddr>) {
        let ip = ip.into();
    with_device(ip, |d| {
        d.online = true;
        d.last_seen = util::now_ms();
        d.last_date = util::date_label();
    });
}

/// Store the finished discovery in the scan history (summary + device list).
fn record_history() {
    let (summary, detail) = {
        let st = ST.lock();
        let total = st.devices.len();
        let online = st.devices.iter().filter(|d| d.online).count();
        let new = st.devices.iter().filter(|d| d.is_new && !d.is_self).count();
        let secs = st.finished.wrapping_sub(st.started) / 1000;
        let mut devs: Vec<&Device> = st.devices.iter().collect();
        devs.sort_by_key(|d| d.ip);
        let mut detail = String::new();
        for d in devs {
            let name = if !d.alias.is_empty() { d.alias.as_str() } else { d.name.as_str() };
            detail.push_str(&format!(
                "{:<15} {:<7} {}{}{}\n",
                d.address_label(),
                if d.online { "online" } else { "offline" },
                if name.is_empty() { "–" } else { name },
                if d.vendor.is_empty() { String::new() } else { format!(" · {}", d.vendor) },
                if d.is_new && !d.is_self { " · NEU" } else { "" },
            ));
        }
        (format!("{} Geräte, {} online, {} neu · {} s", total, online, new, secs), detail)
    };
    crate::store::activity_add("scan", &util::own_subnet(), &summary, &detail);
}


pub(crate) fn collect_ndp() {
    let cfg = util::net_cfg6();
    for e in anyos_std::net::ndp_table().into_iter().filter(|e|e.interface==1).take(32) {
        let ip = core::net::IpAddr::V6(e.ip.into());
        if e.age_ms > 120_000 || e.ip == cfg.link_local || e.ip == cfg.global || e.mac == [0;6] || e.mac[0]&1 != 0 { continue; }
        if !matches!(ip, core::net::IpAddr::V6(ip) if ip.is_unicast_link_local()) && !util::is_local_ip(ip) { continue; }
        observe(ip, e.mac, false, e.age_ms, "NDP");
    }
}


fn probe_device(primary:core::net::IpAddr,timeout:u32)->Option<u32>{
    let targets:Vec<crate::address::Target>={
        let link=util::active_link();
        let mut st=ST.lock();let Some(d)=st.devices.iter_mut().find(|d|d.ip==primary && d.link==link)else{return None};
        let now=util::now_ms();
        for address in &mut d.addresses {if !address.probeable(now){address.online=false;}}
        d.addresses.iter().filter(|a|a.probeable(now)).map(|a|a.target.clone()).collect()
    };
    let mut best=u32::MAX;let mut checked=false;
    for target in targets {
        if !running(){break;}
        if !util::is_local_ip(target.ip) || util::validate_target(&target).is_err(){continue;}
        if ADDRESS_BUDGET.fetch_update(Ordering::AcqRel,Ordering::Acquire,|left|left.checked_sub(1)).is_err(){break;}
        checked=true;
        let rtt=util::ping_ip(target.ip,next_seq(),timeout);best=best.min(rtt);
        let mut st=ST.lock();if let Some(d)=st.devices.iter_mut().find(|d|d.ip==primary){
            if let Some(a)=d.addresses.iter_mut().find(|a|a.target==target){a.online=rtt!=u32::MAX;if a.online{a.seen_ms=Some(util::now_ms());a.last=util::date_label();}}
        }
    }
    if checked{Some(best)}else{None}
}
