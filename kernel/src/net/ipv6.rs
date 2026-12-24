//! IPv6 packet handling: build and parse IPv6 headers, route outgoing packets.
//! Performs next-hop resolution via NDP before handing frames to the Ethernet layer.

use crate::net::namespace::{self, NetworkNamespace};
use super::ethernet;
use super::types::{Ipv6Addr, MacAddr};
use alloc::vec::Vec;

/// IPv6 fixed header length (40 bytes).
const IPV6_HEADER_LEN: usize = 40;
/// ICMPv6 next-header value.
pub const PROTO_ICMPV6: u8 = 58;
/// TCP next-header value (same as IPv4 protocol number).
pub const PROTO_TCP: u8 = 6;
/// UDP next-header value (same as IPv4 protocol number).
pub const PROTO_UDP: u8 = 17;

/// A parsed IPv6 packet with a reference to its payload.
#[derive(Debug)]
pub struct Ipv6Packet<'a> {
    pub interface: u32,
    pub src: Ipv6Addr,
    pub dst: Ipv6Addr,
    pub next_header: u8,
    pub hop_limit: u8,
    pub payload: &'a [u8],
    pub payload_len: u16,
}

/// Parse an IPv6 packet from raw bytes.
pub fn parse(data: &[u8]) -> Option<Ipv6Packet<'_>> {
    if data.len() < IPV6_HEADER_LEN {
        return None;
    }

    let version = data[0] >> 4;
    if version != 6 {
        return None;
    }

    let payload_len = ((data[4] as u16) << 8) | data[5] as u16;
    let next_header = data[6];
    let hop_limit = data[7];

    let mut src = [0u8; 16];
    let mut dst = [0u8; 16];
    src.copy_from_slice(&data[8..24]);
    dst.copy_from_slice(&data[24..40]);

    let total_len = IPV6_HEADER_LEN + payload_len as usize;
    if data.len() < total_len {
        return None;
    }

    let payload = &data[IPV6_HEADER_LEN..total_len];

    Some(Ipv6Packet {
        interface: 0,
        src: Ipv6Addr(src),
        dst: Ipv6Addr(dst),
        next_header,
        hop_limit,
        payload,
        payload_len,
    })
}

/// Only the initial stack owns a link with NDP neighbors.
pub(super) fn send_ndp_from(src: Ipv6Addr, dst: Ipv6Addr, payload: &[u8], generation: u64) -> bool {
    send_ipv6_from_generation(&namespace::INITIAL, Some(src), dst, PROTO_ICMPV6, payload, 255, generation)
}

pub(super) fn send_ipv6_in(stack: &NetworkNamespace, dst: Ipv6Addr, next_header: u8, payload: &[u8]) -> bool {
    send_ipv6_hop(stack,dst,next_header,payload,64)
}

pub(super) fn send_ipv6_hop(stack: &NetworkNamespace, dst: Ipv6Addr, next_header: u8, payload: &[u8], hop:u8) -> bool {
    send_ipv6_from(stack, None, dst, next_header, payload, hop)
}

/// Keep the wire source consistent with transport pseudo-header checksums.
pub(super) fn send_ipv6_from(stack: &NetworkNamespace, source: Option<Ipv6Addr>, dst: Ipv6Addr, next_header: u8, payload: &[u8], hop: u8) -> bool {
    send_ipv6_from_generation(stack, source, dst, next_header, payload, hop, super::physical_generation())
}

fn send_ipv6_from_generation(stack: &NetworkNamespace, source: Option<Ipv6Addr>, dst: Ipv6Addr, next_header: u8, payload: &[u8], hop: u8, generation: u64) -> bool {
    if stack.id() != 0 && !dst.is_loopback() { return false; }
    if stack.id() == 0 && super::physical_generation() != generation { return false; }
    let cfg = stack.config();

    // Determine source address
    if let Some(src) = source {
        if src.is_unspecified() || !(src == cfg.ipv6_link_local || src == cfg.ipv6_addr || (src.is_loopback() && dst.is_loopback())) { return false; }
    }
    let src_ip = if let Some(src) = source { src } else if dst.is_loopback() {
        // ::1 remains reachable without a configured interface.
        Ipv6Addr::LOOPBACK
    } else if dst.is_link_local() || dst.is_multicast() {
        cfg.ipv6_link_local
    } else if !cfg.ipv6_addr.is_unspecified() {
        cfg.ipv6_addr
    } else {
        cfg.ipv6_link_local
    };

    if src_ip.is_unspecified() {
        return false; // No IPv6 address configured
    }

    // Loopback shortcut: ::1 or own address
    let is_loopback = dst.is_loopback()
        || (dst == cfg.ipv6_link_local && !cfg.ipv6_link_local.is_unspecified())
        || (dst == cfg.ipv6_addr && !cfg.ipv6_addr.is_unspecified());

    if is_loopback {
        if !stack.loopback_up() { return false; }
        let lo_src = if let Some(src) = source { src } else if dst.is_loopback() {
            Ipv6Addr::LOOPBACK
        } else {
            dst
        };
        let packet = build_packet(lo_src, dst, next_header, hop, payload);
        handle_ipv6_in(stack, &packet);
        return true;
    }

    let payload_len = payload.len();
    if payload_len > 65535 {
        return false;
    }
    // MTU check (1500 ethernet - 40 IPv6 header = 1460 max payload)
    if IPV6_HEADER_LEN + payload_len > 1500 {
        return false;
    }

    let packet = build_packet(src_ip, dst, next_header, hop, payload);

    let Some(dst_mac) = neighbor(&cfg, dst, generation) else { return false };
    ethernet::send_frame_generation(dst_mac, ethernet::ETHERTYPE_IPV6, &packet, generation)
}

