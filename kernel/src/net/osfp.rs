//! TCP/IP OS fingerprinting primitives for anySonar.
//!
//! The kernel only collects raw observations; classification happens in
//! user space (`apps/anysonar/src/osfp.rs`), so a parser bug here cannot
//! mislead anything beyond a label.
//!
//! * **Passive**: records the IP/TCP header features of SYN and SYN-ACK
//!   segments that reach this host (TTL, DF, IP-ID, window, option order).
//!   No payload is kept, one slot per (peer, kind). Root only.
//! * **Active**: sends one crafted SYN to a host and returns the first
//!   SYN-ACK or RST that answers it. The reply is matched by source port
//!   and a random sequence number, so other users cannot inject or read it.
//!   The normal stack then tears the half-open attempt down with a RST.
//!
//! Neither path sends or exposes anything but the fields of [`Obs`].

use super::ipv4::Ipv4Packet;
use super::namespace::NetworkNamespace;
use super::types::Ipv4Addr;
use crate::sync::spinlock::Spinlock;
use alloc::vec::Vec;

/// Size of one observation on the syscall boundary.
pub const OBS_SIZE: usize = 56;
/// Raw TCP option bytes kept per observation.
pub const OPT_CAP: usize = 28;

const TCP_FIN: u8 = 0x01;
const TCP_SYN: u8 = 0x02;
const TCP_RST: u8 = 0x04;
const TCP_ACK: u8 = 0x10;

/// One captured TCP header, reduced to what identifies a stack.
#[derive(Clone, Copy)]
pub struct Obs {
    pub ip: Ipv4Addr,
    pub ttl: u8,
    /// bit0 = Don't Fragment, bit1 = options were truncated to `OPT_CAP`.
    pub ip_flags: u8,
    pub ip_id: u16,
    pub window: u16,
    pub port: u16,
    pub ip_len: u16,
    pub tcp_flags: u8,
    pub opt_len: u8,
    pub seq: u32,
    pub ack: u32,
    pub ms: u32,
    pub opts: [u8; OPT_CAP],
}

impl Obs {
    const EMPTY: Obs = Obs {
        ip: Ipv4Addr([0; 4]),
        ttl: 0,
        ip_flags: 0,
        ip_id: 0,
        window: 0,
        port: 0,
        ip_len: 0,
        tcp_flags: 0,
        opt_len: 0,
        seq: 0,
        ack: 0,
        ms: 0,
        opts: [0; OPT_CAP],
    };

    /// Little-endian wire form, see `docs/syscalls.md` (net_config 25-27).
    pub fn write_to(&self, out: &mut [u8]) {
        out[..OBS_SIZE].fill(0);
        out[0..4].copy_from_slice(&self.ip.0);
        out[4] = self.ttl;
        out[5] = self.ip_flags;
        out[6..8].copy_from_slice(&self.ip_id.to_le_bytes());
        out[8..10].copy_from_slice(&self.window.to_le_bytes());
        out[10..12].copy_from_slice(&self.port.to_le_bytes());
        out[12..14].copy_from_slice(&self.ip_len.to_le_bytes());
        out[14] = self.tcp_flags;
        out[15] = self.opt_len;
        out[16..20].copy_from_slice(&self.seq.to_le_bytes());
        out[20..24].copy_from_slice(&self.ack.to_le_bytes());
        out[24..28].copy_from_slice(&self.ms.to_le_bytes());
        out[28..28 + OPT_CAP].copy_from_slice(&self.opts);
    }
}

