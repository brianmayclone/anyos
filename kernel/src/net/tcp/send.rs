//! TCP segment construction and data sending.
//!
//! Provides low-level segment building (`send_segment`, `send_syn_segment`)
//! with dynamic receive window advertisement, and the high-level `send()`
//! function with sliding window, batched locking, and send buffer tracking.

use crate::net::namespace::{self, NetworkNamespace};
use super::tcb::*;
use super::util::is_seq_gte;
use crate::net::types::{IpAddr, Ipv4Addr, Ipv6Addr};
use core::sync::atomic::Ordering;

// ── Low-level segment construction ──────────────────────────────────

/// Build and send a TCP segment with dynamic window advertisement.
///
/// The `window` parameter is the raw value to place in the TCP header
/// (already shifted by the caller if window scaling is in use).
pub(crate) fn send_segment(
    stack: &NetworkNamespace,
    local_ip: Ipv4Addr,
    local_port: u16,
    remote_ip: Ipv4Addr,
    remote_port: u16,
    seq: u32,
    ack_num: u32,
    flags: u8,
    window: u16,
    payload: &[u8],
) -> bool {
    let tcp_len = TCP_HEADER_LEN + payload.len();
    let mut small = [0u8; 1536];
    let mut burst = alloc::vec::Vec::new();
    let segment = if tcp_len <= small.len() {
        &mut small[..tcp_len]
    } else {
        if remote_ip.0[0] != 127 || payload.len() > LOOPBACK_PAYLOAD
            || burst.try_reserve_exact(tcp_len).is_err()
        {
            return false;
        }
        burst.resize(tcp_len, 0);
        &mut burst[..]
    };

    // Source port
    segment[0] = (local_port >> 8) as u8;
    segment[1] = (local_port & 0xFF) as u8;
    // Dest port
    segment[2] = (remote_port >> 8) as u8;
    segment[3] = (remote_port & 0xFF) as u8;
    // Sequence number
    segment[4] = (seq >> 24) as u8;
    segment[5] = (seq >> 16) as u8;
    segment[6] = (seq >> 8) as u8;
    segment[7] = seq as u8;
    // Ack number
    segment[8] = (ack_num >> 24) as u8;
    segment[9] = (ack_num >> 16) as u8;
    segment[10] = (ack_num >> 8) as u8;
    segment[11] = ack_num as u8;
    // Data offset (5 = 20 bytes / 4) + reserved
    segment[12] = 0x50;
    // Flags
    segment[13] = flags;
    // Window (dynamic — reflects actual recv buffer space)
    segment[14] = (window >> 8) as u8;
    segment[15] = (window & 0xFF) as u8;
    // Checksum placeholder (already 0)
    // Urgent pointer (already 0)

    // Payload
    if !payload.is_empty() {
        segment[TCP_HEADER_LEN..tcp_len].copy_from_slice(payload);
    }

    checksum_and_send(stack, local_ip, remote_ip, &mut segment[..tcp_len], flags)
}

/// Send up to a whole burst with one set of headers. The adapter cuts it into
/// segments of `mss` bytes, otherwise this does. `false` after a part failed.
pub(crate) fn send_burst(
    stack: &NetworkNamespace,
    ends: (IpAddr, u16, IpAddr, u16),
    seq: u32,
    ack_num: u32,
    window: u16,
    payload: &[u8],
    mss: usize,
) -> bool {
    let (local, local_port, remote, remote_port) = ends;
    if payload.len() > mss {
        let mut header = [0u8; TCP_HEADER_LEN];
        header[0..2].copy_from_slice(&local_port.to_be_bytes());
        header[2..4].copy_from_slice(&remote_port.to_be_bytes());
        header[4..8].copy_from_slice(&seq.to_be_bytes());
        header[8..12].copy_from_slice(&ack_num.to_be_bytes());
        (header[12], header[13]) = (0x50, PSH | ACK);
        header[14..16].copy_from_slice(&window.to_be_bytes());
        if crate::net::large::send(stack, local, remote, &header, payload, mss) {
            stack.segments_sent.fetch_add(payload.len().div_ceil(mss) as u64, Ordering::Relaxed);
            return true;
        }
    }
    payload.chunks(mss).enumerate().all(|(n, part)| {
        let seq = seq.wrapping_add((n * mss) as u32);
        match (local, remote) {
            (IpAddr::V4(local), IpAddr::V4(remote)) => send_segment(
                stack, local, local_port, remote, remote_port, seq, ack_num, PSH | ACK, window, part),
            (IpAddr::V6(local), IpAddr::V6(remote)) => send_segment_v6(
                stack, local, local_port, remote, remote_port, seq, ack_num, PSH | ACK, window, part),
            _ => false,
        }
    })
}

