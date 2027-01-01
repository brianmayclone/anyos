//! The start sequence and rings of the AQtion chips against a register model.
//! rustc --edition 2021 --test tests/drivers/aquantia.rs && ./aquantia
#![allow(dead_code)]
extern crate alloc;
#[path = "../../drivers/network/bus.rs"]
mod bus;
#[path = "../../drivers/network/watch.rs"]
mod watch;

/// The rings on ordinary memory instead of pages from the kernel
mod dma {
    pub struct Ring<D, const N: usize>(Box<[u64; 512]>, Vec<Box<[u8; 4096]>>, std::marker::PhantomData<D>);
    impl<D, const N: usize> Ring<D, N> {
        pub fn allocate() -> Option<Self> {
            assert!(std::mem::size_of::<D>() * N <= 4096);
            Some(Self(Box::new([0; 512]), (0..N).map(|_| Box::new([0xaa; 4096])).collect(), Default::default()))
        }
        pub fn dma_base(&self) -> u64 {
            self.0.as_ptr() as u64
        }
        pub fn buffer_address(&self, i: usize) -> u64 {
            self.1[i].as_ptr() as u64
        }
        pub fn descriptor(&self, i: usize) -> *mut D {
            (self.0.as_ptr() as *mut D).wrapping_add(i)
        }
        pub unsafe fn receive(&self, i: usize, len: usize, out: &mut Vec<Vec<u8>>) {
            out.push(self.1[i][..len].to_vec());
        }
        pub unsafe fn transmit(&mut self, i: usize, data: &[u8]) {
            self.1[i][..data.len()].copy_from_slice(data);
        }
    }
}
#[path = "."]
mod aquantia {
    use crate::{bus, watch};
    #[path = "../../drivers/network/aquantia/chip.rs"]
    pub mod chip;
    #[path = "../../drivers/network/aquantia/engine.rs"]
    pub mod engine;
    #[path = "../../drivers/network/aquantia/mapping.rs"]
    pub mod mapping;
    #[path = "../../drivers/network/aquantia/registers.rs"]
    pub mod registers;
    #[path = "../../drivers/network/aquantia/rings.rs"]
    pub mod rings;
    #[path = "../../drivers/network/aquantia/second.rs"]
    pub mod second;
}
use aquantia::{chip::*, engine::Engine, mapping::Mapping, registers::*, rings::*};
use bus::Bus;
use std::cell::{Cell, RefCell};

const MAC: [u8; 6] = [0x02, 0x11, 0x22, 0x33, 0x44, 0x55];
const PLACE_OF_FUSES: u32 = 0x8000;