/// Reduce a validated TCP segment to an observation. Bounds-checked, no
/// unsafe; a malformed header yields `None`.
pub(crate) fn observe(pkt: &Ipv4Packet<'_>) -> Option<Obs> {
    let tcp = pkt.payload;
    if tcp.len() < 20 {
        return None;
    }
    let data_offset = ((tcp[12] >> 4) as usize) * 4;
    if data_offset < 20 || data_offset > tcp.len() {
        return None;
    }
    let raw = &tcp[20..data_offset];
    let mut obs = Obs::EMPTY;
    obs.ip = pkt.src;
    obs.ttl = pkt.ttl;
    obs.ip_flags = pkt.df as u8;
    obs.ip_id = pkt.id;
    obs.ip_len = pkt.total_len;
    obs.port = u16::from_be_bytes([tcp[0], tcp[1]]);
    obs.seq = u32::from_be_bytes([tcp[4], tcp[5], tcp[6], tcp[7]]);
    obs.ack = u32::from_be_bytes([tcp[8], tcp[9], tcp[10], tcp[11]]);
    obs.tcp_flags = tcp[13] & 0x3F;
    obs.window = u16::from_be_bytes([tcp[14], tcp[15]]);
    let keep = raw.len().min(OPT_CAP);
    obs.opts[..keep].copy_from_slice(&raw[..keep]);
    obs.opt_len = raw.len().min(255) as u8;
    if raw.len() > OPT_CAP {
        obs.ip_flags |= 2;
    }
    let hz = crate::arch::hal::timer_frequency_hz().max(1);
    obs.ms = (crate::arch::hal::timer_current_ticks() as u64 * 1000 / hz) as u32;
    Some(obs)
}

// ── Passive collection ──────────────────────────────────────────────

const PASSIVE_SLOTS: usize = 64;

struct Passive {
    enabled: bool,
    slots: [Option<Obs>; PASSIVE_SLOTS],
    next: usize,
}

static PASSIVE: Spinlock<Passive> = Spinlock::new(Passive {
    enabled: false,
    slots: [None; PASSIVE_SLOTS],
    next: 0,
});

pub fn set_passive(enabled: bool) {
    let mut p = PASSIVE.lock();
    p.enabled = enabled;
    if !enabled {
        p.slots = [None; PASSIVE_SLOTS];
        p.next = 0;
    }
}

pub fn passive_enabled() -> bool {
    PASSIVE.lock().enabled
}

/// Copy out and forget every passive observation. Returns the count.
pub fn take_passive(out: &mut [u8]) -> usize {
    let mut p = PASSIVE.lock();
    let mut n = 0;
    for slot in p.slots.iter_mut() {
        if (n + 1) * OBS_SIZE > out.len() {
            break;
        }
        if let Some(obs) = slot.take() {
            obs.write_to(&mut out[n * OBS_SIZE..(n + 1) * OBS_SIZE]);
            n += 1;
        }
    }
    p.next = 0;
    n
}

fn record_passive(own_ip: Ipv4Addr, obs: Obs) {
    // Our own address and loopback carry no information about a peer.
    if obs.ip == own_ip || obs.ip.0[0] == 127 {
        return;
    }
    let mut p = PASSIVE.lock();
    if !p.enabled {
        return;
    }
    // One slot per (peer, SYN or SYN-ACK): the newest observation wins.
    let kind = obs.tcp_flags & (TCP_SYN | TCP_ACK);
    for slot in p.slots.iter_mut() {
        if let Some(old) = slot {
            if old.ip == obs.ip && old.tcp_flags & (TCP_SYN | TCP_ACK) == kind {
                *slot = Some(obs);
                return;
            }
        }
    }
    let idx = if let Some(i) = p.slots.iter().position(|s| s.is_none()) {
        i
    } else {
        let i = p.next % PASSIVE_SLOTS;
        p.next = p.next.wrapping_add(1);
        i
    };
    p.slots[idx] = Some(obs);
}

// ── Active probing ──────────────────────────────────────────────────

const MAX_PENDING: usize = 64;
/// Scan probes may fill at most this many slots, so fingerprint probes of
/// other users always find room.
const MAX_PENDING_SCAN: usize = 48;
/// Source ports reserved for probes (below the ephemeral range 49152+).
const PORT_BASE: u16 = 41000;
const PORT_COUNT: u16 = 1000;

struct Pending {
    sport: u16,
    dst: Ipv4Addr,
    dport: u16,
    isn: u32,
    reply: Option<Obs>,
    scan: bool,
}

static PENDING: Spinlock<Vec<Pending>> = Spinlock::new(Vec::new());
static NEXT_PORT: Spinlock<u16> = Spinlock::new(0);

