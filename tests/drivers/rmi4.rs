// SPDX-License-Identifier: MIT
//! A model of a Synaptics touchpad on the SMBus, from its table of functions to
//! the pointer. rustc --edition 2021 --test tests/drivers/rmi4.rs
#[path = "../../drivers/input/rmi4.rs"]
#[allow(dead_code)]
mod rmi4;
#[path = "../../drivers/input/touch.rs"]
#[allow(dead_code)]
mod touch;

use rmi4::{begin, sleep, Bus, Decoder, Link, Pad, Report, Told};
use std::collections::HashMap;
use touch::Event;

const SCREEN: (u32, u32) = (1920, 1080);

#[derive(Clone, Copy, PartialEq)]
enum Kind { Old, New }

struct Model {
    registers: HashMap<u16, u8>,
    /// Registers that hold more than one byte. They are read at their begin.
    packets: HashMap<u16, Vec<u8>>,
    windows: [Option<(u16, u8, bool)>; 8],
    version: Option<u8>,
    written: Vec<(u16, Vec<u8>)>,
    transfers: usize,
    silent_after: Option<usize>,
    waited: u32,
}
// Where the functions of the model are
const MAIN: (u16, u16) = (0x48, 0x10); // control, data
const TOUCH_DATA: u16 = 0x20;
const LINES: u16 = 0x18;
const STICK: u16 = 0x0200;
const FIRMWARE: std::ops::Range<u16> = 0x70..0x80;

