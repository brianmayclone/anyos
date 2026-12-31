// SPDX-License-Identifier: MIT
//! A model of ELAN touchpads behind the keyboard controller, from the first
//! question to the movement of the pointer.
//! rustc --edition 2021 --test --cfg 'feature="ps2-synaptics"' tests/drivers/elan_ps2.rs
#[path = "../../kernel/src/drivers/input/ps2.rs"]
mod ps2;
#[path = "../../kernel/src/arch/x86/smbios/system.rs"]
mod system;

use ps2::pads::{elan, touch::Event, Decoder, Pad};
use std::collections::{HashMap, VecDeque};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Next {
    Command,
    Escaped,
    Resolution,
    Rate,
}

/// The touchpad, with a keyboard that says yes to everything
struct Notebook {
    config: u8,
    next: Option<u8>,
    output: VecDeque<(bool, u8)>,
    polls: u64,
    computer: Option<(&'static [u8], &'static [u8])>,
    version: [u8; 3],
    answers: HashMap<u8, [u8; 3]>,
    registers: HashMap<u8, Vec<u8>>,
    /// Bytes after an escape, and pairs of bits
    escaped: Vec<u8>,
    bits: Vec<u8>,
    scales: usize,
    state: Next,
    reporting: bool,
    resets: usize,
    commands: usize,
    /// Says nothing any more after so many commands
    silent_after: Option<usize>,
    refuses_stick: bool,
}

impl Notebook {
    fn new(version: u32) -> Self {
        let [_, a, b, c] = version.to_be_bytes();
        Self {
            config: 0x34,
            next: None,
            output: VecDeque::new(),
            polls: 0,
            computer: None,
            version: [a, b, c],
            // 3000 by 1700 units, with a stick
            answers: [(0, [0x6b, 0xb8, 0xa4]), (2, [0x80, 20, 12]), (3, [0, 9, 0]), (5, [0, 0x11, 2])].into(),
            registers: HashMap::new(),
            escaped: Vec::new(),
            bits: Vec::new(),
            scales: 0,
            state: Next::Command,
            reporting: false,
            resets: 0,
            commands: 0,
            silent_after: None,
            refuses_stick: false,
        }
    }
    fn say(&mut self, bytes: &[u8]) {
        self.output.extend(bytes.iter().map(|b| (true, *b)));
    }
    fn aux(&mut self, byte: u8) {
        self.commands += 1;
        if self.silent_after.is_some_and(|n| self.commands > n) {
            return;
        }
        self.say(&[0xfa]);
        match std::mem::replace(&mut self.state, Next::Command) {
            Next::Escaped => return self.escaped.push(byte),
            Next::Resolution => return self.bits.push(byte),
            Next::Rate => return,
            Next::Command => {}
        }
        if byte != 0xe6 && byte != 0xe9 {
            self.scales = 0;
        }
        match byte {
            0xf8 => self.state = Next::Escaped,
            0xe8 => self.state = Next::Resolution,
            0xf3 => self.state = Next::Rate,
            0xe6 => {
                self.scales += 1;
                self.bits.clear();
                let written = std::mem::take(&mut self.escaped);
                if let [0, register, value @ ..] = &written[..] {
                    assert!(!value.is_empty() && !self.reporting);
                    if !(self.refuses_stick && *register == 7) {
                        self.registers.insert(*register, value.to_vec());
                    }
                }
            }
            0xe9 => {
                let (bits, asked) = (std::mem::take(&mut self.bits), std::mem::take(&mut self.escaped));
                let answer = match (&bits[..], &asked[..]) {
                    ([0, 0, 0, 1], _) => self.version,
                    (_, [what]) => self.answers[what],
                    (_, [0, register]) => {
                        let v = self.registers.get(register).cloned().unwrap_or_default();
                        [v.first().copied().unwrap_or(0), v.get(1).copied().unwrap_or(0), 0]
                    }
                    _ if self.scales >= 3 => [0x3c, 3, 0xc8],
                    _ => [0, 2, 100],
                };
                self.say(&answer);
            }
            0xff => {
                self.resets += 1;
                self.registers.clear();
                self.reporting = false;
                self.say(&[0xaa, 0]);
            }
            0xf2 => self.say(&[0]),
            0xf4 => self.reporting = true,
            // The defaults of a mouse do not touch the registers.
            0xf5 | 0xf6 => self.reporting = false,
            _ => panic!("unexpected {byte:#x}"),
        }
    }
    fn pad(&mut self) -> Option<Pad> {
        let found = ps2::probe(self, |_| {}).unwrap();
        assert!(found.keyboard && found.mouse == Some(0) && self.reporting);
        assert!(self.output.is_empty());
        found.pad
    }
}

impl ps2::Io for Notebook {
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
        self.computer
    }
}

