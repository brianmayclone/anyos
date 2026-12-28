//! Networking — config, ping, DHCP, DNS, ARP, and WiFi.

use crate::raw::*;

/// Current network namespace ID. Zero is the initial network stack.
pub fn namespace_id() -> u32 {
    syscall2(SYS_NET_CONFIG, 18, 0)
}

/// Create and enter an isolated network namespace as root.
/// Returns the new ID, or u32::MAX on failure.
pub fn namespace_unshare() -> u32 {
    syscall2(SYS_NET_CONFIG, 19, 0)
}

/// Hold the current network namespace open. Close with fs::close.
/// Returns a close-on-exec descriptor, or u32::MAX on failure.
pub fn namespace_open() -> u32 {
    syscall2(SYS_NET_CONFIG, 20, 0)
}

/// Enter the namespace held by a live descriptor as root.
/// Returns the selected ID, or u32::MAX on failure.
pub fn namespace_enter(fd: u32) -> u32 {
    syscall2(SYS_NET_CONFIG, 21, fd as u64)
}

/// Get network config. Writes 24 bytes: [ip:4, mask:4, gw:4, dns:4, mac:6, link:1, pad:1]
pub fn get_config(buf: &mut [u8; 24]) -> u32 {
    syscall2(SYS_NET_CONFIG, 0, buf.as_mut_ptr() as u64)
}

/// A network adapter with its configuration
#[derive(Clone, PartialEq)]
pub struct Adapter {
    /// Name in the interface settings, such as `eth1`
    pub name: alloc::string::String,
    pub driver: alloc::string::String,
    pub ip: [u8; 4],
    pub mask: [u8; 4],
    pub gateway: [u8; 4],
    pub dns: [u8; 4],
    pub mac: [u8; 6],
    pub link: bool,
    pub wifi: bool,
    /// Serves all targets that no other adapter reaches directly
    pub preferred: bool,
    /// Has a fixed address instead of DHCP
    pub fixed: bool,
    pub enabled: bool,
    /// Identity for `dhcp_for_generation` and `reapply_static_profile`
    pub generation: u64,
}
/// All network adapters. They work at the same time.
pub fn adapters() -> alloc::vec::Vec<Adapter> {
    let mut buf = [0u8; 8 * 96];
    let n = syscall2(SYS_NET_CONFIG, 37, buf.as_mut_ptr() as u64) as usize;
    if n > 8 {
        return alloc::vec::Vec::new();
    }
    let rows = buf.chunks_exact(96).take(n);
    rows.map(|r| {
        let four = |at: usize| [r[at], r[at + 1], r[at + 2], r[at + 3]];
        let text = |at: usize, room: usize| {
            let end = at + 1 + (r[at] as usize).min(room);
            alloc::string::String::from_utf8_lossy(&r[at + 1..end]).into_owned()
        };
        Adapter {
            name: text(35, 12),
            driver: text(48, 47),
            ip: four(0),
            mask: four(4),
            gateway: four(8),
            dns: four(12),
            mac: r[16..22].try_into().unwrap(),
            link: r[22] != 0,
            wifi: r[23] != 0,
            generation: u64::from_le_bytes(r[24..32].try_into().unwrap()),
            preferred: r[32] != 0,
            fixed: r[33] != 0,
            enabled: r[34] != 0,
        }
    })
    .collect()
}
/// Switch one adapter on or off. For root and the desktop user.
pub fn set_adapter_enabled(mac: [u8; 6], on: bool) -> bool {
    let mut request = [0u8; 7];
    request[..6].copy_from_slice(&mac);
    request[6] = on.into();
    syscall2(SYS_NET_CONFIG, 38, request.as_ptr() as u64) == 0
}

/// Get the selected physical link and its generation. Bytes 0..24 match
/// get_config; bytes 24..32 contain a little-endian generation counter.
pub fn get_physical_config(buf: &mut [u8; 32]) -> u32 {
    syscall2(SYS_NET_CONFIG, 34, buf.as_mut_ptr() as u64)
}

/// Reapply the selected persistent static profile if the link generation
/// still matches the observed generation. Requires root.
pub fn reapply_static_profile(generation: u64) -> u32 {
    let generation = generation.to_le_bytes();
    syscall2(SYS_NET_CONFIG, 35, generation.as_ptr() as u64)
}

/// Acquire a DHCP lease for the observed physical link generation.
pub fn dhcp_for_generation(generation: u64, result: &mut [u8; 16]) -> u32 {
    let mut request = [0u8; 24];
    request[..8].copy_from_slice(&generation.to_le_bytes());
    let rc = syscall2(SYS_NET_CONFIG, 36, request.as_mut_ptr() as u64);
    if rc == 0 { result.copy_from_slice(&request[..16]); }
    rc
}

/// Set network config. Takes 16 bytes: [ip:4, mask:4, gw:4, dns:4]
pub fn set_config(buf: &[u8; 16]) -> u32 {
    syscall2(SYS_NET_CONFIG, 1, buf.as_ptr() as u64)
}

/// ICMP ping. ip=4 bytes, returns RTT ticks or u32::MAX.
pub fn ping(ip: &[u8; 4], seq: u32, timeout: u32) -> u32 {
    syscall3(SYS_NET_PING, ip.as_ptr() as u64, seq as u64, timeout as u64)
}

/// ICMPv6 ping. ip=16 bytes, returns RTT ticks or u32::MAX.
pub fn ping6(ip: &[u8; 16], seq: u32, timeout: u32) -> u32 {
    syscall3(
        SYS_NET_PING6,
        ip.as_ptr() as u64,
        seq as u64,
        timeout as u64,
    )
}

/// DHCP discover. Writes result [ip:4, mask:4, gw:4, dns:4] to buf.
/// Returns 0 on success.
pub fn dhcp(buf: &mut [u8; 16]) -> u32 {
    syscall1(SYS_NET_DHCP, buf.as_mut_ptr() as u64)
}

/// DNS resolve. Writes resolved IP (4 bytes) to result.
/// Returns 0 on success.
pub fn dns(hostname: &str, result: &mut [u8; 4]) -> u32 {
    // An address is not a name, no server has to be asked for it.
    if let Ok(address) = hostname.parse::<core::net::Ipv4Addr>() {
        *result = address.octets();
        return 0;
    }
    let mut host_buf = [0u8; 257];
    let len = hostname.len().min(256);
    host_buf[..len].copy_from_slice(&hostname.as_bytes()[..len]);
    host_buf[len] = 0;
    syscall2(
        SYS_NET_DNS,
        host_buf.as_ptr() as u64,
        result.as_mut_ptr() as u64,
    )
}

/// DNS AAAA resolve. Writes resolved IPv6 address (16 bytes) to result.
/// Returns 0 on success.
pub fn dns6(hostname: &str, result: &mut [u8; 16]) -> u32 {
    if let Ok(address) = hostname.parse::<core::net::Ipv6Addr>() {
        *result = address.octets();
        return 0;
    }
    let mut host_buf = [0u8; 257];
    let len = hostname.len().min(256);
    host_buf[..len].copy_from_slice(&hostname.as_bytes()[..len]);
    host_buf[len] = 0;
    syscall2(
        SYS_NET_DNS6,
        host_buf.as_ptr() as u64,
        result.as_mut_ptr() as u64,
    )
}

/// Disable the NIC.
pub fn disable_nic() -> u32 {
    syscall2(SYS_NET_CONFIG, 2, 0)
}

/// Enable the NIC.
pub fn enable_nic() -> u32 {
    syscall2(SYS_NET_CONFIG, 3, 0)
}

/// Check if the NIC is enabled. Returns true if enabled.
pub fn is_nic_enabled() -> bool {
    syscall2(SYS_NET_CONFIG, 4, 0) == 1
}

/// Check if NIC hardware was detected. Returns true if available.
pub fn is_nic_available() -> bool {
    syscall2(SYS_NET_CONFIG, 5, 0) == 1
}

/// Reload the hosts file (`/System/etc/network/hosts`) from disk.
/// Returns 0 on success.
pub fn reload_hosts() -> u32 {
    syscall2(SYS_NET_CONFIG, 6, 0)
}

/// Flush the in-kernel DNS cache.
pub fn flush_dns_cache() -> u32 {
    syscall2(SYS_NET_CONFIG, 13, 0)
}

