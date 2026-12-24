//! ICMPv6 (Internet Control Message Protocol for IPv6) — echo request/reply
//! and Neighbor Discovery Protocol messages (RFC 4443, RFC 4861).

use super::checksum;
use super::ipv6::Ipv6Packet;
use super::types::{Ipv6Addr, MacAddr};
use alloc::vec::Vec;

// ── ICMPv6 message types ────────────────────────────────────────────

/// Destination Unreachable.
pub const ICMPV6_DEST_UNREACHABLE: u8 = 1;
/// Packet Too Big.
pub const ICMPV6_PACKET_TOO_BIG: u8 = 2;
/// Time Exceeded.
pub const ICMPV6_TIME_EXCEEDED: u8 = 3;
/// Echo Request (ping).
pub const ICMPV6_ECHO_REQUEST: u8 = 128;
/// Echo Reply (pong).
pub const ICMPV6_ECHO_REPLY: u8 = 129;

// ── NDP message types (RFC 4861) ────────────────────────────────────

/// Router Solicitation.
pub const ICMPV6_ROUTER_SOLICITATION: u8 = 133;
/// Router Advertisement.
pub const ICMPV6_ROUTER_ADVERTISEMENT: u8 = 134;
/// Neighbor Solicitation.
pub const ICMPV6_NEIGHBOR_SOLICITATION: u8 = 135;
/// Neighbor Advertisement.
pub const ICMPV6_NEIGHBOR_ADVERTISEMENT: u8 = 136;

// ── NDP option types ────────────────────────────────────────────────

/// Source Link-Layer Address option.
const NDP_OPT_SOURCE_LLA: u8 = 1;
/// Target Link-Layer Address option.
const NDP_OPT_TARGET_LLA: u8 = 2;
/// Prefix Information option.
const NDP_OPT_PREFIX_INFO: u8 = 3;

// ── Ping reply storage ──────────────────────────────────────────────

pub(super) struct Ping6Reply {
    src: Ipv6Addr,
    seq: u16,
    hop_limit: u8,
    data_len: usize,
    tick: u32,
}

/// Send an ICMPv6 echo request (ping6).
fn send_echo_request(
    stack: &super::namespace::NetworkNamespace,
    dst: Ipv6Addr,
    seq: u16,
    data: &[u8],
) -> bool {
    let cfg = stack.config();
    let src = if dst.is_loopback() {
        Ipv6Addr::LOOPBACK
    } else if dst.is_link_local() {
        cfg.ipv6_link_local
    } else if !cfg.ipv6_addr.is_unspecified() {
        cfg.ipv6_addr
    } else {
        cfg.ipv6_link_local
    };

    if src.is_unspecified() {
        return false;
    }

    let mut icmp = Vec::with_capacity(8 + data.len());
    icmp.push(ICMPV6_ECHO_REQUEST); // Type
    icmp.push(0); // Code
    icmp.push(0);
    icmp.push(0); // Checksum placeholder
    icmp.push(0);
    icmp.push(1); // Identifier (1)
    icmp.push((seq >> 8) as u8); // Sequence (big-endian)
    icmp.push((seq & 0xFF) as u8);
    icmp.extend_from_slice(data);

    // Compute ICMPv6 checksum (mandatory, uses IPv6 pseudo-header)
    compute_icmpv6_checksum(&mut icmp, &src, &dst);

    super::ipv6::send_ipv6_in(stack, dst, super::ipv6::PROTO_ICMPV6, &icmp)
}

/// Ping6 with timeout. Returns Some((rtt_ticks, hop_limit)) on success.
pub fn ping6(target: Ipv6Addr, seq: u16, timeout_ticks: u32) -> Option<(u32, u8)> {
    let stack = &*super::namespace::current();
    {
        let mut replies = stack.ping6.lock();
        replies.retain(|r| r.seq != seq);
    }

    let payload = b"anyOS ping6";
    let start = crate::arch::hal::timer_current_ticks();

    if !send_echo_request(stack, target, seq, payload) {
        return None;
    }

    loop {
        super::poll();
        {
            let mut replies = stack.ping6.lock();
            if let Some(idx) = replies.iter().position(|r| r.src == target && r.seq == seq) {
                let reply = replies.remove(idx);
                let rtt = reply.tick.wrapping_sub(start);
                return Some((rtt, reply.hop_limit));
            }
        }
        let now = crate::arch::hal::timer_current_ticks();
        if now.wrapping_sub(start) >= timeout_ticks {
            return None;
        }
        super::wait_for_poll_progress();
    }
}

