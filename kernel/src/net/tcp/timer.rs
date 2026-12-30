//! TCP timer processing — retransmission, delayed ACK flush, TIME_WAIT cleanup.
//!
//! `check_retransmissions()` is called from `net::poll()` and handles:
//! 1. Flushing delayed ACKs that have been pending too long.
//! 2. Retransmitting unACKed data with exponential backoff.
//! 3. Cleaning up TIME_WAIT and Closed connections.

use crate::net::namespace::NetworkNamespace;
use super::send::{send_segment, send_segment_v6, send_syn_segment, send_syn_segment_v6};
use super::tcb::*;
use super::util::remove_slot_hash;
use crate::net::types::{Ipv4Addr, Ipv6Addr};
use core::sync::atomic::Ordering;

/// Check retransmissions, flush delayed ACKs, and perform TIME_WAIT cleanup.
/// Called from net::poll().
pub fn check_retransmissions(stack: &NetworkNamespace) {
    // Pump at most one bounded burst per connection. ACKs normally drive
    // this path. The timer also handles a reopened or stalled zero window.
    let hz = crate::arch::hal::timer_frequency_hz();
    let mut streams = [(0u32, 0u64); MAX_CONNECTIONS];
    let mut count = 0;

    // ── Pass 1: flush any delayed ACKs that have been pending too long ──
    let mut delayed_acks: [(Ipv4Addr, u16, Ipv4Addr, u16, u32, u32, u16); 8] =
        [(Ipv4Addr([0; 4]), 0, Ipv4Addr([0; 4]), 0, 0, 0, 0); 8];
    let mut delayed_ack_count = 0usize;

    // IPv6 delayed ACKs
    let mut delayed_acks_v6: [(Ipv6Addr, u16, Ipv6Addr, u16, u32, u32, u16); 4] =
        [(Ipv6Addr::UNSPECIFIED, 0, Ipv6Addr::UNSPECIFIED, 0, 0, 0, 0); 4];
    let mut delayed_ack_count_v6 = 0usize;

    {
        let mut conns = stack.tcp.lock();
        let table = match conns.as_mut() {
            Some(t) => t,
            None => return,
        };
        // Not before the lock: others set newer times while this one waits.
        let now = crate::arch::hal::timer_current_ticks();
        for i in 0..table.len() {
            if let Some(tcb) = table[i].as_mut() {
                if super::stream::ready(tcb, now)
                    || super::stream::maintenance(tcb, now, hz) != super::stream::Maintenance::None
                {
                    streams[count] = (i as u32, tcb.stream.key);
                    count += 1;
                }
                if tcb.pending_ack && age(now, tcb.last_ack_tick) >= DELAYED_ACK_TICKS {
                    let win = tcb.advertised_window();
                    if tcb.is_ipv6 {
                        if delayed_ack_count_v6 < delayed_acks_v6.len() {
                            tcb.pending_ack = false;
                            tcb.ack_seg_count = 0;
                            tcb.last_ack_tick = now;
                            delayed_acks_v6[delayed_ack_count_v6] = (
                                tcb.local_ip6,
                                tcb.local_port,
                                tcb.remote_ip6,
                                tcb.remote_port,
                                tcb.snd_nxt,
                                tcb.rcv_nxt,
                                win,
                            );
                            delayed_ack_count_v6 += 1;
                        }
                    } else {
                        if delayed_ack_count < delayed_acks.len() {
                            tcb.pending_ack = false;
                            tcb.ack_seg_count = 0;
                            tcb.last_ack_tick = now;
                            delayed_acks[delayed_ack_count] = (
                                tcb.local_ip,
                                tcb.local_port,
                                tcb.remote_ip,
                                tcb.remote_port,
                                tcb.snd_nxt,
                                tcb.rcv_nxt,
                                win,
                            );
                            delayed_ack_count += 1;
                        }
                    }
                }
            }
        }
    }

    // Send delayed ACKs outside the lock
    for i in 0..delayed_ack_count {
        let (lip, lp, rip, rp, seq, ack_num, win) = delayed_acks[i];
        send_segment(stack, lip, lp, rip, rp, seq, ack_num, ACK, win, &[]);
    }
    for i in 0..delayed_ack_count_v6 {
        let (lip, lp, rip, rp, seq, ack_num, win) = delayed_acks_v6[i];
        send_segment_v6(stack, lip, lp, rip, rp, seq, ack_num, ACK, win, &[]);
    }

    for &(id, key) in &streams[..count] {
        super::stream::tick(stack, id, key);
    }

    // ── Pass 2: retransmissions and cleanup ──
    let mut conns = stack.tcp.lock();
    let now = crate::arch::hal::timer_current_ticks();
    let table = match conns.as_mut() {
        Some(t) => t,
        None => return,
    };

    for i in 0..table.len() {
        if table[i].as_mut().is_some_and(|tcb| super::stream::expire_connect(tcb, now)) {
            remove_slot_hash(stack, table, i);
            // The others follow at the next call.
            drop(conns);
            crate::ipc::watch::notify(crate::ipc::watch::Source::Tcp(i as u32));
            return;
        }
        if table[i].as_mut().is_some_and(|tcb| super::stream::forgotten(tcb, now)) {
            remove_slot_hash(stack, table, i);
            table[i] = None;
            continue;
        }
        let should_retransmit;
        let should_cleanup;
        let should_syn_retransmit;

        if let Some(tcb) = &table[i] {
            // An orphaned FIN_WAIT_2 entry still must ACK the peer's FIN.
            // Give the peer a bounded grace period, then reclaim the slot.
            should_cleanup = tcb.close_expired(now, hz);

            // A stream still belongs to a descriptor. Retain its status
            // until close so SO_ERROR cannot see a recycled connection.
            if tcb.state == TcpState::Closed {
                if tcb.stream.key != 0 && tcb.detached_at.is_none() { continue; }
                remove_slot_hash(stack, table, i);
                table[i] = None;
                continue;
            }

            // SynReceived cleanup: if max retransmits exceeded, drop
            if tcb.state == TcpState::SynReceived && tcb.retransmit_count >= MAX_RETRANSMITS {
                remove_slot_hash(stack, table, i);
                table[i] = None;
                continue;
            }

            // Compute retransmit timeout with exponential backoff
            let rto = RETRANSMIT_TICKS << tcb.retransmit_count.min(5);

            // Data retransmit for Established (from send_buf)
            should_retransmit = !tcb.send_buf.is_empty()
                && super::stream::in_flight(tcb) > 0
                && age(now, tcb.last_send_tick) >= rto
                && (tcb.retransmit_count < MAX_RETRANSMITS || tcb.stream.options.user_timeout_ms != 0)
                && matches!(tcb.state, TcpState::Established | TcpState::CloseWait);

            // SYN / SYN-ACK retransmit
            should_syn_retransmit = (tcb.state == TcpState::SynReceived
                || tcb.state == TcpState::SynSent)
                && age(now, tcb.last_send_tick) >= rto
                && tcb.retransmit_count < MAX_RETRANSMITS;
        } else {
            continue;
        }

        if should_cleanup {
            remove_slot_hash(stack, table, i);
            table[i] = None;
            continue;
        }

        if should_syn_retransmit {
            let tcb = match table[i].as_mut() {
                Some(t) => t,
                None => continue,
            };
            tcb.retransmit_count += 1;
            stack.retransmits.fetch_add(1, Ordering::Relaxed);
            tcb.last_send_tick = now;
            let is_v6 = tcb.is_ipv6;

            if is_v6 {
                let (lip6, lp, rip6, rp) = (
                    tcb.local_ip6,
                    tcb.local_port,
                    tcb.remote_ip6,
                    tcb.remote_port,
                );
                if tcb.state == TcpState::SynReceived {
                    let iss = tcb.snd_iss;
                    let rcv_nxt = tcb.rcv_nxt;
                    let use_wscale = tcb.rcv_wnd_shift > 0;
                    let sack = tcb.sack.allowed;
                    drop(conns);
                    if use_wscale {
                        send_syn_segment_v6(stack, lip6, lp, rip6, rp, iss, rcv_nxt, SYN | ACK, sack);
                    } else {
                        send_segment_v6(stack, lip6, lp, rip6, rp, iss, rcv_nxt, SYN | ACK, 65535, &[]);
                    }
                } else {
                    let iss = tcb.snd_iss;
                    drop(conns);
                    send_syn_segment_v6(stack, lip6, lp, rip6, rp, iss, 0, SYN, true);
                }
            } else {
                let (lip, lp, rip, rp) =
                    (tcb.local_ip, tcb.local_port, tcb.remote_ip, tcb.remote_port);
                if tcb.state == TcpState::SynReceived {
                    let iss = tcb.snd_iss;
                    let rcv_nxt = tcb.rcv_nxt;
                    let use_wscale = tcb.rcv_wnd_shift > 0;
                    let sack = tcb.sack.allowed;
                    drop(conns);
                    if use_wscale {
                        send_syn_segment(stack, lip, lp, rip, rp, iss, rcv_nxt, SYN | ACK, sack);
                    } else {
                        send_segment(stack, lip, lp, rip, rp, iss, rcv_nxt, SYN | ACK, 65535, &[]);
                    }
                } else {
                    let iss = tcb.snd_iss;
                    drop(conns);
                    send_syn_segment(stack, lip, lp, rip, rp, iss, 0, SYN, true);
                }
            }
            return;
        }

        if should_retransmit {
            let tcb = match table[i].as_mut() {
                Some(t) => t,
                None => continue,
            };
            tcb.retransmit_count += 1;
            stack.retransmits.fetch_add(1, Ordering::Relaxed);
            tcb.last_send_tick = now;

            // Do not transmit a queued Nagle tail as a retransmission.
            let len = tcb.send_buf.len()
                .min(super::stream::in_flight(tcb))
                .min(super::stream::mss(tcb));
            if len == 0 {
                continue;
            }

            super::sack::timeout(tcb, len);

            let mut data = [0u8; 1460];
            let (front, back) = tcb.send_buf.as_slices();
            let front_n = front.len().min(len);
            data[..front_n].copy_from_slice(&front[..front_n]);
            if front_n < len {
                data[front_n..len].copy_from_slice(&back[..len - front_n]);
            }

            let seq = tcb.snd_una;
            let ack_num = tcb.rcv_nxt;
            let win = tcb.advertised_window();
            let is_v6 = tcb.is_ipv6;

            crate::serial_verbose_println!(
                "TCP: retransmit #{} socket {} seq={} len={}",
                tcb.retransmit_count,
                i,
                seq,
                len
            );

            if is_v6 {
                let (lip6, lp, rip6, rp) = (
                    tcb.local_ip6,
                    tcb.local_port,
                    tcb.remote_ip6,
                    tcb.remote_port,
                );
                drop(conns);
                send_segment_v6(stack,
                    lip6,
                    lp,
                    rip6,
                    rp,
                    seq,
                    ack_num,
                    PSH | ACK,
                    win,
                    &data[..len],
                );
            } else {
                let (lip, lp, rip, rp) =
                    (tcb.local_ip, tcb.local_port, tcb.remote_ip, tcb.remote_port);
                drop(conns);
                send_segment(stack, lip, lp, rip, rp, seq, ack_num, PSH | ACK, win, &data[..len]);
            }
            return;
        }
    }
}