pub const NET_TRACE_ENTRY_SIZE: usize = 24;
pub const NET_TRACE_DIR_RX: u8 = 0;
pub const NET_TRACE_DIR_TX: u8 = 1;

pub struct NetTraceEntry {
    pub timestamp_ms: u32,
    pub length: u16,
    pub ethertype: u16,
    pub src_port: u16,
    pub dst_port: u16,
    pub src_ip: [u8; 4],
    pub dst_ip: [u8; 4],
    pub direction: u8,
    pub protocol: u8,
    pub ttl: u8,
    pub flags: u8,
}

impl NetTraceEntry {
    pub fn from_bytes(buf: &[u8]) -> Option<Self> {
        if buf.len() < NET_TRACE_ENTRY_SIZE {
            return None;
        }
        Some(Self {
            timestamp_ms: u32::from_le_bytes(buf[0..4].try_into().ok()?),
            length: u16::from_le_bytes(buf[4..6].try_into().ok()?),
            ethertype: u16::from_le_bytes(buf[6..8].try_into().ok()?),
            src_port: u16::from_le_bytes(buf[8..10].try_into().ok()?),
            dst_port: u16::from_le_bytes(buf[10..12].try_into().ok()?),
            src_ip: buf[12..16].try_into().ok()?,
            dst_ip: buf[16..20].try_into().ok()?,
            direction: buf[20],
            protocol: buf[21],
            ttl: buf[22],
            flags: buf[23],
        })
    }

    pub fn is_dns(&self) -> bool {
        (self.flags & 0x01) != 0
    }
}

pub fn net_trace_enable() -> u32 {
    syscall2(SYS_NET_CONFIG, 14, 0)
}

pub fn net_trace_disable() -> u32 {
    syscall2(SYS_NET_CONFIG, 15, 0)
}

pub fn net_trace_clear() -> u32 {
    syscall2(SYS_NET_CONFIG, 16, 0)
}

pub fn net_trace_read(buf: &mut [u8]) -> u32 {
    syscall2(SYS_NET_CONFIG, 17, buf.as_mut_ptr() as u64)
}

/// Get interface configurations from the kernel.
///
/// Each interface entry is 128 bytes:
///   - `[0]`:      method (0=dhcp, 1=static, 2=loopback)
///   - `[1]`:      name length
///   - `[2..18]`:  name (max 16 chars)
///   - `[18..22]`: IPv4 address
///   - `[22..26]`: IPv4 netmask
///   - `[26..30]`: IPv4 gateway
///   - `[30..34]`: IPv4 dns
///   - `[34]`:     IPv6 prefix length
///   - `[35..37]`: reserved
///   - `[37..53]`: IPv6 address (16 bytes)
///   - `[53..69]`: IPv6 gateway (16 bytes)
///   - `[69..85]`: IPv6 dns (16 bytes)
///   - `[85..128]`: reserved
///
/// Returns the number of interface entries written.
pub fn get_interfaces(buf: &mut [u8; 1024]) -> u32 {
    syscall2(SYS_NET_CONFIG, 7, buf.as_mut_ptr() as u64)
}

/// Save and apply interface configurations.
///
/// `buf` layout: `[count:u32, entries: count*128 bytes]` (same 128-byte format
/// as returned by `get_interfaces`).
///
/// Returns 0 on success.
pub fn set_interfaces(buf: &[u8]) -> u32 {
    syscall2(SYS_NET_CONFIG, 8, buf.as_ptr() as u64)
}

/// Get the registered NIC driver name.
/// Returns the number of bytes written, or 0 if no NIC is detected.
pub fn nic_driver_name(buf: &mut [u8; 64]) -> u32 {
    syscall2(SYS_NET_CONFIG, 9, buf.as_mut_ptr() as u64)
}

/// Get IPv6 network config. Writes 80 bytes:
///   - `[0..16]`:  link-local address
///   - `[16..32]`: global address
///   - `[32]`:     prefix length
///   - `[33..35]`: reserved
///   - `[35..51]`: gateway
///   - `[51..67]`: dns
///   - `[67..80]`: reserved
///
/// Returns 0 on success.
pub fn get_ipv6_config(buf: &mut [u8; 80]) -> u32 {
    syscall2(SYS_NET_CONFIG, 10, buf.as_mut_ptr() as u64)
}

/// IPv6 neighbor cache entry. The current ABI has no interface, age or state;
/// an entry is a candidate, not proof that a host is currently reachable.
#[derive(Clone, Copy, Debug)]
pub struct NdpEntry {
    pub ip: [u8; 16],
    pub mac: [u8; 6],
    pub age_ms: u32,
    pub interface: u16,
}

/// Bounded snapshot of up to 32 IPv6 neighbors (NET_CONFIG operation 12).
pub fn ndp_table() -> alloc::vec::Vec<NdpEntry> {
    let mut buf = [0u8; 32 * 28];
    let count = syscall2(SYS_NET_CONFIG, 12, buf.as_mut_ptr() as u64);
    let mut entries = alloc::vec::Vec::new();
    if count == u32::MAX { return entries; }
    for row in buf.chunks_exact(28).take((count as usize).min(32)) {
        let mut ip = [0; 16]; ip.copy_from_slice(&row[..16]);
        let mut mac = [0; 6]; mac.copy_from_slice(&row[16..22]);
        entries.push(NdpEntry { ip, mac, age_ms: u32::from_le_bytes([row[22],row[23],row[24],row[25]]), interface: u16::from_le_bytes([row[26],row[27]]) });
    }
    entries
}

/// Get ARP table. Each entry 12 bytes: [ip:4, mac:6, pad:2]. Returns count.
pub fn arp(buf: &mut [u8]) -> u32 {
    syscall2(SYS_NET_ARP, buf.as_mut_ptr() as u64, buf.len() as u64)
}

/// Answer to a single traceroute probe.
#[derive(Clone, Copy)]
pub struct TraceHop {
    /// Address of the router or host that answered.
    pub from: [u8; 4],
    /// 0 = destination reached, 1 = TTL expired in transit, 2 = unreachable.
    pub kind: u8,
    /// Round-trip time in microseconds.
    pub rtt_us: u32,
}

/// Transports of [`trace_probe_with`].
pub const TRACE_ICMP: u8 = 0;
/// UDP to a high port; the target answers "port unreachable".
pub const TRACE_UDP: u8 = 1;
/// TCP SYN to port 443 / 80; SYN-ACK and RST both count as reached.
pub const TRACE_TCP_443: u8 = 2;
pub const TRACE_TCP_80: u8 = 3;

/// Send one ICMP echo with the given TTL (traceroute probe).
/// `seq` must be unique among probes in flight. Returns None on timeout.
pub fn trace_probe(ip: &[u8; 4], ttl: u8, seq: u16, timeout_ms: u32) -> Option<TraceHop> {
    trace_probe_with(ip, ttl, seq, timeout_ms, TRACE_ICMP)
}

/// Traceroute probe over the given transport (`TRACE_*`). Older kernels
/// ignore the transport and send ICMP.
pub fn trace_probe_with(ip: &[u8; 4], ttl: u8, seq: u16, timeout_ms: u32, proto: u8) -> Option<TraceHop> {
    let mut buf = [0u8; 12];
    buf[0..4].copy_from_slice(ip);
    buf[4] = ttl;
    buf[5] = proto;
    buf[6..8].copy_from_slice(&seq.to_le_bytes());
    buf[8..12].copy_from_slice(&timeout_ms.to_le_bytes());
    if syscall2(SYS_NET_CONFIG, 22, buf.as_mut_ptr() as u64) != 0 {
        return None;
    }
    Some(TraceHop {
        from: [buf[0], buf[1], buf[2], buf[3]],
        kind: buf[4],
        rtt_us: u32::from_le_bytes([buf[8], buf[9], buf[10], buf[11]]),
    })
}

// =========================================================================
// OS fingerprinting (net_config ops 25-27)
// =========================================================================

/// Size of one fingerprint record on the syscall boundary.
pub const OSFP_OBS_SIZE: usize = 56;
/// Raw TCP option bytes kept per record.
pub const OSFP_OPT_CAP: usize = 28;
/// TCP flag bits of [`OsObs::tcp_flags`].
pub const OSFP_SYN: u8 = 0x02;
pub const OSFP_RST: u8 = 0x04;
pub const OSFP_ACK: u8 = 0x10;

