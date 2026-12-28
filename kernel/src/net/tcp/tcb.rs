//! Transmission Control Block (TCB) and related types.
//!
//! Contains the per-connection state, TCP segment representation,
//! out-of-order buffer entry, and protocol constants.

use crate::net::types::{Ipv4Addr, Ipv6Addr};
use alloc::collections::VecDeque;
use alloc::vec::Vec;

// ── TCP header flags ─────────────────────────────────────────────────
pub(crate) const FIN: u8 = 0x01;
pub(crate) const SYN: u8 = 0x02;
pub(crate) const RST: u8 = 0x04;
pub(crate) const PSH: u8 = 0x08;
pub(crate) const ACK: u8 = 0x10;

// ── Protocol constants ──────────────────────────────────────────────
pub(crate) const TCP_HEADER_LEN: usize = 20;
pub(crate) const MAX_CONNECTIONS: usize = 256;
/// Maximum receive buffer size per connection.
///
/// 2 MiB covers about 370 Mbit/s at 45 ms RTT and keeps the advertised
/// receive window large without overwhelming our current RX rings/polling.
pub(crate) const RECV_BUF_SIZE: usize = 2 * 1024 * 1024;
/// Initial receive buffer allocation per connection.
///
/// The logical receive window is RECV_BUF_SIZE, but allocating that much for
/// every listener, half-open, or idle socket would waste memory. VecDeque grows
/// on demand as real data arrives.
pub(crate) const RECV_BUF_INITIAL_CAP: usize = 64 * 1024;
/// Maximum segment size (standard Ethernet MTU minus IP+TCP headers).
pub(crate) const MSS: usize = 1460;
pub(crate) const MSS_V6: usize = MSS - 20;
/// What a peer accepts that names no size (RFC 9293, 3.7.1).
const DEFAULT_MSS: u16 = 536;
const DEFAULT_MSS_V6: u16 = 1220;
/// Nobody may force us into tiny segments.
const MIN_MSS: u16 = 88;
/// Leave room for IPv4 and TCP headers within the 16-bit IP length.
pub(crate) const LOOPBACK_PAYLOAD: usize = 60 * 1024;
/// Base retransmission timeout in ticks (300 ms at 1000 Hz).
pub(crate) const RETRANSMIT_TICKS: u32 = 300;
/// Why an attempt to connect ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectFailure {
    /// The other side does not accept connections on this port.
    Refused,
    NetUnreachable,
    HostUnreachable,
    /// A router or a firewall reported that it forbids the connection.
    Prohibited,
    /// Nobody answered.
    TimedOut,
}

/// Maximum retransmission attempts before giving up.
pub(crate) const MAX_RETRANSMITS: u32 = 5;
/// TIME_WAIT duration in ticks (2 seconds at 100 Hz).
pub(crate) const TIME_WAIT_TICKS: u32 = 200;
/// Maximum pending connections per listener.
pub(crate) const MAX_BACKLOG: usize = 128;
/// Maximum bytes in flight (sliding window send limit, 2 MiB).
pub(crate) const MAX_IN_FLIGHT: usize = 2 * 1024 * 1024;
/// Our TCP Window Scale shift count (RFC 7323).
///
/// Effective receive window is about RECV_BUF_SIZE: 2 MiB is advertised as
/// 65535 with shift 5, yielding 2,097,120 bytes.
pub(crate) const OUR_WINDOW_SHIFT: u8 = 5;
/// Maximum segments to batch per lock acquisition in send().
pub(crate) const SEND_BATCH_SIZE: usize = 64;
/// Delayed ACK: flush after this many accepted data segments.
pub(crate) const DELAYED_ACK_SEGMENTS: u32 = 2;
/// Delayed ACK: flush after this many ticks (20 ms at 100 Hz).
pub(crate) const DELAYED_ACK_TICKS: u32 = 2;

