// SPDX-License-Identifier: MIT
//! Wire primitives and bounded state for one little-endian X11 connection.
#[path = "keyboard.rs"]
mod keyboard;
#[path = "xkb.rs"]
pub(crate) mod xkb;
#[path = "colors.rs"]
mod colors;
#[path = "saver.rs"]
mod saver;
#[path = "tray.rs"]
pub(super) mod tray;
#[path = "fonts.rs"]
pub(crate) mod fonts;
#[path = "randr.rs"]
pub(super) mod randr;
use core::cell::RefCell;
use alloc::{
    rc::Rc,
    string::String,
    collections::{BTreeMap, BTreeSet},
    vec,
    vec::Vec,
};

/// XIDs carry the base granted in SetupSuccess plus a client-local ID.
/// Only route requests whose first argument names the target window or
/// drawable. Never treat a graphics context or an atom as a window.
pub(super) const RESOURCE_MASK: u32 = 0x1f_ffff;
pub(super) const DEFAULT_COLORMAP: u32 = 2;
pub(super) const ARGB_VISUAL: u32 = 0x23;
/// EWMH window that identifies the running window manager.
pub(super) const WM_WINDOW: u32 = 0x30;

pub(super) fn visual(depth: u8) -> u32 {
    if depth == 32 { ARGB_VISUAL } else { super::VISUAL }
}

/// Keep RGB24 as the default. Clients may request the distinct ARGB32 visual
/// and use its high byte for alpha, unlike the padding byte of RGB24 ZPixmaps.
pub(super) fn setup_success(base: u32, (w, h): (u32, u32), dpi: u32) -> [u8; 184] {
    let mut b = [0u8; 184];
    b[0] = 1;
    put16(&mut b, 2, 11);
    put16(&mut b, 6, 44);
    put32(&mut b, 8, 1);
    put32(&mut b, 12, base);
    put32(&mut b, 16, RESOURCE_MASK);
    put16(&mut b, 24, 5);
    put16(&mut b, 26, 65535);
    b[28..36].copy_from_slice(&[1, 3, 0, 0, 32, 32, 8, 255]);
    b[40..45].copy_from_slice(b"anyOS");
    b[48..51].copy_from_slice(&[24, 32, 32]);
    b[56..59].copy_from_slice(&[1, 1, 32]);
    b[64..67].copy_from_slice(&[32, 32, 32]);
    put32(&mut b, 72, ROOT);
    put32(&mut b, 76, DEFAULT_COLORMAP);
    put32(&mut b, 80, 0xffffff);
    let mm = |px| screen_mm(px, dpi);
    for (i, n) in [w, h, mm(w), mm(h), 1, 1].iter().enumerate() {
        put16(&mut b, 92 + 2 * i, *n as u16);
    }
    put32(&mut b, 104, super::VISUAL);
    b[110..112].copy_from_slice(&[24, 3]);
    for (off, depth) in [(112, 24), (152, 32)] {
        b[off] = depth;
        put16(&mut b, off + 2, 1);
        put32(&mut b, off + 8, visual(depth));
        b[off + 12] = 4;
        b[off + 13] = 8;
        put16(&mut b, off + 14, 256);
        for (i, mask) in [0xff0000, 0xff00, 0xff].iter().enumerate() {
            put32(&mut b, off + 16 + 4 * i, *mask);
        }
    }
    b[144] = 1; // depth one has no visuals
    b
}
pub(super) const PRESENT: u8 = 151;
pub(super) const XFIXES: u8 = 152;
pub(super) const BIG_REQUESTS: u8 = 153;
pub(super) const XINERAMA: u8 = 157;
/// The same limit as Xorg. Qt sends a whole window as one image.
pub(super) const MAX_REQUEST_WORDS: u32 = 4 * 1024 * 1024 - 1;
const SELECTION_NOTIFY: u8 = 92;
pub(super) const BAD_REGION: u8 = 180;

/// Clients on a local socket can also pass buffers of a graphics card.
pub(super) fn query_extension(seq: u16, b: &[u8], local: bool) -> Vec<u8> {
    use super::{drawable::shape, glx, shared, shm, xi};
    if b[0] == 99 && b.len() == 4 {
        let mut names = b"\x03GLX\x07Present\x06XFIXES\x0cBIG-REQUESTS\x05RANDR\x0fXInputExtension\x17Generic Event Extension\x08XINERAMA\x09XKEYBOARD\x07MIT-SHM\x05SHAPE".to_vec();
        if local {
            names.extend_from_slice(b"\x04DRI3\x04SYNC");
        }
        let mut out = reply(seq, names.len());
        out[1] = if local { 13 } else { 11 };
        out[32..32 + names.len()].copy_from_slice(&names);
        return out;
    }
    if b[0] != 98 || b.len() < 8 || b.len() != 8 + (word(b, 4) as usize).div_ceil(4) * 4 {
        return error(seq, 16, b[0], 0).to_vec();
    }
    let mut out = reply(seq, 0);
    match &b[8..8 + word(b, 4) as usize] {
        b"GLX" => out[8..12].copy_from_slice(&[1, glx::OPCODE, glx::EVENT, glx::ERROR]),
        b"Present" => out[8..12].copy_from_slice(&[1, PRESENT, 0, 0]),
        b"XFIXES" => out[8..12].copy_from_slice(&[1, XFIXES, SELECTION_NOTIFY, BAD_REGION]),
        b"BIG-REQUESTS" => out[8..12].copy_from_slice(&[1, BIG_REQUESTS, 0, 0]),
        b"XInputExtension" => out[8..12].copy_from_slice(&[1, xi::OPCODE, 100, xi::ERR]),
        b"Generic Event Extension" => out[8..12].copy_from_slice(&[1, xi::GE, 0, 0]),
        b"RANDR" => out[8..12].copy_from_slice(&[1, randr::OPCODE, randr::EVENT, randr::ERROR]),
        b"DRI3" if local => out[8..12].copy_from_slice(&[1, shared::DRI3, 0, 0]),
        b"SYNC" if local => out[8..12].copy_from_slice(&[1, shared::SYNC, shared::SYNC_EVENT, shared::SYNC_ERROR]),
        b"XKEYBOARD" => out[8..12].copy_from_slice(&[1, xkb::OPCODE, xkb::EVENT, xkb::ERROR]),
        super::keyring::NAME => out[8..12].copy_from_slice(&[1, super::keyring::OPCODE, 0, 0]),
        super::links::NAME => out[8..12].copy_from_slice(&[1, super::links::OPCODE, 0, 0]),
        shm::NAME => out[8..12].copy_from_slice(&[1, shm::OPCODE, shm::EVENT, shm::ERROR]),
        shape::NAME => out[8..12].copy_from_slice(&[1, shape::OPCODE, shape::EVENT, 0]),
        b"XINERAMA" => out[8..12].copy_from_slice(&[1, XINERAMA, 0, 0]),
        _ => {}
    }
    out
}

/// Xinerama 1.1 exposes the same logical monitor as the private RandR root.
/// A client can request fresh geometry after a display or DPI change.
pub(super) fn xinerama(seq: u16, b: &[u8], valid: bool, (w, h): (u32, u32)) -> Vec<u8> {
    let minor = b.get(1).copied().unwrap_or(0);
    let fail = |code, value| {
        let mut out = error(seq, code, XINERAMA, value);
        put16(&mut out, 8, minor as u16);
        out.to_vec()
    };
    let bytes = match minor {
        0..=2 => 8,
        3 => 12,
        4 | 5 => 4,
        _ => return fail(1, 0),
    };
    if b.len() != bytes {
        return fail(16, 0);
    }
    if (1..=3).contains(&minor) && !valid {
        return fail(3, id(b, 4));
    }
    let mut out = reply(seq, if minor == 5 { 8 } else { 0 });
    match minor {
        0 => {
            put16(&mut out, 8, 1);
            put16(&mut out, 10, 1);
        }
        1 | 2 => {
            out[1] = 1;
            put32(&mut out, 8, id(b, 4));
        }
        3 => {
            if id(b, 8) != 0 {
                return fail(2, id(b, 8));
            }
            put32(&mut out, 8, w);
            put32(&mut out, 12, h);
            put32(&mut out, 16, id(b, 4));
        }
        4 => put32(&mut out, 8, 1),
        _ => {
            put32(&mut out, 8, 1);
            put16(&mut out, 36, w.min(u16::MAX as u32) as u16);
            put16(&mut out, 38, h.min(u16::MAX as u32) as u16);
        }
    }
    out
}

/// Return the wire size and the offset of the normalized request. A large
/// property such as a 256×256 ARGB icon exceeds the 16-bit X11 length field.
/// Never alter a fragmented frame or wait on an unbounded allocation.
pub(super) fn request_frame(bytes: &mut [u8], big: bool) -> Result<Option<(usize, usize)>> {
    if bytes.len() < 4 {
        return Ok(None);
    }
    let words = word(bytes, 2);
    if words != 0 {
        let n = usize::from(words) * 4;
        return Ok((bytes.len() >= n).then_some((n, 0)));
    }
    if !big {
        return Err("BIG-REQUESTS not enabled");
    }
    if bytes.len() < 8 {
        return Ok(None);
    }
    let words = id(bytes, 4);
    if !(2..=MAX_REQUEST_WORDS).contains(&words) {
        return Err("invalid extended X11 length");
    }
    let n = words as usize * 4;
    if bytes.len() < n {
        return Ok(None);
    }
    bytes.copy_within(..4, 4);
    Ok(Some((n, 4)))
}

/// One table per private X server. The owner is the client that issued
/// SetSelectionOwner, which need not have created the named window.
#[derive(Default)]
pub(super) struct Selections(BTreeMap<u32, Selection>);

#[derive(Clone, Copy)]
struct Selection {
    client: u32,
    window: u32,
    changed: u32,
}

pub(super) enum SelectionEvent {
    // The sequence field is filled at delivery, on the receiving connection.
    Core(u32, [u8; 32]),
    Changed { atom: u32, owner: u32, changed: u32, kind: u8 },
}