/// Build and send a SYN or SYN-ACK segment with TCP options. An answer offers
/// `sack` only if the other side did.
///
/// SYN segments advertise the unscaled window per RFC 7323.
pub(crate) fn send_syn_segment(
    stack: &NetworkNamespace,
    local_ip: Ipv4Addr,
    local_port: u16,
    remote_ip: Ipv4Addr,
    remote_port: u16,
    seq: u32,
    ack_num: u32,
    flags: u8,
    sack: bool,
) -> bool {
    // Options: MSS (4 bytes), NOP and Window Scale (4), SACK permitted (4)
    let tcp_len = TCP_HEADER_LEN + if sack { 12 } else { 8 };
    let mut segment = [0u8; 32];

    // Source port
    segment[0] = (local_port >> 8) as u8;
    segment[1] = (local_port & 0xFF) as u8;
    // Dest port
    segment[2] = (remote_port >> 8) as u8;
    segment[3] = (remote_port & 0xFF) as u8;
    // Sequence number
    segment[4] = (seq >> 24) as u8;
    segment[5] = (seq >> 16) as u8;
    segment[6] = (seq >> 8) as u8;
    segment[7] = seq as u8;
    // Ack number
    segment[8] = (ack_num >> 24) as u8;
    segment[9] = (ack_num >> 16) as u8;
    segment[10] = (ack_num >> 8) as u8;
    segment[11] = ack_num as u8;
    segment[12] = ((tcp_len / 4) as u8) << 4;
    // Flags
    segment[13] = flags;
    // Window (SYN window is NOT scaled per RFC 7323)
    let window: u16 = 65535;
    segment[14] = (window >> 8) as u8;
    segment[15] = (window & 0xFF) as u8;
    // Checksum placeholder (bytes 16-17, already 0)
    // Urgent pointer (bytes 18-19, already 0)

    // MSS option: Kind=2, Len=4, MSS=1460
    segment[20] = 2;
    segment[21] = 4;
    segment[22] = (MSS >> 8) as u8;
    segment[23] = (MSS & 0xFF) as u8;
    // NOP padding
    segment[24] = 1;
    // Window Scale option: Kind=3, Len=3, Shift=OUR_WINDOW_SHIFT
    segment[25] = 3;
    segment[26] = 3;
    segment[27] = OUR_WINDOW_SHIFT;
    if sack {
        segment[28..32].copy_from_slice(&super::sack::PERMITTED);
    }

    checksum_and_send(stack, local_ip, remote_ip, &mut segment[..tcp_len], flags)
}

/// Send a crafted SYN for the OS-fingerprint probe (`net::osfp`).
///
/// `opts` must already be padded to a multiple of four bytes and hold at
/// most 40 bytes. The source port lies in the probe range, so no real
/// connection can match the answer.
pub(crate) fn send_probe_syn(
    stack: &NetworkNamespace,
    local_port: u16,
    remote_ip: Ipv4Addr,
    remote_port: u16,
    seq: u32,
    window: u16,
    opts: &[u8],
) -> bool {
    if opts.len() > 40 || opts.len() % 4 != 0 {
        return false;
    }
    let tcp_len = TCP_HEADER_LEN + opts.len();
    let mut segment = [0u8; TCP_HEADER_LEN + 40];
    segment[0..2].copy_from_slice(&local_port.to_be_bytes());
    segment[2..4].copy_from_slice(&remote_port.to_be_bytes());
    segment[4..8].copy_from_slice(&seq.to_be_bytes());
    segment[12] = ((tcp_len / 4) as u8) << 4;
    segment[13] = SYN;
    segment[14..16].copy_from_slice(&window.to_be_bytes());
    segment[TCP_HEADER_LEN..tcp_len].copy_from_slice(opts);
    let local_ip = crate::net::ipv4::source(stack, remote_ip);
    checksum_and_send(stack, local_ip, remote_ip, &mut segment[..tcp_len], SYN)
}

