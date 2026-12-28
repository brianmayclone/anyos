// SPDX-License-Identifier: MIT
//! rustc --edition 2021 --test tests/drivers/ehci.rs
//!
//! A model of the controller, of a hub with a translator and of its devices.
//! It follows EHCI 1.0 with the 64 bit structures of appendix B, as most
//! controllers of Intel use them, and is stricter than QEMU.
#[path = "../../drivers/usb/ehci/handover.rs"]
mod handover;
#[path = "../../drivers/usb/ehci/interrupt.rs"]
mod interrupt;
#[path = "../../drivers/usb/ehci/memory.rs"]
mod memory;
#[path = "../../drivers/usb/ehci/queue.rs"]
mod queue;
use handover::take_over;
use interrupt::*;
use memory::Memory;
use queue::*;
use std::collections::VecDeque;

const PHYS: u32 = 0x10_0000;
const ASYNC: u32 = 0;
const PERIODIC: u32 = 0x1000;
const DATA: u32 = 0x8000;
const SIZE: usize = 0x40000;

struct Device {
    address: u8,
    speed: Speed,
    /// Hub with the translator and the port there
    behind: (u8, u8),
    packet: usize,
    /// Answers, one entry for each transfer. None = refuses once
    input: VecDeque<Option<Vec<u8>>>,
    output: Vec<u8>,
    stall: bool,
    toggle: u8,
    /// The host wants more than there is, so a full last packet is followed
    /// by an empty one.
    wants_more: bool,
}

struct World {
    ram: Vec<u64>,
    devices: Vec<Device>,
}

impl World {
    fn new() -> Self {
        Self { ram: vec![0; SIZE / 8], devices: Vec::new() }
    }
    fn memory(&mut self, offset: u32) -> Memory {
        unsafe { Memory::new(self.ram.as_mut_ptr().cast::<u8>().add(offset as usize), PHYS + offset) }
    }
    fn get(&mut self, phys: u32) -> u32 {
        assert!(phys >= PHYS && phys < PHYS + SIZE as u32, "the controller reads at {phys:#x}");
        self.memory(phys - PHYS).get(0)
    }
    fn put(&mut self, phys: u32, v: u32) {
        assert!(phys >= PHYS && phys < PHYS + SIZE as u32, "the controller writes at {phys:#x}");
        self.memory(phys - PHYS).put(0, v)
    }
    fn plug(&mut self, address: u8, speed: Speed, behind: (u8, u8), packet: usize) -> usize {
        self.devices.push(Device { address, speed, behind, packet, input: VecDeque::new(), output: vec![], stall: false, toggle: 0, wants_more: false });
        self.devices.len() - 1
    }

    /// Load the next descriptor into the queue head. False if there is none.
    fn advance(&mut self, qh: u32) -> bool {
        let token = self.get(qh + 24);
        if token & HALTED != 0 {
            return false;
        }
        if token & ACTIVE != 0 {
            return true;
        }
        let (next, short) = (self.get(qh + 16), self.get(qh + 20));
        let from = if token >> 16 & 0x7fff != 0 && short & 1 == 0 { short } else { next };
        if from & 1 != 0 {
            return false;
        }
        let at = from & !31;
        if self.get(at + 8) & ACTIVE == 0 {
            return false;
        }
        self.put(qh + 12, at);
        for i in 0..8 {
            let v = self.get(at + i * 4);
            self.put(qh + 16 + i * 4, v);
        }
        // Appendix B: the upper halves of the five buffers
        for i in 8..13 {
            let high = self.get(at + i * 4);
            assert_eq!(high, 0, "buffer above 4 GiB");
            self.put(qh + 16 + i * 4, high);
        }
        true
    }

