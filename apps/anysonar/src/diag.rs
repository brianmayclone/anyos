//! Classic diagnostics: continuous ping monitor, traceroute, DNS lookups
//! against selectable servers, and interface/public-IP information.

use crate::util::{self, Lock};
use crate::{dns, store};
use anyos_std::{format, String, Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

// ── Ping monitor ────────────────────────────────────────────────────────────

pub use crate::diag_stats::{Role, Sample, Stats, GAP, LOST};
use crate::diag_stats as stats;

/// Up to four targets are pinged side by side.
pub const MAX_TARGETS: usize = 8;
/// Samples kept per target (1 h at 250 ms is 14400).
pub const PING_KEEP: usize = 16_000;
const PING_TRIM: usize = 1_000;
pub const WINDOWS: [(&str, u32); 5] = [("1 min", 60_000), ("5 min", 300_000), ("10 min", 600_000), ("30 min", 1_800_000), ("1 h", 3_600_000)];

pub struct PingState {
    pub target: String,
    pub ip: core::net::IpAddr,
    /// Newest last; `at` counts from `started`.
    pub samples: Vec<Sample>,
    pub sent: u32,
    pub recv: u32,
    pub status: String,
    pub error: bool,
    pub started: u32,
    /// (sent, window, stats): recomputed only when a sample arrived.
    cache: Option<(u32, u32, Stats)>,
}

impl PingState {
    const fn new() -> Self {
        PingState { target: String::new(), ip: crate::address::UNRESOLVED, samples: Vec::new(), sent: 0, recv: 0,
            status: String::new(), error: false, started: 0, cache: None }
    }
    fn elapsed(&self) -> u32 { util::now_ms().wrapping_sub(self.started) }
    fn stats(&mut self, window: u32) -> Stats {
        if let Some((sent, w, st)) = self.cache {
            if sent == self.sent && w == window { return st; }
        }
        let st = stats::window_stats(&self.samples, self.elapsed(), window);
        self.cache = Some((self.sent, window, st));
        st
    }
}

pub static PINGS: Lock<Vec<PingState>> = Lock::new(Vec::new());
pub static PING_RUN: AtomicBool = AtomicBool::new(false);
pub static PING_INTERVAL: AtomicU32 = AtomicU32::new(1000);
static PING_SEQ: AtomicU32 = AtomicU32::new(0);
static PING_CLAIM: AtomicU32 = AtomicU32::new(0);
static PING_ACTIVE: AtomicU32 = AtomicU32::new(0);

/// Splits "a, b;c" into at most `MAX_TARGETS` distinct targets.
pub fn parse_targets(text: &str) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for t in text.split(|c: char| c == ',' || c == ';' || c.is_whitespace()).filter(|t| !t.is_empty()) {
        if t.len() > 253 { return Err(String::from("Ziel zu lang")); }
        if out.iter().any(|o| o.eq_ignore_ascii_case(t)) { continue; }
        if out.len() == MAX_TARGETS {
            return Err(format!("Höchstens {} Ziele gleichzeitig", MAX_TARGETS));
        }
        out.push(String::from(t));
    }
    if out.is_empty() { Err(String::from("Bitte IP oder Domain eingeben")) } else { Ok(out) }
}

pub fn ping_start(pool: &mut util::Pool, targets: &str, interval: u32) -> Result<(), String> {
    if PING_RUN.load(Ordering::Acquire) || pool.busy() {
        return Err(String::from("Ping läuft bereits"));
    }
    let list = parse_targets(targets)?;
    let now = util::now_ms();
    {
        let mut all = PINGS.lock();
        all.clear();
        for t in &list {
            let mut st = PingState::new();
            st.target = t.clone();
            st.started = now;
            st.status = String::from("Löse Ziel auf…");
            all.push(st);
        }
    }
    PING_INTERVAL.store(interval, Ordering::Relaxed);
    PING_CLAIM.store(0, Ordering::Relaxed);
    PING_ACTIVE.store(list.len() as u32, Ordering::Release);
    PING_RUN.store(true, Ordering::Release);
    for i in 0..list.len() {
        if !pool.spawn(ping_thread, "pingmon") {
            // The targets that never got a thread are marked failed.
            let mut all = PINGS.lock();
            for st in all.iter_mut().skip(i) {
                st.status = String::from("Thread-Start fehlgeschlagen");
                st.error = true;
            }
            let missing = (list.len() - i) as u32;
            drop(all);
            if PING_ACTIVE.fetch_sub(missing, Ordering::AcqRel) == missing {
                PING_RUN.store(false, Ordering::Release);
                return Err(String::from("Thread-Start fehlgeschlagen"));
            }
            break;
        }
    }
    Ok(())
}