const V3: u32 = 0x450f01;
const V4: u32 = 0x461f00; // a clickpad
const V4_KEYS: u32 = 0x460f00;
const CRC: u32 = 0x4000;
const SCREEN: (u32, u32) = (1920, 1080);

struct Bench {
    decoder: Decoder,
    now: u32,
    events: Vec<Event>,
}
impl Bench {
    fn new(version: u32) -> Self {
        Self { decoder: Decoder::new(Notebook::new(version).pad().expect("a touchpad")), now: 0, events: Vec::new() }
    }
    fn send(&mut self, packet: [u8; 6]) {
        self.now += 10;
        for (i, byte) in packet.into_iter().enumerate() {
            let events = &mut self.events;
            let whole = self.decoder.push(byte, self.now, SCREEN, |e| events.push(e));
            assert_eq!(whole, i == 5, "{packet:x?}");
        }
    }
    fn taken(&mut self) -> (i32, i32, i32, Vec<u8>) {
        let all = std::mem::take(&mut self.events);
        let mut buttons: Vec<u8> = all.iter().map(|e| e.3).collect();
        buttons.dedup();
        (all.iter().map(|e| e.0).sum(), all.iter().map(|e| e.1).sum(), all.iter().map(|e| e.2).sum(), buttons)
    }
}

/// Places count from the lower left corner.
fn place(first: u8, fourth: u8, (x, y): (i32, i32)) -> [u8; 6] {
    [first, 0x30 | (x >> 8) as u8, x as u8, fourth, 0x20 | (y >> 8) as u8, y as u8]
}
/// Version 3, `second` for the later packet of two fingers
fn whole(crc: bool, fingers: u8, second: bool, at: (i32, i32), keys: u8) -> [u8; 6] {
    let (first, fourth) = match (crc, second) {
        (true, false) => (0, 8),
        (true, true) => (0, 9),
        (false, false) => (4, 2),
        (false, true) => (0x0c, 0x0c),
    };
    place(fingers << 6 | first | keys, fourth, at)
}
fn head(slot: u8, at: (i32, i32), keys: u8) -> [u8; 6] {
    place(0x30 | keys, (slot + 1) << 5 | 0x11, at)
}
fn status(slots: u8, keys: u8) -> [u8; 6] {
    [keys, slots, 0, 0x10, 0, 0]
}
fn motion(first: (u8, i8, i8), second: Option<(u8, i8, i8)>, far: bool) -> [u8; 6] {
    let (slot, x, y) = second.map_or((0, 0, 0), |(s, x, y)| ((s + 1) << 5, x, y));
    [(first.0 + 1) << 5 | (far as u8) << 4, first.1 as u8, first.2 as u8, slot | 0x12, x as u8, y as u8]
}
/// Right and up
fn stick(right: i32, up: i32, keys: u8) -> [u8; 6] {
    let (r, u) = ((right >= 0) as u8, (up >= 0) as u8);
    [(u ^ 1) << 5 | (r ^ 1) << 4 | keys, r << 7, u << 7, 6 | r << 4 | u << 5, right as u8, up as u8]
}

#[test]
fn is_found_and_switched_over() {
    for (version, register, value) in [(V3, 0x10, vec![0x0b]), (V4, 7, vec![0, 1]), (V4 | CRC, 7, vec![0, 1])] {
        let mut io = Notebook::new(version);
        let Some(Pad::Elan(pad)) = io.pad() else { panic!("{version:x}") };
        assert_eq!((pad.version, pad.stick), (version, true));
        assert_eq!((io.registers.len(), &io.registers[&register]), (1, &value));
        // Setting it up again, as after sleep, gives the same.
        assert!(matches!(io.pad(), Some(Pad::Elan(again)) if again == pad));
        assert_eq!(io.registers[&register], value);
    }
}

#[test]
fn others_stay_a_mouse() {
    // Old versions, one with a body nobody knows, and a mouse that knows the
    // knock but then names its settings
    for version in [0x020022, 0x140b00, 0x040216, 0x030f00, 0x100264] {
        let mut io = Notebook::new(version);
        assert!(io.pad().is_none(), "{version:x}");
        assert!(io.registers.is_empty());
    }
    let broken: [(u32, fn(&mut Notebook)); 4] = [
        (V3, |n| drop(n.answers.insert(3, [0, 0x74, 0]))),
        (V4, |n| drop(n.answers.insert(0, [0, 0, 0]))),
        (V4, |n| drop(n.answers.insert(2, [0x80, 1, 12]))),
        (0x4f3001, |n| n.refuses_stick = true),
    ];
    for (version, change) in broken {
        let mut io = Notebook::new(version);
        change(&mut io);
        assert!(io.pad().is_none(), "{version:x}");
        assert!(io.registers.is_empty() && io.resets == 2, "back to the mouse by a reset");
    }
}

