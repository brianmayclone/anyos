//! Bursts that the network adapter cuts into segments itself.
//!
//! TCP hands over up to [`MOST`] bytes behind one set of headers. The adapter
//! repeats the headers for each segment, counts the sequence number on and
//! computes the checksums. That saves the work per packet: headers, address
//! lookup, buffers, locks and the notice to the device. When the adapter
//! cannot do it, [`super::tcp::send::send_burst`] cuts the burst.
use super::types::{IpAddr, MacAddr};
use super::{checksum, ethernet};
use crate::net::namespace::NetworkNamespace;

/// The length field of IPv4 counts the headers too.
pub(crate) const MOST: usize = 65535 - 60;
pub(crate) const ETHERNET: usize = 14;

/// Whether the preferred adapter cuts bursts. Ask without holding a lock of TCP.
pub(crate) fn supported(stack: &NetworkNamespace) -> bool {
    #[cfg(target_arch = "x86_64")]
    return stack.id() == 0 && crate::drivers::network::cuts_bursts();
    #[cfg(not(target_arch = "x86_64"))]
    {
        let _ = stack;
        false
    }
}

/// Send a burst. `tcp` is a header without options and without a checksum.
pub(super) fn send(
    stack: &NetworkNamespace,
    local: IpAddr,
    remote: IpAddr,
    tcp: &[u8; 20],
    payload: &[u8],
    mss: usize,
) -> bool {
    if stack.id() != 0 || payload.len() > MOST || mss == 0 || mss > u16::MAX as usize {
        return false;
    }
    let (link, generation) = match (local, remote) {
        (IpAddr::V4(local), IpAddr::V4(remote)) => {
            let (cfg, generation) = super::links::route(remote, Some(local));
            // The way back to ourselves has no adapter.
            if cfg.ip != local || remote.0[0] == 127 || remote == cfg.ip || super::links::own(remote) {
                return false;
            }
            (super::ipv4::neighbor(&cfg, remote, generation), generation)
        }
        (IpAddr::V6(local), IpAddr::V6(remote)) => {
            let cfg = stack.config();
            if remote.is_loopback() || remote == cfg.ipv6_addr || remote == cfg.ipv6_link_local
                || !(local == cfg.ipv6_addr || local == cfg.ipv6_link_local)
            {
                return false;
            }
            let generation = super::physical_generation();
            (super::ipv6::neighbor(&cfg, remote, generation), generation)
        }
        _ => return false,
    };
    if generation != super::physical_generation() {
        return false;
    }
    let (Some(to), Some(from)) = (link, super::links::config(generation).map(|cfg| cfg.mac)) else {
        return false;
    };
    let mut headers = [0u8; ETHERNET + 40 + 20];
    let Some(length) = build(&mut headers, (from, to), local, remote, tcp, payload.len()) else {
        return false;
    };
    let headers = &headers[..length];
    super::trace::record_frame(super::trace::DIR_TX, headers);
    #[cfg(target_arch = "x86_64")]
    let sent = crate::drivers::network::transmit_burst(headers, payload, mss as u16, generation);
    #[cfg(not(target_arch = "x86_64"))]
    let sent = false;
    if sent {
        super::record_tx_frame(headers.len() + payload.len());
    }
    sent
}

/// Write the headers. The checksum of TCP holds the sum over the addresses and
/// the protocol, not the length and not inverted: what adapters start from.
fn build(
    out: &mut [u8; ETHERNET + 60],
    link: (MacAddr, MacAddr),
    local: IpAddr,
    remote: IpAddr,
    tcp: &[u8; 20],
    payload: usize,
) -> Option<usize> {
    out[..6].copy_from_slice(&link.1 .0);
    out[6..12].copy_from_slice(&link.0 .0);
    let (kind, sum, ip) = match (local, remote) {
        (IpAddr::V4(local), IpAddr::V4(remote)) => {
            static ID: core::sync::atomic::AtomicU16 = core::sync::atomic::AtomicU16::new(0x4000);
            let id = ID.fetch_add(64, core::sync::atomic::Ordering::Relaxed);
            let head = &mut out[ETHERNET..ETHERNET + 20];
            head[0] = 0x45;
            head[2..4].copy_from_slice(&((40 + payload) as u16).to_be_bytes());
            head[4..6].copy_from_slice(&id.to_be_bytes());
            head[6] = 0x40;
            head[8] = 64;
            head[9] = super::ipv4::PROTO_TCP;
            head[12..16].copy_from_slice(&local.0);
            head[16..20].copy_from_slice(&remote.0);
            let check = checksum::internet_checksum(head);
            head[10..12].copy_from_slice(&check.to_be_bytes());
            let sum = checksum::pseudo_header_checksum(
                local.as_bytes(), remote.as_bytes(), super::ipv4::PROTO_TCP, 0);
            (ethernet::ETHERTYPE_IPV4, sum, 20)
        }
        (IpAddr::V6(local), IpAddr::V6(remote)) => {
            let head = &mut out[ETHERNET..ETHERNET + 40];
            head[0] = 0x60;
            head[4..6].copy_from_slice(&((20 + payload) as u16).to_be_bytes());
            head[6] = super::ipv6::PROTO_TCP;
            head[7] = 64;
            head[8..24].copy_from_slice(local.as_bytes());
            head[24..40].copy_from_slice(remote.as_bytes());
            let sum = checksum::pseudo_header_checksum_v6(
                local.as_bytes(), remote.as_bytes(), super::ipv6::PROTO_TCP, 0);
            (ethernet::ETHERTYPE_IPV6, sum, 40)
        }
        _ => return None,
    };
    out[12..14].copy_from_slice(&kind.to_be_bytes());
    let at = ETHERNET + ip;
    out[at..at + 20].copy_from_slice(tcp);
    out[at + 16..at + 18].copy_from_slice(&checksum::fold(sum).to_be_bytes());
    Some(at + 20)
}

