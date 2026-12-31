// SPDX-License-Identifier: MIT
//! ELAN touchpads on the PS/2 port, hardware versions 3 and 4 (since about
//! 2011). Written from the description of the protocol in the Linux
//! documentation (input/devices/elantech.rst), its limits and exceptions
//! compared with drivers/input/mouse/elantech.c. Versions 1 and 2 are older
//! and stay a simple mouse, as does everything that is not understood.

use super::touch::{Event, Hand};
use super::Port;

// Questions
const RANGE: u8 = 0;
const VERSION: u8 = 1;
const ABILITIES: u8 = 2;
const SAMPLE: u8 = 3;
const BODY: u8 = 5;

const STATUS: u8 = 0xe9;
const ESCAPE: u8 = 0xf8;
const SCALE_1: u8 = 0xe6;

/// The answer to "scale 1:1" three times
pub(crate) fn knocked(answer: [u8; 3]) -> bool {
    matches!(answer, [0x3c, 3, 0xc8 | 0])
}

/// The firmware's version, in the way that all versions understand. Some mice
/// know the knock as well, but then answer with their settings.
pub(crate) fn version(port: &mut impl Port) -> Option<u32> {
    port.send(SCALE_1)?;
    for shift in [6, 4, 2, 0] {
        port.send(0xe8)?;
        port.send(VERSION >> shift & 3)?;
    }
    port.send(STATUS)?;
    let [a, b, c] = port.replies()?;
    let rate = matches!(c, 200 | 100 | 80 | 60 | 40 | 20 | 10);
    let newer = a & 15 >= 6 && b & 0xaf == 0x0f && c < 40;
    (a != 0 && (b == 0 || newer || !rate)).then(|| u32::from_be_bytes([0, a, b, c]))
}

