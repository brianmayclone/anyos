//! Shared helpers: a spin lock for worker threads, IPv4 parsing and
//! formatting, port allocation and a small worker pool.

use anyos_std::process::Thread;
use anyos_std::{format, String, Vec};
use core::cell::UnsafeCell;
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

// ── Lock ────────────────────────────────────────────────────────────────────

/// Minimal mutex for state shared between the UI thread and workers.
/// Critical sections are short (copying results), so spinning with a
/// yield is enough.
pub struct Lock<T> {
    flag: AtomicBool,
    data: UnsafeCell<T>,
}

unsafe impl<T: Send> Sync for Lock<T> {}

pub struct Guard<'a, T> {
    lock: &'a Lock<T>,
}

impl<T> Lock<T> {
    pub const fn new(v: T) -> Self {
        Lock { flag: AtomicBool::new(false), data: UnsafeCell::new(v) }
    }

    pub fn lock(&self) -> Guard<'_, T> {
        let mut spins = 0u32;
        while self
            .flag
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            spins += 1;
            if spins > 64 {
                anyos_std::process::yield_cpu();
            } else {
                core::hint::spin_loop();
            }
        }
        Guard { lock: self }
    }
}

impl<T> Deref for Guard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        unsafe { &*self.lock.data.get() }
    }
}

impl<T> DerefMut for Guard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        unsafe { &mut *self.lock.data.get() }
    }
}

impl<T> Drop for Guard<'_, T> {
    fn drop(&mut self) {
        self.lock.flag.store(false, Ordering::Release);
    }
}

// ── Worker pool ─────────────────────────────────────────────────────────────

/// Threads of one engine. Dropping a `Thread` joins it, so handles are
/// kept here and reaped from the UI timer with `try_join`.
pub struct Pool {
    threads: Vec<Thread>,
}

impl Pool {
    pub const fn new() -> Self {
        Pool { threads: Vec::new() }
    }

    pub fn spawn(&mut self, entry: fn(), name: &str) -> bool {
        match Thread::spawn_with_stack(entry, 192 * 1024, name) {
            Ok(t) => {
                self.threads.push(t);
                true
            }
            Err(_) => false,
        }
    }

    /// Reap finished threads. Returns true while any are still running.
    pub fn reap(&mut self) -> bool {
        self.threads.retain_mut(|t| t.try_join().is_none());
        !self.threads.is_empty()
    }

    pub fn busy(&self) -> bool {
        !self.threads.is_empty()
    }
}

/// Run `n` copies of `entry` and wait for all of them (worker side only).
pub fn run_parallel(entry: fn(), n: usize, name: &str) {
    let mut ts = Vec::new();
    for _ in 0..n {
        if let Ok(t) = Thread::spawn_with_stack(entry, 192 * 1024, name) {
            ts.push(t);
        }
    }
    if ts.is_empty() {
        // Could not spawn: do the work on this thread.
        entry();
    }
    for t in ts {
        t.join();
    }
}

// ── Time ────────────────────────────────────────────────────────────────────

pub fn now_ms() -> u32 {
    anyos_std::sys::uptime_ms()
}

pub fn sleep(ms: u32) {
    anyos_std::process::sleep(ms);
}

/// Sleep in small steps so a stop flag is honoured quickly.
/// Block while `pause` is set, staying stoppable via `run`.
pub fn wait_while_paused(pause: &AtomicBool, run: &AtomicBool) {
    while pause.load(Ordering::Relaxed) && run.load(Ordering::Relaxed) {
        sleep(50);
    }
}

pub fn sleep_while(ms: u32, run: &AtomicBool) {
    let end = now_ms().wrapping_add(ms);
    while run.load(Ordering::Relaxed) && (end.wrapping_sub(now_ms()) as i32) > 0 {
        sleep(ms.min(50));
    }
}

// ── UDP ports ───────────────────────────────────────────────────────────────

static NEXT_PORT: AtomicU32 = AtomicU32::new(0);

/// Bind a fresh ephemeral UDP port with a receive timeout.
pub fn udp_open(timeout_ms: u32) -> Option<u16> {
    for _ in 0..64 {
        let n = NEXT_PORT.fetch_add(1, Ordering::Relaxed);
        let port = (47000 + (n % 12000)) as u16;
        if anyos_std::net::udp_bind(port) == 0 {
            anyos_std::net::udp_set_opt(port, 2, timeout_ms);
            return Some(port);
        }
    }
    None
}

