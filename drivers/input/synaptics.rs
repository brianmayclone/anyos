// SPDX-License-Identifier: MIT
//! Synaptics touchpads on the PS/2 port. They begin as a simple mouse. In their
//! absolute mode they tell where the finger is, how many there are, and pass on
//! the packets of the pointing stick between the keys. Written from the
//! "Synaptics PS/2 TouchPad Interfacing Guide" (511-000275-01).
//!
//! Whatever is not understood leaves the touchpad the simple mouse it was.

/// The commands of a PS/2 device, each with its acknowledgement.
pub(crate) trait Port {
    fn send(&mut self, byte: u8) -> Option<()>;
    fn reply(&mut self) -> Option<u8>;
}

/// Four times two bits, as the argument of "set resolution".
fn special(port: &mut impl Port, value: u8) -> Option<()> {
    port.send(0xe6)?;
    for shift in [6, 4, 2, 0] {
        port.send(0xe8)?;
        port.send(value >> shift & 3)?;
    }
    Some(())
}
fn query(port: &mut impl Port, what: u8) -> Option<[u8; 3]> {
    special(port, what)?;
    port.send(0xe9)?;
    Some([port.reply()?, port.reply()?, port.reply()?])
}

const IDENTITY: u8 = 0x47;
/// Absolute, 80 packets a second, with the width of the finger
const MODE: u8 = 0x80 | 0x40 | 0x01;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Pad {
    pub version: (u8, u8),
    low: (i32, i32),
    high: (i32, i32),
    /// The whole surface is the button.
    clickpad: bool,
    /// Buttons beyond left and right. On ThinkPads those of the pointing stick.
    more: u8,
    pub stick: bool,
}

/// The questions by which touchpads tell what they are: this one, and for
/// others "scale 1:1" three times. A simple mouse answers with its settings.
pub(crate) fn ask(port: &mut impl Port) -> [Option<[u8; 3]>; 2] {
    let first = query(port, 0);
    if first.is_none_or(|a| version(a).is_some()) {
        return [first, None];
    }
    let mut other = || {
        for byte in [0xe6, 0xe6, 0xe6, 0xe9] {
            port.send(byte)?;
        }
        Some([port.reply()?, port.reply()?, port.reply()?])
    };
    [first, other()]
}
/// Major and minor, if it is one of these.
pub(crate) fn version([minor, id, major]: [u8; 3]) -> Option<(u8, u8)> {
    (id == IDENTITY).then_some((major & 15, minor))
}

/// Switches it over. After None the caller has to restore the defaults.
/// Reporting is still off afterwards.
pub(crate) fn begin(port: &mut impl Port, version: (u8, u8)) -> Option<Pad> {
    let [able, _, fingers] = query(port, 2)?;
    // Without the width it cannot tell two fingers from one.
    if able & 0x80 == 0 || fingers & 2 == 0 {
        return None;
    }
    let queries = able >> 4 & 7;
    let more = if queries >= 1 { query(port, 9)?[1] >> 4 } else { 0 };
    let [first, second, _] = if queries >= 4 { query(port, 0x0c)? } else { [0; 3] };
    let corner = |b: [u8; 3]| (i32::from(b[0]) << 5 | i32::from(b[1] & 15) << 1, i32::from(b[2]) << 5 | i32::from(b[1] >> 4) << 1);
    let (mut low, mut high) = ((1472, 1408), (5472, 4448));
    if queries >= 5 && first & 2 != 0 {
        let told = corner(query(port, 0x0d)?);
        if told.0 > low.0 + 1000 && told.1 > low.1 + 500 {
            high = told;
        }
    }
    if queries >= 7 && second & 0x20 != 0 {
        let told = corner(query(port, 0x0f)?);
        if told.0 + 1000 < high.0 && told.1 + 500 < high.1 {
            low = told;
        }
    }
    let stick = fingers & 0x80 != 0;
    if stick {
        // The stick is a mouse of its own behind the touchpad: enable it.
        special(port, 0xf4)?;
        port.send(0xf3)?;
        port.send(0x28)?;
    }
    special(port, MODE)?;
    port.send(0xf3)?;
    port.send(0x14)?;
    Some(Pad { version, low, high, clickpad: first & 0x10 != 0 || second & 1 != 0, more: more.min(8), stick })
}