pub fn ping_stop() {
    PING_RUN.store(false, Ordering::Release);
}

fn ping_finish(idx: usize, status: Option<String>) {
    {
        let mut all = PINGS.lock();
        if let Some(st) = all.get_mut(idx) {
            match status {
                Some(s) => { st.status = s; st.error = true; }
                None => st.status = String::from("Gestoppt"),
            }
        }
    }
    if PING_ACTIVE.fetch_sub(1, Ordering::AcqRel) == 1 {
        PING_RUN.store(false, Ordering::Release);
        record_ping_runs();
    }
}

/// Store one history entry per target that got at least one probe out.
fn record_ping_runs() {
    let runs: Vec<(String, String, String)> = {
        let mut all = PINGS.lock();
        all.iter_mut().filter(|st| st.sent > 0).map(|st| {
            let s = st.stats(0);
            let lost = st.sent - st.recv;
            let (loss_i, loss_f) = (lost * 1000 / st.sent / 10, lost * 1000 / st.sent % 10);
            let secs = st.samples.last().map(|x| x.at / 1000).unwrap_or(0);
            let summary = format!("{} Pakete · {}.{}% Verlust · Median {}", st.sent, loss_i, loss_f, util::fmt_us(s.median));
            let land = crate::geo::code(st.ip).map(|c| format!(" · {}", c)).unwrap_or_default();
            let detail = format!(
                "Ziel:    {} ({}){}\nDauer:   {} s\nGesendet {} · Empfangen {} · Verloren {}\nMin {} · Ø {} · Median {}\nP95 {} · Max {} · Jitter {}\n",
                st.target, st.ip, land, secs, st.sent, st.recv, lost,
                util::fmt_us(s.min), util::fmt_us(s.avg), util::fmt_us(s.median),
                util::fmt_us(s.p95), util::fmt_us(s.max), util::fmt_us(s.jitter));
            (st.target.clone(), summary, detail)
        }).collect()
    };
    for (target, summary, detail) in runs {
        store::activity_add("ping", &target, &summary, &detail);
    }
}

fn ping_thread() {
    let idx = PING_CLAIM.fetch_add(1, Ordering::AcqRel) as usize;
    let Some(target) = PINGS.lock().get(idx).map(|s| s.target.clone()) else {
        PING_ACTIVE.fetch_sub(1, Ordering::AcqRel);
        return;
    };
    let ip = match util::resolve_family(&target,crate::address::Family::from_u32(util::PING_FAMILY.load(Ordering::Acquire))) {
        Ok(t) => t.ip,
        Err(e) => { ping_finish(idx, Some(e)); return; }
    };
    if let Some(st) = PINGS.lock().get_mut(idx) {
        st.ip = ip;
        st.status = format!("Pinge {} …", ip);
    }
    while PING_RUN.load(Ordering::Acquire) {
        let t0 = util::now_ms();
        let interval = PING_INTERVAL.load(Ordering::Relaxed);
        let seq = (20000 + PING_SEQ.fetch_add(1, Ordering::Relaxed) % 18000) as u16;
        let r = util::ping_ip(ip, seq, 2000.min(interval.max(500) * 2));
        {
            let mut all = PINGS.lock();
            let Some(st) = all.get_mut(idx) else { break };
            st.sent += 1;
            if r != LOST { st.recv += 1; }
            let at = t0.wrapping_sub(st.started);
            st.samples.push(Sample { at, rtt: r });
            if st.samples.len() > PING_KEEP {
                st.samples.drain(..PING_TRIM);
            }
        }
        let spent = util::now_ms().wrapping_sub(t0);
        if spent < interval {
            util::sleep_while(interval - spent, &PING_RUN);
        }
    }
    ping_finish(idx, None);
}