/// Header features of one SYN, SYN-ACK or RST segment.
#[derive(Clone, Copy)]
pub struct OsObs {
    pub ip: [u8; 4],
    pub ttl: u8,
    /// bit0 = Don't Fragment, bit1 = options truncated.
    pub ip_flags: u8,
    pub ip_id: u16,
    pub window: u16,
    /// TCP source port of the observed segment.
    pub port: u16,
    pub ip_len: u16,
    pub tcp_flags: u8,
    /// True length of the TCP options (may exceed `OSFP_OPT_CAP`).
    pub opt_len: u8,
    pub seq: u32,
    pub ack: u32,
    pub ms: u32,
    pub opts: [u8; OSFP_OPT_CAP],
}

impl OsObs {
    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        if b.len() < OSFP_OBS_SIZE {
            return None;
        }
        let mut opts = [0u8; OSFP_OPT_CAP];
        opts.copy_from_slice(&b[28..28 + OSFP_OPT_CAP]);
        Some(Self {
            ip: [b[0], b[1], b[2], b[3]],
            ttl: b[4],
            ip_flags: b[5],
            ip_id: u16::from_le_bytes([b[6], b[7]]),
            window: u16::from_le_bytes([b[8], b[9]]),
            port: u16::from_le_bytes([b[10], b[11]]),
            ip_len: u16::from_le_bytes([b[12], b[13]]),
            tcp_flags: b[14],
            opt_len: b[15],
            seq: u32::from_le_bytes([b[16], b[17], b[18], b[19]]),
            ack: u32::from_le_bytes([b[20], b[21], b[22], b[23]]),
            ms: u32::from_le_bytes([b[24], b[25], b[26], b[27]]),
            opts,
        })
    }

    /// The option bytes that were kept.
    pub fn options(&self) -> &[u8] {
        &self.opts[..(self.opt_len as usize).min(OSFP_OPT_CAP)]
    }
}

/// Why an active fingerprint probe returned nothing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OsProbeError {
    /// Rate limit reached; wait and retry.
    Throttled,
    /// The kernel does not allow probing this target for this user.
    Denied,
    /// No SYN-ACK or RST came back (silent or filtered).
    NoAnswer,
    /// Bad arguments, NIC down, or syscall refused.
    Failed,
}

/// Send one crafted SYN (`variant` 0..=3) to `ip:port` and return the first
/// SYN-ACK or RST. Users may probe the local subnet only, at a low rate.
pub fn osfp_probe(ip: &[u8; 4], port: u16, variant: u8, timeout_ms: u32) -> Result<OsObs, OsProbeError> {
    let mut buf = [0u8; OSFP_OBS_SIZE];
    buf[0..4].copy_from_slice(ip);
    buf[4..6].copy_from_slice(&port.to_le_bytes());
    buf[6] = variant;
    buf[8..12].copy_from_slice(&timeout_ms.to_le_bytes());
    match syscall2(SYS_NET_CONFIG, 25, buf.as_mut_ptr() as u64) {
        0 => OsObs::from_bytes(&buf).ok_or(OsProbeError::Failed),
        x if x == u32::MAX - 1 => Err(OsProbeError::Throttled),
        x if x == u32::MAX - 2 => Err(OsProbeError::Denied),
        x if x == u32::MAX - 3 => Err(OsProbeError::NoAnswer),
        _ => Err(OsProbeError::Failed),
    }
}

/// Switch passive SYN collection on or off (root only). Off also forgets
/// everything collected so far.
pub fn osfp_passive_set(on: bool) -> bool {
    let mut b = [on as u8];
    syscall2(SYS_NET_CONFIG, 26, b.as_mut_ptr() as u64) == 0
}

/// Whether passive collection is running (false for non-root callers).
pub fn osfp_passive_enabled() -> bool {
    let mut b = [2u8];
    syscall2(SYS_NET_CONFIG, 26, b.as_mut_ptr() as u64) == 1
}

/// Take up to 16 passive records and clear them (root only).
pub fn osfp_passive_read() -> alloc::vec::Vec<OsObs> {
    let mut buf = [0u8; OSFP_OBS_SIZE * 16];
    let n = syscall2(SYS_NET_CONFIG, 27, buf.as_mut_ptr() as u64);
    let mut out = alloc::vec::Vec::new();
    if n == u32::MAX {
        return out;
    }
    for i in 0..(n as usize).min(16) {
        if let Some(o) = OsObs::from_bytes(&buf[i * OSFP_OBS_SIZE..]) {
            out.push(o);
        }
    }
    out
}

/// Result of one SYN-scan probe.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SynResult {
    /// SYN-ACK came back: a service listens.
    Open,
    /// RST came back: nothing listens.
    Closed,
    /// No answer within the timeout: filtered, dropped or host down.
    Filtered,
}

/// SYN-scan one TCP port without completing a connection (net_config 28).
/// Users may probe the local subnet only, root any unicast address.
/// `Err(Throttled)` means the kernel rate limit was hit; retry shortly.
pub fn syn_probe(ip: &[u8; 4], port: u16, timeout_ms: u32) -> Result<SynResult, OsProbeError> {
    let mut buf = [0u8; 12];
    buf[0..4].copy_from_slice(ip);
    buf[4..6].copy_from_slice(&port.to_le_bytes());
    buf[8..12].copy_from_slice(&timeout_ms.to_le_bytes());
    match syscall2(SYS_NET_CONFIG, 28, buf.as_mut_ptr() as u64) {
        0 => Ok(SynResult::Open),
        1 => Ok(SynResult::Closed),
        x if x == u32::MAX - 1 => Err(OsProbeError::Throttled),
        x if x == u32::MAX - 2 => Err(OsProbeError::Denied),
        x if x == u32::MAX - 3 => Ok(SynResult::Filtered),
        _ => Err(OsProbeError::Failed),
    }
}

/// Broadcast ARP requests for up to 256 consecutive addresses starting at
/// `start` (local subnet only). Does not wait; read replies with
/// [`arp_table_aged`]. Returns the number of requests sent or u32::MAX.
pub fn arp_sweep(start: &[u8; 4], count: u32) -> u32 {
    let mut buf = [0u8; 8];
    buf[0..4].copy_from_slice(start);
    buf[4..8].copy_from_slice(&count.min(256).to_le_bytes());
    syscall2(SYS_NET_CONFIG, 23, buf.as_ptr() as u64)
}

/// ARP cache entry with the time since the host was last heard from.
#[derive(Clone, Copy)]
pub struct ArpEntry {
    pub ip: [u8; 4],
    pub mac: [u8; 6],
    pub age_ms: u32,
}

/// Read the ARP cache including entry ages (at most 256 entries).
pub fn arp_table_aged() -> alloc::vec::Vec<ArpEntry> {
    let mut buf = alloc::vec![0u8; 256 * 16];
    let n = syscall2(SYS_NET_CONFIG, 24, buf.as_mut_ptr() as u64);
    let mut out = alloc::vec::Vec::new();
    if n == u32::MAX {
        return out;
    }
    for i in 0..(n as usize).min(256) {
        let e = &buf[i * 16..i * 16 + 16];
        out.push(ArpEntry {
            ip: [e[0], e[1], e[2], e[3]],
            mac: [e[4], e[5], e[6], e[7], e[8], e[9]],
            age_ms: u32::from_le_bytes([e[12], e[13], e[14], e[15]]),
        });
    }
    out
}

// =========================================================================
// TCP
// =========================================================================

/// TCP connect to remote host. Returns socket_id or u32::MAX on error.
/// timeout is in milliseconds (0 = default 10s).
pub fn tcp_connect(ip: &[u8; 4], port: u16, timeout_ms: u32) -> u32 {
    #[repr(C)]
    struct TcpConnectParams {
        ip: [u8; 4],
        port: u16,
        _pad: u16,
        timeout: u32,
    }
    let params = TcpConnectParams {
        ip: *ip,
        port,
        _pad: 0,
        timeout: timeout_ms,
    };
    syscall1(SYS_TCP_CONNECT, &params as *const _ as u64)
}

