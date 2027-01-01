// SPDX-License-Identifier: MIT
//! XInput2 for the private LXE display. One master pair routes the native
//! keyboard, mouse and wheel, with a matching slave device for each source.
use super::drawable::Drawables;
use super::protocol::{error, id, map_state, put16, put32, reply, word};
use alloc::{
    collections::{BTreeMap, BTreeSet},
    vec::Vec,
};

pub(super) const OPCODE: u8 = 155;
pub(super) const ERR: u8 = 188;
pub(super) const GE: u8 = 156;
const ROOT: u32 = 1;
const POINTER: u16 = 2;
const KEYBOARD: u16 = 3;

#[derive(Default)]
pub(super) struct Input {
    presence: BTreeSet<u32>,
    masks: BTreeMap<u32, [u32; 6]>,
    grabs: [Option<(u32, bool, u32)>; 2],
    hover: u32,
}

const DEVICES: [(u16, &str); 4] = [
    (2, "anyOS master pointer"),
    (3, "anyOS master keyboard"),
    (4, "anyOS mouse"),
    (5, "anyOS keyboard"),
];

// XListInputDevices uses a different wire layout than XIQueryDevice.
// All device headers precede the variable-length classes. Names form
// one packed list after the final class, padded only at the end.
fn legacy_devices(seq: u16) -> Vec<u8> {
    let mut out = reply(seq, 0);
    out[1] = 2;
    out[8] = DEVICES.len() as u8;
    for ((dev, _), usage) in DEVICES.into_iter().zip([0, 1, 4, 3]) {
        let classes = if dev % 2 == 0 { 2 } else { 1 };
        let attached = if dev < 4 { 0 } else { dev as u8 - 2 };
        out.extend_from_slice(&[0, 0, 0, 0, dev as u8, classes, usage, attached]);
    }
    for (dev, _) in DEVICES {
        if dev % 2 == 0 {
            out.extend_from_slice(&[1, 4, 5, 0]); // Five buttons including wheel.
            out.extend_from_slice(&[2, 32, 2, 0, 0, 0, 0, 0]); // Two relative axes.
            for _ in 0..2 {
                out.extend_from_slice(&1u32.to_le_bytes());
                out.extend_from_slice(&(-1i32).to_le_bytes());
                out.extend_from_slice(&(-1i32).to_le_bytes());
            }
        } else {
            out.extend_from_slice(&[0, 8, 8, 255, 248, 0, 0, 0]);
        }
    }
    for (_, name) in DEVICES {
        out.push(name.len() as u8);
        out.extend_from_slice(name.as_bytes());
    }
    let words = (out.len() - 32).div_ceil(4);
    out.resize(32 + 4 * words, 0);
    put32(&mut out, 4, words as u32);
    out
}

fn devices(seq: u16, filter: u16, buttons: u16) -> Vec<u8> {
    let mut out = reply(seq, 0);
    out[1] = 48;
    let mut count = 0;
    for (dev, name) in DEVICES {
        if !(filter == 0 || filter == 1 && dev < 4 || filter == dev) {
            continue;
        }
        count += 1;
        let pointer = dev % 2 == 0;
        let pos = out.len();
        let data = pos + 12 + name.len().div_ceil(4) * 4;
        out.resize(data + if pointer { 32 + 2 * 44 } else { 8 + 248 * 4 }, 0);
        put16(&mut out, pos, dev);
        put16(&mut out, pos + 2, dev - 1);
        put16(&mut out, pos + 4, if dev < 4 { dev ^ 1 } else { dev - 2 });
        put16(&mut out, pos + 6, if pointer { 3 } else { 1 });
        put16(&mut out, pos + 8, name.len() as u16);
        out[pos + 10] = 1;
        out[pos + 12..pos + 12 + name.len()].copy_from_slice(name.as_bytes());
        let source = if pointer { 4 } else { 5 };
        put16(&mut out, data + 4, source);
        if pointer {
            // Five buttons, one word of button state, five unnamed labels.
            put16(&mut out, data, 1);
            put16(&mut out, data + 2, 8);
            put16(&mut out, data + 6, 5);
            put32(&mut out, data + 8, (buttons as u32 & 0x1f00) >> 7);
            for axis in 0..2 {
                let p = data + 32 + axis * 44;
                put16(&mut out, p, 2);
                put16(&mut out, p + 2, 11);
                put16(&mut out, p + 4, source);
                put16(&mut out, p + 6, axis as u16);
                put32(&mut out, p + 12, u32::MAX);
                put32(&mut out, p + 20, u32::MAX);
                put32(&mut out, p + 36, 1);
            }
        } else {
            put16(&mut out, data + 2, 250);
            put16(&mut out, data + 6, 248);
            for code in 8..=255 {
                put32(&mut out, data + 8 + (code - 8) * 4, code as u32);
            }
        }
    }
    let len = (out.len() - 32) / 4;
    put32(&mut out, 4, len as u32);
    put16(&mut out, 8, count);
    out
}