/// Everything the page needs about one target for a time window.
pub struct PingView {
    pub target: String,
    pub ip: core::net::IpAddr,
    pub status: String,
    pub error: bool,
    pub stats: Stats,
    /// Newest sample, `None` before the first one.
    pub last: Option<u32>,
    /// Chart series for the sparkline (oldest first, gaps removed).
    pub spark: Vec<u32>,
}

pub fn ping_views(window: u32, spark_cols: usize) -> Vec<PingView> {
    let interval = PING_INTERVAL.load(Ordering::Relaxed);
    let mut all = PINGS.lock();
    let mut out = Vec::with_capacity(all.len());
    for st in all.iter_mut() {
        let stats = st.stats(window);
        let now = st.elapsed();
        let spark: Vec<u32> = stats::chart_series(&st.samples, now, window, spark_cols, interval)
            .into_iter().filter(|&v| v != GAP).collect();
        out.push(PingView { target: st.target.clone(), ip: st.ip, status: st.status.clone(), error: st.error,
            stats, last: st.samples.last().map(|s| s.rtt), spark });
    }
    out
}

/// Chart series of one target (see `diag_stats::chart_series`).
pub fn ping_series(idx: usize, window: u32, cols: usize) -> Vec<u32> {
    let interval = PING_INTERVAL.load(Ordering::Relaxed);
    let all = PINGS.lock();
    match all.get(idx) {
        Some(st) => stats::chart_series(&st.samples, st.elapsed(), window, cols, interval),
        None => Vec::new(),
    }
}

// ── Traceroute ──────────────────────────────────────────────────────────────

pub const MAX_HOPS: u8 = 30;
/// Hops probed at the same time.
const TRACE_WORKERS: usize = 4;
/// Stop after this many silent hops behind the last answering one.
const TRACE_SILENT_LIMIT: u32 = 6;

#[derive(Clone)]
pub struct Hop {
    pub ttl: u8,
    pub ip: Option<core::net::IpAddr>,
    pub rtts: [u32; 3],
    pub name: String,
    pub unreachable: bool,
    /// This hop answered as the destination for the probe transport.
    pub is_target: bool,
    pub at: u32,
}

impl Hop {
    pub fn avg(&self) -> u32 {
        let ok: Vec<u32> = self.rtts.iter().copied().filter(|&r| r != LOST).collect();
        if ok.is_empty() { LOST } else { ok.iter().sum::<u32>() / ok.len() as u32 }
    }
    pub fn median(&self) -> u32 { stats::hop_median(&self.rtts) }
    pub fn spread(&self) -> u32 { stats::hop_spread(&self.rtts) }
    pub fn role(&self, gateway: [u8; 4]) -> Role {
        match self.ip {
            Some(core::net::IpAddr::V4(ip))=>stats::classify(Some(ip.octets()),gateway,self.is_target),
            Some(core::net::IpAddr::V6(ip))=>{
                if self.is_target {Role::Target}
                else if ip.octets()==util::net_cfg6().gateway {Role::Gateway}
                else if ip.is_unicast_link_local(){Role::LinkLocal}
                else if ip.is_unique_local()||ip.is_loopback(){Role::Local}else{Role::Internet}
            },None=>Role::Silent,
        }
    }
}

pub struct TraceState {
    pub target: String,
    pub ip: core::net::IpAddr,
    /// Sorted by TTL.
    pub hops: Vec<Hop>,
    pub reached: bool,
    pub status: String,
    pub error: bool,
    pub current_ttl: u8,
    pub started: u32,
}

pub static TRACE: Lock<TraceState> = Lock::new(TraceState {
    target: String::new(),
    ip: crate::address::UNRESOLVED,
    hops: Vec::new(),
    reached: false,
    status: String::new(),
    error: false,
    current_ttl: 0,
    started: 0,
});
pub static TRACE_RUN: AtomicBool = AtomicBool::new(false);
static TRACE_SEQ: AtomicU32 = AtomicU32::new(0);
/// Next TTL to hand out.
static TRACE_NEXT: AtomicU32 = AtomicU32::new(1);
/// Highest TTL that answered.
static TRACE_LAST: AtomicU32 = AtomicU32::new(0);
/// Lowest TTL that reached the destination (`u32::MAX` = none yet).
static TRACE_REACHED: AtomicU32 = AtomicU32::new(u32::MAX);
static TRACE_INFLIGHT: AtomicU32 = AtomicU32::new(0);