impl Selections {
    pub fn request(
        &mut self,
        client: u32,
        state: &State,
        now: u32,
        b: &[u8],
        valid_window: impl Fn(u32) -> bool,
    ) -> Vec<SelectionEvent> {
        use SelectionEvent::{Changed, Core};
        let fail = |code, value| vec![Core(client, error(0, code, b[0], value))];
        let len = match b[0] {
            22 => 16,
            23 => 8,
            24 => 24,
            _ => return fail(1, 0),
        };
        if b.len() != len {
            return fail(16, 0);
        }
        let win = id(b, 4);
        if b[0] != 23 && !(b[0] == 22 && win == 0) && !valid_window(win) {
            return fail(3, win);
        }
        let atom = if b[0] == 23 { win } else { id(b, 8) };
        let valid_atom = |a| a != 0 && (a as usize) < PREDEFINED.len() + state.atoms.borrow().len();
        if !valid_atom(atom) {
            return fail(5, atom);
        }
        let previous = self.0.get(&atom).copied();
        let owner = previous.filter(|s| s.window != 0);
        let mut event = [0; 32];
        match b[0] {
            22 => {
                let time = id(b, 12);
                let changed = if time == 0 { now } else { time };
                // X timestamps wrap every 2^32 milliseconds.
                if (now.wrapping_sub(changed) as i32) < 0
                    || previous.is_some_and(|s| (changed.wrapping_sub(s.changed) as i32) < 0)
                {
                    return Vec::new();
                }
                if previous.is_none() && self.0.len() >= 512 {
                    return fail(11, 0);
                }
                self.0.insert(atom, Selection { client, window: win, changed });
                let mut out = Vec::new();
                if let Some(old) = owner.filter(|s| s.client != client || win == 0) {
                    event[0] = 29; // SelectionClear
                    put32(&mut event, 4, changed);
                    put32(&mut event, 8, old.window);
                    put32(&mut event, 12, atom);
                    out.push(Core(old.client, event));
                }
                out.push(Changed { atom, owner: win, changed, kind: 0 });
                out
            }
            23 => {
                event[0] = 1;
                let window = if state.settings_selection(atom) || (owner.is_none() && state.atom(b"_NET_SYSTEM_TRAY_S0") == Some(atom)) {
                    ROOT
                } else {
                    owner.map_or(0, |s| s.window)
                };
                put32(&mut event, 8, window);
                vec![Core(client, event)]
            }
            _ => {
                let (target, property) = (id(b, 12), id(b, 16));
                if !valid_atom(target) {
                    return fail(5, target);
                }
                if property != 0 && !valid_atom(property) {
                    return fail(5, property);
                }
                // ConvertSelection passes the timestamp through unchanged.
                // The client supplies the data via ChangeProperty + SendEvent.
                put32(&mut event, 4, id(b, 20));
                if let Some(s) = owner {
                    event[0] = 30; // SelectionRequest
                    put32(&mut event, 8, s.window);
                    event[12..28].copy_from_slice(&b[4..20]);
                    vec![Core(s.client, event)]
                } else {
                    event[0] = 31; // SelectionNotify with property None
                    event[8..20].copy_from_slice(&b[4..16]);
                    vec![Core(client, event)]
                }
            }
        }
    }

    /// Connection and window that own a selection, and since when.
    pub fn owner(&self, atom: u32) -> Option<(u32, u32, u32)> {
        self.0.get(&atom).filter(|s| s.window != 0).map(|s| (s.client, s.window, s.changed))
    }

    /// Losing a window or client clears ownership but not the timestamp.
    pub fn retire(&mut self, kind: u8, gone: impl Fn(u32, u32) -> bool) -> Vec<SelectionEvent> {
        let mut out = Vec::new();
        for (&atom, s) in &mut self.0 {
            if s.window != 0 && gone(s.client, s.window) {
                s.window = 0;
                out.push(SelectionEvent::Changed { atom, owner: 0, changed: s.changed, kind });
            }
        }
        out
    }
}

/// GTK monitors selections as soon as the server advertises XFixes.
#[derive(Default)]
pub(super) struct SelectionEvents(BTreeMap<(u32, u32), u32>);

impl SelectionEvents {
    pub fn select(&mut self, seq: u16, b: &[u8], valid_window: bool) -> Vec<u8> {
        let fail = |code, value| {
            let mut out = error(seq, code, XFIXES, value);
            put16(&mut out, 8, 2);
            out.to_vec()
        };
        if b.len() != 16 {
            return fail(16, 0);
        }
        let key = (id(b, 4), id(b, 8));
        let mask = id(b, 12);
        if !valid_window {
            return fail(3, key.0);
        }
        if key.1 == 0 {
            return fail(5, 0);
        }
        if mask & !7 != 0 {
            return fail(2, mask);
        }
        if mask == 0 {
            self.0.remove(&key);
        } else if self.0.len() < 512 || self.0.contains_key(&key) {
            self.0.insert(key, mask);
        } else {
            return fail(11, 0);
        }
        Vec::new()
    }

    pub fn retire(&mut self, valid: impl Fn(u32) -> bool) {
        self.0.retain(|&(window, _), _| valid(window));
    }

    pub fn notify(&self, seq: u16, atom: u32, owner: u32, time: u32, changed: u32, kind: u8) -> Vec<u8> {
        let mut out = Vec::new();
        for (&(window, selection), &mask) in &self.0 {
            if selection != atom || mask & (1 << kind) == 0 {
                continue;
            }
            let mut event = [0; 32];
            event[0] = SELECTION_NOTIFY;
            event[1] = kind;
            put16(&mut event, 2, seq);
            put32(&mut event, 4, window);
            put32(&mut event, 8, owner);
            put32(&mut event, 12, atom);
            put32(&mut event, 16, time);
            put32(&mut event, 20, changed);
            out.extend_from_slice(&event);
        }
        out
    }
}

/// Mesa allocates an XFixes damage region for each software swapchain image.
/// Bound the number and size of regions owned by one X11 connection.
#[derive(Default)]
pub(super) struct Regions(BTreeMap<u32, Vec<u8>>);

impl Regions {
    pub fn rectangles(&self, region: u32) -> Option<&[u8]> {
        self.0.get(&region).map(Vec::as_slice)
    }

    pub fn request(&mut self, seq: u16, b: &[u8], base: u32) -> Vec<u8> {
        let fail = |code, value| {
            let mut e = error(seq, code, XFIXES, value);
            put16(&mut e, 8, b[1] as u16);
            e.to_vec()
        };
        if b.len() < 8 {
            return fail(16, 0);
        }
        let region = id(b, 4);
        match b[1] {
            0 if b.len() == 12 => {
                let mut out = reply(seq, 0);
                put32(&mut out, 8, region.min(2)); // QueryVersion
                out
            }
            5 | 11 if b.len() % 8 == 0 => {
                if b[1] == 5 {
                    if region & !RESOURCE_MASK != base || self.0.contains_key(&region) {
                        return fail(14, region);
                    }
                    if self.0.len() >= 512 {
                        return fail(11, region);
                    }
                } else if !self.0.contains_key(&region) {
                    return fail(BAD_REGION, region);
                }
                if b.len() - 8 > 8192 {
                    return fail(11, region);
                }
                self.0.insert(region, b[8..].to_vec());
                Vec::new()
            }
            10 if b.len() == 8 => {
                if self.0.remove(&region).is_none() {
                    return fail(BAD_REGION, region);
                }
                Vec::new()
            }
            19 if b.len() == 8 => {
                let Some(rects) = self.0.get(&region) else { return fail(BAD_REGION, region) };
                let mut out = reply(seq, rects.len());
                let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
                for r in rects.chunks_exact(8) {
                    let (x, y) = (coord(r, 0), coord(r, 2));
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x + word(r, 4) as i32);
                    y1 = y1.max(y + word(r, 6) as i32);
                }
                if !rects.is_empty() {
                    put16(&mut out, 8, x0 as u16);
                    put16(&mut out, 10, y0 as u16);
                    put16(&mut out, 12, (x1 - x0).min(65535) as u16);
                    put16(&mut out, 14, (y1 - y0).min(65535) as u16);
                    out[32..].copy_from_slice(rects);
                }
                out
            }
            0 | 5 | 10 | 11 | 19 => fail(16, 0),
            _ => fail(1, 0),
        }
    }
}

pub(super) fn drawable_owner(request: &[u8]) -> Option<u32> {
    if request.len() < 8
        || !matches!(
            request[0],
            3 | 10 | 14 | 15 | 18..=21 | 25 | 38 | 64..=77
        )
    {
        return None;
    }
    let base = id(request, 4) & !RESOURCE_MASK;
    (base != 0).then_some(base)
}

/// TranslateCoordinates can name windows owned by two separate clients.
/// Translate through the shared root, retaining the requester's sequence.
pub(super) fn translate_coordinates<'a>(
    seq: u16,
    b: &[u8],
    local: &'a super::drawable::Drawables,
    owner: impl Fn(u32) -> Option<&'a super::drawable::Drawables>,
) -> [u8; 32] {
    if b.len() != 16 {
        return error(seq, 16, 40, 0);
    }
    let (src, dst) = (id(b, 4), id(b, 8));
    let from = if src == ROOT {
        Some(local)
    } else {
        owner(src & !RESOURCE_MASK)
    };
    let Some(from) = from else {
        return error(seq, 3, 40, src);
    };
    let Ok((_, x, y)) = from.translate(src, ROOT, coord(b, 12), coord(b, 14)) else {
        return error(seq, 3, 40, src);
    };
    let to = if dst == ROOT {
        Some(from)
    } else {
        owner(dst & !RESOURCE_MASK)
    };
    let Some(to) = to else {
        return error(seq, 3, 40, dst);
    };
    let Ok((child, x, y)) = to.translate(ROOT, dst, x, y) else {
        return error(seq, 3, 40, dst);
    };
    let mut out = [0; 32];
    out[0] = 1;
    out[1] = 1;
    put16(&mut out, 2, seq);
    put32(&mut out, 8, child);
    put16(&mut out, 12, x as u16);
    put16(&mut out, 14, y as u16);
    out
}

pub(super) fn valid_allocation(request: &[u8], base: u32) -> bool {
    request.len() < 8
        || !matches!(request[0], 1 | 45 | 53 | 55 | 78 | 80 | 93 | 94)
        || id(request, 4) & !RESOURCE_MASK == base
}