/// Ticks from `since` to `now`. A time stamp can be slightly ahead of `now`:
/// another processor took it while this one waited for the table, or the
/// clocks of the two differ a little. That is no age, not one of 49 days.
pub(crate) fn age(now: u32, since: u32) -> u32 {
    const AHEAD: u32 = 60_000;
    match now.wrapping_sub(since) {
        ticks if ticks > u32::MAX - AHEAD => 0,
        ticks => ticks,
    }
}
/// Maximum out-of-order segments buffered per connection.
///
/// WAN downloads can deliver sizeable bursts after a single missing segment.
/// Keeping only 32 MSS-sized segments makes us drop already-received data and
/// forces avoidable retransmission rounds.
pub(crate) const MAX_OOO_SEGMENTS: usize = 1024;
/// Maximum send buffer size (matches MAX_IN_FLIGHT).
pub(crate) const MAX_SEND_BUF: usize = MAX_IN_FLIGHT;

// ── TCP connection state machine (RFC 793) ──────────────────────────

/// TCP connection state machine states per RFC 793.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TcpState {
    Closed,      // 0
    SynSent,     // 1
    Established, // 2
    FinWait1,    // 3
    FinWait2,    // 4
    TimeWait,    // 5
    CloseWait,   // 6
    LastAck,     // 7
    Listen,      // 8
    SynReceived, // 9
}

// ── Out-of-order segment ────────────────────────────────────────────

/// A buffered out-of-order TCP segment awaiting reassembly.
pub(crate) struct OooSegment {
    pub seq: u32,
    pub data: Vec<u8>,
}

// ── Parsed TCP segment ──────────────────────────────────────────────

/// A parsed incoming TCP segment with header fields and payload.
pub(crate) struct TcpSegment {
    pub src_port: u16,
    pub dst_port: u16,
    pub seq: u32,
    pub ack: u32,
    pub flags: u8,
    pub window: u16,
    pub payload: Vec<u8>,
    pub src_ip: Ipv4Addr,
    pub dst_ip: Ipv4Addr,
    /// TCP Window Scale option (Kind=3), present only in SYN segments.
    pub wscale: Option<u8>,
    /// MSS option (Kind=2), present only in SYN segments.
    pub peer_mss: Option<u16>,
    /// SACK permitted option (Kind=4), present only in SYN segments.
    pub sack_permitted: bool,
    /// SACK option (Kind=5): what the other side holds behind a gap.
    pub sack: super::sack::Blocks,
}

// ── Deferred send info ──────────────────────────────────────────────

/// Segment metadata collected while holding the lock, sent after releasing it.
pub(crate) struct DeferredSend {
    pub local_ip: Ipv4Addr,
    pub local_port: u16,
    pub remote_ip: Ipv4Addr,
    pub remote_port: u16,
    pub seq: u32,
    pub ack_num: u32,
    pub flags: u8,
    pub window: u16,
}

/// Metadata for a data segment prepared under lock (used by send batching).
pub(crate) struct BatchSegment {
    pub local_ip: Ipv4Addr,
    pub local_port: u16,
    pub remote_ip: Ipv4Addr,
    pub remote_port: u16,
    pub seq: u32,
    pub ack_num: u32,
    pub window: u16,
    pub data_start: usize,
    pub data_end: usize,
}

// ── Transmission Control Block ──────────────────────────────────────

/// Per-connection TCP state (Transmission Control Block).
pub(crate) struct Tcb {
    pub state: TcpState,
    pub local_ip: Ipv4Addr,
    pub local_port: u16,
    pub remote_ip: Ipv4Addr,
    pub remote_port: u16,

    // ── IPv6 dual-stack support ──
    /// True if this is an IPv6 connection.
    pub is_ipv6: bool,
    /// IPv6 local address (only valid when is_ipv6 == true).
    pub local_ip6: Ipv6Addr,
    /// IPv6 remote address (only valid when is_ipv6 == true).
    pub remote_ip6: Ipv6Addr,

    // ── Send sequence variables ──
    pub snd_iss: u32, // initial send sequence number
    pub snd_una: u32, // oldest unacknowledged
    pub snd_nxt: u32, // next to send
    pub snd_wnd: u32, // send window (scaled by snd_wnd_shift)
    /// Largest segment for the other side and the path to it.
    pub snd_mss: u16,

    // ── Receive sequence variables ──
    pub rcv_irs: u32, // initial receive sequence number
    pub rcv_nxt: u32, // next expected

    // ── TCP Window Scaling (RFC 7323) ──
    pub snd_wnd_shift: u8, // peer's scale factor
    pub rcv_wnd_shift: u8, // our scale factor