pub fn trace_start(pool: &mut util::Pool, target: &str) -> Result<(), String> {
    if TRACE_RUN.load(Ordering::Acquire) || pool.busy() {
        return Err(String::from("Traceroute läuft bereits"));
    }
    if target.trim().is_empty() {
        return Err(String::from("Bitte Zielserver eingeben"));
    }
    {
        let mut st = TRACE.lock();
        st.target = String::from(target.trim());
        st.ip = crate::address::UNRESOLVED;
        st.hops.clear();
        st.reached = false;
        st.error = false;
        st.current_ttl = 0;
        st.started = util::now_ms();
        st.status = String::from("Löse Ziel auf…");
    }
    TRACE_RUN.store(true, Ordering::Release);
    if !pool.spawn(trace_thread, "traceroute") {
        TRACE_RUN.store(false, Ordering::Release);
        return Err(String::from("Thread-Start fehlgeschlagen"));
    }
    Ok(())
}

pub fn trace_stop() {
    TRACE_RUN.store(false, Ordering::Release);
}

fn trace_thread() {
    let target = TRACE.lock().target.clone();
    let resolved=util::resolve_target(&target);
    let ip=match resolved {Ok(t)=>t.ip,Err(e)=>{
        let mut st = TRACE.lock();
        st.status=e;
        st.error = true;
        TRACE_RUN.store(false, Ordering::Release);
        return;
    }};
    {
        let mut st = TRACE.lock();
        st.ip = ip;
        st.status = format!("Verfolge Route zu {} …", util::ip_str(&ip));
    }
    TRACE_NEXT.store(1, Ordering::Release);
    TRACE_LAST.store(0, Ordering::Release);
    TRACE_REACHED.store(u32::MAX, Ordering::Release);
    TRACE_INFLIGHT.store(0, Ordering::Release);
    util::run_parallel(trace_worker, TRACE_WORKERS, "traceprobe");

    let mut st = TRACE.lock();
    let reached = TRACE_REACHED.load(Ordering::Acquire);
    if reached != u32::MAX {
        st.hops.retain(|h| h.ttl as u32 <= reached);
        st.reached = true;
    }
    let n = st.hops.len();
    st.status = if st.reached {
        format!("Ziel nach {} {} erreicht", n, if n == 1 { "Hop" } else { "Hops" })
    } else if !TRACE_RUN.load(Ordering::Acquire) {
        String::from("Abgebrochen")
    } else {
        format!("Ziel nicht erreicht ({} {} geprüft)", n, if n == 1 { "Hop" } else { "Hops" })
    };
    let (summary, detail) = (st.status.clone(), trace_report(&st));
    drop(st);
    TRACE_RUN.store(false, Ordering::Release);
    if n > 0 {
        store::activity_add("trace", &target, &summary, &detail);
    }
}

fn trace_report(st: &TraceState) -> String {
    let mut out = format!("Ziel: {} ({})\n\n", st.target, util::ip_str(&st.ip));
    let hop_in: Vec<crate::geo::HopIn> = st.hops.iter().map(|h| crate::geo::HopIn { ip: h.ip, name: &h.name, rtt: h.rtts.iter().copied().filter(|&r| r != LOST).min() }).collect();
    let located = crate::geo::locate_route(&hop_in);
    for (h, loc) in st.hops.iter().zip(&located) {
        let ip = match h.ip { Some(ip) => util::ip_str(&ip), None => String::from("*") };
        let op = h.ip.and_then(crate::geo::asn).map(|a| format!("AS{} {}", a.asn, a.name)).unwrap_or_default();
        // Located hops: country of the place, then "City, Region" (≈ = DB-IP estimate).
        let (cc, place) = match loc {
            Some(l) => (
                String::from(core::str::from_utf8(&l.place.cc).unwrap_or("  ")),
                format!("  {}{}", if l.src == crate::geo_city::Src::Dbip { "≈" } else { "" }, l.place.label()),
            ),
            None => (h.ip.and_then(crate::geo::code).unwrap_or_else(|| String::from("  ")), String::new()),
        };
        out.push_str(&format!("{:>2}  {:<15} {}  {:>9}  {}  {}{}\n", h.ttl, ip, cc, util::fmt_us(h.avg()), h.name, op, place));
    }
    out
}

