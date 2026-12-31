//! Networking syscall handlers.
//!
//! Covers general network config, TCP, UDP, DNS, DHCP, ARP, and
//! network polling/statistics.

use super::helpers::read_user_str;
#[allow(unused_imports)]
use super::helpers::{
    copy_to_user_bytes, copy_user_bytes, is_user_range_accessible, is_valid_user_ptr,
};

// Bound the copy size per syscall and keep the scratch buffer on the kernel
// stack. Large downloads call recv() thousands of times; heap-allocating a
// temporary buffer here makes Activity Mon show permanently committed kernel
// heap pages even after the TCP socket has been closed.
const TCP_RECV_COPY_CHUNK: usize = 64 * 1024;

// =========================================================================
// Networking (SYS_NET_*)
// =========================================================================

/// Operations that change system-wide network state or expose other users'
/// traffic are root only. The capability alone never grants this.
#[inline]
fn caller_is_root() -> bool {
    crate::task::scheduler::current_thread_is_root()
}

/// ARP requests a user / root may send per 10 seconds (op 23).
const ARP_USER_BUDGET: u32 = 768;
const ARP_ROOT_BUDGET: u32 = 3072;

/// UDP port the kernel's own DHCP client owns; nobody may bind it.
const DHCP_CLIENT_PORT: u32 = 68;

/// Service ports (below 1024) can only be bound by root, so a user cannot
/// squat on DNS, NTP or similar before the system service starts, or
/// intercept its traffic.
fn may_bind_port(port: u32) -> bool {
    bind_allowed(crate::task::scheduler::current_thread_uid(), port)
}

/// Policy behind [`may_bind_port`], separate so tests can vary the uid.
pub(crate) fn bind_allowed(uid: u16, port: u32) -> bool {
    port >= 1024 || uid == 0
}

/// `SYS_NET_CONFIG` commands that only root may use.
pub(crate) fn net_config_needs_root(cmd: u32) -> bool {
    matches!(cmd, 1 | 6 | 8 | 11 | 13 | 14 | 15 | 16 | 17 | 26 | 27 | 35 | 36 | 40 | 41 | 42)
}

/// `SYS_NET_CONFIG` commands for root or the active desktop user.
pub(crate) fn net_config_needs_desktop_user(cmd: u32) -> bool {
    matches!(cmd, 2 | 3 | 38)
}

/// Radio and adapter switches (WiFi connect/disconnect, NIC on/off) are
/// open to root and to the user who owns the active desktop session, like
/// the "network-control" action of a Linux desktop. Other users and the
/// login screen stay locked out; IP configuration remains root only.
fn caller_may_switch_network() -> bool {
    let uid = crate::task::scheduler::current_thread_uid();
    desktop_user_allowed(uid, super::sys_desktop_session(0))
}

/// Joining and leaving a wireless network, and nothing else of the network.
fn caller_may_choose_wifi() -> bool {
    let uid = crate::task::scheduler::current_thread_uid();
    wifi_choice_allowed(uid, super::sys_desktop_session(0), crate::task::users::driver_visit::is_current())
}

/// Policy behind [`caller_may_choose_wifi`]. During a visit of Remote Driver
/// Assistance nobody is signed in, and the person at the computer chooses the
/// network in its window. `visit`: the caller is the program of that visit.
pub(crate) fn wifi_choice_allowed(uid: u16, session: u32, visit: bool) -> bool {
    desktop_user_allowed(uid, session) || (visit && session == 0)
}

/// Policy behind [`caller_may_switch_network`]: `session` is the id from
/// `sys_desktop_session(0)` (generation << 16 | uid, 0 = no desktop).
pub(crate) fn desktop_user_allowed(uid: u16, session: u32) -> bool {
    uid == 0 || (session != 0 && session & 0xFFFF == uid as u32)
}

/// Result for a denied privileged operation.
const DENIED: u32 = u32::MAX;