    // ── Receive buffer ──
    pub recv_buf: VecDeque<u8>,

    // ── Out-of-order reassembly buffer ──
    pub ooo_buf: Vec<OooSegment>,

    /// Transmitted but unacknowledged bytes, then any queued unsent tail.
    pub stream: super::stream::Stream,
    pub send_buf: VecDeque<u8>,

    // ── Retransmission state ──
    pub retransmit_count: u32,
    pub last_send_tick: u32,

    // ── Fast retransmit ──
    pub dup_ack_count: u32,
    pub sack: super::sack::Sack,

    // ── State flags ──
    pub fin_received: bool,
    pub reset_received: bool,
    /// Why an attempt to connect ended, once the connection is closed.
    pub connect_failure: ConnectFailure,

    // ── Delayed ACK support ──
    pub pending_ack: bool,
    pub ack_seg_count: u32,
    pub last_ack_tick: u32,

    // ── TIME_WAIT timer ──
    pub time_wait_start: u32,
    /// Full close released the last handle after our FIN was acknowledged.
    /// A shutdown(SHUT_WR) alone must keep the receive half available.
    pub detached_at: Option<u32>,

    // ── Server socket support ──
    pub parent_listener: Option<u16>,
    pub accepted: bool,
    /// Completed handshakes by family. An edge-triggered poller may
    /// accept one connection and miss the interval before the next SYN.
    pub accept_epoch: [u32; 2],

    // ── Ownership tracking ──
    pub owner_tid: u32,
    /// The program that listens here.
    pub launch: crate::task::launch::Launch,
    /// The only program that this connection may reach, see `own`.
    pub own: Option<crate::task::launch::Launch>,
    /// Optional bind address for listeners. Native wildcard sockets accept both families.
    pub listen_addr: Option<crate::net::types::IpAddr>,
    /// Whether a listener takes IPv4 and IPv6 connections.
    pub listen_families: [bool; 2],
    /// The listener takes only connections of this user on this computer.
    pub only_user: Option<u16>,
    /// Who opened this connection. None if that was another computer.
    pub opener: Option<u16>,

    // ── Blocking I/O ──
    pub waiting_tid: u32,
}

impl Tcb {
    /// Create a new TCB with initial sequence number derived from PIT ticks.
    pub fn new(local_ip: Ipv4Addr, local_port: u16, remote_ip: Ipv4Addr, remote_port: u16) -> Self {
        let iss = crate::arch::hal::timer_current_ticks().wrapping_mul(2654435761);
        Tcb {
            state: TcpState::Closed,
            local_ip,
            local_port,
            remote_ip,
            remote_port,
            is_ipv6: false,
            local_ip6: Ipv6Addr::UNSPECIFIED,
            remote_ip6: Ipv6Addr::UNSPECIFIED,
            snd_iss: iss,
            snd_una: iss,
            snd_nxt: iss,
            snd_wnd: 0,
            snd_mss: MSS as u16,
            rcv_irs: 0,
            rcv_nxt: 0,
            snd_wnd_shift: 0,
            rcv_wnd_shift: 0,
            recv_buf: VecDeque::with_capacity(RECV_BUF_INITIAL_CAP),
            ooo_buf: Vec::new(),
            stream: Default::default(),
            send_buf: VecDeque::new(),
            retransmit_count: 0,
            last_send_tick: 0,
            dup_ack_count: 0,
            sack: Default::default(),
            fin_received: false,
            reset_received: false,
            connect_failure: ConnectFailure::Refused,
            pending_ack: false,
            ack_seg_count: 0,
            last_ack_tick: 0,
            time_wait_start: 0,
            detached_at: None,
            parent_listener: None,
            accepted: false,
            accept_epoch: [0; 2],
            owner_tid: 0,
            launch: crate::task::launch::Launch::NONE,
            own: None,
            listen_addr: None,
            listen_families: [true; 2],
            only_user: None,
            opener: None,
            waiting_tid: 0,
        }
    }

    /// Create a new IPv6 TCB.
    pub fn new_v6(
        local_ip6: Ipv6Addr,
        local_port: u16,
        remote_ip6: Ipv6Addr,
        remote_port: u16,
    ) -> Self {
        let mut tcb = Self::new(Ipv4Addr::ZERO, local_port, Ipv4Addr::ZERO, remote_port);
        tcb.is_ipv6 = true;
        tcb.local_ip6 = local_ip6;
        tcb.remote_ip6 = remote_ip6;
        tcb
    }

