//! Selective acknowledgement (RFC 2018) and recovery from loss.
//!
//! The receiver names the ranges that arrived behind a gap. The sender then
//! repeats only what is missing, several gaps within one round trip. Without
//! the option on both sides the first missing segment is repeated and each
//! partial acknowledgement brings the next one (RFC 6582).
use super::send::checksum_and_send;
use super::send::checksum_and_send_v6;
use super::tcb::*;
use super::util::{is_seq_gt, is_seq_gte, is_seq_lte};
use crate::net::namespace::NetworkNamespace;
use alloc::vec::Vec;
use core::sync::atomic::Ordering;

/// As many ranges as fit into the options of one header.
pub(super) const BLOCKS: usize = 4;
/// Bytes of the option that offers SACK in a SYN, with padding.
pub(super) const PERMITTED: [u8; 4] = [4, 2, 1, 1];
/// Ranges the sender remembers. A new one beyond that is ignored.
const REMEMBERED: usize = 256;
/// Repeated segments per incoming acknowledgement.
const PER_ACK: usize = 2;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(crate) struct Blocks {
    ranges: [(u32, u32); BLOCKS],
    count: u8,
}

impl Blocks {
    pub fn as_slice(&self) -> &[(u32, u32)] {
        &self.ranges[..self.count as usize]
    }

    fn push(&mut self, range: (u32, u32)) {
        if (self.count as usize) < BLOCKS && !self.as_slice().contains(&range) {
            self.ranges[self.count as usize] = range;
            self.count += 1;
        }
    }

    /// Read the option: kind, length, then pairs of sequence numbers.
    pub fn parse(option: &[u8]) -> Self {
        let mut blocks = Self::default();
        if option.len() < 2 || (option.len() - 2) % 8 != 0 {
            return blocks;
        }
        for pair in option[2..].chunks_exact(8) {
            let start = u32::from_be_bytes([pair[0], pair[1], pair[2], pair[3]]);
            let end = u32::from_be_bytes([pair[4], pair[5], pair[6], pair[7]]);
            blocks.push((start, end));
        }
        blocks
    }

    /// Write the option with its padding. Returns its length.
    fn write(&self, out: &mut [u8]) -> usize {
        if self.count == 0 {
            return 0;
        }
        let length = 4 + 8 * self.count as usize;
        out[..4].copy_from_slice(&[1, 1, 5, (length - 2) as u8]);
        for (range, out) in self.as_slice().iter().zip(out[4..].chunks_exact_mut(8)) {
            out[..4].copy_from_slice(&range.0.to_be_bytes());
            out[4..].copy_from_slice(&range.1.to_be_bytes());
        }
        length
    }
}

/// State of one connection.
#[derive(Default)]
pub(crate) struct Sack {
    /// Both sides offered the option.
    pub allowed: bool,
    /// Receiver: places within the ranges reported last, newest first.
    recent: [Option<u32>; BLOCKS],
    /// Sender: ranges the other side holds, sorted, without overlap.
    held: Vec<(u32, u32)>,
    /// Sender: end of what was on its way when a loss was noticed.
    recover: Option<u32>,
    /// Sender: everything missing before this was already repeated.
    next: u32,
}

/// The ranges to report with an acknowledgement. RFC 2018 wants the one with
/// the newest segment first, then those reported before.
pub(super) fn report(t: &mut Tcb, newest: u32) -> Blocks {
    let mut blocks = Blocks::default();
    if !t.sack.allowed || t.ooo_buf.is_empty() {
        t.sack.recent = [None; BLOCKS];
        return blocks;
    }
    let range = |at: u32| {
        t.ooo_buf.iter().find_map(|s| {
            let end = s.seq.wrapping_add(s.data.len() as u32);
            (is_seq_gte(at, s.seq) && is_seq_gt(end, at)).then_some((s.seq, end))
        })
    };
    for at in core::iter::once(newest).chain(t.sack.recent.iter().flatten().copied()) {
        if let Some(range) = range(at) {
            blocks.push(range);
        }
    }
    let mut recent = [None; BLOCKS];
    for (slot, range) in recent.iter_mut().zip(blocks.as_slice()) {
        *slot = Some(range.0);
    }
    t.sack.recent = recent;
    blocks
}

