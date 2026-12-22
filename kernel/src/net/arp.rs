//! ARP (Address Resolution Protocol) -- resolves IPv4 addresses to MAC addresses.
//! Maintains a cache table and supports both request/reply handling.

use super::{ethernet, links};
use super::types::{Ipv4Addr, MacAddr};
use crate::sync::spinlock::Spinlock;
use alloc::collections::BTreeMap;

const ARP_HW_ETHERNET: u16 = 1;
const ARP_PROTO_IPV4: u16 = 0x0800;
const ARP_OP_REQUEST: u16 = 1;
const ARP_OP_REPLY: u16 = 2;

// ARP table: maps IP (as u32) -> (MAC, tick when learned)
static ARP_TABLE: Spinlock<Option<BTreeMap<u32, (MacAddr, u32)>>> = Spinlock::new(None);

fn table() -> &'static Spinlock<Option<BTreeMap<u32, (MacAddr, u32)>>> {
    &ARP_TABLE
}

/// Initialize the ARP table. Must be called before any ARP operations.
pub fn init() {
    let mut t = ARP_TABLE.lock();
    *t = Some(BTreeMap::new());
}

/// Hand over the known neighbours when the adapter changes its role.
pub(super) fn take() -> super::links::Neighbors {
    ARP_TABLE.lock().take().unwrap_or_default()
}
pub(super) fn restore(neighbors: super::links::Neighbors) {
    *ARP_TABLE.lock() = Some(neighbors);
}

/// Look up a MAC for the given IP. Returns None if not cached.
pub fn lookup(ip: Ipv4Addr) -> Option<MacAddr> {
    let t = table().lock();
    t.as_ref()
        .and_then(|map| map.get(&ip.to_u32()).map(|(mac, _)| *mac))
}

/// Insert an entry into the ARP table
pub fn insert(ip: Ipv4Addr, mac: MacAddr) {
    let mut t = table().lock();
    if let Some(map) = t.as_mut() {
        let ticks = crate::arch::hal::timer_current_ticks();
        map.insert(ip.to_u32(), (mac, ticks));
    }
    drop(t);
    if super::namespace::INITIAL.ipv4_forwarding() {
        super::forward::resolved(ip, mac);
    }
}

/// Get all ARP table entries
pub fn entries() -> alloc::vec::Vec<(Ipv4Addr, MacAddr)> {
    let t = table().lock();
    let mut result = alloc::vec::Vec::new();
    if let Some(map) = t.as_ref() {
        for (&ip_u32, &(mac, _)) in map.iter() {
            result.push((Ipv4Addr::from_u32(ip_u32), mac));
        }
    }
    result
}

/// Get all ARP entries with the ticks elapsed since each was last refreshed.
/// Every ARP packet from a host refreshes its entry, so a small age means the
/// host answered recently (used by the network scanner after a sweep).
pub fn entries_with_age() -> alloc::vec::Vec<(Ipv4Addr, MacAddr, u32)> {
    let now = crate::arch::hal::timer_current_ticks();
    let t = table().lock();
    let mut result = alloc::vec::Vec::new();
    if let Some(map) = t.as_ref() {
        for (&ip_u32, &(mac, tick)) in map.iter() {
            result.push((Ipv4Addr::from_u32(ip_u32), mac, now.wrapping_sub(tick)));
        }
    }
    result
}

/// Broadcast ARP requests for `count` consecutive addresses starting at
/// `start`. Only addresses inside the local subnet (excluding our own) are
/// probed. Does not wait for replies. Returns the number of requests sent.
pub fn sweep(start: Ipv4Addr, count: u32) -> u32 {
    let (cfg, _, generation) = super::physical_config_identity();
    if cfg.ip == Ipv4Addr::ZERO {
        return 0;
    }
    let mut sent = 0;
    let base = start.to_u32();
    for i in 0..count {
        let ip = Ipv4Addr::from_u32(base.wrapping_add(i));
        if ip == cfg.ip || !cfg.is_local(ip) {
            continue;
        }
        if !request_generation(ip, generation) {
            break;
        }
        sent += 1;
    }
    sent
}

/// Send an ARP request for the given IP
pub fn request(target_ip: Ipv4Addr) {
    request_generation(target_ip, super::physical_generation());
}