    /// One packet of a queue head
    fn packet(&mut self, qh: u32, periodic: bool) {
        if !self.advance(qh) {
            return;
        }
        let (what, how) = (self.get(qh + 4), self.get(qh + 8));
        let token = self.get(qh + 24);
        let endpoint = what >> 8 & 15;
        let speed = [Speed::Full, Speed::Low, Speed::High][(what >> 12 & 3) as usize];
        let slow = speed != Speed::High;
        let translator = ((how >> 16 & 127) as u8, (how >> 23 & 127) as u8);
        if periodic {
            assert_eq!(what >> 28, 0, "reload counter in the periodic list");
            assert_ne!(how & 0xff, 0, "never asked");
            assert_eq!(how >> 8 & 0xff, if slow { 0x1c } else { 0 });
        } else {
            assert_eq!(how & 0xffff, 0);
            assert_eq!(what >> 27 & 1 == 1, slow && endpoint == 0, "control bit");
        }
        assert_eq!(how >> 30, 1);
        let kind = token >> 8 & 3;
        let left = (token >> 16 & 0x7fff) as usize;
        let max = (what >> 16 & 0x7ff) as usize;
        let toggle = (token >> 31) as u8;
        let found = self.devices.iter().position(|d| {
            d.address == (what & 127) as u8 && d.speed == speed && (!slow || d.behind == translator)
        });
        let finish = |w: &mut World, token: u32| {
            w.put(qh + 24, token);
            if token & ACTIVE == 0 {
                let at = w.get(qh + 12);
                w.put(at + 8, token);
            }
        };
        let Some(i) = found else {
            finish(self, token & !ACTIVE | HALTED | 1 << 3);
            return;
        };
        assert_eq!(self.devices[i].packet, max);
        if self.devices[i].stall {
            finish(self, token & !ACTIVE | HALTED);
            return;
        }
        let first = self.get(qh + 28);
        let current = (token >> 12 & 7) as u32;
        let place = |n: usize| {
            let at = (first & 4095) as usize + n;
            (current + (at >> 12) as u32, at as u32 & 4095)
        };
        let moved = match kind {
            2 => {
                assert_eq!((left, toggle), (8, 0));
                self.devices[i].toggle = 1;
                8
            }
            1 if endpoint == 0 && left == 0 => 0,
            _ if endpoint == 0 && left == 0 => 0,
            1 => {
                let d = &mut self.devices[i];
                let Some(answer) = d.input.front_mut() else { return };
                let Some(bytes) = answer else {
                    d.input.pop_front();
                    return;
                };
                assert_eq!(toggle, d.toggle, "toggle");
                let n = bytes.len().min(max);
                assert!(n <= left);
                let part: Vec<u8> = bytes.drain(..n).collect();
                if n < max || (bytes.is_empty() && n == left && !d.wants_more) {
                    d.input.pop_front();
                    d.wants_more = false;
                }
                d.toggle ^= 1;
                for (k, b) in part.iter().enumerate() {
                    let (page, inside) = place(k);
                    let base = self.get(qh + 28 + page * 4) & !4095;
                    self.memory(base - PHYS + inside).write(0, &[*b]);
                }
                n
            }
            _ => {
                assert_eq!(toggle, self.devices[i].toggle, "toggle");
                let n = left.min(max);
                for k in 0..n {
                    let (page, inside) = place(k);
                    let base = self.get(qh + 28 + page * 4) & !4095;
                    let mut b = [0];
                    self.memory(base - PHYS + inside).read(0, &mut b);
                    self.devices[i].output.push(b[0]);
                }
                self.devices[i].toggle ^= 1;
                n
            }
        };
        let (page, inside) = place(moved);
        let word = self.get(qh + 28);
        self.put(qh + 28, word & !4095 | inside);
        let left = left - moved;
        let short = kind == 1 && moved < max;
        let mut token = token & !(0x7fff << 16 | 7 << 12) | (left as u32) << 16 | page.min(4) << 12;
        token ^= 1 << 31;
        if left == 0 || short {
            token &= !ACTIVE;
        }
        finish(self, token);
    }