/// sys_net_config - Get or set network configuration.
/// arg1=cmd (0=get, 1=set), arg2=buf_ptr (24 bytes: ip4+mask4+gw4+dns4+mac6+link1+pad1)
pub fn sys_net_config(cmd: u32, buf_ptr: u64) -> u32 {
    let stack = crate::net::namespace::current();
    let isolated = stack.id() != 0;
    // The physical adapter, its packet trace and caches belong exclusively
    // to the initial stack. Private stacks expose a single loopback link.
    if isolated {
        match cmd {
            0 | 7 | 10 | 29 | 30 | 31 | 32 | 33 => {}
            4 | 5 | 9 | 12 => return 0,
            _ => return u32::MAX,
        }
    }
    // Default deny: only the commands listed here are reachable by a user.
    // Everything that changes configuration or shows other users' traffic
    // needs root (1/2/3 config + NIC, 6/13 hosts + DNS cache, 8/11 interface
    // and IPv6 config, 14-17 packet trace, 26/27 passive fingerprinting).
    if net_config_needs_root(cmd) && !caller_is_root() {
        return DENIED;
    }
    if net_config_needs_desktop_user(cmd) && !caller_may_switch_network() {
        return DENIED;
    }
    match cmd {
        0 | 34 => {
            if buf_ptr == 0 {
                return u32::MAX;
            }
            let (cfg, wifi, generation) = if isolated { (stack.config(), false, 0) } else { crate::net::physical_config_identity() };
            let link_up = isolated || crate::drivers::network::link_up();
            let mut out = [0u8; 32];
            out[0..4].copy_from_slice(&cfg.ip.0);
            out[4..8].copy_from_slice(&cfg.mask.0);
            out[8..12].copy_from_slice(&cfg.gateway.0);
            out[12..16].copy_from_slice(&cfg.dns.0);
            out[16..22].copy_from_slice(&cfg.mac.0);
            out[22] = if link_up { 1 } else { 0 };
            out[23] = u8::from(wifi);
            out[24..32].copy_from_slice(&generation.to_le_bytes());
            let len = if cmd == 34 { 32 } else { 24 };
            if !copy_to_user_bytes(buf_ptr, &out[..len], len) {
                return u32::MAX;
            }
            0
        }
        // All adapters, 96 bytes each: config as above, then preferred,
        // static, enabled, length and text of the interface and driver names.
        37 => {
            if isolated { return 0; }
            crate::drivers::network::balance();
            let mut out = alloc::vec::Vec::new();
            for a in crate::drivers::network::adapters().into_iter().take(8) {
                let (cfg, generation) = if a.preferred {
                    let (cfg, _, generation) = crate::net::physical_config_identity();
                    (cfg, generation)
                } else {
                    match crate::net::links::state(a.mac) { Some(s) => s, None => continue }
                };
                let mut row = [0u8; 96];
                row[..4].copy_from_slice(&cfg.ip.0);
                row[4..8].copy_from_slice(&cfg.mask.0);
                row[8..12].copy_from_slice(&cfg.gateway.0);
                row[12..16].copy_from_slice(&cfg.dns.0);
                row[16..22].copy_from_slice(&a.mac);
                row[22] = a.link.into();
                row[23] = a.wifi.into();
                row[24..32].copy_from_slice(&generation.to_le_bytes());
                row[32] = a.preferred.into();
                row[33] = (crate::net::interfaces::profile(&a.name).method
                    == crate::net::interfaces::IfaceMethod::Static).into();
                row[34] = a.enabled.into();
                for (at, room, text) in [(35, 12, &a.name), (48, 47, &a.driver)] {
                    let n = text.len().min(room);
                    row[at] = n as u8;
                    row[at + 1..at + 1 + n].copy_from_slice(&text.as_bytes()[..n]);
                }
                out.extend_from_slice(&row);
            }
            if !out.is_empty() && !copy_to_user_bytes(buf_ptr, &out, 8 * 96) {
                return u32::MAX;
            }
            (out.len() / 96) as u32
        }
        // Counters and times to find out why a network stopped, without addresses
        #[cfg(target_arch = "x86_64")]
        39 => {
            use crate::net::health::{report, BYTES};
            if !isolated && copy_to_user_bytes(buf_ptr, &report(), BYTES) { 0 } else { u32::MAX }
        }
        // Switch one adapter on or off: hardware address and state.
        38 => {
            let Some(raw) = copy_user_bytes(buf_ptr, 7, 7) else { return u32::MAX };
            let mac = raw[..6].try_into().unwrap();
            if crate::drivers::network::set_adapter_enabled(mac, raw[6] != 0) { 0 } else { u32::MAX }
        }
        // Reapply the selected static profile for the observed physical generation.
        35 => {
            let Some(raw) = copy_user_bytes(buf_ptr, 8, 8) else { return u32::MAX };
            let generation = u64::from_le_bytes(raw[..8].try_into().unwrap());
            if crate::net::reapply_static_profile(generation) { 0 } else { u32::MAX }
        }
        // DHCP for a specific physical generation. First eight bytes are input;
        // the first 16 bytes of the same 24-byte buffer are overwritten on success.
        36 => {
            let Some(raw) = copy_user_bytes(buf_ptr, 8, 8) else { return u32::MAX };
            let generation = u64::from_le_bytes(raw[..8].try_into().unwrap());
            sys_net_dhcp_inner(buf_ptr, Some(generation))
        }
        // Another router (41) or name server (42), the address stays as it is
        41 | 42 => {
            let Some(raw) = copy_user_bytes(buf_ptr, 4, 4) else { return u32::MAX };
            let ip = Some(crate::net::types::Ipv4Addr(raw[..4].try_into().unwrap()));
            if cmd == 41 { crate::net::set_servers(ip, None) } else { crate::net::set_servers(None, ip) }
            0
        }
        // Renew the DHCP address of an adapter if it is time: 0 same, 1 changed, 2 ended
        40 => {
            let Some(raw) = copy_user_bytes(buf_ptr, 8, 8) else { return u32::MAX };
            crate::net::lease::keep(u64::from_le_bytes(raw[..8].try_into().unwrap())) as u32
        }
        1 => {
            if buf_ptr == 0 {
                return u32::MAX;
            }
            let raw = match copy_user_bytes(buf_ptr, 16, 16) {
                Some(v) => v,
                None => return u32::MAX,
            };
            let ip = [raw[0], raw[1], raw[2], raw[3]];
            let mask = [raw[4], raw[5], raw[6], raw[7]];
            let gw = [raw[8], raw[9], raw[10], raw[11]];
            let dns = [raw[12], raw[13], raw[14], raw[15]];
            crate::net::set_config(
                crate::net::types::Ipv4Addr(ip),
                crate::net::types::Ipv4Addr(mask),
                crate::net::types::Ipv4Addr(gw),
                crate::net::types::Ipv4Addr(dns),
            );
            0
        }
        2 => {
            // Disable NIC
            crate::drivers::network::set_enabled(false);
            0
        }
        3 => {
            // Enable NIC
            crate::drivers::network::set_enabled(true);
            0
        }
        4 => {
            // Query enabled state
            if crate::drivers::network::is_enabled() {
                1
            } else {
                0
            }
        }
        5 => {
            // Query hardware availability
            if crate::drivers::network::is_available() {
                1
            } else {
                0
            }
        }
        6 => {
            // Reload hosts file from disk
            crate::net::dns::load_hosts();
            0
        }
        13 => {
            // Flush the in-kernel DNS cache
            crate::net::dns::flush_cache();
            0
        }
        7 => {
            // Get interface configs. buf_ptr = output buffer, must hold N*128 bytes.
            // Returns number of interfaces written.
            if buf_ptr == 0 {
                return u32::MAX;
            }
            let mut tmp = [0u8; 8 * 128];
            let n = if isolated {
                let cfg = stack.config();
                tmp[..4].copy_from_slice(&[2, 2, b'l', b'o']);
                tmp[18..22].copy_from_slice(&cfg.ip.0);
                tmp[22..26].copy_from_slice(&cfg.mask.0);
                tmp[34] = cfg.ipv6_prefix_len;
                tmp[37..53].copy_from_slice(&cfg.ipv6_addr.0);
                1
            } else {
                crate::net::interfaces::serialize_configs(&mut tmp)
            };
            if !copy_to_user_bytes(buf_ptr, &tmp, 8 * 128) {
                return u32::MAX;
            }
            n
        }
        8 => {
            // Set interface configs and save to disk.
            // buf_ptr points to: [count:u32, entries: count*128 bytes]
            if buf_ptr == 0 {
                return u32::MAX;
            }
            let header = match copy_user_bytes(buf_ptr, 4, 4) {
                Some(v) => v,
                None => return u32::MAX,
            };
            let count = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
            if count == 0 || count > 8 {
                return u32::MAX;
            }
            let body = match copy_user_bytes(buf_ptr + 4, count as usize * 128, 8 * 128) {
                Some(v) => v,
                None => return u32::MAX,
            };
            crate::net::interfaces::apply_and_save(&body, count)
        }
        9 => {
            // Get NIC driver name. buf_ptr = output buffer (up to 64 bytes).
            // Returns name length, or 0 if no NIC.
            if buf_ptr == 0 {
                return 0;
            }
            {
                if let Some(name) = crate::drivers::network::driver_name() {
                    let bytes = name.as_bytes();
                    let len = bytes.len().min(64);
                    if !copy_to_user_bytes(buf_ptr, &bytes[..len], 64) {
                        return 0;
                    }
                    len as u32
                } else {
                    0
                }
            }
        }
        10 => {
            // Get IPv6 config. buf_ptr = output buffer (80 bytes):
            //   [0..16]:  link-local address
            //   [16..32]: global address
            //   [32]:     prefix length
            //   [33..35]: reserved
            //   [35..51]: gateway
            //   [51..67]: dns
            //   [67..80]: reserved
            if buf_ptr == 0 {
                return u32::MAX;
            }
            let cfg = stack.config();
            let mut out = [0u8; 67];
            out[0..16].copy_from_slice(&cfg.ipv6_link_local.0);
            out[16..32].copy_from_slice(&cfg.ipv6_addr.0);
            out[32] = cfg.ipv6_prefix_len;
            out[33] = 0;
            out[34] = 0;
            out[35..51].copy_from_slice(&cfg.ipv6_gateway.0);
            out[51..67].copy_from_slice(&cfg.ipv6_dns.0);
            if !copy_to_user_bytes(buf_ptr, &out, 67) {
                return u32::MAX;
            }
            0
        }
        11 => {
            // Set IPv6 config. buf_ptr = input buffer (49 bytes):
            //   [0..16]:  global address
            //   [16]:     prefix length
            //   [17..33]: gateway
            //   [33..49]: dns
            if buf_ptr == 0 {
                return u32::MAX;
            }
            let raw = match copy_user_bytes(buf_ptr, 49, 49) {
                Some(v) => v,
                None => return u32::MAX,
            };
            let mut addr = [0u8; 16];
            addr.copy_from_slice(&raw[0..16]);
            let prefix_len = raw[16];
            let mut gw = [0u8; 16];
            gw.copy_from_slice(&raw[17..33]);
            let mut dns = [0u8; 16];
            dns.copy_from_slice(&raw[33..49]);
            crate::net::set_config_v6(
                crate::net::types::Ipv6Addr(addr),
                prefix_len,
                crate::net::types::Ipv6Addr(gw),
                crate::net::types::Ipv6Addr(dns),
            );
            0
        }
        12 => {
            // Get NDP neighbor table. Same format as ARP (but 28 bytes per entry: ip6[16]+mac[6]+pad[6]).
            if buf_ptr == 0 {
                return u32::MAX;
            }
            let entries = crate::net::ndp::entries_aged();
            let count = entries.len().min(32);
            if count == 0 {
                return 0;
            }
            let mut out = [0u8; 32 * 28];
            for (i, (ip, mac, age_ms)) in entries.iter().enumerate().take(count) {
                let off = i * 28;
                out[off..off + 16].copy_from_slice(&ip.0);
                out[off + 16..off + 22].copy_from_slice(&mac.0);
                out[off+22..off+26].copy_from_slice(&age_ms.to_le_bytes());
                out[off+26..off+28].copy_from_slice(&1u16.to_le_bytes());
            }
            if !copy_to_user_bytes(buf_ptr, &out[..count * 28], 32 * 28) {
                return u32::MAX;
            }
            count as u32
        }
        14 => {
            crate::net::trace::set_enabled(true);
            0
        }
        15 => {
            crate::net::trace::set_enabled(false);
            0
        }
        16 => {
            crate::net::trace::clear();
            0
        }
        17 => {
            if buf_ptr == 0 {
                return u32::MAX;
            }
            let mut tmp = [0u8; crate::net::trace::ENTRY_SIZE * 64];
            let n = crate::net::trace::read_and_clear(&mut tmp);
            if !copy_to_user_bytes(buf_ptr, &tmp, crate::net::trace::ENTRY_SIZE * 64) {
                return u32::MAX;
            }
            n
        }
        // Traceroute probe. In (12 bytes): [ip:4, ttl:u8, proto:u8, seq:u16le,
        // timeout_ms:u32le]; proto 0 = ICMP echo, 1 = UDP, 2 = TCP SYN to
        // port 443, 3 = TCP SYN to port 80 (fixed ports: a TCP probe reports
        // SYN-ACK and RST alike as "reached", it is no port scanner). Out (same buffer, 12 bytes): [from_ip:4,
        // kind:u8 (0=reached, 1=time exceeded, 2=unreachable), pad:3,
        // rtt_us:u32le]. Returns 0 on an answer, u32::MAX on timeout.
        // Versioned IPv6 operations with an explicit runtime interface ID.
        33 => {
            let Some(p)=copy_user_bytes(buf_ptr,32,32) else{return u32::MAX};
            let ip=crate::net::types::Ipv6Addr(p[..16].try_into().unwrap());
            let scope=u32::from_le_bytes(p[16..20].try_into().unwrap());
            let timeout=u32::from_le_bytes(p[20..24].try_into().unwrap()).clamp(10,10_000);
            let sequence=u16::from_le_bytes([p[24],p[25]]);let hop=p[26];
            if !ipv6_scope_valid(ip,scope) || ip.is_multicast() || hop==0{return u32::MAX;}
            let hz=crate::arch::hal::timer_frequency_hz().max(1);
            let ticks=((timeout as u64*hz)/1000).max(1) as u32;
            match crate::net::icmpv6::trace_probe(ip,hop,sequence,ticks){
                Ok((from,kind,rtt))=>{let mut out=[0;32];out[..16].copy_from_slice(&from.0);out[16]=kind;
                    out[20..24].copy_from_slice(&((rtt as u64*1_000_000/hz).min(u32::MAX as u64)as u32).to_le_bytes());
                    if copy_to_user_bytes(buf_ptr,&out,32){0}else{u32::MAX}},
                Err(crate::net::icmp::TraceError::Throttled)=>u32::MAX-1,Err(_)=>u32::MAX,
            }
        }
        29 | 30 | 31 => sys_ipv6_scoped(cmd, buf_ptr),
        32 => {
            let Some(p) = copy_user_bytes(buf_ptr, 16, 16) else { return u32::MAX };
            let port = u16::from_le_bytes([p[0],p[1]]) as u32;
            let len = u16::from_le_bytes([p[2],p[3]]) as u32;
            let scope = u32::from_le_bytes(p[4..8].try_into().unwrap());
            let ptr = u64::from_le_bytes(p[8..16].try_into().unwrap());
            udp_recvfrom_v6_impl(port, ptr, len, true, scope)
        }
        22 => {
            let raw = match copy_user_bytes(buf_ptr, 12, 12) {
                Some(v) => v,
                None => return u32::MAX,
            };
            let ip = crate::net::types::Ipv4Addr([raw[0], raw[1], raw[2], raw[3]]);
            let ttl = raw[4].max(1);
            let proto = match raw[5] {
                0 => crate::net::icmp::TraceProto::Icmp,
                1 => crate::net::icmp::TraceProto::Udp,
                2 => crate::net::icmp::TraceProto::Tcp(443),
                3 => crate::net::icmp::TraceProto::Tcp(80),
                _ => return u32::MAX,
            };
            let seq = u16::from_le_bytes([raw[6], raw[7]]);
            let timeout_ms = u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]).clamp(10, 10_000);
            let hz = crate::arch::hal::timer_frequency_hz().max(1);
            let ticks = ((timeout_ms as u64 * hz) / 1000).max(1) as u32;
            let uid = crate::task::scheduler::current_thread_uid();
            let owner = crate::task::scheduler::current_tid();
            // A user may only trace targets on the local subnet or beyond it
            // through the normal route; never the host itself, loopback,
            // multicast or broadcast.
            let cfg = stack.config();
            let directed_broadcast = cfg.mask.to_u32().count_ones() < 31
                && cfg.mask.0 != [0; 4]
                && (ip.to_u32() & cfg.mask.to_u32()) == (cfg.ip.to_u32() & cfg.mask.to_u32())
                && ip.is_broadcast_for(cfg.mask);
            if ip.0 == [0; 4] || ip.0[0] == 127 || ip.is_multicast() || ip == cfg.ip || ip.0 == [255; 4] || directed_broadcast {
                return u32::MAX;
            }
            if !crate::drivers::network::is_available() || !crate::drivers::network::is_enabled() {
                return u32::MAX;
            }
            match crate::net::icmp::trace_probe(uid, owner, ip, ttl, seq, ticks, proto) {
                Ok((from, kind, rtt_ticks)) => {
                    let mut out = [0u8; 12];
                    out[0..4].copy_from_slice(&from.0);
                    out[4] = kind as u8;
                    let us = (rtt_ticks as u64 * 1_000_000 / hz).min(u32::MAX as u64) as u32;
                    out[8..12].copy_from_slice(&us.to_le_bytes());
                    if !copy_to_user_bytes(buf_ptr, &out, 12) {
                        return u32::MAX;
                    }
                    0
                }
                Err(crate::net::icmp::TraceError::Throttled) => u32::MAX - 1,
                Err(_) => u32::MAX,
            }
        }
        // ARP sweep. In (8 bytes): [start_ip:4, count:u32le] (count <= 256).
        // Broadcasts ARP requests for local-subnet addresses without waiting.
        // Returns the number of requests sent.
        23 => {
            let raw = match copy_user_bytes(buf_ptr, 8, 8) {
                Some(v) => v,
                None => return u32::MAX,
            };
            if !crate::drivers::network::is_available() || !crate::drivers::network::is_enabled() {
                return u32::MAX;
            }
            let start = crate::net::types::Ipv4Addr([raw[0], raw[1], raw[2], raw[3]]);
            let want = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]).min(256);
            // Budget of ARP requests per 10 s and user; a sweep is cut short
            // when the budget is used up, so a burst cannot flood the LAN.
            let uid = crate::task::scheduler::current_thread_uid();
            let hz = crate::arch::hal::timer_frequency_hz().max(1) as u32;
            let count = crate::net::osfp::rate_take(
                uid,
                crate::net::osfp::CLASS_ARP,
                want,
                ARP_USER_BUDGET,
                ARP_ROOT_BUDGET,
                hz.saturating_mul(10),
            );
            if count == 0 {
                return 0; // budget used up: nothing was sent
            }
            crate::net::arp::sweep(start, count)
        }
        // ARP table with ages. Buffer of 256 * 16 bytes; each entry
        // [ip:4, mac:6, pad:2, age_ms:u32le]. Returns the entry count.
        24 => {
            if buf_ptr == 0 {
                return u32::MAX;
            }
            let hz = crate::arch::hal::timer_frequency_hz().max(1);
            let entries = crate::net::arp::entries_with_age();
            let count = entries.len().min(256);
            let mut out = alloc::vec![0u8; count * 16];
            for (i, (ip, mac, age)) in entries.iter().take(count).enumerate() {
                let o = i * 16;
                out[o..o + 4].copy_from_slice(&ip.0);
                out[o + 4..o + 10].copy_from_slice(&mac.0);
                let ms = (*age as u64 * 1000 / hz).min(u32::MAX as u64) as u32;
                out[o + 12..o + 16].copy_from_slice(&ms.to_le_bytes());
            }
            if count > 0 && !copy_to_user_bytes(buf_ptr, &out, 256 * 16) {
                return u32::MAX;
            }
            count as u32
        }
        // OS-fingerprint probe (active). In/out buffer of 56 bytes.
        // In: [ip:4, port:u16le, variant:u8 (0..=3), pad:u8, timeout_ms:u32le].
        // Out on 0: one `osfp::Obs` record (56 bytes). Other returns:
        // u32::MAX - 1 throttled, - 2 target denied, - 3 no answer, MAX failed.
        // A user may probe the local subnet at a low rate; root any unicast
        // address at a higher one. Initial namespace only (checked above).
        25 => {
            let raw = match copy_user_bytes(buf_ptr, crate::net::osfp::OBS_SIZE, crate::net::osfp::OBS_SIZE) {
                Some(v) => v,
                None => return u32::MAX,
            };
            let ip = crate::net::types::Ipv4Addr([raw[0], raw[1], raw[2], raw[3]]);
            let port = u16::from_le_bytes([raw[4], raw[5]]);
            let variant = raw[6];
            let timeout_ms = u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]).clamp(50, 5_000);
            if !crate::drivers::network::is_available() || !crate::drivers::network::is_enabled() {
                return u32::MAX;
            }
            let uid = crate::task::scheduler::current_thread_uid();
            let hz = crate::arch::hal::timer_frequency_hz().max(1);
            let ticks = ((timeout_ms as u64 * hz) / 1000).max(1) as u32;
            match crate::net::osfp::probe(&stack, uid, ip, port, variant, ticks) {
                Ok(obs) => {
                    let mut out = [0u8; crate::net::osfp::OBS_SIZE];
                    obs.write_to(&mut out);
                    if !copy_to_user_bytes(buf_ptr, &out, out.len()) {
                        return u32::MAX;
                    }
                    0
                }
                Err(crate::net::osfp::ProbeError::Throttled) => u32::MAX - 1,
                Err(crate::net::osfp::ProbeError::Denied) => u32::MAX - 2,
                Err(crate::net::osfp::ProbeError::Timeout) => u32::MAX - 3,
                Err(crate::net::osfp::ProbeError::Failed) => u32::MAX,
            }
        }
        // Passive OS-fingerprint collection control. Root only: it exposes
        // headers of traffic other users cause. In: 1 byte, 0 = off (and
        // forget), 1 = on, 2 = query (returns 0/1).
        26 => {
            if !crate::task::scheduler::current_thread_is_root() {
                return u32::MAX;
            }
            let raw = match copy_user_bytes(buf_ptr, 1, 1) {
                Some(v) => v,
                None => return u32::MAX,
            };
            match raw[0] {
                0 => {
                    crate::net::osfp::set_passive(false);
                    0
                }
                1 => {
                    crate::net::osfp::set_passive(true);
                    0
                }
                2 => crate::net::osfp::passive_enabled() as u32,
                _ => u32::MAX,
            }
        }
        // Read and clear passive observations. Root only. Buffer of
        // 16 * 56 bytes; returns the number of records written.
        27 => {
            if !crate::task::scheduler::current_thread_is_root() {
                return u32::MAX;
            }
            let mut out = [0u8; crate::net::osfp::OBS_SIZE * 16];
            if !is_user_range_accessible(buf_ptr, out.len() as u64) {
                return u32::MAX;
            }
            let n = crate::net::osfp::take_passive(&mut out);
            if n > 0 && !copy_to_user_bytes(buf_ptr, &out, out.len()) {
                return u32::MAX;
            }
            n as u32
        }
        // SYN scan of one TCP port. In: 12 bytes [ip:4, port:u16le, pad:2,
        // timeout_ms:u32le]. Returns 0 = open (SYN-ACK), 1 = closed (RST),
        // u32::MAX - 1 throttled, - 2 target denied, - 3 no answer
        // (filtered or host down), MAX failed. Same target rules as op 25:
        // users stay on the local subnet, root may reach any unicast
        // address; never broadcast, multicast, loopback or the host itself.
        // Own rate bucket (200/s user, 1000/s root). No connection is made.
        28 => {
            let raw = match copy_user_bytes(buf_ptr, 12, 12) {
                Some(v) => v,
                None => return u32::MAX,
            };
            let ip = crate::net::types::Ipv4Addr([raw[0], raw[1], raw[2], raw[3]]);
            let port = u16::from_le_bytes([raw[4], raw[5]]);
            let timeout_ms = u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]).clamp(50, 5_000);
            if !crate::drivers::network::is_available() || !crate::drivers::network::is_enabled() {
                return u32::MAX;
            }
            let uid = crate::task::scheduler::current_thread_uid();
            let hz = crate::arch::hal::timer_frequency_hz().max(1);
            let ticks = ((timeout_ms as u64 * hz) / 1000).max(1) as u32;
            match crate::net::osfp::scan_probe(&stack, uid, ip, port, ticks) {
                Ok(true) => 0,
                Ok(false) => 1,
                Err(crate::net::osfp::ProbeError::Throttled) => u32::MAX - 1,
                Err(crate::net::osfp::ProbeError::Denied) => u32::MAX - 2,
                Err(crate::net::osfp::ProbeError::Timeout) => u32::MAX - 3,
                Err(crate::net::osfp::ProbeError::Failed) => u32::MAX,
            }
        }
        _ => u32::MAX,
    }
}

