//! IPv4 packet handling: build and parse IPv4 headers, route outgoing packets.
//! Performs next-hop resolution via ARP before handing frames to the Ethernet layer.

use crate::net::namespace::{self, NetworkNamespace};
use super::checksum;
use super::{ethernet, links};
use super::types::{Ipv4Addr, MacAddr};
use alloc::vec::Vec;

const IPV4_HEADER_LEN: usize = 20;
/// IP protocol number for ICMP.
pub const PROTO_ICMP: u8 = 1;
/// IP protocol number for UDP.
pub const PROTO_UDP: u8 = 17;
/// IP protocol number for TCP.
pub const PROTO_TCP: u8 = 6;

/// A parsed IPv4 packet with a reference to its payload.
#[derive(Debug)]
pub struct Ipv4Packet<'a> {
    pub src: Ipv4Addr,
    pub dst: Ipv4Addr,
    pub protocol: u8,
    pub ttl: u8,
    pub payload: &'a [u8],
    pub total_len: u16,
    pub header_len: usize,
    /// Don't Fragment flag of the IP header.
    pub df: bool,
    /// IP identification field.
    pub id: u16,
}

/// Parse an IPv4 packet
pub fn parse(data: &[u8]) -> Option<Ipv4Packet<'_>> {
    if data.len() < IPV4_HEADER_LEN {
        return None;
    }

    let version = data[0] >> 4;
    if version != 4 {
        return None;
    }

    let ihl = (data[0] & 0x0F) as usize;
    let header_len = ihl * 4;
    if header_len < IPV4_HEADER_LEN || data.len() < header_len {
        return None;
    }

    let total_len = ((data[2] as u16) << 8) | data[3] as u16;
    if (total_len as usize) < header_len {
        return None;
    }
    if (total_len as usize) > data.len() {
        return None;
    }
    if checksum::internet_checksum(&data[..header_len]) != 0 {
        return None;
    }

    let ttl = data[8];
    let protocol = data[9];
    let src = Ipv4Addr([data[12], data[13], data[14], data[15]]);
    let dst = Ipv4Addr([data[16], data[17], data[18], data[19]]);

    let payload = &data[header_len..(total_len as usize)];

    Some(Ipv4Packet {
        src,
        dst,
        protocol,
        ttl,
        payload,
        total_len,
        header_len,
        df: data[6] & 0x40 != 0,
        id: u16::from_be_bytes([data[4], data[5]]),
    })
}

/// Build and send an IPv4 packet
pub(super) fn send_ipv4_in(stack: &NetworkNamespace, dst: Ipv4Addr, protocol: u8, payload: &[u8]) -> bool {
    send_ipv4_with_ttl(stack, None, dst, protocol, payload, None)
}
/// Send from a certain own address, through the adapter that has it.
pub(super) fn send_ipv4_from(
    stack: &NetworkNamespace,
    src: Ipv4Addr,
    dst: Ipv4Addr,
    protocol: u8,
    payload: &[u8],
) -> bool {
    send_ipv4_with_ttl(stack, Some(src), dst, protocol, payload, None)
}
/// Own address that packets to this target carry
pub(super) fn source(stack: &NetworkNamespace, dst: Ipv4Addr) -> Ipv4Addr {
    if stack.id() != 0 {
        return stack.config().ip;
    }
    if links::own(dst) { dst } else { links::route(dst, None).0.ip }
}
/// Own address that a packet was sent to. A broadcast has none.
pub(super) fn answer_from(stack: &NetworkNamespace, src: Ipv4Addr, dst: Ipv4Addr) -> Ipv4Addr {
    if dst.0[0] == 127 || dst == stack.config().ip || links::own(dst) {
        dst
    } else {
        source(stack, src)
    }
}

