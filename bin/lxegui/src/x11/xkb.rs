// SPDX-License-Identifier: MIT
//! XKEYBOARD for the fixed keymap that the core requests describe as well.
//! GTK and Qt rely on it: GDK reads its modifier map only through XKB, and Qt
//! takes modifiers from StateNotify. Requests that change the map are ignored,
//! the desktop owns the keyboard layout.
use super::{error, id, keysyms, put16, put32, reply, word, State};
use alloc::vec::Vec;

pub(crate) const OPCODE: u8 = 160;
pub(crate) const EVENT: u8 = 110;
pub(crate) const ERROR: u8 = 190;
/// The master keyboard of the input extension.
const DEVICE: u8 = 3;
const FIRST: usize = 8;
const LAST: usize = 255;
/// Virtual modifiers and the real ones that they stand for.
const VIRTUAL: [(&[u8], u8); 1] = [(b"Alt", 8)];
/// Name, modifiers and number of levels of the types that every map has.
const TYPES: [(&[u8], u8, usize); 5] = [
    (b"ONE_LEVEL", 0, 1), (b"TWO_LEVEL", 1, 2), (b"ALPHABETIC", 3, 2), (b"KEYPAD", 1, 2),
    (b"FOUR_LEVEL", 0x81, 4),
];
const MODIFIERS: [(u8, u8); 8] = [(37, 4), (50, 1), (62, 1), (64, 8), (66, 2), (92, 0x80), (105, 4), (108, 8)];

#[derive(Default)]
pub(crate) struct Client {
    /// Parts of the state whose changes the client wants to know.
    wanted: u16,
    /// Modifiers in the last notification, None if it has to be repeated.
    known: Option<u8>,
    flags: u32,
}

/// Type of a key and its symbols, one for each level.
fn key(code: usize) -> (u8, Vec<u32>) {
    match keysyms(code) {
        [0, ..] => (0, Vec::new()),
        [sym, 0, ..] => (0, [sym].to_vec()),
        all => (4, all.to_vec()),
    }
}

fn key_name(code: usize) -> [u8; 4] {
    let row = |letter: u8, n: usize| [b'A', letter, b'0' + (n / 10) as u8, b'0' + (n % 10) as u8];
    match code {
        9 => *b"ESC\0",
        10..=21 => row(b'E', code - 9),
        22 => *b"BKSP",
        23 => *b"TAB\0",
        24..=35 => row(b'D', code - 23),
        36 => *b"RTRN",
        37 => *b"LCTL",
        38..=48 => row(b'C', code - 37),
        49 => *b"TLDE",
        50 => *b"LFSH",
        51 => *b"BKSL",
        52..=61 => row(b'B', code - 51),
        62 => *b"RTSH",
        64 => *b"LALT",
        65 => *b"SPCE",
        66 => *b"CAPS",
        67..=76 => [b'F', b'K', b'0' + ((code - 66) / 10) as u8, b'0' + ((code - 66) % 10) as u8],
        92 => *b"LVL3",
        95 => *b"FK11",
        96 => *b"FK12",
        105 => *b"RCTL",
        108 => *b"RALT",
        110 => *b"HOME",
        111 => *b"UP\0\0",
        112 => *b"PGUP",
        113 => *b"LEFT",
        114 => *b"RGHT",
        115 => *b"END\0",
        116 => *b"DOWN",
        117 => *b"PGDN",
        119 => *b"DELE",
        _ => [b'I', b'0' + (code / 100) as u8, b'0' + (code / 10 % 10) as u8, b'0' + (code % 10) as u8],
    }
}

fn pad(out: &mut Vec<u8>) {
    out.resize(out.len().next_multiple_of(4), 0);
}

fn finish(mut out: Vec<u8>) -> Vec<u8> {
    pad(&mut out);
    let words = (out.len() - 32) / 4;
    put32(&mut out, 4, words as u32);
    out
}