/// sys_net_ping - ICMP ping. arg1=ip_ptr(4 bytes), arg2=seq, arg3=timeout_ticks
/// Returns RTT in ticks, or u32::MAX on timeout.
pub fn sys_net_ping(ip_ptr: u64, seq: u32, timeout: u32) -> u32 {
    if ip_ptr == 0 {
        return u32::MAX;
    }
    let raw = match copy_user_bytes(ip_ptr, 4, 4) {
        Some(v) => v,
        None => return u32::MAX,
    };
    let ip = crate::net::types::Ipv4Addr([raw[0], raw[1], raw[2], raw[3]]);
    match crate::net::icmp::ping(ip, seq as u16, timeout) {
        Some((rtt, _ttl)) => rtt,
        None => u32::MAX,
    }
}

/// sys_net_dhcp - DHCP discovery. arg1=buf_ptr (16 bytes: ip+mask+gw+dns)
/// Returns 0 on success, applies config automatically.
/// Error codes:
///   1 = no NIC hardware available
///   2 = NIC disabled
///   3 = DISCOVER timed out (no server responded)
///   4 = REQUEST timed out (no ACK after OFFER)
///   u32::MAX = other / unknown error
pub fn sys_net_dhcp(buf_ptr: u64) -> u32 {
    // The same as operation 36 of SYS_NET_CONFIG
    if net_config_needs_root(36) && !caller_is_root() {
        return DENIED;
    }
    sys_net_dhcp_inner(buf_ptr, None)
}