pub(super) fn word(data: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([data[offset], data[offset + 1]])
}
pub(super) fn coord(data: &[u8], offset: usize) -> i32 {
    word(data, offset) as i16 as i32
}
pub(super) fn id(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap())
}
/// Core input events carry both screen and target-relative coordinates.
/// Grabs may deliver an event outside the target, so both axes are signed.
pub(super) fn input_positions(b: &mut [u8; 32], root: (i32, i32), local: (i32, i32)) {
    for (offset, (x, y)) in [(20, root), (24, local)] {
        put16(b, offset, x as u16);
        put16(b, offset + 2, y as u16);
    }
}

pub(super) fn put16(b: &mut [u8], offset: usize, n: u16) {
    b[offset..offset + 2].copy_from_slice(&n.to_le_bytes());
}
pub(super) fn put32(b: &mut [u8], offset: usize, n: u32) {
    b[offset..offset + 4].copy_from_slice(&n.to_le_bytes());
}

/// Core protocol errors are asynchronous and use the failing request's sequence.
pub(super) fn error(sequence: u16, code: u8, opcode: u8, value: u32) -> [u8; 32] {
    let mut packet = [0; 32];
    packet[1] = code;
    put16(&mut packet, 2, sequence);
    put32(&mut packet, 4, value);
    packet[10] = opcode;
    packet
}

const ROOT: u32 = 1;
const VISIBILITY_CHANGE: u32 = 1 << 16;
const STRUCTURE_NOTIFY: u32 = 1 << 17;
const SUBSTRUCTURE_NOTIFY: u32 = 1 << 19;
const FOCUS_CHANGE: u32 = 1 << 21;

/// MapState distinguishes mapped children of an unmapped parent from
/// genuinely unmapped windows.
pub(super) fn map_state(tree: &super::drawable::Drawables, xid: u32) -> u8 {
    let mut id = xid;
    while id != ROOT {
        let Ok(s) = tree.get(id) else { return 0 };
        if s.parent == 0 { return 0; }
        if !s.mapped { return if id == xid { 0 } else { 1 }; }
        id = s.parent;
    }
    2
}

/// A mapped child becomes viewable when its unmapped parent is shown.
/// This transition precedes exposure. Ordinary redraws must not repeat it.
pub(super) fn visibility_on_map(
    tree: &super::drawable::Drawables,
    xid: u32,
    sequence: u16,
) -> Option<[u8; 32]> {
    if tree.get(xid).ok()?.events & VISIBILITY_CHANGE == 0 || map_state(tree, xid) != 2 {
        return None;
    }
    let mut event = [0; 32];
    event[0] = 15; // VisibilityNotify, state = VisibilityUnobscured
    put16(&mut event, 2, sequence);
    put32(&mut event, 4, xid);
    Some(event)
}

/// Unmapping preserves the drawable and the children's map bits. The
/// caller removes the native surface only when the top level changes.
/// Move an unmapped window to another parent of the same client.
pub(super) fn reparent(
    tree: &mut super::drawable::Drawables,
    b: &[u8],
    root_events: u32,
    sequence: u16,
) -> core::result::Result<Vec<[u8; 32]>, (u8, u32)> {
    if b.len() != 16 {
        return Err((16, 0)); // BadLength
    }
    let (xid, parent) = (id(b, 4), id(b, 8));
    let old = match tree.get(xid) {
        Ok(s) if s.parent != 0 => s.parent,
        _ => return Err((3, xid)), // BadWindow
    };
    if parent != ROOT && !tree.get(parent).is_ok_and(|s| s.parent != 0) {
        return Err((3, parent));
    }
    if tree.belongs(parent, xid) {
        return Err((8, parent)); // BadMatch
    }
    tree.reparent(xid, parent, coord(b, 12), coord(b, 14));
    let mut events = Vec::new();
    let mut targets = vec![(xid, STRUCTURE_NOTIFY), (old, SUBSTRUCTURE_NOTIFY)];
    if parent != old {
        targets.push((parent, SUBSTRUCTURE_NOTIFY));
    }
    for (target, mask) in targets {
        let selected = if target == ROOT { root_events } else { tree.get(target).map_or(0, |w| w.events) };
        if selected & mask != 0 {
            let mut event = [0; 32];
            event[0] = 21; // ReparentNotify
            put16(&mut event, 2, sequence);
            put32(&mut event, 4, target);
            put32(&mut event, 8, xid);
            put32(&mut event, 12, parent);
            event[16..20].copy_from_slice(&b[12..16]);
            event[20] = tree.get(xid).is_ok_and(|w| w.override_redirect) as u8;
            events.push(event);
        }
    }
    Ok(events)
}

/// Graphics contexts named by a request. Any client may use those of
/// another one: SDL draws through a second connection.
pub(super) fn contexts(b: &[u8]) -> [u32; 2] {
    let at = |offset: usize| if b.len() >= offset + 4 { id(b, offset) } else { 0 };
    match b[0] {
        56 | 58..=60 => [at(4), 0],
        57 => [at(4), at(8)],
        62 | 63 => [at(12), 0],
        64..=72 | 74..=77 => [at(8), 0],
        _ => [0; 2],
    }
}

pub(super) fn unmap(
    tree: &mut super::drawable::Drawables,
    focus: &mut Option<(u32, u8)>,
    xid: u32,
    root_events: u32,
    sequence: u16,
) -> core::result::Result<Option<Vec<[u8; 32]>>, u8> {
    if xid == ROOT {
        return Ok(None);
    }
    let s = tree.get_mut(xid).map_err(|_| 3u8)?;
    if s.parent == 0 {
        return Err(3); // BadWindow
    }
    if !s.mapped {
        return Ok(None);
    }
    s.mapped = false;
    let parent = s.parent;
    let selected = |id| {
        if id == ROOT {
            root_events
        } else {
            tree.get(id).map_or(0, |w| w.events)
        }
    };
    let mut events = Vec::new();
    for (target, mask) in [(xid, STRUCTURE_NOTIFY), (parent, SUBSTRUCTURE_NOTIFY)] {
        if selected(target) & mask != 0 {
            let mut event = [0; 32];
            event[0] = 18; // UnmapNotify, from_configure = False
            put16(&mut event, 2, sequence);
            put32(&mut event, 4, target);
            put32(&mut event, 8, xid);
            events.push(event);
        }
    }
    if let Some((old, revert)) = *focus {
        if tree.belongs(old, xid) {
            let next = match revert {
                0 => 0, // None
                2 if map_state(tree, parent) == 2 => parent,
                _ => ROOT,
            };
            *focus = Some((next, 0));
            for (target, kind) in [(old, 10), (next, 9)] {
                if selected(target) & FOCUS_CHANGE != 0 {
                    let mut event = [0; 32];
                    event[0] = kind;
                    event[1] = 3; // NotifyNonlinear
                    put16(&mut event, 2, sequence);
                    put32(&mut event, 4, target);
                    events.push(event);
                }
            }
        }
    }
    Ok(Some(events))
}

/// DestroyWindow unmaps the target first. Descendants lose visibility
/// with it, but only the target has its map bit changed. Notify children
/// before their parent, while the original event masks still exist.
pub(super) fn destroy(
    tree: &mut super::drawable::Drawables,
    focus: &mut Option<(u32, u8)>,
    xid: u32,
    root_events: u32,
    sequence: u16,
) -> core::result::Result<Vec<[u8; 32]>, u8> {
    if xid == ROOT {
        return Ok(Vec::new());
    }
    let mut events = unmap(tree, focus, xid, root_events, sequence)?.unwrap_or_default();
    let children = tree.descendants(xid).into_iter().rev();
    for win in children.chain(core::iter::once(xid)) {
        let surface = tree.get(win).map_err(|_| 3u8)?;
        let parent = surface.parent;
        let parent_mask = if parent == ROOT { root_events }
            else { tree.get(parent).map_or(0, |p| p.events) };
        for (recipient, selected) in [
            (win, surface.events & STRUCTURE_NOTIFY),
            (parent, parent_mask & SUBSTRUCTURE_NOTIFY),
        ] {
            if selected != 0 {
                let mut event = [0; 32];
                event[0] = 17; // DestroyNotify
                put16(&mut event, 2, sequence);
                put32(&mut event, 4, recipient);
                put32(&mut event, 8, win);
                events.push(event);
            }
        }
    }
    tree.remove(xid);
    if focus.is_some_and(|(id, _)| id > ROOT && !tree.surfaces.contains_key(&id)) {
        *focus = None;
    }
    Ok(events)
}

/// SendEvent delivers one synthetic core event to the selected window
/// owner. Sequence numbers belong to the receiving X connection. KeymapNotify
/// has 31 key-state bytes instead of a sequence field.
pub(super) fn send_event(
    request: &[u8],
    mut target: u32,
    sequence: u16,
    window: impl Fn(u32) -> Option<(u32, u32, u32)>,
) -> core::result::Result<Option<[u8; 32]>, (u8, u32)> {
    if request.len() != 44 {
        return Err((16, 0)); // BadLength
    }
    if request[1] > 1 {
        return Err((2, request[1] as u32));
    }
    let mut mask = id(request, 8);
    if mask & !0x01ff_ffff != 0 {
        return Err((2, mask));
    }
    let kind = request[12] & 0x7f;
    if !(2..=34).contains(&kind) {
        return Err((2, kind as u32));
    }
    if kind == 33 && !matches!(request[13], 8 | 16 | 32) {
        return Err((2, request[13] as u32));
    }
    while target != 0 {
        let (parent, selected, blocked) = window(target).ok_or((3, target))?;
        if (mask == 0 && target != ROOT) || selected & mask != 0 {
            let mut event = [0; 32];
            event.copy_from_slice(&request[12..]);
            event[0] |= 0x80;
            if kind != 11 {
                put16(&mut event, 2, sequence);
            }
            return Ok(Some(event));
        }
        mask &= !blocked;
        if request[1] == 0 || mask == 0 {
            break;
        }
        target = parent;
    }
    Ok(None)
}