pub fn udp_close(port: u16) {
    anyos_std::net::udp_unbind(port);
}

/// Send `pkt` to ip:dport and wait for a datagram from `ip` for which
/// `accept` returns true. Returns the payload.
pub fn udp_exchange(
    ip: [u8; 4],
    dport: u16,
    pkt: &[u8],
    timeout_ms: u32,
    accept: &dyn Fn(&[u8]) -> bool,
) -> Option<Vec<u8>> {
    let port = udp_open(timeout_ms.min(250).max(20))?;
    let mut out = None;
    if anyos_std::net::udp_sendto(&ip, dport, port, pkt, 0) != u32::MAX {
        let end = now_ms().wrapping_add(timeout_ms);
        let mut buf = alloc::vec![0u8; 4096];
        while (end.wrapping_sub(now_ms()) as i32) > 0 {
            let n = anyos_std::net::udp_recvfrom(port, &mut buf);
            if n == u32::MAX || n < 8 {
                continue;
            }
            let n = (n as usize).min(buf.len());
            let plen = (u16::from_le_bytes([buf[6], buf[7]]) as usize).min(n - 8);
            let payload = &buf[8..8 + plen];
            if buf[0..4] == ip && u16::from_le_bytes([buf[4], buf[5]]) == dport && accept(payload) {
                out = Some(payload.to_vec());
                break;
            }
        }
    }
    udp_close(port);
    out
}

// ── IPv4 ────────────────────────────────────────────────────────────────────

pub fn ip_str<T: Copy + Into<core::net::IpAddr>>(ip: &T) -> String {
    format!("{}", (*ip).into())
}

pub fn mac_str(mac: &[u8; 6]) -> String {
    format!(
        "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
        mac[0], mac[1], mac[2], mac[3], mac[4], mac[5]
    )
}

pub fn parse_ip(s: &str) -> Option<[u8; 4]> {
    let mut out = [0u8; 4];
    let mut n = 0;
    for part in s.trim().split('.') {
        if n >= 4 || part.is_empty() || part.len() > 3 {
            return None;
        }
        let v: u32 = part.parse().ok()?;
        if v > 255 {
            return None;
        }
        out[n] = v as u8;
        n += 1;
    }
    if n == 4 { Some(out) } else { None }
}

pub fn ip_u32(ip: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*ip)
}

pub fn u32_ip(v: u32) -> [u8; 4] {
    v.to_be_bytes()
}

pub fn prefix_len(mask: &[u8; 4]) -> u32 {
    ip_u32(mask).count_ones()
}

/// Resolve a hostname or dotted address to IPv4.
pub fn resolve(host: &str) -> Option<[u8; 4]> {
    let host = host.trim();
    if host.is_empty() {
        return None;
    }
    if let Some(ip) = parse_ip(host) {
        return Some(ip);
    }
    let mut out = [0u8; 4];
    if lookup4(host, &mut out) == 0 && out != [0; 4] {
        Some(out)
    } else {
        None
    }
}

/// Current IPv4 configuration of the primary interface.
#[derive(Clone, Copy, Default)]
pub struct NetCfg {
    pub ip: [u8; 4],
    pub mask: [u8; 4],
    pub gw: [u8; 4],
    pub dns: [u8; 4],
    pub mac: [u8; 6],
    pub link: bool,
}

pub fn net_cfg() -> NetCfg {
    let mut b = [0u8; 24];
    anyos_std::net::get_config(&mut b);
    NetCfg {
        ip: [b[0], b[1], b[2], b[3]],
        mask: [b[4], b[5], b[6], b[7]],
        gw: [b[8], b[9], b[10], b[11]],
        dns: [b[12], b[13], b[14], b[15]],
        mac: [b[16], b[17], b[18], b[19], b[20], b[21]],
        link: b[22] != 0,
    }
}

// ── Formatting ──────────────────────────────────────────────────────────────

/// Format microseconds as a latency string.
pub fn fmt_us(us: u32) -> String {
    if us == u32::MAX {
        return String::from("—");
    }
    if us < 1000 {
        return String::from("<1 ms");
    }
    if us < 10_000 {
        return format!("{}.{} ms", us / 1000, (us % 1000) / 100);
    }
    format!("{} ms", (us + 500) / 1000)
}