fn sys_net_dhcp_inner(buf_ptr: u64, generation: Option<u64>) -> u32 {
    if crate::net::namespace::current().id() != 0 { return u32::MAX; }
    // Another adapter than the preferred one has its own state.
    if generation.is_none_or(|g| g == crate::net::physical_generation()) {
        if !crate::drivers::network::is_available() {
            return 1;
        }
        if !crate::drivers::network::is_enabled() {
            return 2;
        }
    }
    let answer = crate::net::dhcp::discover(generation);
    #[cfg(target_arch = "x86_64")]
    crate::net::health::leased(answer.is_ok());
    match answer {
        Ok(result) => {
            if !crate::net::lease::obtained(&result) { return u32::MAX; }
            if buf_ptr != 0 {
                let mut out = [0u8; 16];
                out[0..4].copy_from_slice(&result.ip.0);
                out[4..8].copy_from_slice(&result.mask.0);
                out[8..12].copy_from_slice(&result.gateway.0);
                out[12..16].copy_from_slice(&result.dns.0);
                // DHCP config is already applied above; ignore copy failure and
                // still report success.
                copy_to_user_bytes(buf_ptr, &out, 16);
            }
            0
        }
        Err(msg) => {
            if msg.contains("OFFER") {
                3
            } else if msg.contains("ACK") {
                4
            } else {
                u32::MAX
            }
        }
    }
}

/// sys_net_dns - DNS resolve. arg1=hostname_ptr, arg2=result_ptr(4 bytes)
pub fn sys_net_dns(hostname_ptr: u64, result_ptr: u64) -> u32 {
    let hostname = unsafe { read_user_str(hostname_ptr) };
    match crate::net::dns::resolve(hostname) {
        Ok(ip) => {
            if result_ptr != 0 && !copy_to_user_bytes(result_ptr, &ip.0, 4) {
                return u32::MAX;
            }
            0
        }
        Err(_) => u32::MAX,
    }
}

// =========================================================================
// TCP Networking (SYS_TCP_*)
// =========================================================================

/// sys_tcp_connect - Connect to a remote host.
/// arg1=params_ptr: [ip:4, port:u16, pad:u16, timeout:u32] = 12 bytes
/// Returns socket_id or u32::MAX on error.
pub fn sys_tcp_connect(params_ptr: u64) -> u32 {
    if params_ptr == 0 {
        return u32::MAX;
    }
    let params = match copy_user_bytes(params_ptr, 12, 12) {
        Some(v) => v,
        None => return u32::MAX,
    };
    let ip = crate::net::types::Ipv4Addr([params[0], params[1], params[2], params[3]]);
    let port = u16::from_le_bytes([params[4], params[5]]);
    let timeout = u32::from_le_bytes([params[8], params[9], params[10], params[11]]);
    let pit_hz = crate::arch::hal::timer_frequency_hz() as u32;
    let timeout_ticks = if timeout == 0 {
        pit_hz
    } else {
        timeout * pit_hz / 1000
    };
    crate::net::tcp::connect(ip, port, timeout_ticks)
}

/// sys_tcp_send - Send data on TCP connection.
/// arg1=socket_id, arg2=buf_ptr, arg3=len
/// Returns the bytes that were accepted, or u32::MAX on error. Waits for a slow
/// receiver, but not until it has everything.
pub fn sys_tcp_send(socket_id: u32, buf_ptr: u64, len: u32) -> u32 {
    if buf_ptr == 0 || len == 0 {
        return 0;
    }
    // Validate the whole user range is mapped, then hand it straight to the TCP
    // stack (which buffers/segments it internally, up to MAX_SEND_BUF = 2 MiB).
    // This preserves the original "send up to `len` bytes in one call" behavior
    // — a single stream write may be far larger than any fixed chunk — while
    // ensuring an unmapped page returns an error instead of faulting the kernel.
    if !is_user_range_accessible(buf_ptr, len as u64) {
        return 0;
    }
    let buf = unsafe { core::slice::from_raw_parts(buf_ptr as usize as *const u8, len as usize) };
    let patience = crate::net::tcp::stream::PATIENCE_MS * crate::arch::hal::timer_frequency_hz() / 1000;
    let result = crate::net::tcp::send(socket_id, buf, patience as u32);
    if result != u32::MAX && result > 0 {
        crate::task::scheduler::record_net_tx(result as u64);
    }
    result
}

/// sys_tcp_recv - Receive data from TCP connection.
/// arg1=socket_id, arg2=buf_ptr, arg3=len
/// Returns bytes received, 0=EOF, u32::MAX=error.
pub fn sys_tcp_recv(socket_id: u32, buf_ptr: u64, len: u32) -> u32 {
    if buf_ptr == 0 || len == 0 {
        return u32::MAX;
    }
    let recv_len = (len as usize).min(TCP_RECV_COPY_CHUNK);
    if !is_valid_user_ptr(buf_ptr, recv_len as u64) {
        return u32::MAX;
    }

    let mut buf = [0u8; TCP_RECV_COPY_CHUNK];
    let result = crate::net::tcp::recv(socket_id, &mut buf[..recv_len], 3000); // 3s timeout (3000 ticks @ 1 kHz)
    if result != u32::MAX && result > 0 {
        let n = result as usize;
        if !copy_to_user_bytes(buf_ptr, &buf[..n], n) {
            return u32::MAX;
        }
    }
    if result != u32::MAX && result > 0 {
        crate::task::scheduler::record_net_rx(result as u64);
    }
    result
}

/// sys_tcp_close - Close TCP connection. arg1=socket_id.
pub fn sys_tcp_close(socket_id: u32) -> u32 {
    crate::net::tcp::close(socket_id)
}

/// sys_tcp_status - Get TCP connection state. arg1=socket_id.
/// Returns state enum as u32, or u32::MAX if not found.
pub fn sys_tcp_status(socket_id: u32) -> u32 {
    crate::net::tcp::status(socket_id)
}

/// sys_tcp_recv_available - Check bytes available to read.
/// Returns: >0 = bytes available, 0 = no data, u32::MAX-1 = EOF, u32::MAX = error.
pub fn sys_tcp_recv_available(socket_id: u32) -> u32 {
    crate::net::tcp::recv_available(socket_id)
}

/// sys_tcp_shutdown_wr - Half-close (send FIN, don't block).
/// arg1=socket_id. Returns 0 on success.
pub fn sys_tcp_shutdown_wr(socket_id: u32) -> u32 {
    crate::net::tcp::shutdown_write(socket_id)
}

/// sys_local_only - With `set` 1 this process and those that it starts listen
/// only for connections of the same user on this computer, for good.
/// Returns 1 if that is so.
pub fn sys_local_only(set: u32) -> u32 {
    if set == 1 {
        crate::task::scheduler::listen_only_locally();
    }
    crate::task::scheduler::listens_only_locally() as u32
}

/// sys_draw_only - With `set` 1 this process and those that it starts make only
/// the calls in `task::draw_only`, for good. Returns 1 if that is so.
pub fn sys_draw_only(set: u32) -> u32 {
    if set == 1 {
        crate::task::draw_only::enter();
    }
    crate::task::draw_only::is_current() as u32
}

/// sys_tcp_listen - Listen on a TCP port for incoming connections.
/// arg1=port, arg2=backlog. Returns listener socket_id or u32::MAX on error.
pub fn sys_tcp_listen(port: u32, backlog: u32) -> u32 {
    if port == 0 || port > 65535 || !may_bind_port(port) {
        return u32::MAX;
    }
    crate::net::tcp::listen(port as u16, backlog.min(16) as u16)
}

/// sys_tcp_listen_local - Like sys_tcp_listen, but only for connections of the
/// same user on this computer.
pub fn sys_tcp_listen_local(port: u32, backlog: u32) -> u32 {
    if port == 0 || port > 65535 || !may_bind_port(port) {
        return u32::MAX;
    }
    crate::net::tcp::connect::listen_on(port as u16, backlog.min(16) as u16, None, [true; 2], true)
}