    fn ring(&mut self, start: u32) {
        let mut at = start;
        let mut heads = 0;
        loop {
            heads += u32::from(self.get(at + 4) & 1 << 15 != 0);
            self.packet(at, false);
            at = self.get(at) & !31;
            if at == start {
                break;
            }
        }
        assert_eq!(heads, 1, "one start of the ring");
    }
    fn frame(&mut self, list: u32, frame: u32) {
        let mut at = self.get(list + frame % 1024 * 4);
        while at & 1 == 0 {
            assert_eq!(at & 6, 2);
            self.packet(at & !31, true);
            at = self.get(at & !31);
        }
    }
    fn finish(&mut self, q: &mut Queues) -> State {
        for _ in 0..5000 {
            match q.look() {
                State::Busy => self.ring(q.start()),
                state => return state,
            }
        }
        State::Busy
    }
}

fn slot(q: &mut Queues, words: [u32; 2]) -> usize {
    q.find(words).unwrap_or_else(|| q.assign(words))
}
fn queues(w: &mut World) -> Queues {
    Queues::new(w.memory(ASYNC))
}
const DIRECT: (u8, u8) = (0, 0);

#[test]
fn a_slow_keyboard_behind_the_built_in_hub_answers() {
    for (speed, packet) in [(Speed::Low, 8), (Speed::Full, 64)] {
        let mut w = World::new();
        let mut q = queues(&mut w);
        let d = w.plug(5, speed, (2, 3), packet);
        let answer: Vec<u8> = (0..59).collect();
        w.devices[d].input.extend([None, None, Some(answer.clone())]);
        let route = (2, 3);
        let s = slot(&mut q, words(5, 0, speed, packet as u16, route));
        q.control(s, PHYS + DATA, PHYS + DATA + 64, 255, true);
        assert!(matches!(w.finish(&mut q), State::Done(59, _)));
        let mut got = [0; 59];
        w.memory(DATA + 64).read(0, &mut got);
        assert_eq!(got[..], answer);
        // Without the way through the hub it never answers.
        let s = slot(&mut q, words(5, 0, speed, packet as u16, DIRECT));
        q.control(s, PHYS + DATA, PHYS + DATA + 64, 18, true);
        assert_eq!(w.finish(&mut q), State::Failed);
        q.give_up();
        // And after the mistake it works again.
        w.devices[d].input.push_back(Some(vec![7; 18]));
        let s = slot(&mut q, words(5, 0, speed, packet as u16, route));
        q.control(s, PHYS + DATA, PHYS + DATA + 64, 18, true);
        assert!(matches!(w.finish(&mut q), State::Done(18, _)));
    }
}
#[test]
fn a_request_without_data_and_a_refused_one() {
    let mut w = World::new();
    let mut q = queues(&mut w);
    let d = w.plug(9, Speed::High, (0, 0), 64);
    let s = slot(&mut q, words(9, 0, Speed::High, 64, DIRECT));
    q.control(s, PHYS + DATA, 0, 0, false);
    assert!(matches!(w.finish(&mut q), State::Done(0, _)));
    w.devices[d].stall = true;
    q.control(s, PHYS + DATA, PHYS + DATA + 64, 18, true);
    assert_eq!(w.finish(&mut q), State::Stalled);
    q.give_up();
    w.devices[d].stall = false;
    w.devices[d].input.push_back(Some(vec![1; 18]));
    q.control(s, PHYS + DATA, PHYS + DATA + 64, 18, true);
    assert!(matches!(w.finish(&mut q), State::Done(18, _)));
}

