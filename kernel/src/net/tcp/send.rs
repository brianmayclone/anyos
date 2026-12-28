//! TCP segment construction and data sending.
//!
//! Provides low-level segment building (`send_segment`, `send_syn_segment`)
//! with dynamic receive window advertisement, and the high-level `send()`,
//! which hands its data to the buffered stream.

use crate::net::namespace::{self, NetworkNamespace};
use super::tcb::*;
use super::stream;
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

/// Send data on an established connection. Returns the number of bytes that
/// were accepted, or u32::MAX if the connection cannot take any.
///
/// Accepted bytes are kept and repeated until the other side has them, also
/// after `close`. The caller must not send them again. A slow receiver is no
/// error: this waits until everything is accepted, and only gives up if there
/// is no room for `patience_ticks`.
pub fn send(socket_id: u32, data: &[u8], patience_ticks: u32) -> u32 {
    if data.is_empty() {
        return 0;
    }
    let Some(key) = stream::adopt(socket_id) else { return u32::MAX };
    let mut accepted = 0;
    let mut progress = crate::arch::hal::timer_current_ticks();
    loop {
        match stream::write(socket_id, key, &data[accepted..], 0) {
            Ok(n) => {
                accepted += n;
                progress = crate::arch::hal::timer_current_ticks();
                if accepted == data.len() {
                    break;
                }
            }
            Err(stream::SendError::WouldBlock) => {
                let now = crate::arch::hal::timer_current_ticks();
                if now.wrapping_sub(progress) >= patience_ticks {
                    crate::serial_verbose_println!("TCP: no room to send on socket {}", socket_id);
                    break;
                }
            }
            Err(_) => break,
        }
        if crate::task::scheduler::user_retirement_requested() {
            break;
        }
        crate::net::poll();
        crate::net::wait_for_poll_progress();
    }
    if accepted > 0 { accepted as u32 } else { u32::MAX }
}