/// TCP connect to remote IPv6 host. Returns socket_id or u32::MAX on error.
/// timeout is in milliseconds (0 = default 10s).
pub fn tcp_connect_v6(ip: &[u8; 16], port: u16, timeout_ms: u32) -> u32 {
    #[repr(C)]
    struct TcpConnectV6Params {
        ip: [u8; 16],
        port: u16,
        _pad: u16,
        timeout: u32,
    }
    let params = TcpConnectV6Params {
        ip: *ip,
        port,
        _pad: 0,
        timeout: timeout_ms,
    };
    syscall1(SYS_TCP_CONNECT_V6, &params as *const _ as u64)
}

/// Send data on a TCP connection. Returns the number of bytes that were
/// accepted, which may be fewer than given, or u32::MAX on error. Accepted
/// bytes arrive also if the connection is closed right away. Use
/// [`tcp_send_all`] unless you handle the rest yourself.
pub fn tcp_send(socket_id: u32, data: &[u8]) -> u32 {
    syscall3(
        SYS_TCP_SEND,
        socket_id as u64,
        data.as_ptr() as u64,
        data.len() as u64,
    )
}

/// Send all of `data`. Returns false if the connection was lost or the other
/// side took nothing for minutes. Waits as long as a slow receiver needs.
pub fn tcp_send_all(socket_id: u32, data: &[u8]) -> bool {
    tcp_send_all_with(socket_id, data, |_| true)
}

/// Like [`tcp_send_all`], but reports after every piece how many bytes have
/// been accepted so far. Sending ends if `progress` returns false.
pub fn tcp_send_all_with(socket_id: u32, data: &[u8], mut progress: impl FnMut(usize) -> bool) -> bool {
    const PIECE: usize = 256 * 1024;
    let mut done = 0;
    while done < data.len() {
        let end = data.len().min(done + PIECE);
        match tcp_send(socket_id, &data[done..end]) {
            0 | u32::MAX => return false,
            n => done = end.min(done + n as usize),
        }
        if !progress(done) {
            return false;
        }
    }
    true
}

/// How long the other side of a transfer may do nothing at all.
pub const TRANSFER_PATIENCE_MS: u32 = 120_000;

/// Receive data, and wait up to `patience_ms` for it. A single [`tcp_recv`]
/// gives up after a few seconds, which says nothing about the connection.
/// `Some(0)` is the end of the data. `None` if the connection was lost or
/// nothing came: what was received until then is not complete.
pub fn tcp_recv_wait(socket_id: u32, buf: &mut [u8], patience_ms: u32) -> Option<usize> {
    // Established, or only our own half is closed.
    const OPEN: core::ops::RangeInclusive<u32> = 2..=4;
    let begun = crate::sys::uptime_ms();
    loop {
        let n = tcp_recv(socket_id, buf);
        if n != u32::MAX {
            return Some(n as usize);
        }
        if !OPEN.contains(&tcp_status(socket_id)) || crate::sys::uptime_ms().wrapping_sub(begun) >= patience_ms {
            return None;
        }
        crate::process::sleep(1);
    }
}

/// Receive data from a TCP connection.
/// Returns bytes received, 0=EOF (remote closed), u32::MAX=error/timeout.
pub fn tcp_recv(socket_id: u32, buf: &mut [u8]) -> u32 {
    syscall3(
        SYS_TCP_RECV,
        socket_id as u64,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
    )
}

/// Check how many bytes are available to read without blocking.
/// Returns: >0 = bytes available, 0 = no data yet, u32::MAX-1 = EOF, u32::MAX = error.
pub fn tcp_recv_available(socket_id: u32) -> u32 {
    syscall1(SYS_TCP_RECV_AVAILABLE, socket_id as u64)
}

/// Close a TCP connection. Returns 0.
pub fn tcp_close(socket_id: u32) -> u32 {
    syscall1(SYS_TCP_CLOSE, socket_id as u64)
}

/// Get TCP connection state. Returns state enum as u32.
/// 0=Closed, 1=SynSent, 2=Established, etc. u32::MAX=not found.
pub fn tcp_status(socket_id: u32) -> u32 {
    syscall1(SYS_TCP_STATUS, socket_id as u64)
}

/// Listen on a TCP port. Returns listener socket_id or u32::MAX.
pub fn tcp_listen(port: u16, backlog: u16) -> u32 {
    syscall2(SYS_TCP_LISTEN, port as u64, backlog as u64)
}

/// Accept a connection from a listening socket. Blocks until a connection
/// arrives or timeout (30s). Returns (socket_id, remote_ip, remote_port)
/// or (u32::MAX, [0;4], 0) on error/timeout.
pub fn tcp_accept(listener_id: u32) -> (u32, [u8; 4], u16) {
    let mut result = [0u8; 12];
    let rc = syscall2(
        SYS_TCP_ACCEPT,
        listener_id as u64,
        result.as_mut_ptr() as u64,
    );
    if rc != 0 {
        return (u32::MAX, [0; 4], 0);
    }
    let sock_id = u32::from_le_bytes([result[0], result[1], result[2], result[3]]);
    let ip = [result[4], result[5], result[6], result[7]];
    let port = u16::from_le_bytes([result[8], result[9]]);
    (sock_id, ip, port)
}

/// Non-blocking accept. Returns immediately: (socket_id, remote_ip, remote_port)
/// if a connection is pending, or (u32::MAX, [0;4], 0) if none is ready yet.
pub fn tcp_accept_nowait(listener_id: u32) -> (u32, [u8; 4], u16) {
    let mut result = [0u8; 12];
    let rc = syscall2(
        SYS_TCP_ACCEPT_NOWAIT,
        listener_id as u64,
        result.as_mut_ptr() as u64,
    );
    if rc != 0 {
        return (u32::MAX, [0; 4], 0);
    }
    let sock_id = u32::from_le_bytes([result[0], result[1], result[2], result[3]]);
    let ip = [result[4], result[5], result[6], result[7]];
    let port = u16::from_le_bytes([result[8], result[9]]);
    (sock_id, ip, port)
}

/// TCP connection info returned by `tcp_list()`.
pub struct TcpConnInfo {
    pub local_ip: [u8; 4],
    pub local_port: u16,
    pub remote_ip: [u8; 4],
    pub remote_port: u16,
    pub state: u8,
    pub owner_tid: u8,
    pub recv_buf_len: u16,
}

/// List all active TCP connections/listeners. Returns a Vec of connection info.
pub fn tcp_list() -> alloc::vec::Vec<TcpConnInfo> {
    let mut buf = [0u8; 64 * 16]; // max 64 entries * 16 bytes each
    let count = syscall2(SYS_TCP_LIST, buf.as_mut_ptr() as u64, 64);
    let mut result = alloc::vec::Vec::new();
    for i in 0..count as usize {
        let off = i * 16;
        result.push(TcpConnInfo {
            local_ip: [buf[off], buf[off + 1], buf[off + 2], buf[off + 3]],
            local_port: u16::from_be_bytes([buf[off + 4], buf[off + 5]]),
            remote_ip: [buf[off + 6], buf[off + 7], buf[off + 8], buf[off + 9]],
            remote_port: u16::from_be_bytes([buf[off + 10], buf[off + 11]]),
            state: buf[off + 12],
            owner_tid: buf[off + 13],
            recv_buf_len: u16::from_le_bytes([buf[off + 14], buf[off + 15]]),
        });
    }
    result
}

// =========================================================================
// UDP
// =========================================================================

/// Bind to a UDP port (creates receive queue). Returns 0 on success.
pub fn udp_bind(port: u16) -> u32 {
    syscall1(SYS_UDP_BIND, port as u64)
}

/// Unbind a UDP port. Returns 0.
pub fn udp_unbind(port: u16) -> u32 {
    syscall1(SYS_UDP_UNBIND, port as u64)
}

