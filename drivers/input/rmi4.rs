// SPDX-License-Identifier: MIT
//! Synaptics touchpads on the SMBus. They speak RMI4: registers of 16 bits,
//! grouped into functions that a table names. The same touchpads are on the PS/2
//! port, where they stay a simple mouse until somebody asks for more.
//!
//! The public Linux driver rmi4 served as a description of the protocol. The
//! function that writes firmware (F34) is never touched.
use super::touch::{Event, Hand};

pub(crate) const ADDRESS: u8 = 0x2c;
const LONGEST: usize = 32;
/// Register of the SMBus side with the version of the protocol
const VERSION: u8 = 0xfd;
/// The most functions that are looked at
const FUNCTIONS: usize = 24;
/// Bytes with one bit for each source of interrupts
const SOURCES: usize = 4;
const FINGERS: usize = 5;

/// The transfers of the SMBus, to the touchpad
pub(crate) trait Bus {
    fn read_byte(&mut self, command: u8) -> Option<u8>;
    fn read_block(&mut self, command: u8, bytes: &mut [u8]) -> Option<usize>;
    fn write_block(&mut self, command: u8, bytes: &[u8]) -> Option<()>;
    fn wait(&mut self, ms: u32);
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Window {
    register: u16,
    /// Bytes to read, 0 for one that is written
    count: u8,
}

/// Registers behind the SMBus. It has eight windows that show some of them.
/// After a failure nobody knows what they show, and it has to begin again.
pub(crate) struct Link<B> {
    pub bus: B,
    windows: [Option<Window>; 8],
    next: usize,
}
impl<B: Bus> Link<B> {
    pub fn new(bus: B) -> Self {
        Self { bus, windows: [None; 8], next: 0 }
    }
    fn window(&mut self, register: u16, count: u8) -> Option<u8> {
        let wanted = Some(Window { register, count });
        if let Some(i) = self.windows.iter().position(|w| *w == wanted) {
            return Some(i as u8);
        }
        let i = self.next;
        self.next = (i + 1) % self.windows.len();
        let [low, high] = register.to_le_bytes();
        self.bus.write_block(0x80 + i as u8, &[low, high, count, u8::from(count == 0)])?;
        self.windows[i] = wanted;
        Some(i as u8)
    }
    fn read(&mut self, register: u16, bytes: &mut [u8]) -> Option<()> {
        for (i, part) in bytes.chunks_mut(LONGEST).enumerate() {
            let window = self.window(register.checked_add((i * LONGEST) as u16)?, part.len() as u8)?;
            if self.bus.read_block(window, part)? != part.len() {
                return None;
            }
        }
        Some(())
    }
    fn get<const N: usize>(&mut self, register: u16) -> Option<[u8; N]> {
        let mut bytes = [0; N];
        self.read(register, &mut bytes)?;
        Some(bytes)
    }
    fn write(&mut self, register: u16, bytes: &[u8]) -> Option<()> {
        for (i, part) in bytes.chunks(LONGEST).enumerate() {
            let window = self.window(register.checked_add((i * LONGEST) as u16)?, 0)?;
            self.bus.write_block(window, part)?;
        }
        Some(())
    }
}

/// One line of the table of functions
#[derive(Clone, Copy, Debug, Default)]
struct Function {
    number: u8,
    query: u16,
    control: u16,
    data: u16,
    /// Its first source of interrupts, and how many it has
    source: usize,
    sources: usize,
}
impl Function {
    fn mask(&self, count: usize) -> u32 {
        ((1u32 << count.min(self.sources)) - 1) << self.source
    }
}

/// Goes through the table. The function 0x01 has to be on the first page.
fn functions(link: &mut Link<impl Bus>) -> Option<([Function; FUNCTIONS], usize)> {
    let mut all = [Function::default(); FUNCTIONS];
    let (mut have, mut source, mut empty) = (0, 0, 0);
    for page in 0..=255u16 {
        let before = have;
        for at in (0x05..=0xe9u16).rev().step_by(6) {
            let [query, _, control, data, kind, number] = link.get(page << 8 | at)?;
            if matches!(number, 0 | 0xff) {
                break;
            }
            let of = |low: u8| page << 8 | u16::from(low);
            let sources = usize::from(kind & 7);
            // More would be a table that makes no sense.
            *all.get_mut(have)? = Function { number, query: of(query), control: of(control), data: of(data), source, sources };
            have += 1;
            source += sources;
            if source > SOURCES * 8 - 1 {
                return None;
            }
        }
        empty = if have == before { empty + 1 } else { 0 };
        if empty == 2 {
            break;
        }
    }
    all[..have].iter().any(|f| f.number == 1 && f.query < 0x100).then_some((all, source))
}

/// The registers that function 0x12 says it has, with their sizes
struct Listed {
    /// Number, bytes, parts
    items: [(u16, usize, u32); 40],
    have: usize,
}
impl Listed {
    /// `query` is the first of three registers that describe one kind.
    fn read(link: &mut Link<impl Bus>, query: u16) -> Option<Self> {
        let [size] = link.get(query)?;
        let mut head = [0; 35];
        let head = head.get_mut(..usize::from(size))?;
        link.read(query + 1, head)?;
        let (length, present) = match *head {
            [0, low, high, ref rest @ ..] => (usize::from(u16::from_le_bytes([low, high])), rest),
            [length, ref rest @ ..] if length != 0 => (usize::from(length), rest),
            _ => return None,
        };
        let mut body = [0; 256];
        let body = body.get_mut(..length)?;
        link.read(query + 2, body)?;

        let mut list = Self { items: [(0, 0, 0); 40], have: 0 };
        let mut bytes = body.iter().copied();
        for number in 0..present.len() * 8 {
            if present[number / 8] >> (number % 8) & 1 == 0 {
                continue;
            }
            let mut number_of = |count: usize| {
                let mut value = 0;
                for i in 0..count {
                    value |= usize::from(bytes.next()?) << (8 * i);
                }
                Some(value)
            };
            let mut size = number_of(1)?;
            if size == 0 {
                size = number_of(2)?;
            }
            if size == 0 {
                size = number_of(4)?;
            }
            let (mut parts, mut at) = (0u32, 0);
            loop {
                let byte = bytes.next()?;
                if at < 28 {
                    parts |= u32::from(byte & 0x7f) << at;
                }
                at += 7;
                if byte & 0x80 == 0 {
                    break;
                }
            }
            *list.items.get_mut(list.have)? = (number as u16, size, parts);
            list.have += 1;
        }
        Some(list)
    }
    /// Its place among those that are there, its size and its parts
    fn find(&self, number: u16) -> Option<(u16, usize, u32)> {
        let i = self.items[..self.have].iter().position(|item| item.0 == number)?;
        Some((i as u16, self.items[i].1, self.items[i].2))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Function 0x11: two bits for each finger, then five bytes
    Old { places: usize },
    /// Function 0x12: eight bytes for each finger, after `skip` others
    New { places: usize, skip: usize },
}

#[derive(Clone, Copy, Debug)]
struct Surface {
    kind: Kind,
    data: u16,
    mask: u32,
    /// The highest position to the right and upwards
    size: (i32, i32),
}
impl Surface {
    fn old(link: &mut Link<impl Bus>, f: &Function) -> Option<Self> {
        let [able] = link.get(f.query)?;
        if able & 0x10 == 0 {
            return None;
        }
        let places = match able & 7 {
            5 => 10,
            n => usize::from(n) + 1,
        };
        let [a, b, c, d] = link.get(f.control + 6)?;
        let size = (i32::from(a) | i32::from(b & 15) << 8, i32::from(c) | i32::from(d & 15) << 8);
        Some(Self { kind: Kind::Old { places }, data: f.data, mask: f.mask(1), size })
    }
    fn new(link: &mut Link<impl Bus>, f: &Function) -> Option<Self> {
        let [able] = link.get(f.query)?;
        if able & 1 == 0 {
            return None;
        }
        let (control, data) = (Listed::read(link, f.query + 4)?, Listed::read(link, f.query + 7)?);
        let (place, bytes, parts) = control.find(8)?;
        if bytes < 4 || parts & 1 == 0 {
            return None;
        }
        // The register is read whole, as every other one.
        let mut tuning = [0; 15];
        let tuning = tuning.get_mut(..bytes)?;
        link.read(f.control + place, tuning)?;
        let size = (i32::from(u16::from_le_bytes([tuning[0], tuning[1]])), i32::from(u16::from_le_bytes([tuning[2], tuning[3]])));
        let (_, bytes, parts) = data.find(1)?;
        let places = (parts.count_ones() as usize).min(bytes / 8);
        let skip = data.find(0).map_or(0, |zero| zero.1);
        (places > 0 && skip <= 8).then_some(Self { kind: Kind::New { places, skip }, data: f.data, mask: f.mask(1), size })
    }
    /// Bytes of a report, as far as they are of use
    fn length(&self) -> usize {
        match self.kind {
            Kind::Old { places } => places.div_ceil(4) + 5 * places.min(FINGERS),
            Kind::New { places, skip } => skip + 8 * places.min(FINGERS),
        }
    }
    fn finger(&self, report: &[u8], i: usize) -> Option<(i32, i32)> {
        let n = |byte: u8| i32::from(byte);
        let at = match self.kind {
            Kind::Old { places } => {
                if i >= places || report[i / 4] >> (2 * (i % 4)) & 3 != 1 {
                    return None;
                }
                let p = &report[places.div_ceil(4) + 5 * i..];
                (n(p[0]) << 4 | n(p[2] & 15), n(p[1]) << 4 | n(p[2] >> 4))
            }
            Kind::New { places, skip } => {
                if i >= places {
                    return None;
                }
                let p = &report[skip + 8 * i..];
                // Anything but a finger is a palm, a pen or nothing.
                if p[0] != 1 {
                    return None;
                }
                (n(p[1]) | n(p[2]) << 8, n(p[3]) | n(p[4]) << 8)
            }
        };
        Some((at.0.min(self.size.0), at.1.min(self.size.1)))
    }
}

/// Lines that are low while a button is down
#[derive(Clone, Copy, Debug)]
struct Buttons {
    data: u16,
    mask: u32,
    /// For each line the button of the touchpad, and that of the stick
    lines: [(u8, u8); 8],
}
impl Buttons {
    /// `real` has a bit for each line that is a button.
    fn new(f: &Function, real: u8, told: Told) -> Self {
        let mut lines = [(0, 0); 8];
        let (mut own, mut stick) = (1, 1);
        for i in (0..6).filter(|i| real >> i & 1 != 0) {
            if told.stick_buttons && i >= 3 {
                lines[i].1 = stick;
                stick <<= 1;
            } else if own == 1 || !told.clickpad && own <= 4 {
                lines[i].0 = own;
                own <<= 1;
            }
        }
        Self { data: f.data, mask: f.mask(f.sources), lines }
    }
    fn old(link: &mut Link<impl Bus>, f: &Function, told: Told) -> Option<Self> {
        let [able, count] = link.get(f.query)?;
        let (count, lines, lamps) = (u16::from(count & 31), able & 8 != 0, able & 4 != 0);
        if !lines || count == 0 {
            return None;
        }
        let bytes = count.div_ceil(8);
        let first = f.control + if lamps { bytes } else { 0 } + 1;
        let ([out], [real]) = (link.get(first)?, link.get(first + bytes)?);
        Some(Self::new(f, real & !out & all(count), told))
    }
    fn new_kind(link: &mut Link<impl Bus>, f: &Function, told: Told) -> Option<Self> {
        let [count] = link.get(f.query)?;
        let count = u16::from(count & 0x7f);
        if count == 0 {
            return None;
        }
        let ([real], [out]) = (link.get(f.query + 1)?, link.get(f.control + 1)?);
        Some(Self::new(f, real & !out & all(count), told))
    }
    fn down(&self, lines: u8) -> (u8, u8) {
        let mut down = (0, 0);
        for (_, line) in self.lines.iter().enumerate().filter(|(i, _)| lines >> i & 1 == 0) {
            down = (down.0 | line.0, down.1 | line.1);
        }
        down
    }
}
fn all(count: u16) -> u8 {
    if count >= 8 { 0xff } else { (1 << count) - 1 }
}

/// The pointing stick, a PS/2 mouse behind the touchpad
#[derive(Clone, Copy, Debug)]
struct Stick {
    data: u16,
    mask: u32,
    places: usize,
}
impl Stick {
    fn new(link: &mut Link<impl Bus>, f: &Function) -> Option<Self> {
        let [about] = link.get(f.query)?;
        let places = if (about & 7) * (about >> 4 & 7) == 0 {
            7
        } else {
            usize::from(link.get::<1>(f.query + 1)?[0] & 15)
        };
        (places > 0).then_some(Self { data: f.data, mask: f.mask(f.sources), places })
    }
}

/// What the PS/2 side has told about the touchpad
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Told {
    /// The whole surface is the button.
    pub clickpad: bool,
    /// The buttons of the pointing stick are wired to the touchpad.
    pub stick_buttons: bool,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Pad {
    told: Told,
    /// Function 0x01: control and data
    device: (u16, u16),
    device_mask: u32,
    /// Bytes with interrupts
    bytes: usize,
    surface: Surface,
    buttons: Option<Buttons>,
    stick: Option<Stick>,
}
impl Pad {
    pub fn size(&self) -> (i32, i32) {
        self.surface.size
    }
    pub fn has_stick(&self) -> bool {
        self.stick.is_some()
    }
}

/// The touchpad has just been reset on the PS/2 port. Reading the version is
/// what turns it to the SMBus. After None the caller has to reset it there again.
pub(crate) fn begin(link: &mut Link<impl Bus>, told: Told) -> Option<Pad> {
    link.windows = [None; 8];
    link.bus.wait(30);
    // It counts from 0.
    if !matches!(link.bus.read_byte(VERSION)?, 1 | 2) {
        return None;
    }
    let (all, sources) = functions(link)?;
    let find = |number: u8| all.iter().find(|f| f.number == number).copied();
    let main = find(1)?;
    // Without its firmware it waits for somebody who writes it.
    if link.get::<1>(main.data)?[0] & 0x40 != 0 {
        return None;
    }
    let surface = match (find(0x12), find(0x11)) {
        (Some(f), _) => Surface::new(link, &f)?,
        (_, Some(f)) => Surface::old(link, &f)?,
        _ => return None,
    };
    if surface.size.0 < 100 || surface.size.1 < 100 || surface.mask == 0 {
        return None;
    }
    let buttons = match (find(0x3a), find(0x30)) {
        (Some(f), _) => Buttons::new_kind(link, &f, told),
        (_, Some(f)) => Buttons::old(link, &f, told),
        _ => None,
    };
    let stick = find(3).and_then(|f| Stick::new(link, &f));

    let pad = Pad {
        told,
        device: (main.control, main.data),
        device_mask: main.mask(main.sources),
        bytes: sources.div_ceil(8).max(1),
        surface,
        buttons,
        stick,
    };
    // Awake, and with the mark that somebody has set it up
    let [old] = link.get(main.control)?;
    link.write(main.control, &[old & !3 | 0x80])?;
    let wanted = pad.device_mask
        | surface.mask
        | buttons.map_or(0, |b| b.mask)
        | stick.map_or(0, |s| s.mask);
    link.write(main.control + 1, &wanted.to_le_bytes()[..pad.bytes])?;
    // Reading takes back what is reported already.
    let mut old = [0; SOURCES];
    link.read(main.data + 1, &mut old[..pad.bytes])?;
    if let Some(stick) = stick {
        // "Report movements". Its answer comes with the first report.
        link.write(stick.data, &[0xf4])?;
    }
    Some(pad)
}

/// For the time without power. The next start wakes it up.
pub(crate) fn sleep(link: &mut Link<impl Bus>, pad: &Pad) -> Option<()> {
    let [old] = link.get(pad.device.0)?;
    link.write(pad.device.0, &[old & !3 | 1])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Report {
    Nothing,
    Events,
    /// It has been reset and has to be started again.
    Lost,
}

pub(crate) struct Decoder {
    pad: Pad,
    hand: Hand,
    fingers: [Option<(i32, i32)>; FINGERS],
    pressed: u8,
    /// Buttons of the stick, by their own lines and in its packets
    keys: u8,
    mouse: u8,
    packet: [u8; 3],
    have: usize,
}
impl Decoder {
    pub fn new(pad: Pad) -> Self {
        let hand = Hand::new(pad.surface.size, pad.told.clickpad);
        Self { pad, hand, fingers: [None; FINGERS], pressed: 0, keys: 0, mouse: 0, packet: [0; 3], have: 0 }
    }
    /// Reports are missing: what comes next is no continuation.
    pub fn forget(&mut self) {
        *self = Self::new(self.pad);
    }

    /// Asks what is new. None if the touchpad does not answer.
    pub fn poll(
        &mut self,
        link: &mut Link<impl Bus>,
        now: u32,
        screen: (u32, u32),
        mut event: impl FnMut(Event),
    ) -> Option<Report> {
        let pad = self.pad;
        let mut status = [0; 1 + SOURCES];
        link.read(pad.device.1, &mut status[..1 + pad.bytes])?;
        if status[0] & 0x80 != 0 {
            return Some(Report::Lost);
        }
        let from = u32::from_le_bytes([status[1], status[2], status[3], status[4]]);
        let mut result = Report::Nothing;

        if let Some(stick) = pad.stick.filter(|s| s.mask & from != 0) {
            let mut queue = [0; 30];
            let queue = &mut queue[..2 * stick.places];
            link.read(stick.data + 2, queue)?;
            for entry in queue.chunks_exact(2).filter(|entry| entry[0] & 1 != 0) {
                if entry[0] & 0xc0 != 0 {
                    self.have = 0;
                } else if let Some(move_) = self.stick(entry[1]) {
                    event((move_.0, move_.1, 0, self.hand.surface() | self.keys | self.mouse));
                    result = Report::Events;
                }
            }
        }
        let buttons = pad.buttons.filter(|b| b.mask & from != 0);
        if let Some(buttons) = buttons {
            let [lines] = link.get(buttons.data)?;
            (self.pressed, self.keys) = buttons.down(lines);
        }
        let touched = pad.surface.mask & from != 0;
        if touched {
            let mut report = [0; 8 + 8 * FINGERS];
            let report = &mut report[..pad.surface.length()];
            link.read(pad.surface.data, report)?;
            for (i, finger) in self.fingers.iter_mut().enumerate() {
                *finger = pad.surface.finger(report, i);
            }
        }
        if touched || buttons.is_some() {
            let there = self.fingers.iter().flatten().count();
            // Two fingers count together, so that either may move.
            let many = if there == 2 { 2 } else { 1 };
            let (mut x, mut y) = (0, 0);
            for at in self.fingers.iter().flatten().take(many) {
                (x, y) = (x + at.0 / many as i32, y + at.1 / many as i32);
            }
            let here = (x, pad.surface.size.1 - y);
            self.hand.frame(there as u8, here, self.pressed, self.keys | self.mouse, now, screen, event);
            result = Report::Events;
        }
        Some(result)
    }

    /// Bytes of the stick. Right and down after a whole packet.
    fn stick(&mut self, byte: u8) -> Option<(i32, i32)> {
        // Acknowledgements and overflows do not begin a packet.
        if self.have == 0 && byte & 0xc8 != 8 {
            return None;
        }
        self.packet[self.have] = byte;
        self.have += 1;
        if self.have < 3 {
            return None;
        }
        self.have = 0;
        let [first, x, y] = self.packet;
        self.mouse = first & 7;
        let sign = |bit: u8, byte: u8| i32::from(byte) - if first & bit != 0 { 256 } else { 0 };
        Some((sign(0x10, x), -sign(0x20, y)))
    }
}