fn request_generation(target_ip: Ipv4Addr, generation: u64) -> bool {
    let Some(cfg) = links::config(generation) else { return false };
    let mut packet = [0u8; 28]; // ARP packet is 28 bytes

    // Hardware type: Ethernet
    packet[0] = 0;
    packet[1] = 1;
    // Protocol type: IPv4
    packet[2] = 0x08;
    packet[3] = 0x00;
    // Hardware addr len: 6
    packet[4] = 6;
    // Protocol addr len: 4
    packet[5] = 4;
    // Operation: request
    packet[6] = 0;
    packet[7] = 1;
    // Sender MAC
    packet[8..14].copy_from_slice(&cfg.mac.0);
    // Sender IP
    packet[14..18].copy_from_slice(&cfg.ip.0);
    // Target MAC: 00:00:00:00:00:00 (unknown)
    packet[18..24].copy_from_slice(&[0; 6]);
    // Target IP
    packet[24..28].copy_from_slice(&target_ip.0);

    ethernet::send_frame_generation(
        MacAddr::BROADCAST,
        ethernet::ETHERTYPE_ARP,
        &packet,
        generation,
    )
}

/// Resolve an IP to MAC address, with timeout. Sends ARP request if needed.
pub fn resolve(ip: Ipv4Addr, timeout_ticks: u32, generation: u64) -> Option<MacAddr> {
    if !links::alive(generation) {
        return None;
    }
    // Check cache first
    if let Some(mac) = links::neighbor(generation, ip) {
        return Some(mac);
    }

    // Broadcast address resolves to broadcast MAC
    if ip == Ipv4Addr::BROADCAST {
        return Some(MacAddr::BROADCAST);
    }

    // Send ARP request
    if !request_generation(ip, generation) {
        return None;
    }

    let start = crate::arch::hal::timer_current_ticks();
    loop {
        // Poll for incoming packets
        // Resolution also runs from NIC ingress. Poll only hardware
        // without looking up the interrupted task's network stack.
        super::poll_rx();
        if !links::alive(generation) {
            return None;
        }

        if let Some(mac) = links::neighbor(generation, ip) {
            return Some(mac);
        }

        let now = crate::arch::hal::timer_current_ticks();
        if now.wrapping_sub(start) >= timeout_ticks {
            return None;
        }

        super::wait_for_poll_progress();
    }
}

/// Handle an ARP packet that came in at the preferred adapter, or at the one
/// with this hardware address.
pub(super) fn handle_arp(data: &[u8], at: Option<[u8; 6]>) {
    if data.len() < 28 {
        return;
    }

    let hw_type = ((data[0] as u16) << 8) | data[1] as u16;
    let proto = ((data[2] as u16) << 8) | data[3] as u16;
    let op = ((data[6] as u16) << 8) | data[7] as u16;

    if hw_type != ARP_HW_ETHERNET || proto != ARP_PROTO_IPV4 {
        return;
    }

    let sender_mac = MacAddr([data[8], data[9], data[10], data[11], data[12], data[13]]);
    let sender_ip = Ipv4Addr([data[14], data[15], data[16], data[17]]);
    let target_ip = Ipv4Addr([data[24], data[25], data[26], data[27]]);

    // Always learn the sender
    let (cfg, generation) = match at {
        None => {
            insert(sender_ip, sender_mac);
            let (cfg, _, generation) = super::physical_config_identity();
            (cfg, generation)
        }
        Some(at) => match links::learn(at, sender_ip, sender_mac) {
            Some(link) => link,
            None => return,
        },
    };

    match op {
        ARP_OP_REQUEST => {
            // If they're asking for our IP, reply
            if target_ip == cfg.ip && cfg.ip != Ipv4Addr::ZERO {
                let mut reply = [0u8; 28];
                reply[0] = 0;
                reply[1] = 1; // HW type
                reply[2] = 0x08;
                reply[3] = 0; // Proto type
                reply[4] = 6;
                reply[5] = 4; // Lengths
                reply[6] = 0;
                reply[7] = 2; // Op: reply
                reply[8..14].copy_from_slice(&cfg.mac.0); // Sender MAC (us)
                reply[14..18].copy_from_slice(&cfg.ip.0); // Sender IP (us)
                reply[18..24].copy_from_slice(&sender_mac.0); // Target MAC
                reply[24..28].copy_from_slice(&sender_ip.0); // Target IP

                ethernet::send_frame_generation(
                    sender_mac,
                    ethernet::ETHERTYPE_ARP,
                    &reply,
                    generation,
                );
            }
        }
        ARP_OP_REPLY => {
            // Already inserted above
        }
        _ => {}
    }
}