/// Send a UDP datagram. Returns bytes sent or u32::MAX on error.
/// flags: bit 0 = force broadcast (bypass SO_BROADCAST check).
pub fn udp_sendto(dst_ip: &[u8; 4], dst_port: u16, src_port: u16, data: &[u8], flags: u32) -> u32 {
    // The kernel ABI carries a 32-bit data pointer; flag bit 31
    // (UDP_SEND_PTR64) appends its upper half so heap buffers above 4 GiB
    // are sent intact.
    #[repr(C)]
    struct UdpSendParams {
        dst_ip: [u8; 4],
        dst_port: u16,
        src_port: u16,
        data_ptr: u32,
        data_len: u32,
        flags: u32,
        data_ptr_hi: u32,
    }
    let ptr = data.as_ptr() as u64;
    let params = UdpSendParams {
        dst_ip: *dst_ip,
        dst_port,
        src_port,
        data_ptr: ptr as u32,
        data_len: data.len() as u32,
        flags: flags | 0x8000_0000,
        data_ptr_hi: (ptr >> 32) as u32,
    };
    syscall1(SYS_UDP_SENDTO, &params as *const _ as u64)
}

/// Send a UDP datagram over IPv6. Returns bytes sent or u32::MAX on error.
pub fn udp_sendto_v6(dst_ip: &[u8; 16], dst_port: u16, src_port: u16, data: &[u8]) -> u32 {
    #[repr(C)]
    struct UdpSendV6Params {
        dst_ip: [u8; 16],
        dst_port: u16,
        src_port: u16,
        data_ptr: u32,
        data_len: u32,
        data_ptr_hi: u32,
    }
    // Bit 31 of data_len announces data_ptr_hi (see udp_sendto).
    let ptr = data.as_ptr() as u64;
    let params = UdpSendV6Params {
        dst_ip: *dst_ip,
        dst_port,
        src_port,
        data_ptr: ptr as u32,
        data_len: data.len() as u32 | 0x8000_0000,
        data_ptr_hi: (ptr >> 32) as u32,
    };
    syscall1(SYS_UDP_SENDTO_V6, &params as *const _ as u64)
}

/// Receive a UDP datagram on a bound port.
/// Buffer receives: [src_ip:4, src_port:u16, payload_len:u16, payload...].
/// Returns total bytes written (8 + payload), 0=no data/timeout, u32::MAX=error.
pub fn udp_recvfrom(port: u16, buf: &mut [u8]) -> u32 {
    syscall3(
        SYS_UDP_RECVFROM,
        port as u64,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
    )
}

/// Receive a UDP datagram on a bound port with IPv6 source metadata.
/// Buffer receives: [src_ip:16, src_port:u16, payload_len:u16, payload...].
pub fn udp_recvfrom_v6(port: u16, buf: &mut [u8]) -> u32 {
    syscall3(
        SYS_UDP_RECVFROM_V6,
        port as u64,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
    )
}

/// Set UDP socket option on a bound port.
/// opt=1: SO_BROADCAST (val=1 enable, 0 disable).
/// opt=2: SO_RCVTIMEO (val=timeout in ms, 0=non-blocking).
/// Returns 0 on success, u32::MAX on error.
pub fn udp_set_opt(port: u16, opt: u32, val: u32) -> u32 {
    syscall3(SYS_UDP_SET_OPT, port as u64, opt as u64, val as u64)
}

/// UDP binding info returned by `udp_list()`.
pub struct UdpBindInfo {
    pub port: u16,
    pub owner_tid: u16,
    pub recv_queue_len: u16,
}

/// List all bound UDP ports. Returns a Vec of binding info.
pub fn udp_list() -> alloc::vec::Vec<UdpBindInfo> {
    let mut buf = [0u8; 64 * 8]; // max 64 entries * 8 bytes each
    let count = syscall2(SYS_UDP_LIST, buf.as_mut_ptr() as u64, 64);
    let mut result = alloc::vec::Vec::new();
    for i in 0..count as usize {
        let off = i * 8;
        result.push(UdpBindInfo {
            port: u16::from_le_bytes([buf[off], buf[off + 1]]),
            owner_tid: u16::from_le_bytes([buf[off + 2], buf[off + 3]]),
            recv_queue_len: u16::from_le_bytes([buf[off + 4], buf[off + 5]]),
        });
    }
    result
}

/// Network statistics snapshot.
pub struct NetStats {
    // NIC
    pub rx_packets: u64,
    pub tx_packets: u64,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub rx_errors: u64,
    pub tx_errors: u64,
    // TCP
    pub tcp_active_opens: u64,
    pub tcp_passive_opens: u64,
    pub tcp_segments_sent: u64,
    pub tcp_segments_recv: u64,
    pub tcp_retransmits: u64,
    pub tcp_resets_sent: u64,
    pub tcp_curr_established: u32,
    pub tcp_conn_errors: u32,
}

/// Get network protocol statistics.
pub fn net_stats() -> Option<NetStats> {
    let mut buf = [0u8; 104];
    let rc = syscall2(SYS_NET_STATS, buf.as_mut_ptr() as u64, 104);
    if rc != 0 {
        return None;
    }
    Some(NetStats {
        rx_packets: u64::from_le_bytes(buf[0..8].try_into().unwrap()),
        tx_packets: u64::from_le_bytes(buf[8..16].try_into().unwrap()),
        rx_bytes: u64::from_le_bytes(buf[16..24].try_into().unwrap()),
        tx_bytes: u64::from_le_bytes(buf[24..32].try_into().unwrap()),
        rx_errors: u64::from_le_bytes(buf[32..40].try_into().unwrap()),
        tx_errors: u64::from_le_bytes(buf[40..48].try_into().unwrap()),
        tcp_active_opens: u64::from_le_bytes(buf[48..56].try_into().unwrap()),
        tcp_passive_opens: u64::from_le_bytes(buf[56..64].try_into().unwrap()),
        tcp_segments_sent: u64::from_le_bytes(buf[64..72].try_into().unwrap()),
        tcp_segments_recv: u64::from_le_bytes(buf[72..80].try_into().unwrap()),
        tcp_retransmits: u64::from_le_bytes(buf[80..88].try_into().unwrap()),
        tcp_resets_sent: u64::from_le_bytes(buf[88..96].try_into().unwrap()),
        tcp_curr_established: u32::from_le_bytes(buf[96..100].try_into().unwrap()),
        tcp_conn_errors: u32::from_le_bytes(buf[100..104].try_into().unwrap()),
    })
}

// =========================================================================
// WiFi
// =========================================================================

/// WiFi state codes returned by [`wifi_state`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WifiState {
    Disconnected,
    Scanning,
    Associating,
    Authenticating,
    Connected,
}

pub use libwifi::WifiSecurity;

/// A matching device may still lack radio firmware or a usable data path.
pub fn wifi_detected() -> bool {
    matches!(syscall1(SYS_WIFI, 7), 1 | 2)
}

/// Intel model number, packaged firmware check and hardware radio block.
pub fn wifi_intel_diagnostic(index: u32) -> Option<(u16, bool, Option<bool>)> {
    wifi_intel_status(index).map(|(model, verified, blocked, _, _)| (model, verified, blocked))
}

/// Intel diagnostic record including scan phase and first-sweep beacon count (saturates at 511).
pub fn wifi_intel_status(index: u32) -> Option<(u16, bool, Option<bool>, u8, u16)> {
    let flags = syscall2(SYS_WIFI, 10, index as u64);
    if flags == 0 || flags == u32::MAX { return None; }
    Some((flags as u16, flags & (1 << 16) != 0, match (flags >> 17) & 3 {
        1 => Some(false), 2 => Some(true), _ => None,
    }, ((flags >> 19) & 7) as u8, ((flags >> 22) & 511) as u16))
}

/// True only if this boot explicitly requested the passive hardware test.
pub fn wifi_ax201_test_requested() -> bool {
    syscall1(SYS_WIFI, 13) == 1
}

/// Last AX201 startup or passive scan failure, if any.
pub fn wifi_ax201_reason(buf: &mut [u8]) -> Option<&str> {
    let n = syscall3(SYS_WIFI, 12, buf.as_mut_ptr() as u64, buf.len() as u64);
    if n == 0 || n == u32::MAX { return None; }
    core::str::from_utf8(buf.get(..n as usize)?).ok()
}

/// Why the last attempt to join a Wi-Fi network ended
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WifiRefusal {
    /// The password cannot belong to this network.
    Password,
    /// The access point now announces another name.
    Name,
    /// The access point now announces another protection.
    Protection,
    /// The network demands something that the driver does not offer.
    Unsupported,
    /// The access point did not let the computer in.
    Association,
    /// It ended while the keys were exchanged, often because of the password.
    Handshake,
}

