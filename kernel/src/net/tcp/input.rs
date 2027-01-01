//! TCP input processing — incoming segment dispatch and state machine.
//!
//! Handles all incoming TCP segments: SYN (passive open), SYN-ACK
//! (active open), data/ACK in ESTABLISHED, FIN handling, and RST.
//! Loss recovery is in `sack`.

use crate::net::namespace::NetworkNamespace;
use super::recv::accept_data_deferred;
use super::send::{send_segment, send_segment_v6, send_syn_segment, send_syn_segment_v6};
use super::tcb::*;
use super::util::{
    insert_slot_hash, is_seq_gt, is_seq_gte, is_seq_lte, remove_slot_hash, send_rst,
};
use crate::ipc::watch::{notify, Source};
use crate::net::types::Ipv6Addr;
use core::sync::atomic::Ordering;

/// Handle an incoming TCP segment. Called from ipv4::handle_ipv4().
pub fn handle_tcp(stack: &NetworkNamespace, pkt: &crate::net::ipv4::Ipv4Packet<'_>) {
    let seg = match parse_tcp(pkt) {
        Some(s) => s,
        None => return,
    };
    stack.segments_recv.fetch_add(1, Ordering::Relaxed);
    // OS-fingerprint observer: header features only, never alters handling.
    crate::net::osfp::on_tcp(stack, pkt);
    // Answers to traceroute SYN probes (the stack then resets them as usual).
    crate::net::icmp::trace_tcp_reply(stack, pkt);

    // Process segment under lock, collect deferred sends and wake TIDs.
    let mut wake_tid: u32 = 0;
    let mut wake_listener_tid: u32 = 0;
    let (mut changed, mut accepts) = (None, None);
    let mut pending = None;
    let mut repeat = None;
    let mut sack = super::sack::Blocks::default();
    let deferred: Option<DeferredSend> = {
        let mut conns = stack.tcp.lock();
        let table = match conns.as_mut() {
            Some(t) => t,
            None => return,
        };

        // Find matching connection: O(1) via hash index, O(n) fallback on collision
        let slot_idx = {
            let h = super::conn_hash_4tuple(seg.dst_port, seg.src_port, &seg.src_ip);
            let hint = stack.hints[h].load(Ordering::Relaxed);
            if hint != 0xFFFF {
                let hi = hint as usize;
                if hi < table.len() {
                    if let Some(tcb) = &table[hi] {
                        if tcb.local_port == seg.dst_port
                            && tcb.remote_port == seg.src_port
                            && tcb.remote_ip == seg.src_ip
                            && !matches!(tcb.state, TcpState::Listen | TcpState::Closed)
                        {
                            Some(hi)
                        } else {
                            None // Hash collision → fallback
                        }
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            }
        }
        .or_else(|| {
            // Fallback: linear scan (handles hash collisions)
            table.iter().position(|slot| {
                if let Some(tcb) = slot {
                    tcb.local_port == seg.dst_port
                        && tcb.remote_port == seg.src_port
                        && tcb.remote_ip == seg.src_ip
                        && !matches!(tcb.state, TcpState::Listen | TcpState::Closed)
                } else {
                    false
                }
            })
        });

        let idx = match slot_idx {
            Some(i) => i,
            None => {
                // No exact match — check for a listening socket on this port
                if seg.flags & SYN != 0 && seg.flags & ACK == 0 {
                    let listener_idx = {
                        use crate::net::types::IpAddr::V4;
                        super::own::listener_for(table, V4(seg.dst_ip), seg.dst_port, V4(seg.src_ip), seg.src_port)
                    };

                    if let Some(lid) = listener_idx {
                        // Count pending connections for this listener
                        let pending_count = table
                            .iter()
                            .filter(|s| {
                                s.as_ref()
                                    .map(|t| t.parent_listener == Some(lid as u16) && !t.accepted)
                                    .unwrap_or(false)
                            })
                            .count();

                        if pending_count >= MAX_BACKLOG {
                            return; // Backlog full — silently drop SYN
                        }

                        // SYN flood mitigation: when backlog reaches 75%, evict the
                        // oldest pending (SynReceived, not yet accepted) connection
                        // to make room for new ones. This prevents a burst of
                        // half-open connections from starving legitimate clients.
                        const BACKLOG_EVICT_THRESHOLD: usize = MAX_BACKLOG * 3 / 4;
                        if pending_count >= BACKLOG_EVICT_THRESHOLD {
                            let mut oldest_idx: Option<usize> = None;
                            let mut oldest_tick: u32 = u32::MAX;
                            for (i, slot) in table.iter().enumerate() {
                                if let Some(t) = slot {
                                    if t.parent_listener == Some(lid as u16)
                                        && !t.accepted
                                        && t.state == TcpState::SynReceived
                                        && t.last_send_tick < oldest_tick
                                    {
                                        oldest_tick = t.last_send_tick;
                                        oldest_idx = Some(i);
                                    }
                                }
                            }
                            if let Some(evict) = oldest_idx {
                                remove_slot_hash(stack, table, evict);
                                table[evict] = None;
                            }
                        }

                        // Use the actual destination IP from the packet (handles loopback correctly).
                        let local_ip = crate::net::ipv4::answer_from(stack, seg.src_ip, seg.dst_ip);
                        let mut new_slot = None;
                        for (i, slot) in table.iter_mut().enumerate() {
                            if slot.is_none() {
                                let mut tcb =
                                    Tcb::new(local_ip, seg.dst_port, seg.src_ip, seg.src_port);
                                tcb.state = TcpState::SynReceived;
                                tcb.rcv_irs = seg.seq;
                                tcb.rcv_nxt = seg.seq.wrapping_add(1);
                                tcb.snd_nxt = tcb.snd_iss.wrapping_add(1);
                                tcb.parent_listener = Some(lid as u16);
                                tcb.last_send_tick = crate::arch::hal::timer_current_ticks();
                                // Store peer's window scale if present (RFC 7323)
                                tcb.learn_mss(seg.peer_mss);
                                if let Some(shift) = seg.wscale {
                                    tcb.snd_wnd_shift = shift;
                                    tcb.rcv_wnd_shift = OUR_WINDOW_SHIFT;
                                    tcb.sack.allowed = seg.sack_permitted;
                                }
                                *slot = Some(tcb);
                                insert_slot_hash(stack, table, i);
                                new_slot = Some(i);
                                break;
                            }
                        }

                        if let Some(ns) = new_slot {
                            if let Some(tcb) = table[ns].as_ref() {
                                let (lip, lp, rip, rp) =
                                    (tcb.local_ip, tcb.local_port, tcb.remote_ip, tcb.remote_port);
                                let iss = tcb.snd_iss;
                                let rcv_nxt = tcb.rcv_nxt;
                                let use_wscale = tcb.rcv_wnd_shift > 0;
                                let sack = tcb.sack.allowed;
                                crate::serial_verbose_println!("TCP: SYN on listener {} -> new conn slot {} from {}:{} (wscale={})",
                                    lid, ns, seg.src_ip, seg.src_port,
                                    if use_wscale { tcb.snd_wnd_shift } else { 0 });
                                drop(conns);
                                if use_wscale {
                                    send_syn_segment(stack, lip, lp, rip, rp, iss, rcv_nxt, SYN | ACK, sack);
                                } else {
                                    send_segment(stack,
                                        lip,
                                        lp,
                                        rip,
                                        rp,
                                        iss,
                                        rcv_nxt,
                                        SYN | ACK,
                                        65535,
                                        &[],
                                    );
                                }
                                return;
                            }
                        }
                        return; // No free slots
                    }
                }
                // No matching connection and no listener — send RST
                drop(conns);
                send_rst(stack, &seg);
                return;
            }
        };

        // RST handling — always process
        if seg.flags & RST != 0 {
            crate::serial_verbose_println!("TCP: RST received on socket {}", idx);
            if let Some(tcb) = table[idx].as_mut() {
                tcb.reset_received = true;
                tcb.state = TcpState::Closed;
                wake_tid = tcb.waiting_tid;
                tcb.waiting_tid = 0;
            }
            remove_slot_hash(stack, table, idx);
            drop(conns);
            notify(Source::Tcp(idx as u32));
            if wake_tid != 0 {
                crate::task::scheduler::try_wake_thread(wake_tid);
            }
            return;
        }

        // Read state before borrowing tcb mutably (needed for SynReceived
        // which also needs to access the listener in the table).
        let state = match table[idx].as_ref() {
            Some(tcb) => tcb.state,
            None => {
                drop(conns);
                return;
            }
        };
        let now = crate::arch::hal::timer_current_ticks();

        // SynReceived needs access to both tcb AND the parent listener in table,
        // so handle it separately to avoid double-mutable-borrow.
        let match_result = if state == TcpState::SynReceived {
            handle_syn_received(idx, &seg, table, &mut wake_listener_tid, &mut accepts)
        } else {
            let tcb = match table[idx].as_mut() {
                Some(t) => t,
                None => {
                    drop(conns);
                    return;
                }
            };
            match tcb.state {
                TcpState::SynSent => handle_syn_sent(tcb, &seg),

                TcpState::Established => handle_established(tcb, &seg),

                TcpState::FinWait1 => {
                    if seg.flags & ACK != 0 {
                        if is_seq_gte(seg.ack, tcb.snd_nxt) {
                            tcb.snd_una = seg.ack;
                            tcb.state = TcpState::FinWait2;
                        }
                    }
                    let data_ack = accept_data_deferred(tcb, &seg);
                    if seg.flags & FIN != 0 {
                        if fin_is_next(tcb, &seg) {
                            tcb.rcv_nxt = tcb.rcv_nxt.wrapping_add(1);
                            tcb.fin_received = true;
                            tcb.state = TcpState::TimeWait;
                            tcb.time_wait_start = now;
                            tcb.release_buffers();
                            Some(ack_current(tcb))
                        } else {
                            Some(ack_current(tcb))
                        }
                    } else {
                        data_ack
                    }
                }

                TcpState::FinWait2 => {
                    let data_ack = accept_data_deferred(tcb, &seg);
                    if seg.flags & FIN != 0 {
                        if fin_is_next(tcb, &seg) {
                            tcb.rcv_nxt = tcb.rcv_nxt.wrapping_add(1);
                            tcb.fin_received = true;
                            tcb.state = TcpState::TimeWait;
                            tcb.time_wait_start = now;
                            tcb.release_buffers();
                            Some(ack_current(tcb))
                        } else {
                            Some(ack_current(tcb))
                        }
                    } else {
                        data_ack
                    }
                }

                TcpState::CloseWait => {
                    handle_data_ack(tcb, &seg);
                    None
                }

                TcpState::LastAck => {
                    if seg.flags & ACK != 0 {
                        if is_seq_gte(seg.ack, tcb.snd_nxt) {
                            tcb.state = TcpState::Closed;
                        }
                    }
                    None
                }

                TcpState::TimeWait => {
                    if seg.flags & FIN != 0 {
                        tcb.time_wait_start = now;
                        Some(DeferredSend {
                            local_ip: tcb.local_ip,
                            local_port: tcb.local_port,
                            remote_ip: tcb.remote_ip,
                            remote_port: tcb.remote_port,
                            seq: tcb.snd_nxt,
                            ack_num: tcb.rcv_nxt,
                            flags: ACK,
                            window: tcb.advertised_window(),
                        })
                    } else {
                        None
                    }
                }

                TcpState::SynReceived | TcpState::Listen | TcpState::Closed => None,
            }
        };

        if table[idx]
            .as_ref()
            .map(|tcb| tcb.state == TcpState::Closed)
            .unwrap_or(false)
        {
            remove_slot_hash(stack, table, idx);
        }

        // Collect waiting_tid — wake after lock drop
        if let Some(tcb) = table[idx].as_mut() {
            if super::stream::ready(tcb, crate::arch::hal::timer_current_ticks()) {
                pending = Some((idx as u32, tcb.stream.key));
            }
            if super::sack::pending(tcb) {
                repeat = Some((idx, tcb.snd_iss));
            }
            if match_result.is_some() {
                sack = super::sack::report(tcb, seg.seq);
            }
            changed = Some(idx as u32);
            if tcb.waiting_tid != 0 {
                wake_tid = tcb.waiting_tid;
                tcb.waiting_tid = 0;
            }
        }

        match_result
    }; // lock dropped here

    // Wake blocked threads outside lock.
    // Retry once if try_lock fails — the 10ms sleep fallback in tcp::recv
    // is too costly for throughput if the wake is missed.
    if wake_tid != 0 {
        if !crate::task::scheduler::try_wake_thread(wake_tid) {
            crate::task::scheduler::try_wake_thread(wake_tid);
        }
    }
    for id in changed.into_iter().chain(accepts) {
        notify(Source::Tcp(id));
    }
    if wake_listener_tid != 0 {
        if !crate::task::scheduler::try_wake_thread(wake_listener_tid) {
            crate::task::scheduler::try_wake_thread(wake_listener_tid);
        }
    }

    // Send deferred segment outside lock
    if let Some(ds) = deferred.as_ref().filter(|ds| ds.flags == ACK && !sack.as_slice().is_empty()) {
        use crate::net::types::IpAddr::V4;
        super::sack::acknowledge(
            stack,
            (V4(ds.local_ip), ds.local_port, V4(ds.remote_ip), ds.remote_port),
            ds.seq,
            ds.ack_num,
            ds.window,
            &sack,
        );
    } else if let Some(ds) = deferred {
        send_segment(stack,
            ds.local_ip,
            ds.local_port,
            ds.remote_ip,
            ds.remote_port,
            ds.seq,
            ds.ack_num,
            ds.flags,
            ds.window,
            &[],
        );
    }
    if let Some((id, iss)) = repeat {
        super::sack::repeat(stack, id, iss);
    }
    if let Some((id, key)) = pending {
        super::stream::pump_in(stack, id, key);
    }
}

// ── State-specific handlers ─────────────────────────────────────────

/// Handle segment in SYN_SENT state (active open, waiting for SYN-ACK).
fn handle_syn_sent(tcb: &mut Tcb, seg: &TcpSegment) -> Option<DeferredSend> {
    if seg.flags & SYN != 0 && seg.flags & ACK != 0 {
        if seg.ack == tcb.snd_nxt {
            tcb.rcv_irs = seg.seq;
            tcb.rcv_nxt = seg.seq.wrapping_add(1);
            tcb.snd_una = seg.ack;
            // SYN-ACK window is NOT scaled (RFC 7323)
            tcb.snd_wnd = seg.window as u32;
            tcb.learn_mss(seg.peer_mss);
            if let Some(shift) = seg.wscale {
                tcb.snd_wnd_shift = shift;
                tcb.rcv_wnd_shift = OUR_WINDOW_SHIFT;
                tcb.sack.allowed = seg.sack_permitted;
            }
            tcb.state = TcpState::Established;
            tcb.send_buf.clear();
            tcb.retransmit_count = 0;
            tcb.dup_ack_count = 0;
            Some(DeferredSend {
                local_ip: tcb.local_ip,
                local_port: tcb.local_port,
                remote_ip: tcb.remote_ip,
                remote_port: tcb.remote_port,
                seq: tcb.snd_nxt,
                ack_num: tcb.rcv_nxt,
                flags: ACK,
                window: tcb.advertised_window(),
            })
        } else {
            crate::serial_verbose_println!(
                "TCP: SYN-ACK bad ACK {} expected {}",
                seg.ack,
                tcb.snd_nxt
            );
            None
        }
    } else if seg.flags & ACK != 0 {
        Some(DeferredSend {
            local_ip: tcb.local_ip,
            local_port: tcb.local_port,
            remote_ip: tcb.remote_ip,
            remote_port: tcb.remote_port,
            seq: seg.ack,
            ack_num: 0,
            flags: RST,
            window: 0,
        })
    } else {
        None
    }
}

// A peer may half-close while our transmit queue still contains data.
fn handle_data_ack(tcb: &mut Tcb, seg: &TcpSegment) {
    // ── Process ACK ──
    if seg.flags & ACK != 0 {
        if seg.seq == tcb.rcv_nxt && seg.ack == tcb.snd_una {
            super::stream::peer_activity(tcb, crate::arch::hal::timer_current_ticks());
        }
        if is_seq_gt(seg.ack, tcb.snd_una) && is_seq_lte(seg.ack, tcb.snd_nxt) {
            super::stream::acknowledge(tcb, seg.ack, crate::arch::hal::timer_current_ticks());
            tcb.snd_wnd = (seg.window as u32) << tcb.snd_wnd_shift;
        } else if seg.ack == tcb.snd_una
            && (!seg.payload.is_empty() || (seg.window as u32) << tcb.snd_wnd_shift != tcb.snd_wnd)
        {
            // Pure window updates can reopen a full receive buffer without
            // advancing the ACK. They must not count towards fast retransmit.
            super::stream::window_opens(tcb, (seg.window as u32) << tcb.snd_wnd_shift);
            tcb.dup_ack_count = 0;
        } else if seg.ack == tcb.snd_una
            && seg.payload.is_empty()
            && seg.flags & (SYN | FIN | RST) == 0
            && tcb.snd_una != tcb.snd_nxt
        {
            // ── Duplicate ACK (RFC 5681) ──
            tcb.dup_ack_count = tcb.dup_ack_count.saturating_add(1);
        }
        super::sack::learn(tcb, &seg.sack);
        super::sack::notice_loss(tcb);
    }
}

/// Handle data/ACK/FIN in ESTABLISHED state with fast retransmit.
fn handle_established(tcb: &mut Tcb, seg: &TcpSegment) -> Option<DeferredSend> {
    // The traditional TCP keepalive probe carries no bytes and uses
    // RCV.NXT - 1. Reply with our current ACK without advancing the stream.
    if seg.flags == ACK && seg.payload.is_empty() && seg.seq == tcb.rcv_nxt.wrapping_sub(1) {
        super::stream::peer_activity(tcb, crate::arch::hal::timer_current_ticks());
        return Some(ack_current(tcb));
    }
    handle_data_ack(tcb, seg);
    // ── Accept data ──
    let data_ack = accept_data_deferred(tcb, seg);

    // ── Handle FIN ──
    if seg.flags & FIN != 0 {
        if fin_is_next(tcb, seg) {
            tcb.rcv_nxt = tcb.rcv_nxt.wrapping_add(1);
            tcb.fin_received = true;
            tcb.state = TcpState::CloseWait;
            Some(ack_current(tcb))
        } else {
            Some(ack_current(tcb))
        }
    } else {
        data_ack
    }
}

fn fin_seq(seg: &TcpSegment) -> u32 {
    seg.seq.wrapping_add(seg.payload.len() as u32)
}

fn fin_is_next(tcb: &Tcb, seg: &TcpSegment) -> bool {
    fin_seq(seg) == tcb.rcv_nxt
}

fn ack_current(tcb: &Tcb) -> DeferredSend {
    DeferredSend {
        local_ip: tcb.local_ip,
        local_port: tcb.local_port,
        remote_ip: tcb.remote_ip,
        remote_port: tcb.remote_port,
        seq: tcb.snd_nxt,
        ack_num: tcb.rcv_nxt,
        flags: ACK,
        window: tcb.advertised_window(),
    }
}

/// Handle SynReceived state (server-side 3-way handshake completion).
///
/// Takes `idx` and indexes into `table` directly to avoid the double-mutable-borrow
/// problem (needs to update both the connection TCB and the parent listener).
fn handle_syn_received(
    idx: usize,
    seg: &TcpSegment,
    table: &mut [Option<Tcb>],
    wake_listener_tid: &mut u32,
    accepts: &mut Option<u32>,
) -> Option<DeferredSend> {
    let tcb = match table[idx].as_mut() {
        Some(t) => t,
        None => return None,
    };

    if seg.flags & ACK != 0 {
        if seg.ack == tcb.snd_nxt {
            tcb.snd_una = seg.ack;
            // ACK completing handshake: window IS scaled (RFC 7323)
            tcb.snd_wnd = (seg.window as u32) << tcb.snd_wnd_shift;
            tcb.state = TcpState::Established;
            tcb.send_buf.clear();
            tcb.retransmit_count = 0;
            tcb.dup_ack_count = 0;
            let parent = tcb.parent_listener;
            let family = tcb.is_ipv6 as usize;
            crate::serial_verbose_println!("TCP: SynReceived -> Established on socket {}", idx);
            // Wake the accept() thread on the parent listener
            if let Some(lid) = parent {
                if let Some(listener) = table[lid as usize].as_mut() {
                    listener.accept_epoch[family] = listener.accept_epoch[family].wrapping_add(1);
                    *accepts = Some(lid as u32);
                    *wake_listener_tid = listener.waiting_tid;
                    listener.waiting_tid = 0;
                }
            }
            None
        } else {
            crate::serial_verbose_println!(
                "TCP: SynReceived bad ACK {} expected {}",
                seg.ack,
                tcb.snd_nxt
            );
            None
        }
    } else if seg.flags & SYN != 0 {
        // Duplicate SYN — retransmit SYN-ACK
        Some(DeferredSend {
            local_ip: tcb.local_ip,
            local_port: tcb.local_port,
            remote_ip: tcb.remote_ip,
            remote_port: tcb.remote_port,
            seq: tcb.snd_iss,
            ack_num: tcb.rcv_nxt,
            flags: SYN | ACK,
            window: tcb.advertised_window(),
        })
    } else {
        None
    }
}

// ── IPv6 TCP input ──────────────────────────────────────────────────

/// Handle an incoming TCP segment over IPv6.
pub fn handle_tcp_v6(stack: &NetworkNamespace, pkt: &crate::net::ipv6::Ipv6Packet<'_>) {
    let seg = match parse_tcp_v6(pkt) {
        Some(s) => s,
        None => return,
    };
    stack.segments_recv.fetch_add(1, Ordering::Relaxed);

    let src_ip6 = pkt.src;
    let dst_ip6 = pkt.dst;

    let mut wake_tid: u32 = 0;
    let mut wake_listener_tid: u32 = 0;
    let (mut changed, mut accepts) = (None, None);
    let mut pending = None;
    let mut repeat = None;
    let mut sack = super::sack::Blocks::default();
    let deferred_v6: Option<(Ipv6Addr, u16, Ipv6Addr, u16, u32, u32, u8, u16)> = {
        let mut conns = stack.tcp.lock();
        let table = match conns.as_mut() {
            Some(t) => t,
            None => return,
        };

        // Find matching IPv6 connection
        let slot_idx = table.iter().position(|slot| {
            if let Some(tcb) = slot {
                tcb.is_ipv6
                    && tcb.local_port == seg.dst_port
                    && tcb.remote_port == seg.src_port
                    && tcb.remote_ip6 == src_ip6
                    && !matches!(tcb.state, TcpState::Listen | TcpState::Closed)
            } else {
                false
            }
        });

        let idx = match slot_idx {
            Some(i) => i,
            None => {
                // Check for a listener (listeners work for both IPv4 and IPv6)
                if seg.flags & SYN != 0 && seg.flags & ACK == 0 {
                    let listener_idx = {
                        use crate::net::types::IpAddr::V6;
                        super::own::listener_for(table, V6(dst_ip6), seg.dst_port, V6(src_ip6), seg.src_port)
                    };

                    if let Some(lid) = listener_idx {
                        let cfg = stack.config();
                        let local_ip6 = if dst_ip6.is_loopback() {
                            dst_ip6
                        } else if dst_ip6.is_link_local() {
                            cfg.ipv6_link_local
                        } else {
                            cfg.ipv6_addr
                        };

                        let mut new_slot = None;
                        for (i, slot) in table.iter_mut().enumerate() {
                            if slot.is_none() {
                                let mut tcb =
                                    Tcb::new_v6(local_ip6, seg.dst_port, src_ip6, seg.src_port);
                                tcb.state = TcpState::SynReceived;
                                tcb.rcv_irs = seg.seq;
                                tcb.rcv_nxt = seg.seq.wrapping_add(1);
                                tcb.snd_nxt = tcb.snd_iss.wrapping_add(1);
                                tcb.parent_listener = Some(lid as u16);
                                tcb.last_send_tick = crate::arch::hal::timer_current_ticks();
                                tcb.learn_mss(seg.peer_mss);
                                if let Some(shift) = seg.wscale {
                                    tcb.snd_wnd_shift = shift;
                                    tcb.rcv_wnd_shift = OUR_WINDOW_SHIFT;
                                    tcb.sack.allowed = seg.sack_permitted;
                                }
                                *slot = Some(tcb);
                                new_slot = Some(i);
                                break;
                            }
                        }

                        if let Some(ns) = new_slot {
                            if let Some(tcb) = table[ns].as_ref() {
                                let iss = tcb.snd_iss;
                                let rcv_nxt = tcb.rcv_nxt;
                                let use_wscale = tcb.rcv_wnd_shift > 0;
                                let sack = tcb.sack.allowed;
                                let lip6 = tcb.local_ip6;
                                let rip6 = tcb.remote_ip6;
                                let lp = tcb.local_port;
                                let rp = tcb.remote_port;
                                drop(conns);
                                if use_wscale {
                                    send_syn_segment_v6(stack,
                                        lip6,
                                        lp,
                                        rip6,
                                        rp,
                                        iss,
                                        rcv_nxt,
                                        SYN | ACK,
                                        sack,
                                    );
                                } else {
                                    send_segment_v6(stack,
                                        lip6,
                                        lp,
                                        rip6,
                                        rp,
                                        iss,
                                        rcv_nxt,
                                        SYN | ACK,
                                        65535,
                                        &[],
                                    );
                                }
                                return;
                            }
                        }
                    } else if src_ip6.is_loopback() && dst_ip6.is_loopback() && seg.flags & RST == 0 {
                        // A missing local IPv6 listener must fail promptly, even
                        // when a dual-stack client is polling both families.
                        drop(conns);
                        let next = seg.seq.wrapping_add(1)
                            .wrapping_add(seg.payload.len() as u32)
                            .wrapping_add(u32::from(seg.flags & FIN != 0));
                        send_segment_v6(stack, dst_ip6, seg.dst_port, src_ip6,
                            seg.src_port, 0, next, RST | ACK, 0, &[]);
                    }
                }
                return;
            }
        };

        // RST handling
        if seg.flags & RST != 0 {
            if let Some(tcb) = table[idx].as_mut() {
                tcb.reset_received = true;
                tcb.state = TcpState::Closed;
                wake_tid = tcb.waiting_tid;
                tcb.waiting_tid = 0;
            }
            remove_slot_hash(stack, table, idx);
            drop(conns);
            notify(Source::Tcp(idx as u32));
            if wake_tid != 0 {
                crate::task::scheduler::try_wake_thread(wake_tid);
            }
            return;
        }

        let state = match table[idx].as_ref() {
            Some(tcb) => tcb.state,
            None => {
                drop(conns);
                return;
            }
        };

        let match_result = if state == TcpState::SynReceived {
            handle_syn_received(idx, &seg, table, &mut wake_listener_tid, &mut accepts)
        } else {
            let tcb = match table[idx].as_mut() {
                Some(t) => t,
                None => {
                    drop(conns);
                    return;
                }
            };
            match tcb.state {
                TcpState::SynSent => handle_syn_sent(tcb, &seg),
                TcpState::Established => handle_established(tcb, &seg),
                TcpState::FinWait1
                | TcpState::FinWait2
                | TcpState::CloseWait
                | TcpState::LastAck
                | TcpState::TimeWait => {
                    // Reuse the same state-machine logic — the DeferredSend will use
                    // IPv4 zero addresses, but we intercept below
                    handle_fin_states(tcb, &seg)
                }
                _ => None,
            }
        };

        if table[idx]
            .as_ref()
            .map(|tcb| tcb.state == TcpState::Closed)
            .unwrap_or(false)
        {
            remove_slot_hash(stack, table, idx);
        }

        // Collect wake TID
        if let Some(tcb) = table[idx].as_mut() {
            if super::stream::ready(tcb, crate::arch::hal::timer_current_ticks()) {
                pending = Some((idx as u32, tcb.stream.key));
            }
            if super::sack::pending(tcb) {
                repeat = Some((idx, tcb.snd_iss));
            }
            if match_result.is_some() {
                sack = super::sack::report(tcb, seg.seq);
            }
            changed = Some(idx as u32);
            if tcb.waiting_tid != 0 {
                wake_tid = tcb.waiting_tid;
                tcb.waiting_tid = 0;
            }
        }

        // Convert DeferredSend to IPv6 tuple
        match match_result {
            Some(ds) => {
                // For IPv6 connections, use IPv6 addresses from the TCB
                if let Some(tcb) = table[idx].as_ref() {
                    if tcb.is_ipv6 {
                        Some((
                            tcb.local_ip6,
                            ds.local_port,
                            tcb.remote_ip6,
                            ds.remote_port,
                            ds.seq,
                            ds.ack_num,
                            ds.flags,
                            ds.window,
                        ))
                    } else {
                        // Shouldn't happen for IPv6 input path
                        None
                    }
                } else {
                    None
                }
            }
            None => None,
        }
    };

    if wake_tid != 0 {
        if !crate::task::scheduler::try_wake_thread(wake_tid) {
            crate::task::scheduler::try_wake_thread(wake_tid);
        }
    }
    for id in changed.into_iter().chain(accepts) {
        notify(Source::Tcp(id));
    }
    if wake_listener_tid != 0 {
        if !crate::task::scheduler::try_wake_thread(wake_listener_tid) {
            crate::task::scheduler::try_wake_thread(wake_listener_tid);
        }
    }

    if let Some((lip6, lp, rip6, rp, seq, ack, flags, window)) = deferred_v6 {
        if flags == ACK && !sack.as_slice().is_empty() {
            use crate::net::types::IpAddr::V6;
            super::sack::acknowledge(
                stack, (V6(lip6), lp, V6(rip6), rp), seq, ack, window, &sack);
        } else {
            send_segment_v6(stack, lip6, lp, rip6, rp, seq, ack, flags, window, &[]);
        }
    }
    if let Some((id, iss)) = repeat {
        super::sack::repeat(stack, id, iss);
    }
    if let Some((id, key)) = pending {
        super::stream::pump_in(stack, id, key);
    }
}

/// Handle FIN-related states (FinWait1, FinWait2, CloseWait, LastAck, TimeWait).
/// Extracted to share between IPv4 and IPv6 input paths.
fn handle_fin_states(tcb: &mut Tcb, seg: &TcpSegment) -> Option<DeferredSend> {
    let now = crate::arch::hal::timer_current_ticks();
    match tcb.state {
        TcpState::FinWait1 => {
            if seg.flags & ACK != 0 {
                if is_seq_gte(seg.ack, tcb.snd_nxt) {
                    tcb.snd_una = seg.ack;
                    tcb.state = TcpState::FinWait2;
                }
            }
            let data_ack = accept_data_deferred(tcb, seg);
            if seg.flags & FIN != 0 {
                if fin_is_next(tcb, seg) {
                    tcb.rcv_nxt = tcb.rcv_nxt.wrapping_add(1);
                    tcb.fin_received = true;
                    tcb.state = TcpState::TimeWait;
                    tcb.time_wait_start = now;
                    tcb.release_buffers();
                    Some(ack_current(tcb))
                } else {
                    Some(ack_current(tcb))
                }
            } else {
                data_ack
            }
        }
        TcpState::FinWait2 => {
            let data_ack = accept_data_deferred(tcb, seg);
            if seg.flags & FIN != 0 {
                if fin_is_next(tcb, seg) {
                    tcb.rcv_nxt = tcb.rcv_nxt.wrapping_add(1);
                    tcb.fin_received = true;
                    tcb.state = TcpState::TimeWait;
                    tcb.time_wait_start = now;
                    tcb.release_buffers();
                    Some(ack_current(tcb))
                } else {
                    Some(ack_current(tcb))
                }
            } else {
                data_ack
            }
        }
        TcpState::CloseWait => {
            handle_data_ack(tcb, seg);
            None
        }
        TcpState::LastAck => {
            if seg.flags & ACK != 0 {
                if is_seq_gte(seg.ack, tcb.snd_nxt) {
                    tcb.state = TcpState::Closed;
                }
            }
            None
        }
        TcpState::TimeWait => {
            if seg.flags & FIN != 0 {
                tcb.time_wait_start = now;
                Some(DeferredSend {
                    local_ip: tcb.local_ip,
                    local_port: tcb.local_port,
                    remote_ip: tcb.remote_ip,
                    remote_port: tcb.remote_port,
                    seq: tcb.snd_nxt,
                    ack_num: tcb.rcv_nxt,
                    flags: ACK,
                    window: tcb.advertised_window(),
                })
            } else {
                None
            }
        }
        _ => None,
    }
}