/// Compute TCP checksum and send via IPv4.
pub(super) fn checksum_and_send(
    stack: &NetworkNamespace,
    local_ip: Ipv4Addr,
    remote_ip: Ipv4Addr,
    segment: &mut [u8],
    flags: u8,
) -> bool {
    let tcp_len = segment.len();

    // Compute checksum with pseudo-header
    let pseudo_sum = crate::net::checksum::pseudo_header_checksum(
        local_ip.as_bytes(),
        remote_ip.as_bytes(),
        crate::net::ipv4::PROTO_TCP,
        tcp_len as u16,
    );

    // Ensure checksum field is zero before computing
    segment[16] = 0;
    segment[17] = 0;

    let cksum = tcp_checksum(pseudo_sum, segment);
    segment[16] = (cksum >> 8) as u8;
    segment[17] = (cksum & 0xFF) as u8;

    stack.segments_sent.fetch_add(1, Ordering::Relaxed);
    if flags & RST != 0 {
        stack.resets_sent.fetch_add(1, Ordering::Relaxed);
    }
    crate::net::ipv4::send_ipv4_from(stack, local_ip, remote_ip, crate::net::ipv4::PROTO_TCP, segment)
}

// ── IPv6 segment construction ──────────────────────────────────────

/// Build and send a TCP segment over IPv6 with dynamic window advertisement.
pub(crate) fn send_segment_v6(
    stack: &NetworkNamespace,
    local_ip: Ipv6Addr,
    local_port: u16,
    remote_ip: Ipv6Addr,
    remote_port: u16,
    seq: u32,
    ack_num: u32,
    flags: u8,
    window: u16,
    payload: &[u8],
) -> bool {
    let tcp_len = TCP_HEADER_LEN + payload.len();
    let mut segment = [0u8; 1536];
    if tcp_len > segment.len() {
        return false;
    }

    segment[0] = (local_port >> 8) as u8;
    segment[1] = (local_port & 0xFF) as u8;
    segment[2] = (remote_port >> 8) as u8;
    segment[3] = (remote_port & 0xFF) as u8;
    segment[4] = (seq >> 24) as u8;
    segment[5] = (seq >> 16) as u8;
    segment[6] = (seq >> 8) as u8;
    segment[7] = seq as u8;
    segment[8] = (ack_num >> 24) as u8;
    segment[9] = (ack_num >> 16) as u8;
    segment[10] = (ack_num >> 8) as u8;
    segment[11] = ack_num as u8;
    segment[12] = 0x50;
    segment[13] = flags;
    segment[14] = (window >> 8) as u8;
    segment[15] = (window & 0xFF) as u8;

    if !payload.is_empty() {
        segment[TCP_HEADER_LEN..tcp_len].copy_from_slice(payload);
    }

    checksum_and_send_v6(stack, local_ip, remote_ip, &mut segment[..tcp_len], flags)
}

/// Build and send a SYN or SYN-ACK segment over IPv6 with TCP options.
pub(crate) fn send_syn_segment_v6(
    stack: &NetworkNamespace,
    local_ip: Ipv6Addr,
    local_port: u16,
    remote_ip: Ipv6Addr,
    remote_port: u16,
    seq: u32,
    ack_num: u32,
    flags: u8,
    sack: bool,
) -> bool {
    let tcp_len = TCP_HEADER_LEN + if sack { 12 } else { 8 };
    let mut segment = [0u8; 32];

    segment[0] = (local_port >> 8) as u8;
    segment[1] = (local_port & 0xFF) as u8;
    segment[2] = (remote_port >> 8) as u8;
    segment[3] = (remote_port & 0xFF) as u8;
    segment[4] = (seq >> 24) as u8;
    segment[5] = (seq >> 16) as u8;
    segment[6] = (seq >> 8) as u8;
    segment[7] = seq as u8;
    segment[8] = (ack_num >> 24) as u8;
    segment[9] = (ack_num >> 16) as u8;
    segment[10] = (ack_num >> 8) as u8;
    segment[11] = ack_num as u8;
    segment[12] = ((tcp_len / 4) as u8) << 4;
    segment[13] = flags;
    let window: u16 = 65535;
    segment[14] = (window >> 8) as u8;
    segment[15] = (window & 0xFF) as u8;
    segment[20] = 2;
    segment[21] = 4;
    segment[22] = (MSS_V6 >> 8) as u8;
    segment[23] = (MSS_V6 & 0xFF) as u8;
    segment[24] = 1;
    segment[25] = 3;
    segment[26] = 3;
    segment[27] = OUR_WINDOW_SHIFT;
    if sack {
        segment[28..32].copy_from_slice(&super::sack::PERMITTED);
    }

    checksum_and_send_v6(stack, local_ip, remote_ip, &mut segment[..tcp_len], flags)
}