    /// The connection may reach only this program, see `own`. When its listener
    /// ends before the first segment arrives, that looks like any refusal.
    pub(crate) fn allow_only(&mut self, own: Option<crate::task::launch::Launch>) {
        if own.is_some() {
            self.connect_failure = ConnectFailure::NetUnreachable;
        }
        self.own = own;
    }

    /// The local and the remote address.
    pub(super) fn ends(&self) -> (crate::net::types::IpAddr, crate::net::types::IpAddr) {
        use crate::net::types::IpAddr::{V4, V6};
        if self.is_ipv6 { (V6(self.local_ip6), V6(self.remote_ip6)) } else { (V4(self.local_ip), V4(self.remote_ip)) }
    }

    /// Whether this listener takes a connection to a local address.
    pub(super) fn listens_on(&self, address: crate::net::types::IpAddr, port: u16) -> bool {
        self.state == TcpState::Listen
            && self.local_port == port
            && self.listen_families[matches!(address, crate::net::types::IpAddr::V6(_)) as usize]
            && self.listen_addr.is_none_or(|ip| ip == address)
            && (self.only_user.is_none() || address.is_loopback())
    }

    /// The own address for lists of connections. A listener has the one at
    /// which it can be reached.
    pub(crate) fn shown_address(&self) -> Ipv4Addr {
        use crate::net::types::IpAddr;
        match self.listen_addr {
            _ if self.state != TcpState::Listen => self.local_ip,
            _ if self.only_user.is_some() => Ipv4Addr([127, 0, 0, 1]),
            Some(IpAddr::V4(address)) => address,
            Some(IpAddr::V6(address)) if address.is_loopback() => Ipv4Addr([127, 0, 0, 1]),
            Some(IpAddr::V6(_)) => self.local_ip,
            None => Ipv4Addr::ZERO,
        }
    }

    /// The same for IPv6, the own address first. None for IPv4.
    pub(crate) fn shown_ipv6(&self) -> Option<(Ipv6Addr, Ipv6Addr)> {
        match self.listen_addr {
            Some(crate::net::types::IpAddr::V6(address)) if self.state == TcpState::Listen => Some((address, Ipv6Addr::UNSPECIFIED)),
            _ => self.is_ipv6.then_some((self.local_ip6, self.remote_ip6)),
        }
    }

    /// Keep readiness and accept in sync. A peer may send data and a FIN
    /// before the server accepts. Its bytes and EOF are still readable.
    pub(super) fn pending_accept(&self, listener: usize, ipv6: bool) -> bool {
        self.is_ipv6 == ipv6
            && self.parent_listener == Some(listener as u16)
            && !self.accepted
            && matches!(self.state, TcpState::Established | TcpState::CloseWait)
    }

    /// The SYN of the other side names the largest segment it accepts.
    pub(super) fn learn_mss(&mut self, named: Option<u16>) {
        let default = if self.is_ipv6 { DEFAULT_MSS_V6 } else { DEFAULT_MSS };
        self.snd_mss = named.filter(|size| *size != 0).unwrap_or(default).max(MIN_MSS);
    }

    /// Compute the receive window value to advertise (scaled down by rcv_wnd_shift).
    pub fn advertised_window(&self) -> u16 {
        let available = RECV_BUF_SIZE.saturating_sub(self.recv_buf.len());
        let scaled = available >> self.rcv_wnd_shift;
        scaled.min(65535) as u16
    }

    /// Drop heavyweight per-connection buffers once the socket no longer needs
    /// payload storage. TIME_WAIT only needs tuple/sequence metadata.
    pub fn release_buffers(&mut self) {
        self.recv_buf = VecDeque::new();
        self.ooo_buf = Vec::new();
        self.send_buf = VecDeque::new();
        self.sack = Default::default();
    }

    /// Retain the tuple and sequence numbers to acknowledge a later peer
    /// FIN, even if the closing thread exits before the peer is done.
    pub(super) fn detach_after_fin_ack(&mut self, now: u32) {
        self.owner_tid = 0;
        self.detached_at.get_or_insert(now);
        self.release_buffers();
    }