fn coordinates(out: &mut [u8], off: usize, root: (i32, i32), local: (i32, i32)) {
    for (i, p) in [root.0, root.1, local.0, local.1].iter().enumerate() {
        put32(out, off + 4 * i, ((*p).clamp(-32768, 32767) as u32) << 16);
    }
}

fn mods(out: &mut [u8], off: usize, state: u16) {
    put32(out, off, (state & 255) as u32);
    put32(out, off + 12, (state & 255) as u32);
}

/// Which protocol carries a click or movement to the program. A window that
/// reads both would see two clicks: a menu opens and closes at once.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Route {
    Core,
    /// Window and its selected events, kept until all buttons are up.
    Xi(u32, u32),
}

impl Route {
    /// A window that closes while the button is down no longer holds the pointer.
    pub fn alive(&self, tree: &Drawables) -> bool {
        !matches!(self, Route::Xi(win, _) if *win != ROOT && map_state(tree, *win) != 2)
    }
}

impl Input {
    pub fn retire(&mut self, valid: impl Fn(u32) -> bool) {
        self.presence.retain(|win| valid(*win));
        self.masks.retain(|win, _| valid(*win));
        for g in &mut self.grabs {
            if g.is_some_and(|s| !valid(s.0)) {
                *g = None;
            }
        }
        if !valid(self.hover) {
            self.hover = 0;
        }
    }

    /// A window that nobody can see any more holds no device. Qt hides the
    /// picture of what is dragged and counts on this.
    pub fn release_hidden(&mut self, tree: &Drawables) {
        for g in &mut self.grabs {
            *g = g.filter(|s| s.0 == ROOT || map_state(tree, s.0) == 2);
        }
    }