/// Compute TCP checksum with IPv6 pseudo-header and send.
pub(super) fn checksum_and_send_v6(
    stack: &NetworkNamespace,
    local_ip: Ipv6Addr,
    remote_ip: Ipv6Addr,
    segment: &mut [u8],
    flags: u8,
) -> bool {
    let tcp_len = segment.len();

    let pseudo_sum = crate::net::checksum::pseudo_header_checksum_v6(
        local_ip.as_bytes(),
        remote_ip.as_bytes(),
        crate::net::ipv6::PROTO_TCP,
        tcp_len as u32,
    );

    segment[16] = 0;
    segment[17] = 0;

    let cksum = tcp_checksum(pseudo_sum, segment);
    segment[16] = (cksum >> 8) as u8;
    segment[17] = (cksum & 0xFF) as u8;

    stack.segments_sent.fetch_add(1, Ordering::Relaxed);
    if flags & RST != 0 {
        stack.resets_sent.fetch_add(1, Ordering::Relaxed);
    }
    crate::net::ipv6::send_ipv6_from(stack, Some(local_ip), remote_ip, crate::net::ipv6::PROTO_TCP, segment, 64)
}

/// Send a TCP segment using the appropriate IP version based on TCB state.
pub(crate) fn send_segment_auto(
    stack: &NetworkNamespace,
    tcb: &Tcb,
    seq: u32,
    ack_num: u32,
    flags: u8,
    window: u16,
    payload: &[u8],
) -> bool {
    if tcb.is_ipv6 {
        send_segment_v6(stack,
            tcb.local_ip6,
            tcb.local_port,
            tcb.remote_ip6,
            tcb.remote_port,
            seq,
            ack_num,
            flags,
            window,
            payload,
        )
    } else {
        send_segment(stack,
            tcb.local_ip,
            tcb.local_port,
            tcb.remote_ip,
            tcb.remote_port,
            seq,
            ack_num,
            flags,
            window,
            payload,
        )
    }
}

// ── High-level send ─────────────────────────────────────────────────