struct Model {
    regs: RefCell<Vec<u32>>,
    writes: Vec<(u32, u32)>,
    waited: Cell<u64>,
    /// Loader in the ROM, and what it reports
    rom: Option<u32>,
    firmware: u32,
    b1: bool,
    memory_works: bool,
    flash_works: bool,
    interrupts_reset: bool,
    mac: [u8; 6],
    /// Where the chip stands after a reset: receiving, sending
    heads: (u32, u32),
    /// End of the ring for sending after a reset, if it is another one
    tail: Option<u32>,
    tail_moves: bool,
    /// The second generation: what the firmware reports about its start
    boot: u32,
    listens: bool,
}
impl Model {
    fn second() -> Self {
        let mut m = Self::new(None, false);
        m.boot = 1 << 24 | 1 << 31;
        m.put(0x13000, 0x0007_0007);
        m.put(0x13004, 0x0012_0301);
        m.put(0x1377c, 0x0002_0000);
        m.put(0x12008, u32::from_le_bytes([MAC[0], MAC[1], MAC[2], MAC[3]]));
        m.put(0x1200c, u32::from_le_bytes([MAC[4], MAC[5], 0, 0]));
        m.put(0x03ac, 1);
        m
    }
    fn new(rom: Option<u32>, b1: bool) -> Self {
        let m = Self {
            regs: RefCell::new(vec![0; 0x8000]), writes: Vec::new(), waited: Cell::new(0), rom, firmware: 0x0301_0002, b1,
            memory_works: true, flash_works: true, interrupts_reset: true, mac: MAC, heads: (0, 0), tail: None, tail_moves: true,
            boot: 0, listens: true,
        };
        m.put(REVISION, if b1 { 0xa } else { 2 });
        m.put(FIRMWARE, 0x0300_0001);
        m.put(BOOT_RESULT, rom.unwrap_or(0));
        m.put(CHAIN, 1);
        m.put(MEMORY_LOCK, 1);
        m.put(ADDRESS_HIGH + 8, FILTER_ON | 5);
        m
    }
    fn put(&self, reg: u32, value: u32) {
        self.regs.borrow_mut()[reg as usize / 4] = value;
    }
    fn get(&self, reg: u32) -> u32 {
        self.regs.borrow()[reg as usize / 4]
    }
    fn first(&self, reg: u32) -> usize {
        self.writes.iter().position(|w| w.0 == reg).unwrap()
    }
    fn last(&self, reg: u32) -> usize {
        self.writes.iter().rposition(|w| w.0 == reg).unwrap()
    }
}
impl Bus for Model {
    fn read8(&self, _: u32) -> u8 { unreachable!() }
    fn read16(&self, _: u32) -> u16 { unreachable!() }
    fn write8(&mut self, _: u32, _: u8) { unreachable!() }
    fn write16(&mut self, _: u32, _: u16) { unreachable!() }
    fn wait_us(&self, us: u64) {
        self.waited.set(self.waited.get() + us);
    }
    fn read32(&self, reg: u32) -> u32 {
        self.get(reg)
    }
    fn write32(&mut self, reg: u32, value: u32) {
        self.writes.push((reg, value));
        if reg == TX_TAIL && !self.tail_moves {
            return;
        }
        self.put(reg, value);
        match reg {
            SOFT_RESET if value & RESET != 0 => {
                assert_eq!(value & RESET_OFF, 0);
                self.put(SOFT_RESET, 0);
                self.put(FIRMWARE, self.firmware);
                self.put(FUSES, PLACE_OF_FUSES);
                self.put(RX_HEAD, self.heads.0);
                self.put(TX_HEAD, self.heads.1);
                self.put(TX_TAIL, self.tail.unwrap_or(self.heads.1));
                self.put(CHAIN, 0);
                if let Some(result) = self.rom {
                    self.put(BOOT_RESULT, result);
                }
            }
            PROCESSOR if value == 0x180e0 && self.flash_works => self.put(CHAIN, 0x10),
            MEMORY_COMMAND if value & EXECUTE != 0 => {
                let at = self.get(MEMORY_ADDRESS);
                let m = self.mac;
                self.put(MEMORY_VALUE, match at.wrapping_sub(PLACE_OF_FUSES) {
                    160 => u32::from_be_bytes([m[0], m[1], m[2], m[3]]),
                    164 => u32::from_be_bytes([m[4], m[5], 9, 9]),
                    other => panic!("read at {other:x}"),
                });
                self.put(MEMORY_COMMAND, if self.memory_works { 0 } else { BUSY });
                if self.memory_works {
                    self.put(MEMORY_ADDRESS, at + 4);
                }
            }
            INTERRUPTS if value & INTERRUPT_RESET != 0 && self.interrupts_reset => self.put(reg, value & !INTERRUPT_RESET),
            0x3040 => self.put(reg, self.boot),
            0x0e00 => self.put(0x0e04, u32::from(!self.listens)),
            EVENTS_CLEAR => self.put(EVENTS, self.get(EVENTS) & !value),
            _ => {}
        }
    }
}
const BASES: Bases = Bases { rx: 0x12_3456_7000, tx: 0x9_8765_4000, rx_count: 256, tx_count: 128 };
const CHIP: Chip = Chip { id: 0x07b1, messages: true };

