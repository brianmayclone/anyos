//! Buffered stream writes. The queue retains the transmitted prefix for
//! retransmission and the unsent suffix for Nagle coalescing / flow control.
//! Native programs and the kernel itself use it through `send::send`.
use crate::net::namespace::{self, NetworkNamespace};
use super::{
    send::{send_segment, send_segment_v6},
    tcb::*,
};
use crate::arch::hal::timer_current_ticks;
use crate::ipc::watch::{notify, Source};
use core::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy)]
pub(crate) struct Options {
    pub no_delay: bool,
    pub reuse_address: bool,
    pub send_capacity: u32,
    pub keepalive: bool,
    pub keep_idle_secs: u16,
    pub keep_interval_secs: u16,
    pub keep_count: u8,
    pub user_timeout_ms: u32,
}

impl Options {
    pub(crate) const DEFAULT: Self = Self {
        no_delay: false,
        reuse_address: false,
        send_capacity: MAX_SEND_BUF as u32,
        keepalive: false,
        keep_idle_secs: 7200,
        keep_interval_secs: 75,
        keep_count: 9,
        user_timeout_ms: 0,
    };
}

impl Default for Options {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[derive(Default)]
pub(crate) struct Stream {
    /// Non-zero for a buffered stream. Prevent delayed work from using a
    /// newly allocated connection in the same slot.
    pub key: u64,
    pub options: Options,
    pub closing: bool,
    /// Leader of the process that opened or accepted the stream.
    pub process: u32,
    /// The user at that moment
    pub user: u16,
    active: bool,
    short_end: Option<u32>,
    last_input: u32,
    last_progress: u32,
    last_probe: u32,
    probes: u32,
    timeout_pending: bool,
    /// Writes that found too little room, for edge-triggered pollers.
    refused: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SendError {
    WouldBlock,
    Closed,
    NoMemory,
}

/// How long the other side may take nothing at all.
pub(crate) const PATIENCE_MS: u64 = 120_000;

fn connected(t: &Tcb) -> bool {
    matches!(t.state, TcpState::Established | TcpState::CloseWait) && !t.reset_received
}

pub(super) fn mss(t: &Tcb) -> usize {
    // The basic IPv6 header uses twenty bytes more than IPv4.
    let own = if t.is_ipv6 { MSS_V6 } else { MSS };
    own.min(t.snd_mss as usize)
}

/// A router could not pass on a packet of this connection. Returns true if
/// smaller segments are used from now on.
fn shrink(t: &mut Tcb, seq: u32, mtu: usize, now: u32) -> bool {
    let (headers, least) = if t.is_ipv6 { (60, 1280) } else { (40, 576) };
    let size = mtu.max(least) - headers;
    // Only a quoted packet that is on its way can be genuine.
    if !connected(t) || seq.wrapping_sub(t.snd_una) as usize >= in_flight(t) || size >= mss(t) {
        return false;
    }
    t.snd_mss = size as u16;
    t.retransmit_count = 0;
    if t.stream.key != 0 {
        // Send everything again that is not acknowledged.
        t.snd_nxt = t.snd_una;
        t.stream.short_end = None;
        t.dup_ack_count = 0;
        super::sack::restart(t);
    } else {
        t.last_send_tick = now.wrapping_sub(RETRANSMIT_TICKS);
    }
    true
}

/// "Packet too big" for a TCP packet of ours. `quoted` starts at its TCP header.
pub(crate) fn too_big(
    stack: &NetworkNamespace,
    local: crate::net::types::IpAddr,
    remote: crate::net::types::IpAddr,
    quoted: &[u8],
    mtu: usize,
) {
    let mut connections = stack.tcp.lock();
    let Some(table) = connections.as_mut() else { return };
    let Some((id, seq)) = quoted_connection(table, local, remote, quoted) else { return };
    let Some(t) = table[id].as_mut() else { return };
    if shrink(t, seq, mtu, timer_current_ticks()) && t.stream.key != 0 {
        let key = t.stream.key;
        drop(connections);
        pump_in(stack, id as u32, key);
    }
}

/// "Destination unreachable" for a TCP packet of ours. It ends an attempt to
/// connect. An open connection survives it: the path may come back.
pub(crate) fn unreachable(
    stack: &NetworkNamespace,
    local: crate::net::types::IpAddr,
    remote: crate::net::types::IpAddr,
    quoted: &[u8],
    failure: ConnectFailure,
) {
    let mut connections = stack.tcp.lock();
    let Some(table) = connections.as_mut() else { return };
    let Some((id, seq)) = quoted_connection(table, local, remote, quoted) else { return };
    let Some(t) = table[id].as_mut() else { return };
    if !refuse_connect(t, seq, failure) {
        return;
    }
    let waiting = core::mem::take(&mut t.waiting_tid);
    super::util::remove_slot_hash(stack, table, id);
    drop(connections);
    notify(Source::Tcp(id as u32));
    if waiting != 0 {
        crate::task::scheduler::try_wake_thread(waiting);
    }
}

/// Only a report that quotes our SYN counts, others may be old or forged.
fn refuse_connect(t: &mut Tcb, seq: u32, failure: ConnectFailure) -> bool {
    if t.state != TcpState::SynSent || seq != t.snd_iss {
        return false;
    }
    fail_connect(t, failure);
    true
}

/// End an attempt to connect that nobody answered, after the last repetition.
pub(super) fn expire_connect(t: &mut Tcb, now: u32) -> bool {
    let expired = t.state == TcpState::SynSent
        && t.retransmit_count >= MAX_RETRANSMITS
        && age(now, t.last_send_tick) >= RETRANSMIT_TICKS << MAX_RETRANSMITS.min(5);
    if expired {
        fail_connect(t, ConnectFailure::TimedOut);
    }
    expired
}

fn fail_connect(t: &mut Tcb, failure: ConnectFailure) {
    t.connect_failure = failure;
    t.reset_received = true;
    t.state = TcpState::Closed;
}

/// The connection an ICMP error quotes, and the quoted sequence number.
fn quoted_connection(
    table: &[Option<Tcb>],
    local: crate::net::types::IpAddr,
    remote: crate::net::types::IpAddr,
    quoted: &[u8],
) -> Option<(usize, u32)> {
    use crate::net::types::IpAddr;
    let head = quoted.get(..8)?;
    let ports = (u16::from_be_bytes([head[0], head[1]]), u16::from_be_bytes([head[2], head[3]]));
    let seq = u32::from_be_bytes([head[4], head[5], head[6], head[7]]);
    let id = table.iter().position(|slot| {
        slot.as_ref().is_some_and(|t| {
            let ends = if t.is_ipv6 {
                (IpAddr::V6(t.local_ip6), IpAddr::V6(t.remote_ip6))
            } else {
                (IpAddr::V4(t.local_ip), IpAddr::V4(t.remote_ip))
            };
            (t.local_port, t.remote_port) == ports && ends == (local, remote)
        })
    })?;
    Some((id, seq))
}

/// KUnit hook: a report about another packet, one about our SYN, and one for
/// an open connection.
#[cfg(feature = "kunit")]
pub(crate) fn kunit_unreachable() -> [bool; 4] {
    let ip = crate::net::types::Ipv4Addr([10, 255, 0, 1]);
    let mut t = Tcb::new(ip, 61001, ip, 443);
    let syn = t.snd_iss;
    t.state = TcpState::SynSent;
    let other = refuse_connect(&mut t, syn.wrapping_add(1), ConnectFailure::HostUnreachable);
    let ours = refuse_connect(&mut t, syn, ConnectFailure::NetUnreachable);
    let closed = t.state == TcpState::Closed && t.connect_failure == ConnectFailure::NetUnreachable;
    let mut open = Tcb::new(ip, 61002, ip, 443);
    open.state = TcpState::Established;
    let syn = open.snd_iss;
    [other, ours, closed, refuse_connect(&mut open, syn, ConnectFailure::NetUnreachable)]
}

/// KUnit hook: attempts without an answer: too few repetitions, the last one
/// still waiting, and expired. The last value is an open connection.
#[cfg(feature = "kunit")]
pub(crate) fn kunit_connect_expiry() -> [bool; 4] {
    let ip = crate::net::types::Ipv4Addr([10, 255, 0, 1]);
    let wait = RETRANSMIT_TICKS << MAX_RETRANSMITS.min(5);
    let mut t = Tcb::new(ip, 61001, ip, 443);
    // The tick counter wraps around while the attempt waits.
    t.last_send_tick = u32::MAX - 5;
    let end = t.last_send_tick.wrapping_add(wait);
    t.state = TcpState::SynSent;
    t.retransmit_count = MAX_RETRANSMITS - 1;
    let few = expire_connect(&mut t, end);
    t.retransmit_count = MAX_RETRANSMITS;
    let early = expire_connect(&mut t, end.wrapping_sub(1));
    let expired = expire_connect(&mut t, end) && t.connect_failure == ConnectFailure::TimedOut;
    let mut open = Tcb::new(ip, 61002, ip, 443);
    open.state = TcpState::Established;
    open.retransmit_count = MAX_RETRANSMITS;
    open.last_send_tick = t.last_send_tick;
    [few, early, expired, expire_connect(&mut open, end)]
}

/// KUnit hook: segment sizes before and after each step.
#[cfg(feature = "kunit")]
pub(crate) fn kunit_segment_sizes() -> [usize; 6] {
    let ip = crate::net::types::Ipv4Addr([10, 255, 0, 1]);
    let mut t = Tcb::new(ip, 61001, ip, 443);
    t.state = TcpState::Established;
    t.snd_wnd = 65535;
    t.stream.key = 1;
    t.send_buf.extend([0u8; 4000]);
    t.learn_mss(None);
    let unnamed = next_len(&t, 0);
    t.learn_mss(Some(9000));
    let large = next_len(&t, 0);
    t.learn_mss(Some(1388));
    let named = next_len(&t, 0);
    t.snd_nxt = t.snd_una.wrapping_add(2776);
    // Neither a sequence number that was never sent nor a larger size count.
    let (seq, end) = (t.snd_una, t.snd_nxt);
    let refused = shrink(&mut t, end, 1300, 0) || shrink(&mut t, seq, 1500, 0);
    let kept = if refused { 0 } else { mss(&t) };
    let shrunk = if shrink(&mut t, seq, 1300, 0) { next_len(&t, 0) } else { 0 };
    [unnamed, large, named, kept, shrunk, in_flight(&t)]
}

/// KUnit hook: the same for IPv6: unnamed, large, named, after a router's report.
#[cfg(feature = "kunit")]
pub(crate) fn kunit_segment_sizes_v6() -> [usize; 4] {
    let mut address = [0u8; 16];
    (address[0], address[1], address[15]) = (0xfd, 1, 1);
    let ip = crate::net::types::Ipv6Addr(address);
    let mut t = Tcb::new_v6(ip, 61001, ip, 443);
    t.state = TcpState::Established;
    t.snd_wnd = 65535;
    t.stream.key = 1;
    t.send_buf.extend([0u8; 4000]);
    let mut sizes = [0; 4];
    for (size, named) in sizes.iter_mut().zip([None, Some(9000), Some(1368)]) {
        t.learn_mss(named);
        *size = next_len(&t, 0);
    }
    t.snd_nxt = t.snd_una.wrapping_add(1368);
    let seq = t.snd_una;
    if shrink(&mut t, seq, 1300, 0) {
        sizes[3] = next_len(&t, 0);
    }
    sizes
}

pub(super) fn in_flight(t: &Tcb) -> usize {
    t.snd_nxt.wrapping_sub(t.snd_una) as usize
}

/// Configure under the connection lock. The caller pumps after dropping
/// its socket lock since loopback transmission may call input synchronously.
pub(crate) fn configure(id: u32, key: u64, options: Options) -> bool {
    let process = crate::task::scheduler::process_leader_tid();
    let user = crate::task::scheduler::current_thread_uid();
    let stack = &*namespace::current();
    let mut connections = stack.tcp.lock();
    let Some(t) = connections
        .as_mut()
        .and_then(|v| v.get_mut(id as usize))
        .and_then(Option::as_mut)
    else {
        return false;
    };
    if key == 0 || (t.stream.key != 0 && t.stream.key != key) {
        return false;
    }
    if t.stream.key == 0 || !t.stream.options.keepalive && options.keepalive {
        peer_activity(t, timer_current_ticks());
    }
    t.owner_tid = 0;
    if t.stream.process == 0 {
        t.stream.process = process;
        t.stream.user = user;
    }
    t.stream.key = key;
    t.stream.options = options;
    true
}

/// The key of a native connection. It becomes a buffered stream with its
/// first data and keeps its owner.
pub(super) fn adopt(id: u32) -> Option<u64> {
    let stack = &*namespace::current();
    let mut connections = stack.tcp.lock();
    let t = connections.as_mut()?.get_mut(id as usize)?.as_mut().filter(|t| connected(t))?;
    Some(adopt_in(t, timer_current_ticks()))
}

fn adopt_in(t: &mut Tcb, now: u32) -> u64 {
    // Linux sockets count from one.
    static NEXT: AtomicU64 = AtomicU64::new(1 << 63);
    if t.stream.key == 0 {
        t.stream.key = NEXT.fetch_add(1, Ordering::Relaxed);
        t.stream.options.no_delay = true;
        peer_activity(t, now);
    }
    t.stream.key
}

/// Nobody uses the connection any more, but the other side does not have
/// everything yet. Returns true if the timer sees to the rest.
pub(super) fn leave(t: &mut Tcb, now: u32) -> bool {
    let rest = match t.state {
        TcpState::Established | TcpState::CloseWait => !t.send_buf.is_empty(),
        TcpState::FinWait1 | TcpState::LastAck => true,
        _ => false,
    };
    if t.stream.key == 0 || t.reset_received || !rest {
        return false;
    }
    t.stream.closing = true;
    t.owner_tid = 0;
    t.detached_at = Some(now);
    // Nobody reads any more either.
    t.recv_buf = Default::default();
    t.ooo_buf = Default::default();
    true
}

/// Whether a connection that was left can be forgotten, because nobody
/// confirms its end.
pub(super) fn forgotten(t: &mut Tcb, now: u32) -> bool {
    if t.detached_at.is_none() {
        return false;
    }
    match t.state {
        TcpState::Established | TcpState::CloseWait => {}
        TcpState::FinWait1 | TcpState::LastAck => {
            if t.retransmit_count >= MAX_RETRANSMITS
                && age(now, t.last_send_tick) >= RETRANSMIT_TICKS << MAX_RETRANSMITS.min(5)
            {
                return true;
            }
        }
        _ => return false,
    }
    // The time for the end of the other side only starts after ours.
    t.detached_at = Some(now);
    false
}

/// Values that change with new input and with the end of a full send buffer.
/// An edge-triggered poller sees by them that a buffer was drained and filled
/// again between two waits. Read them before the readiness itself.
pub(crate) fn sequence(id: u32) -> (u64, u32) {
    let stack = &*namespace::current();
    let connections = stack.tcp.lock();
    connections
        .as_ref()
        .and_then(|v| v.get(id as usize))
        .and_then(Option::as_ref)
        .map_or((0, 0), |t| (t.rcv_nxt as u64 | (t.fin_received as u64) << 32, t.stream.refused))
}

pub(crate) fn writable(id: u32, key: u64) -> Result<bool, SendError> {
    let stack = &*namespace::current();
    let connections = stack.tcp.lock();
    let t = connections
        .as_ref()
        .and_then(|v| v.get(id as usize))
        .and_then(Option::as_ref)
        .filter(|t| t.stream.key == key && connected(t) && !t.stream.closing)
        .ok_or(SendError::Closed)?;
    Ok(t.send_buf.len() < t.stream.options.send_capacity as usize)
}

/// Accept local bytes exactly once. A return value counts bytes retained
/// by TCP, including a short coalesced tail, not bytes already ACKed.
pub(crate) fn write(id: u32, key: u64, data: &[u8], wait_ticks: u32) -> Result<usize, SendError> {
    let stack = &*namespace::current();
    if data.is_empty() {
        return Ok(0);
    }
    let start = timer_current_ticks();
    loop {
        let n = {
            let mut connections = stack.tcp.lock();
            let t = connections
                .as_mut()
                .and_then(|v| v.get_mut(id as usize))
                .and_then(Option::as_mut)
                .filter(|t| t.stream.key == key && connected(t) && !t.stream.closing)
                .ok_or(SendError::Closed)?;
            let n = data
                .len()
                .min((t.stream.options.send_capacity as usize).saturating_sub(t.send_buf.len()));
            if n < data.len() {
                t.stream.refused = t.stream.refused.wrapping_add(1);
            }
            if n > 0 {
                t.send_buf.try_reserve(n).map_err(|_| SendError::NoMemory)?;
                if t.send_buf.is_empty() {
                    t.last_send_tick = timer_current_ticks();
                    t.stream.last_progress = t.last_send_tick;
                    t.stream.probes = 0;
                }
                t.send_buf.extend(&data[..n]);
            }
            n
        };
        if n != 0 {
            pump_in(stack, id, key);
            return Ok(n);
        }
        if age(timer_current_ticks(), start) >= wait_ticks {
            return Err(SendError::WouldBlock);
        }
        crate::net::poll();
        crate::net::wait_for_poll_progress();
    }
}

/// KUnit hook: who is left to the timer: a connection with a rest, one
/// without, one that never sent, one that was reset, one whose end is on its way.
#[cfg(feature = "kunit")]
pub(crate) fn kunit_leave() -> [bool; 5] {
    let ip = crate::net::types::Ipv4Addr([10, 255, 0, 1]);
    let case = |state: TcpState, sent: bool, queued: usize, reset: bool| {
        let mut t = Tcb::new(ip, 61001, ip, 443);
        t.state = state;
        t.owner_tid = 7;
        if sent {
            adopt_in(&mut t, 0);
        }
        t.send_buf.resize(queued, 0);
        t.reset_received = reset;
        let left = leave(&mut t, 5);
        left && t.stream.closing && t.owner_tid == 0 && t.detached_at == Some(5)
    };
    use TcpState::{Established, FinWait1};
    [
        case(Established, true, 100, false),
        case(Established, true, 0, false),
        case(Established, false, 0, false),
        case(Established, true, 100, true),
        case(FinWait1, true, 0, false),
    ]
}

/// KUnit hook: what the timer does with a connection that was left: the rest
/// moves, nobody takes it for too long, the end is repeated, nobody confirms it.
#[cfg(feature = "kunit")]
pub(crate) fn kunit_left_expiry() -> [bool; 4] {
    let ip = crate::net::types::Ipv4Addr([10, 255, 0, 1]);
    let mut t = Tcb::new(ip, 61001, ip, 443);
    t.state = TcpState::Established;
    adopt_in(&mut t, 0);
    t.send_buf.resize(100, 0);
    leave(&mut t, 0);
    let expires = |t: &mut Tcb, now: u32| !forgotten(t, now) && maintenance(t, now, 1000) == Maintenance::Expire;
    let end = PATIENCE_MS as u32;
    let early = expires(&mut t, end - 1);
    let late = expires(&mut t, end);
    t.state = TcpState::FinWait1;
    t.send_buf.clear();
    t.retransmit_count = MAX_RETRANSMITS;
    t.last_send_tick = end;
    let wait = RETRANSMIT_TICKS << MAX_RETRANSMITS.min(5);
    [early, late, forgotten(&mut t, end + wait - 1), forgotten(&mut t, end + wait)]
}

/// KUnit hook: what counts as over when the time stamp is one tick ahead of
/// the timer, when it is just too early and when it is time: the wait after
/// the end, an end that nobody confirms, the timer of a stream. Last a pause
/// of 30 days, and the ticks starting again.
#[cfg(feature = "kunit")]
pub(crate) fn kunit_times_ahead() -> ([[bool; 3]; 3], [u32; 2]) {
    let ip = crate::net::types::Ipv4Addr([10, 255, 0, 1]);
    let start = 5000;
    let mut wait = Tcb::new(ip, 61001, ip, 443);
    wait.state = TcpState::TimeWait;
    wait.time_wait_start = start;
    let mut end = Tcb::new(ip, 61002, ip, 443);
    end.state = TcpState::FinWait2;
    end.detached_at = Some(start);
    let mut stream = Tcb::new(ip, 61003, ip, 443);
    stream.state = TcpState::Established;
    adopt_in(&mut stream, start);
    stream.send_buf.resize(100, 0);
    stream.stream.last_progress = start;
    leave(&mut stream, start);
    let around = |limit: u32| [start - 1, start + limit - 1, start + limit];
    (
        [
            around(TIME_WAIT_TICKS).map(|now| wait.close_expired(now, 1000)),
            around(60_000).map(|now| end.close_expired(now, 1000)),
            around(PATIENCE_MS as u32).map(|now| maintenance(&stream, now, 1000) == Maintenance::Expire),
        ],
        [age(30 * 86_400_000, 0), age(5, u32::MAX - 4)],
    )
}

/// KUnit hook: repetitions counted after an answer: with a closed window, with
/// an open one, and without an answer.
#[cfg(feature = "kunit")]
pub(crate) fn kunit_closed_window() -> [u32; 3] {
    let ip = crate::net::types::Ipv4Addr([10, 255, 0, 1]);
    let mut t = Tcb::new(ip, 61001, ip, 443);
    t.retransmit_count = MAX_RETRANSMITS;
    t.snd_wnd = 0;
    let silent = t.retransmit_count;
    peer_activity(&mut t, 1);
    let closed = t.retransmit_count;
    t.retransmit_count = MAX_RETRANSMITS;
    t.snd_wnd = 1000;
    peer_activity(&mut t, 2);
    [closed, t.retransmit_count, silent]
}

fn loopback(t: &Tcb) -> bool {
    !t.is_ipv6 && t.remote_ip.0[0] == 127
}

/// Extend a full segment by the full ones behind it.
fn burst(t: &Tcb, first: usize) -> usize {
    let mss = mss(t);
    if first != mss || loopback(t) {
        return first;
    }
    let flight = in_flight(t);
    let queued = t.send_buf.len().saturating_sub(flight);
    let room = (t.snd_wnd as usize).min(MAX_IN_FLIGHT).saturating_sub(flight);
    let all = queued.min(room).min(crate::net::large::MOST);
    (all - all % mss).max(first)
}

/// KUnit hook: bursts with much data, a small window and a short rest.
#[cfg(feature = "kunit")]
pub(crate) fn kunit_bursts() -> [usize; 4] {
    let ip = crate::net::types::Ipv4Addr([10, 255, 0, 1]);
    let mut t = Tcb::new(ip, 61001, ip, 443);
    t.state = TcpState::Established;
    t.stream.key = 1;
    t.snd_wnd = 1 << 20;
    t.send_buf.resize(200_000, 0);
    let mut sizes = [0; 4];
    let mut take = |t: &Tcb, i: usize| sizes[i] = burst(t, next_len(t, 0));
    take(&t, 0);
    t.snd_wnd = 5000;
    take(&t, 1);
    t.snd_wnd = 1 << 20;
    t.snd_nxt = t.snd_una.wrapping_add(200_000 - 3000);
    take(&t, 2);
    t.snd_nxt = t.snd_una.wrapping_add(200_000 - 80);
    take(&t, 3);
    sizes
}

fn next_len(t: &Tcb, now: u32) -> usize {
    let flight = in_flight(t);
    let queued = t.send_buf.len().saturating_sub(flight);
    if queued == 0 {
        return 0;
    }
    if t.snd_wnd == 0 {
        // Persist probe. NODELAY never bypasses the remote receive window.
        return usize::from(flight == 0 && age(now, t.last_send_tick) >= RETRANSMIT_TICKS);
    }
    let room = (t.snd_wnd as usize)
        .min(MAX_IN_FLIGHT)
        .saturating_sub(flight);
    // The IPv4 loopback interface accepts complete IP datagrams without
    // Ethernet segmentation. Keep the physical and retransmit MSS intact.
    let limit = if loopback(t) { LOOPBACK_PAYLOAD } else { mss(t) };
    let n = queued.min(room).min(limit);
    // Minshall's Nagle variant: one outstanding short segment is enough
    // to hold another. A full-size burst need not delay its first tail.
    if n < mss(t) && t.stream.short_end.is_some() && !t.stream.options.no_delay && !t.stream.closing
    {
        return 0;
    }
    n
}

/// The other side names a new window without taking anything. If it was closed,
/// it threw our probe away: send that byte again with the data behind it at
/// once instead of waiting for the next repetition.
pub(super) fn window_opens(t: &mut Tcb, window: u32) {
    if t.stream.key != 0 && t.snd_wnd == 0 && window != 0 && in_flight(t) == 1 {
        t.snd_nxt = t.snd_una;
        t.stream.short_end = None;
        super::sack::restart(t);
    }
    t.snd_wnd = window;
}

/// KUnit hook: what is sent next after the window opens: with only the probe
/// on its way, with data on its way, and if it was open before.
#[cfg(feature = "kunit")]
pub(crate) fn kunit_window_opens() -> [(usize, usize); 3] {
    let ip = crate::net::types::Ipv4Addr([10, 255, 0, 1]);
    [(0, 1), (0, 1460), (500, 1)].map(|(window, flight)| {
        let mut t = Tcb::new(ip, 61001, ip, 443);
        t.state = TcpState::Established;
        adopt_in(&mut t, 0);
        t.learn_mss(Some(1460));
        t.send_buf.resize(10_000, 0);
        t.snd_wnd = window;
        t.snd_nxt = t.snd_una.wrapping_add(flight);
        window_opens(&mut t, 60_000);
        (in_flight(&t), next_len(&t, 0))
    })
}

/// Only the sent prefix can be acknowledged. Keep any unsent tail.
pub(super) fn acknowledge(t: &mut Tcb, ack: u32, now: u32) {
    let delta = ack.wrapping_sub(t.snd_una) as usize;
    if delta == 0 || delta > in_flight(t) {
        return;
    }
    t.stream.last_progress = now;
    peer_activity(t, now);
    t.snd_una = ack;
    t.send_buf.drain(..delta.min(t.send_buf.len()));
    super::sack::advanced(t);
    if t.stream
        .short_end
        .is_some_and(|end| (ack.wrapping_sub(end) as i32) >= 0)
    {
        t.stream.short_end = None;
    }
    t.dup_ack_count = 0;
    t.retransmit_count = 0;
    t.last_send_tick = now;
}

pub(super) fn ready(t: &Tcb, now: u32) -> bool {
    t.stream.key != 0
        && !t.stream.active
        && connected(t)
        && ((t.stream.closing && t.send_buf.is_empty()) || next_len(t, now) != 0)
}

/// Defer FIN until all accepted bytes have actually been acknowledged.
pub(crate) fn shutdown(id: u32, key: u64) -> bool {
    let stack = &*namespace::current();
    {
        let mut connections = stack.tcp.lock();
        let Some(t) = connections
            .as_mut()
            .and_then(|v| v.get_mut(id as usize))
            .and_then(Option::as_mut)
            .filter(|t| t.stream.key == key && connected(t))
        else {
            return false;
        };
        t.stream.closing = true;
    }
    pump_in(stack, id, key);
    notify(Source::Tcp(id));
    true
}

/// Serialize a bounded burst. Reserve sequence space under the lock, but
/// never call a driver (or reentrant loopback input) while holding it.
pub(crate) fn pump(id: u32, key: u64) {
    pump_in(&namespace::current(), id, key)
}

pub(super) fn pump_in(stack: &NetworkNamespace, id: u32, key: u64) {
    let mut small = [0u8; MSS];
    let mut large = alloc::vec::Vec::new();
    let mut stopped = false;
    let cuts = crate::net::large::supported(stack);
    for step in 0..=SEND_BATCH_SIZE {
        let mut connections = stack.tcp.lock();
        let Some(t) = connections
            .as_mut()
            .and_then(|v| v.get_mut(id as usize))
            .and_then(Option::as_mut)
            .filter(|t| key != 0 && t.stream.key == key)
        else {
            return;
        };
        if step == 0 && t.stream.active {
            return;
        }
        let now = timer_current_ticks();
        if stopped || step == SEND_BATCH_SIZE || !connected(t) {
            t.stream.active = false;
            return;
        }
        let mut n = next_len(t, now);
        if cuts {
            n = burst(t, n);
        }
        let bytes = if n > MSS && large.try_reserve(n.saturating_sub(large.len())).is_ok() {
            if large.len() < n {
                large.resize(n, 0u8);
            }
            &mut large[..n]
        } else {
            n = n.min(MSS);
            &mut small[..n]
        };
        let seq = t.snd_nxt;
        let flags;
        if n != 0 {
            let flight = in_flight(t);
            let (front, back) = t.send_buf.as_slices();
            let part = n.min(front.len().saturating_sub(flight));
            if part != 0 {
                bytes[..part].copy_from_slice(&front[flight..flight + part]);
            }
            if part < n {
                let offset = flight.saturating_sub(front.len());
                bytes[part..n].copy_from_slice(&back[offset..offset + n - part]);
            }
            t.snd_nxt = seq.wrapping_add(n as u32);
            if n < mss(t) {
                t.stream.short_end = Some(t.snd_nxt);
            }
            if flight == 0 {
                t.last_send_tick = now;
                t.retransmit_count = 0;
            }
            flags = PSH | ACK;
        } else if t.stream.closing && t.send_buf.is_empty() {
            t.state = if t.state == TcpState::CloseWait {
                TcpState::LastAck
            } else {
                TcpState::FinWait1
            };
            t.snd_nxt = seq.wrapping_add(1);
            t.last_send_tick = now;
            t.retransmit_count = 0;
            flags = FIN | ACK;
        } else {
            t.stream.active = false;
            return;
        }
        t.stream.active = true;
        t.pending_ack = false;
        t.ack_seg_count = 0;
        t.last_ack_tick = now;
        let (lp, rp, ack, win) = (
            t.local_port,
            t.remote_port,
            t.rcv_nxt,
            t.advertised_window(),
        );
        // A failed driver transmit remains in the retained prefix for the
        // normal retransmission timer. Never ask userspace to resend it.
        let mss = mss(t);
        stopped = if cuts && n > mss {
            use crate::net::types::IpAddr;
            let ends = if t.is_ipv6 {
                (IpAddr::V6(t.local_ip6), lp, IpAddr::V6(t.remote_ip6), rp)
            } else {
                (IpAddr::V4(t.local_ip), lp, IpAddr::V4(t.remote_ip), rp)
            };
            drop(connections);
            !super::send::send_burst(stack, ends, seq, ack, win, &bytes[..n], mss)
        } else if t.is_ipv6 {
            let (src, dst) = (t.local_ip6, t.remote_ip6);
            drop(connections);
            !send_segment_v6(stack, src, lp, dst, rp, seq, ack, flags, win, &bytes[..n])
        } else {
            let (src, dst) = (t.local_ip, t.remote_ip);
            drop(connections);
            !send_segment(stack, src, lp, dst, rp, seq, ack, flags, win, &bytes[..n])
        };
    }
}

/// Elapsed time in the monotonic timer domain. Avoid rounding a positive
/// millisecond deadline down to zero on a slow platform.
fn elapsed_ms(now: u32, since: u32, hz: u64) -> u64 {
    u64::from(age(now, since)) * 1000 / hz.max(1)
}

/// Last valid peer activity for idle probes. This is intentionally separate
/// from the send deadline: repeated zero-window ACKs are not data progress.
pub(super) fn peer_activity(t: &mut Tcb, now: u32) {
    t.stream.last_input = now;
    t.stream.probes = 0;
    // It answers, but has no room. Go on asking, however long that takes.
    if t.snd_wnd == 0 {
        t.retransmit_count = t.retransmit_count.min(MAX_RETRANSMITS - 2);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Maintenance {
    None,
    Probe,
    Expire,
}

pub(super) fn maintenance(t: &Tcb, now: u32, hz: u64) -> Maintenance {
    if t.stream.key == 0 || !connected(t) || t.stream.active {
        return Maintenance::None;
    }
    let deadline = t.stream.options.user_timeout_ms as u64;
    if !t.send_buf.is_empty() {
        let waited = elapsed_ms(now, t.stream.last_progress, hz);
        if deadline != 0 && waited >= deadline {
            return Maintenance::Expire;
        }
        // Nobody waits for this rest any more, and nobody takes it.
        if t.detached_at.is_some() && waited >= PATIENCE_MS {
            return Maintenance::Expire;
        }
        // Once normal retransmission attempts are exhausted, a buffered
        // socket must report failure rather than retain an undrainable queue.
        if deadline == 0
            && t.retransmit_count >= MAX_RETRANSMITS
            && age(now, t.last_send_tick) >= RETRANSMIT_TICKS << MAX_RETRANSMITS.min(5)
        {
            return Maintenance::Expire;
        }
        return Maintenance::None;
    }
    if !t.stream.options.keepalive || t.stream.closing || t.state != TcpState::Established {
        return Maintenance::None;
    }
    let idle = elapsed_ms(now, t.stream.last_input, hz);
    let options = t.stream.options;
    if t.stream.probes == 0 {
        return if idle >= u64::from(options.keep_idle_secs) * 1000 {
            Maintenance::Probe
        } else {
            Maintenance::None
        };
    }
    if elapsed_ms(now, t.stream.last_probe, hz) < u64::from(options.keep_interval_secs) * 1000 {
        return Maintenance::None;
    }
    // USER_TIMEOUT overrides the normal keepalive retry limit, but does
    // not start keepalive early on an otherwise healthy idle connection.
    if (deadline != 0 && idle >= deadline)
        || (deadline == 0 && t.stream.probes >= u32::from(options.keep_count))
    {
        Maintenance::Expire
    } else {
        Maintenance::Probe
    }
}

pub(crate) fn timed_out(id: u32, key: u64, take_error: bool) -> bool {
    let stack = &*namespace::current();
    let mut connections = stack.tcp.lock();
    let Some(t) = connections
        .as_mut()
        .and_then(|v| v.get_mut(id as usize))
        .and_then(Option::as_mut)
        .filter(|t| t.stream.key == key)
    else {
        return false;
    };
    if take_error {
        core::mem::take(&mut t.stream.timeout_pending)
    } else {
        t.stream.timeout_pending
    }
}

/// Timer work, revalidated while holding the connection lock. A received
/// packet or a descriptor teardown may have raced the timer snapshot.
pub(super) fn tick(stack: &NetworkNamespace, id: u32, key: u64) {
    let mut connections = stack.tcp.lock();
    let Some(table) = connections.as_mut() else {
        return;
    };
    let Some(t) = table
        .get_mut(id as usize)
        .and_then(Option::as_mut)
        .filter(|t| t.stream.key == key)
    else {
        return;
    };
    let now = timer_current_ticks();
    let action = maintenance(t, now, crate::arch::hal::timer_frequency_hz());
    let (seq, flags, wake) = match action {
        Maintenance::None => {
            drop(connections);
            pump_in(stack, id, key);
            return;
        }
        Maintenance::Probe => {
            t.stream.probes = t.stream.probes.saturating_add(1);
            t.stream.last_probe = now;
            (t.snd_una.wrapping_sub(1), ACK, 0)
        }
        Maintenance::Expire => {
            t.stream.timeout_pending = true;
            t.reset_received = true;
            t.state = TcpState::Closed;
            t.pending_ack = false;
            t.release_buffers();
            (t.snd_nxt, RST | ACK, core::mem::take(&mut t.waiting_tid))
        }
    };
    let (lp, rp, ack, win) = (
        t.local_port,
        t.remote_port,
        t.rcv_nxt,
        t.advertised_window(),
    );
    let (src, dst) = (t.local_ip, t.remote_ip);
    let v6 = t.is_ipv6.then_some((t.local_ip6, t.remote_ip6));
    if action == Maintenance::Expire {
        super::util::remove_slot_hash(stack, table, id as usize);
    }
    drop(connections);
    if action == Maintenance::Expire {
        notify(Source::Tcp(id));
    }
    if wake != 0 {
        crate::task::scheduler::try_wake_thread(wake);
    }
    if let Some((src, dst)) = v6 {
        send_segment_v6(stack, src, lp, dst, rp, seq, ack, flags, win, &[]);
    } else {
        send_segment(stack, src, lp, dst, rp, seq, ack, flags, win, &[]);
    }
}
