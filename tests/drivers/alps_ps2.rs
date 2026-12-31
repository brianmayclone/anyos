// SPDX-License-Identifier: MIT
//! A model of ALPS touchpads behind the keyboard controller, from the first
//! question to the movement of the pointer.
//! rustc --edition 2021 --test --cfg 'feature="ps2-synaptics"' tests/drivers/alps_ps2.rs
#[path = "../../kernel/src/drivers/input/ps2.rs"]
mod ps2;

use ps2::{
    pads::{touch::Event, Decoder, Pad},
    Io,
};
use std::collections::{HashMap, VecDeque};

/// The touchpad, with a keyboard that says yes to everything
struct Notebook {
    config: u8,
    next: Option<u8>,
    output: VecDeque<(bool, u8)>,
    polls: u64,
    scale: [u8; 3],
    wrap: [u8; 3],
    /// Answers after "poll" and "stream" twice
    told: [[u8; 3]; 2],
    registers: HashMap<u16, u8>,
    written: Vec<(u16, u8)>,
    /// The same command without another in between
    last: (u8, usize),
    argument: Option<u8>,
    open: bool,
    /// Half bytes since the address began
    nibbles: Option<Vec<u8>>,
    absolute: bool,
    reporting: bool,
    resets: usize,
    commands: usize,
    silent_after: Option<usize>,
}

impl Notebook {
    fn new(scale: [u8; 3], wrap: [u8; 3]) -> Self {
        Self {
            config: 0x34,
            next: None,
            output: VecDeque::new(),
            polls: 0,
            scale,
            wrap,
            told: [[0x84, 8, 0], [0, 0, 0]],
            registers: [(0xc2c8, 0x80), (0xc2d9, 1), (0xc2c9, 0), (0xc2c4, 0x10), (0x1d, 0), (0xd7, 0)].into(),
            written: Vec::new(),
            last: (0, 0),
            argument: None,
            open: false,
            nibbles: None,
            absolute: false,
            reporting: false,
            resets: 0,
            commands: 0,
            silent_after: None,
        }
    }
    fn v7() -> Self {
        Self::new([0x73, 3, 0x0a], [0x88, 0xb3, 0x22])
    }
    fn v8() -> Self {
        Self::new([0x73, 3, 0x14], [0x73, 1, 2])
    }
    fn plus() -> Self {
        let mut n = Self::new([0x73, 3, 0x28], [0x73, 1, 2]);
        n.told = [[2, 0, 0], [0, 0x55, 0x97]];
        n
    }
    fn say(&mut self, bytes: &[u8]) {
        self.output.extend(bytes.iter().map(|b| (true, *b)));
    }
    fn nibble(&mut self, value: u8) {
        let Some(all) = &mut self.nibbles else { return };
        all.push(value);
        if let [a, b, c, d, high, low] = all[..] {
            let register = u16::from_be_bytes([a << 4 | b, c << 4 | d]);
            let value = high << 4 | low;
            assert!(self.registers.insert(register, value).is_some(), "unknown register {register:#x}");
            self.written.push((register, value));
            self.nibbles = None;
        }
    }
    fn aux(&mut self, byte: u8) {
        self.commands += 1;
        if self.silent_after.is_some_and(|n| self.commands > n) {
            return;
        }
        self.say(&[0xfa]);
        if let Some(command) = self.argument.take() {
            let value = match command {
                0xf3 => [10, 20, 40, 60, 80, 100, 200].iter().position(|r| *r == byte).unwrap() as u8 + 3,
                _ => 11 + byte,
            };
            if command == 0xf3 && byte == 40 && self.scale[2] != 0x0a && !self.open {
                self.absolute = true;
            }
            return self.nibble(value);
        }
        let before = self.last;
        self.last = if before.0 == byte { (byte, before.1 + 1) } else { (byte, 1) };
        match byte {
            0xe8 | 0xf3 => self.argument = Some(byte),
            0xe9 => {
                let answer = match before {
                    (0xec, 3..) => {
                        self.open = self.wrap[0] != 0;
                        self.wrap
                    }
                    (0xe7, 3..) if !self.open => self.scale,
                    (0xf0, 2) if !self.open => self.told[0],
                    (0xea, 2..) if !self.open => self.told[1],
                    _ if self.open && self.nibbles.as_ref().is_some_and(|n| n.len() == 4) => {
                        let n = self.nibbles.as_ref().unwrap();
                        let (high, low) = (n[0] << 4 | n[1], n[2] << 4 | n[3]);
                        [high, low, self.registers[&u16::from_be_bytes([high, low])]]
                    }
                    _ => [0, 0, 100],
                };
                self.say(&answer);
            }
            0xec => self.nibbles = Some(Vec::new()),
            0xea => (self.open, self.nibbles) = (false, None),
            0xff => {
                self.resets += 1;
                (self.open, self.nibbles, self.absolute, self.reporting) = (false, None, false, false);
                self.registers.insert(0xc2c4, 0x10);
                self.say(&[0xaa, 0]);
            }
            0xf2 => {
                self.say(&[0]);
                self.nibble(10);
            }
            0xf4 => {
                assert!(!self.open, "still among the registers");
                self.reporting = true;
            }
            0xf0 => self.nibble(0),
            0xf6 => {
                self.reporting = false;
                self.nibble(1);
            }
            0xe7 => self.nibble(2),
            0xe6 => self.nibble(15),
            0xf5 => self.reporting = false,
            _ => panic!("unexpected {byte:#x}"),
        }
    }
    fn pad(&mut self) -> Option<Pad> {
        let found = ps2::probe(self, |_| {}).unwrap();
        assert!(found.keyboard && found.mouse == Some(0) && self.reporting && !self.open);
        assert!(self.output.is_empty());
        found.pad
    }
}

