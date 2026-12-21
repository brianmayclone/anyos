//! A bounded sliding window on the virtual link. The host TCP stack handles
//! congestion control on the external network. The USB link needs enough data
//! in flight to avoid waiting for the guest's delayed ACK on every packet.
use super::{tcp, Flow};
use alloc::{collections::VecDeque, vec::Vec};

const LIMIT: usize = 12;
const RETRY_MS: u32 = 500;

struct Segment {
    flags: u8,
    bytes: Vec<u8>,
}
impl Segment {
    fn len(&self) -> u32 {
        self.bytes.len() as u32 + u32::from(self.flags & 3 != 0)
    }
}
pub(super) struct Window {
    oldest: u32,
    pub next: u32,
    pending: VecDeque<Segment>,
    progress: u32,
    free: u16,
}
impl Window {
    pub fn new(start: u32) -> Self {
        Self {
            oldest: start,
            next: start,
            pending: VecDeque::new(),
            progress: 0,
            free: 0,
        }
    }
    pub fn empty(&self) -> bool {
        self.pending.is_empty()
    }
    pub fn budget(&self, mss: usize) -> usize {
        if self.pending.front().is_some_and(|s| s.flags & 3 != 0) {
            return 0;
        }
        let outstanding = self.next.wrapping_sub(self.oldest) as usize;
        (self.free as usize)
            .saturating_sub(outstanding)
            .min((LIMIT - self.pending.len()) * mss)
    }
    pub fn push(&mut self, flags: u8, data: &[u8], now: u32) {
        debug_assert!(self.pending.len() < LIMIT);
        if self.empty() {
            self.progress = now
        }
        let segment = Segment {
            flags,
            bytes: data.to_vec(),
        };
        self.next = self.next.wrapping_add(segment.len());
        self.pending.push_back(segment);
    }
    pub fn acknowledge(&mut self, ack: u32, free: u16, now: u32) -> bool {
        let mut delta = ack.wrapping_sub(self.oldest);
        if delta > self.next.wrapping_sub(self.oldest) {
            return false;
        }
        self.free = free;
        if delta == 0 {
            return true;
        }
        self.oldest = ack;
        self.progress = now;
        while let Some(seg) = self.pending.front_mut() {
            if delta < seg.len() {
                seg.bytes.drain(..delta as usize);
                break;
            }
            delta -= seg.len();
            self.pending.pop_front();
        }
        true
    }
    pub fn retry(&mut self, flow: Flow, ack: u32, now: u32) -> Option<Vec<u8>> {
        let seg = self.pending.front()?;
        if now.wrapping_sub(self.progress) < RETRY_MS {
            return None;
        }
        self.progress = now;
        Some(tcp(flow, self.oldest, ack, seg.flags, &seg.bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cumulative_ack_wrap_and_partial_retransmission() {
        let mut w = Window::new(u32::MAX - 4);
        w.push(0x12, &[], 0);
        assert!(w.acknowledge(u32::MAX - 3, 10, 1));
        w.push(0x18, b"1234", 5);
        w.push(0x18, b"5678", 6);
        assert_eq!(w.next, 4);
        assert_eq!(w.budget(4), 2);
        assert!(!w.acknowledge(5, 0, 9));
        assert_eq!(w.budget(4), 2);
        assert!(w.acknowledge(2, 7, 10));
        assert!(!w.acknowledge(1, 11, 11));
        assert_eq!(w.budget(4), 5);
        let flow = Flow {
            mac: [0; 6],
            ip: [1; 4],
            src: 11,
            dst: 22,
        };
        assert!(w.retry(flow, 77, 509).is_none());
        let pkt = w.retry(flow, 77, 510).unwrap();
        assert_eq!(&pkt[38..42], &2u32.to_be_bytes());
        assert_eq!(&pkt[42..46], &77u32.to_be_bytes());
        assert_eq!(&pkt[54..56], b"78");
        assert!(w.acknowledge(4, 0, 511));
        assert!(w.empty());
        assert_eq!(w.budget(4), 0);
        assert!(w.acknowledge(4, 3, 513));
        assert_eq!(w.budget(4), 3);
    }
    #[test]
    fn stalled_handshake_and_segment_limit() {
        let mut w = Window::new(1);
        w.push(0x12, &[], 1);
        assert!(w.acknowledge(1, 65535, 1));
        assert_eq!(w.budget(1460), 0);
        assert!(w.acknowledge(2, 65535, 1));
        assert_eq!(w.budget(1460), LIMIT * 1460);
        for _ in 0..LIMIT {
            w.push(0x18, &[1], 1);
        }
        assert_eq!(w.budget(1460), 0);
        assert!(w.acknowledge(w.next, 65535, 2));
        assert!(w.empty());
        w.push(0x11, &[], 3);
        assert_eq!(w.budget(1460), 0);
        assert!(w.acknowledge(w.next, 0, 4));
        assert!(w.empty());
    }
}
