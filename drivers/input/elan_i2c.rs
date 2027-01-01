// SPDX-License-Identifier: MIT
//! Touchpads of ELAN on I2C that speak the protocol of their maker instead of
//! HID. Firmware names them ELAN0000, ELAN0100, ELAN0600 and so on.
//!
//! The public Linux driver elan_i2c served as a description of the protocol.
//! Nothing here writes to the firmware of a touchpad. Its calls for that are
//! left out on purpose.
use super::touch::{Event, Hand};

// Registers. A read gives two bytes, a write takes two.
const DESCRIPTOR: u16 = 0x0001;
const REPORT_DESCRIPTOR: u16 = 0x0002;
const CONTROL: u16 = 0x0005;
const PATTERN: u16 = 0x0100;
const PRODUCT: u16 = 0x0101;
const CHIP: u16 = 0x0103;
const SURFACE: u16 = 0x0104;
const WIDTH: u16 = 0x0106;
const HEIGHT: u16 = 0x0107;
const CHIP_OLD: u16 = 0x0110;
const MODE: u16 = 0x0300;

// Values for CONTROL
const RESET: u16 = 0x0100;
const WAKE: u16 = 0x0800;
const SLEEP: u16 = 0x0801;

const ABSOLUTE: u16 = 1;
/// The longest report
pub(crate) const REPORT: usize = 39;

