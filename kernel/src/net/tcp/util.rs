//! TCP utility functions.
//!
//! Sequence number comparison helpers (wrapping-safe per RFC 793),
//! RST generation, ephemeral port allocation, connection cleanup,
//! and connection listing for `netstat`.

use crate::net::namespace::{self, NetworkNamespace};
use super::send::send_segment;
use super::tcb::*;
use super::{conn_hash_insert, conn_hash_remove};
use crate::net::types::{Ipv4Addr, Ipv6Addr};
use alloc::vec::Vec;

// ── Sequence number comparison (wrapping-safe) ──────────────────────

/// Returns true if `a` is strictly after `b` in sequence space.
pub(crate) fn is_seq_gt(a: u32, b: u32) -> bool {
    (a.wrapping_sub(b) as i32) > 0
}

/// Returns true if `a` is at or after `b` in sequence space.
pub(crate) fn is_seq_gte(a: u32, b: u32) -> bool {
    a == b || is_seq_gt(a, b)
}

/// Returns true if `a` is at or before `b` in sequence space.
pub(crate) fn is_seq_lte(a: u32, b: u32) -> bool {
    a == b || !is_seq_gt(a, b)
}

// ── Ephemeral port allocation ───────────────────────────────────────

/// Allocate the next ephemeral port (49152–65535 range, wrapping).
///
/// The first one is random (RFC 6056). After a crash or a loss of power the
/// other side still has the old connections, and a new one from the same port
/// would get no answer until it gives up.
pub(crate) fn alloc_ephemeral_port(stack: &NetworkNamespace) -> u16 {
    let mut first = [0; 2];
    if *stack.next_port.lock() == 0 {
        crate::random::fill_random(&mut first);
    }
    let mut port = stack.next_port.lock();
    let p = if *port == 0 { 49152 | u16::from_le_bytes(first) } else { *port };
    *port = if p >= 65535 { 49152 } else { p + 1 };
    p
}

/// A Linux socket's last descriptor (including fork/dup) owns its lifetime.
/// Its accepting or connecting pthread can exit while another still uses it.
pub(crate) fn own_by_descriptor(id: u32) {
    let process = crate::task::scheduler::process_leader_tid();
    let user = crate::task::scheduler::current_thread_uid();
    let stack = &*namespace::current();
    let mut connections = stack.tcp.lock();
    if let Some(Some(tcb)) = connections
        .as_mut()
        .and_then(|table| table.get_mut(id as usize))
    {
        tcb.owner_tid = 0;
        if tcb.stream.process == 0 {
            tcb.stream.user = user;
        }
        tcb.stream.process = process;
    }
}

/// The process at the other end of a connection of the calling thread, if
/// that is a Linux program on this computer.
pub(crate) fn loopback_peer(id: u32) -> Option<u32> {
    loopback_program(id).map(|(process, _)| process)
}

/// The user who connected. The process can be gone or be another user by now.
pub(crate) fn loopback_user(id: u32) -> Option<u16> {
    loopback_program(id).map(|(_, user)| user)
}

fn loopback_program(id: u32) -> Option<(u32, u16)> {
    let caller = crate::task::scheduler::current_tid();
    let stack = &*namespace::current();
    let connections = stack.tcp.lock();
    let table = connections.as_ref()?;
    let own = table.get(id as usize)?.as_ref()?;
    if own.owner_tid != caller || own.is_ipv6 || own.state != TcpState::Established {
        return None;
    }
    table.iter().flatten().find(|other| {
        !other.is_ipv6 && other.state == TcpState::Established
            && (other.local_ip, other.local_port) == (own.remote_ip, own.remote_port)
            && (other.remote_ip, other.remote_port) == (own.local_ip, own.local_port)
    }).map(|other| (other.stream.process, other.stream.user)).filter(|&(process, _)| process != 0)
}

/// Insert an IPv4 connection into the fast 4-tuple hash.
pub(crate) fn insert_slot_hash(stack: &NetworkNamespace, table: &[Option<Tcb>], idx: usize) {
    if let Some(tcb) = table.get(idx).and_then(|slot| slot.as_ref()) {
        if !tcb.is_ipv6 && tcb.state != TcpState::Listen {
            conn_hash_insert(stack, tcb.local_port, tcb.remote_port, &tcb.remote_ip, idx);
        }
    }
}

/// Remove an IPv4 connection from the fast 4-tuple hash.
pub(crate) fn remove_slot_hash(stack: &NetworkNamespace, table: &[Option<Tcb>], idx: usize) {
    if let Some(tcb) = table.get(idx).and_then(|slot| slot.as_ref()) {
        if !tcb.is_ipv6 && tcb.state != TcpState::Listen {
            conn_hash_remove(stack, tcb.local_port, tcb.remote_port, &tcb.remote_ip);
        }
    }
}

// ── RST generation ──────────────────────────────────────────────────

/// Send a RST for an unexpected segment (no matching connection).
pub(crate) fn send_rst(stack: &NetworkNamespace, seg: &TcpSegment) {
    if seg.flags & RST != 0 {
        return; // Never RST a RST
    }
    // A loopback client expects the same peer address for a refusal as
    // for a SYN-ACK. The interface address would miss its connection.
    let local_ip = crate::net::ipv4::answer_from(stack, seg.src_ip, seg.dst_ip);
    if seg.flags & ACK != 0 {
        send_segment(stack,
            local_ip,
            seg.dst_port,
            seg.src_ip,
            seg.src_port,
            seg.ack,
            0,
            RST,
            0,
            &[],
        );
    } else {
        let ack_val = seg
            .seq
            .wrapping_add(seg.payload.len() as u32)
            .wrapping_add(if seg.flags & SYN != 0 { 1 } else { 0 })
            .wrapping_add(if seg.flags & FIN != 0 { 1 } else { 0 });
        send_segment(stack,
            local_ip,
            seg.dst_port,
            seg.src_ip,
            seg.src_port,
            0,
            ack_val,
            RST | ACK,
            0,
            &[],
        );
    }
}