// Predefined protocol IDs. Index zero is None.
const PREDEFINED: &[&[u8]] = &[
    b"",
    b"PRIMARY",
    b"SECONDARY",
    b"ARC",
    b"ATOM",
    b"BITMAP",
    b"CARDINAL",
    b"COLORMAP",
    b"CURSOR",
    b"CUT_BUFFER0",
    b"CUT_BUFFER1",
    b"CUT_BUFFER2",
    b"CUT_BUFFER3",
    b"CUT_BUFFER4",
    b"CUT_BUFFER5",
    b"CUT_BUFFER6",
    b"CUT_BUFFER7",
    b"DRAWABLE",
    b"FONT",
    b"INTEGER",
    b"PIXMAP",
    b"POINT",
    b"RECTANGLE",
    b"RESOURCE_MANAGER",
    b"RGB_COLOR_MAP",
    b"RGB_BEST_MAP",
    b"RGB_BLUE_MAP",
    b"RGB_DEFAULT_MAP",
    b"RGB_GRAY_MAP",
    b"RGB_GREEN_MAP",
    b"RGB_RED_MAP",
    b"STRING",
    b"VISUALID",
    b"WINDOW",
    b"WM_COMMAND",
    b"WM_HINTS",
    b"WM_CLIENT_MACHINE",
    b"WM_ICON_NAME",
    b"WM_ICON_SIZE",
    b"WM_NAME",
    b"WM_NORMAL_HINTS",
    b"WM_SIZE_HINTS",
    b"WM_ZOOM_HINTS",
    b"MIN_SPACE",
    b"NORM_SPACE",
    b"MAX_SPACE",
    b"END_SPACE",
    b"SUPERSCRIPT_X",
    b"SUPERSCRIPT_Y",
    b"SUBSCRIPT_X",
    b"SUBSCRIPT_Y",
    b"UNDERLINE_POSITION",
    b"UNDERLINE_THICKNESS",
    b"STRIKEOUT_ASCENT",
    b"STRIKEOUT_DESCENT",
    b"ITALIC_ANGLE",
    b"X_HEIGHT",
    b"QUAD_WIDTH",
    b"WEIGHT",
    b"POINT_SIZE",
    b"RESOLUTION",
    b"COPYRIGHT",
    b"NOTICE",
    b"FONT_NAME",
    b"FAMILY_NAME",
    b"FULL_NAME",
    b"CAP_HEIGHT",
    b"WM_CLASS",
    b"WM_TRANSIENT_FOR",
];
type Result<T> = core::result::Result<T, &'static str>;

pub(super) fn reply(seq: u16, extra: usize) -> Vec<u8> {
    let words = extra.div_ceil(4);
    let mut out = vec![0; 32 + words * 4];
    out[0] = 1;
    put16(&mut out, 2, seq);
    put32(&mut out, 4, words as u32);
    out
}

struct Property {
    kind: u32,
    format: u8,
    bytes: Vec<u8>,
}

/// Effective screen dimensions for Xlib clients that infer the X server's
/// resolution from DisplayWidthMM instead of consulting the Xft resources.
pub(super) fn screen_mm(pixels: u32, dpi: u32) -> u32 {
    ((pixels * 254 + dpi * 5) / (dpi * 10)).max(1)
}

struct Cursor {
    hidden: bool,
    name: u32,
}

#[derive(Default)]
pub(super) struct State {
    // DestroyAll (0), RetainPermanent (1), RetainTemporary (2).
    pub(super) close_down: u8,
    atoms: Rc<RefCell<Vec<Vec<u8>>>>,
    cursor_fonts: BTreeSet<u32>,
    pub(super) text_fonts: BTreeMap<u32, &'static [u8]>,
    // CreateCursor copies its mask. Clients may free the pixmap at once.
    cursors: BTreeMap<u32, Cursor>,
    colormaps: BTreeMap<u32, u32>,
    installed: Option<u32>,
    keys: [u8; 32],
    keyboard: Rc<RefCell<keyboard::Controls>>,
    xkb: xkb::Client,
    pointer_control: Rc<RefCell<PointerControl>>,
    saver: Rc<RefCell<saver::Saver>>,
    properties: BTreeMap<(u32, u32), Property>,
    settings_serial: u32,
}

// Controls belong to the virtual display. Native absolute positions are
// already adjusted by the desktop and XI raw events must stay unscaled.
#[derive(Clone, Copy)]
struct PointerControl {
    numerator: u16,
    denominator: u16,
    threshold: u16,
    remainder: [i64; 2],
}

impl Default for PointerControl {
    fn default() -> Self {
        Self { numerator: 1, denominator: 1, threshold: 0, remainder: [0; 2] }
    }
}

impl PointerControl {
    fn request(&mut self, seq: u16, b: &[u8]) -> Option<Vec<u8>> {
        let fail = |code, value| Some(error(seq, code, b[0], value).to_vec());
        if b.len() != if b[0] == 106 { 4 } else { 12 } {
            return fail(16, 0);
        }
        if b[0] == 106 {
            let mut out = reply(seq, 0);
            put16(&mut out, 8, self.numerator);
            put16(&mut out, 10, self.denominator);
            put16(&mut out, 12, self.threshold);
            return Some(out);
        }
        let mut next = *self;
        if b[10] > 1 || b[11] > 1 {
            return fail(2, b[10].max(b[11]) as u32);
        }
        if b[10] != 0 {
            let num = coord(b, 4);
            let den = coord(b, 6);
            if num < -1 {
                return fail(2, num as u32);
            }
            if den < -1 || den == 0 {
                return fail(2, den as u32);
            }
            next.numerator = if num == -1 { 1 } else { num as u16 };
            next.denominator = if den == -1 { 1 } else { den as u16 };
        }
        if b[11] != 0 {
            let threshold = coord(b, 8);
            if threshold < -1 {
                return fail(2, threshold as u32);
            }
            next.threshold = threshold.max(0) as u16;
        }
        if b[10] != 0 || b[11] != 0 {
            next.remainder = [0; 2];
            *self = next;
        }
        None
    }
}

impl State {
    // Atoms name properties throughout one X display. Only the names are
    // shared, property values stay with the owner of the target window.
    pub(super) fn share_atoms(&mut self, display: &Self) {
        self.atoms = display.atoms.clone();
        self.keyboard = display.keyboard.clone();
        self.pointer_control = display.pointer_control.clone();
        self.saver = display.saver.clone();
    }

    pub(super) fn pointer_delta(&self, x: i32, y: i32) -> (i32, i32) {
        let mut ctl = self.pointer_control.borrow_mut();
        if x.unsigned_abs().saturating_add(y.unsigned_abs()) < ctl.threshold as u32 {
            return (x, y);
        }
        let mut scale = |i: usize, delta: i32| {
            let n = delta as i64 * ctl.numerator as i64 + ctl.remainder[i];
            let den = ctl.denominator as i64;
            ctl.remainder[i] = n % den;
            (n / den).clamp(i32::MIN as i64, i32::MAX as i64) as i32
        };
        (scale(0, x), scale(1, y))
    }

    pub(super) fn suppress_repeat(&self, code: u8) -> bool {
        self.keys[usize::from(code / 8)] & (1 << (code % 8)) != 0
            && !self.keyboard.borrow().repeats(code)
    }

    pub(super) fn key_event(&mut self, code: u8, down: bool) {
        let byte = &mut self.keys[usize::from(code / 8)];
        let bit = 1 << (code % 8);
        if down {
            *byte |= bit;
        } else {
            *byte &= !bit;
        }
    }

    pub(super) fn modifiers(&self) -> u16 {
        [50u8, 62, 37, 105, 64, 108, LEVEL3].into_iter()
            .filter(|&key| self.keys[(key / 8) as usize] & (1 << (key % 8)) != 0)
            .fold(0, |mask, key| mask | modifier_mask(key))
    }

    pub(super) fn clear_keys(&mut self) {
        self.keys.fill(0);
    }

    pub(super) fn create_cursor(
        &mut self,
        xid: u32,
        mask: Option<&super::drawable::Surface>,
    ) -> Result<()> {
        if self.cursors.len() >= 1024 {
            return Err("too many cursors");
        }
        // A missing mask means every pixel is opaque.
        let hidden = mask.is_some_and(|s| {
            s.parent == 0 && s.depth == 1 && s.pixels.iter().all(|pixel| pixel & 1 == 0)
        });
        self.cursors.insert(xid, Cursor { hidden, name: 0 });
        Ok(())
    }

    pub(super) fn cursor_visibility(&self, xid: u32) -> Option<bool> {
        self.cursors.get(&xid).map(|c| !c.hidden)
    }

    pub(super) fn cursor_hidden(&self, xid: u32) -> bool {
        xid != 0 && self.cursors.get(&xid).is_some_and(|c| c.hidden)
    }

    /// XFixes 2.0 names are display atoms. The binding lives only as long
    /// as the cursor, regardless of the lifetime of its original pixmap.
    pub(super) fn cursor_name(&mut self, seq: u16, b: &[u8]) -> Vec<u8> {
        let fail = |code, value| {
            let mut e = error(seq, code, XFIXES, value);
            put16(&mut e, 8, b[1] as u16);
            e.to_vec()
        };
        let name = match b[1] {
            23 if b.len() >= 12 => {
                let n = word(b, 8) as usize;
                if b.len() != 12 + n.div_ceil(4) * 4 {
                    return fail(16, 0);
                }
                Some(&b[12..12 + n])
            }
            24 if b.len() == 8 => None,
            _ => return fail(16, 0),
        };
        let xid = id(b, 4);
        let Some(cursor) = self.cursors.get(&xid) else {
            return fail(6, xid);
        };
        if let Some(name) = name {
            let Some(atom) = self.client_atom(name, false) else {
                return fail(11, 0);
            };
            self.cursors.get_mut(&xid).unwrap().name = atom;
            Vec::new()
        } else {
            let name = self.name(cursor.name).unwrap_or_default();
            let mut out = reply(seq, name.len());
            put32(&mut out, 8, cursor.name);
            put16(&mut out, 12, name.len() as u16);
            out[32..32 + name.len()].copy_from_slice(&name);
            out
        }
    }

    pub(super) fn installed_colormap(&self) -> u32 {
        self.installed.unwrap_or(DEFAULT_COLORMAP)
    }

