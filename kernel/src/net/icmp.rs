//! ICMP (Internet Control Message Protocol) -- handles echo request/reply (ping).
//! Responds to incoming pings and provides a blocking `ping()` API with timeout.

use super::checksum;
use super::ipv4::Ipv4Packet;
use super::types::Ipv4Addr;
use alloc::vec::Vec;

const ICMP_ECHO_REPLY: u8 = 0;
const ICMP_ECHO_REQUEST: u8 = 8;

/// Store for received ping replies
pub(super) struct PingReply {
    src: Ipv4Addr,
    seq: u16,
    ttl: u8,
    data_len: usize,
    tick: u32,
}

/// Send an ICMP echo request (ping)
fn send_echo_request(
    stack: &super::namespace::NetworkNamespace,
    dst: Ipv4Addr,
    seq: u16,
    data: &[u8],
) -> bool {
    let mut icmp = Vec::with_capacity(8 + data.len());
    icmp.push(ICMP_ECHO_REQUEST); // Type
    icmp.push(0); // Code
    icmp.push(0);
    icmp.push(0); // Checksum (placeholder)
    icmp.push(0);
    icmp.push(1); // Identifier (1)
    icmp.push((seq >> 8) as u8); // Sequence (big-endian)
    icmp.push((seq & 0xFF) as u8);
    icmp.extend_from_slice(data);

    // Compute checksum
    let cksum = checksum::internet_checksum(&icmp);
    icmp[2] = (cksum >> 8) as u8;
    icmp[3] = (cksum & 0xFF) as u8;

    super::ipv4::send_ipv4_in(stack, dst, super::ipv4::PROTO_ICMP, &icmp)
}

/// Ping a target with a sequence number and wait for reply.
/// Returns Some(rtt_in_ticks) on success, None on timeout.
pub fn ping(target: Ipv4Addr, seq: u16, timeout_ticks: u32) -> Option<(u32, u8)> {
    let stack = &*super::namespace::current();
    // Clear old replies for this seq
    {
        let mut replies = stack.ping.lock();
        replies.retain(|r| r.seq != seq);
    }

    let payload = b"anyOS ping";
    let start = crate::arch::hal::timer_current_ticks();

    if !send_echo_request(stack, target, seq, payload) {
        return None;
    }

    loop {
        super::poll();

        {
            let mut replies = stack.ping.lock();
            if let Some(idx) = replies.iter().position(|r| r.src == target && r.seq == seq) {
                let reply = replies.remove(idx);
                let rtt = reply.tick.wrapping_sub(start);
                return Some((rtt, reply.ttl));
            }
        }

        let now = crate::arch::hal::timer_current_ticks();
        if now.wrapping_sub(start) >= timeout_ticks {
            return None;
        }

        super::wait_for_poll_progress();
    }
}

/// Handle an incoming ICMP packet
pub fn handle_icmp(stack: &super::namespace::NetworkNamespace, pkt: &Ipv4Packet<'_>) {
    let data = pkt.payload;
    if data.len() < 8 {
        return;
    }

    let icmp_type = data[0];
    let _code = data[1];

    match icmp_type {
        ICMP_ECHO_REQUEST => {
            // Build echo reply
            let mut reply = Vec::from(data);
            reply[0] = ICMP_ECHO_REPLY;
            reply[2] = 0;
            reply[3] = 0; // Clear checksum
            let cksum = checksum::internet_checksum(&reply);
            reply[2] = (cksum >> 8) as u8;
            reply[3] = (cksum & 0xFF) as u8;

            super::ipv4::send_ipv4_in(stack, pkt.src, super::ipv4::PROTO_ICMP, &reply);
        }
        ICMP_ECHO_REPLY => {
            let id = u16::from_be_bytes([data[4], data[5]]);
            // Identifier 1 is reserved for the native synchronous API.
            if id != 1 {
                if stack.id() != 0 && data[1] == 0 && data.len() <= 1480
                    && checksum::internet_checksum(data) == 0 {
                    let mut endpoints = stack.echoes.lock();
                    if let Some(ep) = endpoints.iter_mut().find(|ep| ep.id == id) {
                        if ep.replies.len() < 8 {
                            ep.replies.push_back((pkt.src, data.to_vec()));
                        }
                    }
                }
                return;
            }
            let seq = ((data[6] as u16) << 8) | data[7] as u16;
            let tick = crate::arch::hal::timer_current_ticks();

            let mut replies = stack.ping.lock();
            replies.push(PingReply {
                src: pkt.src,
                seq,
                ttl: pkt.ttl,
                data_len: data.len() - 8,
                tick,
            });
            // Keep list bounded
            if replies.len() > 64 {
                replies.remove(0);
            }
        }
        _ => {}
    }
}

/// Datagram echo sockets are local to the network namespace. The native
/// ping client has its own reply queue and cannot consume these datagrams.
pub(super) struct EchoEndpoint {
    id: u16,
    replies: alloc::collections::VecDeque<(Ipv4Addr, Vec<u8>)>,
}

impl super::namespace::NetworkNamespace {
    pub(crate) fn ping_groups(&self) -> (u32, u32) {
        let pair = self.echo_range.load(core::sync::atomic::Ordering::Acquire);
        ((pair >> 32) as u32, pair as u32)
    }

    pub(crate) fn set_ping_groups(&self, first: u32, last: u32) {
        if self.id() == 0 { return; }
        let pair = if first <= last { ((first as u64) << 32) | last as u64 } else { 1 << 32 };
        self.echo_range.store(pair, core::sync::atomic::Ordering::Release);
    }

    pub(crate) fn open_echo(&self, gid: u32) -> Option<u16> {
        let (first, last) = self.ping_groups();
        if self.id() == 0 || !(first..=last).contains(&gid) { return None; }
        let mut endpoints = self.echoes.lock();
        let id = (2..=u16::MAX).find(|n| !endpoints.iter().any(|e| e.id == *n))?;
        endpoints.push(EchoEndpoint {id, replies: alloc::collections::VecDeque::new()});
        Some(id)
    }

    pub(crate) fn close_echo(&self, id: u16) {
        self.echoes.lock().retain(|ep| ep.id != id);
    }

    pub(crate) fn send_echo(&self, id: u16, dst: Ipv4Addr, packet: &mut [u8]) -> bool {
        if self.id() == 0 || dst.0[0] != 127 || !(8..=1480).contains(&packet.len())
            || packet[..2] != [ICMP_ECHO_REQUEST, 0]
            || !self.echoes.lock().iter().any(|ep| ep.id == id) { return false; }
        packet[2..4].fill(0);
        packet[4..6].copy_from_slice(&id.to_be_bytes());
        let sum = checksum::internet_checksum(packet);
        packet[2..4].copy_from_slice(&sum.to_be_bytes());
        super::ipv4::send_ipv4_in(self, dst, super::ipv4::PROTO_ICMP, packet)
    }

    pub(crate) fn echo_available(&self, id: u16) -> usize {
        self.echoes.lock().iter().find(|e| e.id == id)
            .and_then(|e| e.replies.front()).map_or(0, |(_, packet)| packet.len())
    }

    pub(crate) fn receive_echo(&self, id: u16, peek: bool) -> Option<(Ipv4Addr, Vec<u8>)> {
        let mut endpoints = self.echoes.lock();
        let ep = endpoints.iter_mut().find(|ep| ep.id == id)?;
        if peek { ep.replies.front().cloned() } else { ep.replies.pop_front() }
    }
}