// ── Thread cleanup ──────────────────────────────────────────────────

/// Clean up all TCP connections owned by a specific thread.
/// Called from sys_exit() when a process terminates.
/// Sends RST for established connections and frees listener slots + pending connections.
pub fn cleanup_for_thread(tid: u32) {
    namespace::for_each(|stack| cleanup_in(stack, tid));
}

fn cleanup_in(stack: &NetworkNamespace, tid: u32) {
    let mut rst_list: [(Ipv4Addr, u16, Ipv4Addr, u16, u32, u32); 16] =
        [(Ipv4Addr([0; 4]), 0, Ipv4Addr([0; 4]), 0, 0, 0); 16];
    let mut rst_count = 0usize;

    {
        let mut conns = stack.tcp.lock();
        let table = match conns.as_mut() {
            Some(t) => t,
            None => return,
        };

        // First pass: close listeners and their pending (unaccepted) connections
        for i in 0..table.len() {
            let is_owned_listener = table[i]
                .as_ref()
                .map(|tcb| tcb.owner_tid == tid && tcb.state == TcpState::Listen)
                .unwrap_or(false);

            if is_owned_listener {
                let lid = i as u16;
                for j in 0..table.len() {
                    let is_pending = table[j]
                        .as_ref()
                        .map(|tcb| tcb.parent_listener == Some(lid) && !tcb.accepted)
                        .unwrap_or(false);
                    if is_pending {
                        if let Some(tcb) = &table[j] {
                            if tcb.state != TcpState::Closed && rst_count < rst_list.len() {
                                rst_list[rst_count] = (
                                    tcb.local_ip,
                                    tcb.local_port,
                                    tcb.remote_ip,
                                    tcb.remote_port,
                                    tcb.snd_nxt,
                                    tcb.rcv_nxt,
                                );
                                rst_count += 1;
                            }
                        }
                        remove_slot_hash(stack, table, j);
                        table[j] = None;
                    }
                }
                remove_slot_hash(stack, table, i);
                table[i] = None;
                crate::serial_verbose_println!(
                    "TCP: cleanup listener socket {} for TID {}",
                    i,
                    tid
                );
            }
        }

        // Second pass: close active connections owned by this thread
        for i in 0..table.len() {
            let is_owned = table[i]
                .as_ref()
                .map(|tcb| tcb.owner_tid == tid)
                .unwrap_or(false);

            if is_owned {
                let now = crate::arch::hal::timer_current_ticks();
                if table[i].as_mut().is_some_and(|tcb| super::stream::leave(tcb, now)) {
                    continue;
                }
                if let Some(tcb) = &table[i] {
                    match tcb.state {
                        TcpState::Established
                        | TcpState::SynSent
                        | TcpState::SynReceived
                        | TcpState::FinWait1
                        | TcpState::FinWait2
                        | TcpState::CloseWait => {
                            if rst_count < rst_list.len() {
                                rst_list[rst_count] = (
                                    tcb.local_ip,
                                    tcb.local_port,
                                    tcb.remote_ip,
                                    tcb.remote_port,
                                    tcb.snd_nxt,
                                    tcb.rcv_nxt,
                                );
                                rst_count += 1;
                            }
                        }
                        _ => {}
                    }
                }
                remove_slot_hash(stack, table, i);
                table[i] = None;
                crate::serial_verbose_println!("TCP: cleanup socket {} for TID {}", i, tid);
            }
        }
    }

    // Send RSTs outside the lock
    for k in 0..rst_count {
        let (lip, lp, rip, rp, seq, ack) = rst_list[k];
        if rp != 0 {
            send_segment(stack, lip, lp, rip, rp, seq, ack, RST | ACK, 0, &[]);
        }
    }
}

// ── Connection listing (netstat) ────────────────────────────────────

/// Connection info for netstat display.
pub struct TcpConnInfo {
    pub local_ip: Ipv4Addr,
    pub local_port: u16,
    pub remote_ip: Ipv4Addr,
    pub remote_port: u16,
    pub state: TcpState,
    pub owner_tid: u32,
    /// The process of a stream, 0 for other connections.
    pub process: u32,
    pub ipv6: Option<(Ipv6Addr, Ipv6Addr)>,
    pub recv_buf_len: usize,
}

/// List all active TCP connections and listeners.
pub fn list_connections() -> Vec<TcpConnInfo> {
    let stack = &*namespace::current();
    let mut result = Vec::new();
    let conns = stack.tcp.lock();
    let table = match conns.as_ref() {
        Some(t) => t,
        None => return result,
    };

    for slot in table.iter() {
        if let Some(tcb) = slot {
            result.push(TcpConnInfo {
                local_ip: tcb.local_ip,
                local_port: tcb.local_port,
                remote_ip: tcb.remote_ip,
                remote_port: tcb.remote_port,
                state: tcb.state,
                owner_tid: tcb.owner_tid,
                process: tcb.stream.process,
                ipv6: tcb.is_ipv6.then_some((tcb.local_ip6, tcb.remote_ip6)),
                recv_buf_len: tcb.recv_buf.len(),
            });
        }
    }

    result
}