#[test]
fn long_and_short_reads_of_a_stick() {
    for start in [0, 512, 0x1e0] {
        for (asked, sent) in [(65536, 65536), (65536, 512), (65536, 40960), (1024, 13), (512, 512), (20480, 0), (36, 36)] {
            let mut w = World::new();
            let mut q = queues(&mut w);
            let d = w.plug(3, Speed::High, (0, 0), 512);
            let bytes: Vec<u8> = (0..sent).map(|i| (i * 7 + i / 256) as u8).collect();
            // Two answers after each other show that the toggle is right and
            // that the first request does not take from the second answer.
            w.devices[d].input.extend([Some(bytes.clone()), Some(vec![9; 13])]);
            w.devices[d].wants_more = sent < asked;
            let s = slot(&mut q, words(3, 1, Speed::High, 512, DIRECT));
            assert!(q.bulk(s, PHYS + DATA + start, asked, true, 512, 0));
            let State::Done(n, toggle) = w.finish(&mut q) else { panic!("{start} {asked} {sent}") };
            assert_eq!(n, sent);
            let mut got = vec![0; n];
            w.memory(DATA + start).read(0, &mut got);
            assert!(got == bytes, "{start} {asked} {sent}");
            assert_eq!(toggle, w.devices[d].toggle, "{start} {asked} {sent}");
            assert!(q.bulk(s, PHYS + DATA, 13, true, 512, toggle));
            assert!(matches!(w.finish(&mut q), State::Done(13, _)), "{start} {asked} {sent}");
        }
    }
}

#[test]
fn writes_reach_a_stick_in_order_also_behind_a_translator() {
    for (speed, packet, route) in [(Speed::High, 512, DIRECT), (Speed::Full, 64, (4, 6))] {
        let mut w = World::new();
        let mut q = queues(&mut w);
        let d = w.plug(3, speed, route, packet as usize);
        let bytes: Vec<u8> = (0..40000).map(|i| (i * 13 + i / 300) as u8).collect();
        w.memory(DATA + 100).write(0, &bytes);
        let s = slot(&mut q, words(3, 2, speed, packet, route));
        assert!(q.bulk(s, PHYS + DATA + 100, bytes.len(), false, packet, 0));
        let State::Done(n, toggle) = w.finish(&mut q) else { panic!() };
        assert_eq!((n, toggle), (bytes.len(), w.devices[d].toggle));
        assert!(w.devices[d].output == bytes);
        assert!(!q.bulk(s, PHYS + DATA, 1 << 20, false, packet, 0));
    }
}

#[test]
fn more_endpoints_than_queue_heads() {
    let mut w = World::new();
    let mut q = queues(&mut w);
    for a in 1..=40 {
        w.plug(a, Speed::High, (0, 0), 64);
    }
    for round in 0..3 {
        for a in 1..=40 {
            w.devices[a as usize - 1].input.push_back(Some(vec![a; 18]));
            let s = slot(&mut q, words(a, 0, Speed::High, 64, DIRECT));
            q.control(s, PHYS + DATA, PHYS + DATA + 64, 18, true);
            assert!(matches!(w.finish(&mut q), State::Done(18, _)), "{round} {a}");
            assert_eq!(w.get(PHYS + DATA + 64), u32::from(a) * 0x01010101);
        }
    }
}

#[test]
fn keys_and_movements_arrive_while_a_stick_is_read() {
    let mut w = World::new();
    let mut q = queues(&mut w);
    let mut p = Interrupts::new(w.memory(PERIODIC));
    let kbd = w.plug(5, Speed::Low, (2, 3), 8);
    let mouse = w.plug(6, Speed::Full, (2, 4), 4);
    let fast = w.plug(7, Speed::High, (0, 0), 16);
    let stick = w.plug(8, Speed::High, (0, 0), 512);
    let ways = [
        words(5, 1, Speed::Low, 8, (2, 3)),
        words(6, 1, Speed::Full, 4, (2, 4)),
        words(7, 1, Speed::High, 16, DIRECT),
    ];
    let lengths = [8, 4, 16];
    for (i, d) in [kbd, mouse, fast].into_iter().enumerate() {
        for k in 0..20u8 {
            w.devices[d].input.extend([None, Some(vec![k; lengths[i] as usize])]);
        }
    }
    let (mut toggles, mut got) = ([0; 3], [0u8; 3]);
    w.devices[stick].input.push_back(Some(vec![1; 32768]));
    let s = slot(&mut q, words(8, 1, Speed::High, 512, DIRECT));
    assert!(q.bulk(s, PHYS + DATA, 32768, true, 512, 0));
    let mut read = false;
    for now in 0..600 {
        w.frame(p.frame_list(), now);
        if !read {
            w.ring(q.start());
            read = matches!(q.look(), State::Done(32768, _));
        }
        if now % 10 == 0 {
            for i in 0..3 {
                let mut out = [0; 16];
                let n = p.poll(now, ways[i], lengths[i], &mut toggles[i], &mut out).unwrap();
                if n != 0 {
                    assert_eq!((n, out[0]), (lengths[i] as usize, got[i]));
                    got[i] += 1;
                }
            }
        }
    }
    assert!(read);
    assert_eq!(got, [20; 3]);
}

