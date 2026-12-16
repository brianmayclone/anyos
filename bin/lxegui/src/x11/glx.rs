// SPDX-License-Identifier: MIT
//! GLX wire subset for direct Mesa clients. Mesa creates the GL context
//! locally and presents via XPutImage. A second path handles a subset
//! of legacy indirect GL commands in the anyOS graphics driver.
use super::{
    drawable::Drawables,
    protocol::{error, id, put16, put32, reply, word, RESOURCE_MASK},
    VISUAL,
};
use alloc::{collections::BTreeMap, vec::Vec};

pub(super) const OPCODE: u8 = 150;
const EVENT: u8 = 90;
const ERROR: u8 = 160;
const BAD_CONTEXT: u8 = ERROR;
const BAD_DRAWABLE: u8 = ERROR + 2;
const BAD_FB: u8 = ERROR + 9;
const CONFIG: u32 = 0x40;
const FB_ID: u32 = 0x8013;
const VISUAL_ID: u32 = 0x800b;
const SCREEN: u32 = 0x800c;
const RGBA_TYPE: u32 = 0x8014;
const RENDER_TYPE: u32 = 0x8011;
const EXTENSIONS:&[u8]=b"GLX_ARB_create_context GLX_ARB_create_context_profile GLX_EXT_create_context_es_profile GLX_EXT_create_context_es2_profile GLX_EXT_visual_info GLX_EXT_visual_rating";
const MAX_RESOURCES: usize = 256;

pub(super) fn query(seq: u16, b: &[u8]) -> Vec<u8> {
    if b[0] == 99 && b.len() == 4 {
        let mut out = reply(seq, 4);
        out[1] = 1;
        out[32..36].copy_from_slice(b"\x03GLX");
        return out;
    }
    if b[0] != 98 || b.len() < 8 || b.len() != 8 + (word(b, 4) as usize).div_ceil(4) * 4 {
        return error(seq, 16, b[0], 0).to_vec();
    }
    let mut out = reply(seq, 0);
    if &b[8..8 + word(b, 4) as usize] == b"GLX" {
        out[8..12].copy_from_slice(&[1, OPCODE, EVENT, ERROR]);
    }
    out
}

fn string(seq: u16, text: &[u8]) -> Vec<u8> {
    let mut out = reply(seq, text.len() + 1);
    put32(&mut out, 12, text.len() as u32 + 1);
    out[32..32 + text.len()].copy_from_slice(text);
    out
}

fn pairs(seq: u16, attrs: &[(u32, u32)]) -> Vec<u8> {
    let mut out = reply(seq, attrs.len() * 8);
    put32(&mut out, 8, attrs.len() as u32);
    for (p, &(k, v)) in out[32..].chunks_exact_mut(8).zip(attrs) {
        put32(p, 0, k);
        put32(p, 4, v);
    }
    out
}

fn configs(seq: u16, legacy: bool) -> Vec<u8> {
    // TrueColor BGRA8, double buffering, depth24/stencil8. X11 stores
    // 24 meaningful color bits per pixel and ignores the alpha byte.
    if legacy {
        // Fixed core layout followed by the optional token/value pairs.
        let values = [
            VISUAL, 4, 1, 8, 8, 8, 8, 0, 0, 0, 0, 1, 0, 32, 24, 8, 0, 0, 0x20, 0x8000, 0x23, 0x8000,
        ];
        let mut out = reply(seq, 4 * values.len());
        put32(&mut out, 8, 1);
        put32(&mut out, 12, values.len() as u32);
        for (i, v) in values.into_iter().enumerate() {
            put32(&mut out, 32 + 4 * i, v);
        }
        out
    } else {
        let attrs = [
            (VISUAL_ID, VISUAL),
            (FB_ID, CONFIG),
            (0x22, 0x8002), // GLX_TRUE_COLOR
            (0x8012, 1),
            (0x8010, 5), // X_RENDERABLE, WINDOW_BIT | PBUFFER_BIT
            (RENDER_TYPE, 1),
            (2, 32),
            (3, 0),
            (5, 1),
            (6, 0),
            (7, 0),
            (8, 8),
            (9, 8),
            (10, 8),
            (11, 8),
            (12, 24),
            (13, 8),
            (14, 0),
            (15, 0),
            (16, 0),
            (17, 0),
            (0x20, 0x8000),
            (0x23, 0x8000), // no caveat, no transparency
            (0x8016, 4096),
            (0x8017, 4096),
            (0x8018, 4096 * 4096),
        ];
        let mut out = pairs(seq, &attrs);
        put32(&mut out, 8, 1);
        put32(&mut out, 12, attrs.len() as u32);
        out
    }
}