#[test]
fn both_ways_to_start_end_with_a_working_adapter() {
    for rom in [None, Some(0xabba)] {
        for b1 in [false, true] {
            let mut m = Model::new(rom, b1);
            m.heads = (3, 7);
            let started = CHIP.start(&mut m, &BASES).unwrap();
            assert_eq!(started, Started { mac: MAC, rx: 3, tx: 7, firmware: 0x0301_0002 });
            for (reg, value) in [
                (RX_BASE, 0x3456_7000), (RX_BASE + 4, 0x12), (TX_BASE, 0x8765_4000), (TX_BASE + 4, 9),
                (RX_RING, RING_ON | 256), (TX_RING, RING_ON | 128), (RX_BUFFER_SIZE, 2), (RX_TAIL, 3),
                (ADDRESS_LOW, 0x2233_4455), (ADDRESS_HIGH, FILTER_ON | TO_HOST | 0x0211), (ADDRESS_HIGH + 8, TO_HOST | 5),
                (BROADCAST, 0xffff_1001), (MULTICAST_MASK, 1 << 14), (MULTICAST, 0x8001_0fff), (VLAN_MODE, 0xe),
                (0x5710, 320), (0x7910, 160), (RX_PAUSE, 6758 << 16 | 5120), (TX_LIMITS, 3379 << 16 | 2560),
                (RING_LINES, 1 << 31 | 1 << 15), (INTERRUPTS, INTERRUPT_RESET_OFF | 1), (WANTED, 0xf20), (WANTED + 4, 0),
                (TX_BUFFER, 1 << 8 | 1 << 2 | 1), (RX_BUFFER, 1), (PCI_CONTROL_6, 0x404), (MEMORY_LOCK, 1),
            ] {
                assert_eq!(m.get(reg), value, "{reg:x} rom {rom:?} b1 {b1}");
            }
            // Nothing is announced yet, and the cable comes last.
            assert_eq!(m.writes.iter().filter(|w| w.0 == ALLOW).count(), 0);
            assert!(m.last(WANTED) > m.last(RX_RING) && m.first(RX_BASE) > m.last(SOFT_RESET));
            assert!(m.waited.get() < 1_000_000, "{} us", m.waited.get());
        }
    }
}
#[test]
fn only_speeds_that_the_model_has_are_offered() {
    for (id, speeds) in [(0x07b1, 0xf20), (0x00b1, 0xf20), (0x08b1, 0x720), (0x11b1, 0x720), (0x09b1, 0x320), (0x92b1, 0x320)] {
        let mut m = Model::new(None, true);
        Chip { id, messages: false }.start(&mut m, &BASES).unwrap();
        assert_eq!((m.get(WANTED), m.get(INTERRUPTS)), (speeds, INTERRUPT_RESET_OFF), "{id:x}");
    }
}
#[test]
fn what_does_not_work_is_an_error_in_bounded_time() {
    let fails = |change: &dyn Fn(&mut Model), rom| {
        let mut m = Model::new(rom, false);
        change(&mut m);
        let why = CHIP.start(&mut m, &BASES).unwrap_err();
        assert!(m.waited.get() < 12_000_000, "{why}: {} us", m.waited.get());
        assert!(m.writes.iter().all(|w| w.0 != RX_RING || w.1 & RING_ON == 0), "{why}: the ring is on");
        why
    };
    let reasons = [
        fails(&|m| m.put(REVISION, u32::MAX), None),
        fails(&|m| m.put(CHAIN, 0x0600_0000), None),
        fails(&|m| m.flash_works = false, None),
        fails(&|m| m.firmware = 0, None),
        fails(&|m| m.firmware = 0x0105_0006, None),
        fails(&|m| m.put(REVISION, 1), None),
        fails(&|m| m.interrupts_reset = false, None),
        fails(&|m| m.memory_works = false, None),
        fails(&|m| m.mac = [0; 6], None),
        fails(&|m| m.heads = (256, 0), None),
        fails(&|m| (m.tail, m.tail_moves) = (Some(7), false), None),
        fails(&|m| m.rom = Some(0xf1a7), Some(0xabba)),
        fails(&|m| m.rom = Some(0xbad), Some(0xabba)),
        fails(&|m| m.rom = Some(0xdead), Some(0xabba)),
    ];
    let different: std::collections::BTreeSet<_> = reasons.iter().collect();
    assert_eq!(different.len(), reasons.len(), "{reasons:?}");
}
#[test]
fn a_ring_that_is_not_empty_is_emptied_before_it_is_switched_on() {
    let mut m = Model::new(None, true);
    (m.heads, m.tail) = ((0, 5), Some(7));
    assert_eq!(CHIP.start(&mut m, &BASES).unwrap().tx, 5);
    assert_eq!((m.get(TX_HEAD), m.get(TX_TAIL)), (5, 5));
    let on = m.writes.iter().position(|w| w.0 == TX_RING && w.1 & RING_ON != 0).unwrap();
    assert!(m.last(TX_TAIL) < on, "it would send empty entries");
    // The head is what counts, not an end that looks right.
    (m.heads, m.tail) = ((0, 128), Some(0));
    assert!(CHIP.start(&mut m, &BASES).is_err());
}
#[test]
fn after_a_failed_start_it_stays_off_and_can_start_again() {
    let memory = Cell::new(false);
    let allow = |allowed| memory.set(allowed);
    let mut e = Engine::new(CHIP, Model::new(None, true), Rings::allocate().unwrap());
    assert!(!e.transmit(&[1; 60]) && e.link().is_none());
    e.start(allow).unwrap();
    e.regs.put(PRESENT, 1 << 11);
    assert!(e.transmit(&[1; 60]) && e.link() == Some(10_000) && memory.get());
    // The chip keeps the frame. Its firmware does not come back.
    assert!(!e.stuck(0) && e.stuck(5_000));
    e.stop(allow);
    e.regs.firmware = 0;
    assert!(e.start(allow).is_err());
    e.regs.put(PRESENT, 1 << 11);
    let (before, mut out) = (e.regs.writes.len(), Vec::new());
    assert!(!e.transmit(&[1; 60]) && e.link().is_none() && !memory.get());
    e.poll(&mut out);
    assert!((0..100).all(|n| !e.stuck(6_000 + n * 10_000)) && out.is_empty());
    assert_eq!(e.regs.writes.len(), before, "nobody touches the chip");
    // Pulled out, or started again
    e.stop(allow);
    e.regs.firmware = 0x0301_0002;
    e.start(allow).unwrap();
    assert!(e.transmit(&[1; 60]) && memory.get());
}
#[test]
fn a_mapping_is_only_used_again_if_it_is_large_enough() {
    let (first, second) = (CHIP.pages(), SECOND.pages());
    assert!(first * 4096 > 0x8480 && second * 4096 > 0x14000 + 16 * 256);
    let small = Mapping { physical: 0xf000_0000, base: 0x1000, pages: first };
    assert_eq!((small.serves(0xf000_0000, first), small.serves(0xf000_0000, second)), (Some(0x1000), None));
    let large = Mapping { pages: second, ..small };
    assert_eq!((large.serves(0xf000_0000, first), large.serves(0xe000_0000, first)), (Some(0x1000), None));
}
#[test]
fn link_and_interrupts() {
    let mut m = Model::new(None, true);
    for (now, speed) in [(0, None), (1 << 5, Some(100)), (1 << 8, Some(1000)), (1 << 9, Some(2500)), (1 << 10, Some(5000)), (1 << 11, Some(10_000)), (u32::MAX, None)] {
        m.put(PRESENT, now);
        assert_eq!(CHIP.link(&m), speed);
    }
    assert!(!Chip::events(&mut m));
    m.put(EVENTS, u32::MAX);
    assert!(!Chip::events(&mut m), "pulled out");
    assert!(m.writes.is_empty(), "another device on the line");
    m.put(EVENTS, 1);
    assert!(Chip::events(&mut m));
    assert_eq!((m.get(EVENTS), m.get(ALLOW)), (0, 1));
}
#[test]
fn stopping_switches_everything_off() {
    let mut m = Model::new(None, true);
    CHIP.start(&mut m, &BASES).unwrap();
    CHIP.stop(&mut m);
    assert_eq!((m.get(RX_RING) | m.get(TX_RING)) & RING_ON, 0);
    assert_eq!((m.get(RX_BUFFER) & 1, m.get(TX_BUFFER) & 1, m.get(WANTED), m.get(FORBID)), (0, 0, 0, u32::MAX));
}