impl Io for Notebook {
    fn status(&mut self) -> u8 {
        self.polls += 1;
        self.output.front().map_or(0, |(aux, _)| 1 | (*aux as u8) << 5)
    }
    fn read_data(&mut self) -> u8 {
        self.output.pop_front().unwrap().1
    }
    fn write_command(&mut self, byte: u8) {
        match byte {
            0x20 => self.output.push_back((false, self.config)),
            0xa7 => self.config |= 0x20,
            0xa8 => self.config &= !0x20,
            0xad => self.config |= 0x10,
            0xae => self.config &= !0x10,
            _ => self.next = Some(byte),
        }
    }
    fn write_data(&mut self, byte: u8) {
        match self.next.take() {
            Some(0x60) => self.config = byte,
            Some(0xd4) => self.aux(byte),
            _ => self.output.push_back((false, 0xfa)),
        }
    }
    fn millis(&self) -> u64 {
        self.polls / 100
    }
    fn computer(&self) -> Option<(&'static [u8], &'static [u8])> {
        None
    }
}

struct Bench {
    decoder: Decoder,
    now: u32,
    events: Vec<Event>,
}
impl Bench {
    fn new(mut notebook: Notebook) -> Self {
        Self { decoder: Decoder::new(notebook.pad().expect("a touchpad")), now: 0, events: Vec::new() }
    }
    fn send(&mut self, packet: [u8; 6]) {
        self.now += 10;
        for (i, byte) in packet.into_iter().enumerate() {
            let events = &mut self.events;
            let whole = self.decoder.push(byte, self.now, (1920, 1080), |e| events.push(e));
            assert_eq!(whole, i == 5, "{packet:x?}");
        }
    }
    /// Way, wheel and the buttons in their order
    fn taken(&mut self) -> (i32, i32, i32, Vec<u8>) {
        let all = std::mem::take(&mut self.events);
        let mut buttons: Vec<u8> = all.iter().map(|e| e.3).collect();
        buttons.dedup();
        (all.iter().map(|e| e.0).sum(), all.iter().map(|e| e.1).sum(), all.iter().map(|e| e.2).sum(), buttons)
    }
}