/// `None` while an attempt runs, after success and after a disconnect
pub fn wifi_refusal() -> Option<WifiRefusal> {
    Some(match syscall1(SYS_WIFI, 14) {
        1 => WifiRefusal::Password,
        2 => WifiRefusal::Name,
        3 => WifiRefusal::Protection,
        4 => WifiRefusal::Unsupported,
        5 => WifiRefusal::Association,
        6 => WifiRefusal::Handshake,
        _ => return None,
    })
}

/// Realtek initialization stage and passive scan counters, when detected.
pub fn wifi_realtek_diagnostic(buf: &mut [u8]) -> Option<&str> {
    let n = syscall3(SYS_WIFI, 11, buf.as_mut_ptr() as u64, buf.len() as u64);
    if n == 0 || n == u32::MAX { return None; }
    core::str::from_utf8(buf.get(..n as usize)?).ok()
}

/// Information about a single scanned access point.
#[derive(Debug, Clone)]
pub struct BssInfo {
    pub bssid: [u8; 6],
    pub ssid: [u8; 32],
    pub ssid_len: usize,
    pub channel: u8,
    pub rssi: i8,
    pub security: WifiSecurity,
}

/// Check whether a WiFi driver is present.
pub fn wifi_available() -> bool {
    syscall1(SYS_WIFI, 0) == 1
}

/// Get the current WiFi state.
pub fn wifi_state() -> WifiState {
    match syscall1(SYS_WIFI, 1) {
        1 => WifiState::Scanning,
        2 => WifiState::Associating,
        3 => WifiState::Authenticating,
        4 => WifiState::Connected,
        _ => WifiState::Disconnected,
    }
}

/// Start a new WiFi scan.  Results become available via [`wifi_scan_results`].
pub fn wifi_scan() -> bool {
    syscall1(SYS_WIFI, 2) == 0
}

/// Read scanned access points.  Returns up to `max` entries.
pub fn wifi_scan_results(max: usize) -> alloc::vec::Vec<BssInfo> {
    if max == 0 {
        return alloc::vec::Vec::new();
    }
    let max = max.min(libwifi::SCAN_LIMIT);
    let mut buf = alloc::vec![0u8; max * libwifi::SCAN_ENTRY];
    let count = syscall3(SYS_WIFI, 3, buf.as_mut_ptr() as u64, buf.len() as u64) as usize;
    let count = count.min(max);
    let mut out = alloc::vec::Vec::with_capacity(count);
    for i in 0..count {
        let off = i * 48;
        let mut bssid = [0u8; 6];
        let mut ssid = [0u8; 32];
        bssid.copy_from_slice(&buf[off..off + 6]);
        ssid.copy_from_slice(&buf[off + 6..off + 38]);
        let ssid_len = buf[off + 38] as usize;
        let channel = buf[off + 39];
        let rssi = buf[off + 40] as i8;
        let security = WifiSecurity::from_wire(buf[off + 41]);
        out.push(BssInfo {
            bssid,
            ssid,
            ssid_len: ssid_len.min(32),
            channel,
            rssi,
            security,
        });
    }
    out
}

/// Connect to a WPA2 Personal network.
/// `ssid` and `password` must each be at most 32 / 64 bytes respectively.
/// The connection is asynchronous — poll [`wifi_state`] to track progress.
/// Returns 0 on success (parameters accepted), u32::MAX on invalid args.
pub fn wifi_connect(ssid: &str, password: &str) -> u32 {
    let ssid_b = ssid.as_bytes();
    let pw_b = password.as_bytes();
    if ssid_b.is_empty() || ssid_b.len() > 32 || pw_b.len() > 64 {
        return u32::MAX;
    }
    // buf layout: [ssid_len:1, ssid:32, pw_len:1, pw:64] = 98 bytes
    let mut buf = [0u8; 98];
    buf[0] = ssid_b.len() as u8;
    buf[1..1 + ssid_b.len()].copy_from_slice(ssid_b);
    buf[33] = pw_b.len() as u8;
    buf[34..34 + pw_b.len()].copy_from_slice(pw_b);
    let result = syscall3(SYS_WIFI, 4, buf.as_ptr() as u64, 98);
    for byte in &mut buf[34..] {
        unsafe { core::ptr::write_volatile(byte, 0) };
    }
    result
}

/// Check the negotiated-mode capabilities of the operational radio.
pub fn wifi_supports(security: WifiSecurity) -> bool {
    syscall3(SYS_WIFI, 9, security as u64, 0) == 1
}

/// Submit an exact selection. SSIDs are binary. No conversion to a string,
/// implicit fallback or truncation of credentials is performed.
pub fn wifi_join(bss: &BssInfo, credential: &[u8]) -> bool {
    if !(1..=32).contains(&bss.ssid_len) || !bss.security.accepts(credential) {
        return false;
    }
    let mut buf = [0u8; 105];
    buf[0] = bss.ssid_len as u8;
    buf[1..33].copy_from_slice(&bss.ssid);
    buf[33] = credential.len() as u8;
    buf[34..34+credential.len()].copy_from_slice(credential);
    buf[98..104].copy_from_slice(&bss.bssid);
    buf[104] = bss.security as u8;
    let rc = syscall3(SYS_WIFI, 8, buf.as_ptr() as u64, buf.len() as u64);
    for byte in &mut buf[34..98] {
        unsafe { core::ptr::write_volatile(byte, 0) };
    }
    rc == 0
}

/// Disconnect from the current WiFi network.
/// False if this program may not do that.
pub fn wifi_disconnect() -> bool {
    syscall1(SYS_WIFI, 5) == 0
}

/// WiFi connection status — SSID, BSSID, channel, and state.
pub struct WifiStatus {
    pub state: WifiState,
    pub connected: bool,
    pub channel: u8,
    pub bssid: [u8; 6],
    pub ssid: [u8; 32],
    pub ssid_len: usize,
}

/// Get the current connection status.
pub fn wifi_status() -> WifiStatus {
    let mut buf = [0u8; 48];
    syscall3(SYS_WIFI, 6, buf.as_mut_ptr() as u64, 48);
    let state = match buf[0] {
        1 => WifiState::Scanning,
        2 => WifiState::Associating,
        3 => WifiState::Authenticating,
        4 => WifiState::Connected,
        _ => WifiState::Disconnected,
    };
    let mut bssid = [0u8; 6];
    let mut ssid = [0u8; 32];
    bssid.copy_from_slice(&buf[4..10]);
    ssid.copy_from_slice(&buf[10..42]);
    WifiStatus {
        state,
        connected: buf[1] != 0,
        channel: buf[2],
        bssid,
        ssid,
        ssid_len: (buf[42] as usize).min(32),
    }
}

/// A non-blocking local UNIX stream in the LXE root filesystem. The listener
/// accepts only descendants of its creator. Accepted descriptors and the
/// listener are close-on-exec. Errors are negated Linux errno values.
pub struct LxeStream(u32);

/// Short-lived, fixed-size LXE transfer mapping. The peer may keep its
/// own mapping after the native endpoint releases this one. Do not expose
/// Rust references to bytes the other process can concurrently change.
pub struct LxeMapping {
    base: *mut u8,
    len: usize,
}

impl LxeMapping {
    pub fn len(&self) -> usize { self.len }

    pub fn read_at(&self, offset: usize, dest: &mut [u8]) -> bool {
        use core::sync::atomic::{AtomicU8, Ordering};
        if offset.saturating_add(dest.len()) > self.len { return false; }
        for (i, dst) in dest.iter_mut().enumerate() {
            // SAFETY: the live mapping pins all pages, with its size sealed.
            *dst = unsafe { AtomicU8::from_ptr(self.base.add(offset + i)) }.load(Ordering::Relaxed);
        }
        true
    }

    pub fn write_at(&self, offset: usize, data: &[u8]) -> bool {
        use core::sync::atomic::{AtomicU8, Ordering};
        if offset.saturating_add(data.len()) > self.len { return false; }
        for (i, &v) in data.iter().enumerate() {
            // SAFETY: same ownership and range check as read_at.
            unsafe { AtomicU8::from_ptr(self.base.add(offset + i)) }.store(v, Ordering::Relaxed);
        }
        true
    }
}

impl Drop for LxeMapping {
    fn drop(&mut self) {
        #[cfg(target_pointer_width = "64")]
        crate::process::munmap_large(self.base, self.len);
    }
}