/// One worker: takes the next TTL, collects three samples, publishes the hop.
fn trace_worker() {
    let ip = TRACE.lock().ip;
    let transports: &[u8] = if ip.is_ipv4() {
        &[
            anyos_std::net::TRACE_ICMP,
            anyos_std::net::TRACE_UDP,
            anyos_std::net::TRACE_TCP_443,
        ]
    } else {
        &[anyos_std::net::TRACE_ICMP]
    };
    while TRACE_RUN.load(Ordering::Acquire) {
        let ttl = TRACE_NEXT.load(Ordering::Acquire);
        if ttl > MAX_HOPS as u32 || ttl > TRACE_REACHED.load(Ordering::Acquire) {
            break;
        }
        if ttl > TRACE_LAST.load(Ordering::Acquire) + TRACE_SILENT_LIMIT {
            // Only an answer of a hop still in flight can lift the limit.
            if TRACE_INFLIGHT.load(Ordering::Acquire) == 0 { break; }
            util::sleep(20);
            continue;
        }
        if TRACE_NEXT.compare_exchange(ttl, ttl + 1, Ordering::AcqRel, Ordering::Acquire).is_err() {
            continue;
        }
        TRACE_INFLIGHT.fetch_add(1, Ordering::AcqRel);
        {
            let mut st = TRACE.lock();
            st.current_ttl = st.current_ttl.max(ttl as u8);
        }
        let mut hop = Hop { ttl: ttl as u8, ip: None, rtts: [LOST; 3], name: String::new(),
            unreachable: false, is_target: false, at: 0 };
        for i in 0..3 {
            if !TRACE_RUN.load(Ordering::Acquire) { break; }
            // An unanswered IPv4 probe can be a transport-specific filter.
            // Keep one RTT sample per slot, trying UDP and TCP if needed.
            for &transport in transports {
                if !TRACE_RUN.load(Ordering::Acquire)
                    || ttl > TRACE_REACHED.load(Ordering::Acquire) { break; }
                let seq = (40000 + TRACE_SEQ.fetch_add(1, Ordering::Relaxed) % 20000) as u16;
                let Some(h) = util::trace_ip(ip, ttl as u8, seq, 1500, transport) else {
                    continue;
                };
                hop.ip = Some(h.from);
                hop.rtts[i] = h.rtt_us.max(300);
                match h.kind {
                    0 => hop.is_target = true,
                    2 => { hop.unreachable = true; }
                    _ => {}
                }
                break;
            }
        }
        hop.at = util::now_ms();
        let answered = hop.ip.is_some();
        let reached = hop.is_target;
        let hop_ip = hop.ip;
        if answered { TRACE_LAST.fetch_max(ttl, Ordering::AcqRel); }
        if reached { TRACE_REACHED.fetch_min(ttl, Ordering::AcqRel); }
        {
            let mut st = TRACE.lock();
            let limit = TRACE_REACHED.load(Ordering::Acquire);
            if ttl <= limit {
                let pos = st.hops.iter().position(|h| h.ttl as u32 > ttl).unwrap_or(st.hops.len());
                st.hops.insert(pos, hop);
                if limit != u32::MAX { st.hops.retain(|h| h.ttl as u32 <= limit); st.reached = true; }
            }
        }
        TRACE_INFLIGHT.fetch_sub(1, Ordering::AcqRel);
        if let Some(hip) = hop_ip {
            // Name lookup after the hop is visible so the UI stays lively.
            if let Some(n) = util::reverse_lookup(hip,900) {
                let mut st = TRACE.lock();
                if let Some(h) = st.hops.iter_mut().find(|h| h.ttl as u32 == ttl) {
                    h.name = n;
                }
            }
        }
    }
}