fn get_map(seq: u16, b: &[u8]) -> Option<Vec<u8>> {
    let (full, partial) = (word(b, 6), word(b, 8));
    // Everything of a full component, else the range in the request.
    let range = |bit: u16, at: usize, first: usize, end: usize| {
        if full & bit != 0 { return Some((first, end - first)); }
        if partial & bit == 0 { return Some((0, 0)); }
        let (start, n) = (b[at] as usize, b[at + 1] as usize);
        (n == 0 || (start >= first && start + n <= end)).then_some((start, n))
    };
    let types = range(1, 10, 0, TYPES.len())?;
    let codes = |bit, at| range(bit, at, FIRST, LAST + 1);
    let (syms, modmap) = (codes(2, 12)?, codes(4, 22)?);
    let (explicit, actions) = (codes(8, 20)?, codes(16, 14)?);
    let (behaviors, vmodmap) = (codes(32, 16)?, codes(128, 24)?);
    let vmods = if full & 64 != 0 { u16::MAX } else if partial & 64 != 0 { word(b, 18) } else { 0 }
        & ((1 << VIRTUAL.len()) - 1);
    let mut out = reply(seq, 8);
    out[1] = DEVICE;
    out[10] = FIRST as u8;
    out[11] = LAST as u8;
    put16(&mut out, 12, (full | partial) & 0xff);
    out[14] = types.0 as u8;
    out[15] = types.1 as u8;
    out[16] = TYPES.len() as u8;
    out[17] = syms.0 as u8;
    out[20] = syms.1 as u8;
    out[21] = actions.0 as u8;
    out[24] = actions.1 as u8;
    out[25] = behaviors.0 as u8;
    out[26] = behaviors.1 as u8;
    out[28] = explicit.0 as u8;
    out[29] = explicit.1 as u8;
    out[31] = modmap.0 as u8;
    out[32] = modmap.1 as u8;
    out[34] = vmodmap.0 as u8;
    out[35] = vmodmap.1 as u8;
    put16(&mut out, 38, vmods);
    for (_, mask, levels) in &TYPES[types.0..types.0 + types.1] {
        let entries: &[(u8, u8)] = match mask {
            0 => &[],
            3 => &[(1, 1), (2, 1)],
            0x81 => &[(1, 1), (0x80, 2), (0x81, 3)],
            _ => &[(1, 1)],
        };
        out.extend_from_slice(&[*mask, *mask, 0, 0, *levels as u8, entries.len() as u8, 0, 0]);
        for &(mods, level) in entries {
            out.extend_from_slice(&[1, mods, level, mods, 0, 0, 0, 0]);
        }
    }
    let mut total = 0;
    for code in syms.0..syms.0 + syms.1 {
        let (kind, list) = key(code);
        let n = list.len() as u8;
        out.extend_from_slice(&[kind, 0, 0, 0, (n != 0) as u8, n, n, 0]);
        list.iter().for_each(|sym| out.extend_from_slice(&sym.to_le_bytes()));
        total += n as u16;
    }
    put16(&mut out, 18, total);
    out.resize(out.len() + actions.1, 0); // No key has an action.
    pad(&mut out);
    out.extend(VIRTUAL.iter().enumerate().filter(|(i, _)| vmods & (1 << i) != 0).map(|(_, v)| v.1));
    pad(&mut out);
    let held = |(first, n): (usize, usize)| {
        MODIFIERS.iter().filter(move |(code, _)| (first..first + n).contains(&(*code as usize)))
    };
    out[33] = held(modmap).count() as u8;
    held(modmap).for_each(|&(code, mods)| out.extend_from_slice(&[code, mods]));
    pad(&mut out);
    for &(code, _) in held(vmodmap).filter(|(_, mods)| *mods == 8) {
        out.extend_from_slice(&[code, 0, 1, 0]);
        out[36] += 1;
    }
    Some(finish(out))
}

impl State {
    fn xkb_names(&mut self, seq: u16, b: &[u8]) -> Vec<u8> {
        const SUPPORTED: u32 = 1 | 4 | 16 | 32 | 64 | 128 | 512 | 2048 | 4096;
        let which = id(b, 8) & SUPPORTED;
        let mut out = reply(seq, 0);
        out[1] = DEVICE;
        put32(&mut out, 8, which);
        out[12] = FIRST as u8;
        out[13] = LAST as u8;
        let mut atoms = |out: &mut Vec<u8>, names: &[&[u8]]| {
            for name in names {
                out.extend_from_slice(&self.intern(name).to_le_bytes());
            }
        };
        for (bit, name) in [(1, b"evdev".as_slice()), (4, b"pc+us+inet(evdev)"), (16, b"complete"), (32, b"complete")] {
            if which & bit != 0 { atoms(&mut out, &[name]); }
        }
        if which & 64 != 0 {
            out[14] = TYPES.len() as u8;
            TYPES.iter().for_each(|t| atoms(&mut out, &[t.0]));
        }
        if which & 128 != 0 {
            out.extend(TYPES.iter().map(|t| t.2 as u8));
            pad(&mut out);
            let mut levels = 0;
            for (_, _, n) in TYPES {
                atoms(&mut out, &[b"Base".as_slice(), b"Shift", b"AltGr", b"Shift AltGr"][..n]);
                levels += n;
            }
            put16(&mut out, 26, levels as u16);
        }
        if which & 2048 != 0 {
            put16(&mut out, 16, (1 << VIRTUAL.len()) - 1);
            VIRTUAL.iter().for_each(|v| atoms(&mut out, &[v.0]));
        }
        if which & 4096 != 0 {
            out[15] = 1;
            atoms(&mut out, &[b"English (US)"]);
        }
        if which & 512 != 0 {
            out[18] = FIRST as u8;
            out[19] = (LAST + 1 - FIRST) as u8;
            (FIRST..=LAST).for_each(|code| out.extend_from_slice(&key_name(code)));
        }
        finish(out)
    }