/// Handle an incoming ICMPv6 packet.
pub fn handle_icmpv6(stack: &super::namespace::NetworkNamespace, pkt: &Ipv6Packet<'_>) {
    let data = pkt.payload;
    if data.len() < 4 {
        return;
    }

    if !checksum::valid_v6(&pkt.src.0, &pkt.dst.0, 58, data) { return; }
    if matches!(data[0], 133..=137) {
        if stack.id() != 0 || pkt.interface != 1 || pkt.hop_limit != 255 || data[1] != 0 { return; }
        if data[0] == 134 && !pkt.src.is_link_local() { return; }
        if matches!(data[0], 135 | 136) && (data.len() < 24 || data[8] == 0xff || data[8..24] == [0; 16]) { return; }
        if data[0] == 136 && (pkt.src.is_unspecified() || (pkt.dst.is_multicast() && data[4] & 0x40 != 0)) { return; }
    }
    if matches!(data[0], 128 | 129) && data[1] != 0 { return; }
    record_trace6(stack,pkt);
    let icmp_type = data[0];
    let _code = data[1];

    match icmp_type {
        ICMPV6_ECHO_REQUEST => {
            if data.len() < 8 {
                return;
            }
            // Build echo reply
            let cfg = stack.config();
            let src = if pkt.dst.is_multicast() {
                cfg.ipv6_link_local
            } else {
                pkt.dst
            };
            let mut reply = Vec::from(data);
            reply[0] = ICMPV6_ECHO_REPLY;
            reply[2] = 0;
            reply[3] = 0; // Clear checksum
            compute_icmpv6_checksum(&mut reply, &src, &pkt.src);
            super::ipv6::send_ipv6_from(stack, Some(src), pkt.src, super::ipv6::PROTO_ICMPV6, &reply, 64);
        }
        // Destination unreachable (1) and packet too big (2). The quoted packet is one of ours.
        1 | 2 if data.len() >= 56 && data[14] == super::ipv6::PROTO_TCP => {
            use super::types::IpAddr;
            let address = |at: usize| {
                let mut ip = [0u8; 16];
                ip.copy_from_slice(&data[at..at + 16]);
                IpAddr::V6(Ipv6Addr(ip))
            };
            if icmp_type == 1 {
                use super::tcp::ConnectFailure::*;
                // Codes of RFC 4443, meanings as in Linux.
                let failure = match data[1] {
                    0 => NetUnreachable,
                    1 | 5 | 6 => Prohibited,
                    4 => Refused,
                    _ => HostUnreachable,
                };
                super::tcp::stream::unreachable(stack, address(16), address(32), &data[48..], failure);
            } else {
                let mtu = u32::from_be_bytes([data[4], data[5], data[6], data[7]]) as usize;
                super::tcp::stream::too_big(stack, address(16), address(32), &data[48..], mtu);
            }
        }
        ICMPV6_ECHO_REPLY => {
            // Traceroute identifiers belong only to its private pending queue.
            if data.len() >= 8 && u16::from_be_bytes([data[4],data[5]]) != 1 { return; }
            if data.len() < 8 {
                return;
            }
            let seq = ((data[6] as u16) << 8) | data[7] as u16;
            let tick = crate::arch::hal::timer_current_ticks();
            let mut replies = stack.ping6.lock();
            replies.push(Ping6Reply {
                src: pkt.src,
                seq,
                hop_limit: pkt.hop_limit,
                data_len: data.len() - 8,
                tick,
            });
            if replies.len() > 64 {
                replies.remove(0);
            }
        }
        ICMPV6_NEIGHBOR_SOLICITATION => {
            super::ndp::handle_neighbor_solicitation(pkt);
        }
        ICMPV6_NEIGHBOR_ADVERTISEMENT => {
            super::ndp::handle_neighbor_advertisement(pkt);
        }
        ICMPV6_ROUTER_ADVERTISEMENT => {
            super::ndp::handle_router_advertisement(pkt);
        }
        _ => {}
    }
}