#[test]
fn a_keyboard_that_leaves_makes_room() {
    let mut w = World::new();
    let mut p = Interrupts::new(w.memory(PERIODIC));
    let mut now = 0;
    for round in 0..40u8 {
        let address = 1 + round % 5;
        w.devices.clear();
        let d = w.plug(address, Speed::Low, (9, 1), 8);
        w.devices[d].input.push_back(Some(vec![round; 8]));
        let way = words(address, 1, Speed::Low, 8, (9, 1));
        let (mut toggle, mut out, mut n) = (0, [0; 8], 0);
        for _ in 0..200 {
            now += 1;
            w.frame(p.frame_list(), now);
            if n == 0 {
                n = p.poll(now, way, 8, &mut toggle, &mut out).unwrap();
            }
        }
        assert_eq!((n, out[0]), (8, round));
        // Pulled out while it is asked
        w.devices.clear();
        let mut failed = false;
        for _ in 0..50 {
            now += 1;
            w.frame(p.frame_list(), now);
            failed |= p.poll(now, way, 8, &mut toggle, &mut out).is_err();
        }
        assert!(failed);
    }
}

#[test]
fn the_firmware_lets_go() {
    let run = |mut space: Vec<u32>, answers: bool| {
        let cell = std::cell::RefCell::new(&mut space);
        let mut waits = 0;
        let ok = take_over(
            0x68,
            |at| cell.borrow()[at as usize / 4],
            |at, v| {
                let mut s = cell.borrow_mut();
                s[at as usize / 4] = v;
                if at == 0x68 && answers && v & 1 << 24 != 0 {
                    s[at as usize / 4] &= !(1 << 16);
                }
            },
            || waits += 1,
        );
        (ok, waits, space[0x68 / 4], space[0x6c / 4])
    };
    let mut space = vec![0; 64];
    space[0x68 / 4] = 1 | 1 << 16;
    space[0x6c / 4] = 0x2001;
    assert_eq!(run(space.clone(), true), (true, 0, 1 | 1 << 24, 7 << 29));
    // One that never answers costs a second, and its interrupts end as well.
    assert_eq!(run(space.clone(), false), (false, 100, 1 | 1 << 24, 7 << 29));
    // A list that points to itself, and a controller that is gone
    space[0x68 / 4] = 0x6800;
    assert!(run(space, true).0);
    assert!(run(vec![u32::MAX; 64], true).0);
}

#[test]
fn a_transfer_that_has_begun_is_not_given_up() {
    let mut w = World::new();
    let mut q = queues(&mut w);
    let d = w.plug(3, Speed::High, (0, 0), 512);
    let s = slot(&mut q, words(3, 1, Speed::High, 512, DIRECT));
    assert!(q.bulk(s, PHYS + DATA, 4096, true, 512, 0));
    w.ring(q.start());
    assert_eq!((q.look(), q.begun()), (State::Busy, false));
    w.devices[d].input.push_back(Some(vec![3; 1500]));
    w.ring(q.start());
    assert_eq!((q.look(), q.begun()), (State::Busy, true));
    assert_eq!(w.finish(&mut q), State::Done(1500, 1));
}