    pub(super) fn has_colormap(&self, xid: u32) -> bool {
        self.colormap_visual(xid).is_some()
    }

    pub(super) fn colormap_visual(&self, xid: u32) -> Option<u32> {
        if xid == DEFAULT_COLORMAP {
            Some(super::VISUAL)
        } else {
            self.colormaps.get(&xid).copied()
        }
    }

    fn client_atom(&mut self, name: &[u8], only_if_exists: bool) -> Option<u32> {
        if let Some(atom) = self.atom(name) {
            return Some(atom);
        }
        if only_if_exists {
            return Some(0);
        }
        if self.atoms.borrow().len() >= 4096 || name.len() > 1024 {
            return None;
        }
        Some(self.add_atom(name))
    }

    pub(super) fn intern(&mut self, name: &[u8]) -> u32 {
        self.atom(name).unwrap_or_else(|| self.add_atom(name))
    }

    fn add_atom(&mut self, name: &[u8]) -> u32 {
        let mut atoms = self.atoms.borrow_mut();
        let next = (PREDEFINED.len() + atoms.len()) as u32;
        atoms.push(name.to_vec());
        next
    }

    /// Xlib/Xft use the root resource database. GTK also looks for an
    /// XSETTINGS manager, hosted here on the permanent root window.
    pub(super) fn set_dpi(&mut self, dpi: u32) {
        self.properties.insert(
            (1, 23), // XA_RESOURCE_MANAGER
            Property {
                kind: 31, // XA_STRING
                format: 8,
                bytes: alloc::format!("Xft.dpi:\t{dpi}\n").into_bytes(),
            },
        );
        self.intern(b"_XSETTINGS_S0");
        for name in [b"_NET_SYSTEM_TRAY_S0".as_slice(), b"_NET_SYSTEM_TRAY_OPCODE", b"_NET_SYSTEM_TRAY_MESSAGE_DATA", b"_XEMBED"] {
            self.intern(name);
        }
        // XEmbed clients query the tray selection owner for the visual to
        // use before creating their icon. Prefer the alpha-preserving visual.
        let visual = self.intern(b"_NET_SYSTEM_TRAY_VISUAL");
        self.properties.insert(
            (ROOT, visual),
            Property { kind: 32, format: 32, bytes: ARGB_VISUAL.to_le_bytes().to_vec() },
        );
        let atom = self.intern(b"_XSETTINGS_SETTINGS");
        self.settings_serial = self.settings_serial.wrapping_add(1);
        let serial = self.settings_serial.to_le_bytes();
        let mut bytes = vec![0; 4]; // LSBFirst + padding
        bytes.extend(serial);
        bytes.extend(3u32.to_le_bytes());
        // GDK consumes UnscaledDPI before applying its integer window
        // scale. Keep the fractional remainder in the font resolution.
        let scale = (dpi / 96).max(1);
        for (name, value) in [
            (b"Xft/DPI".as_slice(), dpi * 1024),
            (b"Gdk/WindowScalingFactor", scale),
            (b"Gdk/UnscaledDPI", dpi * 1024 / scale),
        ] {
            bytes.extend([0, 0]); // integer + pad
            bytes.extend((name.len() as u16).to_le_bytes());
            bytes.extend_from_slice(name);
            bytes.resize((bytes.len() + 3) & !3, 0);
            bytes.extend(serial);
            bytes.extend(value.to_le_bytes());
        }
        self.properties.insert(
            (1, atom),
            Property { kind: atom, format: 8, bytes },
        );
    }

    pub(super) fn settings_selection(&self, atom: u32) -> bool {
        self.atom(b"_XSETTINGS_S0") == Some(atom)
    }

    /// Each LXE display covers the primary monitor and exposes one desktop.
    /// Populate EWMH before the first request (including only-if-exists
    /// atom queries). Use stable atom IDs when the desktop insets change.
    pub(super) fn set_desktop(&mut self, screen: (u32, u32), area: (u32, u32, u32, u32)) {
        const CARDINAL: u32 = 6;
        const ATOM: u32 = 4;
        const WINDOW: u32 = 33;
        let (w, h) = screen;
        let (x, y, aw, ah) = area;
        let work = if aw > 0 && ah > 0 && x < w && y < h {
            [x, y, aw.min(w - x), ah.min(h - y)]
        } else {
            [0, 0, w, h]
        };
        let window_type = self.intern(b"_NET_WM_WINDOW_TYPE");
        let normal = self.intern(b"_NET_WM_WINDOW_TYPE_NORMAL");
        let splash = self.intern(b"_NET_WM_WINDOW_TYPE_SPLASH");
        let dialog = self.intern(b"_NET_WM_WINDOW_TYPE_DIALOG");
        let utf8 = self.intern(b"UTF8_STRING");
        let title = self.intern(b"_NET_WM_NAME");
        let state = self.intern(b"_NET_WM_STATE");
        let fullscreen = self.intern(b"_NET_WM_STATE_FULLSCREEN");
        let horizontal = self.intern(b"_NET_WM_STATE_MAXIMIZED_HORZ");
        let vertical = self.intern(b"_NET_WM_STATE_MAXIMIZED_VERT");
        let moveresize = self.intern(b"_NET_WM_MOVERESIZE");
        // Some programs only ask for this atom and keep their border if it is missing.
        self.intern(b"_MOTIF_WM_HINTS");
        let mut set = |name: &[u8], kind, values: &[u32]| {
            let atom = self.intern(name);
            self.properties.insert(
                (1, atom),
                Property {
                    kind,
                    format: 32,
                    bytes: values.iter().flat_map(|v| v.to_le_bytes()).collect(),
                },
            );
            atom
        };
        let supported = [
            title,
            state,
            fullscreen,
            horizontal,
            vertical,
            moveresize,
            window_type,
            normal,
            splash,
            dialog,
            set(b"_NET_NUMBER_OF_DESKTOPS", CARDINAL, &[1]),
            set(b"_NET_CURRENT_DESKTOP", CARDINAL, &[0]),
            set(b"_NET_DESKTOP_VIEWPORT", CARDINAL, &[0, 0]),
            set(b"_NET_DESKTOP_GEOMETRY", CARDINAL, &[w, h]),
            set(b"_NET_WORKAREA", CARDINAL, &work),
            set(b"_NET_SUPPORTING_WM_CHECK", WINDOW, &[WM_WINDOW]),
        ];
        set(b"_NET_SUPPORTED", ATOM, &supported);
        // Toolkits ignore the list above unless this window confirms it.
        let check = self.intern(b"_NET_SUPPORTING_WM_CHECK");
        for (atom, kind, format, bytes) in [
            (check, WINDOW, 32, WM_WINDOW.to_le_bytes().to_vec()),
            (title, utf8, 8, b"anyOS".to_vec()),
        ] {
            self.properties.insert((WM_WINDOW, atom), Property { kind, format, bytes });
        }
    }

    /// Prepare a state change without publishing it until the drawable fits.
    pub(super) fn change_wm_state(
        &self, xid: u32, action: u32, flags: [u32; 2],
    ) -> Option<(u32, [bool; 3], Vec<u8>)> {
        let state = self.atom(b"_NET_WM_STATE")?;
        let axes = [
            self.atom(b"_NET_WM_STATE_MAXIMIZED_HORZ")?,
            self.atom(b"_NET_WM_STATE_MAXIMIZED_VERT")?,
            self.atom(b"_NET_WM_STATE_FULLSCREEN")?,
        ];
        if action > 2 || !axes.iter().any(|a| flags.contains(a)) {
            return None;
        }
        let old = self.properties.get(&(xid, state));
        let bytes = match old {
            Some(p) if p.kind == 4 && p.format == 32 => p.bytes.as_slice(),
            None if self.properties.len() < 512 => &[],
            _ => return None,
        };
        let mut values: Vec<_> = bytes.chunks_exact(4).map(|p| id(p, 0)).collect();
        for atom in axes {
            if flags.contains(&atom) {
                let add = action == 1 || (action == 2 && !values.contains(&atom));
                values.retain(|v| *v != atom);
                if add {
                    values.push(atom);
                }
            }
        }
        let total: usize = self.properties.values().map(|p| p.bytes.len()).sum();
        if total - bytes.len() + values.len() * 4 > 2 * 1024 * 1024 {
            return None;
        }
        let updated = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        Some((state, axes.map(|a| values.contains(&a)), updated))
    }

    /// The maximized axes a client set before mapping its window.
    pub(super) fn initial_maximized(&self, xid: u32) -> Option<(u32, [bool; 3], Vec<u8>)> {
        let state = self.atom(b"_NET_WM_STATE")?;
        let p = self.properties.get(&(xid, state)).filter(|p| p.kind == 4 && p.format == 32)?;
        let has = |name| self.atom(name)
            .is_some_and(|atom| p.bytes.chunks_exact(4).any(|v| id(v, 0) == atom));
        let axes = [
            has(b"_NET_WM_STATE_MAXIMIZED_HORZ".as_slice()),
            has(b"_NET_WM_STATE_MAXIMIZED_VERT"),
            has(b"_NET_WM_STATE_FULLSCREEN"),
        ];
        ((axes[0] || axes[1]) && !axes[2]).then(|| (state, axes, p.bytes.clone()))
    }

    pub(super) fn fullscreen(&self, xid: u32) -> bool {
        let Some(atom) = self.atom(b"_NET_WM_STATE_FULLSCREEN") else { return false };
        let Some(state) = self.atom(b"_NET_WM_STATE") else { return false };
        self.properties.get(&(xid, state)).is_some_and(|p| {
            p.kind == 4 && p.format == 32 && p.bytes.chunks_exact(4).any(|a| id(a, 0) == atom)
        })
    }

    /// The value of a property with 32-bit items
    pub(super) fn property(&self, xid: u32, atom: u32) -> Option<&[u8]> {
        self.properties.get(&(xid, atom)).filter(|p| p.format == 32).map(|p| p.bytes.as_slice())
    }

    /// Take a property away, with its type.
    pub(super) fn take(&mut self, xid: u32, atom: u32) -> Option<(u32, Vec<u8>)> {
        self.properties.remove(&(xid, atom)).map(|p| (p.kind, p.bytes))
    }