/// sys_tcp_accept - Accept a connection from a listening socket.
/// arg1=listener_id, arg2=result_ptr (12 bytes: [socket_id:u32, ip:[u8;4], port:u16, pad:u16])
/// Returns 0 on success, u32::MAX on timeout/error.
pub fn sys_tcp_accept(listener_id: u32, result_ptr: u64) -> u32 {
    if result_ptr == 0 {
        return u32::MAX;
    }
    let pit_hz = crate::arch::hal::timer_frequency_hz() as u32;
    let timeout_ticks = 30 * pit_hz; // 30 second timeout
    let (sock_id, remote_ip, remote_port) = crate::net::tcp::accept(listener_id, timeout_ticks);
    if sock_id == u32::MAX {
        return u32::MAX - 1; // timeout / no pending connection
    }
    // Write result to user buffer
    let mut out = [0u8; 12];
    out[0..4].copy_from_slice(&sock_id.to_le_bytes());
    out[4..8].copy_from_slice(remote_ip.as_bytes());
    out[8..10].copy_from_slice(&remote_port.to_le_bytes());
    // out[10], out[11] already 0
    if !copy_to_user_bytes(result_ptr, &out, 12) {
        return u32::MAX;
    }
    0
}

/// sys_tcp_accept_v6 - Accept an IPv6 connection from a listening socket.
/// arg1=listener_id, arg2=result_ptr (24 bytes: [socket_id:u32, ip:[u8;16], port:u16, pad:u16])
pub fn sys_tcp_accept_v6(listener_id: u32, result_ptr: u64) -> u32 {
    if result_ptr == 0 {
        return u32::MAX;
    }
    let pit_hz = crate::arch::hal::timer_frequency_hz() as u32;
    let timeout_ticks = 30 * pit_hz;
    let (sock_id, remote_ip, remote_port) = crate::net::tcp::accept_v6(listener_id, timeout_ticks);
    if sock_id == u32::MAX {
        return u32::MAX - 1;
    }
    let mut out = [0u8; 24];
    out[0..4].copy_from_slice(&sock_id.to_le_bytes());
    out[4..20].copy_from_slice(remote_ip.as_bytes());
    out[20..22].copy_from_slice(&remote_port.to_le_bytes());
    // out[22], out[23] already 0
    if !copy_to_user_bytes(result_ptr, &out, 24) {
        return u32::MAX;
    }
    0
}

/// sys_tcp_accept_nowait - Non-blocking accept: returns immediately.
/// arg1=listener_id, arg2=result_ptr (12 bytes, same as sys_tcp_accept)
/// Returns 0 if a connection was accepted, u32::MAX if none pending.
pub fn sys_tcp_accept_nowait(listener_id: u32, result_ptr: u64) -> u32 {
    if result_ptr == 0 {
        return u32::MAX;
    }
    // Use a 0-tick timeout so the accept loop returns immediately if nothing is ready.
    let (sock_id, remote_ip, remote_port) = crate::net::tcp::accept(listener_id, 0);
    if sock_id == u32::MAX {
        return u32::MAX - 1; // no pending connection
    }
    let mut out = [0u8; 12];
    out[0..4].copy_from_slice(&sock_id.to_le_bytes());
    out[4..8].copy_from_slice(remote_ip.as_bytes());
    out[8..10].copy_from_slice(&remote_port.to_le_bytes());
    // out[10], out[11] already 0
    if !copy_to_user_bytes(result_ptr, &out, 12) {
        return u32::MAX;
    }
    0
}

/// sys_tcp_list - List all TCP connections.
/// arg1=buf_ptr, arg2=max_entries. Each entry is 16 bytes:
///   [local_ip:4, local_port:u16, remote_ip:4, remote_port:u16, state:u8, owner_tid_lo:u8, recv_buf_len:u16]
/// The extended format adds the full owner TID at offset 16 (20 bytes per entry).
/// Returns number of entries written.
pub fn sys_tcp_list(buf_ptr: u64, max_entries: u32, extended: bool) -> u32 {
    if buf_ptr == 0 || max_entries == 0 {
        return 0;
    }
    let conns = crate::net::tcp::list_connections();
    let count = conns.len().min(max_entries as usize);
    if count == 0 {
        return 0;
    }
    // Keep the original record intact for existing callers. The extended
    // record appends a little-endian owner from the same locked snapshot.
    let stride = if extended { 20 } else { 16 };
    let mut buf = alloc::vec![0u8; count * stride];

    for (i, info) in conns.iter().take(count).enumerate() {
        let off = i * stride;
        buf[off..off + 4].copy_from_slice(info.local_ip.as_bytes());
        let lp = info.local_port.to_be_bytes();
        buf[off + 4] = lp[0];
        buf[off + 5] = lp[1];
        buf[off + 6..off + 10].copy_from_slice(info.remote_ip.as_bytes());
        let rp = info.remote_port.to_be_bytes();
        buf[off + 10] = rp[0];
        buf[off + 11] = rp[1];
        buf[off + 12] = info.state as u8;
        buf[off + 13] = (info.owner_tid & 0xFF) as u8;
        let recv_len = (info.recv_buf_len.min(u16::MAX as usize) as u16).to_le_bytes();
        buf[off + 14] = recv_len[0];
        buf[off + 15] = recv_len[1];
        if extended {
            buf[off + 16..off + 20].copy_from_slice(&info.owner_tid.to_le_bytes());
        }
    }

    if !copy_to_user_bytes(buf_ptr, &buf, buf.len()) {
        return 0;
    }
    count as u32
}

/// sys_net_poll - Process pending network packets.
/// Triggers E1000 RX ring processing and TCP packet dispatch.
pub fn sys_net_poll() -> u32 {
    crate::net::poll();
    0
}

// =========================================================================
// UDP Networking (SYS_UDP_*)
// =========================================================================

/// sys_udp_bind - Bind to a UDP port (creates receive queue).
/// arg1=port. Returns 0 on success, u32::MAX if already bound or invalid.
pub fn sys_udp_bind(port: u32) -> u32 {
    if port == 0 || port > 65535 || !may_bind_port(port) || port == DHCP_CLIENT_PORT {
        return u32::MAX;
    }
    if crate::net::udp::bind(port as u16) {
        0
    } else {
        u32::MAX
    }
}

/// sys_udp_unbind - Unbind a UDP port.
/// arg1=port. Returns 0.
pub fn sys_udp_unbind(port: u32) -> u32 {
    if port > 65535 || !crate::net::udp::open_to_current(port as u16) {
        return u32::MAX;
    }
    crate::net::udp::unbind(port as u16);
    0
}

/// sys_udp_sendto - Send a UDP datagram.
/// arg1=params_ptr: [dst_ip:4, dst_port:u16, src_port:u16, data_ptr:u32, data_len:u32, flags:u32] = 20 bytes
/// flags: bit 0 = force broadcast (bypass SO_BROADCAST check).
/// Returns bytes sent or u32::MAX on error.
/// `sys_udp_sendto` flag: the params block is 24 bytes and carries the upper
/// 32 bits of `data_ptr` at offset 20.
pub const UDP_SEND_PTR64: u32 = 0x8000_0000;

pub fn sys_udp_sendto(params_ptr: u64) -> u32 {
    if params_ptr == 0 {
        return u32::MAX;
    }
    let params = match copy_user_bytes(params_ptr, 20, 20) {
        Some(v) => v,
        None => return u32::MAX,
    };

    let dst_ip = crate::net::types::Ipv4Addr([params[0], params[1], params[2], params[3]]);
    let dst_port = u16::from_le_bytes([params[4], params[5]]);
    let src_port = u16::from_le_bytes([params[6], params[7]]);
    let mut data_ptr = u32::from_le_bytes([params[8], params[9], params[10], params[11]]) as u64;
    let data_len = u32::from_le_bytes([params[12], params[13], params[14], params[15]]);
    let flags = u32::from_le_bytes([params[16], params[17], params[18], params[19]]);
    // UDP_SEND_PTR64: a 24-byte block whose last word holds the upper half
    // of data_ptr, so 64-bit callers can send from buffers above 4 GiB.
    if flags & UDP_SEND_PTR64 != 0 {
        let Some(ext) = copy_user_bytes(params_ptr, 24, 24) else { return u32::MAX };
        data_ptr |= (u32::from_le_bytes([ext[20], ext[21], ext[22], ext[23]]) as u64) << 32;
    }

    if data_ptr == 0 || data_len == 0 {
        return 0;
    }
    if data_len > 1472 {
        return u32::MAX;
    } // Max UDP payload (1500 - 20 IP - 8 UDP)

    let data = match copy_user_bytes(data_ptr, data_len as usize, 1472) {
        Some(v) => v,
        None => return u32::MAX,
    };

    if !crate::net::udp::open_to_current(src_port) {
        return u32::MAX;
    }
    let ok = if flags & 1 != 0 {
        // Force broadcast flag — skip SO_BROADCAST check
        crate::net::udp::send_unchecked(dst_ip, src_port, dst_port, &data)
    } else {
        crate::net::udp::send(dst_ip, src_port, dst_port, &data)
    };

    if ok {
        crate::task::scheduler::record_net_tx(data_len as u64);
        data_len
    } else {
        u32::MAX
    }
}

