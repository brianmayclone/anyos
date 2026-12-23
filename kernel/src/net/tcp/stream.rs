//! Buffered stream writes. The queue retains the transmitted prefix for
//! retransmission and the unsent suffix for Nagle coalescing / flow control.
//! Legacy synchronous callers use only the transmitted prefix.
use crate::net::namespace::{self, NetworkNamespace};
use super::{
    send::{send_segment, send_segment_v6},
    tcb::*,
};
use crate::arch::hal::timer_current_ticks;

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

fn connected(t: &Tcb) -> bool {
    matches!(t.state, TcpState::Established | TcpState::CloseWait) && !t.reset_received
}

pub(super) fn mss(t: &Tcb) -> usize {
    // The basic IPv6 header uses twenty bytes more than IPv4.
    if t.is_ipv6 {
        MSS_V6
    } else {
        MSS
    }
}

pub(super) fn in_flight(t: &Tcb) -> usize {
    t.snd_nxt.wrapping_sub(t.snd_una) as usize
}

/// Configure under the connection lock. The caller pumps after dropping
/// its socket lock since loopback transmission may call input synchronously.
pub(crate) fn configure(id: u32, key: u64, options: Options) -> bool {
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
    t.stream.key = key;
    t.stream.options = options;
    true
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
        if timer_current_ticks().wrapping_sub(start) >= wait_ticks {
            return Err(SendError::WouldBlock);
        }
        crate::net::poll();
        crate::net::wait_for_poll_progress();
    }
}

fn next_len(t: &Tcb, now: u32) -> usize {
    let flight = in_flight(t);
    let queued = t.send_buf.len().saturating_sub(flight);
    if queued == 0 {
        return 0;
    }
    if t.snd_wnd == 0 {
        // Persist probe. NODELAY never bypasses the remote receive window.
        return usize::from(flight == 0 && now.wrapping_sub(t.last_send_tick) >= RETRANSMIT_TICKS);
    }
    let room = (t.snd_wnd as usize)
        .min(MAX_IN_FLIGHT)
        .saturating_sub(flight);
    // The IPv4 loopback interface accepts complete IP datagrams without
    // Ethernet segmentation. Keep the physical and retransmit MSS intact.
    let limit = if !t.is_ipv6 && t.remote_ip.0[0] == 127 {
        LOOPBACK_PAYLOAD
    } else {
        mss(t)
    };
    let n = queued.min(room).min(limit);
    // Minshall's Nagle variant: one outstanding short segment is enough
    // to hold another. A full-size burst need not delay its first tail.
    if n < mss(t) && t.stream.short_end.is_some() && !t.stream.options.no_delay && !t.stream.closing
    {
        return 0;
    }
    n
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
    true
}

/// Serialize a bounded burst. Reserve sequence space under the lock, but
/// never call a driver (or reentrant loopback input) while holding it.
pub(crate) fn pump(id: u32, key: u64) {
    pump_in(&namespace::current(), id, key)
}

pub(super) fn pump_in(stack: &NetworkNamespace, id: u32, key: u64) {
    let mut small = [0u8; MSS];
    let mut burst = alloc::vec::Vec::new();
    let mut stopped = false;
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
        let bytes = if n > MSS && burst.try_reserve(n.saturating_sub(burst.len())).is_ok() {
            if burst.len() < n {
                burst.resize(n, 0u8);
            }
            &mut burst[..n]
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
        stopped = if t.is_ipv6 {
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
    now.wrapping_sub(since) as u64 * 1000 / hz.max(1)
}

/// Last valid peer activity for idle probes. This is intentionally separate
/// from the send deadline: repeated zero-window ACKs are not data progress.
pub(super) fn peer_activity(t: &mut Tcb, now: u32) {
    t.stream.last_input = now;
    t.stream.probes = 0;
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
        let age = elapsed_ms(now, t.stream.last_progress, hz);
        if deadline != 0 && age >= deadline {
            return Maintenance::Expire;
        }
        // Once normal retransmission attempts are exhausted, a buffered
        // socket must report failure rather than retain an undrainable queue.
        if deadline == 0
            && t.retransmit_count >= MAX_RETRANSMITS
            && now.wrapping_sub(t.last_send_tick) >= RETRANSMIT_TICKS << MAX_RETRANSMITS.min(5)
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
    if wake != 0 {
        crate::task::scheduler::try_wake_thread(wake);
    }
    if let Some((src, dst)) = v6 {
        send_segment_v6(stack, src, lp, dst, rp, seq, ack, flags, win, &[]);
    } else {
        send_segment(stack, src, lp, dst, rp, seq, ack, flags, win, &[]);
    }
}