/// Why a probe did not produce an observation.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ProbeError {
    /// Target outside what this user may probe.
    Denied,
    /// Rate limit or too many probes in flight; retry later.
    Throttled,
    /// Bad argument or the packet could not be sent.
    Failed,
    /// No SYN-ACK or RST arrived (filtered, down, or silent).
    Timeout,
}

/// Probes per second a user may send. Root gets more, but not unlimited.
const USER_RATE: u32 = 8;
const ROOT_RATE: u32 = 32;
/// Port-scan probes carry no fingerprint payload and are bounded to the
/// same targets, so they get their own, higher bucket.
const USER_SCAN_RATE: u32 = 200;
const ROOT_SCAN_RATE: u32 = 1000;
const RATE_USERS: usize = 32;

struct Rate {
    uid: u16,
    class: u8,
    window_start: u32,
    count: u32,
}

static RATES: Spinlock<[Option<Rate>; RATE_USERS]> =
    Spinlock::new([const { None }; RATE_USERS]);

/// Rate classes. Each class has its own bucket per uid.
pub(crate) const CLASS_PROBE: u8 = 0;
pub(crate) const CLASS_SCAN: u8 = 1;
pub(crate) const CLASS_TRACE: u8 = 2;
pub(crate) const CLASS_ARP: u8 = 3;

pub(crate) fn rate_allows(uid: u16) -> bool {
    rate_allows_class(uid, false)
}

/// Rate check for one user in one class (`scan` = port-scan probes).
pub(crate) fn rate_allows_class(uid: u16, scan: bool) -> bool {
    let hz = crate::arch::hal::timer_frequency_hz().max(1) as u32;
    let (class, user, root) = if scan {
        (CLASS_SCAN, USER_SCAN_RATE, ROOT_SCAN_RATE)
    } else {
        (CLASS_PROBE, USER_RATE, ROOT_RATE)
    };
    rate_take(uid, class, 1, user, root, hz) == 1
}

/// Take up to `want` units from the bucket of (`uid`, `class`). The bucket
/// refills completely every `window` ticks. Root gets `root_limit`, everyone
/// else `user_limit`. Returns how many units were granted (0 = exhausted).
pub(crate) fn rate_take(
    uid: u16,
    class: u8,
    want: u32,
    user_limit: u32,
    root_limit: u32,
    window: u32,
) -> u32 {
    let now = crate::arch::hal::timer_current_ticks();
    let limit = if uid == 0 { root_limit } else { user_limit };
    let want = want.min(limit);
    let mut table = RATES.lock();
    let mut free = None;
    let mut oldest = 0usize;
    let mut oldest_age = 0u32;
    for (i, slot) in table.iter_mut().enumerate() {
        match slot {
            Some(r) if r.uid == uid && r.class == class => {
                if now.wrapping_sub(r.window_start) >= window {
                    r.window_start = now;
                    r.count = 0;
                }
                let granted = want.min(limit.saturating_sub(r.count));
                r.count += granted;
                return granted;
            }
            Some(r) => {
                let age = now.wrapping_sub(r.window_start);
                if age >= oldest_age {
                    oldest_age = age;
                    oldest = i;
                }
            }
            None => free = Some(i),
        }
    }
    let idx = free.unwrap_or(oldest);
    table[idx] = Some(Rate { uid, class, window_start: now, count: want });
    want
}

/// Targets a caller may probe. A user stays on the local subnet; root may
/// reach any unicast address. Nobody may probe broadcast, multicast,
/// loopback or the host itself.
pub(crate) fn target_allowed(own: Ipv4Addr, mask: Ipv4Addr, dst: Ipv4Addr, uid: u16) -> bool {
    if dst.0 == [0; 4] || dst.0[0] == 127 || dst.is_multicast() || dst == own {
        return false;
    }
    if dst.0 == [255; 4] || (mask.0 != [0; 4] && dst.is_broadcast_for(mask)) {
        return false;
    }
    if uid == 0 {
        return true;
    }
    mask.0 != [0; 4] && dst.to_u32() & mask.to_u32() == own.to_u32() & mask.to_u32()
}

