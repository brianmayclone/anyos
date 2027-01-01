// SPDX-License-Identifier: MIT
//! A model of an ELAN touchpad on I2C, from the reset to the pointer.
//! rustc --edition 2021 --test tests/drivers/elan_i2c.rs
#[path = "../../drivers/input/elan_i2c.rs"]
mod elan_i2c;
#[path = "../../drivers/input/touch.rs"]
#[allow(dead_code)]
mod touch;

use elan_i2c::{begin, release, reset, sleep, Decoder, Io, Pad};
use std::collections::HashMap;
use touch::Event;

struct Model {
    registers: HashMap<u16, [u8; 2]>,
    /// Written values in their order
    written: Vec<(u16, u16)>,
    waited: u32,
    answer: bool,
    transfers: usize,
    silent_after: Option<usize>,
}
impl Model {
    fn new(product: u16, pattern: [u8; 2], chip: u8, clickpad: bool) -> Self {
        let mut registers: HashMap<u16, [u8; 2]> = [
            (0x100, pattern),
            (0x101, product.to_le_bytes()),
            (0x104, [if clickpad { 0x10 } else { 0 }, 1]),
            (0x106, 3200u16.to_le_bytes()),
            (0x107, 1800u16.to_le_bytes()),
        ]
        .into();
        // The number of the chip has two places.
        if matches!(pattern, [0xff, 0xff] | [_, 0]) {
            registers.insert(0x110, [chip, 0x77]);
        } else {
            registers.insert(0x103, [0, chip]);
        }
        Self { registers, written: Vec::new(), waited: 0, answer: false, transfers: 0, silent_after: None }
    }
    fn start(&mut self) -> Option<Pad> {
        reset(self)?;
        self.wait(100);
        begin(self)
    }
}
impl Io for Model {
    fn transfer(&mut self, tx: &[u8], rx: &mut [u8]) -> Option<()> {
        self.transfers += 1;
        if self.silent_after.is_some_and(|n| self.transfers > n) {
            return None;
        }
        match *tx {
            [] => {
                assert!(self.answer && rx.len() == 2, "nothing to read");
                self.answer = false;
                rx.fill(0);
            }
            [a, b] => match (u16::from_le_bytes([a, b]), rx.len()) {
                (1, 30) | (2, 158) => rx.fill(0x5a),
                (register, 2) => rx.copy_from_slice(self.registers.get(&register).unwrap_or_else(|| panic!("{register:#x}"))),
                other => panic!("{other:x?}"),
            },
            [a, b, c, d] => {
                assert!(rx.is_empty());
                let (register, value) = (u16::from_le_bytes([a, b]), u16::from_le_bytes([c, d]));
                assert!(matches!((register, value), (5, 0x100 | 0x800 | 0x801) | (0x300, 1)), "writes {register:#x} {value:#x}");
                self.answer |= value == 0x100;
                self.written.push((register, value));
            }
            _ => panic!("{tx:x?}"),
        }
        Some(())
    }
    fn wait(&mut self, ms: u32) {
        self.waited += ms;
    }
}

#[test]
fn starts_old_and_new_ones() {
    for (pattern, chip, length) in [([0xff, 0xff], 7, 34), ([0, 0], 8, 34), ([0, 1], 0x0e, 34), ([0, 2], 0x13, 39)] {
        let mut m = Model::new(0x31, pattern, chip, true);
        let pad = m.start().unwrap();
        assert_eq!(pad, Pad { product: 0x31, chip: chip.into(), size: (3200, 1800), clickpad: true, length });
        assert_eq!((&m.written[..], m.waited), (&[(5, 0x100), (0x300, 1), (5, 0x800)][..], 100));
        sleep(&mut m);
        assert_eq!(m.written.last(), Some(&(5, 0x801)));
    }
    // ASUS: awake first
    for (product, pattern, chip) in [(6, [0, 1], 0x0e), (0x26, [0, 0], 8)] {
        let mut m = Model::new(product, pattern, chip, false);
        assert!(!m.start().unwrap().clickpad);
        assert_eq!((&m.written[..], m.waited), (&[(5, 0x100), (5, 0x800), (0x300, 1)][..], 300));
    }
}