/// Puts packets of six bytes together.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Stream {
    packet: [u8; 6],
    have: usize,
    wrong: u8,
}
impl Stream {
    /// After that many bytes without a packet it is no longer in this mode.
    const LOST: u8 = 60;

    pub fn push(&mut self, byte: u8) -> Option<[u8; 6]> {
        let fits = match self.have {
            0 => byte & 0xc8 == 0x80,
            3 => byte & 0xc8 == 0xc0,
            _ => true,
        };
        if !fits {
            self.wrong = self.wrong.saturating_add(self.have as u8 + 1);
            self.have = 0;
            // It may be the first byte of the next one.
            if byte & 0xc8 != 0x80 {
                return None;
            }
        }
        self.packet[self.have] = byte;
        self.have += 1;
        if self.have < 6 {
            return None;
        }
        self.have = 0;
        self.wrong = 0;
        Some(self.packet)
    }
    pub fn lost(&self) -> bool {
        self.wrong >= Self::LOST
    }
    pub fn drop_partial(&mut self) {
        self.have = 0;
    }
}

const LEFT: u8 = 1;
const RIGHT: u8 = 2;
const MIDDLE: u8 = 4;
/// Pressure of a finger that arrives, and of one that is still there
const ARRIVES: u8 = 30;
const STAYS: u8 = 25;
/// Units by which a resting finger trembles
const TREMBLE: i32 = 6;
const TAP_MS: u32 = 180;

#[derive(Clone, Copy, Debug)]
struct Touch {
    began: u32,
    /// Position without the trembling, and the one where it began
    at: (i32, i32),
    start: (i32, i32),
    fingers: u8,
    most: u8,
    moved: bool,
}

/// What the fingers mean.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Fingers {
    pad: Pad,
    touch: Option<Touch>,
    palm: bool,
    rest: i32,
    /// Buttons of the surface and of the stick
    surface: u8,
    keys: u8,
    stick: u8,
}

/// Right, down, wheel, buttons
pub(crate) type Event = (i32, i32, i32, u8);

impl Fingers {
    pub fn new(pad: Pad) -> Self {
        Self { pad, touch: None, palm: false, rest: 0, surface: 0, keys: 0, stick: 0 }
    }

    fn buttons(&self) -> u8 {
        self.surface | self.keys | self.stick
    }

