//! Ethernet frame handling: parse incoming frames and build outgoing ones.

use super::types::MacAddr;
use alloc::vec::Vec;

/// EtherType value for ARP frames.
pub const ETHERTYPE_ARP: u16 = 0x0806;
/// EtherType value for IPv4 frames.
pub const ETHERTYPE_IPV4: u16 = 0x0800;
/// EtherType value for IPv6 frames.
pub const ETHERTYPE_IPV6: u16 = 0x86DD;

const ETH_HEADER_LEN: usize = 14;

/// A parsed Ethernet frame with references into the original packet buffer.
pub struct EthFrame<'a> {
    pub dst: MacAddr,
    pub src: MacAddr,
    pub ethertype: u16,
    pub payload: &'a [u8],
}

/// Parse raw bytes into an Ethernet frame. Returns `None` if too short.
pub fn parse(data: &[u8]) -> Option<EthFrame<'_>> {
    if data.len() < ETH_HEADER_LEN {
        return None;
    }

    let dst = MacAddr([data[0], data[1], data[2], data[3], data[4], data[5]]);
    let src = MacAddr([data[6], data[7], data[8], data[9], data[10], data[11]]);
    let ethertype = ((data[12] as u16) << 8) | (data[13] as u16);
    let payload = &data[ETH_HEADER_LEN..];

    Some(EthFrame {
        dst,
        src,
        ethertype,
        payload,
    })
}

/// Build an Ethernet frame: dst + src + ethertype + payload.
/// Uses a pre-sized Vec with direct header writes to avoid per-byte pushes.
pub fn build_frame(dst: MacAddr, src: MacAddr, ethertype: u16, payload: &[u8]) -> Vec<u8> {
    let total = (ETH_HEADER_LEN + payload.len()).max(60);
    let mut frame = alloc::vec![0u8; total];
    // Write header directly (14 bytes) — no push/extend overhead
    frame[0..6].copy_from_slice(&dst.0);
    frame[6..12].copy_from_slice(&src.0);
    frame[12] = (ethertype >> 8) as u8;
    frame[13] = (ethertype & 0xFF) as u8;
    // Copy payload after header (remaining bytes already zero = padding)
    frame[ETH_HEADER_LEN..ETH_HEADER_LEN + payload.len()].copy_from_slice(payload);
    frame
}

/// Dispatch a frame of the preferred adapter to its protocol handler.
pub fn handle_frame(data: &[u8]) {
    handle_frame_at(data, None);
}
/// Dispatch a frame of the preferred adapter, or of the one with this
/// hardware address. The others speak IPv4 only.
pub(super) fn handle_frame_at(data: &[u8], at: Option<[u8; 6]>) {
    super::record_rx_frame(data.len());
    super::trace::record_frame(super::trace::DIR_RX, data);
    let frame = match parse(data) {
        Some(f) => f,
        None => return,
    };

    match frame.ethertype {
        ETHERTYPE_ARP => super::arp::handle_arp(frame.payload, at),
        ETHERTYPE_IPV4 => super::ipv4::handle_ipv4(frame.payload, frame.src, frame.dst, at),
        ETHERTYPE_IPV6 if at.is_none() => super::ipv6::handle_ipv6(frame.payload),
        _ => {}
    }
}

/// Send a raw Ethernet frame.
pub fn send_frame(dst: MacAddr, ethertype: u16, payload: &[u8]) -> bool {
    let generation = super::physical_generation();
    send_frame_generation(dst, ethertype, payload, generation)
}

pub(super) fn send_frame_generation(
    dst: MacAddr,
    ethertype: u16,
    payload: &[u8],
    generation: u64,
) -> bool {
    let Some(our_mac) = super::links::config(generation).map(|cfg| cfg.mac) else { return false };
    let frame = build_frame(dst, our_mac, ethertype, payload);
    super::trace::record_frame(super::trace::DIR_TX, &frame);
    // Use the registered network driver (E1000, VirtIO Net, etc.)
    #[cfg(target_arch = "x86_64")]
    let ok = if generation == super::physical_generation() {
        crate::drivers::network::transmit_generation(&frame, generation)
    } else {
        crate::drivers::network::transmit_from(our_mac.0, &frame)
    };
    #[cfg(not(target_arch = "x86_64"))]
    let ok = crate::drivers::network::transmit(&frame);
    if ok {
        super::record_tx_frame(frame.len());
    } else {
        #[cfg(target_arch = "x86_64")]
        super::health::NOT_SENT.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    }
    ok
}
