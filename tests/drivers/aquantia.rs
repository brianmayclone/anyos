//! The start sequence and rings of the AQtion chips against a register model.
//! rustc --edition 2021 --test tests/drivers/aquantia.rs && ./aquantia
#![allow(dead_code)]
extern crate alloc;
#[path = "../../drivers/network/bus.rs"]
mod bus;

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
    use crate::bus;
    #[path = "../../drivers/network/aquantia/chip.rs"]
    pub mod chip;
    #[path = "../../drivers/network/aquantia/registers.rs"]
    pub mod registers;
    #[path = "../../drivers/network/aquantia/rings.rs"]
    pub mod rings;
}
use aquantia::{chip::*, registers::*, rings::*};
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
    heads: (u32, u32),
}
impl Model {
    fn new(rom: Option<u32>, b1: bool) -> Self {
        let m = Self {
            regs: RefCell::new(vec![0; 0x4000]), writes: Vec::new(), waited: Cell::new(0), rom, firmware: 0x0301_0002, b1,
            memory_works: true, flash_works: true, interrupts_reset: true, mac: MAC, heads: (0, 0),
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
        self.put(reg, value);
        match reg {
            SOFT_RESET if value & RESET != 0 => {
                assert_eq!(value & RESET_OFF, 0);
                self.put(SOFT_RESET, 0);
                self.put(FIRMWARE, self.firmware);
                self.put(FUSES, PLACE_OF_FUSES);
                (self.put(RX_HEAD, self.heads.0), self.put(TX_TAIL, self.heads.1));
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
        fails(&|m| m.rom = Some(0xf1a7), Some(0xabba)),
        fails(&|m| m.rom = Some(0xbad), Some(0xabba)),
        fails(&|m| m.rom = Some(0xdead), Some(0xabba)),
    ];
    let different: std::collections::BTreeSet<_> = reasons.iter().collect();
    assert_eq!(different.len(), reasons.len(), "{reasons:?}");
}
#[test]
fn link_and_interrupts() {
    let mut m = Model::new(None, true);
    for (now, speed) in [(0, None), (1 << 5, Some(100)), (1 << 8, Some(1000)), (1 << 9, Some(2500)), (1 << 10, Some(5000)), (1 << 11, Some(10_000)), (u32::MAX, None)] {
        m.put(PRESENT, now);
        assert_eq!(Chip::link(&m), speed);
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