    pub fn request(
        &mut self,
        seq: u16,
        b: &[u8],
        tree: &Drawables,
        pointer: (i32, i32, u16),
        state: u16,
        focus: u32,
    ) -> Option<Vec<u8>> {
        let minor = b[1];
        let fail = |code, value| {
            let mut out = error(seq, code, OPCODE, value);
            put16(&mut out, 8, minor as u16);
            Some(out.to_vec())
        };
        let mut out = reply(seq, 0);
        out[1] = minor;
        let valid = |win| win == ROOT || tree.get(win).is_ok_and(|s| s.parent != 0);
        match minor {
            1 if b.len() >= 8 => {
                put16(&mut out, 8, 2);
                out[12] = 1;
            }
            2 if b.len() == 4 => return Some(legacy_devices(seq)),
            6 if b.len() >= 12 => {
                let win = id(b, 4);
                let count = word(b, 8) as usize;
                if b.len() != 12 + count * 4 {
                    return fail(16, 0);
                }
                if !valid(win) {
                    return fail(3, win);
                }
                // XI1 DevicePresence is display-wide (no device ID).
                // This display has a fixed virtual device list, so no
                // device additions/removals occur during its lifetime.
                for i in 0..count {
                    let class = id(b, 12 + i * 4);
                    if class != 0x10000 {
                        return fail(ERR + 4, class);
                    }
                }
                if count != 0 {
                    self.presence.insert(win);
                }
                return None;
            }
            7 if b.len() == 8 => {
                let win = id(b, 4);
                if !valid(win) {
                    return fail(3, win);
                }
                if self.presence.contains(&win) {
                    // Xorg returns class zero for DevicePresence in both
                    // lists. The 0x10000 selection marker is input-only.
                    put16(&mut out, 8, 1);
                    put16(&mut out, 10, 1);
                    put32(&mut out, 4, 2);
                    out.resize(40, 0);
                }
            }
            47 if b.len() == 8 => {
                if word(b, 4) < 2 {
                    return fail(2, word(b, 4) as u32);
                }
                put16(&mut out, 8, 2);
            }
            48 if b.len() == 8 => {
                let dev = word(b, 4);
                if dev > 5 {
                    return fail(ERR, dev as u32);
                }
                return Some(devices(seq, dev, pointer.2));
            }
            45 if b.len() == 8 => {
                out[8] = 1;
                put16(&mut out, 10, POINTER);
            }
            46 if b.len() >= 12 => {
                let win = id(b, 4);
                if !valid(win) {
                    return fail(3, win);
                }
                let mut off = 12;
                let mut masks = self.masks.get(&win).copied().unwrap_or_default();
                if word(b, 8) == 0 {
                    return fail(2, 0);
                }
                for _ in 0..word(b, 8) {
                    if off + 4 > b.len() {
                        return fail(16, 0);
                    }
                    let dev = word(b, off);
                    if dev > 5 {
                        return fail(ERR, dev as u32);
                    }
                    let len = word(b, off + 2) as usize * 4;
                    off += 4;
                    if off + len > b.len() {
                        return fail(16, 0);
                    }
                    let mask = if len == 0 { 0 } else { id(b, off) };
                    // Clients may subscribe to touch even on a desktop with
                    // only a mouse. Remember the selection without inventing
                    // a touch device or translating clicks into touches.
                    const TOUCH: u32 = (1 << 18) | (1 << 19) | (1 << 20);
                    if mask & !(0x3fffe | TOUCH) != 0
                        || !matches!(mask & TOUCH, 0 | TOUCH)
                        || (len > 4 && b[off + 4..off + len].iter().any(|&v| v != 0))
                    {
                        return fail(2, mask);
                    }
                    if (mask & 0x3e000 != 0 && win != ROOT) || (mask & (1 << 11) != 0 && dev != 0) {
                        return fail(2, mask);
                    }
                    masks[dev as usize] = mask;
                    off += len;
                }
                if off != b.len() {
                    return fail(16, 0);
                }
                if masks == [0; 6] {
                    self.masks.remove(&win);
                } else {
                    self.masks.insert(win, masks);
                }
                return None;
            }
            60 if b.len() == 8 => {
                let win = id(b, 4);
                if !valid(win) {
                    return fail(3, win);
                }
                if let Some(masks) = self.masks.get(&win) {
                    let mut n = 0;
                    for (dev, &mask) in masks.iter().enumerate() {
                        if mask == 0 {
                            continue;
                        }
                        let pos = out.len();
                        out.resize(pos + 8, 0);
                        put16(&mut out, pos, dev as u16);
                        put16(&mut out, pos + 2, 1);
                        put32(&mut out, pos + 4, mask);
                        n += 1;
                    }
                    put16(&mut out, 8, n);
                    put32(&mut out, 4, 2 * n as u32);
                }
            }
            40 if b.len() == 12 => {
                let dev = word(b, 8);
                if dev != POINTER && dev != 4 {
                    return fail(ERR, dev as u32);
                }
                let win = id(b, 4);
                let Ok((child, x, y)) = tree.translate(ROOT, win, pointer.0, pointer.1) else {
                    return fail(3, win);
                };
                out.resize(60, 0);
                put32(&mut out, 4, 7);
                put32(&mut out, 8, ROOT);
                put32(&mut out, 12, child);
                coordinates(&mut out, 16, (pointer.0, pointer.1), (x, y));
                out[32] = 1;
                put16(&mut out, 34, 1);
                mods(&mut out, 36, state);
                put32(&mut out, 56, (pointer.2 as u32 & 0x1f00) >> 7);
            }
            50 if b.len() == 8 => {
                if !matches!(word(b, 4), KEYBOARD | 5) {
                    return fail(ERR, word(b, 4) as u32);
                }
                put32(&mut out, 8, focus);
            }
            51 if b.len() >= 24 => {
                let win = id(b, 4);
                let dev = word(b, 16);
                if !valid(win) {
                    return fail(3, win);
                }
                if !matches!(dev, POINTER | KEYBOARD) {
                    return fail(ERR, dev as u32);
                }
                if b.len() != 24 + 4 * word(b, 22) as usize {
                    return fail(16, 0);
                }
                if b[18] != 1 || b[19] != 1 {
                    return fail(8, win);
                }
                if map_state(tree, win) != 2 {
                    out[8] = 3;
                } else {
                    self.grabs[(dev - 2) as usize] =
                        Some((win, b[20] != 0, if b.len() > 24 { id(b, 24) } else { 0 }));
                }
            }
            52 if b.len() == 12 => {
                let dev = word(b, 8);
                if !matches!(dev, POINTER | KEYBOARD) {
                    return fail(ERR, dev as u32);
                }
                self.grabs[(dev - 2) as usize] = None;
                return None;
            }
            56 if b.len() == 8 => {
                if !(2..=5).contains(&word(b, 4)) {
                    return fail(ERR, word(b, 4) as u32);
                }
            }
            59 if b.len() == 24 => {
                if !(2..=5).contains(&word(b, 4)) {
                    return fail(ERR, word(b, 4) as u32);
                }
            }
            1 | 2 | 6 | 7 | 40 | 45..=48 | 50..=52 | 56 | 59 | 60 => return fail(16, 0),
            _ => return fail(1, minor as u32),
        }
        Some(out)
    }