/// Another driver may go on with it, so it must not stay asleep or in a mode
/// that only this one understands.
#[test]
fn a_start_that_fails_leaves_it_awake_and_reset() {
    let mut whole = Model::new(0x31, [0, 2], 0x13, true);
    whole.start();
    for after in 0..whole.transfers {
        let mut m = Model::new(0x31, [0, 2], 0x13, true);
        m.silent_after = Some(after);
        assert!(m.start().is_none());
        m.silent_after = None;
        release(&mut m);
        assert!(m.written.ends_with(&[(5, 0x100), (5, 0x800)]) && !m.answer, "{after}: {:x?}", m.written);
        assert!(!m.written.contains(&(5, 0x801)));
        assert!(m.start().is_some(), "{after}");
    }
}

#[test]
fn does_not_start_what_is_none() {
    let mut whole = Model::new(0x31, [0, 2], 0x13, true);
    whole.start();
    for after in 0..whole.transfers {
        let mut m = Model::new(0x31, [0, 2], 0x13, true);
        m.silent_after = Some(after);
        assert!(m.start().is_none(), "{after}");
    }
    for size in [0u16, 99, 0xffff] {
        for register in [0x106, 0x107] {
            let mut m = Model::new(0x31, [0, 2], 0x13, true);
            m.registers.insert(register, size.to_le_bytes());
            assert!(m.start().is_none(), "{size}");
        }
    }
}

struct Bench {
    decoder: Decoder,
    fine: bool,
    now: u32,
    events: Vec<Event>,
}
impl Bench {
    fn new(fine: bool, clickpad: bool) -> Self {
        let pattern = [0, if fine { 2 } else { 1 }];
        let pad = Model::new(0x31, pattern, 0x10, clickpad).start().unwrap();
        Self { decoder: Decoder::new(pad), fine, now: 0, events: Vec::new() }
    }
    /// Fingers with their number, counted from the upper left corner
    fn report(&self, fingers: &[(usize, u32, u32)], keys: u8) -> Vec<u8> {
        let mut r = vec![0; if self.fine { 39 } else { 34 }];
        r[0] = r.len() as u8;
        r[2] = if self.fine { 0x60 } else { 0x5d };
        r[3] = keys;
        for (i, &(number, x, y)) in fingers.iter().enumerate() {
            let y = 1800 - y;
            r[3] |= 8 << number;
            let place = if self.fine {
                [(x >> 8) as u8, x as u8, (y >> 8) as u8, y as u8, 40]
            } else {
                [(x >> 8 << 4 | y >> 8) as u8, x as u8, y as u8, 0x22, 40]
            };
            r[4 + 5 * i..9 + 5 * i].copy_from_slice(&place);
        }
        r
    }
    fn raw(&mut self, report: &[u8]) -> bool {
        self.now += 10;
        let events = &mut self.events;
        self.decoder.take(report, self.now, (1920, 1080), |e| events.push(e))
    }
    fn send(&mut self, fingers: &[(usize, u32, u32)], keys: u8) {
        let report = self.report(fingers, keys);
        assert!(self.raw(&report));
    }
    fn taken(&mut self) -> (i32, i32, i32, Vec<u8>) {
        let all = std::mem::take(&mut self.events);
        let mut buttons: Vec<u8> = all.iter().map(|e| e.3).collect();
        buttons.dedup();
        (all.iter().map(|e| e.0).sum(), all.iter().map(|e| e.1).sum(), all.iter().map(|e| e.2).sum(), buttons)
    }
}

#[test]
fn fingers_move_scroll_and_tap() {
    for fine in [false, true] {
        let mut b = Bench::new(fine, true);
        // Half of the width, a quarter of the height
        for i in 0..=20 {
            b.send(&[(0, 800 + 80 * i, 400 + 22 * i)], 0);
        }
        let (x, y, wheel, buttons) = b.taken();
        assert!((945..=961).contains(&x) && (255..=265).contains(&y), "{x} {y}");
        assert_eq!((wheel, buttons), (0, vec![0]));
        b.send(&[], 0);
        b.taken();
        for i in 0..=10 {
            b.send(&[(0, 800, 400 + 60 * i), (1, 1600, 400 + 60 * i)], 0);
        }
        let (x, y, wheel, _) = b.taken();
        assert_eq!((x, y), (0, 0));
        assert!((9..=11).contains(&wheel), "{wheel}");
        b.send(&[], 0);
        b.taken();
        for (fingers, button) in [(1, 1), (2, 2), (3, 4), (5, 4)] {
            b.now += 1000;
            let all: Vec<_> = (0..fingers).map(|i| (i, 500 + 300 * i as u32, 700)).collect();
            b.send(&all, 0);
            b.send(&[], 0);
            assert_eq!(b.taken(), (0, 0, 0, vec![0, button, 0]), "{fingers} fingers");
        }
        // The second finger stays when the first one is lifted.
        b.send(&[(0, 500, 700), (1, 2500, 900)], 0);
        b.send(&[(1, 2500, 900)], 0);
        b.send(&[(1, 2820, 900)], 0);
        let (x, y, ..) = b.taken();
        assert!((180..=192).contains(&x) && y == 0, "{x} {y}");
    }
}