// Packets are put together from the drawing of the bits, not from the driver.
/// V7, places from the upper left corner. Without a second finger (0, 0).
fn v7(first: (u32, u32), second: (u32, u32), keys: u8) -> [u8; 6] {
    let (x, y) = (first.0, 0x7ff - first.1);
    let (x2, y2) = (second.0, 0x7ff - second.1);
    [
        0x48 | keys | (y & 7) as u8,
        (y >> 3) as u8,
        0x40 | (x >> 4 & 0x80) as u8 | (x >> 5 & 0x3f) as u8,
        0x48 | (x2 >> 4 & 0x80) as u8 | ((x >> 3 & 3) << 4) as u8 | (x & 7) as u8,
        0x40 | (x2 >> 3 & 0x80) as u8 | (x2 >> 4 & 0x3f) as u8,
        (y2 >> 3 & 0x80) as u8 | (y2 >> 4 & 0x3f) as u8,
    ]
}
const V7_IDLE: [u8; 6] = [0x48, 0, 0x40, 0x48, 0, 0];

/// V8, one finger
fn one((x, y): (u32, u32), pressure: u8, keys: u8) -> [u8; 6] {
    [
        0x18 | keys << 5 | (x & 7) as u8,
        0x10 | (x >> 3 & 15) as u8 | ((x >> 7 & 7) << 5) as u8,
        (y & 15) as u8 | ((x >> 10 & 7) << 5) as u8,
        8 | ((y >> 4 & 3) << 6) as u8,
        (y >> 6 & 15) as u8 | ((y >> 10 & 3) << 5) as u8 | pressure & 0x80,
        pressure & 15 | (pressure & 0x70) << 1,
    ]
}
/// V8, two of the fingers of a touchpad with keys, in steps of 32 and 16
fn pair(kind: u8, a: (u32, u32), b: (u32, u32), more: bool, keys: u8) -> [u8; 6] {
    let three = |(x, y): (u32, u32)| {
        [(x >> 5 & 7) as u8, ((x >> 8 & 31) << 3) as u8 | ((y >> 4 & 1) << 1) as u8, (y >> 5 & 15) as u8 | ((y >> 9 & 7) << 5) as u8]
    };
    let ([a0, a1, a2], [b0, b1, b2]) = (three(a), three(b));
    [0x18 | keys << 5 | a0, a1, a2 | (more as u8) << 4, 8 | kind | b0, b1, b2]
}
const V8_IDLE: [u8; 6] = [0x18, 0x10, 0, 8, 0x10, 0];
const NOBODY: (u32, u32) = (8160, 4080);

#[test]
fn is_found_and_switched_over() {
    let mut io = Notebook::v7();
    let pad = io.pad();
    assert!(matches!(pad, Some(Pad::Alps(p)) if p.stick));
    assert_eq!(io.written, [(0xc2c9, 0x64), (0xc2c4, 0x12)]);
    io.registers.insert(0xc2c8, 0);
    assert!(matches!(io.pad(), Some(Pad::Alps(p)) if !p.stick));
    for (mut io, stick) in [(Notebook::v8(), false), (Notebook::plus(), false)] {
        assert!(matches!(io.pad(), Some(Pad::Alps(p)) if p.stick == stick));
        assert_eq!(io.written, [(0x1d, 0x20)]);
        assert!(io.absolute);
    }
    // The stick is told in one of two places.
    let mut io = Notebook::plus();
    io.told[1][0] = 0x10;
    assert!(matches!(io.pad(), Some(Pad::Alps(p)) if p.stick));
    let mut io = Notebook::plus();
    io.registers.insert(0xd7, 0x1d);
    assert!(matches!(io.pad(), Some(Pad::Alps(p)) if p.stick));
}