const SECOND: Chip = Chip { id: 0x14c0, messages: true };
#[test]
fn the_second_generation_starts_in_its_own_way() {
    let mut m = Model::second();
    let started = SECOND.start(&mut m, &BASES).unwrap();
    assert_eq!(started, Started { mac: MAC, rx: 0, tx: 0, firmware: 0x0103_0012 });
    for (reg, value) in [
        (0x12010, 1), (0x12018, 0xffe1), (0x12a58, 0x0081_8180), (RX_RING, RING_ON | 256), (TX_RING, RING_ON | 128),
        (ADDRESS_LOW, 0x2233_4455), (ADDRESS_HIGH, FILTER_ON | TO_HOST | 1 << 22 | 0x0211), (0x50f0, 1),
        (0x7110, 0xfff0_0640), (0x7910, 128), (0x5710, 192), (TX_BUFFER, 1 << 9 | 1 << 8 | 1 << 2 | 1), (RX_BUFFER, 1),
        (0x799c, 0), (0x79b8, 0x0303_0303), (0x590c, 0x3333_3333), (0x54c8, 0x1ff), (0x6ff0, 0xffff), (0x7a1c, 1 << 8),
        // Rules begin with number 16.
        (0x14100, 0), (0x14104, 0x6f), (0x14108, 1), (0x14118, 0), (0x14480, 0), (0x14484, 7 << 29), (0x14488, 0x181),
        (0x144f0, 7 << 29), (0x5104, 1 << 11), (0x03ac, 1), (TX_SPLIT, 0), (INTERRUPTS, INTERRUPT_RESET_OFF | 1),
    ] {
        assert_eq!(m.get(reg), value, "{reg:x}");
    }
    // Registers that only the first has
    assert!(m.writes.iter().all(|w| ![SOFT_RESET, PROCESSOR, PCI_CONTROL_6, TX_REQUESTS, RSS_HASH, WANTED].contains(&w.0)));
    assert!(m.last(0x12018) > m.last(RX_RING));
    SECOND.stop(&mut m);
    assert_eq!((m.get(0x12010), m.get(0x12018), (m.get(RX_RING) | m.get(TX_RING)) & RING_ON), (4, 0, 0));
}
#[test]
fn the_second_generation_has_its_speeds_and_faults() {
    for (id, speeds) in [(0x04c0, 0xffe1), (0x93c0, 0x7fe1), (0x12c0, 0x1fe1), (0x11c0, 0x07e1)] {
        let mut m = Model::second();
        Chip { id, messages: false }.start(&mut m, &BASES).unwrap();
        assert_eq!(m.get(0x12018), speeds, "{id:x}");
    }
    let mut m = Model::second();
    for (rate, speed) in [(0, None), (1, Some(10)), (2, Some(100)), (3, Some(1000)), (4, Some(2500)), (5, Some(5000)), (6, Some(10_000)), (15, None)] {
        m.put(0x13014, rate << 4 | 1);
        assert_eq!(SECOND.link(&m), speed);
    }
    let fails = |change: &dyn Fn(&mut Model)| {
        let mut m = Model::second();
        change(&mut m);
        let why = SECOND.start(&mut m, &BASES).unwrap_err();
        assert!(m.waited.get() < 12_000_000, "{why}: {} us", m.waited.get());
        assert!(m.writes.iter().all(|w| w.0 != RX_RING || w.1 & RING_ON == 0), "{why}: the ring is on");
        // Also a chip that does not listen can be stopped.
        SECOND.stop(&mut m);
        why
    };
    let reasons = [
        fails(&|m| m.put(0x3040, u32::MAX)),
        fails(&|m| m.boot = 0),
        fails(&|m| m.boot = 1 << 24),
        fails(&|m| m.boot = 1 << 24 | 1 << 29),
        fails(&|m| m.put(0x0f00, 1)),
        fails(&|m| m.put(0x13000, 0x0008_0007)),
        fails(&|m| m.interrupts_reset = false),
        fails(&|m| m.listens = false),
        fails(&|m| (m.put(0x12008, 0), m.put(0x1200c, 0)).0),
        fails(&|m| m.put(0x03ac, 0)),
    ];
    let different: std::collections::BTreeSet<_> = reasons.iter().collect();
    assert_eq!(different.len(), reasons.len(), "{reasons:?}");
}