pub fn fmt_bytes(b: u64) -> String {
    const K: u64 = 1024;
    if b >= K * K * K {
        format!("{}.{} GB", b / (K * K * K), (b % (K * K * K)) * 10 / (K * K * K))
    } else if b >= K * K {
        format!("{}.{} MB", b / (K * K), (b % (K * K)) * 10 / (K * K))
    } else if b >= K {
        format!("{}.{} KB", b / K, (b % K) * 10 / K)
    } else {
        format!("{} B", b)
    }
}

pub fn fmt_rate(bytes_per_s: u64) -> String {
    let bits = bytes_per_s * 8;
    if bits >= 1_000_000 {
        format!("{}.{} Mbit/s", bits / 1_000_000, (bits % 1_000_000) / 100_000)
    } else if bits >= 1000 {
        format!("{}.{} kbit/s", bits / 1000, (bits % 1000) / 100)
    } else {
        format!("{} bit/s", bits)
    }
}

pub fn fmt_duration(ms: u32) -> String {
    let s = ms / 1000;
    if s >= 3600 {
        format!("{}h {:02}m", s / 3600, (s / 60) % 60)
    } else if s >= 60 {
        format!("{}m {:02}s", s / 60, s % 60)
    } else {
        format!("{}s", s)
    }
}

/// Printable ASCII prefix of a banner, control characters dropped.
pub fn printable(data: &[u8], max: usize) -> String {
    let mut s = String::new();
    for &b in data {
        if s.len() >= max {
            break;
        }
        match b {
            b'\r' | b'\n' => {
                if !s.ends_with(' ') && !s.is_empty() {
                    s.push(' ');
                }
            }
            0x20..=0x7E => s.push(b as char),
            b'\t' => s.push(' '),
            _ => {}
        }
    }
    String::from(s.trim())
}

/// First line of a text response.
pub fn first_line(data: &[u8]) -> String {
    let end = data.iter().position(|&b| b == b'\n' || b == b'\r').unwrap_or(data.len());
    printable(&data[..end], 160)
}

// ── Rights ──────────────────────────────────────────────────────────────────

/// True when anySonar runs as root (uid 0). Root may scan beyond the own
/// subnet; normal users stay inside it.
pub fn is_root() -> bool {
    anyos_std::process::getuid() == 0
}

/// Inside the own IPv4 subnet (or loopback)?
pub fn is_local(ip: &[u8; 4]) -> bool {
    if ip[0] == 127 {
        return true;
    }
    let cfg = net_cfg();
    if cfg.ip == [0; 4] {
        return false;
    }
    let m = ip_u32(&cfg.mask);
    m != 0 && ip_u32(ip) & m == ip_u32(&cfg.ip) & m
}

/// Own subnet in CIDR notation, e.g. "192.168.1.0/24".
pub fn own_subnet() -> String {
    let cfg = net_cfg();
    let m = ip_u32(&cfg.mask);
    format!("{}/{}", ip_str(&u32_ip(ip_u32(&cfg.ip) & m)), prefix_len(&cfg.mask))
}

/// Error text when a non-root user targets a host outside the subnet.
pub fn check_scan_target(ip: &[u8; 4]) -> Result<(), String> {
    if is_root() || is_local(ip) {
        Ok(())
    } else {
        Err(format!("{} liegt außerhalb deines Netzes {} – das darf nur root scannen", ip_str(ip), own_subnet()))
    }
}

/// Wall-clock label for persisted observations (never persist uptime as a date).
pub fn date_label() -> String {
    let mut t = [0u8; 8];
    if anyos_std::timezone::local_time(&mut t) == u32::MAX { return String::from("Datum unbekannt"); }
    format!("{:04}-{:02}-{:02} {:02}:{:02}", u16::from_le_bytes([t[0], t[1]]), t[2], t[3], t[4], t[5])
}

/// Small bounded HTTP/1.0 client for local descriptors and the health probe.
/// No redirects, cookies or credentials. Connect and receive have deadlines.
pub fn http_get(ip: impl Into<core::net::IpAddr>, port: u16, host: &str, path: &str, limit: usize, timeout: u32,
    run: &AtomicBool) -> Option<(u16,String)> {
    http_request(ip.into(), port, host, "GET", path, "", "", limit, timeout, run)
}