    fn selected(&self, window: u32, dev: u16, kind: u8) -> bool {
        self.masks
            .get(&window)
            .is_some_and(|m| (m[0] | m[1] | m[dev as usize]) & (1 << kind) != 0)
    }

    /// The first window from `win` upwards that wants the event gets it, through
    /// XInput2 if it has selected both. `mask` is the one of the core protocol.
    fn natural(&self, tree: &Drawables, mut win: u32, kind: u8, mask: u32) -> Option<Route> {
        loop {
            if self.selected(win, POINTER, kind) {
                let selected = self.masks.get(&win).map_or(0, |m| m[0] | m[1] | m[2]);
                return Some(Route::Xi(win, selected));
            }
            if win == ROOT {
                return None;
            }
            let surface = tree.get(win).ok()?;
            if surface.events & mask != 0 {
                return Some(Route::Core);
            }
            win = surface.parent;
        }
    }

    /// An active grab replaces the implicit one of a pressed button.
    pub fn grabbed(&self) -> bool {
        self.grabs[0].is_some()
    }

    /// `core` is owner_events of an active core grab, `press` the way the first
    /// button took. Its release and the movement in between go the same way.
    pub fn route(
        &self, tree: &Drawables, win: u32, kind: u8, mask: u32, core: Option<bool>, press: Option<Route>,
    ) -> Option<Route> {
        let natural = self.natural(tree, win, kind, mask);
        if let Some((target, owner, selected)) = self.grabs[0] {
            return if owner && natural.is_some() { natural } else { Some(Route::Xi(target, selected)) };
        }
        match core {
            Some(true) => natural.or(Some(Route::Core)),
            Some(false) => Some(Route::Core),
            None => press.or(natural),
        }
    }