    pub(super) fn close_expired(&self, now: u32, hz: u64) -> bool {
        match self.state {
            TcpState::FinWait2 => self.detached_at.is_some_and(|start| {
                u64::from(age(now, start)) >= 60 * hz.max(1)
            }),
            TcpState::TimeWait => {
                (self.stream.key == 0 || self.detached_at.is_some())
                    && age(now, self.time_wait_start) >= TIME_WAIT_TICKS
            }
            _ => false,
        }
    }
}

// ── Parsing ─────────────────────────────────────────────────────────

/// Parse a TCP segment from an IPv4 packet payload.
pub(crate) fn parse_tcp(pkt: &crate::net::ipv4::Ipv4Packet<'_>) -> Option<TcpSegment> {
    let data = pkt.payload;
    if data.len() < TCP_HEADER_LEN {
        return None;
    }

    let src_port = ((data[0] as u16) << 8) | data[1] as u16;
    let dst_port = ((data[2] as u16) << 8) | data[3] as u16;
    let seq = ((data[4] as u32) << 24)
        | ((data[5] as u32) << 16)
        | ((data[6] as u32) << 8)
        | data[7] as u32;
    let ack = ((data[8] as u32) << 24)
        | ((data[9] as u32) << 16)
        | ((data[10] as u32) << 8)
        | data[11] as u32;
    let data_offset = ((data[12] >> 4) as usize) * 4;
    let flags = data[13] & 0x3F;
    let window = ((data[14] as u16) << 8) | data[15] as u16;

    if data_offset < TCP_HEADER_LEN || data_offset > data.len() {
        return None;
    }
    if !tcp_checksum_valid_v4(pkt.src.as_bytes(), pkt.dst.as_bytes(), data) {
        return None;
    }

    // Parse TCP options (between fixed header and payload).
    let mut wscale = None;
    let mut peer_mss = None;
    let mut sack_permitted = false;
    let mut sack = super::sack::Blocks::default();
    if data_offset > TCP_HEADER_LEN {
        let opts = &data[TCP_HEADER_LEN..data_offset];
        let mut i = 0;
        while i < opts.len() {
            match opts[i] {
                0 => break, // End of Options
                1 => {
                    i += 1;
                } // NOP
                2 => {
                    // MSS (Kind=2, Len=4)
                    if i + 4 <= opts.len() && opts[i + 1] == 4 {
                        peer_mss = Some(((opts[i + 2] as u16) << 8) | opts[i + 3] as u16);
                    }
                    let skip = if i + 1 < opts.len() && opts[i + 1] >= 2 {
                        opts[i + 1] as usize
                    } else {
                        break;
                    };
                    i += skip;
                }
                3 => {
                    // Window Scale (Kind=3, Len=3)
                    if i + 3 <= opts.len() && opts[i + 1] == 3 {
                        wscale = Some(opts[i + 2].min(14)); // RFC 7323: max shift is 14
                    }
                    let skip = if i + 1 < opts.len() && opts[i + 1] >= 2 {
                        opts[i + 1] as usize
                    } else {
                        break;
                    };
                    i += skip;
                }
                // Everything else has a length field.
                kind => {
                    if i + 1 < opts.len() && opts[i + 1] >= 2 {
                        let option = &opts[i..opts.len().min(i + opts[i + 1] as usize)];
                        match kind {
                            4 => sack_permitted = true,
                            5 => sack = super::sack::Blocks::parse(option),
                            _ => {}
                        }
                        i += opts[i + 1] as usize;
                    } else {
                        break;
                    }
                }
            }
        }
    }

    let payload = if data_offset < data.len() {
        Vec::from(&data[data_offset..])
    } else {
        Vec::new()
    };

    Some(TcpSegment {
        src_port,
        dst_port,
        seq,
        ack,
        flags,
        window,
        payload,
        src_ip: pkt.src,
        dst_ip: pkt.dst,
        wscale,
        peer_mss,
        sack_permitted,
        sack,
    })
}

