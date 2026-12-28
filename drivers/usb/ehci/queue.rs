//! Queue heads and transfer descriptors of EHCI for control and bulk.
//!
//! Every endpoint keeps its own queue head in a ring that the controller
//! walks all the time. An idle one can be started at any moment. Giving a
//! queue head to another endpoint needs the ring to be stopped (EHCI 1.0,
//! 4.8.2), as after an error.
//!
//! Controllers that can address 64 bits read five more words behind each
//! descriptor and each queue head (appendix B). They stay zero here, which is
//! why the structures are further apart than their 32 bit size.

use super::memory::Memory;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speed {
    Low,
    Full,
    High,
}

/// Second and third word of a queue head (EHCI 1.0, 3.6.2). A slower device
/// needs the hub with the translator and the port there.
pub fn words(address: u8, endpoint: u8, speed: Speed, max_packet: u16, (hub, port): (u8, u8)) -> [u32; 2] {
    let slow = speed != Speed::High;
    let rate = match speed {
        Speed::Full => 0,
        Speed::Low => 1,
        Speed::High => 2,
    };
    // Behind a translator there are no refusals to count.
    let reload = if slow { 0 } else { 15 };
    let control = u32::from(slow && endpoint & 15 == 0);
    let characteristics = reload << 28
        | control << 27
        | (u32::from(max_packet) & 0x7ff) << 16
        | TOGGLE_IN_DESCRIPTOR
        | rate << 12
        | u32::from(endpoint & 15) << 8
        | u32::from(address & 0x7f);
    let translator = if slow { u32::from(port & 0x7f) << 23 | u32::from(hub & 0x7f) << 16 } else { 0 };
    [characteristics, 1 << 30 | translator]
}

const TOGGLE_IN_DESCRIPTOR: u32 = 1 << 14;
const HEAD: u32 = 1 << 15;
const QUEUE_HEAD: u32 = 2;
pub const END: u32 = 1;

pub const ACTIVE: u32 = 1 << 7;
pub const HALTED: u32 = 1 << 6;
/// Buffer error, babble and no valid answer. A refusal has none of them.
const BROKEN: u32 = 7 << 3;
const THREE_ERRORS: u32 = 3 << 10;
pub const OUT: u32 = 0;
pub const IN: u32 = 1 << 8;
const SETUP: u32 = 2 << 8;

const HEADS: usize = 16;
const HEAD_SIZE: u32 = 128;
const FIRST: u32 = 2048;
const SIZE: u32 = 64;
const COUNT: usize = 31;
/// Nothing to do. Short answers end here.
const STOP: u32 = FIRST + COUNT as u32 * SIZE;

/// Words of a queue head from the start, the others are those of a descriptor
const NEXT: u32 = 16;
const ALTERNATE: u32 = 20;
const TOKEN: u32 = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Busy,
    /// Bytes moved, and the toggle for the next packet
    Done(usize, u8),
    Stalled,
    Failed,
}

#[derive(Clone, Copy)]
struct Transfer {
    slot: usize,
    count: usize,
    lengths: [u16; COUNT],
    /// Only the bytes of this part are counted.
    data: (usize, usize),
    input: bool,
    packet: usize,
    toggle: u8,
}

pub struct Queues {
    memory: Memory,
    owner: [Option<[u32; 2]>; HEADS],
    used: [u32; HEADS],
    clock: u32,
    current: Option<Transfer>,
}

impl Queues {
    /// Takes one page. The first queue head stays empty, it is the start.
    pub fn new(memory: Memory) -> Self {
        let q = Self { memory, owner: [None; HEADS], used: [0; HEADS], clock: 0, current: None };
        for offset in (0..4096).step_by(4) {
            q.memory.put(offset, 0);
        }
        q.memory.put(STOP, END);
        q.memory.put(STOP + 4, END);
        for i in 0..HEADS {
            let at = i as u32 * HEAD_SIZE;
            q.memory.put(at, q.memory.phys((i + 1) as u32 % HEADS as u32 * HEAD_SIZE) | QUEUE_HEAD);
            q.memory.put(at + 4, if i == 0 { HEAD } else { 0 });
            q.memory.put(at + 8, 1 << 30);
            q.park(i);
        }
        q
    }
    pub fn start(&self) -> u32 {
        self.memory.phys(0)
    }
    /// An idle queue head. The order matters, the controller may look at it.
    fn park(&self, slot: usize) {
        let at = slot as u32 * HEAD_SIZE;
        self.memory.put(at + NEXT, END);
        self.memory.put(at + ALTERNATE, END);
        self.memory.put(at + TOKEN, 0);
        self.memory.fence();
    }
    /// The queue head of this endpoint, if it has one
    pub fn find(&mut self, words: [u32; 2]) -> Option<usize> {
        let slot = self.owner.iter().position(|o| *o == Some(words))?;
        self.clock += 1;
        self.used[slot] = self.clock;
        Some(slot)
    }
    /// Give the endpoint the queue head that was not used for the longest
    /// time. The ring must be stopped.
    pub fn assign(&mut self, words: [u32; 2]) -> usize {
        let slot = (1..HEADS).min_by_key(|&i| (self.owner[i].is_some(), self.used[i])).unwrap_or(1);
        self.park(slot);
        let at = slot as u32 * HEAD_SIZE;
        self.memory.put(at + 4, words[0]);
        self.memory.put(at + 8, words[1]);
        self.memory.put(at + 12, 0);
        self.owner[slot] = Some(words);
        self.clock += 1;
        self.used[slot] = self.clock;
        slot
    }

