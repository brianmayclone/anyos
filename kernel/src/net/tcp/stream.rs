//! Buffered stream writes. The queue retains the transmitted prefix for
//! retransmission and the unsent suffix for Nagle coalescing / flow control.
//! Legacy synchronous callers use only the transmitted prefix.
use super::{
    send::{send_segment, send_segment_v6},
    tcb::*,
    TCP_CONNECTIONS,
};
use crate::arch::hal::timer_current_ticks;

#[derive(Clone, Copy, Default)]
pub(crate) struct Options {
    pub no_delay: bool,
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
    let mut connections = TCP_CONNECTIONS.lock();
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
    t.owner_tid = 0;
    t.stream.key = key;
    t.stream.options = options;
    true
}

pub(crate) fn writable(id: u32, key: u64) -> Result<bool, SendError> {
    let connections = TCP_CONNECTIONS.lock();
    let t = connections
        .as_ref()
        .and_then(|v| v.get(id as usize))
        .and_then(Option::as_ref)
        .filter(|t| t.stream.key == key && connected(t) && !t.stream.closing)
        .ok_or(SendError::Closed)?;
    Ok(t.send_buf.len() < MAX_SEND_BUF)
}

/// Accept local bytes exactly once. A return value counts bytes retained
/// by TCP, including a short coalesced tail, not bytes already ACKed.
pub(crate) fn write(id: u32, key: u64, data: &[u8], wait_ticks: u32) -> Result<usize, SendError> {
    if data.is_empty() {
        return Ok(0);
    }
    let start = timer_current_ticks();
    loop {
        let n = {
            let mut connections = TCP_CONNECTIONS.lock();
            let t = connections
                .as_mut()
                .and_then(|v| v.get_mut(id as usize))
                .and_then(Option::as_mut)
                .filter(|t| t.stream.key == key && connected(t) && !t.stream.closing)
                .ok_or(SendError::Closed)?;
            let n = data
                .len()
                .min(MAX_SEND_BUF.saturating_sub(t.send_buf.len()));
            if n > 0 {
                t.send_buf.try_reserve(n).map_err(|_| SendError::NoMemory)?;
                if t.send_buf.is_empty() {
                    t.last_send_tick = timer_current_ticks();
                }
                t.send_buf.extend(&data[..n]);
            }
            n
        };
        if n != 0 {
            pump(id, key);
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
    let n = queued.min(room).min(mss(t));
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
    {
        let mut connections = TCP_CONNECTIONS.lock();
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
    pump(id, key);
    true
}

/// Serialize a bounded burst. Reserve sequence space under the lock, but
/// never call a driver (or reentrant loopback input) while holding it.
pub(crate) fn pump(id: u32, key: u64) {
    let mut bytes = [0u8; MSS];
    let mut stopped = false;
    for step in 0..=SEND_BATCH_SIZE {
        let mut connections = TCP_CONNECTIONS.lock();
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
        let n = next_len(t, now);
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
            !send_segment_v6(src, lp, dst, rp, seq, ack, flags, win, &bytes[..n])
        } else {
            let (src, dst) = (t.local_ip, t.remote_ip);
            drop(connections);
            !send_segment(src, lp, dst, rp, seq, ack, flags, win, &bytes[..n])
        };
    }
}