impl LxeStream {
    /// Probe the anonymous buffer transport before negotiating it with a peer.
    pub fn supports_buffers(&self) -> bool {
        syscall4(SYS_LXE_UNIX, 4, self.0 as u64, 0, 0) == 0
    }

    /// Query support for small mappings with no persistent local descriptor.
    pub fn supports_mappings(&self) -> bool {
        syscall4(SYS_LXE_UNIX, 5, self.0 as u64, 0, 0) == 0
    }

    /// The peer receives the same SCM_RIGHTS packet as share_buffer. The
    /// sender owns a mapping directly instead of holding a file descriptor.
    pub fn share_mapping(&self, len: usize) -> Result<LxeMapping, i32> {
        if !(1..=1_048_576).contains(&len) { return Err(-22); }
        let mut addr = 0u64;
        let rc = syscall4(SYS_LXE_UNIX, 5, self.0 as u64, &mut addr as *mut u64 as u64, len as u64) as i32;
        if rc != 0 { return Err(rc); }
        if addr == 0 || addr % 4096 != 0 { return Err(-14); }
        Ok(LxeMapping { base: addr as *mut u8, len })
    }

    /// Queue a zero byte with one SCM_RIGHTS descriptor. The caller owns the
    /// returned fd. The extent is fixed and its contents are initially zero.
    pub fn share_buffer(&self, len: usize) -> Result<u32, i32> {
        if len == 0 { return Err(-22); }
        match syscall4(SYS_LXE_UNIX, 4, self.0 as u64, 0, len as u64) as i32 {
            n if n < 0 => Err(n),
            fd => Ok(fd as u32),
        }
    }

    /// Wait for Linux programs that descend from this thread. A name that
    /// begins with `@` is an abstract one, without a file.
    pub fn listen(path: &str) -> Result<Self, i32> {
        Self::listen_for(path, 0)
    }

    /// Wait for Linux programs that this process or its parent has started.
    pub fn listen_for_siblings(path: &str) -> Result<Self, i32> {
        Self::listen_for(path, 1)
    }

    fn listen_for(path: &str, family: u64) -> Result<Self, i32> {
        let hidden = path.len() > 1 && path.starts_with('@');
        if !(hidden || path.starts_with('/')) || path.len() > 107 || path.as_bytes().contains(&0) {
            return Err(-22);
        }
        let mut addr = [0u8; 110];
        addr[0] = 1; // AF_UNIX
        addr[2..2 + path.len()].copy_from_slice(path.as_bytes());
        let mut len = 3 + path.len();
        if hidden {
            // Every byte of an abstract name counts, so there is no NUL at the end.
            addr[2] = 0;
            len -= 1;
        }
        let fd = syscall4(SYS_LXE_UNIX, 0, family, addr.as_ptr() as u64, len as u64) as i32;
        if fd < 0 { Err(fd) } else { Ok(Self(fd as u32)) }
    }

    pub fn accept(&self) -> Result<Option<Self>, i32> {
        match syscall4(SYS_LXE_UNIX, 1, self.0 as u64, 0, 0) as i32 {
            -11 => Ok(None),
            n if n < 0 => Err(n),
            fd => Ok(Some(Self(fd as u32))),
        }
    }

    /// The descriptor moves into the result.
    pub fn from_raw(fd: u32) -> Self { Self(fd) }

    /// The caller has to close it.
    pub fn into_raw(self) -> u32 { core::mem::ManuallyDrop::new(self).0 }

    /// Bytes to read, or None when the peer has gone and all has been read.
    pub fn available(&self) -> Option<usize> {
        let n = syscall4(SYS_LXE_UNIX, 13, self.0 as u64, 0, 0) as i32;
        (n >= 0).then_some(n as usize)
    }

    /// Read bytes and the descriptors that came with the first of them.
    /// Returns the number of both. The caller owns the descriptors.
    pub fn receive(&self, out: &mut [u8], fds: &mut [u32; LXE_MAX_FDS]) -> Result<(usize, usize), i32> {
        let mut msg = LxeMessage { data: out.as_mut_ptr() as u64, len: out.len() as u64, count: 0, fds: [0; LXE_MAX_FDS] };
        let n = syscall4(SYS_LXE_UNIX, 6, self.0 as u64, &mut msg as *mut LxeMessage as u64, 0) as i32;
        if n < 0 { return Err(n); }
        *fds = msg.fds;
        Ok((n as usize, msg.count as usize))
    }

    /// Write bytes and pass descriptors with the first of them. The caller
    /// keeps its own. Nothing was passed unless the result is positive.
    pub fn send(&self, data: &[u8], fds: &[u32]) -> i32 {
        if fds.len() > LXE_MAX_FDS { return -22; }
        let mut msg = LxeMessage { data: data.as_ptr() as u64, len: data.len().min(65536) as u64, count: fds.len() as u64, fds: [0; LXE_MAX_FDS] };
        msg.fds[..fds.len()].copy_from_slice(fds);
        syscall4(SYS_LXE_UNIX, 7, self.0 as u64, &msg as *const LxeMessage as u64, 0) as i32
    }

    pub fn read(&self, out: &mut [u8]) -> i32 {
        syscall4(SYS_LXE_UNIX, 2, self.0 as u64, out.as_mut_ptr() as u64, out.len() as u64) as i32
    }

    pub fn write(&self, data: &[u8]) -> i32 {
        syscall4(SYS_LXE_UNIX, 3, self.0 as u64, data.as_ptr() as u64, data.len() as u64) as i32
    }
}

impl Drop for LxeStream {
    fn drop(&mut self) {
        crate::fs::close(self.0);
    }
}

pub const LXE_MAX_FDS: usize = 16;

#[repr(C)]
struct LxeMessage {
    data: u64,
    len: u64,
    count: u64,
    fds: [u32; LXE_MAX_FDS],
}

/// Open the graphics card for calculations on behalf of a Linux program.
/// The caller owns the descriptor. Fails when no driver offers one.
pub fn open_render_node() -> Result<u32, i32> {
    match syscall4(SYS_LXE_UNIX, 8, 0, 0, 0) as i32 {
        n if n < 0 => Err(n),
        fd => Ok(fd as u32),
    }
}

/// Memory of a Linux program, received as a descriptor. The program can
/// change it at any time, so there is only access through atomics.
#[cfg(target_pointer_width = "64")]
pub struct LxeBuffer {
    fd: u32,
    map: LxeMapping,
}

#[cfg(target_pointer_width = "64")]
impl LxeBuffer {
    /// A buffer of a graphics card. Takes the descriptor in any case.
    pub fn graphics(fd: u32) -> Result<Self, i32> {
        let size = syscall4(SYS_LXE_UNIX, 11, fd as u64, 0, 0) as i32;
        if size <= 0 {
            crate::fs::close(fd);
            return Err(if size == 0 { -22 } else { size });
        }
        let buffer = Self::memory(fd, size as usize)?;
        // Other files of a driver have a size too, but cannot do this.
        if !buffer.sync(true, false) || !buffer.sync(false, false) { return Err(-22); }
        Ok(buffer)
    }

    /// Shared memory of at least this size. Takes the descriptor in any case.
    pub fn memory(fd: u32, len: usize) -> Result<Self, i32> {
        let mut addr = 0u64;
        let rc = syscall4(SYS_LXE_UNIX, 9, fd as u64, &mut addr as *mut u64 as u64, len as u64) as i32;
        if rc != 0 || addr == 0 {
            crate::fs::close(fd);
            return Err(if rc == 0 { -14 } else { rc });
        }
        Ok(Self { fd, map: LxeMapping { base: addr as *mut u8, len } })
    }

    pub fn words(&self) -> &[core::sync::atomic::AtomicU32] {
        // SAFETY: page-aligned memory that stays mapped as long as self.
        unsafe { core::slice::from_raw_parts(self.map.base.cast(), self.map.len / 4) }
    }

    /// Enclose access by the processor. The beginning waits for the card.
    pub fn sync(&self, begin: bool, write: bool) -> bool {
        let flags = if write { 3u64 } else { 1 } | if begin { 0 } else { 4 };
        syscall4(SYS_LXE_UNIX, 10, self.fd as u64, &flags as *const u64 as u64, 0) as i32 == 0
    }