fn ready(rx: usize, tx: usize) -> (Model, Rings) {
    let (mut m, mut r) = (Model::new(None, true), Rings::allocate().unwrap());
    r.begin(&mut m, rx, tx);
    (m, r)
}
/// What the chip does with a frame from the cable
fn arrive(r: &Rings, i: usize, length: usize, state: u32, kind: u32, fill: u8) {
    unsafe {
        let entry = (r.bases().rx as *mut [u32; 4]).add(i);
        let [low, high, state_before, _] = *entry;
        assert_eq!(state_before, 0, "the buffer is not free");
        let buffer = (u64::from(high) << 32 | u64::from(low)) as *mut u8;
        std::slice::from_raw_parts_mut(buffer, 2048).fill(fill);
        *entry = [kind, 0x1234, (length as u32) << 16 | state, 0];
    }
}
#[test]
fn receives_across_the_end_of_the_ring() {
    let (mut m, mut r) = ready(250, 0);
    assert_eq!(m.get(RX_TAIL), 249);
    for turn in 0..600usize {
        let (i, mut out) = ((250 + turn) % RX, Vec::new());
        r.poll(&mut m, &mut out);
        assert!(out.is_empty());
        arrive(&r, i, 60, 3, 0, turn as u8);
        r.poll(&mut m, &mut out);
        assert_eq!(out, [vec![turn as u8; 60]]);
        assert_eq!(m.get(RX_TAIL) as usize, i, "one buffer stays here");
    }
}
#[test]
fn drops_what_is_damaged_or_too_long() {
    let (mut m, mut r) = ready(0, 0);
    arrive(&r, 0, 60, 3 | 1 << 2, 0, 1); // damaged on the way
    arrive(&r, 1, 60, 3, 1 << 12, 2); // not stored
    arrive(&r, 2, 2048, 1, 0, 3); // three buffers
    arrive(&r, 3, 4096, 1, 0, 3);
    arrive(&r, 4, 60, 3, 0, 3);
    arrive(&r, 5, 9, 3, 0, 4); // too short
    arrive(&r, 6, 5000, 3, 0, 5); // longer than a buffer
    arrive(&r, 7, 1518, 3, 0, 6);
    let mut out = Vec::new();
    r.poll(&mut m, &mut out);
    assert_eq!(out, [vec![6; 1518]]);
    assert_eq!(m.get(RX_TAIL), 7);
}
#[test]
fn sends_until_the_ring_is_full() {
    let (mut m, mut r) = ready(0, 120);
    m.put(TX_HEAD, 120);
    assert_eq!(r.oldest(&m), None);
    for n in 0..TX - 1 {
        let data = vec![n as u8; 14 + n];
        assert!(r.transmit(&mut m, &data));
        let i = (120 + n) % TX;
        assert_eq!(m.get(TX_TAIL) as usize, (i + 1) % TX);
        let [low, high, first, second] = unsafe { *(r.bases().tx as *const [u32; 4]).add(i) };
        let length = data.len().max(60);
        assert_eq!((first, second), (0x08a0_0001 | (length as u32) << 4, (length as u32) << 14));
        let sent = unsafe { std::slice::from_raw_parts((u64::from(high) << 32 | u64::from(low)) as *const u8, length) };
        assert!(sent[..data.len()] == data && sent[data.len()..].iter().all(|b| *b == 0), "old data goes out");
    }
    assert!(!r.transmit(&mut m, &[1; 60]));
    assert_eq!(r.oldest(&m), Some(120));
    // A place that cannot be true is not believed: beyond the ring, or gone
    for head in [TX as u32, u32::MAX] {
        m.put(TX_HEAD, head);
        assert!(!r.transmit(&mut m, &[1; 60]));
    }
    m.put(TX_HEAD, 122);
    assert!(r.transmit(&mut m, &[1; 60]) && r.transmit(&mut m, &[1; 60]) && !r.transmit(&mut m, &[1; 60]));
    assert_eq!(r.oldest(&m), Some(122));
    m.put(TX_HEAD, m.get(TX_TAIL));
    assert_eq!(r.oldest(&m), None);
    assert!(!r.transmit(&mut m, &[]) && !r.transmit(&mut m, &[0; 1519]));
}