// ── DNS lookup ──────────────────────────────────────────────────────────────

pub struct DnsState {
    pub query: String,
    pub server: core::net::IpAddr,
    pub qtype: u16,
    pub result: Option<Result<dns::Answer, String>>,
    pub busy: bool,
    pub at: u32,
    /// Type currently asked during an "Alle" query (0 = none).
    pub step: u16,
}

pub static DNS: Lock<DnsState> =
    Lock::new(DnsState { query: String::new(), server: crate::address::UNRESOLVED, qtype: 1, result: None, busy: false, at: 0, step: 0 });

pub fn dns_start(pool: &mut util::Pool, query: &str, server: core::net::IpAddr, qtype: u16) -> Result<(), String> {
    if pool.busy() {
        return Err(String::from("Abfrage läuft bereits"));
    }
    if query.trim().is_empty() {
        return Err(String::from("Bitte Domain oder IP eingeben"));
    }
    if server.is_unspecified() {
        return Err(String::from("Kein DNS-Server gewählt"));
    }
    {
        let mut st = DNS.lock();
        st.query = String::from(query.trim());
        st.server = server;
        st.qtype = qtype;
        st.result = None;
        st.busy = true;
        st.at = util::now_ms();
    }
    if !pool.spawn(dns_thread, "dnslookup") {
        DNS.lock().busy = false;
        return Err(String::from("Thread-Start fehlgeschlagen"));
    }
    Ok(())
}

fn dns_thread() {
    let (q, server, qtype) = {
        let st = DNS.lock();
        (st.query.clone(), st.server, st.qtype)
    };
    let r = if qtype == dns::T_ALL {
        dns::query_all_ip(server, &q, 3000, &|t| DNS.lock().step = t)
    } else {
        dns::query_ip(server, &q, qtype, 3000)
    };
    let (summary, detail) = dns_report(server, &r);
    store::activity_add("dns", &q, &summary, &detail);
    let mut st = DNS.lock();
    st.step = 0;
    st.result = Some(r);
    st.busy = false;
    st.at = util::now_ms();
}

fn dns_report(server: core::net::IpAddr, r: &Result<dns::Answer, String>) -> (String, String) {
    match r {
        Err(e) => (e.clone(), format!("Server: {}\n{}\n", server, e)),
        Ok(a) => {
            let n = a.records.iter().filter(|x| x.section == 0).count();
            let summary = if a.rcode != 0 {
                format!("Fehlercode {} · {} ms · {}", a.rcode, a.time_ms, server)
            } else {
                format!("{} {} · {} ms · {}", n, if n == 1 { "Eintrag" } else { "Einträge" }, a.time_ms, server)
            };
            let mut detail = format!("Server: {} · Antwortcode {} · {} ms\n\n", server, a.rcode, a.time_ms);
            for x in &a.records {
                let land = if x.rtype == dns::T_A || x.rtype == dns::T_AAAA {
                    x.data.trim().parse().ok().and_then(crate::geo::code).map(|c| format!("  [{}]", c)).unwrap_or_default()
                } else {
                    String::new()
                };
                detail.push_str(&format!("{}  {}  {}s  {}{}\n", x.name, dns::type_name(x.rtype), x.ttl, x.data, land));
            }
            (summary, detail)
        }
    }
}

// ── Interfaces ──────────────────────────────────────────────────────────────

#[derive(Clone)]
pub struct Iface {
    pub name: String,
    pub method: &'static str,
    pub ip: [u8; 4],
}

pub struct IfInfo {
    pub cfg: util::NetCfg,
    pub ifaces: Vec<Iface>,
    pub driver: String,
    pub v6_link: String,
    pub v6_global: String,
    pub wifi: Option<(String, u8, bool)>,
}