    /// Wake all programs that wait on this word with a shared futex.
    pub fn wake(&self, word: usize) {
        syscall4(SYS_LXE_UNIX, 12, 0, &self.words()[word] as *const _ as u64, 0);
    }
}

#[cfg(target_pointer_width = "64")]
impl Drop for LxeBuffer {
    fn drop(&mut self) {
        crate::fs::close(self.fd);
    }
}

/// Sleep until one of up to 64 TCP connections has data or has ended, at most
/// for `ms`. False if it could not wait.
#[cfg(target_pointer_width = "64")]
pub fn tcp_wait_readable(connections: &[u32], ms: u32) -> bool {
    syscall4(SYS_LXE_UNIX, 16, connections.len() as u64, connections.as_ptr() as u64, ms as u64) as i32 == 0
}

/// Whether a Linux program that descends from the caller is at the other end of
/// a connection. `local` says that it is an `LxeStream`, not a TCP one.
#[cfg(target_arch = "x86_64")]
pub fn lxe_is_own_program(connection: u32, local: bool) -> bool {
    syscall4(SYS_LXE_UNIX, 17, connection as u64, local as u64, 0) == 1
}

/// A shared memory segment (shmget) of the Linux program at the other end of
/// a connection. The program can change it at any time, so bytes are only
/// copied and never borrowed.
#[cfg(target_arch = "x86_64")]
pub struct LxeSegment {
    base: *mut u8,
    size: usize,
    read_only: bool,
}

#[cfg(target_arch = "x86_64")]
impl LxeSegment {
    /// With the rights of that program, which must descend from the caller.
    /// `local` says that the connection is an `LxeStream`, not a TCP one.
    pub fn attach(connection: u32, local: bool, segment: u32, read_only: bool) -> Result<Self, i32> {
        let mut args = [segment as u64, read_only as u64, local as u64];
        match syscall4(SYS_LXE_UNIX, 14, connection as u64, args.as_mut_ptr() as u64, 0) as i32 {
            0 => Ok(Self { base: args[0] as *mut u8, size: args[1] as usize, read_only }),
            code => Err(code),
        }
    }

    pub fn size(&self) -> usize { self.size }
    pub fn read_only(&self) -> bool { self.read_only }

    pub fn read(&self, at: usize, out: &mut [u8]) {
        assert!(at <= self.size && out.len() <= self.size - at);
        // SAFETY: inside of the mapping, which lives as long as self.
        unsafe { copy_shared(self.base.add(at), out.as_mut_ptr(), out.len()) }
    }

    pub fn write(&self, at: usize, data: &[u8]) {
        assert!(!self.read_only && at <= self.size && data.len() <= self.size - at);
        // SAFETY: inside of the mapping, which is writable and lives as long as self.
        unsafe { copy_shared(data.as_ptr(), self.base.add(at), data.len()) }
    }
}

/// Assembly, because another program may write to the memory meanwhile. For
/// Rust's own copies that would be undefined behavior.
#[cfg(target_arch = "x86_64")]
unsafe fn copy_shared(from: *const u8, to: *mut u8, len: usize) {
    core::arch::asm!("rep movsb", inout("rcx") len => _, inout("rsi") from => _, inout("rdi") to => _,
        options(nostack, preserves_flags));
}

#[cfg(target_arch = "x86_64")]
impl Drop for LxeSegment {
    fn drop(&mut self) {
        syscall4(SYS_LXE_UNIX, 15, 0, self.base as u64, 0);
    }
}

/// Query one SMB2 server for DFS storage referrals. No target is contacted.
/// The path starts with a single backslash. Returns the MS-DFSC response size.
pub fn smb_dfs(ip: [u8; 4], path: &str, response: &mut [u8]) -> Option<usize> {
    if path.len() > 512 || response.is_empty() { return None; }
    let mut request = [0u8; 516];
    request[..4].copy_from_slice(&ip);
    request[4..4 + path.len()].copy_from_slice(path.as_bytes());
    let n = syscall4(SYS_SMB_DFS, request.as_ptr() as u64, (4 + path.len()) as u64,
                     response.as_mut_ptr() as u64, response.len() as u64) as usize;
    (n >= 8 && n <= response.len() && n <= 65536).then_some(n)
}

/// Explicit IPv6 interface operations. Interface 1 is the active physical
/// backend, 2 loopback. Unsupported IDs fail instead of selecting another link.
fn ipv6_scoped(op:u32, ip:&[u8;16], interface:u32, timeout:u32, port:u16, source:u16, data:&[u8]) -> u32 {
    let mut p=[0u8;40]; p[..16].copy_from_slice(ip);
    p[16..20].copy_from_slice(&interface.to_le_bytes()); p[20..24].copy_from_slice(&timeout.to_le_bytes());
    p[24..26].copy_from_slice(&port.to_le_bytes()); p[26..28].copy_from_slice(&source.to_le_bytes());
    p[28..32].copy_from_slice(&(data.len() as u32).to_le_bytes()); p[32..40].copy_from_slice(&(data.as_ptr() as u64).to_le_bytes());
    syscall2(SYS_NET_CONFIG,op as u64,p.as_mut_ptr() as u64)
}
pub fn ping6_scoped(ip:&[u8;16], interface:u32, seq:u16, timeout_ms:u32) -> u32 { ipv6_scoped(29,ip,interface,timeout_ms,seq,0,&[]) }
pub fn tcp_connect_v6_scoped(ip:&[u8;16], interface:u32, port:u16, timeout_ms:u32) -> u32 { ipv6_scoped(30,ip,interface,timeout_ms,port,0,&[]) }
pub fn udp_sendto_v6_scoped(ip:&[u8;16], interface:u32, dst:u16, src:u16, data:&[u8]) -> u32 { ipv6_scoped(31,ip,interface,64,dst,src,data) }
/// Header: IPv6 source[16], source port:u16le, length:u16le, interface:u32le.
pub fn udp_recvfrom_v6_scoped(port:u16, interface:u32, buf:&mut[u8]) -> u32 {
    if buf.len() < 24 || buf.len() > u16::MAX as usize { return u32::MAX; }
    let mut p=[0u8;16]; p[..2].copy_from_slice(&port.to_le_bytes()); p[2..4].copy_from_slice(&(buf.len() as u16).to_le_bytes());
    p[4..8].copy_from_slice(&interface.to_le_bytes()); p[8..16].copy_from_slice(&(buf.as_mut_ptr() as u64).to_le_bytes());
    syscall2(SYS_NET_CONFIG,32,p.as_mut_ptr() as u64)
}

#[derive(Clone,Copy,Debug)]
pub struct TraceHop6 {pub from:[u8;16],pub kind:u8,pub rtt_us:u32}
/// One ICMPv6 hop-limit probe, private to the calling task, bounded by the kernel.
pub fn trace_probe_v6(ip:&[u8;16], interface:u32, hop:u8, sequence:u16, timeout_ms:u32) -> Option<TraceHop6> {
    let mut p=[0;32];p[..16].copy_from_slice(ip);p[16..20].copy_from_slice(&interface.to_le_bytes());p[20..24].copy_from_slice(&timeout_ms.to_le_bytes());p[24..26].copy_from_slice(&sequence.to_le_bytes());p[26]=hop;
    if syscall2(SYS_NET_CONFIG,33,p.as_mut_ptr() as u64)!=0{return None;}
    Some(TraceHop6{from:p[..16].try_into().ok()?,kind:p[16],rtt_us:u32::from_le_bytes(p[20..24].try_into().ok()?)})
}

pub fn udp_sendto_v6_hop(ip:&[u8;16],interface:u32,dst:u16,src:u16,data:&[u8],hop:u8)->u32{ipv6_scoped(31,ip,interface,hop.max(1) as u32,dst,src,data)}

/// Accept an IPv6 TCP peer using the existing 24-byte native ABI.
pub fn tcp_accept_v6(listener:u32)->(u32,[u8;16],u16){
    let mut out=[0u8;24];
    if syscall2(SYS_TCP_ACCEPT_V6,listener as u64,out.as_mut_ptr()as u64)!=0{return(u32::MAX,[0;16],0);}
    (u32::from_le_bytes(out[..4].try_into().unwrap()),out[4..20].try_into().unwrap(),u16::from_le_bytes([out[20],out[21]]))
}