/// `http_get` with method, extra header lines (each ending in CRLF) and a
/// body, for the UPnP SOAP call.
pub fn http_request(ip: core::net::IpAddr, port: u16, host: &str, method: &str, path: &str, headers: &str, body: &str,
    limit: usize, timeout: u32, run: &AtomicBool) -> Option<(u16,String)> {
    if !run.load(Ordering::Relaxed) || host.bytes().chain(path.bytes()).any(|b| b<32 || b==127) { return None; }
    let sock = connect_ip(ip,port,timeout);
    if sock==u32::MAX { return None; }
    let host=if host.contains(':') && !host.starts_with('['){format!("[{}]",host)}else{String::from(host)};
    let length=if body.is_empty() { String::new() } else { format!("Content-Length: {}\r\n",body.len()) };
    let request = format!("{} {} HTTP/1.0\r\nHost: {}:{}\r\nUser-Agent: anysonar/1.0\r\nConnection: close\r\n{}{}\r\n{}",method,path,host,port,headers,length,body);
    let mut offset=0;
    while offset<request.len() && run.load(Ordering::Relaxed) {
        let n=anyos_std::net::tcp_send(sock,&request.as_bytes()[offset..]);
        if n==0 || n==u32::MAX { break; }
        offset+=(n as usize).min(request.len()-offset);
    }
    let mut bytes=Vec::new(); let mut buf=[0u8;1024];
    let end=now_ms().wrapping_add(timeout);
    if offset==request.len() {
        while run.load(Ordering::Relaxed) && (end.wrapping_sub(now_ms()) as i32)>0 && bytes.len()<limit {
            let avail=anyos_std::net::tcp_recv_available(sock);
            if avail>=u32::MAX-1 { break; }
            if avail==0 { sleep(20); continue; }
            let cap=(limit-bytes.len()).min(buf.len());
            let n=anyos_std::net::tcp_recv(sock,&mut buf[..cap]);
            if n==0 || n==u32::MAX { break; }
            bytes.extend_from_slice(&buf[..(n as usize).min(cap)]);
        }
    }
    anyos_std::net::tcp_close(sock);
    let text=core::str::from_utf8(&bytes).ok()?;
    let (header,body)=text.split_once("\r\n\r\n")?;
    let status=header.lines().next()?.split_whitespace().nth(1)?.parse().ok()?;
    // XML can arrive chunked even from small UPnP servers.
    let mut decoded=String::new();
    if header.lines().any(|l| l.to_ascii_lowercase().starts_with("transfer-encoding:") && l.to_ascii_lowercase().contains("chunked")) {
        let mut rest=body;
        loop {
            let (size,tail)=rest.split_once("\r\n")?;
            let n=usize::from_str_radix(size.split(';').next()?.trim(),16).ok()?;
            if n==0 { break; }
            decoded.push_str(tail.get(..n)?);
            rest=tail.get(n..)?.strip_prefix("\r\n")?;
        }
    } else { decoded.push_str(body); }
    Some((status,decoded))
}

// DNS transport and requested address family are independent.
fn via_dns6(host: &str, kind: u16) -> Option<core::net::IpAddr> {
    let server = net_cfg6().dns;
    if server == [0; 16] { return None; }
    let answer = crate::dns::query_ip(server.into(), host, kind, 1500).ok()?;
    if answer.rcode != 0 { return None; }
    let mut owner = host.trim_end_matches('.');
    for _ in 0..8 {
        let record = answer.records.iter().find(|r| r.section == 0
            && r.name.trim_end_matches('.').eq_ignore_ascii_case(owner)
            && (r.rtype == kind || r.rtype == crate::dns::T_CNAME))?;
        if record.rtype == kind { return record.data.parse().ok(); }
        owner = record.data.trim_end_matches('.');
    }
    None
}

fn lookup6(host: &str, out: &mut [u8; 16]) -> u32 {
    if let Some(core::net::IpAddr::V6(ip)) = via_dns6(host, crate::dns::T_AAAA) {
        *out = ip.octets();
        return 0;
    }
    if net_cfg().ip == [0; 4] { return u32::MAX; }
    anyos_std::net::dns6(host, out)
}