/// What a driver needs to know about the headers of a burst.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Layout {
    pub ipv6: bool,
    /// Where the TCP header starts.
    pub tcp: usize,
}

pub(crate) fn layout(headers: &[u8]) -> Option<Layout> {
    let (ipv6, tcp) = match (headers.get(12..14)?, headers.len()) {
        ([0x08, 0x00], 54) => (false, 34),
        ([0x86, 0xDD], 74) => (true, 54),
        _ => return None,
    };
    Some(Layout { ipv6, tcp })
}

/// KUnit hook: cut a burst the way an adapter does and check every segment
/// with the functions that check received ones. Returns the segments' lengths.
#[cfg(feature = "kunit")]
pub(crate) fn kunit_cut(v6: bool, payload: &[u8], mss: usize) -> Option<alloc::vec::Vec<usize>> {
    use super::types::{Ipv4Addr, Ipv6Addr};
    let (local, remote) = if v6 {
        let mut a = [0u8; 16];
        (a[0], a[15]) = (0xfd, 1);
        let mut b = a;
        b[15] = 2;
        (IpAddr::V6(Ipv6Addr(a)), IpAddr::V6(Ipv6Addr(b)))
    } else {
        (IpAddr::V4(Ipv4Addr([10, 0, 2, 15])), IpAddr::V4(Ipv4Addr([10, 0, 2, 2])))
    };
    let mut tcp = [0u8; 20];
    tcp[4..8].copy_from_slice(&(u32::MAX - 1000).to_be_bytes());
    (tcp[12], tcp[13]) = (0x50, 0x10);
    let mut headers = [0u8; ETHERNET + 60];
    let macs = (MacAddr([2, 0, 0, 0, 0, 1]), MacAddr([2, 0, 0, 0, 0, 2]));
    let length = build(&mut headers, macs, local, remote, &tcp, payload.len())?;
    let headers = &headers[..length];
    let layout = layout(headers)?;
    let mut lengths = alloc::vec::Vec::new();
    for (n, part) in payload.chunks(mss).enumerate() {
        let mut frame = headers.to_vec();
        frame.extend_from_slice(part);
        let size = (frame.len() - layout.tcp) as u16;
        let seq = (u32::MAX - 1000).wrapping_add((n * mss) as u32);
        frame[layout.tcp + 4..layout.tcp + 8].copy_from_slice(&seq.to_be_bytes());
        // Add the length to the sum, then sum up everything.
        let start = u16::from_be_bytes([frame[layout.tcp + 16], frame[layout.tcp + 17]]);
        frame[layout.tcp + 16..layout.tcp + 18].fill(0);
        let check = super::tcp::tcb::tcp_checksum(start as u32 + size as u32, &frame[layout.tcp..]);
        frame[layout.tcp + 16..layout.tcp + 18].copy_from_slice(&check.to_be_bytes());
        let seen = if v6 {
            let packet = super::ipv6::Ipv6Packet {
                interface: 0,
                payload_len: size,
                src: match local { IpAddr::V6(a) => a, _ => return None },
                dst: match remote { IpAddr::V6(a) => a, _ => return None },
                next_header: 6,
                hop_limit: 64,
                payload: &frame[layout.tcp..],
            };
            super::tcp::tcb::parse_tcp_v6(&packet)?
        } else {
            let total = (frame.len() - ETHERNET) as u16;
            frame[16..18].copy_from_slice(&total.to_be_bytes());
            frame[24..26].fill(0);
            let check = checksum::internet_checksum(&frame[14..34]);
            frame[24..26].copy_from_slice(&check.to_be_bytes());
            super::tcp::tcb::parse_tcp(&super::ipv4::parse(&frame[14..])?)?
        };
        if seen.seq != seq || seen.payload != part {
            return None;
        }
        lengths.push(part.len());
    }
    Some(lengths)
}