    /// Set a property for a program. False if it has too many already.
    pub(super) fn put(&mut self, xid: u32, atom: u32, kind: u32, format: u8, bytes: Vec<u8>) -> bool {
        let total: usize = self.properties.values().map(|p| p.bytes.len()).sum();
        let fits = self.properties.len() < 512 && total + bytes.len() <= 2 * 1024 * 1024;
        if fits {
            self.properties.insert((xid, atom), Property { kind, format, bytes });
        }
        fits
    }

    pub(super) fn publish_state(&mut self, xid: u32, atom: u32, bytes: Vec<u8>) {
        self.properties.insert((xid, atom), Property { kind: 4, format: 32, bytes });
    }

    pub(super) fn atom(&self, name: &[u8]) -> Option<u32> {
        PREDEFINED
            .iter()
            .copied()
            .chain(self.atoms.borrow().iter().map(Vec::as_slice))
            // Atom zero means None. An explicitly empty name can have a real atom.
            .enumerate()
            .skip(1)
            .find_map(|(i, n)| (n == name).then_some(i as u32))
    }

    pub(super) fn name(&self, atom: u32) -> Option<Vec<u8>> {
        PREDEFINED
            .get(atom as usize)
            .map(|name| name.to_vec())
            .or_else(|| {
                self.atoms
                    .borrow()
                    .get((atom as usize).checked_sub(PREDEFINED.len())?)
                    .cloned()
            })
    }

    pub(super) fn delete_protocol(&self, window: u32) -> Option<(u32, u32)> {
        let protocols = self.atom(b"WM_PROTOCOLS")?;
        let delete = self.atom(b"WM_DELETE_WINDOW")?;
        let list = self.properties.get(&(window, protocols))?;
        (list.format == 32 && list.bytes.chunks_exact(4).any(|p| id(p, 0) == delete))
            .then_some((protocols, delete))
    }

    /// Managed windows can request client-side decorations while still
    /// taking keyboard focus. Explicit Motif decoration flags take priority.
    pub(super) fn borderless(&self, window: u32) -> bool {
        if let Some(atom) = self.atom(b"_MOTIF_WM_HINTS") {
            if let Some(p) = self.properties.get(&(window, atom)) {
                if p.kind == atom && p.format == 32 && p.bytes.len() >= 20
                    && id(&p.bytes, 0) & 2 != 0
                {
                    return id(&p.bytes, 8) == 0;
                }
            }
        }
        self.is_splash(window)
    }

    /// Transient windows without an explicit EWMH type default to dialog.
    /// Menus, splashes and fullscreen normal windows retain their geometry.
    fn is_dialog(&self, window: u32) -> bool {
        if let Some(p) = self.atom(b"_NET_WM_WINDOW_TYPE")
            .and_then(|kind| self.properties.get(&(window, kind)))
        {
            return p.kind == 4 && p.format == 32 && p.bytes.len() >= 4
                && self.atom(b"_NET_WM_WINDOW_TYPE_DIALOG") == Some(id(&p.bytes, 0));
        }
        self.transient_for(window).is_some()
    }

    /// The window that a dialog belongs to, as its program names it.
    pub(super) fn transient_for(&self, window: u32) -> Option<u32> {
        self.atom(b"WM_TRANSIENT_FOR")
            .and_then(|kind| self.properties.get(&(window, kind)))
            .filter(|p| p.kind == 33 && p.format == 32 && p.bytes.len() == 4)
            .map(|p| id(&p.bytes, 0))
            .filter(|owner| *owner != 0)
    }

    pub(super) fn fit_dialog(
        &self, window: u32, size: (u32, u32), area: (u32, u32), title: u32,
    ) -> (u32, u32) {
        if area.0 == 0 || area.1 == 0 || !self.is_dialog(window) {
            return size;
        }
        let chrome = if self.borderless(window) { 0 } else { title };
        (size.0.min(area.0), size.1.min(area.1.saturating_sub(chrome).max(1)))
    }

    pub(super) fn is_splash(&self, window: u32) -> bool {
        self.has_type(window, b"_NET_WM_WINDOW_TYPE_SPLASH")
    }

    /// The background of a desktop, as a file manager draws it
    pub(super) fn is_background(&self, window: u32) -> bool {
        self.has_type(window, b"_NET_WM_WINDOW_TYPE_DESKTOP")
    }

    fn has_type(&self, window: u32, name: &[u8]) -> bool {
        let Some(kind) = self.atom(b"_NET_WM_WINDOW_TYPE") else { return false };
        let Some(p) = self.properties.get(&(window, kind)) else { return false };
        p.kind == 4 && p.format == 32 && p.bytes.len() >= 4
            && self.atom(name) == Some(id(&p.bytes, 0))
    }

    pub(super) fn title_property(&self, atom: u32) -> bool {
        matches!(atom, 39 | 67) || self.atom(b"_NET_WM_NAME") == Some(atom)
    }

    pub(super) fn title(&self, window: u32) -> Option<&[u8]> {
        // ICCCM WM_CLASS holds instance and class, each terminated by NUL.
        // Prefer the application class over a per-process instance name.
        let text = |atom| self.properties.get(&(window, atom))
            .filter(|p| p.format == 8).map(|p| p.bytes.as_slice());
        let useful = |s: &&[u8]| s.iter().any(|b| !b.is_ascii_whitespace() && !b.is_ascii_control());
        let first = |atom| text(atom)?.split(|&c| c == 0).next().filter(useful);
        self.atom(b"_NET_WM_NAME").and_then(first)
            .or_else(|| first(39))
            .or_else(|| {
                // Some SDL versions inherit the dynamic loader as WM_CLASS.
                text(67)?.split(|&c| c == 0).nth(1).filter(useful)
                    .or_else(|| first(67))
                    .filter(|s| !s.starts_with(b"ld-linux-") && !s.starts_with(b"ld-musl-"))
            })
    }

    pub(super) fn caption(&self, window: u32, fallback: &str) -> String {
        let bytes = self.title(window).unwrap_or(fallback.as_bytes());
        // WM_NAME can be Latin-1. Bound the native caption without splitting
        // UTF-8 code points or forwarding embedded control characters.
        let truncated = bytes.len() > 255;
        let bytes = &bytes[..bytes.len().min(255)];
        let valid = match core::str::from_utf8(bytes) {
            Ok(text) => text,
            Err(e) if truncated && e.error_len().is_none() => {
                core::str::from_utf8(&bytes[..e.valid_up_to()]).unwrap_or("")
            }
            Err(_) => return bytes.iter().copied().map(char::from)
                .filter(|c| !c.is_control()).take(127).collect(),
        };
        valid.chars().filter(|c| !c.is_control()).collect()
    }

    /// _NET_WM_ICON is a sequence of CARDINAL width, height and ARGB
    /// words. Keep the highest-resolution usable entry without copying
    /// the property. Clients can supply several sizes in any order.
    pub(super) fn window_icon(&self, window: u32, limit: u32) -> Option<(u32, u32, &[u8])> {
        let atom = self.atom(b"_NET_WM_ICON")?;
        let prop = self.properties.get(&(window, atom))?;
        if prop.kind != 6 || prop.format != 32 {
            return None;
        }
        let mut bytes = prop.bytes.as_slice();
        let mut best = None;
        let mut area = 0;
        while !bytes.is_empty() {
            let header = bytes.get(..8)?;
            let (w, h) = (id(header, 0), id(header, 4));
            let size = w.checked_mul(h)?;
            if size == 0 {
                return None;
            }
            let end = 8usize.checked_add((size as usize).checked_mul(4)?)?;
            let pixels = bytes.get(8..end)?;
            if w <= limit && h <= limit && size > area && pixels.chunks_exact(4).any(|p| p[3] != 0)
            {
                best = Some((w, h, pixels));
                area = size;
            }
            bytes = &bytes[end..];
        }
        best
    }

    // DestroyWindow also retires properties on descendants. Keep root
    // properties and data on other live windows attached to the display.
    pub(super) fn retire_properties(&mut self, valid: impl Fn(u32) -> bool) {
        self.properties.retain(|&(window, _), _| valid(window));
    }

    pub(super) fn change(&mut self, b: &[u8]) -> core::result::Result<(), (u8, u32)> {
        let key = (id(b, 4), id(b, 8));
        let kind = id(b, 12);
        let format = b[16];
        if !matches!(format, 8 | 16 | 32) {
            return Err((2, format as u32)); // BadValue
        }
        if b[1] > 2 {
            return Err((2, b[1] as u32));
        }
        let bytes = (id(b, 20) as usize)
            .checked_mul(format as usize / 8)
            .ok_or((16, 0))?;
        let data = b.get(24..24 + bytes).ok_or((16, 0))?; // BadLength
        let old = self.properties.get(&key);
        let keep = b[1] != 0 && old.is_some();
        if keep && old.is_some_and(|p| p.kind != kind || p.format != format) {
            return Err((8, 0)); // BadMatch
        }
        if old.is_none() && self.properties.len() >= 512 {
            return Err((11, 0)); // BadAlloc
        }
        let total: usize = self.properties.values().map(|p| p.bytes.len()).sum();
        let cleared = if keep {
            0
        } else {
            old.map_or(0, |p| p.bytes.len())
        };
        if total - cleared + bytes > 2 * 1024 * 1024 {
            return Err((11, 0)); // BadAlloc
        }
        let value = self.properties.entry(key).or_insert(Property {
            kind,
            format,
            bytes: Vec::new(),
        });
        if !keep {
            value.kind = kind;
            value.format = format;
            value.bytes.clear();
        }
        if b[1] == 1 {
            value.bytes.splice(..0, data.iter().copied());
        } else {
            value.bytes.extend_from_slice(data);
        }
        Ok(())
    }

