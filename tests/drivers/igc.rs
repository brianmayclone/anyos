//! The start of the Intel I210 to I226 against a register model.
//! rustc --edition 2021 --test tests/drivers/igc.rs && ./igc
#![allow(dead_code)]
#[path = "../../drivers/network/bus.rs"]
mod bus;
#[path = "."]
mod igc {
    #[path = "../../drivers/network/igc/chip.rs"]
    pub mod chip;
}
use bus::Bus;
use igc::chip;
use std::{cell::Cell, collections::BTreeMap};

const MAC: [u8; 6] = [2, 0x11, 0x22, 0x33, 0x44, 0x55];
const RINGS: (u64, u64) = (0x1_2345_6000, 0x2_3456_7000);
const ON: u32 = 1 << 25;

struct Model {
    regs: BTreeMap<u32, u32>,
    now: Cell<u64>,
    /// Not to be touched before
    busy_until: u64,
    pending: Cell<u32>,
    /// An event that comes up right after the next acknowledgement
    arrives: Cell<u32>,
    allowed: u32,
    messages: Cell<u32>,
    queues_work: bool,
    address_loaded: bool,
    dead: bool,
    link: bool,
    /// Register 0 of the port, which outlives the reset
    port: u16,
    number: u32,
    /// Interrupt registers at 0xc0, and nothing at 0x1500
    old: bool,
}

impl Model {
    fn new() -> Self {
        let mut m = Self {
            regs: BTreeMap::new(),
            now: Cell::new(0),
            busy_until: 0,
            pending: Cell::new(0),
            arrives: Cell::new(0),
            allowed: 0,
            messages: Cell::new(0),
            queues_work: true,
            address_loaded: true,
            dead: false,
            link: false,
            port: 0x1940,
            number: 0,
            old: false,
        };
        // Left behind by another system: receiver on with rings of its own,
        // forced speed, divided buffers.
        for (at, value) in [
            (0, 0x1800),
            (0x100, 2),
            (0x2800, 0xdead_0000),
            (0x2828, ON),
            (0x2818, 77),
            (0x2404, 0x3f),
            (0x3404, 1),
        ] {
            m.regs.insert(at, value);
        }
        m
    }
    fn at(&self, reg: u32) -> u32 {
        self.regs.get(&reg).copied().unwrap_or(0)
    }
    fn announce(&self) {
        if self.pending.get() & self.allowed != 0 {
            self.messages.set(self.messages.get() + 1);
        }
    }
}

impl Bus for Model {
    fn read32(&self, reg: u32) -> u32 {
        assert!(
            reg % 4 == 0 && self.now.get() >= self.busy_until,
            "{reg:x} during the reset"
        );
        if self.dead {
            return u32::MAX;
        }
        match reg {
            0x8 => u32::from(self.link) << 1 | if self.at(0) & 4 == 0 { 1 << 19 } else { 0 },
            0x10 => 1 << 9,
            0x1500 if self.old => 0,
            0xc0 | 0x1500 if self.old == (reg == 0xc0) => self.pending.replace(self.arrives.take()),
            0x12014 => {
                let word = (self.at(reg) >> 2) as usize * 2;
                u32::from(u16::from_le_bytes([MAC[word], MAC[word + 1]])) << 16 | 2
            }
            _ => self.at(reg),
        }
    }
    fn write32(&mut self, reg: u32, value: u32) {
        assert!(
            reg % 4 == 0 && self.now.get() >= self.busy_until,
            "{reg:x} during the reset"
        );
        match reg {
            0 if value & 1 << 26 != 0 => {
                assert_ne!(self.at(0) & 4, 0, "memory accesses were not ended first");
                // The division of the buffers outlives the reset.
                self.regs.retain(|at, _| matches!(at, 0x2404 | 0x3404));
                if self.address_loaded {
                    self.regs
                        .insert(0x5400, u32::from_le_bytes([MAC[0], MAC[1], MAC[2], MAC[3]]));
                    self.regs
                        .insert(0x5404, 1 << 31 | u32::from(MAC[5]) << 8 | u32::from(MAC[4]));
                }
                self.allowed = 0;
                self.busy_until = self.now.get() + 10_000;
            }
            0xd0 | 0x1508 if self.old == (reg == 0xd0) => {
                self.allowed |= value;
                self.announce();
            }
            0x20 => {
                let answer = if value >> 21 & 31 != self.number {
                    1 << 30
                } else if value & 1 << 26 != 0 {
                    self.port = value as u16;
                    // Looking for a partner has begun.
                    self.link |= self.port & 0x1e00 == 0x1200;
                    self.port &= !0x0200;
                    0
                } else {
                    self.port.into()
                };
                self.regs.insert(reg, 1 << 28 | answer);
            }
            0xd8 | 0x150c if self.old == (reg == 0xd8) => self.allowed &= !value,
            // Ignored while the queue is off.
            0x2818 | 0x3818 if value != 0 && self.at(reg + 0x10) & ON == 0 => {}
            0x2828 | 0x3828 if !self.queues_work => {}
            _ => {
                self.regs.insert(reg, value);
            }
        }
    }
    fn wait_us(&self, us: u64) {
        self.now.set(self.now.get() + us);
    }
    fn read8(&self, _: u32) -> u8 {
        unreachable!()
    }
    fn read16(&self, _: u32) -> u16 {
        unreachable!()
    }
    fn write8(&mut self, _: u32, _: u8) {
        unreachable!()
    }
    fn write16(&mut self, _: u32, _: u16) {
        unreachable!()
    }
}

