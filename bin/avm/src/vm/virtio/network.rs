//! Network card (chapter 5.1). The guest hands over whole frames, or up to
//! 64 KiB at once that become frames here. Every frame has a small header that
//! says what is left to do.
use super::{queue::Request, Transport};
use crate::vm::net::segments::{self, add, fill_sum, fold, put, short, Context, Offload, LARGEST_FRAME, LARGEST_SEND};
use alloc::{collections::VecDeque, vec::Vec};

/// The card fills in checksums.
const CHECKSUM: u64 = 1;
const ADDRESS: u64 = 1 << 5;
/// The card splits large sends, IPv4 and IPv6.
const SPLIT_4: u64 = 1 << 11;
const SPLIT_6: u64 = 1 << 12;
const LINK: u64 = 1 << 16;

const RECEIVE: usize = 0;
const SEND: usize = 1;

const HEADER: usize = 12;
const NEEDS_CHECKSUM: u8 = 1;
const TCP_4: u8 = 1;
const TCP_6: u8 = 4;
const ETHERNET: usize = 14;

/// Frames that wait for the guest or for the network.
const FRAMES: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::vm) struct Network {
    pub transport: Transport,
    mac: [u8; 6],
    pub outgoing: VecDeque<Vec<u8>>,
    incoming: VecDeque<Vec<u8>>,
}

impl Network {
    pub fn new(mac: [u8; 6]) -> Self {
        Self {
            transport: Transport::new(CHECKSUM | ADDRESS | SPLIT_4 | SPLIT_6 | LINK, 2),
            mac,
            outgoing: VecDeque::new(),
            incoming: VecDeque::new(),
        }
    }

    pub fn read(&mut self, offset: u32, width: u8) -> u32 {
        let mut config = [0; 8];
        config[..6].copy_from_slice(&self.mac);
        config[6] = 1; // The link is up
        self.transport.read(offset, width, &config)
    }

    pub fn write(&mut self, offset: u32, width: u8, value: u64) {
        self.transport.write(offset, width, value);
    }

    pub fn room(&self) -> usize {
        FRAMES - self.incoming.len()
    }

    /// Takes a frame from the network, which is lost if nobody listens.
    pub fn receive(&mut self, frame: Vec<u8>) {
        if self.transport.running() && self.room() > 0 && (ETHERNET..=LARGEST_FRAME).contains(&frame.len()) {
            self.incoming.push_back(frame);
        }
    }

    /// Collects what the guest sends. `ram` is empty as long as the card may
    /// not access memory.
    pub fn collect(&mut self, ram: &mut [u8]) {
        if self.transport.take_restart() {
            self.outgoing.clear();
            self.incoming.clear();
        }
        while !ram.is_empty() && self.outgoing.len() < FRAMES {
            let Some(request) = self.transport.request(SEND, ram) else { break };
            let data = request.data(ram, HEADER + LARGEST_SEND);
            self.transport.finish(SEND, ram, request.head, 0);
            if let Some((header, frame)) = data.split_first_chunk() {
                self.send(header, frame.to_vec());
            }
        }
    }

    /// Hands received frames to the guest as far as it has room.
    pub fn deliver(&mut self, ram: &mut [u8]) {
        while !ram.is_empty() && !self.incoming.is_empty() {
            let Some(request) = self.transport.request(RECEIVE, ram) else { break };
            let Some(frame) = self.incoming.pop_front() else { break };
            let mut data = Vec::with_capacity(HEADER + frame.len().max(60));
            data.extend_from_slice(&[0; HEADER]);
            data[10] = 1; // Buffers of this frame
            data.extend_from_slice(&frame);
            data.resize(data.len().max(HEADER + 60), 0);
            let Request { head, .. } = request;
            // A frame is there as a whole or not at all.
            let written = request.answer(ram, &data);
            self.transport.finish(RECEIVE, ram, head, if written as usize == data.len() { written } else { 0 });
        }
    }