#[derive(Default)]
pub(super) struct Glx {
    contexts: BTreeMap<u32, u32>,
    pub(super) indirect: Option<u32>,
    // GLXWindow -> X window or GLXPbuffer -> underlying offscreen pixmap.
    drawables: BTreeMap<u32, u32>,
}

impl Glx {
    fn available(&self, xid: u32, tree: &Drawables) -> bool {
        !self.contexts.contains_key(&xid)
            && !self.drawables.contains_key(&xid)
            && tree.get(xid).is_err()
    }

    pub(super) fn target(&self, xid: u32) -> u32 {
        self.drawables.get(&xid).copied().unwrap_or(xid)
    }

    pub(super) fn handle(
        &mut self,
        seq: u16,
        base: u32,
        b: &[u8],
        tree: &mut Drawables,
        open_indirect: impl FnOnce() -> bool,
    ) -> Option<Vec<u8>> {
        let op = b[1];
        let fail = |code: u8, value: u32| {
            let mut out = error(seq, code, OPCODE, value);
            put16(&mut out, 8, op as u16);
            Some(out.to_vec())
        };
        let alloc_id = |xid: u32| xid & !RESOURCE_MASK == base;
        let has_pairs =
            |start: usize| b.len() >= start && b.len() - start == id(b, start - 4) as usize * 8;
        let screen_offset = match op {
            14 | 18 | 19 | 21 | 27 | 31 => Some(4),
            3 | 24 | 34 => Some(12),
            _ => None,
        };
        if let Some(i) = screen_offset {
            if b.len() < i + 4 {
                return fail(16, 0);
            }
            if id(b, i) != 0 {
                return fail(2, id(b, i));
            }
        }
        let result = match op {
            7 if b.len() == 12 => {
                let mut out = reply(seq, 0);
                put32(&mut out, 8, 1);
                put32(&mut out, 12, 4);
                out
            }
            14 | 21 if b.len() == 8 => configs(seq, op == 14),
            18 if b.len() == 8 => string(seq, EXTENSIONS),
            19 if b.len() == 12 => match id(b, 8) {
                1 => string(seq, b"anyOS"),
                2 => string(seq, b"1.4"),
                3 => string(seq, EXTENSIONS),
                name => return fail(2, name),
            },
            20 if b.len() >= 16 && b.len() - 16 == (id(b, 12) as usize).div_ceil(4) * 4 => {
                return None
            }
            33 | 35 if b.len() >= 24 => {
                let stride = if op == 33 { 8 } else { 12 };
                let padded = |at| (id(b, at) as usize).div_ceil(4) * 4;
                if b.len() - 24 != stride * id(b, 12) as usize + padded(16) + padded(20) {
                    return fail(16, 0);
                }
                return None;
            }
            3 | 24 | 34
                if (op == 3 && b.len() == 24)
                    || (op == 24 && b.len() == 28)
                    || (op == 34 && has_pairs(28)) =>
            {
                let (xid, format) = (id(b, 4), id(b, 8));
                let share_at = if op == 24 { 20 } else { 16 };
                let share = id(b, share_at);
                let direct = b[share_at + 4];
                if direct > 1 {
                    return fail(2, direct as u32);
                }
                if !alloc_id(xid) || !self.available(xid, tree) {
                    return fail(14, xid);
                }
                if self.contexts.len() >= MAX_RESOURCES {
                    return fail(11, xid);
                }
                if op == 3 && format != VISUAL {
                    return fail(8, format);
                }
                if op != 3 && format != CONFIG {
                    return fail(BAD_FB, format);
                }
                if op == 24 && id(b, 16) != RGBA_TYPE {
                    return fail(2, id(b, 16));
                }
                if share != 0 && !self.contexts.contains_key(&share) {
                    return fail(BAD_CONTEXT, share);
                }
                if direct == 0 {
                    if op == 34 || share != 0 || self.indirect.is_some() || !open_indirect() {
                        return fail(2, 0);
                    }
                    self.indirect = Some(xid);
                } else if self.indirect == Some(share) {
                    return fail(8, share);
                }
                self.contexts.insert(xid, share);
                return None;
            }
            4 | 6 | 25 if b.len() == 8 => {
                let xid = id(b, 4);
                let Some(&share) = self.contexts.get(&xid) else {
                    return fail(BAD_CONTEXT, xid);
                };
                if op == 4 {
                    self.contexts.remove(&xid);
                    if self.indirect == Some(xid) {
                        self.indirect = None;
                    }
                    return None;
                }
                if op == 6 {
                    let mut out = reply(seq, 0);
                    out[8] = u8::from(self.indirect != Some(xid));
                    out
                } else {
                    pairs(
                        seq,
                        &[
                            (0x800a, share),
                            (VISUAL_ID, VISUAL),
                            (SCREEN, 0),
                            (FB_ID, CONFIG),
                            (RENDER_TYPE, RGBA_TYPE),
                        ],
                    )
                }
            }
            27 | 31 if has_pairs(if op == 27 { 20 } else { 24 }) => {
                let xid = id(b, if op == 27 { 12 } else { 16 });
                if !alloc_id(xid) || !self.available(xid, tree) {
                    return fail(14, xid);
                }
                if id(b, 8) != CONFIG {
                    return fail(BAD_FB, id(b, 8));
                }
                if self.drawables.len() >= MAX_RESOURCES {
                    return fail(11, xid);
                }
                let target = if op == 31 {
                    let win = id(b, 12);
                    if !tree.get(win).is_ok_and(|s| s.parent != 0) {
                        return fail(3, win);
                    }
                    win
                } else {
                    let mut req = [0; 16];
                    req[0] = 53;
                    req[1] = 24;
                    put32(&mut req, 4, xid);
                    for pair in b[20..].chunks_exact(8) {
                        let at = match id(pair, 0) {
                            0x8041 => 12,
                            0x8040 => 14,
                            0x801b | 0x801c => continue,
                            key => return fail(2, key),
                        };
                        let n = id(pair, 4);
                        if !(1..=4096).contains(&n) {
                            return fail(2, n);
                        }
                        put16(&mut req, at, n as u16);
                    }
                    if tree.create(&req).is_err() {
                        return fail(11, xid);
                    }
                    xid
                };
                self.drawables.insert(xid, target);
                return None;
            }
            28 | 32 if b.len() == 8 => {
                let xid = id(b, 4);
                let pbuffer = op == 28;
                if !self
                    .drawables
                    .get(&xid)
                    .is_some_and(|&target| (target == xid) == pbuffer)
                {
                    return fail(if pbuffer { ERROR + 10 } else { ERROR + 12 }, xid);
                }
                self.drawables.remove(&xid);
                if pbuffer {
                    tree.remove(xid)
                }
                return None;
            }
            29 if b.len() == 8 => {
                let xid = id(b, 4);
                let target = self.drawables.get(&xid).copied().unwrap_or(xid);
                let Ok(surface) = tree.get(target) else {
                    return fail(BAD_DRAWABLE, xid);
                };
                pairs(
                    seq,
                    &[
                        (FB_ID, CONFIG),
                        (0x801d, surface.w as u32),
                        (0x801e, surface.h as u32),
                        (0x801f, 0),
                    ],
                )
            }
            3 | 4 | 6 | 7 | 14 | 18..=21 | 24 | 25 | 27..=29 | 31..=35 => return fail(16, 0),
            _ => return fail(1, 0),
        };
        Some(result)
    }
}