fn lookup4(host: &str, out: &mut [u8; 4]) -> u32 {
    if net_cfg().ip != [0; 4] && anyos_std::net::dns(host, out) == 0 { return 0; }
    if let Some(core::net::IpAddr::V4(ip)) = via_dns6(host, crate::dns::T_A) {
        *out = ip.octets();
        return 0;
    }
    u32::MAX
}

pub fn resolve_target(host: &str) -> Result<crate::address::Target, String> {
    use crate::address::Target;
    use core::net::{IpAddr, Ipv4Addr, Ipv6Addr};
    let host = host.trim();
    if let Ok(target) = Target::parse(host) {
        validate_target(&target)?;
        return Ok(target);
    }
    if host.contains(':') || host.contains('%') || host.contains('[') || host.contains(']') {
        return Err(String::from("Ungültige IPv6-Zieladresse"));
    }
    // Without an IPv4 address, prefer AAAA even if the name also has A.
    if net_cfg().ip == [0; 4] {
        let mut v6 = [0; 16];
        if lookup6(host, &mut v6) == 0 && v6 != [0; 16] {
            let target = Target::parse(&format!("{}", Ipv6Addr::from(v6)))?;
            validate_target(&target)?;
            return Ok(target);
        }
    }
    let mut v4 = [0; 4];
    if lookup4(host, &mut v4) == 0 && v4 != [0; 4] {
        return Ok(Target { ip: IpAddr::V4(Ipv4Addr::from(v4)), zone: None });
    }
    let mut v6 = [0; 16];
    if lookup6(host, &mut v6) == 0 && v6 != [0; 16] {
        let target = Target::parse(&format!("{}", Ipv6Addr::from(v6)))?;
        validate_target(&target)?;
        return Ok(target);
    }
    Err(format!("„{}“ konnte nicht aufgelöst werden", host))
}

pub fn connect_ip(ip: core::net::IpAddr, port: u16, timeout: u32) -> u32 {
    match ip {
        core::net::IpAddr::V4(ip) => anyos_std::net::tcp_connect(&ip.octets(), port, timeout),
        core::net::IpAddr::V6(ip) => anyos_std::net::tcp_connect_v6_scoped(&ip.octets(), if ip.is_loopback() {2} else {1}, port, timeout),
    }
}

pub fn ping_ip(ip: core::net::IpAddr, seq: u16, timeout_ms: u32) -> u32 {
    let hz = anyos_std::sys::tick_hz().max(1);
    let ticks = ((timeout_ms as u64 * hz as u64 / 1000).max(1)).min(u32::MAX as u64) as u32;
    let rtt = match ip {
        core::net::IpAddr::V4(ip) => anyos_std::net::ping(&ip.octets(), seq as u32, ticks),
        core::net::IpAddr::V6(ip) => anyos_std::net::ping6_scoped(&ip.octets(), if ip.is_loopback() {2} else {1}, seq, timeout_ms),
    };
    if rtt == u32::MAX { rtt } else { ((rtt as u64 * 1_000_000 / hz as u64).max(300)).min(u32::MAX as u64 - 1) as u32 }
}

pub fn udp_exchange_ip(ip: core::net::IpAddr, dport: u16, pkt: &[u8], timeout_ms: u32,
    accept: &dyn Fn(&[u8]) -> bool) -> Option<Vec<u8>> {
    if let core::net::IpAddr::V4(v4) = ip { return udp_exchange(v4.octets(), dport, pkt, timeout_ms, accept); }
    let core::net::IpAddr::V6(v6) = ip else { return None };
    let port = udp_open(timeout_ms.min(250).max(20))?;
    let mut out = None;
    if anyos_std::net::udp_sendto_v6_hop(&v6.octets(),if v6.is_loopback(){2}else{1},dport,port,pkt,if dport==5353{255}else{64}) != u32::MAX {
        let end = now_ms().wrapping_add(timeout_ms);
        let mut buf = alloc::vec![0u8; 4096];
        while (end.wrapping_sub(now_ms()) as i32) > 0 {
            let n = anyos_std::net::udp_recvfrom_v6_scoped(port, if v6.is_loopback(){2}else{1}, &mut buf);
            if n == u32::MAX || n < 24 { continue; }
            let n = (n as usize).min(buf.len());
            let len = (u16::from_le_bytes([buf[18], buf[19]]) as usize).min(n - 24);
            let payload = &buf[24..24+len];
            if buf[..16] == v6.octets() && u16::from_le_bytes([buf[16], buf[17]]) == dport && accept(payload) {
                out = Some(payload.to_vec()); break;
            }
        }
    }
    udp_close(port); out
}

