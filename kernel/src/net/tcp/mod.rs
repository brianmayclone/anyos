//! TCP (Transmission Control Protocol) — connection-oriented, reliable transport.
//!
//! Supports both active open (connect) and passive open (listen/accept).
//! Sliding-window send with batched locking. 256-slot connection table with
//! retransmission (exponential backoff), delayed ACKs, out-of-order reassembly,
//! SACK, fast retransmit, dynamic window advertisement, and TIME_WAIT cleanup.
//!
//! ## Module structure
//!
//! - `tcb` — Transmission Control Block, types, constants, parsing
//! - `send` — Segment construction and data sending
//! - `recv` — Receive path with OOO reassembly
//! - `sack` — Selective acknowledgement and recovery from loss
//! - `input` — Incoming segment dispatch and state machine
//! - `connect` — Connection lifecycle (connect/listen/accept/close)
//! - `timer` — Retransmission, delayed ACK flush, TIME_WAIT cleanup
//! - `util` — Sequence helpers, RST, port allocation, cleanup, netstat

pub(crate) mod connect;
pub(crate) mod input;
pub(crate) mod own;
pub(crate) mod recv;
pub(crate) mod sack;
pub(crate) mod send;
pub(crate) mod stream;
pub(crate) mod tcb;
pub(crate) mod timer;
pub(crate) mod util;

use crate::net::namespace::{self, NetworkNamespace};
use alloc::vec::Vec;
use core::sync::atomic::Ordering;
use tcb::{Tcb, MAX_CONNECTIONS};

// ── Re-exports (public API — must match old tcp.rs signatures) ──────

pub use tcb::TcpState;
pub(crate) use send::send_probe_syn;
#[allow(unused_imports)]
pub use util::{cleanup_for_thread, list_connections, TcpConnInfo};
#[cfg(target_arch = "x86_64")]
pub(crate) use {recv::wait_readable, util::{loopback_peer, loopback_user}};

// ── Connection hash index for O(1) lookup ──────────────────────────
// Maps 4-tuple hash → slot index. Avoids O(n) linear scan per packet.
pub(super) const CONN_HASH_SIZE: usize = 256; // Must be power of 2

/// Hash a TCP 4-tuple to a hash table index.
#[inline]
pub(crate) fn conn_hash_4tuple(
    local_port: u16,
    remote_port: u16,
    remote_ip: &crate::net::types::Ipv4Addr,
) -> usize {
    let mut h = local_port as u32;
    h = h.wrapping_mul(2654435761).wrapping_add(remote_port as u32);
    h = h.wrapping_mul(2654435761).wrapping_add(
        ((remote_ip.0[0] as u32) << 24)
            | ((remote_ip.0[1] as u32) << 16)
            | ((remote_ip.0[2] as u32) << 8)
            | (remote_ip.0[3] as u32),
    );
    (h as usize) & (CONN_HASH_SIZE - 1)
}

/// Update the hash index when a connection is created or changes slot.
pub(crate) fn conn_hash_insert(
    stack: &NetworkNamespace,
    local_port: u16,
    remote_port: u16,
    remote_ip: &crate::net::types::Ipv4Addr,
    slot: usize,
) {
    let h = conn_hash_4tuple(local_port, remote_port, remote_ip);
    stack.hints[h].store(slot as u16, Ordering::Relaxed);
}

/// Remove a connection from the hash index.
pub(crate) fn conn_hash_remove(
    stack: &NetworkNamespace,
    local_port: u16,
    remote_port: u16,
    remote_ip: &crate::net::types::Ipv4Addr,
) {
    let h = conn_hash_4tuple(local_port, remote_port, remote_ip);
    stack.hints[h].store(u16::MAX, Ordering::Relaxed);
}

// ── Initialization ──────────────────────────────────────────────────

/// Initialize the TCP connection table. Must be called before `connect()`.
pub fn init() {
    let mut conns = namespace::INITIAL.tcp.lock();
    let mut table = Vec::with_capacity(MAX_CONNECTIONS);
    for _ in 0..MAX_CONNECTIONS {
        table.push(None);
    }
    *conns = Some(table);
    crate::serial_verbose_println!(
        "[OK] TCP initialized ({} slots, OOO buffering, fast retransmit)",
        MAX_CONNECTIONS
    );
}

// ── Statistics ───────────────────────────────────────────────────────

/// Snapshot of TCP protocol statistics.
pub struct TcpStats {
    pub active_opens: u64,
    pub passive_opens: u64,
    pub segments_sent: u64,
    pub segments_recv: u64,
    pub retransmits: u64,
    pub resets_sent: u64,
    pub conn_errors: u64,
    pub curr_established: u32,
}

/// Get a snapshot of TCP protocol statistics.
pub fn get_stats() -> TcpStats {
    let stack = &*namespace::current();
    let conns = stack.tcp.lock();
    let established = match conns.as_ref() {
        Some(table) => table
            .iter()
            .filter(|s| {
                s.as_ref()
                    .map(|t| t.state == TcpState::Established)
                    .unwrap_or(false)
            })
            .count() as u32,
        None => 0,
    };
    TcpStats {
        active_opens: stack.active_opens.load(Ordering::Relaxed),
        passive_opens: stack.passive_opens.load(Ordering::Relaxed),
        segments_sent: stack.segments_sent.load(Ordering::Relaxed),
        segments_recv: stack.segments_recv.load(Ordering::Relaxed),
        retransmits: stack.retransmits.load(Ordering::Relaxed),
        resets_sent: stack.resets_sent.load(Ordering::Relaxed),
        conn_errors: stack.conn_errors.load(Ordering::Relaxed),
        curr_established: established,
    }
}