#[test]
fn others_stay_a_mouse() {
    let others = [
        ([0, 0, 100], [0, 0, 100]),
        ([0x73, 2, 0x64], [0x73, 1, 0x8a]), // V4
        ([0x73, 3, 0x50], [0x73, 1, 2]),    // V5
        ([0x73, 3, 0xc8], [0x73, 1, 2]),    // V9
        ([0x73, 3, 0x0a], [0x88, 8, 0x22]), // V3
    ];
    for (scale, wrap) in others {
        let mut io = Notebook::new(scale, wrap);
        assert!(io.pad().is_none(), "{scale:x?}");
        assert!(io.written.is_empty() && io.resets == 0);
    }
}

#[test]
fn a_touchpad_that_falls_silent_does_not_hang_the_start() {
    let mut whole = Notebook::v7();
    whole.pad();
    for after in 0..whole.commands {
        let mut io = Notebook::v7();
        io.silent_after = Some(after);
        let _ = ps2::probe(&mut io, |_| {});
        assert!(io.millis() < 20_000, "{after}: {} ms", io.millis());
    }
}

#[test]
fn one_finger_moves_and_taps() {
    // Half of the surface to the right, a quarter down
    let mut b = Bench::new(Notebook::v7());
    for i in 0..=16 {
        b.send(v7((1000 + i * 128, 500 + i * 32), (0, 0), 0));
    }
    let (x, y, wheel, buttons) = b.taken();
    assert!((940..=965).contains(&x) && (255..=275).contains(&y), "{x} {y}");
    assert_eq!((wheel, buttons), (0, vec![0]));
    b.send(V7_IDLE);
    b.now += 500;
    b.taken();
    // A single finger may also stand in the second place.
    b.send(v7((0, 0), (1600, 800), 0));
    b.send(V7_IDLE);
    assert_eq!(b.taken(), (0, 0, 0, vec![0, 1, 0]));

    // 7 + 4 - 1 electrodes of 256 units to the right, 7 + 8 - 1 down
    let mut b = Bench::new(Notebook::v8());
    for i in 0..=10 {
        b.send(one((512 + i * 128, 1024 + i * 128), 0x20, 0));
    }
    let (x, y, ..) = b.taken();
    assert!((945..=965).contains(&x) && (375..=390).contains(&y), "{x} {y}");
    b.send(V8_IDLE);
    b.now += 500;
    b.taken();
    b.send(one((512, 1024), 0x80, 0)); // only the highest bit of the pressure
    b.send(V8_IDLE);
    assert_eq!(b.taken(), (0, 0, 0, vec![0, 1, 0]));
}

#[test]
fn two_fingers_scroll_and_more_tap() {
    let mut b = Bench::new(Notebook::v7());
    for i in 0..=8 {
        b.send(v7((1000, 400 + i * 64), (2000, 399 + 1 + i * 64), 0));
    }
    let (x, y, wheel, _) = b.taken();
    assert_eq!((x, y), (0, 0));
    assert!((6..=9).contains(&wheel), "{wheel}");
    b.send(V7_IDLE);
    b.now += 500;
    b.taken();
    // The highest value of both is no second finger.
    b.send(v7((1000, 400), (0xff0, 0), 0));
    b.send(v7((1400, 400), (0xff0, 0), 0));
    assert!(b.taken().0 > 150);

    let mut b = Bench::new(Notebook::v8());
    for i in 0..=8 {
        b.send(pair(0x10, (640, 512 + i * 128), (1280, 512 + i * 128), false, 0));
    }
    let (x, y, wheel, _) = b.taken();
    assert_eq!((x, y), (0, 0));
    assert!((8..=10).contains(&wheel), "{wheel}");
    b.send(V8_IDLE);
    b.now += 500;
    b.taken();
    // Three fingers need two packets.
    b.send(pair(0x10, (640, 512), (1280, 512), true, 0));
    assert!(b.taken().3.is_empty());
    b.send(pair(0x30, (1600, 512), NOBODY, false, 0));
    b.send(V8_IDLE);
    assert_eq!(b.taken(), (0, 0, 0, vec![0, 4, 0]));
}