pub fn is_local_ip(ip: core::net::IpAddr) -> bool {
    match ip {
        core::net::IpAddr::V4(ip) => is_local(&ip.octets()),
        core::net::IpAddr::V6(ip) => {
            if ip.is_loopback() { return true; }
            if ip.is_unspecified() || ip.is_multicast() { return false; }
            if ip.is_unicast_link_local() { return net_cfg6().link_local != [0;16]; }
            let mut cfg = [0; 80];
            if anyos_std::net::get_ipv6_config(&mut cfg) != 0 { return false; }
            let mut own = [0; 16]; own.copy_from_slice(&cfg[16..32]);
            own != [0; 16] && cfg[32] > 0 && crate::address::in_prefix(ip.into(), core::net::IpAddr::V6(own.into()), cfg[32])
        }
    }
}

pub fn check_scan_ip(ip: core::net::IpAddr) -> Result<(), String> {
    validate_target(&target_for_ip(ip))?;
    if is_root() || is_local_ip(ip) { Ok(()) }
    else { Err(format!("{} liegt außerhalb deines konfigurierten Netzes – das darf nur root scannen", ip)) }
}

/// Graph grouping uses the configured local prefix. External addresses stay
/// separate: an arbitrary /24 or /64 is not proof of a shared network.
pub fn graph_net(ip: core::net::IpAddr) -> (core::net::IpAddr, u8) {
    use core::net::IpAddr;
    match ip {
        IpAddr::V4(v4) => {
            let cfg = net_cfg();
            if is_local(&v4.octets()) && !v4.is_loopback() {
                (IpAddr::from((u32::from(v4) & ip_u32(&cfg.mask)).to_be_bytes()), prefix_len(&cfg.mask) as u8)
            } else { (ip, 32) }
        }
        IpAddr::V6(v6) => {
            let mut cfg = [0; 80]; anyos_std::net::get_ipv6_config(&mut cfg);
            if is_local_ip(ip) && cfg[32] > 0 && cfg[32] <= 128 && !v6.is_loopback() {
                let mask = u128::MAX << (128 - cfg[32]);
                (IpAddr::V6((u128::from(v6) & mask).into()), cfg[32])
            } else { (ip, 128) }
        }
    }
}


/// Both A and AAAA candidates for multi-target scans. Literal family stays exact.
pub fn resolve_all_targets(host: &str) -> Vec<crate::address::Target> {
    use crate::address::Target;
    use core::net::IpAddr;
    if let Ok(t) = Target::parse(host) {
        return if validate_target(&t).is_ok() { alloc::vec![t] } else { Vec::new() };
    }
    if host.contains(':') || host.contains('%') || host.contains('[') || host.contains(']') { return Vec::new(); }
    let mut out = Vec::new();
    let mut v4 = [0; 4];
    if lookup4(host, &mut v4) == 0 {
        let t = Target { ip: IpAddr::from(v4), zone: None };
        if validate_target(&t).is_ok() { out.push(t); }
    }
    let mut v6 = [0; 16];
    if lookup6(host, &mut v6) == 0 {
        // Normalize mapped IPv4 through the same parser as explicit targets.
        if let Ok(t) = Target::parse(&format!("{}", core::net::Ipv6Addr::from(v6))) {
            if validate_target(&t).is_ok() && !out.contains(&t) { out.push(t); }
        }
    }
    out
}


pub fn active_link() -> String {
    let mut buf = [0u8; 1024];
    let count = anyos_std::net::get_interfaces(&mut buf).min(8) as usize;
    for row in buf.chunks_exact(128).take(count) {
        if row[0] == 2 { continue; }
        let n = (row[1] as usize).min(16);
        if let Ok(name) = core::str::from_utf8(&row[2..2+n]) { return String::from(name); }
    }
    String::from("eth0")
}