/// sys_udp_recvfrom - Receive a UDP datagram on a bound port.
/// arg1=port, arg2=buf_ptr, arg3=buf_len.
/// Writes header [src_ip:4, src_port:u16, payload_len:u16] (8 bytes) then payload.
/// Returns total bytes written (8 + payload), 0 = no data/timeout, u32::MAX = error.
pub fn sys_udp_recvfrom(port: u32, buf_ptr: u64, buf_len: u32) -> u32 {
    if port == 0 || port > 65535 || buf_ptr == 0 || buf_len < 8 {
        return u32::MAX;
    }

    let port16 = port as u16;
    let Some((user, timeout_ms)) = crate::net::udp::settings_for_current(port16) else {
        return u32::MAX;
    };

    let dgram = if timeout_ms == 0 {
        // Non-blocking: poll once then try
        crate::net::poll();
        crate::net::udp::recv_as(port16, Some(user))
    } else {
        let timeout_ticks = timeout_ms * crate::arch::hal::timer_frequency_hz() as u32 / 1000;
        crate::net::udp::recv_timeout(port16, Some(user), if timeout_ticks == 0 { 1 } else { timeout_ticks })
    };

    match dgram {
        Some(d) => {
            let payload_len = d.data.len().min((buf_len as usize).saturating_sub(8));
            let total = 8 + payload_len;
            let mut out = alloc::vec![0u8; total];

            // Header: src_ip (4 bytes). IPv6 datagrams are available via
            // SYS_UDP_RECVFROM_V6; keep the legacy ABI IPv4-shaped.
            match d.src_ip {
                crate::net::types::IpAddr::V4(ip) => out[0..4].copy_from_slice(&ip.0),
                crate::net::types::IpAddr::V6(_) => out[0..4].copy_from_slice(&[0; 4]),
            }
            // Header: src_port (u16 LE)
            out[4..6].copy_from_slice(&d.src_port.to_le_bytes());
            // Header: payload_len (u16 LE)
            out[6..8].copy_from_slice(&(payload_len as u16).to_le_bytes());
            // Payload
            out[8..8 + payload_len].copy_from_slice(&d.data[..payload_len]);

            if !copy_to_user_bytes(buf_ptr, &out, total) {
                return u32::MAX;
            }

            crate::task::scheduler::record_net_rx(payload_len as u64);
            total as u32
        }
        None => 0,
    }
}

/// sys_udp_sendto_v6 - Send a UDP datagram over IPv6.
/// arg1=params_ptr: [dst_ip:16, dst_port:u16, src_port:u16, data_ptr:u32, data_len:u32] = 28 bytes
/// Returns bytes sent or u32::MAX on error.
pub fn sys_udp_sendto_v6(params_ptr: u64) -> u32 {
    if params_ptr == 0 {
        return u32::MAX;
    }
    let params = match copy_user_bytes(params_ptr, 28, 28) {
        Some(v) => v,
        None => return u32::MAX,
    };

    let mut dst = [0u8; 16];
    dst.copy_from_slice(&params[0..16]);
    let dst_port = u16::from_le_bytes([params[16], params[17]]);
    let src_port = u16::from_le_bytes([params[18], params[19]]);
    let mut data_ptr = u32::from_le_bytes([params[20], params[21], params[22], params[23]]) as u64;
    let mut data_len = u32::from_le_bytes([params[24], params[25], params[26], params[27]]);
    // Bit 31 of data_len: a 32-byte block with the upper half of data_ptr
    // at offset 28 (see UDP_SEND_PTR64 for the IPv4 variant).
    if data_len & 0x8000_0000 != 0 {
        data_len &= 0x7FFF_FFFF;
        let Some(ext) = copy_user_bytes(params_ptr, 32, 32) else { return u32::MAX };
        data_ptr |= (u32::from_le_bytes([ext[28], ext[29], ext[30], ext[31]]) as u64) << 32;
    }

    if data_ptr == 0 || data_len == 0 {
        return 0;
    }
    if data_len > 1452 {
        return u32::MAX;
    }

    let data = match copy_user_bytes(data_ptr, data_len as usize, 1452) {
        Some(v) => v,
        None => return u32::MAX,
    };
    if !crate::net::udp::open_to_current(src_port) {
        return u32::MAX;
    }
    if crate::net::udp::send_v6(crate::net::types::Ipv6Addr(dst), src_port, dst_port, &data) {
        crate::task::scheduler::record_net_tx(data_len as u64);
        data_len
    } else {
        u32::MAX
    }
}

/// sys_udp_recvfrom_v6 - Receive a UDP datagram on a bound port.
/// Writes [src_ip:16, src_port:u16, payload_len:u16] then payload.
pub fn sys_udp_recvfrom_v6(port: u32, buf_ptr: u64, buf_len: u32) -> u32 {
    udp_recvfrom_v6_impl(port, buf_ptr, buf_len, false, 0)
}
fn udp_recvfrom_v6_impl(port: u32, buf_ptr: u64, buf_len: u32, scoped: bool, wanted: u32) -> u32 {
    if scoped {
        let owner=crate::task::scheduler::current_tid();
        if wanted>2 || (wanted==1 && crate::net::namespace::current().id()!=0) || !crate::net::udp::list_bindings().iter().any(|b|b.port==port as u16 && b.owner_tid==owner){return DENIED;}
    }
    let header = if scoped { 24 } else { 20 };
    if port == 0 || port > 65535 || buf_ptr == 0 || buf_len < header as u32 {
        return u32::MAX;
    }

    let port16 = port as u16;
    let Some((user, timeout_ms)) = crate::net::udp::settings_for_current(port16) else {
        return u32::MAX;
    };
    let dgram = if timeout_ms == 0 {
        crate::net::poll();
        crate::net::udp::recv_as(port16, Some(user))
    } else {
        let timeout_ticks = timeout_ms * crate::arch::hal::timer_frequency_hz() as u32 / 1000;
        crate::net::udp::recv_timeout(port16, Some(user), if timeout_ticks == 0 { 1 } else { timeout_ticks })
    };

    match dgram {
        Some(d) => {
            let payload_len = d.data.len().min((buf_len as usize).saturating_sub(header));
            if scoped && wanted != 0 && d.interface != wanted { return 0; }
            let total = header + payload_len;
            let mut out = alloc::vec![0u8; total];

            match d.src_ip {
                crate::net::types::IpAddr::V6(ip) => out[0..16].copy_from_slice(&ip.0),
                crate::net::types::IpAddr::V4(ip) => {
                    out[0..10].fill(0);
                    out[10] = 0xff;
                    out[11] = 0xff;
                    out[12..16].copy_from_slice(&ip.0);
                }
            }
            out[16..18].copy_from_slice(&d.src_port.to_le_bytes());
            out[18..20].copy_from_slice(&(payload_len as u16).to_le_bytes());
            if scoped { out[20..24].copy_from_slice(&d.interface.to_le_bytes()); }
            out[header..header + payload_len].copy_from_slice(&d.data[..payload_len]);

            if !copy_to_user_bytes(buf_ptr, &out, total) {
                return u32::MAX;
            }

            crate::task::scheduler::record_net_rx(payload_len as u64);
            total as u32
        }
        None => 0,
    }
}

/// sys_udp_set_opt - Set a per-port socket option.
/// arg1=port, arg2=opt (1=SO_BROADCAST, 2=SO_RCVTIMEO), arg3=val.
/// Returns 0 on success, u32::MAX on error.
pub fn sys_udp_set_opt(port: u32, opt: u32, val: u32) -> u32 {
    if port == 0 || port > 65535 || !crate::net::udp::open_to_current(port as u16) {
        return u32::MAX;
    }
    if crate::net::udp::set_opt(port as u16, opt, val) {
        0
    } else {
        u32::MAX
    }
}

/// sys_udp_list - List all bound UDP ports.
/// arg1=buf_ptr, arg2=max_entries. Each entry is 8 bytes:
///   [port:u16, owner_tid_low:u16, recv_queue_len:u16, owner_tid_high:u16]
/// Returns number of entries written.
pub fn sys_udp_list(buf_ptr: u64, max_entries: u32) -> u32 {
    if buf_ptr == 0 || max_entries == 0 {
        return 0;
    }
    let bindings = crate::net::udp::list_bindings();
    let count = bindings.len().min(max_entries as usize);
    if count == 0 {
        return 0;
    }
    let mut buf = alloc::vec![0u8; count * 8];

    for (i, info) in bindings.iter().take(count).enumerate() {
        let off = i * 8;
        let port_bytes = info.port.to_le_bytes();
        buf[off] = port_bytes[0];
        buf[off + 1] = port_bytes[1];
        let tid_bytes = info.owner_tid.to_le_bytes();
        buf[off + 2] = tid_bytes[0];
        buf[off + 3] = tid_bytes[1];
        let qlen_bytes = info.recv_queue_len.to_le_bytes();
        buf[off + 4] = qlen_bytes[0];
        buf[off + 5] = qlen_bytes[1];
        // Older readers ignore these two former padding bytes.
        buf[off + 6] = tid_bytes[2];
        buf[off + 7] = tid_bytes[3];
    }

    if !copy_to_user_bytes(buf_ptr, &buf, count * 8) {
        return 0;
    }
    count as u32
}