#[test]
fn falling_silent_costs_neither_keyboard_nor_time() {
    for commands in 0..120 {
        let mut io = Notebook::new(V4);
        io.silent_after = Some(commands);
        let found = ps2::probe(&mut io, |_| {}).unwrap();
        assert!(found.keyboard, "{commands}");
        assert!(io.polls < 600_000, "{commands}: {}", io.polls);
        assert!(found.pad.is_none() || io.reporting);
    }
}

#[test]
fn a_stick_that_must_report_in_another_way() {
    let mut io = Notebook::new(0x4f3001);
    assert!(matches!(io.pad(), Some(Pad::Elan(p)) if p.stick));
    assert_eq!(io.registers[&7], [0, 1]);
}

#[test]
fn exceptions_by_the_name_of_the_computer() {
    let mut io = Notebook::new(V4);
    io.computer = Some((b"FUJITSU", b"LIFEBOOK E547"));
    let mut b = Decoder::new(io.pad().unwrap());
    // Bit 3 of the first byte is set, which only packets with a check sum do.
    let packet = [0x38, 0x31, 0, 0x31, 0x21, 0];
    let mut plain = Decoder::new(Notebook::new(V4).pad().unwrap());
    assert!(packet.into_iter().fold(false, |_, x| b.push(x, 0, SCREEN, |_| {})));
    assert!(!packet.into_iter().fold(false, |_, x| plain.push(x, 0, SCREEN, |_| {})));
    let mut io = Notebook::new(V3);
    io.computer = Some((b"GIGABYTE", b"U2442"));
    assert!(io.pad().is_some());
    assert_eq!(io.registers[&0x10], [1]);
}

#[test]
fn one_finger_moves_the_pointer() {
    let way = |i: i32| (500 + i * 20, 1000 - i * 10);
    let mut all = Vec::new();
    for crc in [false, true] {
        let mut b = Bench::new(if crc { V3 | CRC } else { V3 });
        (0..50).for_each(|i| b.send(whole(crc, 1, false, way(i), 0)));
        b.send(whole(crc, 0, false, (0, 0), 0));
        all.push(b.taken());
    }
    let mut b = Bench::new(V4);
    (0..50).for_each(|i| b.send(head(0, way(i), 0)));
    b.send(status(0, 0));
    all.push(b.taken());
    // The same way in small steps
    b.send(head(0, way(0), 0));
    (0..49).for_each(|_| b.send(motion((0, 20, -10), None, false)));
    b.send(status(0, 0));
    all.push(b.taken());
    // And in steps of five units
    b.send(head(0, way(0), 0));
    (0..49).for_each(|_| b.send(motion((0, 4, -2), None, true)));
    b.send(status(0, 0));
    all.push(b.taken());
    for (right, down, wheel, buttons) in all {
        // 980 of 3000 units and 490 of 1700
        assert!((610..=630).contains(&right) && (300..=315).contains(&down), "{right} {down}");
        assert_eq!((wheel, buttons), (0, vec![0]));
    }
}

#[test]
fn two_fingers_scroll() {
    let mut b = Bench::new(V3);
    for i in 0..60 {
        b.send(whole(false, 2, false, (1000, 1500 - i * 15), 0));
        b.send(whole(false, 2, true, (1600, 1500 - i * 15), 0));
    }
    let (right, down, wheel, _) = b.taken();
    assert!((right, down) == (0, 0) && wheel > 10, "{right} {down} {wheel}");
    let mut b = Bench::new(V4);
    b.send(head(0, (1000, 1500), 0));
    b.send(head(1, (1600, 1500), 0));
    (0..60).for_each(|_| b.send(motion((0, 0, -15), Some((1, 0, -15)), false)));
    let (right, down, both, _) = b.taken();
    assert!((right, down) == (0, 0) && both > 10, "{right} {down} {both}");
    // One rests: half the way
    b.send(status(0, 0));
    b.send(head(0, (1000, 1500), 0));
    b.send(head(1, (1600, 1500), 0));
    (0..60).for_each(|_| b.send(motion((1, 0, -15), None, false)));
    let one = b.taken().2;
    assert!((both / 2 - 1..=both / 2 + 1).contains(&one), "{both} {one}");
}

#[test]
fn taps_and_presses() {
    for (fingers, button) in [(1, 1), (2, 2), (3, 4)] {
        let mut b = Bench::new(V4);
        (0..fingers).for_each(|f| b.send(head(f, (800 + 300 * i32::from(f), 900), 0)));
        b.send(status(0, 0));
        assert_eq!(b.taken(), (0, 0, 0, vec![0, button, 0]), "{fingers}");
    }
    // A clickpad has one button, its place tells which is meant.
    for (at, button) in [((2500, 100), 2), ((500, 100), 1), ((2500, 1200), 1)] {
        let mut b = Bench::new(V4);
        b.send(head(0, at, 0));
        (0..3).for_each(|_| b.send(head(0, at, 1)));
        b.send(head(0, at, 0));
        b.send(status(0, 0));
        assert_eq!(b.taken(), (0, 0, 0, vec![0, button, 0]), "{at:?}");
    }
    // Keys of their own work without a finger.
    let mut b = Bench::new(V4_KEYS);
    for button in [1, 2] {
        b.send(status(0, button));
        b.send(status(0, 0));
        assert_eq!(b.taken().3, [button, 0]);
    }
}