#[test]
fn buttons_of_both_kinds() {
    let mut b = Bench::new(false, false);
    for keys in [1, 2, 4, 0] {
        b.send(&[], keys);
    }
    assert_eq!(b.taken().3, [1, 2, 4, 0]);
    let mut b = Bench::new(true, true);
    b.send(&[(0, 500, 500)], 1);
    b.send(&[], 0);
    b.send(&[(0, 3000, 1700)], 1);
    b.send(&[], 0);
    assert_eq!(b.taken().3, [1, 0, 2, 0]);
}

#[test]
fn the_stick_moves_too() {
    let mut b = Bench::new(false, false);
    let stick = |keys, bytes: [u8; 5]| {
        let mut r = vec![0; 34];
        (r[0], r[2], r[3]) = (34, 0x5e, keys);
        r[4..9].copy_from_slice(&bytes);
        r
    };
    // 5 right and 3 down, then 5 left and 3 up
    assert!(b.raw(&stick(1, [0x80, 0, 6, 5, 253])));
    assert_eq!(b.taken(), (5, 3, 0, vec![1]));
    assert!(b.raw(&stick(0, [0, 0x80, 6, 251, 3])));
    assert_eq!(b.taken(), (-5, -3, 0, vec![0]));
    // Without the mark only the buttons count.
    assert!(b.raw(&stick(2, [0x80, 0, 0, 5, 253])));
    b.send(&[(0, 500, 500)], 0);
    assert_eq!(b.taken(), (0, 0, 0, vec![2]));
}

#[test]
fn switched_off_only_the_stick_works() {
    let mut b = Bench::new(true, true);
    // The surface is held down while it is switched off.
    b.send(&[(0, 800, 400)], 1);
    assert_eq!(b.taken().3, [1]);
    b.decoder.silent = true;
    for i in 0..10 {
        b.send(&[(0, 800 + 80 * i, 400)], 1);
    }
    assert_eq!(b.taken(), (0, 0, 0, vec![0]));
    let mut stick = vec![0; 39];
    (stick[2], stick[3]) = (0x5e, 1);
    assert!(b.raw(&stick));
    assert_eq!(b.taken().3, [1]);
    // The button of the stick stays while a finger is on the surface.
    b.send(&[(0, 800, 400)], 0);
    assert_eq!(b.taken(), (0, 0, 0, vec![1]));
    stick[3] = 0;
    assert!(b.raw(&stick));
    b.taken();
    // Switched on again with the finger somewhere else: no jump.
    b.decoder.silent = false;
    b.send(&[(0, 2000, 1200)], 0);
    assert_eq!(b.taken(), (0, 0, 0, vec![0]));
    b.send(&[(0, 2400, 1200)], 0);
    assert!(b.taken().0 > 100);
}

#[test]
fn mistakes_move_nothing() {
    let mut b = Bench::new(true, true);
    b.send(&[(0, 1000, 500)], 0);
    let mut outside = b.report(&[(0, 1000, 500)], 0);
    outside[4] = 0x40;
    assert!(b.raw(&outside));
    b.send(&[(0, 1000, 500)], 0);
    assert_eq!(b.taken(), (0, 0, 0, vec![0]));
    let whole = b.report(&[(0, 3000, 1500)], 1);
    for bad in [vec![0; 39], vec![0xff; 39], whole[..38].to_vec(), vec![]] {
        assert!(!b.raw(&bad));
    }
    assert!(b.taken().3.is_empty());
    // After lost reports a finger somewhere else is a new one.
    b.decoder.forget();
    b.send(&[(0, 3000, 1500)], 0);
    assert_eq!(b.taken(), (0, 0, 0, vec![0]));
}
