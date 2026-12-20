//! Multi-target port scan: many hosts and whole networks at once.
//!
//! Targets are IPs, ranges (10.0.0.5-40 or 10.0.0.5-10.0.0.40), networks
//! in CIDR notation and host names. The scan runs in phases: resolve
//! names, discover which hosts exist (ARP for the own subnet, ICMP for
//! all), look up host names, then probe every (host, port) pair on a
//! shared worker pool. Ports are interleaved across hosts so no single
//! host gets hammered and results arrive evenly.
//!
//! Rights: normal users may only scan inside their own subnet. Targets
//! outside are refused (IPs) or skipped after resolution (host names).
//! Root may scan anything.

use crate::ports::{self, Probe, PortResult, Proto};
use crate::util::{self, Lock};
use crate::{names, scan};
use crate::port_rules::Options;
use anyos_std::{format, String, Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

pub use crate::targets::MAX_HOSTS;
const MAX_ITEMS: usize = 400_000;

pub const TOP20: &[u16] = &[
    21, 22, 23, 25, 53, 80, 110, 135, 139, 143, 443, 445, 993, 995, 1723, 3306, 3389, 5900, 8080, 8443,
];

#[derive(Clone)]
pub struct Host {
    pub device_id: String,
    pub ip: core::net::IpAddr,
    pub name: String,
    pub name_src: &'static str,
    pub vendor: String,
    pub mac: [u8; 6],
    pub rtt_us: u32,
    /// Answered in any way (ARP, ICMP, TCP RST or open port).
    pub alive: bool,
    pub local: bool,
    /// Local host without ARP reply: not probed.
    pub down: bool,
    pub ports: Vec<PortResult>,
    pub closed: u32,
    pub filtered: u32,
    pub scanned: u32,
    pub found_at: u32,
}

impl Host {
    fn new(ip: core::net::IpAddr) -> Self {
        Host {
            device_id:format!("address:{}",ip),
            ip,
            name: String::new(),
            name_src: "",
            vendor: String::new(),
            mac: [0; 6],
            rtt_us: u32::MAX,
            alive: false,
            local: util::is_local_ip(ip),
            down: false,
            ports: Vec::new(),
            closed: 0,
            filtered: 0,
            scanned: 0,
            found_at: 0,
        }
    }

    pub fn title(&self) -> String {
        if self.name.is_empty() { format!("{}", self.ip) } else { self.name.clone() }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Resolve,
    Discover,
    Names,
    Ports,
    Done,
}

impl Phase {
    pub fn label(self) -> &'static str {
        match self {
            Phase::Idle => "Bereit",
            Phase::Resolve => "Löse Namen auf",
            Phase::Discover => "Suche Hosts",
            Phase::Names => "Ermittle Namen",
            Phase::Ports => "Scanne Ports",
            Phase::Done => "Fertig",
        }
    }
}

pub struct State {
    pub hosts: Vec<Host>,
    pub proto: Proto,
    pub ports_per_host: u32,
    pub total: u32,
    pub scanned: u32,
    pub phase: Phase,
    pub status: String,
    pub error: bool,
    pub started: u32,
    pub finished: u32,
    /// Incremented per scan so the graph can reset its view.
    pub gen: u32,
    pub blocked: u32,
    pub unresolved: u32,
    /// Probes left out because an earlier run already checked the port.
    pub skipped: u32,
}

pub static ST: Lock<State> = Lock::new(State {
    hosts: Vec::new(),
    proto: Proto::Tcp,
    ports_per_host: 0,
    total: 0,
    scanned: 0,
    phase: Phase::Idle,
    status: String::new(),
    error: false,
    started: 0,
    finished: 0,
    gen: 0,
    blocked: 0,
    unresolved: 0,
    skipped: 0,
});

pub static RUN: AtomicBool = AtomicBool::new(false);
static NAMES: Lock<Vec<String>> = Lock::new(Vec::new());
/// (port, is_udp) probes per host, TCP and UDP interleaved.
static PORTS: Lock<Vec<(u16, bool)>> = Lock::new(Vec::new());
/// (host index, port, is_udp) triples, port-major.
static JOBS: Lock<Vec<(u16, u16, bool)>> = Lock::new(Vec::new());
/// Per host: (ip, probe timeout ms).
static TARGETS: Lock<Vec<(core::net::IpAddr, u32)>> = Lock::new(Vec::new());
static OPTIONS: Lock<Options> = Lock::new(Options::DEFAULT);
static UDP_LIMIT: AtomicU32 = AtomicU32::new(ports::UDP_MAX);
static NEXT: AtomicU32 = AtomicU32::new(0);
pub static DELAY: AtomicU32 = AtomicU32::new(0);

fn running() -> bool {
    RUN.load(Ordering::Relaxed)
}

// ── Target parsing ──────────────────────────────────────────────────────────

/// Parse the target list into IPs and host names. Checks rights for
/// literal addresses right away; names are checked after resolution.
pub fn parse_targets(spec: &str) -> Result<(Vec<core::net::IpAddr>, Vec<String>), String> {
    let mut known:Vec<crate::address::Target>=scan::ST.lock().devices.iter().flat_map(|d|d.addresses.iter().filter(|a|a.probeable(util::now_ms())).map(|a|a.target.clone())).collect();
    for e in anyos_std::net::ndp_table().into_iter().filter(|e|e.interface==1&&e.age_ms<120_000){known.push(util::target_for_ip(core::net::IpAddr::V6(e.ip.into())));}
    let (targets,names)=crate::targets::parse_with_known(spec,&known)?;
    let mut ips=Vec::new();
    for target in targets{
        util::validate_target(&target)?;
        if !crate::address::Family::from_u32(util::PORT_FAMILY.load(Ordering::Acquire)).accepts(target.ip){return Err(String::from("Ziel passt nicht zur gewählten Adressfamilie"));}
        util::check_scan_ip(target.ip)?;if !ips.contains(&target.ip){ips.push(target.ip);}
    }
    Ok((ips, names))
}

// ── Control ─────────────────────────────────────────────────────────────────

pub fn start(pool: &mut util::Pool, spec: &str, tcp: Vec<u16>, udp: Vec<u16>, options: Options) -> Result<(), String> {
    if RUN.load(Ordering::Acquire) || pool.busy() {
        return Err(String::from("Scan läuft bereits"));
    }
    let (ips, names) = parse_targets(spec)?;
    let proto = ports::proto_of(&tcp, &udp);
    let ports = ports::interleave(&tcp, &udp);
    if ports.is_empty() {
        return Err(String::from("Keine Ports ausgewählt"));
    }
    let n_hosts = ips.len() + names.len();
    if n_hosts * ports.len() > MAX_ITEMS {
        return Err(format!(
            "{} Hosts × {} Ports sind zu viel – höchstens {} Proben pro Scan",
            n_hosts,
            ports.len(),
            MAX_ITEMS
        ));
    }
    {
        let mut st = ST.lock();
        st.hosts = ips.into_iter().map(Host::new).collect();
        st.proto = proto;
        st.ports_per_host = ports.len() as u32;
        st.total = 0;
        st.scanned = 0;
        st.phase = Phase::Resolve;
        st.status = String::from("Bereite Scan vor…");
        st.error = false;
        st.started = util::now_ms();
        st.finished = 0;
        st.gen = st.gen.wrapping_add(1);
        st.blocked = 0;
        st.unresolved = 0;
        st.skipped = 0;
    }
    *NAMES.lock() = names;
    *PORTS.lock() = ports;
    *OPTIONS.lock() = options;
    ports::syn_reset();
    PAUSE.store(false, Ordering::Release);
    RUN.store(true, Ordering::Release);
    if !pool.spawn(coordinator, "netscan") {
        RUN.store(false, Ordering::Release);
        return Err(String::from("Konnte Scan-Thread nicht starten"));
    }
    Ok(())
}

pub static PAUSE: AtomicBool = AtomicBool::new(false);
static PAUSED_AT: AtomicU32 = AtomicU32::new(0);

pub fn stop() {
    RUN.store(false, Ordering::Release);
    PAUSE.store(false, Ordering::Release);
}

pub fn paused() -> bool {
    PAUSE.load(Ordering::Relaxed)
}

/// Pause: running probes finish, no new ones start.
pub fn pause() {
    if RUN.load(Ordering::Acquire) && !PAUSE.swap(true, Ordering::AcqRel) {
        PAUSED_AT.store(util::now_ms(), Ordering::Release);
    }
}

/// Resume and shift the start time so the pause does not count as scan time.
pub fn resume() {
    if PAUSE.swap(false, Ordering::AcqRel) {
        let d = util::now_ms().wrapping_sub(PAUSED_AT.load(Ordering::Acquire));
        let mut st = ST.lock();
        if st.started != 0 { st.started = st.started.wrapping_add(d); }
    }
}

fn set_phase(phase: Phase, status: String) {
    let mut st = ST.lock();
    st.phase = phase;
    st.status = status;
}

fn coordinator() {
    // 1. Host names → addresses (rights are checked per resolved address).
    let names = core::mem::take(&mut *NAMES.lock());
    if !names.is_empty() {
        set_phase(Phase::Resolve, format!("Löse {} Namen auf…", names.len()));
    }
    for n in names {
        if !running() {
            break;
        }
        let family=crate::address::Family::from_u32(util::PORT_FAMILY.load(Ordering::Acquire));
        let candidates=if family==crate::address::Family::Auto{util::resolve_all_targets(&n)}else{util::resolve_family(&n,family).ok().into_iter().collect()};
        if candidates.is_empty() { ST.lock().unresolved += 1; }
        for target in candidates {
            let ip = target.ip;
            if util::check_scan_ip(ip).is_err() { ST.lock().blocked += 1; continue; }
            let mut st = ST.lock();
            if let Some(h) = st.hosts.iter_mut().find(|h| h.ip == ip) {
                h.name = n.clone(); h.name_src = "Eingabe";
            } else if st.hosts.len() < MAX_HOSTS {
                let mut h = Host::new(ip); h.name = n.clone(); h.name_src = "Eingabe"; st.hosts.push(h);
            } else {
                st.error=true;st.status=format!("Mehr als {} aufgelöste Adressen; Scan nicht gestartet",MAX_HOSTS);st.phase=Phase::Done;st.finished=util::now_ms();RUN.store(false,Ordering::Release);return;
            }
        }
    }
    {
        let mut st = ST.lock();
        st.hosts.sort_by_key(|h| h.ip);
        st.hosts.truncate(MAX_HOSTS);
        // What the sonar already knows about these hosts.
        let devs = scan::ST.lock().devices.clone();
        for h in st.hosts.iter_mut() {
            if let Some(d) = devs.iter().find(|d| (d.ip == h.ip || d.addresses.iter().any(|a|a.target.ip == h.ip))) {
                h.device_id=d.device_id.clone();
                h.mac = d.mac;
                h.vendor = d.vendor.clone();
                if h.name.is_empty() && (!d.alias.is_empty() || !d.name.is_empty()) {
                    h.name = if d.alias.is_empty() {d.name.clone()} else {d.alias.clone()};
                    h.name_src = d.name_src;
                }
            }
        }
    }

    if ST.lock().hosts.len().saturating_mul(PORTS.lock().len())>MAX_ITEMS{
        let mut st=ST.lock();st.error=true;st.status=format!("Aufgelöste Ziele überschreiten das Limit von {} Proben",MAX_ITEMS);st.phase=Phase::Done;st.finished=util::now_ms();RUN.store(false,Ordering::Release);return;
    }
    // 2. Discovery: ARP for local hosts, ICMP for everyone.
    if running() {
        discover();
    }
    {
        let mut st=ST.lock();let devs=scan::ST.lock().devices.clone();
        for h in &mut st.hosts {
            if h.local && h.mac!=[0;6] && h.mac[0]&1==0 {
                h.device_id=devs.iter().find(|d|d.mac==h.mac && d.link==util::active_link()).map(|d|d.device_id.clone()).unwrap_or_else(||format!("neighbor:{}:{}",util::active_link(),util::mac_str(&h.mac)));
            }
        }
    }
    // 3. Names for hosts that answered.
    if running() {
        lookup_names();
    }
    // 4. Ports.
    if running() {
        scan_ports();
    }

    let mut st = ST.lock();
    st.finished = util::now_ms();
    let alive = st.hosts.iter().filter(|h| h.alive).count();
    let open: usize = st.hosts.iter().map(|h| h.ports.len()).sum();
    let stopped = !RUN.load(Ordering::Acquire);
    let mut msg = format!(
        "{} – {} {} aktiv, {} {}",
        if stopped { "Abgebrochen" } else { "Fertig" },
        alive,
        if alive == 1 { "Host" } else { "Hosts" },
        open,
        if open == 1 { "offener Port" } else { "offene Ports" }
    );
    msg.push_str(&ports::syn_note());
    if st.blocked > 0 {
        msg.push_str(&format!(" · {} außerhalb des Netzes übersprungen (nur root)", st.blocked));
    }
    if st.unresolved > 0 {
        msg.push_str(&format!(" · {} Namen nicht auflösbar", st.unresolved));
    }
    if st.skipped > 0 {
        msg.push_str(&format!(" · {} Proben übersprungen (schon geprüft)", st.skipped));
    }
    if !st.error { st.status = msg; }
    st.phase = Phase::Done;
    for h in st.hosts.iter_mut() {
        h.ports.sort_by_key(|p| (p.port, p.proto == Proto::Udp));
    }
    drop(st);
    RUN.store(false, Ordering::Release);
}

// ── Discovery ───────────────────────────────────────────────────────────────

static DISC_DONE: AtomicU32 = AtomicU32::new(0);

fn discover() {
    let list: Vec<(core::net::IpAddr, bool)> = ST.lock().hosts.iter().map(|h| (h.ip, h.local)).collect();
    set_phase(Phase::Discover, format!("Suche aktive Hosts unter {} Adressen…", list.len()));
    let own = util::net_cfg().ip;
    // Only IPv4 participates in ARP. IPv6 candidates are explicit addresses;
    // never sweep their prefix or infer absence from a missing NDP entry.
    let v4: Vec<[u8; 4]> = list.iter().filter_map(|(ip, local)| match ip {
        core::net::IpAddr::V4(ip) if *local => Some(ip.octets()), _ => None,
    }).collect();
    let mut i = 0;
    while i < v4.len() && running() {
        let start = util::ip_u32(&v4[i]);
        let mut n = 1;
        while i+n < v4.len() && start.checked_add(n as u32) == Some(util::ip_u32(&v4[i+n])) && n < 32 { n += 1; }
        anyos_std::net::arp_sweep(&v4[i], n as u32);
        i += n; util::sleep(8);
    }
    // ICMP in parallel (also gives the latency for the graph).
    *TARGETS.lock() = list.iter().map(|(ip, local)| (*ip, if *local { 700 } else { 1200 })).collect();
    NEXT.store(0, Ordering::Release);
    DISC_DONE.store(0, Ordering::Release);
    util::run_parallel(ping_worker, 24.min(list.len().max(1)), "netscan-p");
    // ARP answers decide for local hosts.
    util::sleep(150);
    let arp = anyos_std::net::arp_table_aged();
    let ndp = anyos_std::net::ndp_table();
    let mut cfg6 = [0; 80]; anyos_std::net::get_ipv6_config(&mut cfg6);
    let mut own6 = [0; 16]; own6.copy_from_slice(&cfg6[16..32]);
    let now = util::now_ms();
    let mut st = ST.lock();
    for h in st.hosts.iter_mut() {
        if h.ip == core::net::IpAddr::from(own) || (own6 != [0; 16] && h.ip == core::net::IpAddr::V6(own6.into())) {
            h.alive = true;
            h.found_at = now;
            if h.name.is_empty() {
                h.name = String::from("Dieser Rechner");
                h.name_src = "anyOS";
            }
            continue;
        }
        if let core::net::IpAddr::V6(ip) = h.ip {
            if let Some(entry) = ndp.iter().find(|e| e.ip == ip.octets() && e.mac != [0; 6] && e.mac[0] & 1 == 0) {
                h.mac = entry.mac; h.vendor = names::vendor(&entry.mac);
            }
        }
        if !h.local {
            continue;
        }
        if let Some(e) = arp.iter().find(|e| core::net::IpAddr::from(e.ip) == h.ip && e.age_ms < 30_000 && e.mac != [0; 6] && e.mac != [0xFF; 6]) {
            if !h.alive {
                h.alive = true;
                h.found_at = now;
            }
            if h.mac == [0; 6] {
                h.mac = e.mac;
                h.vendor = names::vendor(&e.mac);
            }
        }
        if !h.alive && matches!(h.ip, core::net::IpAddr::V4(ip) if !ip.is_loopback()) {
            h.down = true;
        }
    }
}

fn ping_worker() {
    let mut seq = 0u16;
    loop {
        if !running() {
            return;
        }
        let i = NEXT.fetch_add(1, Ordering::AcqRel) as usize;
        let Some((ip, timeout)) = TARGETS.lock().get(i).copied() else { return };
        seq = seq.wrapping_add(1);
        let rtt = util::ping_ip(ip, 20000 + (i as u16 % 9000) + seq % 7, timeout);
        let done = DISC_DONE.fetch_add(1, Ordering::AcqRel) + 1;
        let mut st = ST.lock();
        let total = st.hosts.len();
        if let Some(h) = st.hosts.iter_mut().find(|h| h.ip == ip) {
            if rtt != u32::MAX {
                h.rtt_us = rtt;
                if !h.alive {
                    h.alive = true;
                    h.found_at = util::now_ms();
                }
            }
        }
        if done as usize % 8 == 0 || done as usize == total {
            let alive = st.hosts.iter().filter(|h| h.alive).count();
            st.status = format!("Suche aktive Hosts… {} / {} geprüft, {} antworten", done, total, alive);
        }
    }
}

// ── Names ───────────────────────────────────────────────────────────────────

fn lookup_names() {
    let list: Vec<(core::net::IpAddr, u32)> = ST.lock().hosts.iter().filter(|h| h.alive && h.name.is_empty()).map(|h| (h.ip, 0)).collect();
    if list.is_empty() {
        return;
    }
    set_phase(Phase::Names, format!("Ermittle Namen von {} Hosts…", list.len()));
    *TARGETS.lock() = list;
    NEXT.store(0, Ordering::Release);
    // Drop the target lock before joining workers which also acquire it.
    let count = TARGETS.lock().len();
    util::run_parallel(name_worker, 8.min(count), "netscan-n");
}

fn name_worker() {
    let cfg = util::net_cfg();
    let servers = [cfg.dns, cfg.gw];
    loop {
        if !running() {
            return;
        }
        let i = NEXT.fetch_add(1, Ordering::AcqRel) as usize;
        let Some((ip, _)) = TARGETS.lock().get(i).copied() else { return };
        let name = match ip {
            core::net::IpAddr::V4(ip) => names::hostname(ip.octets(), &servers),
            core::net::IpAddr::V6(_) => dns_name(ip).map(|n| (n, "DNS-PTR")),
        };
        if let Some((n, src)) = name {
            let mut st = ST.lock();
            if let Some(h) = st.hosts.iter_mut().find(|h| h.ip == ip) {
                if h.name.is_empty() {
                    h.name = n;
                    h.name_src = src;
                }
            }
        }
    }
}

// ── Ports ───────────────────────────────────────────────────────────────────

fn scan_ports() {
    let ports = PORTS.lock().clone();
    // TARGETS is indexed like ST.hosts (which no longer changes order).
    let (targets, live, proto): (Vec<(core::net::IpAddr, u32)>, Vec<u16>, Proto) = {
        let st = ST.lock();
        (
            st.hosts.iter().map(|h| (h.ip, OPTIONS.lock().timeout)).collect(),
            st.hosts.iter().enumerate().filter(|(_, h)| !h.down).map(|(i, _)| i as u16).collect(),
            st.proto,
        )
    };
    let options = *OPTIONS.lock();
    DELAY.store(options.delay_ms, Ordering::Release);
    for &hi in &live {
        crate::port_history::begin_scan(targets[hi as usize].0);
    }
    // Round trip: port by port across all hosts, never all ports of one host
    // in a row. External hosts skip ports that an earlier run already checked.
    let mut jobs = Vec::with_capacity(live.len() * ports.len());
    let mut skipped = 0u32;
    for &(p, udp) in &ports {
        for &hi in &live {
            let ip = targets[hi as usize].0;
            if !options.rescan && !util::is_local_ip(ip) && crate::port_history::checked(ip, p, udp) {
                skipped += 1;
                continue;
            }
            jobs.push((hi, p, udp));
        }
    }
    {
        let mut st = ST.lock();
        st.skipped = skipped;
        st.total = jobs.len() as u32;
        st.scanned = 0;
        st.phase = Phase::Ports;
        st.status = format!(
            "Scanne {} {} auf {} {}…",
            ports.len(),
            if ports.len() == 1 { "Port" } else { "Ports" },
            live.len(),
            if live.len() == 1 { "Host" } else { "Hosts" }
        );
    }
    if jobs.len() > MAX_ITEMS {
        let mut st = ST.lock(); st.error = true;
        st.status = format!("Aufgelöste Adressen ergeben zu viele Proben (höchstens {})", MAX_ITEMS);
        return;
    }
    let n = jobs.len();
    *TARGETS.lock() = targets;
    *JOBS.lock() = jobs;
    NEXT.store(0, Ordering::Release);
    if n == 0 {
        return;
    }
    let parallel = OPTIONS.lock().parallel;
    let threads = if proto == Proto::Udp { parallel.min(ports::UDP_MAX as usize) } else { parallel };
    UDP_LIMIT.store(parallel.min(ports::UDP_MAX as usize) as u32, Ordering::Release);
    util::run_parallel(worker, threads.min(n), "netscan-w");
}

fn next_job() -> Option<(usize, core::net::IpAddr, u32, u16, bool)> {
    if !running() {
        return None;
    }
    util::wait_while_paused(&PAUSE, &RUN);
    if !running() {
        return None;
    }
    let i = NEXT.fetch_add(1, Ordering::AcqRel) as usize;
    let (hi, port, udp) = JOBS.lock().get(i).copied()?;
    let (ip, timeout) = TARGETS.lock().get(hi as usize).copied()?;
    // Slow scan: pause before each probe, but stay stoppable.
    let delay = DELAY.load(Ordering::Acquire);
    if delay > 0 {
        util::sleep_while(delay, &RUN);
        if !running() {
            return None;
        }
    }
    Some((hi as usize, ip, timeout, port, udp))
}

fn record(hi: usize, f: impl FnOnce(&mut Host)) {
    let mut st = ST.lock();
    st.scanned += 1;
    if let Some(h) = st.hosts.get_mut(hi) {
        h.scanned += 1;
        f(h);
    }
}

fn worker() {
    while let Some((hi, ip, timeout, port, udp)) = next_job() {
        if udp {
            if !ports::udp_acquire(&RUN, UDP_LIMIT.load(Ordering::Acquire)) {
                return;
            }
            udp_one(hi, ip, port);
            ports::udp_release();
        } else {
            tcp_one(hi, ip, timeout, port);
        }
    }
}

fn tcp_one(hi: usize, ip: core::net::IpAddr, timeout: u32, port: u16) {
    {
        let t0 = util::now_ms();
        let r = ports::tcp_probe_ip(ip, port, timeout);
        let elapsed_ms = util::now_ms().wrapping_sub(t0);
        // Remember the finding right away, before the (slower) banner grab.
        crate::port_history::record(ip, port, false, ports::to_state(r), ports::service_name(port, Proto::Tcp), "");
        let info = if r == Probe::Open && running() { Some(ports::grab_detail_ip(ip, port)) } else { None };
        if let Some((service, banner, _)) = &info {
            crate::port_history::set_info(ip, port, false, service, banner);
        }
        record(hi, |h| {
            let now = util::now_ms();
            match r {
                Probe::Open => {
                    let (service, banner, raw) = info.unwrap_or_default();
                    h.ports.push(PortResult { address:ip, port, proto: Proto::Tcp, service, banner, raw, elapsed_ms, found_at: now });
                }
                Probe::Closed => h.closed += 1,
                Probe::Filtered => h.filtered += 1,
            }
            if r != Probe::Filtered && !h.alive {
                h.alive = true;
                h.found_at = now;
            }
        });
    }
}

fn udp_one(hi: usize, ip: core::net::IpAddr, port: u16) {
    {
        let t0 = util::now_ms();
        let r = ports::udp_probe_ip(ip, port);
        let elapsed_ms = util::now_ms().wrapping_sub(t0);
        crate::port_history::record(
            ip,
            port,
            true,
            if r.is_some() { crate::port_log::State::Open } else { crate::port_log::State::Filtered },
            ports::service_name(port, Proto::Udp),
            r.as_deref().unwrap_or(""),
        );
        record(hi, |h| match r {
            Some(info) => {
                let now = util::now_ms();
                h.ports.push(PortResult {
                    address:ip,
                    port,
                    proto: Proto::Udp,
                    service: String::from(ports::service_name(port, Proto::Udp)),
                    raw: String::from("UDP-Protokollzusammenfassung; Rohpaket wird nicht aufbewahrt."),
                    elapsed_ms,
                    banner: info,
                    found_at: now,
                });
                if !h.alive {
                    h.alive = true;
                    h.found_at = now;
                }
            }
            None => h.filtered += 1,
        });
    }
}

fn dns_name(ip: core::net::IpAddr) -> Option<String> {
    let cfg = util::net_cfg();
    let mut v6 = [0; 80]; anyos_std::net::get_ipv6_config(&mut v6);
    let mut dns6 = [0; 16]; dns6.copy_from_slice(&v6[51..67]);
    let server = if cfg.dns != [0; 4] { core::net::IpAddr::from(cfg.dns) }
        else { core::net::IpAddr::V6(dns6.into()) };
    let answer = crate::dns::query_ip(server, &format!("{}", ip), crate::dns::T_PTR, 900).ok()?;
    answer.records.iter().find(|r| r.rtype == crate::dns::T_PTR && r.section == 0).map(|r| r.data.clone())
}


/// Display grouping only. Original per-address results remain in ST.
pub fn grouped(hosts:&[Host])->Vec<Host>{
    let mut out:Vec<Host>=Vec::new();
    for h in hosts {
        if let Some(group)=out.iter_mut().find(|g|g.device_id==h.device_id){
            group.ports.extend(h.ports.iter().cloned());group.alive|=h.alive;group.down&=h.down;
            group.scanned+=h.scanned;group.closed+=h.closed;group.filtered+=h.filtered;
            group.rtt_us=group.rtt_us.min(h.rtt_us);
        }else{out.push(h.clone());}
    }
    out
}