/// Hardware address of the next station on the way to `dst`.
pub(super) fn neighbor(cfg: &super::types::NetConfig, dst: Ipv6Addr, generation: u64) -> Option<super::types::MacAddr> {
    if dst.is_multicast() {
        return Some(dst.multicast_mac());
    }
    let next_hop = if dst.is_link_local() || cfg.is_local_v6(dst) || cfg.ipv6_gateway.is_unspecified() {
        dst // Without a router everything counts as local
    } else {
        cfg.ipv6_gateway
    };
    let mac = super::ndp::resolve(next_hop, 200, generation);
    if mac.is_none() {
        crate::serial_verbose_println!("  IPv6: NDP resolve failed for {}", next_hop);
    }
    mac
}

/// Build an IPv6 packet (header + payload).
fn build_packet(
    src: Ipv6Addr,
    dst: Ipv6Addr,
    next_header: u8,
    hop_limit: u8,
    payload: &[u8],
) -> Vec<u8> {
    let payload_len = payload.len() as u16;
    let total = IPV6_HEADER_LEN + payload.len();
    let mut packet = Vec::with_capacity(total);

    // Version (6), Traffic Class (0), Flow Label (0)
    packet.push(0x60); // version=6, TC high bits=0
    packet.push(0x00); // TC low bits + flow label high
    packet.push(0x00); // flow label
    packet.push(0x00); // flow label low

    // Payload length (big-endian)
    packet.push((payload_len >> 8) as u8);
    packet.push((payload_len & 0xFF) as u8);

    // Next header
    packet.push(next_header);

    // Hop limit
    packet.push(hop_limit);

    // Source address (16 bytes)
    packet.extend_from_slice(&src.0);

    // Destination address (16 bytes)
    packet.extend_from_slice(&dst.0);

    // Payload
    packet.extend_from_slice(payload);

    packet
}

/// Handle an incoming IPv6 packet.
pub fn handle_ipv6(data: &[u8]) {
    handle_ipv6_on(&namespace::INITIAL, data, 1)
}

fn handle_ipv6_in(stack: &NetworkNamespace, data: &[u8]) {
    handle_ipv6_on(stack, data, 2)
}
fn handle_ipv6_on(stack: &NetworkNamespace, data: &[u8], interface: u32) {
    let mut pkt = match parse(data) {
        Some(p) => p,
        None => return,
    };

    if pkt.dst.is_unspecified() || pkt.src.is_multicast()
        || (interface != 2 && (pkt.src.is_loopback() || pkt.dst.is_loopback()))
        || (pkt.src.is_unspecified() && !(pkt.next_header == PROTO_ICMPV6 && pkt.payload.first() == Some(&135)))
    { return; }
    pkt.interface = interface;
    // Check if this packet is addressed to us
    let cfg = stack.config();
    let for_us = pkt.dst.is_multicast()
        || pkt.dst.is_loopback()
        || pkt.dst == cfg.ipv6_link_local
        || pkt.dst == cfg.ipv6_addr
        // Solicited-node multicast for our link-local
        || (!cfg.ipv6_link_local.is_unspecified()
            && pkt.dst == cfg.ipv6_link_local.solicited_node_multicast())
        // Solicited-node multicast for our global
        || (!cfg.ipv6_addr.is_unspecified()
            && pkt.dst == cfg.ipv6_addr.solicited_node_multicast());

    if !for_us {
        return;
    }

    match pkt.next_header {
        PROTO_ICMPV6 => super::icmpv6::handle_icmpv6(stack, &pkt),
        PROTO_TCP => super::tcp::handle_tcp_v6(stack, &pkt),
        PROTO_UDP => super::udp::handle_udp_v6(stack, &pkt),
        _ => {}
    }
}
