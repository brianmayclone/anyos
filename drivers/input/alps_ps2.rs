// SPDX-License-Identifier: MIT
//! ALPS touchpads on the PS/2 port of the protocols that Linux calls V7 and V8
//! (about 2013 to 2019, among them many Dell Latitude). Packets, registers and
//! questions follow the public Linux driver drivers/input/mouse/alps.c as a
//! description of the interface. Older and other ones stay a simple mouse.

use super::touch::{Event, Hand};
use super::Port;

const SCALE_1: u8 = 0xe6;
const SCALE_2: u8 = 0xe7;
const RESOLUTION: u8 = 0xe8;
const STATUS: u8 = 0xe9;
const STREAM: u8 = 0xea;
const WRAP_OFF: u8 = 0xec;
const POLL: u8 = 0xf0;
const IDENTIFY: u8 = 0xf2;
const RATE: u8 = 0xf3;

/// Could the answer to "scale 1:1" three times be one of these? Simple mice
/// give the same, so more questions have to follow.
pub(crate) fn possible(answer: [u8; 3]) -> bool {
    answer[0] & 0xf8 == 0 && answer[1] == 0 && matches!(answer[2], 10 | 100)
}

fn thrice(port: &mut impl Port, command: u8) -> Option<[u8; 3]> {
    for _ in 0..3 {
        port.send(command)?;
    }
    port.send(STATUS)?;
    port.replies()
}
fn report(port: &mut impl Port, command: u8) -> Option<[u8; 3]> {
    port.send(RESOLUTION)?;
    port.send(0)?;
    thrice(port, command)
}