// ── Public API delegations ──────────────────────────────────────────
// These maintain the same function signatures as the old tcp.rs so that
// all callers (syscall handlers, net::poll, etc.) work unchanged.

/// Active open: connect to a remote host (IPv4).
pub fn connect(
    remote_ip: crate::net::types::Ipv4Addr,
    remote_port: u16,
    timeout_ticks: u32,
) -> u32 {
    connect::connect(remote_ip, remote_port, timeout_ticks)
}

pub use connect::ConnectStatus;
pub use tcb::ConnectFailure;

/// Start an IPv4 active open without blocking.
pub fn connect_start(remote_ip: crate::net::types::Ipv4Addr, remote_port: u16) -> u32 {
    connect::connect_start(remote_ip, remote_port)
}

/// Start an IPv6 active open without blocking.
pub fn connect_start_v6(remote_ip: crate::net::types::Ipv6Addr, remote_port: u16) -> u32 {
    connect::connect_start_v6(remote_ip, remote_port)
}

/// Poll an active-open socket created by `connect_start`.
pub fn connect_status(socket_id: u32) -> ConnectStatus {
    connect::connect_status(socket_id)
}

/// Like `connect_status`: open, still trying, or why it failed.
pub fn connect_result(socket_id: u32) -> Result<bool, ConnectFailure> {
    connect::connect_result(socket_id, None)
}

/// Return the endpoint chosen for this active or accepted connection.
/// A stale description must not read an unrelated, reused table slot.
pub(crate) fn local_endpoint(
    socket_id: u32,
    peer: crate::net::types::IpAddr,
    port: u16,
) -> Option<(crate::net::types::IpAddr, u16)> {
    let stack = &*namespace::current();
    use crate::net::types::IpAddr;
    let table = stack.tcp.lock();
    let tcb = table.as_ref()?.get(socket_id as usize)?.as_ref()?;
    if port != tcb.remote_port {
        return None;
    }
    let ip = match peer {
        IpAddr::V4(addr) if !tcb.is_ipv6 && addr == tcb.remote_ip => IpAddr::V4(tcb.local_ip),
        IpAddr::V6(addr) if tcb.is_ipv6 && addr == tcb.remote_ip6 => IpAddr::V6(tcb.local_ip6),
        _ => return None,
    };
    Some((ip, tcb.local_port))
}

/// Active open: connect to a remote host (IPv6).
pub fn connect_v6(
    remote_ip: crate::net::types::Ipv6Addr,
    remote_port: u16,
    timeout_ticks: u32,
) -> u32 {
    connect::connect_v6(remote_ip, remote_port, timeout_ticks)
}

/// Passive open: listen on a local port.
pub fn listen(port: u16, backlog: u16) -> u32 {
    connect::listen(port, backlog)
}

/// Accept a connection from a listening socket.
pub fn accept(listener_id: u32, timeout_ticks: u32) -> (u32, crate::net::types::Ipv4Addr, u16) {
    connect::accept(listener_id, timeout_ticks)
}

/// Accept an IPv6 connection from a listening socket.
pub fn accept_v6(listener_id: u32, timeout_ticks: u32) -> (u32, crate::net::types::Ipv6Addr, u16) {
    connect::accept_v6(listener_id, timeout_ticks)
}

/// Send data on an established connection.
pub fn send(socket_id: u32, data: &[u8], timeout_ticks: u32) -> u32 {
    send::send(socket_id, data, timeout_ticks)
}

/// Receive data from an established connection.
pub fn recv(socket_id: u32, buf: &mut [u8], timeout_ticks: u32) -> u32 {
    recv::recv(socket_id, buf, timeout_ticks)
}

/// Check bytes available to read.
pub fn recv_available(socket_id: u32) -> u32 {
    recv::recv_available(socket_id)
}

/// Close a TCP connection.
pub fn close(socket_id: u32) -> u32 {
    connect::close(socket_id)
}

/// Close a listening socket.
pub fn close_listener(socket_id: u32) -> u32 {
    connect::close_listener(socket_id)
}

/// Get connection state.
pub fn status(socket_id: u32) -> u32 {
    connect::status(socket_id)
}

/// Half-close (SHUT_WR).
pub fn shutdown_write(socket_id: u32) -> u32 {
    connect::shutdown_write(socket_id)
}

/// Handle an incoming TCP segment (IPv4).
pub fn handle_tcp(stack: &NetworkNamespace, pkt: &crate::net::ipv4::Ipv4Packet<'_>) {
    input::handle_tcp(stack, pkt)
}

/// Handle an incoming TCP segment (IPv6).
pub fn handle_tcp_v6(stack: &NetworkNamespace, pkt: &crate::net::ipv6::Ipv6Packet<'_>) {
    input::handle_tcp_v6(stack, pkt)
}

/// Check retransmissions, flush delayed ACKs, TIME_WAIT cleanup.
pub fn check_retransmissions() {
    namespace::for_each(maintain);
}

pub(super) fn maintain(stack: &NetworkNamespace) {
    timer::check_retransmissions(stack);
    timer::check_fin_retransmissions(stack);
}