#[test]
fn a_change_of_fingers_does_not_jump() {
    let mut b = Bench::new(V4);
    b.send(head(0, (300, 300), 0));
    b.send(head(1, (2800, 1600), 0));
    b.send(status(2, 0));
    b.send(head(1, (2800, 1600), 0));
    b.send(status(0, 0));
    let (right, down, wheel, _) = b.taken();
    assert_eq!((right, down, wheel), (0, 0, 0));
    // A third takes over when the first two leave.
    b.send(head(0, (300, 300), 0));
    b.send(head(1, (2800, 1600), 0));
    b.send(head(2, (1500, 200), 0));
    b.send(status(4, 0));
    b.send(head(2, (1500, 200), 0));
    let (right, down, wheel, _) = b.taken();
    assert_eq!((right, down, wheel), (0, 0, 0));
    // A way of a finger whose place is unknown
    b.send(status(0, 0));
    b.send(motion((3, 100, 100), None, true));
    assert_eq!(b.taken().0, 0);
}

#[test]
fn stick_and_its_buttons() {
    for version in [V3, V4, V4 | CRC] {
        let mut b = Bench::new(version);
        b.send(stick(5, 3, 0));
        b.send(stick(-5, -3, 0));
        b.send(stick(-7, 2, 4));
        b.send(stick(1, 1, 0));
        assert_eq!(b.events, [(5, -3, 0, 0), (-5, 3, 0, 0), (-7, -2, 0, 4), (1, -1, 0, 0)], "{version:x}");
        // A wrong way against its own sign is dropped.
        b.events.clear();
        let mut wrong = stick(5, 3, 0);
        wrong[4] = 0x90;
        b.send(wrong);
        assert!(b.events.is_empty());
    }
}

#[test]
fn finds_the_packets_again_or_gives_up() {
    for (version, good) in [(V3, whole(false, 1, false, (1000, 1000), 0)), (V4, head(0, (1000, 1000), 0))] {
        let pad = Notebook::new(version).pad().unwrap();
        for skip in 1..6 {
            let mut d = Decoder::new(pad);
            let mut found = 0;
            for byte in good[skip..].iter().chain((0..8).flat_map(|_| &good)) {
                found += d.push(*byte, 0, SCREEN, |_| {}) as u8;
            }
            assert!(found >= 6 && !d.lost(), "{version:x} {skip}: {found}");
        }
        // A pause ends a packet that lacks its rest.
        let mut d = Decoder::new(pad);
        good[..4].iter().for_each(|b| assert!(!d.push(*b, 0, SCREEN, |_| {})));
        assert!(good.iter().fold(false, |_, b| d.push(*b, 500, SCREEN, |_| {})));
        // Packets of a simple mouse
        let mut d = Decoder::new(pad);
        for i in 0..300 {
            if d.lost() {
                break;
            }
            d.push([0x08, 1, 0][i % 3], 0, SCREEN, |_| {});
        }
        assert!(d.lost(), "{version:x}");
    }
}

#[test]
fn the_knock() {
    assert!(elan::knocked([0x3c, 3, 0xc8]) && elan::knocked([0x3c, 3, 0]));
    assert!(!elan::knocked([0, 2, 100]) && !elan::knocked([0x3c, 3, 100]));
}

#[test]
fn names_of_the_computer() {
    let firmware = b"\x00\x05\0\0\x01Some firmware\0\0";
    let computer = b"\x01\x08\x01\0\x01\x02\x03\0FUJITSU\0LIFEBOOK E547  \0serial\0\0";
    let end = b"\x7f\x04\x02\0\0\0";
    let table = [&firmware[..], computer, end].concat();
    assert_eq!(system::names(&table), Some((&b"FUJITSU"[..], &b"LIFEBOOK E547"[..])));
    assert_eq!(system::names(&[&firmware[..], end].concat()), None);
    // Cut off or with a length that leads nowhere
    for n in 0..firmware.len() + computer.len() {
        assert_eq!(system::names(&table[..n]), None, "{n}");
    }
    assert_eq!(system::names(&[1, 0, 0, 0, 0, 0]), None);
    assert_eq!(system::names(&[1, 6, 0, 0, 1, 9, b'a', 0, 0]), None);
}