/// Parse a TCP segment from an IPv6 packet payload.
pub(crate) fn parse_tcp_v6(pkt: &crate::net::ipv6::Ipv6Packet<'_>) -> Option<TcpSegment> {
    let data = pkt.payload;
    if data.len() < TCP_HEADER_LEN {
        return None;
    }

    let src_port = ((data[0] as u16) << 8) | data[1] as u16;
    let dst_port = ((data[2] as u16) << 8) | data[3] as u16;
    let seq = ((data[4] as u32) << 24)
        | ((data[5] as u32) << 16)
        | ((data[6] as u32) << 8)
        | data[7] as u32;
    let ack = ((data[8] as u32) << 24)
        | ((data[9] as u32) << 16)
        | ((data[10] as u32) << 8)
        | data[11] as u32;
    let data_offset = ((data[12] >> 4) as usize) * 4;
    let flags = data[13] & 0x3F;
    let window = ((data[14] as u16) << 8) | data[15] as u16;

    if data_offset < TCP_HEADER_LEN || data_offset > data.len() {
        return None;
    }
    if !tcp_checksum_valid_v6(pkt.src.as_bytes(), pkt.dst.as_bytes(), data) {
        return None;
    }

    // Parse TCP options
    let mut wscale = None;
    let mut peer_mss = None;
    let mut sack_permitted = false;
    let mut sack = super::sack::Blocks::default();
    if data_offset > TCP_HEADER_LEN {
        let opts = &data[TCP_HEADER_LEN..data_offset];
        let mut i = 0;
        while i < opts.len() {
            match opts[i] {
                0 => break,
                1 => {
                    i += 1;
                }
                2 => {
                    if i + 4 <= opts.len() && opts[i + 1] == 4 {
                        peer_mss = Some(((opts[i + 2] as u16) << 8) | opts[i + 3] as u16);
                    }
                    let skip = if i + 1 < opts.len() && opts[i + 1] >= 2 {
                        opts[i + 1] as usize
                    } else {
                        break;
                    };
                    i += skip;
                }
                3 => {
                    if i + 3 <= opts.len() && opts[i + 1] == 3 {
                        wscale = Some(opts[i + 2].min(14));
                    }
                    let skip = if i + 1 < opts.len() && opts[i + 1] >= 2 {
                        opts[i + 1] as usize
                    } else {
                        break;
                    };
                    i += skip;
                }
                // Everything else has a length field.
                kind => {
                    if i + 1 < opts.len() && opts[i + 1] >= 2 {
                        let option = &opts[i..opts.len().min(i + opts[i + 1] as usize)];
                        match kind {
                            4 => sack_permitted = true,
                            5 => sack = super::sack::Blocks::parse(option),
                            _ => {}
                        }
                        i += opts[i + 1] as usize;
                    } else {
                        break;
                    }
                }
            }
        }
    }

    let payload = if data_offset < data.len() {
        Vec::from(&data[data_offset..])
    } else {
        Vec::new()
    };

    // Use IPv4 zero addresses as placeholders — IPv6 addresses are matched separately
    Some(TcpSegment {
        src_port,
        dst_port,
        seq,
        ack,
        flags,
        window,
        payload,
        src_ip: Ipv4Addr::ZERO,
        dst_ip: Ipv4Addr::ZERO,
        wscale,
        peer_mss,
        sack_permitted,
        sack,
    })
}

fn tcp_checksum_valid_v4(src: &[u8; 4], dst: &[u8; 4], data: &[u8]) -> bool {
    let sum = crate::net::checksum::pseudo_header_checksum(
        src,
        dst,
        crate::net::ipv4::PROTO_TCP,
        data.len() as u16,
    );
    tcp_checksum_valid(sum, data)
}

fn tcp_checksum_valid_v6(src: &[u8; 16], dst: &[u8; 16], data: &[u8]) -> bool {
    let sum = crate::net::checksum::pseudo_header_checksum_v6(
        src,
        dst,
        crate::net::ipv6::PROTO_TCP,
        data.len() as u32,
    );
    tcp_checksum_valid(sum, data)
}

fn tcp_checksum_valid(sum: u32, data: &[u8]) -> bool {
    tcp_checksum(sum, data) == 0
}

/// Checksum of a segment, starting with the sum over the addresses.
pub(crate) fn tcp_checksum(pseudo: u32, data: &[u8]) -> u16 {
    use crate::net::checksum::{fold, sum};
    !fold(fold(pseudo) as u32 + sum(data) as u32)
}