fn flight_end(t: &Tcb) -> u32 {
    t.snd_nxt
}

/// Take over what the other side holds. Forged or outdated ranges do not count.
pub(super) fn learn(t: &mut Tcb, blocks: &Blocks) {
    if !t.sack.allowed {
        return;
    }
    for &(start, end) in blocks.as_slice() {
        if !is_seq_gt(end, start) || !is_seq_gt(start, t.snd_una) || is_seq_gt(end, flight_end(t)) {
            continue;
        }
        insert(&mut t.sack.held, start, end);
    }
}

fn insert(held: &mut Vec<(u32, u32)>, mut start: u32, mut end: u32) {
    let first = held.iter().position(|r| is_seq_gte(r.1, start)).unwrap_or(held.len());
    let mut last = first;
    while last < held.len() && is_seq_lte(held[last].0, end) {
        if is_seq_gt(start, held[last].0) {
            start = held[last].0;
        }
        if is_seq_gt(held[last].1, end) {
            end = held[last].1;
        }
        last += 1;
    }
    if first == last {
        if held.len() < REMEMBERED && held.try_reserve(1).is_ok() {
            held.insert(first, (start, end));
        }
    } else {
        held[first] = (start, end);
        held.drain(first + 1..last);
    }
}

/// Decide after an acknowledgement whether segments were lost.
pub(super) fn notice_loss(t: &mut Tcb) {
    if t.sack.recover.is_some() || t.send_buf.is_empty() || t.snd_una == t.snd_nxt {
        return;
    }
    let held: usize = t.sack.held.iter().map(|r| r.1.wrapping_sub(r.0) as usize).sum();
    if t.dup_ack_count >= 3 || held >= 3 * super::stream::mss(t) {
        t.sack.recover = Some(t.snd_nxt);
        t.sack.next = t.snd_una;
        t.retransmit_count = 0;
    }
}

/// `t.snd_una` moved forward.
pub(super) fn advanced(t: &mut Tcb) {
    let una = t.snd_una;
    t.sack.held.retain(|r| is_seq_gt(r.1, una));
    if let Some(first) = t.sack.held.first_mut().filter(|r| is_seq_gt(una, r.0)) {
        first.0 = una;
    }
    match t.sack.recover {
        Some(end) if is_seq_gte(una, end) => t.sack.recover = None,
        Some(_) if is_seq_gt(una, t.sack.next) => t.sack.next = una,
        _ => {}
    }
}

/// The timer repeats the first `length` bytes. The other side may have thrown
/// away what it held (RFC 2018, 8), so start over.
pub(super) fn timeout(t: &mut Tcb, length: usize) {
    t.sack.held.clear();
    t.sack.recover = Some(t.snd_nxt);
    t.sack.next = t.snd_una.wrapping_add(length as u32);
}

/// The segments are cut anew: nothing counts as sent any more.
pub(super) fn restart(t: &mut Tcb) {
    t.sack.held.clear();
    t.sack.recover = None;
}

/// The next missing segment that was not repeated yet.
fn missing(t: &Tcb) -> Option<(u32, usize)> {
    let recover = t.sack.recover?;
    let mut start = t.sack.next;
    if is_seq_gt(t.snd_una, start) {
        start = t.snd_una;
    }
    let mut end = None;
    for &(from, to) in &t.sack.held {
        if is_seq_gt(from, start) {
            end = Some(from);
            break;
        }
        if is_seq_gt(to, start) {
            start = to;
        }
    }
    // Behind the last held range nothing says that a segment is missing. The
    // first segment is the exception, a repeated acknowledgement asks for it.
    let end = match end {
        Some(end) => end,
        None if start == t.snd_una => recover,
        None => return None,
    };
    let end = if is_seq_gt(end, recover) { recover } else { end };
    if !is_seq_gt(end, start) {
        return None;
    }
    Some((start, (end.wrapping_sub(start) as usize).min(super::stream::mss(t))))
}