    fn send(&mut self, header: &[u8; HEADER], mut frame: Vec<u8>) {
        let half = |at: usize| usize::from(u16::from_le_bytes([header[at], header[at + 1]]));
        let (start, sum) = (half(6), half(6) + half(8));
        let ipv4 = match header[1] {
            0 => {
                if header[0] & NEEDS_CHECKSUM != 0 {
                    fill_sum(&mut frame, start, sum, 0);
                }
                return self.outgoing.extend(segments::finished(frame));
            }
            TCP_4 => true,
            TCP_6 => false,
            _ => return,
        };
        // The length of the headers in the request is only a hint.
        if header[0] & NEEDS_CHECKSUM == 0 || half(8) != 16 || start + 20 > frame.len() {
            return;
        }
        let context = Context {
            ip_start: ETHERNET,
            ip_sum: ETHERNET + 10,
            ip_end: start.saturating_sub(1),
            start,
            sum,
            end: 0,
            header: start + usize::from(frame[start + 12] >> 4) * 4,
            segment: half(4),
            tcp: true,
            ipv4,
        };
        if ipv4 {
            if start < ETHERNET + 20 {
                return;
            }
            put(&mut frame, context.ip_sum, 0);
        }
        // The driver counted the length of everything, `split` adds that of
        // each frame.
        let whole = (frame.len() - start) as u16;
        let seed = fold(add(short(&frame, sum).into(), &(!whole).to_be_bytes()));
        put(&mut frame, sum, seed);
        let offload = Offload { ip: ipv4, transport: true, segments: true };
        self.outgoing.extend(segments::split(&frame, &context, offload));
    }
}

#[cfg(test)]
mod tests {
    use super::super::{queue::tests::descriptor, tests::start, DEVICE, NOTIFY};
    use super::*;
    use alloc::vec;

    const WRITE: u16 = 2;
    const BUFFER: usize = 0x10000;

    fn card() -> (Network, Vec<u8>) {
        let mut card = Network::new([2, 0x41, 0x56, 0x4d, 0, 2]);
        start(&mut card.transport, CHECKSUM | ADDRESS | SPLIT_4 | SPLIT_6);
        (card, vec![0; 1 << 18])
    }

    /// Offers one buffer in a queue, as request number `slot`.
    fn offer(card: &mut Network, ram: &mut [u8], queue: usize, slot: u16, at: usize, bytes: usize, flags: u16) {
        let base = 0x1000 * (queue + 1);
        let index = slot % 8;
        descriptor(ram, base + 16 * index as usize, at as u64, bytes as u32, flags, 0);
        let place = base + 0x404 + 2 * index as usize;
        ram[place..place + 2].copy_from_slice(&index.to_le_bytes());
        ram[base + 0x402..base + 0x404].copy_from_slice(&(slot + 1).to_le_bytes());
        card.write(NOTIFY + 4 * queue as u32, 2, 0);
    }

    fn header(flags: u8, kind: u8, segment: u16, start: u16, offset: u16) -> Vec<u8> {
        let mut header = vec![flags, kind, 0, 0];
        for value in [segment, start, offset, 0] {
            header.extend_from_slice(&value.to_le_bytes());
        }
        header
    }

    /// A TCP packet as Linux prepares it, with the length in the checksum.
    fn packet(ipv4: bool, payload: usize) -> Vec<u8> {
        let start = if ipv4 { 34 } else { 54 };
        let mut p = vec![0u8; start + 20];
        if ipv4 {
            (p[12], p[14], p[19], p[23]) = (8, 0x45, 7, 6);
            p[24..26].copy_from_slice(&[0xaa, 0xbb]);
            p[26..34].copy_from_slice(&[10, 31, 0, 2, 9, 9, 9, 9]);
        } else {
            (p[12], p[13], p[14], p[20]) = (0x86, 0xdd, 0x60, 6);
            p[22..54].copy_from_slice(&core::array::from_fn::<u8, 32, _>(|i| i as u8));
        }
        (p[start + 12], p[start + 13]) = (0x50, 0x18);
        let addresses = if ipv4 { 26..34 } else { 22..54 };
        let seed = fold(add(6 + 20 + payload as u32, &p[addresses]));
        put(&mut p, start + 16, seed);
        p.extend((0..payload).map(|i| i as u8));
        p
    }

    fn valid(frame: &[u8], ipv4: bool) -> bool {
        let (start, addresses) = if ipv4 { (34, 26..34) } else { (54, 22..54) };
        let head = !ipv4 || fold(add(0, &frame[14..34])) == 0xffff;
        let below = (frame.len() - start) as u32;
        head && fold(add(add(6 + below, &frame[addresses]), &frame[start..])) == 0xffff
    }

    #[test]
    fn the_guest_reads_address_and_link() {
        let (mut card, _) = card();
        assert_eq!((card.read(DEVICE, 4), card.read(DEVICE + 4, 4)), (0x4d56_4102, 0x0001_0200));
        assert_eq!(card.read(DEVICE + 6, 2), 1);
    }