/// sys_net_stats - Get network protocol statistics.
/// arg1=buf_ptr, arg2=buf_size (must be >= 104).
/// Buffer layout (all little-endian):
///   [0..8]   rx_packets (u64)     — NIC
///   [8..16]  tx_packets (u64)
///   [16..24] rx_bytes (u64)
///   [24..32] tx_bytes (u64)
///   [32..40] rx_errors (u64)
///   [40..48] tx_errors (u64)
///   [48..56] tcp_active_opens (u64)
///   [56..64] tcp_passive_opens (u64)
///   [64..72] tcp_segments_sent (u64)
///   [72..80] tcp_segments_recv (u64)
///   [80..88] tcp_retransmits (u64)
///   [88..96] tcp_resets_sent (u64)
///   [96..100] tcp_curr_established (u32)
///   [100..104] tcp_conn_errors_lo (u32)
/// Returns 0 on success.
pub fn sys_net_stats(buf_ptr: u64, buf_size: u32) -> u32 {
    if buf_ptr == 0 || buf_size < 104 {
        return u32::MAX;
    }
    let mut buf = [0u8; 104];

    // NIC stats
    if crate::net::namespace::current().id() == 0 {
        #[cfg(target_arch = "x86_64")]
        let (mut rxp, mut txp, mut rxb, mut txb, rxe, txe) = crate::drivers::network::get_stats();
        #[cfg(target_arch = "aarch64")]
        let (mut rxp, mut txp, mut rxb, mut txb, rxe, txe): (u64, u64, u64, u64, u64, u64) =
            (0, 0, 0, 0, 0, 0);
        let io = crate::net::io_stats();
        if rxb == 0 && io.rx_bytes > 0 {
            rxp = io.rx_packets;
            rxb = io.rx_bytes;
        }
        if txb == 0 && io.tx_bytes > 0 {
            txp = io.tx_packets;
            txb = io.tx_bytes;
        }
        buf[0..8].copy_from_slice(&rxp.to_le_bytes());
        buf[8..16].copy_from_slice(&txp.to_le_bytes());
        buf[16..24].copy_from_slice(&rxb.to_le_bytes());
        buf[24..32].copy_from_slice(&txb.to_le_bytes());
        buf[32..40].copy_from_slice(&rxe.to_le_bytes());
        buf[40..48].copy_from_slice(&txe.to_le_bytes());
    }

    // TCP stats
    let ts = crate::net::tcp::get_stats();
    buf[48..56].copy_from_slice(&ts.active_opens.to_le_bytes());
    buf[56..64].copy_from_slice(&ts.passive_opens.to_le_bytes());
    buf[64..72].copy_from_slice(&ts.segments_sent.to_le_bytes());
    buf[72..80].copy_from_slice(&ts.segments_recv.to_le_bytes());
    buf[80..88].copy_from_slice(&ts.retransmits.to_le_bytes());
    buf[88..96].copy_from_slice(&ts.resets_sent.to_le_bytes());
    buf[96..100].copy_from_slice(&ts.curr_established.to_le_bytes());
    buf[100..104].copy_from_slice(&(ts.conn_errors as u32).to_le_bytes());

    if !copy_to_user_bytes(buf_ptr, &buf, 104) {
        return u32::MAX;
    }
    0
}

/// sys_pipe_bytes_available — Non-blocking poll of a pipe read-end FD.
///
/// `fd` must be a `FdKind::PipeRead` in the calling thread's FD table.
///
/// Return values (mirror `SYS_TCP_RECV_AVAILABLE` convention for libc parity):
/// - `> 0`        — that many bytes are ready to read from the pipe
/// - `0`          — pipe is open but currently empty (no data yet)
/// - `u32::MAX-1` — EOF: pipe is empty **and** all write ends are closed
/// - `u32::MAX`   — FD is not a pipe read-end (regular file, Tty, or invalid)
///                  libc `poll()` treats this as "always readable" for files.
pub fn sys_pipe_bytes_available(fd: u32) -> u32 {
    use crate::fs::fd_table::FdKind;
    let entry = match crate::task::scheduler::current_fd_get(fd) {
        Some(e) => e,
        None => return u32::MAX, // FD not open
    };
    match entry.kind {
        FdKind::PipeRead { pipe_id } | FdKind::PipeReadWrite { pipe_id } => {
            let avail = crate::ipc::anon_pipe::bytes_available(pipe_id);
            if avail > 0 {
                avail
            } else if crate::ipc::anon_pipe::is_write_closed(pipe_id) {
                u32::MAX - 1 // EOF sentinel
            } else {
                0 // pipe open but empty
            }
        }
        // Regular files, Tty, write-end pipes — poll() treats these as always ready
        _ => u32::MAX,
    }
}

/// sys_net_arp - Get ARP table. arg1=buf_ptr, arg2=buf_size
/// Each entry: [ip:4, mac:6, pad:2] = 12 bytes. Returns entry count.
pub fn sys_net_arp(buf_ptr: u64, buf_size: u32) -> u32 {
    if crate::net::namespace::current().id() != 0 {
        return 0; // No ARP entries on loopback.
    }
    let entries = crate::net::arp::entries();
    if buf_ptr != 0 && buf_size > 0 {
        let max = (buf_size / 12) as usize;
        let n = entries.len().min(max);
        if n > 0 {
            let mut out = alloc::vec![0u8; n * 12];
            for (i, (ip, mac)) in entries.iter().enumerate().take(n) {
                let off = i * 12;
                out[off..off + 4].copy_from_slice(&ip.0);
                out[off + 4..off + 10].copy_from_slice(&mac.0);
                // out[off+10], out[off+11] already 0
            }
            if !copy_to_user_bytes(buf_ptr, &out, n * 12) {
                return 0;
            }
        }
    }
    entries.len() as u32
}

// =========================================================================
// WiFi (SYS_WIFI)
// =========================================================================
//
// arg1 = cmd, arg2 = buf_ptr, arg3 = buf_len
//
// Commands:
//   0  WIFI_AVAILABLE    — returns 1 if a WiFi driver is registered, else 0
//   1  WIFI_STATE        — returns current state code:
//                          0=Disconnected, 1=Scanning, 2=Associating,
//                          3=Authenticating, 4=Connected
//   2  WIFI_SCAN         — start a new scan; returns 0
//   3  WIFI_SCAN_RESULTS — read scan results into buf; each entry 48 bytes:
//                          [bssid:6, ssid:32, ssid_len:1, channel:1, rssi:1(i8), security:1, pad:6]
//                          Returns count of entries written.
//   4  WIFI_CONNECT      — connect; buf = [ssid_len:1, ssid:32, pw_len:1, pw:64]
//                          Returns 0 on success (connection is async).
//   5  WIFI_DISCONNECT   — disconnect; returns 0
//   6  WIFI_STATUS       — 48-byte status buf:
//                          [state:1, connected:1, channel:1, rssi:1,
//                           bssid:6, ssid:32, ssid_len:1, pad:5]
//   7  WIFI_RADIO        — 0 absent, 1 detected, 2 operational

/// sys_wifi — WiFi management syscall.
/// arg1=cmd, arg2=buf_ptr, arg3=buf_len
pub fn sys_wifi(cmd: u32, buf_ptr: u64, buf_len: u32) -> u32 {
    if crate::net::namespace::current().id() != 0 {
        // Read-only capability and scan-count queries report no radio.
        return match cmd {
            0 | 1 | 3 | 7 | 9 | 10 | 11 | 14 => 0,
            _ => u32::MAX,
        };
    }
    match cmd {
        // 0 — is WiFi hardware available?
        0 => {
            if crate::drivers::network::wifi_available() {
                1
            } else {
                0
            }
        }

        // 1 — get WiFi state code
        1 => {
            use crate::net::wifi::WifiState;
            match crate::net::wifi::get_state() {
                WifiState::Disconnected => 0,
                WifiState::Scanning => 1,
                WifiState::Associating { .. } => 2,
                WifiState::Authenticating { .. } => 3,
                WifiState::Connected { .. } => 4,
            }
        }

        // 2 — start scan
        2 => {
            if !crate::drivers::network::wifi_available() || !crate::net::wifi::start_scan() {
                return u32::MAX;
            }
            0
        }

        // 3 — byte capacity, never an unbounded out pointer.
        3 => {
            if buf_ptr == 0 || buf_len < libwifi::SCAN_ENTRY as u32 {
                return 0;
            }
            let results = crate::net::wifi::get_scan_results();
            let count = (buf_len as usize / libwifi::SCAN_ENTRY).min(results.len());
            if count == 0 {
                return 0;
            }
            let mut buf = alloc::vec![0u8; count * 48];
            for (i, bss) in results.iter().take(count).enumerate() {
                let off = i * 48;
                buf[off..off + 6].copy_from_slice(&bss.bssid);
                buf[off + 6..off + 38].copy_from_slice(&bss.ssid);
                buf[off + 38] = bss.ssid_len as u8;
                buf[off + 39] = bss.channel;
                buf[off + 40] = bss.rssi as u8;
                buf[off + 41] = bss.security as u8;
                // pad [42..48] already zero
            }
            if !copy_to_user_bytes(buf_ptr, &buf, count * 48) {
                return 0;
            }
            count as u32
        }

        // Command 8 extends 4 with the exact selected BSSID and security
        // profile. Do not select a different network by SSID on failure.
        // Joining a network changes connectivity for every user: root, the
        // owner of the active desktop session, or a visit without a session.
        4 | 8 => {
            if !caller_may_choose_wifi() {
                return DENIED;
            }
            let len = if cmd == 4 {98} else {105};
            if buf_ptr == 0 || (buf_len as usize) < len || !crate::drivers::network::wifi_available() {
                return u32::MAX;
            }
            let Some(mut raw) = copy_user_bytes(buf_ptr, len, len) else {return u32::MAX};
            let ssid_len = raw[0] as usize;
            let pw_len = raw[33] as usize;
            let accepted = if !(1..=32).contains(&ssid_len) || pw_len > 64 {
                false
            } else {
                let ssid = &raw[1..1+ssid_len];
                let pw = &raw[34..34+pw_len];
                if cmd == 8 {
                    let peer = raw[98..104].try_into().unwrap();
                    crate::net::wifi::join(ssid, libwifi::WifiSecurity::from_wire(raw[104]), Some(peer), pw)
                } else {
                    crate::net::wifi::connect(ssid, pw)
                }
            };
            for byte in &mut raw[34..98] {
                unsafe { core::ptr::write_volatile(byte, 0) };
            }
            if accepted { 0 } else { u32::MAX }
        }
        9 if buf_ptr <= 255 => crate::net::wifi::supports(libwifi::WifiSecurity::from_wire(buf_ptr as u8)) as u32,

        // 14 — why the last attempt to join ended
        14 => crate::net::wifi::refusal() as u32,

        // 5 — disconnect (the same callers as for joining)
        5 => {
            if !caller_may_choose_wifi() {
                return DENIED;
            }
            crate::net::wifi::disconnect();
            0
        }

        // 6 — get connection status (48-byte struct)
        6 => {
            if buf_ptr == 0 || buf_len < 48 {
                return u32::MAX;
            }
            use crate::net::wifi::WifiState;
            let state = crate::net::wifi::get_state();
            let mut buf = [0u8; 48];
            match &state {
                WifiState::Disconnected => {
                    buf[0] = 0;
                    buf[1] = 0;
                }
                WifiState::Scanning => {
                    buf[0] = 1;
                    buf[1] = 0;
                }
                WifiState::Associating {
                    bssid,
                    ssid,
                    ssid_len,
                    channel,
                } => {
                    buf[0] = 2;
                    buf[1] = 0;
                    buf[2] = *channel;
                    buf[4..10].copy_from_slice(bssid);
                    buf[10..42].copy_from_slice(ssid);
                    buf[42] = *ssid_len as u8;
                }
                WifiState::Authenticating {
                    bssid,
                    ssid,
                    ssid_len,
                } => {
                    buf[0] = 3;
                    buf[1] = 0;
                    buf[4..10].copy_from_slice(bssid);
                    buf[10..42].copy_from_slice(ssid);
                    buf[42] = *ssid_len as u8;
                }
                WifiState::Connected {
                    bssid,
                    ssid,
                    ssid_len,
                    channel,
                } => {
                    buf[0] = 4;
                    buf[1] = 1;
                    buf[2] = *channel;
                    buf[4..10].copy_from_slice(bssid);
                    buf[10..42].copy_from_slice(ssid);
                    buf[42] = *ssid_len as u8;
                }
            }
            if !copy_to_user_bytes(buf_ptr, &buf, 48) {
                return u32::MAX;
            }
            0
        }

        #[cfg(target_arch="x86_64")]
        10 => crate::drivers::network::iwl_wifi::diagnostic(buf_ptr as usize),
        #[cfg(not(target_arch="x86_64"))]
        10 => 0,
        #[cfg(all(target_arch="x86_64", not(test)))]
        13 => crate::drivers::network::iwl_wifi::scan_boot() as u32,
        // Static AX201 failure reason. No network identifiers or firmware contents.
        #[cfg(all(target_arch="x86_64", not(test)))]
        12 => {
            let Some(reason) = crate::drivers::network::iwl_wifi::ax201_reason() else { return 0 };
            let n = reason.len();
            if n > buf_len as usize || !super::helpers::is_user_range_writable(buf_ptr, n as u64)
                || !copy_to_user_bytes(buf_ptr, reason.as_bytes(), n) {
                return u32::MAX;
            }
            n as u32
        }
        // 11 — Realtek adapter stage and scan counters, UTF-8 bytes without NUL.
        #[cfg(target_arch="x86_64")]
        11 => {
            let status = crate::drivers::network::rtw89::diagnostic();
            #[cfg(not(test))]
            let status = status.or_else(crate::drivers::network::wlan::diagnostic);
            let Some(status) = status else { return 0 };
            if buf_ptr == 0 || status.len() > buf_len as usize ||
                !copy_to_user_bytes(buf_ptr, status.as_bytes(), status.len()) {
                return u32::MAX;
            }
            status.len() as u32
        }
        #[cfg(not(target_arch="x86_64"))]
        11 => 0,
        7 => {
            if crate::drivers::network::wifi_data_available() { return 2; }
            if crate::drivers::network::wifi_available() { return 1; }
            #[cfg(target_arch="x86_64")]
            {
                use crate::drivers::{pci,usb,network::rtl8188eu};
                if pci::devices().iter().any(|dev| dev.class_code == 2 && dev.subclass == 0x80 &&
                    (matches!(dev.vendor_id, 0x8086 | 0x168c | 0x17cb) || matches!((dev.vendor_id, dev.device_id), (0x10ec, 0x8922) | (0x10ec, 0xb852))))
                    || usb::devices().iter().any(rtl8188eu::detected) {
                    return 1;
                }
            }
            0
        }
        _ => u32::MAX,
    }
}