/// One write, then a read if there is room for an answer
pub(crate) trait Io {
    fn transfer(&mut self, tx: &[u8], rx: &mut [u8]) -> Option<()>;
    fn wait(&mut self, ms: u32);
}
fn read(io: &mut impl Io, register: u16) -> Option<[u8; 2]> {
    let mut answer = [0; 2];
    io.transfer(&register.to_le_bytes(), &mut answer)?;
    Some(answer)
}
fn write(io: &mut impl Io, register: u16, value: u16) -> Option<()> {
    let ([a, b], [c, d]) = (register.to_le_bytes(), value.to_le_bytes());
    io.transfer(&[a, b, c, d], &mut [])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Pad {
    pub product: u16,
    pub chip: u16,
    /// The highest position to the right and upwards
    pub size: (i32, i32),
    pub clickpad: bool,
    /// Bytes of a report
    pub length: usize,
}

/// It answers 100 ms later, and may raise its interrupt for that.
pub(crate) fn reset(io: &mut impl Io) -> Option<()> {
    write(io, CONTROL, RESET)
}

/// Takes the answer to the reset and switches to positions of the fingers.
pub(crate) fn begin(io: &mut impl Io) -> Option<Pad> {
    io.transfer(&[], &mut [0; 2])?;
    // It wants to be asked for these, although they say nothing new.
    io.transfer(&DESCRIPTOR.to_le_bytes(), &mut [0; 30])?;
    io.transfer(&REPORT_DESCRIPTOR.to_le_bytes(), &mut [0; 158])?;

    let product = u16::from_le_bytes(read(io, PRODUCT)?);
    // Old firmware does not know this question.
    let pattern = match read(io, PATTERN)? {
        [0xff, 0xff] => 0,
        [_, pattern] => pattern,
    };
    let chip = if pattern == 0 { u16::from(read(io, CHIP_OLD)?[0]) } else { u16::from_be_bytes(read(io, CHIP)?) };
    let clickpad = read(io, SURFACE)?[0] & 0x10 != 0;

    // In some ASUS notebooks it has to be awake before the mode is set.
    let early = matches!((chip, product), (0x0e, 5..=7 | 9 | 0x13) | (8, 0x26));
    if early {
        write(io, CONTROL, WAKE)?;
        io.wait(200);
    }
    write(io, MODE, ABSOLUTE)?;
    if !early {
        write(io, CONTROL, WAKE)?;
    }
    let mut size = |register| Some(i32::from(u16::from_le_bytes(read(io, register)?)));
    let size = (size(WIDTH)?, size(HEIGHT)?);
    if !(100..0xffff).contains(&size.0) || !(100..0xffff).contains(&size.1) {
        return None;
    }
    Some(Pad { product, chip, size, clickpad, length: if pattern <= 1 { 34 } else { REPORT } })
}

/// Leaves it as it was before the start, and awake. Some are wired to the
/// keyboard controller as well and go on there as a simple mouse.
pub(crate) fn release(io: &mut impl Io) {
    if reset(io).is_some() {
        io.wait(100);
        let _ = io.transfer(&[], &mut [0; 2]);
    }
    let _ = write(io, CONTROL, WAKE);
}

/// Only for the time without power. The next start wakes it up.
pub(crate) fn sleep(io: &mut impl Io) {
    let _ = write(io, CONTROL, SLEEP);
}

const SLOTS: usize = 5;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Decoder {
    pad: Pad,
    hand: Hand,
    /// Where the fingers are, counted from the lower left corner
    fingers: [Option<(i32, i32)>; SLOTS],
    stick: u8,
    /// Fingers and buttons of the surface do nothing. The pointing stick does.
    pub silent: bool,
}
impl Decoder {
    pub fn new(pad: Pad) -> Self {
        Self { pad, hand: Hand::new(pad.size, pad.clickpad), fingers: [None; SLOTS], stick: 0, silent: false }
    }
    /// Reports are missing: what comes next is no continuation.
    pub fn forget(&mut self) {
        self.hand.forget();
        self.fingers = [None; SLOTS];
        self.stick = 0;
    }

    /// False if this is no report
    pub fn take(&mut self, report: &[u8], now: u32, screen: (u32, u32), mut event: impl FnMut(Event)) -> bool {
        if report.len() < self.pad.length {
            return false;
        }
        let fine = match report[2] {
            0x5d => false,
            0x60 => true,
            0x5e | 0x5f => {
                self.stick = report[3] & 7;
                let (mut right, mut down) = (0, 0);
                if report[6] & 15 == 6 {
                    // Nine bits each. The highest is told apart and inverted.
                    let high = |byte: u8| i32::from(byte ^ 0x80) << 1;
                    right = i32::from(report[7]) - high(report[4]);
                    down = high(report[5]) - i32::from(report[8]);
                }
                event((right, down, 0, self.hand.surface() | self.stick));
                return true;
            }
            _ => return false,
        };
        if self.silent {
            *self = Self { stick: self.stick, silent: true, ..Self::new(self.pad) };
            event((0, 0, 0, self.stick));
            return true;
        }
        let info = report[3];
        // Only fingers that are there take up room.
        let mut places = report[4..].chunks_exact(5);
        for (i, finger) in self.fingers.iter_mut().enumerate() {
            if info >> (3 + i) & 1 == 0 {
                *finger = None;
                continue;
            }
            let Some(p) = places.next() else { return false };
            let at = if fine {
                (i32::from(p[0]) << 8 | i32::from(p[1]), i32::from(p[2]) << 8 | i32::from(p[3]))
            } else {
                (i32::from(p[0] >> 4) << 8 | i32::from(p[1]), i32::from(p[0] & 15) << 8 | i32::from(p[2]))
            };
            // A place outside of the surface is a mistake. The last one counts.
            if at.0 <= self.pad.size.0 && at.1 <= self.pad.size.1 {
                *finger = Some(at);
            }
        }
        let there = self.fingers.iter().flatten().count();
        // Two fingers count together, so that either may move.
        let many = if there == 2 { 2 } else { 1 };
        let (mut x, mut y) = (0, 0);
        for at in self.fingers.iter().flatten().take(many) {
            (x, y) = (x + at.0 / many as i32, y + at.1 / many as i32);
        }
        self.hand.frame(there as u8, (x, self.pad.size.1 - y), info & 7, self.stick, now, screen, event);
        true
    }
}