#[test]
fn half_of_three_fingers_is_no_touch() {
    let mut b = Bench::new(Notebook::v8());
    b.send(pair(0x30, (1600, 512), NOBODY, false, 0));
    assert!(b.taken().3.is_empty());
    b.send(pair(0x10, (640, 512), (1280, 512), true, 0));
    b.send(V8_IDLE);
    b.send(pair(0x30, (1600, 512), NOBODY, false, 0));
    assert_eq!(b.taken().3, [0]);
}

#[test]
fn keys_and_the_stick_go_together() {
    // V7 with keys has the version 0xba.
    let mut keys = Notebook::v7();
    keys.wrap[1] = 0xba;
    let mut b = Bench::new(keys);
    b.send(v7((1000, 400), (0, 0), 0x80));
    b.send(v7((1000, 400), (0, 0), 0x20));
    b.send(v7((1000, 400), (0, 0), 0));
    assert_eq!(b.taken().3, [1, 2, 0]);
    // Stick: 5 to the right and 3 up, with its left key
    b.send([0x48, 1, 0x45, 0x4b, 6, 0]);
    assert_eq!(b.taken(), (5, -3, 0, vec![1]));
    b.send(v7((1000, 400), (0, 0), 0));
    assert_eq!(b.taken().3, [1]);
    b.send([0x48, 0, 0x40, 0x48, 6, 0]);
    b.send([0x48, 0, 0xfb, 0x7d, 0xbe, 0]); // 5 to the left, 3 down
    assert_eq!(b.taken(), (-5, 3, 0, vec![0]));

    let mut b = Bench::new({
        let mut n = Notebook::plus();
        (n.told[1][0], n.told[0][0]) = (0x10, 0);
        n
    });
    b.send([0x18 | 2 << 5, 7, 4, 0x28, 0, 0]);
    assert_eq!(b.taken(), (7, -4, 0, vec![2]));
    b.send([0x19, 0x79, 0x7c, 0x29, 0, 0]);
    assert_eq!(b.taken(), (-7, 4, 0, vec![0]));
    // A key without a finger does not move the pointer to the corner.
    b.send(one((0, 0), 0, 1));
    b.send(one((0, 0), 0, 0));
    assert_eq!(b.taken(), (0, 0, 0, vec![1, 0]));
}

#[test]
fn a_clickpad_is_one_button_with_two_sides() {
    let mut b = Bench::new(Notebook::v7());
    b.send(v7((1000, 400), (0, 0), 0x80));
    b.send(v7((1000, 400), (0, 0), 0));
    b.send(V7_IDLE);
    b.send(v7((3500, 2000), (0, 0), 0x80));
    b.send(V7_IDLE);
    assert_eq!(b.taken().3, [1, 0, 2, 0]);
    // A finger that rests on the edge is not the second one.
    b.send(v7((1000, 400), (0, 0), 0x80 | 0x20));
    assert_eq!(b.taken().3, [1]);
}

#[test]
fn lost_bytes_are_made_up_for() {
    for (notebook, packet) in [
        (Notebook::v7(), v7((1000, 400), (0, 0), 0)),
        (Notebook::v8(), one((1000, 1400), 0x20, 0)),
    ] {
        let mut b = Bench::new(notebook);
        for lost in 1..6 {
            let mut whole = 0;
            for byte in packet[lost..].iter().chain(packet.iter().cycle().take(36)) {
                b.now += 1;
                whole += b.decoder.push(*byte, b.now, (1920, 1080), |_| {}) as usize;
            }
            assert!(whole >= 4, "{lost}: {whole}");
            b.decoder.drop_partial();
        }
        // A mouse again, for example after a sleep nobody told of
        for _ in 0..40 {
            for byte in [0x08, 1, 0] {
                b.now += 1;
                b.decoder.push(byte, b.now, (1920, 1080), |_| {});
            }
        }
        assert!(b.decoder.lost());
    }
}