fn query(port: &mut impl Port, what: u8) -> Option<[u8; 3]> {
    port.send(ESCAPE)?;
    port.send(what)?;
    port.send(STATUS)?;
    port.replies()
}
/// The register's number and the values, each after an escape
fn register(port: &mut impl Port, bytes: &[u8]) -> Option<()> {
    for byte in [0].iter().chain(bytes) {
        port.send(ESCAPE)?;
        port.send(*byte)?;
    }
    Some(())
}
fn write(port: &mut impl Port, bytes: &[u8]) -> Option<()> {
    register(port, bytes)?;
    port.send(SCALE_1)
}
fn read(port: &mut impl Port, number: u8) -> Option<[u8; 3]> {
    register(port, &[number])?;
    port.send(STATUS)?;
    port.replies()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    /// Hardware version 3: one or two packets with all fingers
    Whole,
    /// Hardware version 4: a packet for each finger, or for the way of two
    Single,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Pad {
    pub version: u32,
    format: Format,
    /// The packets carry a check sum and have other fixed bits.
    crc: bool,
    /// Bit 3 of the first byte is not fixed.
    loose: bool,
    size: (i32, i32),
    clickpad: bool,
    middle: bool,
    pub stick: bool,
}

/// These need the format with a check sum without saying so.
fn crc_unsaid((maker, model): (&[u8], &[u8])) -> bool {
    const MODELS: [&[u8]; 9] = [
        b"CELSIUS H730", b"CELSIUS H760", b"LIFEBOOK E544", b"LIFEBOOK E546", b"LIFEBOOK E547",
        b"LIFEBOOK E554", b"LIFEBOOK E556", b"LIFEBOOK E557", b"LIFEBOOK U745",
    ];
    maker.starts_with(b"FUJITSU") && MODELS.iter().any(|m| model.starts_with(m))
}
fn middle_unsaid((maker, model): (&[u8], &[u8])) -> bool {
    maker.starts_with(b"FUJITSU") && [&b"CELSIUS H730"[..], b"CELSIUS H760", b"CELSIUS H780"].iter().any(|m| model.starts_with(m))
}
/// Its touchpad fails when it shall use its full resolution.
fn coarse((maker, model): (&[u8], &[u8])) -> bool {
    maker.starts_with(b"GIGABYTE") && model.starts_with(b"U2442")
}

/// Switches it over. After None it needs a reset. `computer` is the maker and
/// the model. Reporting is still off afterwards.
pub(crate) fn begin(port: &mut impl Port, version: u32, computer: Option<(&[u8], &[u8])>) -> Option<Pad> {
    let mut body = version >> 16 & 15;
    let format = match body {
        5 => Format::Whole,
        6..=15 => Format::Single,
        _ => return None,
    };
    port.reset()?;
    // The new ones share the number 15 and have another question for it.
    let newer = body == 15 && matches!(version & 0xff, 1 | 2);
    let [able, columns, _] = query(port, ABILITIES)?;
    let sample = query(port, SAMPLE)?;
    if newer {
        let [high, low, _] = query(port, BODY)?;
        body = u32::from(high) << 8 | u32::from(low);
    }
    if format == Format::Whole && sample[1] == 0x74 {
        // Linux knows this one to be broken outside the simple mode.
        return None;
    }
    let stick = able & 0x80 != 0;
    let product = if newer { u32::from(sample[0]) << 8 } else { 0 } | u32::from(sample[1]);
    if stick && body == 0x11 && matches!(product, 8 | 9 | 0x0d | 0x0e) {
        // Its stick sends nonsense until it reports in another way.
        write(port, &[7, 0x10, 3])?;
        if read(port, 7)?[..2] != [0x10, 3] {
            return None;
        }
    }
    let [high, x, y] = query(port, RANGE)?;
    let size = (i32::from(high & 15) << 8 | i32::from(x), i32::from(high >> 4) << 8 | i32::from(y));
    if size.0 < 256 || size.1 < 256 {
        return None;
    }
    let has = |what: fn((&[u8], &[u8])) -> bool| computer.is_some_and(what);
    match format {
        Format::Whole => {
            write(port, &[0x10, if has(coarse) { 1 } else { 0x0b }])?;
            read(port, 0x10)?;
        }
        Format::Single if columns < 2 => return None,
        Format::Single => write(port, &[7, 0, 1])?,
    }
    let clickpad = version & 0x1000 != 0;
    let notifies = version & 0x0f_2000 == 0x0f_2000 && version & 0xff != 0;
    Some(Pad {
        version,
        format,
        crc: version & 0x4000 != 0 || has(crc_unsaid),
        loose: body == 7 && sample[1] == 0x2a,
        size,
        clickpad,
        middle: !clickpad && (notifies || has(middle_unsaid)),
        stick,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Nothing,
    Stick,
    First,
    Second,
    Status,
    Head,
    Motion,
}

/// None if it cannot be a packet
fn kind(pad: &Pad, p: &[u8; 6]) -> Option<Kind> {
    if pad.stick && (pad.format == Format::Single || !pad.crc) && p[3] & 15 == 6 {
        // The signs are told four times.
        let (right, down) = (p[1] >> 7, p[2] >> 7);
        let fits = p[0] & 0xf8 == (down ^ 1) << 5 | (right ^ 1) << 4
            && (p[1] | p[2]) & 0x7f == 0
            && p[3] == 6 | right << 4 | down << 5;
        return fits.then_some(Kind::Stick);
    }
    match pad.format {
        Format::Whole if *p == [0xc4, 0xff, 0xff, 2, 0xff, 0xff] => Some(Kind::Nothing),
        Format::Whole if pad.crc => match p[3] & 9 {
            8 => Some(Kind::First),
            9 => Some(Kind::Second),
            _ => None,
        },
        Format::Whole => match (p[0] & 0x0c, p[3] & 0xcf) {
            (4, 2) => Some(Kind::First),
            (0x0c, 0x0c | 0x0d) => Some(Kind::Second),
            _ => None,
        },
        Format::Single => {
            let fits = if pad.crc { p[3] & 8 == 0 } else { p[3] & 0x1c == 0x10 && (pad.loose || p[0] & 8 == 0) };
            match p[3] & 3 {
                _ if !fits => None,
                0 => Some(Kind::Status),
                1 => Some(Kind::Head),
                2 => Some(Kind::Motion),
                _ => None,
            }
        }
    }
}

const SLOTS: usize = 5;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Decoder {
    pad: Pad,
    hand: Hand,
    packet: [u8; 6],
    have: usize,
    last: u32,
    wrong: u8,
    /// Where the fingers are, counted from the lower left corner
    fingers: [Option<(i32, i32)>; SLOTS],
    stick: u8,
}
impl Decoder {
    /// After that many bytes without a packet it is no longer in this mode.
    const LOST: u8 = 60;
    /// Longer than any pause within a packet
    const PAUSE_MS: u32 = 100;

    pub fn new(pad: Pad) -> Self {
        Self {
            pad,
            hand: Hand::new(pad.size, pad.clickpad),
            packet: [0; 6],
            have: 0,
            last: 0,
            wrong: 0,
            fingers: [None; SLOTS],
            stick: 0,
        }
    }
    pub fn lost(&self) -> bool {
        self.wrong >= Self::LOST
    }
    pub fn drop_partial(&mut self) {
        self.have = 0;
    }

    /// True after a whole packet
    pub fn push(&mut self, byte: u8, now: u32, screen: (u32, u32), event: impl FnMut(Event)) -> bool {
        if self.have != 0 && now.wrapping_sub(self.last) > Self::PAUSE_MS {
            self.have = 0;
        }
        self.last = now;
        self.packet[self.have] = byte;
        self.have += 1;
        if self.have < 6 {
            return false;
        }
        let Some(kind) = kind(&self.pad, &self.packet) else {
            // It may begin one byte later.
            self.packet.copy_within(1.., 0);
            self.have = 5;
            self.wrong = self.wrong.saturating_add(1);
            return false;
        };
        self.have = 0;
        self.wrong = 0;
        self.take(kind, now, screen, event);
        true
    }

    fn take(&mut self, kind: Kind, now: u32, screen: (u32, u32), mut event: impl FnMut(Event)) {
        let p = self.packet;
        let place = || (i32::from(p[1] & 15) << 8 | i32::from(p[2]), i32::from(p[4] & 15) << 8 | i32::from(p[5]));
        let slot = |byte: u8| usize::from(byte >> 5).checked_sub(1).filter(|s| *s < SLOTS);
        let mut count = None;
        match kind {
            Kind::Nothing => return,
            Kind::Stick => {
                // Some firmware sends a wrong way now and then. Then the signs
                // do not match.
                if p[4] != 0x80 && p[5] != 0x80 && (p[1] ^ p[4]) & 0x80 != 0 && (p[2] ^ p[5]) & 0x80 != 0 {
                    self.stick = p[0] & 7;
                    event((i32::from(p[4] as i8), -i32::from(p[5] as i8), 0, self.hand.surface() | self.stick));
                }
                return;
            }
            Kind::First | Kind::Second => {
                let fingers = p[0] >> 6;
                match (fingers, kind) {
                    (0, _) => self.fingers = [None; SLOTS],
                    // The other finger follows in the next packet.
                    (2, Kind::First) => {
                        self.fingers = [None; SLOTS];
                        self.fingers[0] = Some(place());
                        return;
                    }
                    (2, _) if self.fingers[0].is_none() => return,
                    (2, _) => self.fingers[1] = Some(place()),
                    _ => {
                        self.fingers = [None; SLOTS];
                        self.fingers[0] = Some(place());
                    }
                }
                count = Some(fingers);
            }
            Kind::Status => {
                for (i, finger) in self.fingers.iter_mut().enumerate() {
                    if p[1] >> i & 1 == 0 {
                        *finger = None;
                    }
                }
            }
            Kind::Head => {
                let Some(slot) = slot(p[3]) else { return };
                self.fingers[slot] = Some(place());
            }
            Kind::Motion => {
                let Some(first) = slot(p[0]) else { return };
                let far = if p[0] & 0x10 != 0 { 5 } else { 1 };
                for (slot, right, up) in [(Some(first), p[1], p[2]), (slot(p[3]), p[4], p[5])] {
                    // A finger whose beginning got lost has no place to move from.
                    if let Some(at) = slot.and_then(|s| self.fingers[s].as_mut()) {
                        let step = |at: i32, by: u8, end: i32| (at + i32::from(by as i8) * far).clamp(0, end);
                        *at = (step(at.0, right, self.pad.size.0), step(at.1, up, self.pad.size.1));
                    }
                }
            }
        }
        let there = self.fingers.iter().flatten().count() as u8;
        // Two fingers count together, so that either may move.
        let many = if there == 2 { 2 } else { 1 };
        let (mut x, mut y) = (0, 0);
        for at in self.fingers.iter().flatten().take(many) {
            (x, y) = (x + at.0 / many as i32, y + at.1 / many as i32);
        }
        let here = (x.clamp(0, self.pad.size.0), self.pad.size.1 - y.clamp(0, self.pad.size.1));
        let keys = p[0] & if self.pad.middle { 7 } else { 3 };
        self.hand.frame(count.unwrap_or(there), here, keys, self.stick, now, screen, event);
    }
}