    fn read(&mut self, seq: u16, b: &[u8]) -> Result<Vec<u8>> {
        let key = (id(b, 4), id(b, 8));
        let Some(p) = self.properties.get(&key) else {
            return Ok(reply(seq, 0));
        };
        let wanted = id(b, 12);
        let matching = wanted == 0 || p.kind == wanted;
        let offset = if matching { 4 * id(b, 16) as usize } else { 0 };
        let rest = p.bytes.get(offset..).ok_or("invalid property offset")?;
        let n = if matching {
            rest.len().min(id(b, 20) as usize * 4)
        } else {
            0
        };
        let mut out = reply(seq, n);
        out[1] = p.format;
        put32(&mut out, 8, p.kind);
        put32(&mut out, 12, (rest.len() - n) as u32);
        put32(&mut out, 16, (n / (p.format as usize / 8)) as u32);
        out[32..32 + n].copy_from_slice(&rest[..n]);
        if matching && b[1] != 0 && rest.len() == n {
            self.properties.remove(&key);
        }
        Ok(out)
    }

    pub(super) fn handle(&mut self, seq: u16, b: &[u8]) -> Result<Option<Vec<u8>>> {
        match b[0] {
            16 if b.len() >= 8 => {
                let name = b.get(8..8 + word(b, 4) as usize).ok_or("short atom name")?;
                let atom = self.client_atom(name, b[1] != 0).ok_or("atom storage exhausted")?;
                let mut out = reply(seq, 0);
                put32(&mut out, 8, atom);
                Ok(Some(out))
            }
            17 if b.len() == 8 => {
                let name = self.name(id(b, 4)).ok_or("unknown atom")?;
                let mut out = reply(seq, name.len());
                put16(&mut out, 8, name.len() as u16);
                out[32..32 + name.len()].copy_from_slice(&name);
                Ok(Some(out))
            }
            18 if b.len() >= 24 => {
                match self.change(b) {
                    Ok(()) => Ok(None),
                    Err((code, value)) => Ok(Some(error(seq, code, b[0], value).to_vec())),
                }
            }
            19 if b.len() == 12 => {
                self.properties.remove(&(id(b, 4), id(b, 8)));
                Ok(None)
            }
            20 if b.len() == 24 => Ok(Some(self.read(seq, b)?)),
            21 if b.len() == 8 => {
                let win = id(b, 4);
                let keys: Vec<u32> = self
                    .properties
                    .keys()
                    .filter_map(|&(w, atom)| (w == win).then_some(atom))
                    .collect();
                let mut out = reply(seq, 4 * keys.len());
                put16(&mut out, 8, keys.len() as u16);
                for (n, key) in keys.into_iter().enumerate() {
                    put32(&mut out, 32 + n * 4, key);
                }
                Ok(Some(out))
            }
            44 if b.len() == 4 => {
                let mut out = reply(seq, 8);
                out[8..40].copy_from_slice(&self.keys);
                Ok(Some(out))
            }
            // The desktop supplies its native pointer. Retain the X11 cursor
            // resources for their full lifetime even when shape selection is
            // unavailable on the host window.
            45 => {
                if b.len() < 12 || b.len() != 12 + (word(b, 8) as usize).next_multiple_of(4) {
                    return Ok(Some(error(seq, 16, 45, 0).to_vec()));
                }
                let font = id(b, 4);
                let pattern = &b[12..12 + word(b, 8) as usize];
                if self.cursor_fonts.contains(&font) || self.text_fonts.contains_key(&font) {
                    return Ok(Some(error(seq, 14, 45, font).to_vec()));
                }
                if pattern == b"cursor" {
                    if self.cursor_fonts.len() >= 64 { return Ok(Some(error(seq, 11, 45, font).to_vec())); }
                    self.cursor_fonts.insert(font);
                } else if let Some(face) = fonts::resolve(pattern) {
                    if self.text_fonts.len() >= 256 { return Ok(Some(error(seq, 11, 45, font).to_vec())); }
                    self.text_fonts.insert(font, face);
                } else {
                    return Ok(Some(error(seq, 15, 45, 0).to_vec()));
                }
                Ok(None)
            }
            46 if b.len() == 8 => {
                let font = id(b, 4);
                if self.cursor_fonts.remove(&font) || self.text_fonts.remove(&font).is_some() {
                    Ok(None)
                } else {
                    Ok(Some(error(seq, 7, 46, font).to_vec()))
                }
            }
            49 | 50 => Ok(Some(fonts::list(self, seq, b))),
            // CreateGlyphCursor accepts any open core font. Xterm uses
            // glyphs from its text face when changing the input cursor.
            94 if b.len() == 32 => {
                let font = |f| self.cursor_fonts.contains(&f) || self.text_fonts.contains_key(&f);
                let (src, mask) = (id(b, 8), id(b, 12));
                if !font(src) || (mask != 0 && !font(mask)) {
                    return Ok(Some(error(seq, 7, 94, if !font(src) { src } else { mask }).to_vec()));
                }
                self.create_cursor(id(b, 4), None)?;
                Ok(None)
            }
            95 if b.len() == 8 => {
                let cursor = id(b, 4);
                Ok(self.cursors.remove(&cursor).is_none()
                    .then(|| error(seq, 6, 95, cursor).to_vec()))
            }
            94 | 95 => Ok(Some(error(seq, 16, b[0], 0).to_vec())),
            // RecolorCursor changes RGB only. The native pointer has no
            // color override, and recoloring cannot change the cursor mask.
            96 if b.len() != 20 => Ok(Some(error(seq, 16, 96, 0).to_vec())),
            96 if self.cursors.contains_key(&id(b, 4)) => Ok(None),
            96 => Ok(Some(error(seq, 6, 96, id(b, 4)).to_vec())),
            // TrueColor visuals share immutable RGB ramps, but colormaps
            // from different visual depths cannot be interchanged.
            78 if b.len() == 16 && (b[1] != 0 || !matches!(id(b, 12), super::VISUAL | ARGB_VISUAL)) => {
                let code = if b[1] > 1 { 2 } else { 8 };
                Ok(Some(error(seq, code, b[0], b[1] as u32).to_vec()))
            }
            80 if b.len() == 12 && !self.has_colormap(id(b, 8)) => {
                Ok(Some(error(seq, 12, b[0], id(b, 8)).to_vec()))
            }
            78 | 80 if b.len() == if b[0] == 78 { 16 } else { 12 } => {
                let xid = id(b, 4);
                if xid <= super::VISUAL || xid == ARGB_VISUAL || self.has_colormap(xid) {
                    return Ok(Some(error(seq, 14, b[0], xid).to_vec()));
                }
                if self.colormaps.len() >= 1024 {
                    return Ok(Some(error(seq, 11, b[0], xid).to_vec()));
                }
                let visual = if b[0] == 78 {
                    id(b, 12)
                } else {
                    self.colormap_visual(id(b, 8)).unwrap()
                };
                self.colormaps.insert(xid, visual);
                Ok(None)
            }
            85 | 92 if b.len() < 12 || b.len() != 12 + (word(b, 8) as usize).next_multiple_of(4) => {
                Ok(Some(error(seq, 16, b[0], 0).to_vec()))
            }
            79 | 81 | 82 | 84 | 85 | 88 | 91 | 92 if b.len() >= 8 && !self.has_colormap(id(b, 4)) => {
                Ok(Some(error(seq, 12, b[0], id(b, 4)).to_vec()))
            }
            79 | 82 if b.len() == 8 => {
                let xid = id(b, 4);
                if b[0] == 79 {
                    self.colormaps.remove(&xid);
                }
                if self.installed == Some(xid) {
                    self.installed = None;
                }
                Ok(None)
            }
            81 if b.len() == 8 => {
                self.installed = Some(id(b, 4));
                Ok(None)
            }
            83 if b.len() == 8 => {
                let mut out = reply(seq, 4);
                put16(&mut out, 8, 1);
                put32(&mut out, 32, self.installed_colormap());
                Ok(Some(out))
            }
            84 if b.len() == 16 => {
                let mut out = reply(seq, 0);
                let mut pixel = 0u32;
                for i in [8, 10, 12] {
                    let channel = word(b, i) >> 8;
                    put16(&mut out, i, channel * 257);
                    pixel = (pixel << 8) | channel as u32;
                }
                put32(&mut out, 16, pixel);
                Ok(Some(out))
            }
            // AllocNamedColor and LookupColor report both exact values and
            // the 8-bit TrueColor visual. Only the former returns a pixel.
            85 | 92 => {
                let Some(rgb) = colors::resolve(&b[12..12 + word(b, 8) as usize]) else {
                    return Ok(Some(error(seq, 15, b[0], 0).to_vec()));
                };
                let mut out = reply(seq, 0);
                let start = if b[0] == 85 { 12 } else { 8 };
                let mut pixel = 0u32;
                for (i, exact) in rgb.into_iter().enumerate() {
                    let channel = exact >> 8;
                    put16(&mut out, start + 2 * i, exact);
                    put16(&mut out, start + 6 + 2 * i, channel * 257);
                    pixel = (pixel << 8) | channel as u32;
                }
                if b[0] == 85 {
                    put32(&mut out, 8, pixel);
                }
                Ok(Some(out))
            }
            // TrueColor visuals have immutable, shared color ramps.
            88 if b.len() >= 12 => Ok(None),
            91 if b.len() >= 8 => {
                let n = (b.len() - 8) / 4;
                let mut out = reply(seq, 8 * n);
                put16(&mut out, 8, n as u16);
                for i in 0..n {
                    let pixel = id(b, 8 + 4 * i);
                    for (j, shift) in [16, 8, 0].into_iter().enumerate() {
                        put16(
                            &mut out,
                            32 + 8 * i + 2 * j,
                            ((pixel >> shift) & 255) as u16 * 257,
                        );
                    }
                }
                Ok(Some(out))
            }
            97 if b.len() == 12 => {
                let mut out = reply(seq, 0);
                out[8..12].copy_from_slice(&b[8..12]);
                Ok(Some(out))
            }
            101 if b.len() == 8 => {
                // Two groups of two symbols, then the third and fourth level.
                let mut out = reply(seq, 24 * b[5] as usize);
                out[1] = 6;
                for i in 0..b[5] as usize {
                    let [a, b, c, d] = keysyms(b[4] as usize + i);
                    for (j, sym) in [a, b, a, b, c, d].into_iter().enumerate() {
                        put32(&mut out, 32 + 24 * i + 4 * j, sym);
                    }
                }
                Ok(Some(out))
            }
            102 | 103 => Ok(self.keyboard.borrow_mut().request(seq, b)),
            107 | 108 | 115 => Ok(self.saver.borrow_mut().request(seq, b)),
            105 | 106 => Ok(self.pointer_control.borrow_mut().request(seq, b)),
            // Bell carries a signed percentage adjustment. The virtual
            // keyboard is silent, but clients still expect X11 validation.
            104 => {
                if b.len() != 4 {
                    return Ok(Some(error(seq, 16, b[0], 0).to_vec()));
                }
                let percent = b[1] as i8;
                if !(-100..=100).contains(&percent) {
                    return Ok(Some(error(seq, 2, b[0], percent as u32).to_vec()));
                }
                Ok(None)
            }
            112 => {
                if b.len() != 4 {
                    return Ok(Some(error(seq, 16, b[0], 0).to_vec()));
                }
                if b[1] > 2 {
                    return Ok(Some(error(seq, 2, b[0], b[1] as u32).to_vec()));
                }
                self.close_down = b[1];
                Ok(None)
            }
            119 if b.len() == 4 => {
                let mut out = reply(seq, 16);
                out[1] = 2;
                out[32..40].copy_from_slice(&[50, 62, 66, 0, 37, 105, 64, 108]);
                out[46] = LEVEL3;
                Ok(Some(out))
            }
            _ => Err("invalid X11 property or key request"),
        }
    }
}