impl Model {
    fn new(kind: Kind) -> Self {
        let mut m = Self {
            registers: HashMap::new(), packets: HashMap::new(), windows: [None; 8], version: Some(1), written: Vec::new(),
            transfers: 0, silent_after: None, waited: 0,
        };
        // Query, command, control, data, sources, number
        m.line(0xe9, [0x70, 0x71, 0x72, 0x73, 1, 0x34]);
        m.line(0xe3, [0x90, 0, 0x48, 0x10, 1, 0x01]);
        match kind {
            Kind::New => m.line(0xdd, [0xa0, 0, 0x50, 0x20, 2, 0x12]),
            Kind::Old => m.line(0xdd, [0xa0, 0, 0x50, 0x20, 2, 0x11]),
        }
        m.line(0xd7, [0xc0, 0, 0x60, 0x18, 1, 0x30]);
        m.line(0xd1, [0, 0, 0, 0, 0, 0]);
        m.line(0x1e9, [0, 0, 0, 0, 0, 0]);
        // After an empty page there may be another one with functions.
        m.line(0x2e9, [0x80, 0, 0x90, 0x00, 1, 0x03]);
        m.line(0x2e3, [0, 0, 0, 0, 0, 0]);
        m.line(0x3e9, [0, 0, 0, 0, 0, 0]);
        m.line(0x4e9, [0xff; 6]);
        m.bytes(MAIN.0, &[0x05, 0xff]);
        m.bytes(MAIN.1, &[0, 0xff]);
        match kind {
            Kind::New => {
                m.bytes(0xa0, &[1]);
                // Controls 8 (parts 0 and 1) and 20, after 0 with 300 bytes
                m.bytes(0xa4, &[4]);
                m.packets.insert(0xa5, vec![9, 0x01, 0x01, 0x10]);
                m.packets.insert(0xa6, vec![0, 0x2c, 0x01, 0x01, 14, 0x03, 3, 0x81, 0x01]);
                m.packets.insert(0x51, vec![0x20, 0x05, 0xc0, 0x02, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
                // Data 0 with 2 bytes, data 1 with 5 fingers, data 15
                m.bytes(0xa7, &[3]);
                m.packets.insert(0xa8, vec![6, 0x03, 0x80]);
                m.packets.insert(0xa9, vec![2, 0x01, 40, 0x1f, 1, 0x01]);
            }
            Kind::Old => {
                // Five fingers, relative and absolute
                m.bytes(0xa0, &[0x1c]);
                m.bytes(0x56, &[0x20, 0x05, 0xc0, 0x02]);
            }
        }
        // Six lines, all inputs, line 1 without a button. Lamps are there too.
        m.bytes(0xc0, &[0x0c, 6]);
        m.bytes(0x60, &[0xff, 0, 0x00, 0x3d]);
        m.bytes(LINES, &[0xff]);
        m.bytes(0x280, &[0]);
        m.packets.insert(STICK + 2, vec![0; 14]);
        m
    }
    fn line(&mut self, at: u16, line: [u8; 6]) { self.bytes(at, &line) }
    fn bytes(&mut self, at: u16, bytes: &[u8]) {
        for (i, byte) in bytes.iter().enumerate() { self.registers.insert(at + i as u16, *byte); }
    }
    fn raise(&mut self, sources: u8) { *self.registers.get_mut(&(MAIN.1 + 1)).unwrap() |= sources; }
    fn step(&mut self) -> Option<()> {
        self.transfers += 1;
        self.silent_after.is_none_or(|n| self.transfers <= n).then_some(())
    }
    /// Fingers with their place, counted from the lower left corner
    fn touch(&mut self, kind: Kind, fingers: &[(usize, u16, u16)]) {
        match kind {
            Kind::New => {
                let mut report = vec![0u8; 42];
                for &(i, x, y) in fingers {
                    let ([a, b], [c, d]) = (x.to_le_bytes(), y.to_le_bytes());
                    report[2 + 8 * i..10 + 8 * i].copy_from_slice(&[1, a, b, c, d, 60, 4, 4]);
                }
                // The second transfer starts 32 registers further.
                let rest = report.split_off(32);
                self.packets.insert(TOUCH_DATA, report);
                self.packets.insert(TOUCH_DATA + 32, rest);
            }
            Kind::Old => {
                let mut report = vec![0u8; 27];
                for &(i, x, y) in fingers {
                    report[i / 4] |= 1 << (2 * (i % 4));
                    report[2 + 5 * i..7 + 5 * i].copy_from_slice(&[(x >> 4) as u8, (y >> 4) as u8, (x & 15 | (y & 15) << 4) as u8, 0x44, 60]);
                }
                self.packets.insert(TOUCH_DATA, report);
            }
        }
        self.raise(1 << 2);
    }
    fn mouse(&mut self, bytes: &[u8]) {
        let mut queue = vec![0; 14];
        for (i, byte) in bytes.iter().enumerate() { queue[2 * i..2 * i + 2].copy_from_slice(&[1, *byte]); }
        self.packets.insert(STICK + 2, queue);
        self.raise(1 << 5);
    }
}
impl Bus for Model {
    fn read_byte(&mut self, command: u8) -> Option<u8> {
        self.step()?;
        assert_eq!((command, self.waited), (0xfd, 30), "it needs time after the reset");
        self.windows = [None; 8];
        self.version
    }
    fn read_block(&mut self, command: u8, bytes: &mut [u8]) -> Option<usize> {
        self.step()?;
        let (at, count, write) = self.windows[usize::from(command)].expect("a window that was opened");
        assert!(!write && usize::from(count) == bytes.len() && count <= 32);
        if let Some(packet) = self.packets.get(&at) {
            assert!(bytes.len() <= packet.len(), "{at:#x} is shorter");
            bytes.copy_from_slice(&packet[..bytes.len()]);
        } else {
            for (i, byte) in bytes.iter_mut().enumerate() {
                let at = at + i as u16;
                *byte = *self.registers.get(&at).unwrap_or_else(|| panic!("nothing at {at:#x}"));
                if at == MAIN.1 + 1 { self.registers.insert(at, 0); }
            }
        }
        Some(bytes.len())
    }
    fn write_block(&mut self, command: u8, bytes: &[u8]) -> Option<()> {
        self.step()?;
        if command & 0x80 != 0 {
            let [low, high, count, flags] = *bytes else { panic!("a window has four bytes") };
            assert!(flags <= 1 && (flags == 1) == (count == 0));
            self.windows[usize::from(command - 0x80)] = Some((u16::from_le_bytes([low, high]), count, flags == 1));
            return Some(());
        }
        let (at, _, write) = self.windows[usize::from(command)].expect("a window that was opened");
        assert!(write, "a window for reading");
        assert!(!FIRMWARE.contains(&at), "the firmware is not ours");
        self.written.push((at, bytes.to_vec()));
        self.bytes(at, bytes);
        Some(())
    }
    fn wait(&mut self, ms: u32) { self.waited += ms; }
}

fn start(kind: Kind, told: Told) -> (Link<Model>, Pad, Decoder) {
    let mut link = Link::new(Model::new(kind));
    let pad = begin(&mut link, told).expect("a touchpad");
    (link, pad, Decoder::new(pad))
}
fn poll(link: &mut Link<Model>, d: &mut Decoder, now: u32) -> (Report, Vec<Event>) {
    let mut events = Vec::new();
    let report = d.poll(link, now, SCREEN, |e| events.push(e)).unwrap();
    (report, events)
}
const THINKPAD: Told = Told { clickpad: true, stick_buttons: true };

#[test]
fn starts_and_writes_nothing_else() {
    for kind in [Kind::Old, Kind::New] {
        let (link, pad, _) = start(kind, THINKPAD);
        assert_eq!(pad.size(), (0x520, 0x2c0));
        assert!(pad.has_stick());
        // Awake and set up, its own sources but not those of the firmware and
        // of relative movement, then the stick.
        assert_eq!(link.bus.written, [(MAIN.0, vec![0x84]), (MAIN.0 + 1, vec![0b11_0110]), (STICK, vec![0xf4])]);
    }
}

#[test]
fn a_finger_moves_the_pointer() {
    for kind in [Kind::Old, Kind::New] {
        let (mut link, _, mut d) = start(kind, THINKPAD);
        assert_eq!(poll(&mut link, &mut d, 0), (Report::Nothing, vec![]));
        link.bus.touch(kind, &[(0, 400, 400)]);
        assert_eq!(poll(&mut link, &mut d, 10), (Report::Events, vec![(0, 0, 0, 0)]));
        // To the right and upwards
        link.bus.touch(kind, &[(0, 600, 500)]);
        let (_, e) = poll(&mut link, &mut d, 20);
        assert!(e.len() == 1 && e[0].0 > 200 && e[0].1 < -100, "{e:?}");
        link.bus.touch(kind, &[]);
        assert_eq!(poll(&mut link, &mut d, 400).1, [(0, 0, 0, 0)]);
    }
}

#[test]
fn a_palm_and_a_pen_are_no_fingers() {
    let (mut link, _, mut d) = start(Kind::New, THINKPAD);
    for other in [2, 3, 4] {
        for x in [400, 900] {
            link.bus.touch(Kind::New, &[(0, x, 400)]);
            link.bus.packets.get_mut(&TOUCH_DATA).unwrap()[2] = other;
            assert_eq!(poll(&mut link, &mut d, 0).1, [(0, 0, 0, 0)]);
        }
    }
}

#[test]
fn two_fingers_scroll_and_any_place_counts() {
    for kind in [Kind::Old, Kind::New] {
        let (mut link, _, mut d) = start(kind, THINKPAD);
        link.bus.touch(kind, &[(1, 400, 200), (4, 700, 200)]);
        poll(&mut link, &mut d, 10);
        link.bus.touch(kind, &[(1, 400, 500), (4, 700, 500)]);
        let (_, e) = poll(&mut link, &mut d, 20);
        assert!(e.len() == 1 && e[0].0 == 0 && e[0].1 == 0 && e[0].2 != 0, "{e:?}");
    }
}

#[test]
fn tap_and_click() {
    for kind in [Kind::Old, Kind::New] {
        let (mut link, _, mut d) = start(kind, THINKPAD);
        link.bus.touch(kind, &[(0, 400, 400)]);
        poll(&mut link, &mut d, 10);
        link.bus.touch(kind, &[]);
        assert_eq!(poll(&mut link, &mut d, 60).1, [(0, 0, 0, 1), (0, 0, 0, 0)]);
        // The surface goes down under two fingers.
        link.bus.touch(kind, &[(0, 400, 400), (1, 600, 400)]);
        link.bus.bytes(LINES, &[0xfe]);
        link.bus.raise(1 << 4);
        assert_eq!(poll(&mut link, &mut d, 500).1.last().unwrap().3, 2);
        link.bus.bytes(LINES, &[0xff]);
        link.bus.raise(1 << 4);
        assert_eq!(poll(&mut link, &mut d, 900).1.last().unwrap().3, 0);
    }
}

#[test]
fn buttons_of_the_stick_and_of_the_touchpad() {
    let (mut link, _, mut d) = start(Kind::New, THINKPAD);
    // Lines 3, 4 and 5 are left, right and middle of the stick.
    for (line, button) in [(3, 1), (4, 2), (5, 4)] {
        link.bus.bytes(LINES, &[!(1u8 << line)]);
        link.bus.raise(1 << 4);
        assert_eq!(poll(&mut link, &mut d, 0).1, [(0, 0, 0, button)]);
    }
    // Line 1 is no button, and a clickpad has only one.
    link.bus.bytes(LINES, &[!0b110]);
    link.bus.raise(1 << 4);
    assert_eq!(poll(&mut link, &mut d, 0).1, [(0, 0, 0, 0)]);
    // Without a clickpad and a stick they are left, right, middle.
    let (mut link, _, mut d) = start(Kind::New, Told::default());
    for (line, button) in [(0, 1), (2, 2), (3, 4), (4, 0)] {
        link.bus.bytes(LINES, &[!(1u8 << line)]);
        link.bus.raise(1 << 4);
        assert_eq!(poll(&mut link, &mut d, 0).1, [(0, 0, 0, button)]);
    }
}

#[test]
fn the_stick_moves_and_drags() {
    let (mut link, _, mut d) = start(Kind::New, THINKPAD);
    // The answer to "report movements" is no movement.
    link.bus.mouse(&[0xfa]);
    assert_eq!(poll(&mut link, &mut d, 0), (Report::Nothing, vec![]));
    // Two packets, cut in the middle
    link.bus.mouse(&[0x08, 5, 3, 0x38, 0xfe]);
    assert_eq!(poll(&mut link, &mut d, 0).1, [(5, -3, 0, 0)]);
    link.bus.mouse(&[0xff]);
    assert_eq!(poll(&mut link, &mut d, 0).1, [(-2, 1, 0, 0)]);
    link.bus.bytes(LINES, &[!(1u8 << 3)]);
    link.bus.raise(1 << 4);
    poll(&mut link, &mut d, 0);
    link.bus.mouse(&[0x08, 5, 3]);
    assert_eq!(poll(&mut link, &mut d, 0).1, [(5, -3, 0, 1)]);
    // A byte with an error ends the packet it is in.
    link.bus.mouse(&[0x08, 5]);
    link.bus.packets.get_mut(&(STICK + 2)).unwrap()[4..6].copy_from_slice(&[0x41, 9]);
    assert_eq!(poll(&mut link, &mut d, 0).0, Report::Nothing);
    link.bus.mouse(&[0x08, 1, 1]);
    assert_eq!(poll(&mut link, &mut d, 0).1, [(1, -1, 0, 1)]);
}

#[test]
fn a_reset_is_noticed_and_it_starts_again() {
    let (mut link, _, mut d) = start(Kind::New, THINKPAD);
    link.bus.touch(Kind::New, &[(0, 400, 400)]);
    link.bus.bytes(MAIN.1, &[0x80]);
    assert_eq!(poll(&mut link, &mut d, 0), (Report::Lost, vec![]));
    link.bus.bytes(MAIN.1, &[0]);
    link.bus.waited = 0;
    let pad = begin(&mut link, THINKPAD).unwrap();
    d = Decoder::new(pad);
    link.bus.touch(Kind::New, &[(0, 400, 400)]);
    assert_eq!(poll(&mut link, &mut d, 0).0, Report::Events);
    sleep(&mut link, &pad).unwrap();
    assert_eq!(link.bus.written.last().unwrap(), &(MAIN.0, vec![0x85]));
}

#[test]
fn silence_at_any_point_ends_the_start() {
    for kind in [Kind::Old, Kind::New] {
        let (link, ..) = start(kind, THINKPAD);
        for n in 0..link.bus.transfers {
            let mut link = Link::new(Model::new(kind));
            link.bus.silent_after = Some(n);
            assert!(begin(&mut link, THINKPAD).is_none(), "after {n}");
            // The next start does not trust what the first one has set.
            (link.bus.silent_after, link.bus.waited) = (None, 0);
            assert!(begin(&mut link, THINKPAD).is_some(), "again after {n}");
        }
    }
}

#[test]
fn what_is_not_understood_is_left_alone() {
    let refused = |change: &dyn Fn(&mut Model)| {
        let mut link = Link::new(Model::new(Kind::New));
        change(&mut link.bus);
        assert!(begin(&mut link, THINKPAD).is_none());
        assert_eq!(link.bus.written, []);
    };
    refused(&|m| m.version = Some(0));
    refused(&|m| m.version = Some(3));
    // It waits for firmware.
    refused(&|m| m.bytes(MAIN.1, &[0x40]));
    // No table, no fingers, no size
    refused(&|m| m.line(0xe9, [0; 6]));
    refused(&|m| m.line(0xdd, [0xa0, 0, 0x50, 0x20, 2, 0x54]));
    refused(&|m| { m.packets.insert(0x51, vec![0; 14]); });
    refused(&|m| m.bytes(0xa0, &[0]));
    refused(&|m| m.bytes(0xa7, &[36]));
    // Lists that end too early or never
    refused(&|m| { m.packets.insert(0xa9, vec![2, 0x81, 0xff, 0xff, 0xff, 0xff]); });
    refused(&|m| { m.packets.insert(0xa8, vec![0, 0xff, 0xff]); });
}

#[test]
fn a_table_without_an_end_is_refused() {
    let mut link = Link::new(Model::new(Kind::New));
    for page in 0..=255u16 {
        for at in (5..=0xe9).rev().step_by(6) { link.bus.line(page << 8 | at, [1, 1, 1, 1, 0, 1]); }
    }
    assert!(begin(&mut link, THINKPAD).is_none());
}

#[test]
fn garbage_does_not_break_it() {
    let mut seed = 1u32;
    let mut random = || { seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5; seed as u8 };
    for kind in [Kind::Old, Kind::New] {
        for _ in 0..3000 {
            let mut link = Link::new(Model::new(kind));
            let keys: Vec<u16> = link.bus.registers.keys().copied().filter(|at| at & 0xff < 0xd1).collect();
            for _ in 0..3 {
                let at = keys[usize::from(random()) % keys.len()];
                link.bus.registers.insert(at, random());
            }
            for packet in link.bus.packets.values_mut() {
                if random() < 60 { let i = usize::from(random()) % packet.len(); packet[i] = random(); }
            }
            // Only fields that say how long something is may leave the model.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let Some(pad) = begin(&mut link, THINKPAD) else { return Ok(()) };
                let mut d = Decoder::new(pad);
                link.bus.touch(kind, &[(0, 65535, 65535)]);
                d.poll(&mut link, 0, SCREEN, |_| ()).map(|_| ()).ok_or(())
            }))
            .map_err(|e| {
                let text = e.downcast_ref::<String>().cloned().unwrap_or_default();
                assert!(text.contains("nothing at") || text.contains("is shorter"), "{text}");
            });
        }
    }
}