/// Four bits at a time, each as a harmless command of a mouse
fn nibble(port: &mut impl Port, value: u8) -> Option<()> {
    let (command, data) = match value & 15 {
        0 => (POLL, None),
        1 => (0xf6, None),
        2 => (SCALE_2, None),
        n @ 3..=9 => (RATE, Some([10, 20, 40, 60, 80, 100, 200][usize::from(n) - 3])),
        10 => {
            port.send(IDENTIFY)?;
            return port.reply().map(|_| ());
        }
        n @ 11..=14 => (RESOLUTION, Some(n - 11)),
        _ => (SCALE_1, None),
    };
    port.send(command)?;
    data.map_or(Some(()), |d| port.send(d))
}
fn address(port: &mut impl Port, register: u16) -> Option<()> {
    port.send(WRAP_OFF)?;
    [12, 8, 4, 0].into_iter().try_for_each(|shift| nibble(port, (register >> shift) as u8 & 15))
}
fn read(port: &mut impl Port, register: u16) -> Option<u8> {
    address(port, register)?;
    port.send(STATUS)?;
    let [high, low, value] = port.replies()?;
    (u16::from_be_bytes([high, low]) == register).then_some(value)
}
/// Writes to the register that was addressed last.
fn value(port: &mut impl Port, value: u8) -> Option<()> {
    nibble(port, value >> 4)?;
    nibble(port, value & 15)
}
/// Runs `work` while the registers are within reach. The way back is tried in
/// any case, or the touchpad would stay silent until the computer restarts.
fn registers<P: Port, T>(port: &mut P, work: impl FnOnce(&mut P) -> Option<T>) -> Option<T> {
    let opened = thrice(port, WRAP_OFF)
        .filter(|id| id[0] == 0x73 || id[0] == 0x88 && (matches!(id[1], 7 | 8) || matches!(id[1] & 0xf0, 0xb0 | 0xc0)));
    let result = opened.and_then(|_| work(port));
    port.send(STREAM)?;
    result
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    V7,
    V8,
    /// V8 with coarser positions
    V8Plus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Pad {
    format: Format,
    size: (i32, i32),
    clickpad: bool,
    pub stick: bool,
}

/// Switches it over. Ok(None): it is no such touchpad and nothing was changed.
/// Err: it needs a reset. Reporting is still off afterwards.
pub(crate) fn begin(port: &mut impl Port) -> Result<Option<Pad>, ()> {
    let ask = |port: &mut _| Some((report(port, SCALE_2)?, report(port, WRAP_OFF)?));
    let answers = ask(port);
    let left = port.send(STREAM);
    let Some((scale, wrap)) = answers.filter(|_| left.is_some()) else { return Err(()) };
    let format = match (scale, wrap) {
        (_, [0x88, version, _]) if matches!(version & 0xf0, 0xb0 | 0xc0) => Format::V7,
        ([0x73, 3, 0x14], _) => Format::V8,
        ([0x73, 3, 0x28], _) => Format::V8Plus,
        _ => return Ok(None),
    };
    match format {
        Format::V7 => begin_v7(port, wrap[1]),
        _ => begin_v8(port, format),
    }
    .map(Some)
    .ok_or(())
}

fn begin_v7(port: &mut impl Port, version: u8) -> Option<Pad> {
    let stick = registers(port, |port| {
        let stick = read(port, 0xc2c8)? & 0x80 != 0;
        read(port, 0xc2d9)?;
        address(port, 0xc2c9)?;
        value(port, 0x64)?;
        let mode = read(port, 0xc2c4)?;
        value(port, mode | 2)?;
        Some(stick)
    })?;
    Some(Pad { format: Format::V7, size: (0xfff, 0x7ff), clickpad: version != 0xba, stick })
}

fn begin_v8(port: &mut impl Port, format: Format) -> Option<Pad> {
    let mut told = |command: u8| {
        port.send(command)?;
        port.send(command)?;
        port.send(STATUS)?;
        port.replies()
    };
    let (second, first) = (told(POLL)?, told(STREAM)?);
    let electrodes = |byte: u8, right: i32, down: i32| (right + i32::from(byte & 15) - 1, down + i32::from(byte >> 4) - 1);
    let (size, clickpad, mut stick) = if format == Format::V8Plus {
        let (x, y) = electrodes(first[2], 16, 5);
        ((x * 128, y * 128), second[0] & 2 != 0, first[0] & 0x10 != 0)
    } else {
        let (x, y) = electrodes(second[0], 7, 7);
        ((x * 256, y * 256), second[1] & 8 != 0, false)
    };
    if format == Format::V8Plus && !stick {
        // Some ThinkPads tell of their stick only here.
        stick = matches!(registers(port, |port| read(port, 0xd7)), Some(0x0c | 0x1d));
    }
    for byte in [STREAM, STREAM, RATE, 0x64, RATE, 0x28, STREAM] {
        port.send(byte)?;
    }
    registers(port, |port| {
        address(port, 0x1d)?;
        value(port, 0x20)
    })?;
    Some(Pad { format, size, clickpad, stick })
}

/// One finger or the middle of two, from the upper left corner
type Place = (i32, i32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Packet {
    /// Nothing that is of use
    Nothing,
    Stick { right: i32, down: i32, buttons: u8 },
    Fingers { count: u8, here: Place, buttons: u8 },
    /// There are more than two fingers. The others follow in the next packet.
    Begun { here: Place, buttons: u8 },
    /// The third finger and those after it. Gestures do not count further.
    More,
}

fn middle(a: Place, b: Place) -> Place {
    ((a.0 + b.0) / 2, (a.1 + b.1) / 2)
}

/// None if it cannot be a packet
fn decode(pad: &Pad, p: &[u8; 6]) -> Option<Packet> {
    match pad.format {
        Format::V7 => decode_v7(pad, p),
        _ => decode_v8(pad, p),
    }
}

fn decode_v7(pad: &Pad, p: &[u8; 6]) -> Option<Packet> {
    if p[0] & 0x48 != 0x48 || p[2] & 0x40 == 0 || p[3] & 0x48 != 0x48 || p[5] & 0x40 != 0 {
        return None;
    }
    let n = |byte: u8, mask: u8| i32::from(byte & mask);
    if p[0] == 0x48 && p[4] & 0x47 == 6 {
        let right = p[2] & 0xbf | (p[3] & 0x10) << 2;
        let down = p[3] & 7 | p[4] & 0xb8 | (p[3] & 0x20) << 1;
        let (right, down) = (i32::from(right as i8), -i32::from(down as i8));
        return Some(if pad.stick { Packet::Stick { right, down, buttons: p[1] & 7 } } else { Packet::Nothing });
    }
    let several = if p[4] & 0x40 != 0 {
        false
    } else if p[4] & 1 != 0 {
        true
    } else if p[1] == 0 && p[4] == 0 && p[0] & 0x10 == 0 {
        return Some(Packet::Fingers { count: 0, here: (0, 0), buttons: 0 });
    } else {
        // Fingers have changed their places. Its positions are not exact.
        return Some(Packet::Nothing);
    };
    let first = (
        n(p[2], 0x80) << 4 | n(p[2], 0x3f) << 5 | n(p[3], 0x30) >> 1 | n(p[3], 7),
        0x7ff - (n(p[1], 0xff) << 3 | n(p[0], 7)),
    );
    let second = (
        n(p[3], 0x80) << 4 | n(p[4], 0x80) << 3 | n(p[4], 0x3f) << 4,
        0x7ff - (n(p[5], 0x80) << 3 | n(p[5], 0x3f) << 4 | 15),
    );
    let there = |at: Place| at != (0, 0);
    // The highest value of both is no second finger.
    let two = there(second) && second != (0xff0, 0);
    let mut buttons = p[0] >> 7;
    if !pad.clickpad {
        buttons |= (p[0] & 0x20) >> 4 | (p[0] & 0x10) >> 2;
    }
    // A clickpad also tells of fingers that rest at its lower edge. They hold
    // the button and neither move the pointer nor scroll.
    let (count, here) = match (there(first), two) {
        _ if several => (3, first),
        (true, true) => (2, middle(first, second)),
        (true, false) => (1, first),
        (false, true) => (1, second),
        (false, false) => (0, (0, 0)),
    };
    Some(Packet::Fingers { count, here, buttons })
}

fn decode_v8(pad: &Pad, p: &[u8; 6]) -> Option<Packet> {
    if p[0] & 0x18 != 0x18 || p[3] & 8 == 0 || p[5] & 0x10 != 0 {
        return None;
    }
    let n = |byte: u8, mask: u8| i32::from(byte & mask);
    let keys = p[0] >> 5;
    let buttons = if pad.clickpad { keys & 1 } else { keys };
    let place = |i: usize| {
        let [a, b, c] = [p[i], p[i + 1], p[i + 2]];
        let mut x = n(a, 7) << 5 | n(b, 0xf8) << 5;
        let mut y = n(b, 2) << 3 | n(c, 15) << 5 | n(c, 0xe0) << 4;
        if pad.clickpad {
            x |= n(a, 0x80) >> 3;
            y |= n(a, 0x40) >> 3;
        }
        (if pad.format == Format::V8Plus { x / 2 } else { x }, y)
    };
    Some(match p[3] & 0x30 {
        0 if p[..3] == [0x18, 0x10, 0] && p[3] & 0x88 == 8 && p[4..] == [0x10, 0] => {
            Packet::Fingers { count: 0, here: (0, 0), buttons: 0 }
        }
        0 => {
            let x = n(p[0], 7) | n(p[1], 15) << 3 | n(p[1], 0xe0) << 2 | n(p[2], 0xe0) << 5;
            let y = n(p[2], 15) | n(p[3], 0xc0) >> 2 | n(p[4], 15) << 6 | n(p[4], 0x60) << 5;
            // Without pressure only a button is held.
            let touched = p[5] & 0xef != 0 || p[4] & 0x80 != 0;
            Packet::Fingers { count: touched.into(), here: if touched { (x, y) } else { (0, 0) }, buttons }
        }
        0x10 => {
            let here = middle(place(0), place(3));
            match p[2] & 0x10 {
                0 => Packet::Fingers { count: 2, here, buttons },
                _ => Packet::Begun { here: place(0), buttons },
            }
        }
        0x20 if pad.stick => Packet::Stick {
            right: i32::from((p[0] << 7 | p[1] & 0x7f) as i8),
            down: -i32::from((p[3] << 7 | p[2] & 0x7f) as i8),
            buttons: keys,
        },
        0x20 => Packet::Nothing,
        _ => Packet::More,
    })
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Decoder {
    pad: Pad,
    hand: Hand,
    packet: [u8; 6],
    have: usize,
    last: u32,
    wrong: u8,
    begun: Option<(Place, u8)>,
    stick: u8,
}
impl Decoder {
    /// After that many bytes without a packet it is no longer in this mode.
    const LOST: u8 = 60;
    /// Longer than any pause within a packet
    const PAUSE_MS: u32 = 100;

    pub fn new(pad: Pad) -> Self {
        let hand = Hand::new(pad.size, pad.clickpad);
        Self { pad, hand, packet: [0; 6], have: 0, last: 0, wrong: 0, begun: None, stick: 0 }
    }
    pub fn lost(&self) -> bool {
        self.wrong >= Self::LOST
    }
    pub fn drop_partial(&mut self) {
        self.have = 0;
        self.begun = None;
    }

    /// True after a whole packet
    pub fn push(&mut self, byte: u8, now: u32, screen: (u32, u32), mut event: impl FnMut(Event)) -> bool {
        if self.have != 0 && now.wrapping_sub(self.last) > Self::PAUSE_MS {
            self.drop_partial();
        }
        self.last = now;
        self.packet[self.have] = byte;
        self.have += 1;
        if self.have < 6 {
            return false;
        }
        let Some(packet) = decode(&self.pad, &self.packet) else {
            // It may begin one byte later.
            self.packet.copy_within(1.., 0);
            self.have = 5;
            self.wrong = self.wrong.saturating_add(1);
            return false;
        };
        self.have = 0;
        self.wrong = 0;
        let begun = self.begun.take();
        let (count, here, buttons) = match (packet, begun) {
            (Packet::Fingers { count, here, buttons }, _) => (count, here, buttons),
            (Packet::More, Some((here, buttons))) => (3, here, buttons),
            (Packet::Begun { here, buttons }, _) => {
                self.begun = Some((here, buttons));
                return true;
            }
            (Packet::Stick { right, down, buttons }, _) => {
                self.stick = buttons;
                event((right, down, 0, self.hand.surface() | buttons));
                return true;
            }
            // The beginning got lost.
            (Packet::Nothing | Packet::More, _) => return true,
        };
        let here = (here.0.clamp(0, self.pad.size.0), here.1.clamp(0, self.pad.size.1));
        self.hand.frame(count, here, buttons, self.stick, now, screen, event);
        true
    }
}