    /// Route only this private display's native samples. When the compositor
    /// locks the pointer the callback already gives us relative motion.
    pub fn raw(
        &self,
        seq: u16,
        time: u32,
        kind: u8,
        detail: u8,
        delta: (i32, i32),
    ) -> Option<Vec<u8>> {
        let dev = if kind < 4 { KEYBOARD } else { POINTER };
        let raw = kind + 11;
        if !self.selected(ROOT, dev, raw) || (kind == 6 && delta == (0, 0)) {
            return None;
        }
        let mut out = reply(seq, if kind == 6 { 36 } else { 0 });
        out[0] = 35;
        out[1] = OPCODE;
        put16(&mut out, 8, raw as u16);
        put16(&mut out, 10, dev);
        put32(&mut out, 12, time);
        put32(&mut out, 16, detail as u32);
        if kind == 6 {
            put16(&mut out, 22, 1);
            put32(&mut out, 32, 3);
            // One processed and one unaccelerated FP3232 pair. There is
            // no extra acceleration stage inside the LXE bridge.
            for off in [36, 52] {
                put32(&mut out, off, delta.0 as u32);
                put32(&mut out, off + 8, delta.1 as u32);
            }
        }
        Some(out)
    }

    pub fn event(
        &self,
        tree: &Drawables,
        seq: u16,
        time: u32,
        window: u32,
        kind: u8,
        detail: u8,
        root: (i32, i32),
        state: u16,
    ) -> Option<Vec<u8>> {
        self.event_on(tree, seq, time, window, kind, detail, root, state, None)
    }

    /// `route` names the window of a click or movement, see `route()`.
    pub fn event_on(
        &self,
        tree: &Drawables,
        seq: u16,
        time: u32,
        window: u32,
        kind: u8,
        detail: u8,
        root: (i32, i32),
        state: u16,
        route: Option<(u32, u32)>,
    ) -> Option<Vec<u8>> {
        if route.is_none() && self.masks.is_empty() && self.grabs == [None, None] {
            return None;
        }
        let dev = if matches!(kind, 2 | 3 | 9 | 10) {
            KEYBOARD
        } else {
            POINTER
        };
        let mut win = route.map_or(window, |r| r.0);
        while route.is_none() && win != ROOT && !self.selected(win, dev, kind) {
            win = tree.get(win).ok()?.parent;
        }
        let selected = self.selected(win, dev, kind);
        if let Some((_, mask)) = route {
            if mask & (1 << kind) == 0 {
                return None;
            }
        } else if let Some((target, owner, mask)) = self.grabs[(dev - 2) as usize] {
            if !owner || !selected {
                if mask & (1 << kind) == 0 {
                    return None;
                }
                win = target;
            }
        } else if !selected {
            return None;
        }
        let (child, x, y) = tree.translate(ROOT, win, root.0, root.1).ok()?;
        let crossing = kind >= 7;
        let mut out = reply(seq, if crossing { 44 } else { 52 });
        out[0] = 35;
        out[1] = OPCODE;
        put16(&mut out, 8, kind as u16);
        put16(&mut out, 10, dev);
        put32(&mut out, 12, time);
        put32(&mut out, 20, ROOT);
        put32(&mut out, 24, win);
        put32(&mut out, 28, child);
        coordinates(&mut out, 32, root, (x, y));
        if crossing {
            put16(&mut out, 16, dev + 2);
            out[19] = 3;
            out[48] = 1;
            out[49] = 1;
            put16(&mut out, 50, 1);
            mods(&mut out, 52, state);
        } else {
            put32(&mut out, 16, detail as u32);
            put16(&mut out, 48, 1);
            put16(&mut out, 52, dev + 2);
            mods(&mut out, 60, state);
        }
        let len = out.len();
        put32(&mut out, len - 4, (state as u32 & 0x1f00) >> 7);
        Some(out)
    }

    pub fn hover(&mut self, win: u32) -> Option<u32> {
        if self.hover == win {
            return None;
        }
        Some(core::mem::replace(&mut self.hover, win))
    }
}