/// Build and send an IPv4 packet. `ttl` overrides the default hop limit
/// for remote destinations (used by traceroute probes).
pub(super) fn send_ipv4_with_ttl(
    stack: &NetworkNamespace,
    src: Option<Ipv4Addr>,
    dst: Ipv4Addr,
    protocol: u8,
    payload: &[u8],
    ttl: Option<u8>,
) -> bool {
    if stack.id() != 0 && dst.0[0] != 127 { return false; }
    let (cfg, generation) = if stack.id() == 0 {
        links::route(dst, src)
    } else {
        (stack.config(), super::physical_generation())
    };

    // Loopback shortcut: 127.x.x.x or own IP — feed directly back into the IP stack.
    let own = (dst == cfg.ip && cfg.ip != Ipv4Addr::ZERO)
        || stack.id() == 0 && (links::own(dst) || dst == stack.config().ip && dst != Ipv4Addr::ZERO);
    let is_loopback = dst.0[0] == 127 || own;

    if is_loopback {
        if !stack.loopback_up() { return false; }
        let src_ip = if dst.0[0] == 127 {
            // A server at 127.0.1.1 answers from there, or its client
            // does not recognize the answer.
            src.filter(|ip| ip.0[0] == 127).unwrap_or(Ipv4Addr([127, 0, 0, 1]))
        } else {
            src.unwrap_or(dst)
        };
        return deliver(stack, src_ip, dst, protocol, payload);
    }
    let broadcast = is_broadcast(&cfg, dst);
    // Programs on this computer hear a broadcast as well.
    let heard = broadcast
        && protocol == PROTO_UDP
        && stack.loopback_up()
        && deliver(stack, if cfg.ip == Ipv4Addr::ZERO { Ipv4Addr([127, 0, 0, 1]) } else { cfg.ip }, dst, protocol, payload);
    let total_len = IPV4_HEADER_LEN + payload.len();
    if total_len > 1500 {
        return heard;
    }

    // Build IPv4 header
    let mut header = [0u8; IPV4_HEADER_LEN];
    header[0] = 0x45; // Version 4, IHL 5
    header[1] = 0; // DSCP/ECN
    header[2] = (total_len >> 8) as u8;
    header[3] = (total_len & 0xFF) as u8;
    // Identification (static counter)
    static mut IP_ID: u16 = 0;
    let id = unsafe {
        IP_ID += 1;
        IP_ID
    };
    header[4] = (id >> 8) as u8;
    header[5] = (id & 0xFF) as u8;
    header[6] = 0x40; // Don't Fragment flag
    header[7] = 0;
    // Discovery stays on the local link. mDNS responders expect 255.
    header[8] = match (ttl, protocol, dst.0) {
        (Some(t), _, _) => t.max(1),
        (None, PROTO_UDP, [224, 0, 0, 251]) => 255,
        (None, PROTO_UDP, [239, 255, 255, 250]) => 1,
        _ => 64,
    };
    header[9] = protocol;
    // Checksum = 0 initially
    header[10] = 0;
    header[11] = 0;
    // Source IP
    header[12..16].copy_from_slice(&cfg.ip.0);
    // Destination IP
    header[16..20].copy_from_slice(&dst.0);

    // Compute header checksum
    let cksum = checksum::internet_checksum(&header);
    header[10] = (cksum >> 8) as u8;
    header[11] = (cksum & 0xFF) as u8;

    // Build full packet
    let mut packet = Vec::with_capacity(total_len);
    packet.extend_from_slice(&header);
    packet.extend_from_slice(payload);

    let Some(dst_mac) = neighbor(&cfg, dst, generation) else { return heard };
    ethernet::send_frame_generation(dst_mac, ethernet::ETHERTYPE_IPV4, &packet, generation) || heard
}

/// Everyone on the local network: 255.255.255.255 or the last address of it.
fn is_broadcast(cfg: &super::types::NetConfig, dst: Ipv4Addr) -> bool {
    dst == Ipv4Addr::BROADCAST
        || cfg.ip != Ipv4Addr::ZERO
            && cfg.mask.to_u32().count_ones() < 31
            && cfg.is_local(dst)
            && dst.is_broadcast_for(cfg.mask)
}

/// Hand a packet to the sockets of this computer.
fn deliver(stack: &NetworkNamespace, src: Ipv4Addr, dst: Ipv4Addr, protocol: u8, payload: &[u8]) -> bool {
    let total_len = IPV4_HEADER_LEN + payload.len();
    if total_len > 65535 {
        return false;
    }
    let mut header = [0u8; IPV4_HEADER_LEN];
    header[0] = 0x45;
    header[2] = (total_len >> 8) as u8;
    header[3] = (total_len & 0xFF) as u8;
    header[8] = 64; // TTL
    header[9] = protocol;
    header[12..16].copy_from_slice(&src.0);
    header[16..20].copy_from_slice(&dst.0);
    let cksum = checksum::internet_checksum(&header);
    header[10] = (cksum >> 8) as u8;
    header[11] = (cksum & 0xFF) as u8;
    let mut packet = Vec::with_capacity(total_len);
    packet.extend_from_slice(&header);
    packet.extend_from_slice(payload);
    handle_ipv4_in(stack, &packet, None);
    true
}