/// Option layouts of the probe variants. Each is a different corner of
/// stack behaviour: a rich SYN, an unusual MSS/WS/order, a TS-first order
/// and a bare SYN. Padded with EOL to a multiple of four bytes.
pub(crate) fn variant(variant: u8) -> Option<(u16, &'static [u8])> {
    Some(match variant {
        // WS10, NOP, MSS1460, TS, SACK-permitted, EOL padding
        0 => (
            1,
            &[
                3, 3, 10, 1, 2, 4, 5, 180, 8, 10, 0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0, 4, 2, 0, 0, 0, 0,
            ],
        ),
        // MSS1400, WS0, SACK-permitted, TS, EOL
        1 => (
            63,
            &[2, 4, 5, 120, 3, 3, 0, 4, 2, 8, 10, 0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0, 0],
        ),
        // TS, NOP, NOP, WS5, NOP, MSS640
        2 => (
            4,
            &[8, 10, 0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0, 1, 1, 3, 3, 5, 1, 2, 4, 2, 128],
        ),
        // no options at all
        3 => (4, &[]),
        _ => return None,
    })
}

/// Called for every valid inbound IPv4 TCP segment of the initial stack.
/// Feeds the passive table and completes pending active probes.
pub fn on_tcp(stack: &NetworkNamespace, pkt: &Ipv4Packet<'_>) {
    if stack.id() != 0 {
        return;
    }
    on_segment(stack.config().ip, pkt);
}

/// Stack-independent core of [`on_tcp`]; `own_ip` is this host's address.
pub(crate) fn on_segment(own_ip: Ipv4Addr, pkt: &Ipv4Packet<'_>) {
    if pkt.payload.len() < 20 {
        return;
    }
    let flags = pkt.payload[13] & 0x3F;
    // Cheap exit: only SYN, SYN-ACK and RST can matter.
    if flags & (TCP_SYN | TCP_RST) == 0 || flags & TCP_FIN != 0 {
        return;
    }
    let reply_port = u16::from_be_bytes([pkt.payload[2], pkt.payload[3]]);
    if (PORT_BASE..PORT_BASE + PORT_COUNT).contains(&reply_port) {
        complete_probe(pkt, reply_port);
        return;
    }
    if flags & TCP_RST == 0 && flags & TCP_SYN != 0 {
        if let Some(obs) = observe(pkt) {
            record_passive(own_ip, obs);
        }
    }
}

fn complete_probe(pkt: &Ipv4Packet<'_>, dport_local: u16) {
    let tcp = pkt.payload;
    let from_port = u16::from_be_bytes([tcp[0], tcp[1]]);
    let ack = u32::from_be_bytes([tcp[8], tcp[9], tcp[10], tcp[11]]);
    let flags = tcp[13] & 0x3F;
    let mut pending = PENDING.lock();
    let Some(p) = pending.iter_mut().find(|p| {
        p.sport == dport_local && p.dst == pkt.src && p.dport == from_port && p.reply.is_none()
    }) else {
        return;
    };
    // Only an answer that acknowledges our random sequence number counts.
    if flags & TCP_ACK == 0 || ack != p.isn.wrapping_add(1) {
        return;
    }
    if flags & (TCP_SYN | TCP_RST) == 0 {
        return;
    }
    p.reply = observe(pkt);
}

fn alloc_port(pending: &[Pending]) -> Option<u16> {
    let mut next = NEXT_PORT.lock();
    for _ in 0..PORT_COUNT {
        let port = PORT_BASE + (*next % PORT_COUNT);
        *next = next.wrapping_add(1);
        if !pending.iter().any(|p| p.sport == port) {
            return Some(port);
        }
    }
    None
}

/// Send one crafted SYN and wait for the answer. `uid` selects the rate
/// bucket and target rights. Synchronous, like the traceroute probe.
pub fn probe(
    stack: &NetworkNamespace,
    uid: u16,
    dst: Ipv4Addr,
    dport: u16,
    variant_id: u8,
    timeout_ticks: u32,
) -> Result<Obs, ProbeError> {
    if dport == 0 {
        return Err(ProbeError::Failed);
    }
    let (window, opts) = variant(variant_id).ok_or(ProbeError::Failed)?;
    probe_with(stack, uid, false, dst, dport, window, opts, timeout_ticks)
}