    fn xkb_select(&mut self, b: &[u8]) -> Option<()> {
        // Bytes of the two values for each kind of event, except MapNotify.
        const SIZES: [usize; 12] = [4, 0, 4, 8, 8, 8, 4, 2, 2, 2, 4, 4];
        let (which, clear, all) = (word(b, 6), word(b, 8), word(b, 10));
        let mut at = 16;
        for (kind, size) in SIZES.into_iter().enumerate() {
            let bit = 1 << kind;
            if which & bit == 0 || kind == 1 { continue; }
            if clear & bit != 0 {
                if kind == 2 { self.xkb.wanted = 0; }
            } else if all & bit != 0 {
                if kind == 2 { self.xkb.wanted = 0x3fff; }
            } else {
                let values = b.get(at..at + size)?;
                if kind == 2 {
                    let affect = word(values, 0);
                    self.xkb.wanted = (self.xkb.wanted & !affect) | (word(values, 2) & affect);
                }
                at += size;
            }
        }
        Some(())
    }

    pub(crate) fn xkb_request(&mut self, seq: u16, b: &[u8]) -> Option<Vec<u8>> {
        let fail = |code, value| {
            let mut e = error(seq, code, OPCODE, value).to_vec();
            put16(&mut e, 8, b[1] as u16);
            Some(e)
        };
        let least = match b[1] {
            0 | 4 | 6 | 10 | 12 | 24 => 8,
            1 | 5 => 16,
            8 | 21 => 28,
            13 | 17 | 19 => 12,
            15 => 16,
            3 | 7 | 9 | 11 | 14 | 16 | 18 | 20 | 22 | 23 | 25 | 101 => 4,
            _ => return fail(1, 0),
        };
        if b.len() < least { return fail(16, 0); }
        // UseCoreKbd or one of the keyboards.
        if b[1] != 0 && least >= 8 && !matches!(word(b, 4), 0x100 | 3 | 5) {
            return fail(ERROR, 0xff00_0000 | word(b, 4) as u32);
        }
        let mut out = reply(seq, 0);
        out[1] = DEVICE;
        match b[1] {
            0 => {
                out[1] = (word(b, 4) == 1) as u8;
                put16(&mut out, 8, 1);
            }
            1 => return if self.xkb_select(b).is_some() { None } else { fail(16, 0) },
            4 => {
                let mods = self.modifiers() as u8;
                self.xkb.known = None;
                out[8] = mods;
                out[9] = mods;
                for at in [18, 19, 20, 21, 22] { out[at] = mods; }
            }
            6 => {
                out = reply(seq, 60);
                out[1] = DEVICE;
                out[8] = 1; // Mouse keys use the first button.
                out[9] = 1; // One group.
                for (at, value) in [(20, 500), (22, 30), (24, 300), (26, 300), (28, 160), (30, 40), (32, 30), (34, 30), (40, 120)] {
                    put16(&mut out, at, value);
                }
                let controls = self.keyboard.borrow();
                put32(&mut out, 56, 1 << 9 | controls.global() as u32);
                out[60..92].copy_from_slice(controls.keys());
            }
            8 => return get_map(seq, b).or_else(|| fail(2, 0)),
            12 | 13 => {} // No lamps.
            10 if b.len() < 12 => return fail(16, 0),
            10 => {
                // One interpretation without an action. Xlib rejects an empty list.
                let (first, n) = if b[7] != 0 { (0, 1) } else { (word(b, 8), word(b, 10)) };
                if first as u32 + n as u32 > 1 { return fail(2, 0); }
                out = reply(seq, 16 * n as usize);
                out[1] = DEVICE;
                put16(&mut out, 10, first);
                put16(&mut out, 12, n);
                put16(&mut out, 14, 1);
                if n != 0 { out[37] = 1; } // Any modifiers.
            }
            15 => {
                out[8..12].copy_from_slice(&b[12..16]);
                out[15] = 0xff;
                out[28] = 1;
            }
            17 => return Some(self.xkb_names(seq, b)),
            19 => out[8..12].copy_from_slice(&b[8..12]), // No geometry.
            21 => {
                let change = id(b, 8) & 1;
                self.xkb.flags = (self.xkb.flags & !change) | (id(b, 12) & change);
                // Held keys never send releases, which is what clients ask for.
                put32(&mut out, 8, 1);
                put32(&mut out, 12, self.xkb.flags);
            }
            22 | 23 => {
                // No named parts to choose from.
                if b[1] == 23 {
                    out[8] = FIRST as u8;
                    out[9] = LAST as u8;
                }
            }
            24 => {
                out = reply(seq, 4);
                out[1] = DEVICE;
            }
            _ => return None,
        }
        Some(out)
    }

    /// The change of modifiers that a client must know before a key event.
    pub(crate) fn xkb_state(&mut self, seq: u16, time: u32, state: u16) -> Option<[u8; 32]> {
        let mods = state as u8;
        // Modifier state, base, compatibility, grab and lookup state.
        let changed = 0x1f03 & self.xkb.wanted;
        if Some(mods) == self.xkb.known || changed == 0 { return None; }
        self.xkb.known = Some(mods);
        let mut e = [0; 32];
        e[0] = EVENT;
        e[1] = 2;
        put16(&mut e, 2, seq);
        put32(&mut e, 4, time);
        e[8] = DEVICE;
        for at in [9, 10, 19, 20, 21, 22, 23] { e[at] = mods; }
        put16(&mut e, 26, 0x1f03);
        Some(e)
    }
}