/// Hardware address of the next station on the way to `dst`.
pub(super) fn neighbor(cfg: &super::types::NetConfig, dst: Ipv4Addr, generation: u64) -> Option<MacAddr> {
    let next_hop = if cfg.is_local(dst) || dst == Ipv4Addr::BROADCAST || dst.is_multicast() {
        dst
    } else {
        cfg.gateway
    };

    if is_broadcast(cfg, dst) {
        return Some(MacAddr::BROADCAST);
    }
    if dst.is_multicast() {
        return Some(MacAddr::from_multicast_ip(dst));
    }
    let mac = super::arp::resolve(next_hop, 200, generation);
    if mac.is_none() {
        crate::serial_verbose_println!("  IPv4: ARP resolve failed for {}", next_hop);
    }
    mac
}

/// Build and send an IPv4 packet with a specific source IP (for DHCP before config)
pub(super) fn send_ipv4_raw(
    src_ip: Ipv4Addr,
    dst_ip: Ipv4Addr,
    dst_mac: MacAddr,
    protocol: u8,
    payload: &[u8],
) -> bool {
    send_ipv4_raw_generation(src_ip, dst_ip, dst_mac, protocol, payload, super::physical_generation())
}

pub(super) fn send_ipv4_raw_generation(
    src_ip: Ipv4Addr,
    dst_ip: Ipv4Addr,
    dst_mac: MacAddr,
    protocol: u8,
    payload: &[u8],
    generation: u64,
) -> bool {
    let total_len = IPV4_HEADER_LEN + payload.len();
    if total_len > 1500 {
        return false;
    }

    let mut header = [0u8; IPV4_HEADER_LEN];
    header[0] = 0x45;
    header[2] = (total_len >> 8) as u8;
    header[3] = (total_len & 0xFF) as u8;
    static RAW_IP_ID: core::sync::atomic::AtomicU16 = core::sync::atomic::AtomicU16::new(0x1000);
    let id = RAW_IP_ID.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    header[4] = (id >> 8) as u8;
    header[5] = (id & 0xFF) as u8;
    header[6] = 0x40;
    header[8] = 64;
    header[9] = protocol;
    header[12..16].copy_from_slice(&src_ip.0);
    header[16..20].copy_from_slice(&dst_ip.0);

    let cksum = checksum::internet_checksum(&header);
    header[10] = (cksum >> 8) as u8;
    header[11] = (cksum & 0xFF) as u8;

    let mut packet = Vec::with_capacity(total_len);
    packet.extend_from_slice(&header);
    packet.extend_from_slice(payload);

    ethernet::send_frame_generation(dst_mac, ethernet::ETHERTYPE_IPV4, &packet, generation)
}

/// Handle an incoming IPv4 packet
pub(super) fn handle_ipv4(data: &[u8], src: MacAddr, dst: MacAddr, at: Option<[u8; 6]>) {
    handle_ipv4_in(&namespace::INITIAL, data, Some((src, dst, at)))
}

fn handle_ipv4_in(stack: &NetworkNamespace, data: &[u8], link: Option<(MacAddr, MacAddr, Option<[u8; 6]>)>) {
    let pkt = match parse(data) {
        Some(p) => p,
        None => return,
    };

    if let Some((src, dst, at)) = link {
        // Never feed transit unicast into local transport sockets. DHCP
        // replies can arrive before the assigned address is configured.
        if pkt.dst.0[0] == 127 { return; }
        let cfg = match at {
            None => stack.config(),
            Some(mac) => match links::of(mac) {
                Some(cfg) => cfg,
                None => return,
            },
        };
        let broadcast = cfg.ip.to_u32() | !cfg.mask.to_u32();
        let dhcp = pkt.protocol == PROTO_UDP && pkt.payload.starts_with(&[0, 67, 0, 68]);
        if pkt.dst != cfg.ip && pkt.dst != Ipv4Addr::BROADCAST && pkt.dst.to_u32() != broadcast
            && !(224..=239).contains(&pkt.dst.0[0]) && !dhcp
        {
            if at.is_none() && stack.ipv4_forwarding() {
                super::forward::receive(&cfg, &pkt, &data[..pkt.total_len as usize], src, dst);
            }
            return;
        }
    }

    match pkt.protocol {
        PROTO_ICMP => super::icmp::handle_icmp(stack, &pkt),
        PROTO_TCP => super::tcp::handle_tcp(stack, &pkt),
        PROTO_UDP => super::udp::handle_udp(stack, &pkt, link.is_none()),
        _ => {}
    }
}