    #[test]
    fn frames_arrive_whole_and_wait_for_room() {
        let (mut card, mut ram) = card();
        card.receive(vec![7; 100]);
        card.deliver(&mut ram);
        assert_eq!((card.room(), ram[0x1802]), (FRAMES - 1, 0));
        offer(&mut card, &mut ram, RECEIVE, 0, BUFFER, 1530, WRITE);
        card.deliver(&mut ram);
        assert_eq!((card.room(), ram[0x1802], ram[0x1808]), (FRAMES, 1, 112));
        assert_eq!((ram[BUFFER + 9], ram[BUFFER + 10], ram[BUFFER + 12], ram[BUFFER + 111]), (0, 1, 7, 7));
        // Too small a buffer comes back empty.
        offer(&mut card, &mut ram, RECEIVE, 1, BUFFER, 50, WRITE);
        card.receive(vec![7; 100]);
        card.deliver(&mut ram);
        assert_eq!((ram[0x1802], ram[0x1810]), (2, 0));
        for _ in 0..FRAMES + 9 {
            card.receive(vec![1; 60]);
        }
        assert_eq!(card.room(), 0);
        card.write(0x14, 1, 0);
        card.collect(&mut ram);
        assert_eq!(card.room(), FRAMES);
        card.receive(vec![1; 60]);
        assert_eq!(card.room(), FRAMES);
    }

    #[test]
    fn sends_get_their_checksums_and_are_split() {
        let (mut card, mut ram) = card();
        for (slot, ipv4, payload, segment, count) in
            [(0, true, 100, 0, 1), (1, true, 60_000, 1460, 42), (2, false, 5000, 1440, 4), (3, false, 9, 0, 1)]
        {
            let start = if ipv4 { 34 } else { 54 };
            let kind = if segment == 0 { 0 } else if ipv4 { TCP_4 } else { TCP_6 };
            let mut data = header(NEEDS_CHECKSUM, kind, segment, start, 16);
            let mut whole = packet(ipv4, payload);
            if segment == 0 && ipv4 {
                // Without splitting, the driver fills in the IP header.
                put(&mut whole, 16, (payload + 40) as u16);
                put(&mut whole, 24, 0);
                let sum = !fold(add(0, &whole[14..34]));
                put(&mut whole, 24, sum);
            }
            data.extend_from_slice(&whole);
            ram[BUFFER..BUFFER + data.len()].copy_from_slice(&data);
            offer(&mut card, &mut ram, SEND, slot, BUFFER, data.len(), 0);
            card.collect(&mut ram);
            let frames: Vec<_> = card.outgoing.drain(..).collect();
            assert_eq!((frames.len(), ram[0x2802]), (count, slot as u8 + 1));
            assert!(frames.iter().all(|frame| frame.len() < 60 || valid(frame, ipv4)), "{slot}");
            let sent: Vec<u8> = frames.iter().flat_map(|frame| frame[start as usize + 20..].to_vec()).collect();
            assert_eq!(sent[..payload], whole[start as usize + 20..]);
        }
        assert!(card.transport.irq());
    }

    #[test]
    fn broken_headers_stay_harmless() {
        let (mut card, mut ram) = card();
        let mut state = 1u32;
        let mut random = || {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12345);
            state >> 8
        };
        let whole = packet(true, 3000);
        for slot in 0..20_000 {
            let small = |value: u32| if value & 64 == 0 { value as u16 & 63 } else { (value >> 7) as u16 };
            let kind = [0, TCP_4, TCP_6, 3, 0x81][random() as usize % 5];
            let offset = if random() & 1 == 0 { 16 } else { small(random()) };
            let mut data = header(random() as u8 & 1, kind, small(random()).wrapping_mul(16), small(random()), offset);
            data.extend_from_slice(&whole);
            ram[BUFFER..BUFFER + data.len()].copy_from_slice(&data);
            offer(&mut card, &mut ram, SEND, slot, BUFFER, random() as usize % data.len(), 0);
            card.collect(&mut ram);
            assert!(card.outgoing.drain(..).all(|frame| (60..=LARGEST_FRAME).contains(&frame.len())));
        }
        assert!(card.transport.running());
        // A buffer outside of the memory stops the card.
        offer(&mut card, &mut ram, SEND, 20_000, usize::MAX - 9, 100, 0);
        card.collect(&mut ram);
        card.collect(&mut []);
        card.deliver(&mut []);
        assert!(!card.transport.running() && card.outgoing.is_empty());
    }
}