const ASCII_KEYS: &[(usize, &[u8], &[u8])] = &[
    (10, b"1234567890-=", b"!@#$%^&*()_+"),
    (24, b"qwertyuiop[]", b"QWERTYUIOP{}"),
    (38, b"asdfghjkl;'`", b"ASDFGHJKL:\"~"),
    (51, b"\\zxcvbnm,./", b"|ZXCVBNM<>?"),
];

/// The key that selects the third level, AltGr on most keyboards.
pub(super) const LEVEL3: u8 = 92;
/// Other characters of the desktop's keyboard layouts besides Latin-1 letters.
const EXTRA: [(u32, u32); 15] = [
    (0x105, 0x104), (0x107, 0x106), (0x119, 0x118), (0x142, 0x141),
    (0x144, 0x143), (0x15b, 0x15a), (0x17a, 0x179), (0x17c, 0x17b),
    (0x20ac, 0xa2), (0xa7, 0xa3), (0xb0, 0xa6), (0xb2, 0xa8),
    (0xb3, 0xb4), (0xb5, 0xa1), (0xbf, 0xab),
];

/// Characters on the third and fourth level of a character key.
fn extra(slot: usize) -> (u32, u32) {
    match slot {
        31 => (0xdf, 0xff),
        0..=30 => (0xe0 + slot as u32, 0xc0 + slot as u32),
        _ => EXTRA[slot - 32],
    }
}

/// Key code and modifiers that produce a character. anyUI supplies it after
/// applying the desktop layout. Translate it back through the same keymap
/// returned by GetKeyboardMapping.
pub(super) fn character_key(ch: u32) -> Option<(u8, u16)> {
    if let Some((code, shift)) = ascii_key(ch) {
        return Some((code, shift as u16));
    }
    if ch < 0xa0 { return None; }
    let codes = ASCII_KEYS.iter().flat_map(|&(base, keys, _)| base..base + keys.len());
    codes.enumerate().find_map(|(slot, code)| {
        let (plain, shifted) = extra(slot);
        let state = if ch == plain { 0x80 } else if ch == shifted { 0x81 } else { return None };
        Some((code as u8, state))
    })
}

fn ascii_key(ch: u32) -> Option<(u8, bool)> {
    let ch = u8::try_from(ch).ok()?;
    for &(base, plain, shifted) in ASCII_KEYS {
        for (keys, shift) in [(plain, false), (shifted, true)] {
            if let Some(i) = keys.iter().position(|&v| v == ch) {
                return Some(((base + i) as u8, shift));
            }
        }
    }
    None
}

pub(super) fn modifier_mask(code: u8) -> u16 {
    match code {
        50 | 62 => 1,
        37 | 105 => 4,
        64 | 108 => 8,
        LEVEL3 => 0x80,
        _ => 0,
    }
}

/// Symbols of the four levels, 0 where a key has none.
fn keysyms(code: usize) -> [u32; 4] {
    let mut slot = 0;
    for &(base, lo, hi) in ASCII_KEYS {
        if (base..base + lo.len()).contains(&code) {
            let i = code - base;
            let (third, fourth) = extra(slot + i);
            // Characters above Latin-1 have a symbol of their own range.
            let symbol = |ch| match ch { 0x20ac => ch, 0x100.. => 0x0100_0000 | ch, _ => ch };
            return [lo[i] as u32, hi[i] as u32, symbol(third), symbol(fourth)];
        }
        slot += lo.len();
    }
    let sym = match code {
        9 => 0xff1b,
        22 => 0xff08,
        23 => 0xff09,
        36 => 0xff0d,
        37 => 0xffe3,
        50 => 0xffe1,
        62 => 0xffe2,
        64 => 0xffe9,
        65 => 32,
        66 => 0xffe5,
        67..=76 => 0xffbe + (code as u32 - 67),
        92 => 0xfe03,
        95 => 0xffc8,
        96 => 0xffc9,
        105 => 0xffe4,
        108 => 0xffea,
        110 => 0xff50,
        111 => 0xff52,
        112 => 0xff55,
        113 => 0xff51,
        114 => 0xff53,
        115 => 0xff57,
        116 => 0xff54,
        117 => 0xff56,
        119 => 0xffff,
        _ => 0,
    };
    [sym, 0, 0, 0]
}

/// Borderless, managed X11 windows bypass the compositor's decorated
/// work-area clamp. Keep the existing auto-centering on each axis unless
/// it would place content under a desktop bar. A popup never uses this.
pub(super) fn work_origin(
    (w, h): (u32, u32),
    (sw, sh): (u32, u32),
    (left, top, aw, ah): (u32, u32, u32, u32),
) -> (i32, i32) {
    let axis = |size: u32, start: u32, available: u32, centered: u32| {
        if available == 0 { return -1; }
        let last = start.saturating_add(available.saturating_sub(size));
        if (start..=last).contains(&centered) {
            -1 // leave this axis to the compositor
        } else {
            (start + available.saturating_sub(size) / 2) as i32
        }
    };
    (axis(w, left, aw, sw.saturating_sub(w) / 2),
     axis(h, top, ah, top + sh.saturating_sub(top).saturating_sub(h).div_ceil(2)))
}

/// A managed client can recenter itself after MapWindow, bypassing the
/// initial compositor placement. Keep an on-screen frame in the work area.
/// Leave intentionally off-screen or secondary-monitor coordinates alone.
pub(super) fn work_position(
    (x, y): (i32, i32),
    (w, h): (u32, u32),
    (sw, sh): (u32, u32),
    (left, top, aw, ah): (u32, u32, u32, u32),
) -> (i32, i32) {
    if x < 0 || y < 0 || x as u32 >= sw || y as u32 >= sh || aw == 0 || ah == 0 {
        return (x, y);
    }
    let axis = |pos: i32, size: u32, start: u32, span: u32| {
        (pos as u32).clamp(start, start.saturating_add(span.saturating_sub(size))) as i32
    };
    (axis(x, w, left, aw), axis(y, h, top, ah))
}

/// Keep the client drawable intact. Only scale the native canvas
/// when its original dimensions exceed the available desktop.
pub(super) fn fit_canvas(size: (u32, u32), area: (u32, u32)) -> (u32, u32) {
    let (w, h) = size;
    let (aw, ah) = area;
    if aw == 0 || ah == 0 || (w <= aw && h <= ah) {
        return size;
    }
    let scale = |v: u32, limit: u32, original: u32| {
        ((v as u64 * limit as u64 + original as u64 / 2) / original as u64).max(1) as u32
    };
    if w as u64 * ah as u64 >= h as u64 * aw as u64 {
        (aw, scale(h, aw, w))
    } else {
        (scale(w, ah, h), ah)
    }
}

/// Sample pixel centres on the reduced canvas. Nearest-neighbour sampling
/// drops thin glyph strokes when an oversized client is only slightly shrunk.
pub(super) fn downsample(
    src: &[u32],
    (w, h): (u32, u32),
    dst: &mut Vec<u32>,
    (cw, ch): (u32, u32),
) -> bool {
    if cw == 0 || ch == 0 || cw > w || ch > h || w as u64 * h as u64 != src.len() as u64 {
        return false;
    }
    let count = cw as usize * ch as usize;
    if dst.try_reserve(count.saturating_sub(dst.len())).is_err() {
        return false;
    }
    dst.resize(count, 0);
    // Interpolate two non-adjacent channels at a time with eight fraction bits.
    fn mix(a: u32, b: u32, t: u32) -> u32 {
        const MASK: u32 = 0xff00ff;
        let pair = |x: u32, y: u32| {
            (((x & MASK) * (256 - t) + (y & MASK) * t + 0x800080) >> 8) & MASK
        };
        pair(a, b) | (pair(a >> 8, b >> 8) << 8)
    }
    let dx = ((w as u64) << 24) / cw as u64;
    let dy = ((h as u64) << 24) / ch as u64;
    let mut y = (dy - (1 << 24)) / 2;
    for row in dst.chunks_exact_mut(cw as usize) {
        let i = (y >> 24) as usize * w as usize;
        let j = (i + w as usize).min(src.len() - w as usize);
        let mut x = (dx - (1 << 24)) / 2;
        for pixel in row {
            let a = (x >> 24) as usize;
            let b = (a + 1).min(w as usize - 1);
            let fx = (x >> 16) as u32 & 255;
            *pixel = mix(
                mix(src[i + a], src[i + b], fx),
                mix(src[j + a], src[j + b], fx),
                (y >> 16) as u32 & 255,
            );
            x += dx;
        }
        y += dy;
    }
    true
}

/// A ZPixmap may include extra columns from the client's aligned row pitch.
/// Presenting every strip would copy a full window for each partial update.
/// A small update or the strip covering the last row flushes immediately.
pub fn image_strip(request: &[u8], width: u16, height: u16) -> bool {
    request.len() >= 65536 && request[1] == 2 && coord(request, 16) == 0
        && word(request, 12) >= width
        && coord(request, 18) + i32::from(word(request, 14)) < i32::from(height)
}