    fn descriptor(&self, index: usize, kind: u32, toggle: u8, phys: u32, length: u32, next: u32, short: u32) {
        let at = FIRST + index as u32 * SIZE;
        self.memory.put(at, next);
        self.memory.put(at + 4, short);
        self.memory.put(at + 8, u32::from(toggle & 1) << 31 | length << 16 | THREE_ERRORS | kind | ACTIVE);
        self.memory.put(at + 12, phys);
        for page in 1..5 {
            self.memory.put(at + 12 + page * 4, (phys & !4095).wrapping_add(page * 4096));
        }
    }
    fn link(&self, index: usize) -> u32 {
        self.memory.phys(FIRST + index as u32 * SIZE)
    }
    fn run(&mut self, transfer: Transfer) {
        self.memory.fence();
        self.memory.put(transfer.slot as u32 * HEAD_SIZE + NEXT, self.link(0));
        self.current = Some(transfer);
    }

    /// `length` is at most a page and does not cross one.
    pub fn control(&mut self, slot: usize, setup: u32, data: u32, length: u16, input: bool) {
        let stages = if length == 0 { 2 } else { 3 };
        let status = stages - 1;
        let (kind, back) = if input && length != 0 { (IN, OUT) } else { (OUT, IN) };
        let mut lengths = [0; COUNT];
        lengths[0] = 8;
        self.descriptor(0, SETUP, 0, setup, 8, self.link(1), END);
        if length != 0 {
            lengths[1] = length;
            // A short answer goes on with the last stage too.
            self.descriptor(1, kind, 1, data, length.into(), self.link(2), self.link(2));
        }
        self.descriptor(status, back, 1, 0, 0, END, END);
        self.run(Transfer { slot, count: stages, lengths, data: (1, status), input: false, packet: 1, toggle: 0 });
    }

    /// False if the length needs more descriptors than there are.
    pub fn bulk(&mut self, slot: usize, phys: u32, length: usize, input: bool, packet: u16, toggle: u8) -> bool {
        let packet = usize::from(packet).max(1);
        let mut lengths = [0; COUNT];
        let mut starts = [0; COUNT];
        let (mut count, mut offset) = (0, 0);
        while offset < length || count == 0 {
            if count == COUNT {
                return false;
            }
            let start = phys.wrapping_add(offset as u32);
            let room = 5 * 4096 - (start & 4095) as usize;
            let size = (length - offset).min(room - room % packet);
            (starts[count], lengths[count]) = (start, size as u16);
            offset += size;
            count += 1;
        }
        let mut next_toggle = toggle & 1;
        for i in 0..count {
            let next = if i + 1 == count { END } else { self.link(i + 1) };
            let size = usize::from(lengths[i]);
            self.descriptor(i, if input { IN } else { OUT }, next_toggle, starts[i], size as u32, next, self.memory.phys(STOP));
            next_toggle ^= (size.div_ceil(packet).max(1) & 1) as u8;
        }
        self.run(Transfer { slot, count, lengths, data: (0, count), input, packet, toggle: toggle & 1 });
        true
    }

    /// How far the transfer is. After `Done` the next one can start, after
    /// `Stalled` and `Failed` only with `give_up`.
    pub fn look(&mut self) -> State {
        let Some(t) = self.current else { return State::Failed };
        let (mut moved, mut packets, mut short) = (0, 0, false);
        for i in 0..t.count {
            let is_data = (t.data.0..t.data.1).contains(&i);
            let token = self.memory.get(FIRST + i as u32 * SIZE + 8);
            if token & HALTED != 0 {
                return if token & BROKEN == 0 { State::Stalled } else { State::Failed };
            }
            if token & ACTIVE != 0 {
                return State::Busy;
            }
            if !is_data {
                continue;
            }
            let length = usize::from(t.lengths[i]);
            let done = length.saturating_sub((token >> 16 & 0x7fff) as usize);
            moved += done;
            packets += done.div_ceil(t.packet).max(1);
            if done < length {
                // An empty packet ends an answer that fits exactly.
                packets += usize::from(done != 0 && done % t.packet == 0);
                short = true;
                if t.input {
                    break;
                }
            }
        }
        // The queue head is written before the descriptor, but look anyway.
        let head = t.slot as u32 * HEAD_SIZE;
        if self.memory.get(head + TOKEN) & ACTIVE != 0 {
            return State::Busy;
        }
        self.memory.fence();
        if short {
            for i in 0..t.count {
                self.memory.put(FIRST + i as u32 * SIZE + 8, 0);
            }
        }
        self.park(t.slot);
        self.current = None;
        State::Done(moved, t.toggle ^ (packets & 1) as u8)
    }

    /// A part of the data has been moved.
    pub fn begun(&self) -> bool {
        self.current.as_ref().is_some_and(|t| {
            let head = t.slot as u32 * HEAD_SIZE;
            let first = t.data.0;
            let done = self.memory.get(FIRST + first as u32 * SIZE + 8) & ACTIVE == 0;
            // The queue head counts down while a descriptor is worked on.
            let left = (self.memory.get(head + TOKEN) >> 16 & 0x7fff) as usize;
            let working = self.memory.get(head + 12) == self.link(first);
            done || (working && self.memory.get(head + TOKEN) & ACTIVE != 0 && left < usize::from(t.lengths[first]))
        })
    }

    /// Forget the transfer. The ring must be stopped.
    pub fn give_up(&mut self) {
        if let Some(t) = self.current.take() {
            self.park(t.slot);
        }
    }
}