/// Compute and set the ICMPv6 checksum field (bytes 2-3).
/// ICMPv6 checksum is mandatory and includes the IPv6 pseudo-header.
pub fn compute_icmpv6_checksum(icmp: &mut [u8], src: &Ipv6Addr, dst: &Ipv6Addr) {
    // Clear checksum field
    if icmp.len() < 4 {
        return;
    }
    icmp[2] = 0;
    icmp[3] = 0;

    let pseudo_sum = checksum::pseudo_header_checksum_v6(
        src.as_bytes(),
        dst.as_bytes(),
        super::ipv6::PROTO_ICMPV6,
        icmp.len() as u32,
    );

    let mut sum = pseudo_sum;
    let mut i = 0;
    while i + 1 < icmp.len() {
        sum += ((icmp[i] as u32) << 8) | (icmp[i + 1] as u32);
        i += 2;
    }
    if i < icmp.len() {
        sum += (icmp[i] as u32) << 8;
    }
    while sum >> 16 != 0 {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    let cksum = !(sum as u16);
    icmp[2] = (cksum >> 8) as u8;
    icmp[3] = (cksum & 0xFF) as u8;
}

// Traceroute results never enter the public ping reply queue.
struct Trace6Pending {
    id:u16, sequence:u16, owner:u32, uid:u16, namespace:u32,
    source:Ipv6Addr, target:Ipv6Addr, started:u32,
    answer:Option<(Ipv6Addr,u8,u32)>,
}
static TRACE6: crate::sync::spinlock::Spinlock<Vec<Trace6Pending>> = crate::sync::spinlock::Spinlock::new(Vec::new());

pub fn trace_probe(target:Ipv6Addr, hop:u8, sequence:u16, timeout_ticks:u32) -> Result<(Ipv6Addr,u8,u32),super::icmp::TraceError> {
    let stack=super::namespace::current();
    let cfg=stack.config();
    let source=if target.is_loopback(){Ipv6Addr::LOOPBACK}else if target.is_link_local(){cfg.ipv6_link_local}else{cfg.ipv6_addr};
    if source.is_unspecified() || hop==0 {return Err(super::icmp::TraceError::Failed);}
    let owner=crate::task::scheduler::current_tid();
    let uid=crate::task::scheduler::current_thread_uid();
    let started=crate::arch::hal::timer_current_ticks();
    let hz=crate::arch::hal::timer_frequency_hz().max(1);
    if super::osfp::rate_take(uid,super::osfp::CLASS_TRACE,1,40,200,hz as u32)==0{return Err(super::icmp::TraceError::Throttled);}
    let _permit=super::icmp::TracePermit::acquire(uid).ok_or(super::icmp::TraceError::Throttled)?;
    let id={
        let mut pending=TRACE6.lock();
        pending.retain(|p| started.wrapping_sub(p.started) as u64 <= hz*12);
        if pending.len()>=32 || pending.iter().filter(|p|p.uid==uid).count()>=if uid==0{16}else{4} {return Err(super::icmp::TraceError::Throttled);}
        let mut id;
        loop {let mut bytes=[0;2]; crate::random::fill_random(&mut bytes); id=u16::from_le_bytes(bytes);if id!=1 && !pending.iter().any(|p|p.id==id){break;}}
        pending.push(Trace6Pending{id,sequence,owner,uid,namespace:stack.id(),source,target,started,answer:None});id
    };
    let mut message=alloc::vec![128,0,0,0];message.extend_from_slice(&id.to_be_bytes());message.extend_from_slice(&sequence.to_be_bytes());message.extend_from_slice(b"anyOS IPv6 traceroute");
    compute_icmpv6_checksum(&mut message,&source,&target);
    let result=if !super::ipv6::send_ipv6_hop(&stack,target,58,&message,hop){Err(super::icmp::TraceError::Failed)}else{loop{
        super::poll();
        let answer=TRACE6.lock().iter().find(|p|p.id==id && p.owner==owner && p.namespace==stack.id()).and_then(|p|p.answer);
        if let Some(a)=answer{break Ok(a);}
        if crate::arch::hal::timer_current_ticks().wrapping_sub(started)>=timeout_ticks{break Err(super::icmp::TraceError::Timeout);}
        super::wait_for_poll_progress();
    }};
    TRACE6.lock().retain(|p|!(p.id==id && p.owner==owner));result
}

fn record_trace6(stack:&super::namespace::NetworkNamespace,pkt:&Ipv6Packet<'_>) {
    let Some(reply)=super::trace6_wire::decode(pkt.payload) else{return};
    let mut pending=TRACE6.lock();
    let Some(p)=pending.iter_mut().find(|p|p.id==reply.id && p.sequence==reply.sequence && p.namespace==stack.id() && p.source==pkt.dst)else{return};
    if reply.kind==0 && p.target!=pkt.src{return;}
    if reply.source.map(|a|a!=p.source.0).unwrap_or(false)||reply.target.map(|a|a!=p.target.0).unwrap_or(false){return;}
    if p.answer.is_none(){p.answer=Some((pkt.src,reply.kind,crate::arch::hal::timer_current_ticks().wrapping_sub(p.started)));}
}