/// Whether [`repeat`] has something to do.
pub(super) fn pending(t: &Tcb) -> bool {
    matches!(t.state, TcpState::Established | TcpState::CloseWait) && missing(t).is_some()
}

/// Repeat missing segments, without the lock while a driver sends.
/// `iss` tells a new connection in the same slot apart.
pub(super) fn repeat(stack: &NetworkNamespace, id: usize, iss: u32) {
    let mut data = [0u8; MSS];
    for _ in 0..PER_ACK {
        let mut connections = stack.tcp.lock();
        let Some(t) = connections
            .as_mut()
            .and_then(|table| table.get_mut(id))
            .and_then(Option::as_mut)
            .filter(|t| t.snd_iss == iss && pending(t))
        else {
            return;
        };
        let Some((seq, length)) = missing(t) else { return };
        let offset = seq.wrapping_sub(t.snd_una) as usize;
        if offset + length > t.send_buf.len() {
            return;
        }
        let (front, back) = t.send_buf.as_slices();
        let part = length.min(front.len().saturating_sub(offset));
        data[..part].copy_from_slice(&front[front.len().min(offset)..][..part]);
        if part < length {
            let from = (offset + part) - front.len();
            data[part..length].copy_from_slice(&back[from..from + length - part]);
        }
        t.sack.next = seq.wrapping_add(length as u32);
        t.last_send_tick = crate::arch::hal::timer_current_ticks();
        stack.retransmits.fetch_add(1, Ordering::Relaxed);
        let (lp, rp, ack, window) =
            (t.local_port, t.remote_port, t.rcv_nxt, t.advertised_window());
        let sent = if t.is_ipv6 {
            let (local, remote) = (t.local_ip6, t.remote_ip6);
            drop(connections);
            super::send::send_segment_v6(
                stack, local, lp, remote, rp, seq, ack, PSH | ACK, window, &data[..length])
        } else {
            let (local, remote) = (t.local_ip, t.remote_ip);
            drop(connections);
            super::send::send_segment(
                stack, local, lp, remote, rp, seq, ack, PSH | ACK, window, &data[..length])
        };
        if !sent {
            return;
        }
    }
}

/// An acknowledgement without data that names the ranges behind a gap.
pub(super) fn acknowledge(
    stack: &NetworkNamespace,
    ends: (crate::net::types::IpAddr, u16, crate::net::types::IpAddr, u16),
    seq: u32,
    ack: u32,
    window: u16,
    blocks: &Blocks,
) -> bool {
    use crate::net::types::IpAddr;
    let mut segment = [0u8; TCP_HEADER_LEN + 40];
    segment[0..2].copy_from_slice(&ends.1.to_be_bytes());
    segment[2..4].copy_from_slice(&ends.3.to_be_bytes());
    segment[4..8].copy_from_slice(&seq.to_be_bytes());
    segment[8..12].copy_from_slice(&ack.to_be_bytes());
    segment[13] = ACK;
    segment[14..16].copy_from_slice(&window.to_be_bytes());
    let length = TCP_HEADER_LEN + blocks.write(&mut segment[TCP_HEADER_LEN..]);
    segment[12] = ((length / 4) as u8) << 4;
    match (ends.0, ends.2) {
        (IpAddr::V4(local), IpAddr::V4(remote)) => {
            checksum_and_send(stack, local, remote, &mut segment[..length], ACK)
        }
        (IpAddr::V6(local), IpAddr::V6(remote)) => {
            checksum_and_send_v6(stack, local, remote, &mut segment[..length], ACK)
        }
        _ => false,
    }
}