// =========================================================================
// IPv6 Networking
// =========================================================================

/// sys_net_ping6 - ICMPv6 ping. arg1=ip6_ptr(16 bytes), arg2=seq, arg3=timeout_ticks
/// Returns RTT in ticks, or u32::MAX on timeout.
pub fn sys_net_ping6(ip_ptr: u64, seq: u32, timeout: u32) -> u32 {
    if ip_ptr == 0 {
        return u32::MAX;
    }
    let raw = match copy_user_bytes(ip_ptr, 16, 16) {
        Some(v) => v,
        None => return u32::MAX,
    };
    let mut ip_bytes = [0u8; 16];
    ip_bytes.copy_from_slice(&raw);
    let ip = crate::net::types::Ipv6Addr(ip_bytes);
    match crate::net::icmpv6::ping6(ip, seq as u16, timeout) {
        Some((rtt, _hop_limit)) => rtt,
        None => u32::MAX,
    }
}

/// sys_net_dns6 - DNS AAAA record resolution.
/// arg1=hostname_ptr, arg2=result_ptr (16 bytes for IPv6 address)
/// Returns 0 on success, u32::MAX on error.
pub fn sys_net_dns6(hostname_ptr: u64, result_ptr: u64) -> u32 {
    if hostname_ptr == 0 || result_ptr == 0 {
        return u32::MAX;
    }
    let hostname = unsafe { read_user_str(hostname_ptr) };
    if hostname.is_empty() {
        return u32::MAX;
    }
    match crate::net::dns::resolve_v6(hostname) {
        Ok(addr) => {
            if !copy_to_user_bytes(result_ptr, &addr.0, 16) {
                return u32::MAX;
            }
            0
        }
        Err(_) => u32::MAX,
    }
}

/// sys_tcp_connect_v6 - TCP connect over IPv6.
/// arg1=params_ptr: [ip6:16, port:u16, pad:u16, timeout:u32] = 24 bytes
/// Returns socket ID or u32::MAX on error.
pub fn sys_tcp_connect_v6(params_ptr: u64) -> u32 {
    if params_ptr == 0 {
        return u32::MAX;
    }
    let params = match copy_user_bytes(params_ptr, 24, 24) {
        Some(v) => v,
        None => return u32::MAX,
    };
    let mut ip6 = [0u8; 16];
    ip6.copy_from_slice(&params[0..16]);
    let port = u16::from_le_bytes([params[16], params[17]]);
    let timeout = u32::from_le_bytes([params[20], params[21], params[22], params[23]]);
    let timeout_ticks = if timeout > 0 {
        timeout * crate::arch::hal::timer_frequency_hz() as u32 / 1000
    } else {
        1000 // Default 10 seconds at 100Hz
    };
    crate::net::tcp::connect_v6(crate::net::types::Ipv6Addr(ip6), port, timeout_ticks)
}

/// Query only the caller-selected SMB server. The caller must approve any
/// subsequent connection to a storage target independently.
pub fn sys_smb_dfs(input: u64, len: usize, output: u64, capacity: usize) -> u32 {
    if len <= 4 || capacity < 8 || output == 0 { return u32::MAX; }
    let Some(request) = copy_user_bytes(input, len, 516) else { return u32::MAX; };
    let Ok(path) = core::str::from_utf8(&request[4..]) else { return u32::MAX; };
    let ip = [request[0], request[1], request[2], request[3]];
    let Ok(data) = crate::fs::smbfs::SmbFs::dfs(ip, path) else { return u32::MAX; };
    if data.len() > capacity || !copy_to_user_bytes(output, &data, capacity) {
        return u32::MAX;
    }
    data.len() as u32
}


/// IDs describe actual routing backends, never arbitrary configured names:
/// 1 is the initial stack's single active physical link, 2 is loopback.
fn ipv6_scope_valid(ip: crate::net::types::Ipv6Addr, scope: u32) -> bool {
    if ip.is_unspecified() { return false; }
    if ip.is_loopback() { return scope == 0 || scope == 2; }
    if crate::net::namespace::current().id() != 0 { return false; }
    (scope == 1 || (scope == 0 && !ip.is_link_local() && !ip.is_multicast()))
        && crate::drivers::network::is_available() && crate::drivers::network::is_enabled()
}

fn sys_ipv6_scoped(op: u32, ptr: u64) -> u32 {
    let Some(p) = copy_user_bytes(ptr, 40, 40) else { return u32::MAX };
    let ip = crate::net::types::Ipv6Addr(p[..16].try_into().unwrap());
    let scope = u32::from_le_bytes(p[16..20].try_into().unwrap());
    let timeout = u32::from_le_bytes(p[20..24].try_into().unwrap()).clamp(1,10_000);
    let port = u16::from_le_bytes([p[24],p[25]]);
    let source = u16::from_le_bytes([p[26],p[27]]);
    if !ipv6_scope_valid(ip,scope) { return u32::MAX; }
    let hz = crate::arch::hal::timer_frequency_hz().max(1);
    let ticks = ((timeout as u64 * hz)/1000).max(1) as u32;
    match op {
        29 => crate::net::icmpv6::ping6(ip,port,ticks).map(|r|r.0).unwrap_or(u32::MAX),
        30 => crate::net::tcp::connect_v6(ip,port,ticks),
        31 => {
            let owner=crate::task::scheduler::current_tid();
            if source==68 || (source<1024 && !caller_is_root()) || !crate::net::udp::list_bindings().iter().any(|b|b.port==source && b.owner_tid==owner){return DENIED;}
            let len = u32::from_le_bytes(p[28..32].try_into().unwrap()) as usize;
            let data_ptr = u64::from_le_bytes(p[32..40].try_into().unwrap());
            let Some(data) = copy_user_bytes(data_ptr,len,1452) else { return u32::MAX };
            if crate::net::udp::send_v6_hop(ip,source,port,&data,timeout.min(255) as u8) {
                crate::task::scheduler::record_net_tx(len as u64); len as u32
            } else { u32::MAX }
        }
        _ => u32::MAX,
    }
}