#[derive(Clone, Copy, Default)]
pub struct NetCfg6 {
    pub link_local: [u8;16], pub global: [u8;16], pub prefix: u8,
    pub gateway: [u8;16], pub dns: [u8;16],
}
pub fn net_cfg6() -> NetCfg6 {
    let mut buf = [0;80];
    if anyos_std::net::get_ipv6_config(&mut buf) != 0 { return NetCfg6::default(); }
    let mut cfg = NetCfg6::default();
    cfg.link_local.copy_from_slice(&buf[..16]); cfg.global.copy_from_slice(&buf[16..32]);
    cfg.prefix=buf[32]; cfg.gateway.copy_from_slice(&buf[35..51]); cfg.dns.copy_from_slice(&buf[51..67]); cfg
}


pub fn target_for_ip(ip: core::net::IpAddr) -> crate::address::Target {
    let zone = if matches!(ip,core::net::IpAddr::V6(ip) if ip.is_unicast_link_local()) { Some(active_link()) } else {None};
    crate::address::Target {ip,zone}
}
pub fn validate_target(target: &crate::address::Target) -> Result<(),String> {
    target.check_transport()?;
    if let Some(zone) = &target.zone {
        let expected = if target.ip.is_loopback() {String::from("lo")} else {active_link()};
        let numeric = if target.ip.is_loopback() {"2"} else {"1"};
        if zone != &expected && zone != numeric { return Err(format!("Schnittstelle {} hat keinen aktiven IPv6-Routingpfad",zone)); }
    }
    Ok(())
}

pub struct TraceReply {pub from:core::net::IpAddr,pub kind:u8,pub rtt_us:u32}
pub fn trace_ip(ip:core::net::IpAddr,hop:u8,seq:u16,timeout:u32,transport:u8)->Option<TraceReply>{
    match ip {
        core::net::IpAddr::V4(ip)=>anyos_std::net::trace_probe_with(&ip.octets(),hop,seq,timeout,transport).map(|r|TraceReply{from:r.from.into(),kind:r.kind,rtt_us:r.rtt_us}),
        core::net::IpAddr::V6(ip)=>anyos_std::net::trace_probe_v6(&ip.octets(),if ip.is_loopback(){2}else{1},hop,seq,timeout).map(|r|TraceReply{from:core::net::IpAddr::V6(r.from.into()),kind:r.kind,rtt_us:r.rtt_us}),
    }
}
pub fn reverse_lookup(ip:core::net::IpAddr,timeout:u32)->Option<String>{
    let cfg=net_cfg();let cfg6=net_cfg6();
    let server=if cfg.dns!=[0;4]{core::net::IpAddr::from(cfg.dns)}else{core::net::IpAddr::V6(cfg6.dns.into())};
    crate::dns::query_ip(server,&ip_str(&ip),crate::dns::T_PTR,timeout).ok()?.records.into_iter().find(|r|r.rtype==crate::dns::T_PTR&&r.section==0).map(|r|r.data)
}

pub static PING_FAMILY:AtomicU32=AtomicU32::new(0);
pub static PORT_FAMILY:AtomicU32=AtomicU32::new(0);
pub fn resolve_family(host:&str,family:crate::address::Family)->Result<crate::address::Target,String>{
    use crate::address::{Family,Target};
    if let Ok(target)=Target::parse(host){validate_target(&target)?;return if family.accepts(target.ip){Ok(target)}else{Err(format!("Ziel passt nicht zur gewählten Familie {}",family.label()))};}
    if family==Family::Auto{return resolve_target(host);}
    if host.contains(':')||host.contains('%')||host.contains('['){return Err(String::from("Ungültige Zieladresse"));}
    let target=if family==Family::V4{
        let mut ip=[0;4];if lookup4(host,&mut ip)!=0{return Err(String::from("Kein IPv4-Ziel auflösbar"));}Target{ip:core::net::IpAddr::from(ip),zone:None}
    }else{
        let mut ip=[0;16];if lookup6(host,&mut ip)!=0{return Err(String::from("Kein IPv6-Ziel auflösbar"));}Target::parse(&format!("{}",core::net::Ipv6Addr::from(ip)))?
    };
    validate_target(&target)?;
    if !family.accepts(target.ip){return Err(String::from("DNS-Ergebnis passt nicht zur gewählten Familie"));}Ok(target)
}

pub static VIEW_FAMILY:AtomicU32=AtomicU32::new(0);