/// Send data on an established connection. Returns bytes sent or u32::MAX on error.
///
/// Uses sliding window with batched locking. Data is appended to the
/// connection's send buffer for retransmission support.
pub fn send(socket_id: u32, data: &[u8], timeout_ticks: u32) -> u32 {
    let stack = &*namespace::current();
    let id = socket_id as usize;
    if id >= MAX_CONNECTIONS || data.is_empty() {
        return if data.is_empty() { 0 } else { u32::MAX };
    }

    // Record the base sequence number at the start of our data.
    let (send_base_seq, addresses_v6) = {
        let conns = stack.tcp.lock();
        let table = match conns.as_ref() {
            Some(t) => t,
            None => return u32::MAX,
        };
        match &table[id] {
            Some(tcb) if tcb.state == TcpState::Established => (tcb.snd_nxt,tcb.is_ipv6.then_some((tcb.local_ip6,tcb.remote_ip6))),
            _ => return u32::MAX,
        }
    };

    let start = crate::arch::hal::timer_current_ticks();
    let mut send_offset = 0usize;
    let cuts = crate::net::large::supported(stack);

    // Stack-allocated batch buffer — avoids heap alloc per segment.
    let mut batch: [core::mem::MaybeUninit<BatchSegment>; SEND_BATCH_SIZE] =
        unsafe { core::mem::MaybeUninit::uninit().assume_init() };

    loop {
        // ── Single lock acquisition: compute ack_offset, prepare batch ──
        let (ack_offset, batch_count, mss) = {
            let mut conns = stack.tcp.lock();
            let table = match conns.as_mut() {
                Some(t) => t,
                None => return u32::MAX,
            };
            let tcb = match table[id].as_mut() {
                Some(t) => t,
                None => return u32::MAX,
            };

            if tcb.reset_received || tcb.state == TcpState::Closed {
                return if send_offset > 0 {
                    send_offset as u32
                } else {
                    u32::MAX
                };
            }
            if tcb.state != TcpState::Established {
                return if send_offset > 0 {
                    send_offset as u32
                } else {
                    u32::MAX
                };
            }

            // The input path already drains send_buf by the *delta* of
            // each ACK. Draining the cumulative offset here would discard
            // bytes still needed for retransmission after a partial ACK.
            let ack_offset = if is_seq_gte(tcb.snd_una, send_base_seq) {
                (tcb.snd_una.wrapping_sub(send_base_seq) as usize).min(send_offset)
            } else {
                0
            };

            // All data acknowledged?
            if ack_offset >= data.len() {
                return data.len() as u32;
            }

            let now = crate::arch::hal::timer_current_ticks();
            // A zero-window probe may use a single byte. Keep it in the
            // retransmit queue until ACKed, and never send a full MSS
            // beyond the advertised right edge.
            let window = if tcb.snd_wnd == 0
                && tcb.snd_nxt == tcb.snd_una
                && now.wrapping_sub(tcb.last_send_tick) >= RETRANSMIT_TICKS
            {
                1
            } else {
                (tcb.snd_wnd as usize).min(MAX_IN_FLIGHT)
            };
            let win_val = tcb.advertised_window();

            // Prepare up to SEND_BATCH_SIZE segments under this single lock.
            let mut count = 0usize;
            let mss = super::stream::mss(tcb);
            let most = if cuts { crate::net::large::MOST } else { mss };
            while send_offset < data.len() && count < SEND_BATCH_SIZE {
                let in_flight = tcb.snd_nxt.wrapping_sub(tcb.snd_una) as usize;
                if in_flight >= window {
                    break; // window full
                }
                let remaining_window = window - in_flight;
                let mut chunk_len = most.min(data.len() - send_offset).min(remaining_window);
                if chunk_len > mss {
                    // Only full segments share a burst.
                    chunk_len -= chunk_len % mss;
                }
                let chunk_end = send_offset + chunk_len;
                let chunk = &data[send_offset..chunk_end];

                // Never put bytes on the wire unless they are retained for
                // retransmission. Otherwise a transient TX drop or lost ACK can
                // make the stream unrecoverable.
                if tcb.send_buf.len() + chunk_len > MAX_SEND_BUF {
                    break;
                }

                let seg = BatchSegment {
                    local_ip: tcb.local_ip,
                    local_port: tcb.local_port,
                    remote_ip: tcb.remote_ip,
                    remote_port: tcb.remote_port,
                    seq: tcb.snd_nxt,
                    ack_num: tcb.rcv_nxt,
                    window: win_val,
                    data_start: send_offset,
                    data_end: chunk_end,
                };

                // Append to send buffer for retransmission
                tcb.send_buf.extend(chunk);

                // Update TCB for this segment
                tcb.snd_nxt = tcb.snd_nxt.wrapping_add(chunk_len as u32);
                tcb.last_send_tick = now;
                tcb.retransmit_count = 0;

                batch[count].write(seg);
                count += 1;
                send_offset = chunk_end;
            }

            (ack_offset, count, mss)
        }; // lock released here

        // ── Send all batched segments outside the lock ──
        let mut failed_segment = None;
        for i in 0..batch_count {
            let seg = unsafe { batch[i].assume_init_ref() };
            let ends = match addresses_v6 {
                Some((local, remote)) => {
                    (IpAddr::V6(local), seg.local_port, IpAddr::V6(remote), seg.remote_port)
                }
                None => {
                    (IpAddr::V4(seg.local_ip), seg.local_port, IpAddr::V4(seg.remote_ip), seg.remote_port)
                }
            };
            let part = &data[seg.data_start..seg.data_end];
            let ok = send_burst(stack, ends, seg.seq, seg.ack_num, seg.window, part, mss);
            if !ok {
                failed_segment = Some(i);
                break;
            }
        }

        if let Some(failed_idx) = failed_segment {
            let seg = unsafe { batch[failed_idx].assume_init_ref() };
            let mut conns = stack.tcp.lock();
            if let Some(table) = conns.as_mut() {
                if let Some(tcb) = table[id].as_mut() {
                    if tcb.state == TcpState::Established && is_seq_gte(tcb.snd_nxt, seg.seq) {
                        let rollback = tcb.snd_nxt.wrapping_sub(seg.seq) as usize;
                        if rollback <= tcb.send_buf.len() {
                            let keep = tcb.send_buf.len() - rollback;
                            tcb.send_buf.truncate(keep);
                        } else {
                            tcb.send_buf.clear();
                        }
                        tcb.snd_nxt = seg.seq;
                        tcb.last_send_tick = crate::arch::hal::timer_current_ticks();
                    }
                }
            }
            send_offset = seg.data_start;
        }

        // All data acknowledged?
        if ack_offset >= data.len() {
            return data.len() as u32;
        }

        // Poll network and TCP timers. Retransmits and delayed ACK flushes must
        // continue while a userspace send() is waiting for peer ACKs.
        crate::net::poll();

        // Check timeout.
        let now = crate::arch::hal::timer_current_ticks();
        if now.wrapping_sub(start) >= timeout_ticks {
            crate::serial_verbose_println!("TCP: send timeout on socket {}", socket_id);
            return if ack_offset > 0 {
                ack_offset as u32
            } else {
                u32::MAX
            };
        }

        // If no segments were sent (window full), sleep briefly.
        if batch_count == 0 || failed_segment.is_some() {
            let wake_at = crate::arch::hal::timer_current_ticks() + 1;
            crate::task::scheduler::sleep_until(wake_at);
            crate::net::poll();
        }
    }
}