/// Retransmit FIN for FinWait1 / LastAck states.
/// This is handled separately since FIN doesn't use the send_buf.
pub fn check_fin_retransmissions(stack: &NetworkNamespace) {
    let mut conns = stack.tcp.lock();
    let now = crate::arch::hal::timer_current_ticks();
    let table = match conns.as_mut() {
        Some(t) => t,
        None => return,
    };

    for i in 0..table.len() {
        let should_retransmit_fin = if let Some(tcb) = &table[i] {
            let rto = RETRANSMIT_TICKS << tcb.retransmit_count.min(5);
            (tcb.state == TcpState::FinWait1 || tcb.state == TcpState::LastAck)
                && age(now, tcb.last_send_tick) >= rto
                && tcb.retransmit_count < MAX_RETRANSMITS
        } else {
            false
        };

        if should_retransmit_fin {
            let tcb = match table[i].as_mut() {
                Some(t) => t,
                None => continue,
            };
            tcb.retransmit_count += 1;
            stack.retransmits.fetch_add(1, Ordering::Relaxed);
            tcb.last_send_tick = now;

            let seq = tcb.snd_nxt.wrapping_sub(1);
            let ack_num = tcb.rcv_nxt;
            let win = tcb.advertised_window();
            let is_v6 = tcb.is_ipv6;

            if is_v6 {
                let (lip6, lp, rip6, rp) = (
                    tcb.local_ip6,
                    tcb.local_port,
                    tcb.remote_ip6,
                    tcb.remote_port,
                );
                drop(conns);
                send_segment_v6(stack, lip6, lp, rip6, rp, seq, ack_num, FIN | ACK, win, &[]);
            } else {
                let (lip, lp, rip, rp) =
                    (tcb.local_ip, tcb.local_port, tcb.remote_ip, tcb.remote_port);
                drop(conns);
                send_segment(stack, lip, lp, rip, rp, seq, ack_num, FIN | ACK, win, &[]);
            }
            return;
        }
    }
}
