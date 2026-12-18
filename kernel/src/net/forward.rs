//! IPv4 transit on the primary Ethernet link. No blocking ARP lookup or
//! synchronous receive polling is allowed in the network receive path.
use super::{
    arp, checksum, ethernet,
    ipv4::{self, Ipv4Packet},
    namespace,
    types::{Ipv4Addr, MacAddr, NetConfig},
};
use crate::sync::spinlock::Spinlock;
use alloc::vec::Vec;

const MTU: usize = 1500;
const MAX_PENDING: usize = 32;

struct Pending {
    next: Ipv4Addr,
    local: Ipv4Addr,
    sender: MacAddr,
    when: u32,
    packet: Vec<u8>,
}
static PENDING: Spinlock<Vec<Pending>> = Spinlock::new(Vec::new());

fn usable(mac: MacAddr) -> bool {
    mac != MacAddr::ZERO && mac.0[0] & 1 == 0
}

fn unicast(ip: Ipv4Addr, cfg: &NetConfig) -> bool {
    let hosts = !cfg.mask.to_u32();
    let host = ip.to_u32() & hosts;
    !matches!(ip.0[0], 0 | 127 | 224..)
        && !ip.0.starts_with(&[169, 254])
        && ip != cfg.ip
        && (!cfg.is_local(ip) || hosts <= 1 || (host != 0 && host != hosts))
}

fn next_hop(cfg: &NetConfig, dst: Ipv4Addr) -> Option<Ipv4Addr> {
    let hop = if cfg.is_local(dst) { dst } else { cfg.gateway };
    (cfg.is_local(hop) && unicast(hop, cfg)).then_some(hop)
}

fn emit(cfg: &NetConfig, packet: &Pending, mac: MacAddr) {
    if mac != cfg.mac
        && mac != packet.sender
        && usable(mac)
        && cfg.ip == packet.local
        && namespace::INITIAL.ipv4_forwarding()
    {
        ethernet::send_frame(mac, ethernet::ETHERTYPE_IPV4, &packet.packet);
    }
}

fn expired(when: u32, now: u32) -> bool {
    now.wrapping_sub(when) > crate::arch::hal::timer_frequency_hz() as u32 * 2
}

pub(super) fn clear() {
    PENDING.lock().clear();
}

/// Called after the ARP lock has been released. Recheck the route since
/// interface settings or forwarding may have changed during resolution.
pub(super) fn resolved(ip: Ipv4Addr, mac: MacAddr) {
    let now = crate::arch::hal::timer_current_ticks();
    loop {
        let pending = {
            let mut queue = PENDING.lock();
            let Some(i) = queue.iter().position(|p| p.next == ip) else {
                break;
            };
            queue.swap_remove(i)
        };
        if expired(pending.when, now) {
            continue;
        }
        let cfg = namespace::INITIAL.config();
        if let Some(pkt) = ipv4::parse(&pending.packet) {
            if next_hop(&cfg, pkt.dst) == Some(ip) {
                emit(&cfg, &pending, mac);
            }
        }
    }
}

fn error(cfg: &NetConfig, pkt: &Ipv4Packet, data: &[u8], sender: MacAddr, reason: (u8, u8)) {
    // No errors in response to ICMP errors or non-initial fragments.
    if (u16::from_be_bytes([data[6], data[7]]) & 0x1fff) != 0
        || (pkt.protocol == ipv4::PROTO_ICMP
            && !matches!(pkt.payload.first(), Some(0 | 8 | 13 | 14)))
    {
        return;
    }
    let quote = data.len().min(pkt.header_len + 8);
    let mut msg = alloc::vec![0; 8 + quote];
    msg[0] = reason.0;
    msg[1] = reason.1;
    if reason == (3, 4) {
        msg[6..8].copy_from_slice(&(MTU as u16).to_be_bytes());
    }
    msg[8..].copy_from_slice(&data[..quote]);
    let sum = checksum::internet_checksum(&msg);
    msg[2..4].copy_from_slice(&sum.to_be_bytes());
    ipv4::send_ipv4_raw(cfg.ip, pkt.src, sender, ipv4::PROTO_ICMP, &msg);
}

pub(super) fn receive(cfg: &NetConfig, pkt: &Ipv4Packet, data: &[u8], src: MacAddr, dst: MacAddr) {
    if dst != cfg.mac
        || !usable(dst)
        || !usable(src)
        || src == dst
        || cfg.ip == Ipv4Addr::ZERO
        || cfg.mask == Ipv4Addr::ZERO
        || !unicast(pkt.src, cfg)
        || !unicast(pkt.dst, cfg)
        || pkt.header_len != 20
    {
        return;
    }
    if pkt.ttl <= 1 {
        return error(cfg, pkt, data, src, (11, 0));
    }
    let Some(next) = next_hop(cfg, pkt.dst) else {
        return error(cfg, pkt, data, src, (3, 0));
    };
    if data.len() > MTU {
        if data[6] & 0x40 != 0 {
            error(cfg, pkt, data, src, (3, 4));
        }
        return;
    }
    let mut packet = data.to_vec();
    packet[8] -= 1;
    packet[10..12].fill(0);
    let sum = checksum::internet_checksum(&packet[..pkt.header_len]);
    packet[10..12].copy_from_slice(&sum.to_be_bytes());
    let now = crate::arch::hal::timer_current_ticks();
    let pending = Pending {
        next,
        local: cfg.ip,
        sender: src,
        when: now,
        packet,
    };
    if let Some(mac) = arp::lookup(next) {
        return emit(cfg, &pending, mac);
    }
    let probe = {
        let mut queue = PENDING.lock();
        queue.retain(|p| !expired(p.when, now));
        if queue.len() >= MAX_PENDING {
            return;
        }
        let probe = !queue.iter().any(|p| p.next == next);
        queue.push(pending);
        probe
    };
    // A reply may have raced the first lookup.
    if let Some(mac) = arp::lookup(next) {
        resolved(next, mac);
    } else if probe {
        arp::request(next);
    }
}