/// SYN scan of one port: `Ok(true)` = SYN-ACK (open), `Ok(false)` = RST
/// (closed), `Timeout` = no answer (filtered or down). The stack answers a
/// SYN-ACK with a RST, so no connection is ever established. Same target
/// rules as [`probe`], separate and higher rate bucket.
pub fn scan_probe(
    stack: &NetworkNamespace,
    uid: u16,
    dst: Ipv4Addr,
    dport: u16,
    timeout_ticks: u32,
) -> Result<bool, ProbeError> {
    let obs = probe_with(stack, uid, true, dst, dport, SCAN_WINDOW, SCAN_OPTS, timeout_ticks)?;
    Ok(obs.tcp_flags & TCP_SYN != 0 && obs.tcp_flags & TCP_RST == 0)
}

/// Plain SYN as most scanners send it: window 1024, MSS 1460.
const SCAN_WINDOW: u16 = 1024;
const SCAN_OPTS: &[u8] = &[2, 4, 5, 180];

fn probe_with(
    stack: &NetworkNamespace,
    uid: u16,
    scan: bool,
    dst: Ipv4Addr,
    dport: u16,
    window: u16,
    opts: &[u8],
    timeout_ticks: u32,
) -> Result<Obs, ProbeError> {
    if dport == 0 {
        return Err(ProbeError::Failed);
    }
    let cfg = stack.config();
    if !target_allowed(cfg.ip, cfg.mask, dst, uid) {
        return Err(ProbeError::Denied);
    }
    if !rate_allows_class(uid, scan) {
        return Err(ProbeError::Throttled);
    }

    let mut isn_bytes = [0u8; 4];
    crate::random::fill_random(&mut isn_bytes);
    let isn = u32::from_le_bytes(isn_bytes);

    let sport = {
        let mut pending = PENDING.lock();
        let limit = if scan { MAX_PENDING_SCAN } else { MAX_PENDING };
        let in_use = if scan { pending.iter().filter(|p| p.scan).count() } else { pending.len() };
        if in_use >= limit || pending.len() >= MAX_PENDING {
            return Err(ProbeError::Throttled);
        }
        let Some(sport) = alloc_port(&pending) else {
            return Err(ProbeError::Throttled);
        };
        pending.push(Pending { sport, dst, dport, isn, reply: None, scan });
        sport
    };

    let start = crate::arch::hal::timer_current_ticks();
    let sent = super::tcp::send_probe_syn(stack, sport, dst, dport, isn, window, opts);
    let mut result = if sent { Err(ProbeError::Timeout) } else { Err(ProbeError::Failed) };
    while sent {
        super::poll();
        {
            let pending = PENDING.lock();
            if let Some(obs) = pending.iter().find(|p| p.sport == sport).and_then(|p| p.reply) {
                result = Ok(obs);
                break;
            }
        }
        if crate::arch::hal::timer_current_ticks().wrapping_sub(start) >= timeout_ticks {
            break;
        }
        super::wait_for_poll_progress();
    }
    PENDING.lock().retain(|p| p.sport != sport);
    result
}

/// Test hooks (KUnit only): seed and inspect the pending-probe table so the
/// reply validation can be exercised without a network card.
#[cfg(feature = "kunit")]
pub(crate) fn kunit_add_pending(sport: u16, dst: Ipv4Addr, dport: u16, isn: u32) {
    PENDING.lock().push(Pending { sport, dst, dport, isn, reply: None, scan: false });
}

#[cfg(feature = "kunit")]
pub(crate) fn kunit_take_reply(sport: u16) -> Option<Obs> {
    let mut pending = PENDING.lock();
    let idx = pending.iter().position(|p| p.sport == sport)?;
    pending.remove(idx).reply
}

#[cfg(feature = "kunit")]
pub(crate) const KUNIT_PORT_BASE: u16 = PORT_BASE;
