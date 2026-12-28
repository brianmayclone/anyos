// SPDX-License-Identifier: MIT
//! Configuration space of an audio controller as firmware may leave it.
#[path = "../../drivers/audio/hda_pci.rs"]
mod hda_pci;
use hda_pci::{address, open, unassigned, wake, Config, WINDOW};
use std::{cell::RefCell, rc::Rc};

const PLACE: u64 = 0x42_0220_0000;
const POWER: u8 = 0x50;

struct State {
    bytes: [u8; 256],
    forgets: bool,
    stuck: Option<u8>,
    second: u32,
}
#[derive(Clone)]
struct Fake(Rc<RefCell<State>>);

impl Fake {
    /// 16 KiB of registers and `second` bytes for the signal processor
    fn new(bars: [u64; 2], command: u16, power: u16, second: u32) -> Self {
        let f = Fake(Rc::new(RefCell::new(State { bytes: [0; 256], forgets: false, stuck: None, second })));
        for (at, bar) in [(0x10, bars[0]), (0x20, bars[1])] {
            if at == 0x10 || second != 0 {
                f.put(at, bar as u32 | 4, 4);
                f.put(at + 4, (bar >> 32) as u32, 4);
            }
        }
        f.put(4, command.into(), 2);
        f.put(POWER + 4, power.into(), 2);
        f
    }
    fn put(&self, at: u8, value: u32, width: u8) {
        let at = usize::from(at);
        self.0.borrow_mut().bytes[at..at + usize::from(width)]
            .copy_from_slice(&value.to_le_bytes()[..width.into()]);
    }
    fn image(&self) -> [u8; 256] {
        self.0.borrow().bytes
    }
}

impl Config for Fake {
    fn read(&self, at: u8, width: u8) -> u32 {
        let mut value = [0; 4];
        value[..width.into()].copy_from_slice(&self.0.borrow().bytes[at.into()..usize::from(at + width)]);
        u32::from_le_bytes(value)
    }
    fn write(&self, at: u8, width: u8, value: u32) {
        assert_eq!(at % width, 0);
        if self.0.borrow().stuck == Some(at) {
            return;
        }
        let mut value = value;
        if (0x10..0x28).contains(&at) {
            assert_eq!(self.read(4, 2) & 2, 0, "address changed while in use");
            assert_eq!(self.read(POWER + 4, 2) & 3, 0, "address written while asleep");
            let size = match at { 0x10 => 0x4000, 0x20 => self.0.borrow().second, _ => 0 };
            if size != 0 {
                value = value & !(size - 1) | 4;
            } else if self.0.borrow().second == 0 && at >= 0x20 || (0x18..0x20).contains(&at) {
                value = 0;
            }
        }
        if at == 4 && value & 2 != 0 {
            assert_ne!((self.read(0x10, 4) & !15, self.read(0x14, 4)), (0, 0), "registers at zero");
            if self.0.borrow().second != 0 {
                assert_ne!((self.read(0x20, 4) & !15, self.read(0x24, 4)), (0, 0), "window at zero");
            }
        }
        let wakes = at == POWER + 4 && self.read(at, 2) & 3 != 0 && value & 3 == 0;
        self.put(at, value, width);
        if wakes && self.0.borrow().forgets {
            for at in [0x10, 0x20] {
                self.put(at, 4, 4);
                self.put(at + 4, 0, 4);
            }
            self.put(4, 0, 2);
        }
    }
    fn wait(&self, _: u64) {}
}

#[test]
fn a_ready_controller_is_left_alone() {
    let f = Fake::new([0x60_0000_0000, 0x60_0010_0000], 6, 0, 1 << 20);
    let before = f.image();
    wake(&f, Some(POWER)).unwrap();
    assert!(!unassigned(&f));
    open(f.clone(), None).unwrap().keep();
    assert_eq!(f.image(), before);
    assert_eq!(address(&f), Some(0x60_0000_0000));
}

#[test]
fn a_closed_window_is_opened_and_closed_again_on_failure() {
    let f = Fake::new([0x60_0000_0000, 0x60_0010_0000], 0, 0, 1 << 20);
    let before = f.image();
    let access = open(f.clone(), None).unwrap();
    assert_eq!(f.read(4, 2), 2);
    drop(access);
    assert_eq!(f.image(), before);
}

#[test]
fn missing_addresses_are_given_and_taken_back() {
    let f = Fake::new([0, 0], 0, 0, 1 << 20);
    let before = f.image();
    assert!(unassigned(&f) && address(&f).is_none());
    assert!(open(f.clone(), None).is_err());
    assert_eq!(f.image(), before);
    let access = open(f.clone(), Some(PLACE)).unwrap();
    assert_eq!(address(&f), Some(PLACE));
    assert_eq!((f.read(0x20, 4), f.read(0x24, 4)), ((PLACE + WINDOW) as u32 | 4, 0x42));
    // The driver has switched DMA on before it failed.
    f.write(4, 2, 6);
    drop(access);
    assert_eq!(f.image(), before);
}

#[test]
fn only_the_missing_window_moves() {
    let f = Fake::new([0x60_0000_0000, 0], 0, 0, 1 << 20);
    assert!(unassigned(&f));
    open(f.clone(), Some(PLACE)).unwrap().keep();
    assert_eq!(address(&f), Some(0x60_0000_0000));
    assert_eq!(f.read(0x20, 4), (PLACE + WINDOW) as u32 | 4);
    // A controller without a signal processor has no second window.
    let f = Fake::new([0, 0], 0, 0, 0);
    open(f.clone(), Some(PLACE)).unwrap().keep();
    assert_eq!((address(&f), f.read(0x20, 4)), (Some(PLACE), 0));
}

#[test]
fn a_window_that_does_not_fit_or_stick_is_refused() {
    let f = Fake::new([0, 0], 0, 0, 2 << 20);
    let before = f.image();
    assert!(open(f.clone(), Some(PLACE)).is_err());
    assert_eq!(f.image(), before);
    for stuck in [0x14, 4] {
        let f = Fake::new([0, 0], 0, 0, 1 << 20);
        let before = f.image();
        f.0.borrow_mut().stuck = Some(stuck);
        assert!(open(f.clone(), Some(PLACE)).is_err());
        assert_eq!(f.image(), before);
    }
}

#[test]
fn waking_keeps_the_addresses() {
    for forgets in [false, true] {
        let f = Fake::new([0x60_0000_0000, 0x60_0010_0000], 2, 0x8103, 1 << 20);
        f.0.borrow_mut().forgets = forgets;
        wake(&f, Some(POWER)).unwrap();
        assert_eq!(f.read(POWER + 4, 2), 0x100);
        assert_eq!((address(&f), f.read(4, 2)), (Some(0x60_0000_0000), 2));
    }
    let f = Fake::new([0, 0], 0, 3, 1 << 20);
    f.0.borrow_mut().stuck = Some(POWER + 4);
    assert!(wake(&f, Some(POWER)).is_err());
    let f = Fake::new([0, 0], 0xffff, 0xffff, 1 << 20);
    assert!(wake(&f, Some(POWER)).is_err() && open(f, None).is_err());
}