/// KUnit hook: receiver side. Three gaps, then the first one closes.
#[cfg(feature = "kunit")]
pub(crate) fn kunit_report() -> bool {
    let ip = crate::net::types::Ipv4Addr([10, 255, 0, 1]);
    let mut t = Tcb::new(ip, 61001, ip, 443);
    t.rcv_nxt = u32::MAX - 150;
    let at = |offset: u32| (u32::MAX - 150).wrapping_add(offset);
    let mut put = |t: &mut Tcb, offset: u32| {
        t.ooo_buf.push(OooSegment { seq: at(offset), data: alloc::vec![0; 100] });
        report(t, at(offset))
    };
    let silent = put(&mut t, 100).as_slice().is_empty();
    t.sack.allowed = true;
    let one = report(&mut t, at(100));
    let two = put(&mut t, 300);
    let three = put(&mut t, 500);
    let mut wire = [0u8; 40];
    let length = three.write(&mut wire);
    let back = Blocks::parse(&wire[2..length]);
    // The first range was taken over into the stream.
    t.ooo_buf.remove(0);
    let left = report(&mut t, at(0));
    silent
        && one.as_slice() == [(at(100), at(200))]
        && two.as_slice() == [(at(300), at(400)), (at(100), at(200))]
        && three.as_slice() == [(at(500), at(600)), (at(300), at(400)), (at(100), at(200))]
        && length == 28
        && back == three
        && left.as_slice() == [(at(500), at(600)), (at(300), at(400))]
        && Blocks::parse(&[5, 9, 0, 0, 0, 0, 0, 0, 0]).as_slice().is_empty()
}

/// KUnit hook: sender side. The offsets and lengths that are repeated after
/// ranges were lost, with and without the option.
#[cfg(feature = "kunit")]
pub(crate) fn kunit_repeats() -> Vec<(u32, usize)> {
    let ip = crate::net::types::Ipv4Addr([10, 255, 0, 1]);
    let mut out = Vec::new();
    for allowed in [true, false] {
        let mut t = Tcb::new(ip, 61001, ip, 443);
        t.state = TcpState::Established;
        t.sack.allowed = allowed;
        t.snd_mss = 1000;
        t.snd_una = u32::MAX - 2500;
        t.snd_nxt = t.snd_una.wrapping_add(10_000);
        t.send_buf.extend([0u8; 10_000]);
        let base = t.snd_una;
        let at = |offset: u32| base.wrapping_add(offset);
        let mut take = |t: &mut Tcb, out: &mut Vec<(u32, usize)>| {
            while let Some((seq, length)) = missing(t) {
                out.push((seq.wrapping_sub(base), length));
                t.sack.next = seq.wrapping_add(length as u32);
            }
        };
        // 0..1000 and 3000..4500 are missing. Nonsense must not count.
        let mut blocks = Blocks::default();
        for range in [(1000, 3000), (4500, 6000), (9000, 12_000), (5000, 4000)] {
            blocks.push((at(range.0), at(range.1)));
        }
        learn(&mut t, &blocks);
        if !allowed {
            t.dup_ack_count = 3;
        }
        notice_loss(&mut t);
        take(&mut t, &mut out);
        // The first gap closed. A further range shows another gap.
        t.snd_una = at(3000);
        advanced(&mut t);
        let mut blocks = Blocks::default();
        blocks.push((at(6500), at(7000)));
        learn(&mut t, &blocks);
        take(&mut t, &mut out);
        // Nobody answered: start over.
        timeout(&mut t, 1000);
        take(&mut t, &mut out);
        t.snd_una = at(10_000);
        advanced(&mut t);
        out.push((u32::MAX, usize::from(t.sack.recover.is_some()) + t.sack.held.len()));
    }
    out
}