pub fn read_ifaces() -> IfInfo {
    let cfg = util::net_cfg();
    let mut buf = [0u8; 1024];
    let n = anyos_std::net::get_interfaces(&mut buf) as usize;
    let mut ifaces = Vec::new();
    for i in 0..n.min(8) {
        let e = &buf[i * 128..i * 128 + 128];
        let nl = (e[1] as usize).min(16);
        let name = String::from(core::str::from_utf8(&e[2..2 + nl]).unwrap_or("?"));
        let method = match e[0] {
            0 => "DHCP",
            1 => "Statisch",
            2 => "Loopback",
            _ => "?",
        };
        ifaces.push(Iface { name, method, ip: [e[18], e[19], e[20], e[21]] });
    }
    let mut d = [0u8; 64];
    let dl = anyos_std::net::nic_driver_name(&mut d) as usize;
    let driver = String::from(core::str::from_utf8(&d[..dl.min(64)]).unwrap_or(""));
    let mut v6 = [0u8; 80];
    let (mut v6_link, mut v6_global) = (String::new(), String::new());
    if anyos_std::net::get_ipv6_config(&mut v6) == 0 {
        let mut a = [0u8; 16];
        a.copy_from_slice(&v6[0..16]);
        if a != [0; 16] {
            v6_link = dns::ipv6_fmt(&a);
        }
        a.copy_from_slice(&v6[16..32]);
        if a != [0; 16] {
            v6_global = format!("{}/{}", dns::ipv6_fmt(&a), v6[32]);
        }
    }
    let wifi = if anyos_std::net::wifi_available() {
        let s = anyos_std::net::wifi_status();
        let ssid = String::from(core::str::from_utf8(&s.ssid[..s.ssid_len.min(32)]).unwrap_or(""));
        Some((ssid, s.channel, s.connected))
    } else {
        None
    };
    IfInfo { cfg, ifaces, driver, v6_link, v6_global, wifi }
}

pub struct PublicIp {
    pub ip: String,
    pub source: String,
    pub busy: bool,
    pub error: bool,
}

pub static PUBLIC: Lock<PublicIp> =
    Lock::new(PublicIp { ip: String::new(), source: String::new(), busy: false, error: false });

pub fn public_ip_start(pool: &mut util::Pool) {
    if pool.busy() {
        return;
    }
    {
        let mut p = PUBLIC.lock();
        p.busy = true;
        p.error = false;
    }
    if !pool.spawn(public_ip_thread, "publicip") {
        PUBLIC.lock().busy = false;
    }
}

fn http_get_body(host: &str, path: &str) -> Option<String> {
    let ip = util::resolve_target(host).ok()?.ip;
    let sock = util::connect_ip(ip, 80, 4000);
    if sock == u32::MAX {
        return None;
    }
    let req = format!("GET {} HTTP/1.0\r\nHost: {}\r\nUser-Agent: anysonar/1.0\r\nAccept: text/plain\r\n\r\n", path, host);
    let mut resp = Vec::new();
    if anyos_std::net::tcp_send(sock, req.as_bytes()) != u32::MAX {
        let end = util::now_ms().wrapping_add(5000);
        let mut tmp = [0u8; 1024];
        while (end.wrapping_sub(util::now_ms()) as i32) > 0 && resp.len() < 8192 {
            let a = anyos_std::net::tcp_recv_available(sock);
            if a == u32::MAX - 1 || a == u32::MAX {
                break;
            }
            if a == 0 {
                util::sleep(20);
                continue;
            }
            let n = anyos_std::net::tcp_recv(sock, &mut tmp);
            if n == 0 || n == u32::MAX {
                break;
            }
            resp.extend_from_slice(&tmp[..n as usize]);
        }
    }
    anyos_std::net::tcp_close(sock);
    let text = core::str::from_utf8(&resp).ok()?;
    let body = text.split_once("\r\n\r\n")?.1.trim();
    if crate::address::Target::parse(body).is_ok() { Some(String::from(body)) } else { None }
}

fn public_ip_thread() {
    let sources = [("api.ipify.org", "/"), ("ifconfig.me", "/ip"), ("icanhazip.com", "/")];
    for (host, path) in sources {
        if let Some(ip) = http_get_body(host, path) {
            let mut p = PUBLIC.lock();
            p.ip = ip;
            p.source = String::from(host);
            p.busy = false;
            return;
        }
    }
    let mut p = PUBLIC.lock();
    p.busy = false;
    p.error = true;
}