    /// At most two events, because a tap is a button that goes down and up.
    pub fn packet(&mut self, p: [u8; 6], now: u32, screen: (u32, u32), mut event: impl FnMut(Event)) {
        let width = (p[0] & 0x30) >> 2 | (p[0] & 4) >> 1 | (p[3] & 4) >> 2;
        match width {
            // A packet of the stick. 0xc0 are overflows, and part of the
            // acknowledgement that also comes this way.
            3 => {
                if p[1] & 0xc8 == 8 {
                    self.stick = p[1] & 7;
                    let sign = |bit: u8, byte: u8| i32::from(byte) - if p[1] & bit != 0 { 256 } else { 0 };
                    event((sign(0x10, p[4]), -sign(0x20, p[5]), 0, self.buttons()));
                }
                return;
            }
            // Of a second finger, which nobody asked for.
            2 => return,
            _ => {}
        }
        let (mut low, pressure) = ((p[4], p[5]), p[2]);
        if self.pad.more != 0 {
            self.keys = 0;
            if (p[0] ^ p[3]) & 2 != 0 {
                // Then the lowest bits of the position are buttons.
                self.keys = p[4] & 1 | (p[5] & 1) << 1 | (p[4] & 2) << 1;
                low = (p[4] & !3, p[5] & !3);
            }
        }
        let x = i32::from(low.0) | i32::from(p[1] & 15) << 8 | i32::from(p[3] & 0x10) << 8;
        let y = i32::from(low.1) | i32::from(p[1] >> 4) << 8 | i32::from(p[3] & 0x20) << 7;
        let here = (x.clamp(self.pad.low.0, self.pad.high.0), self.pad.high.1 - y.clamp(self.pad.low.1, self.pad.high.1));
        let size = (self.pad.high.0 - self.pad.low.0, self.pad.high.1 - self.pad.low.1);
        // A palm cancels a tap. Its edge can look like a new finger
        // before pressure falls, so ignore motion until the contact ends.
        if width >= 13 || self.palm {
            self.touch = None;
            self.palm = pressure >= STAYS;
        }
        let fingers = match width {
            _ if self.palm => 0,
            _ if pressure < if self.touch.is_some() { STAYS } else { ARRIVES } => 0,
            0 => 2,
            1 => 3,
            _ => 1,
        };
        let pressed = if self.pad.clickpad { (p[0] ^ p[3]) & 1 != 0 } else { p[0] & 3 != 0 };
        self.surface = match () {
            _ if !pressed => 0,
            _ if !self.pad.clickpad => p[0] & 3,
            // It stays what it was when the surface went down.
            _ if self.surface != 0 => self.surface,
            _ if fingers >= 2 => RIGHT,
            _ if fingers == 1 && here.1 > size.1 * 85 / 100 && here.0 > (self.pad.low.0 + self.pad.high.0) / 2 => RIGHT,
            _ => LEFT,
        };

        let old = self.touch.take();
        if fingers == 0 {
            self.rest = 0;
            let tap = old.filter(|t| !t.moved && !pressed && now.wrapping_sub(t.began) <= TAP_MS);
            if let Some(t) = tap {
                let button = [LEFT, RIGHT, MIDDLE][usize::from(t.most.clamp(1, 3)) - 1];
                event((0, 0, 0, self.buttons() | button));
            }
            return event((0, 0, 0, self.buttons()));
        }
        let mut t = old.unwrap_or(Touch { began: now, at: here, start: here, fingers, most: fingers, moved: false });
        t.most = t.most.max(fingers);
        t.moved |= pressed;
        let (mut right, mut down, mut wheel) = (0, 0, 0);
        if t.fingers != fingers {
            // The position may now be that of another finger.
            (t.fingers, t.at, t.start) = (fingers, here, here);
            self.rest = 0;
        } else {
            let calm = |old: i32, new: i32| old + (new - old - TREMBLE).max(0) + (new - old + TREMBLE).min(0);
            let next = (calm(t.at.0, here.0), calm(t.at.1, here.1));
            t.moved |= (next.0 - t.start.0).abs() > size.0 / 40 || (next.1 - t.start.1).abs() > size.1 / 25;
            // From the edge, so that nothing is lost between the pixels.
            let pixel = |at: (i32, i32)| {
                let of = |at: i32, size: i32, pixels: u32| (i64::from(at) * i64::from(pixels) / i64::from(size)) as i32;
                (of(at.0 - self.pad.low.0, size.0, screen.0), of(at.1, size.1, screen.1))
            };
            let (from, to) = (pixel(t.at), pixel(next));
            t.at = next;
            if fingers == 1 || pressed {
                (right, down) = (to.0 - from.0, to.1 - from.1);
            } else if fingers == 2 {
                let step = (screen.1 / 32).clamp(8, 128) as i32;
                let way = to.1 - from.1 + self.rest;
                wheel = (way / step).clamp(-8, 8);
                self.rest = way % step;
            }
        }
        self.touch = Some(t);
        event((right, down, wheel, self.buttons()));
    }
}