fn start(m: &mut Model, old: bool) -> bus::Result<[u8; 6]> {
    m.old = old;
    chip::start(m, old, u32::from(old), RINGS.0, RINGS.1, 256)
}

#[test]
fn both_queues_run_with_all_buffers() {
    for old in [false, true] {
        let mut m = Model::new();
        m.number = u32::from(old);
        assert_eq!(start(&mut m, old), Ok(MAC));
        // The port was asleep.
        assert_eq!((m.link, m.port), (true, 0x1140));
        assert_eq!((m.at(0x2828) & ON, m.at(0x3828) & ON), (ON, ON));
        assert_eq!(
            (m.at(0x2800), m.at(0x2804), m.at(0x2808)),
            (0x2345_6000, 1, 4096)
        );
        assert_eq!(
            (m.at(0x3800), m.at(0x3804), m.at(0x3808)),
            (0x3456_7000, 2, 4096)
        );
        assert_eq!((m.at(0x2810), m.at(0x2818), m.at(0x3818)), (0, 255, 0));
        assert_eq!((m.at(0x100) & 2, m.at(0x400) & 2), (2, 2));
        // Speed is negotiated and memory accesses are allowed again.
        assert_eq!(m.at(0) & 0x1844, 0x40);
        let divided = if old { (0x3f, 1) } else { (0xa2, 0x0400_0014) };
        assert_eq!((m.at(0x2404), m.at(0x3404)), divided);
    }
}

#[test]
fn a_working_link_is_left_alone() {
    let mut m = Model::new();
    m.link = true;
    start(&mut m, false).unwrap();
    assert_eq!(m.port, 0x1940);
    // A port that does not answer is no reason to give up the adapter.
    let mut m = Model::new();
    m.number = 7;
    assert_eq!(start(&mut m, false), Ok(MAC));
}

#[test]
fn the_address_comes_from_the_settings_if_the_chip_did_not_load_it() {
    let mut m = Model::new();
    m.address_loaded = false;
    assert_eq!(start(&mut m, false), Ok(MAC));
    assert_eq!((m.at(0x5400), m.at(0x5404)), (0x3322_1102, 0x8000_5544));
}

#[test]
fn a_dead_chip_or_queue_is_an_error() {
    let mut m = Model::new();
    m.dead = true;
    assert!(start(&mut m, false).is_err());
    let mut m = Model::new();
    m.queues_work = false;
    assert!(start(&mut m, false).is_err());
}

#[test]
fn a_stopped_chip_is_noticed_and_starts_anew() {
    for old in [false, true] {
        let mut m = Model::new();
        m.number = u32::from(old);
        start(&mut m, old).unwrap();
        assert!(chip::works(&m));
        for (at, bit) in [(0x100, 2), (0x400, 2), (0x3828, ON)] {
            let value = m.at(at);
            m.regs.insert(at, value & !bit);
            assert!(!chip::works(&m), "{at:x}");
            chip::stop(&mut m, chip::interrupts(old));
            assert_eq!(start(&mut m, old), Ok(MAC));
            assert!(chip::works(&m));
        }
    }
}

#[test]
fn nothing_runs_after_the_stop() {
    for old in [false, true] {
        let mut m = Model::new();
        m.number = u32::from(old);
        let at = chip::interrupts(old);
        start(&mut m, old).unwrap();
        chip::listen(&mut m, at);
        chip::stop(&mut m, at);
        assert_eq!(
            (
                m.at(0x100),
                m.at(0x400),
                m.at(0x2828),
                m.at(0x3828),
                m.allowed
            ),
            (0, 0, 0, 0, 0)
        );
    }
}

#[test]
fn an_event_during_the_acknowledgement_is_announced_again() {
    for old in [false, true] {
        let mut m = Model::new();
        m.number = u32::from(old);
        let at = chip::interrupts(old);
        start(&mut m, old).unwrap();
        m.pending.set(1 << 7);
        chip::listen(&mut m, at);
        assert_eq!(m.messages.get(), 1, "one that waits already");
        m.arrives.set(1 << 7);
        assert_eq!(chip::events(&mut m, at), Some(true));
        assert_eq!(m.messages.get(), 2);
        assert_eq!(chip::events(&mut m, at), Some(true));
        assert_eq!((chip::events(&mut m, at), m.messages.get()), (None, 2));
        m.pending.set(1 << 2);
        assert_eq!(
            chip::events(&mut m, at),
            Some(false),
            "only the link changed"
        );
        m.dead = true;
        assert_eq!(chip::events(&mut m, at), None);
    }
}

#[test]
fn only_whole_frames_without_errors_are_taken() {
    assert_eq!(chip::received(0, 64), None);
    assert_eq!(chip::received(3, 64), Some(64));
    assert_eq!(chip::received(1, 64), Some(0));
    assert_eq!(chip::received(1 << 31 | 3, 64), Some(0));
    assert_eq!(chip::sending(60), (0x2b30_003c, 60 << 14));
}
