// SPDX-License-Identifier: MIT
//! Indirect GLX for small fixed-function clients. Only validated numeric
//! commands reach the device. Programs, buffers and shaders are server-owned.
use super::{
    drawable::Drawables,
    glx::{Glx, OPCODE},
    protocol::{error, id, put16, put32, reply, word},
};
use alloc::vec::Vec;

#[path = "indirect/transform.rs"]
mod transform;
use transform::{state_reply, Matrices};

// OpenGL stores the four columns of P * MV consecutively. Keep the W
// coordinate for clipping and perspective-correct color interpolation.
#[path = "indirect/backend.rs"]
mod backend;
pub(super) use backend::{Device, Driver};

const TAG: u32 = 1;
const BACK: u32 = 0x405;
const FRONT: u32 = 0x404;
const GL_TRIANGLES: u32 = 4;
const GL_QUADS: u32 = 7;
const GL_INVALID_ENUM: u32 = 0x500;
const GL_INVALID_VALUE: u32 = 0x501;
const GL_INVALID_OPERATION: u32 = 0x502;

/// The vendor private request of GLX_MESA_copy_sub_buffer.
const COPY_SUB_BUFFER: u32 = 5154;

/// The pixels of each row of a rectangle, whose origin is at the lower left, in
/// an image that starts at the top.
fn part(x: i32, y: i32, w: i32, h: i32, width: u32, height: u32) -> impl Iterator<Item = core::ops::Range<usize>> {
    let clip = |at: i32, len: i32, max: u32| {
        let end = at.saturating_add(len.max(0)).clamp(0, max as i32) as usize;
        (at.clamp(0, max as i32) as usize).min(end)..end
    };
    let (across, up) = (clip(x, w, width), clip(y, h, height));
    let (width, height) = (width as usize, height as usize);
    up.map(move |row| {
        let start = (height - 1 - row) * width;
        start + across.start..start + across.end
    })
}

pub(super) fn handles(op: u8) -> bool {
    matches!(
        op,
        1 | 5 | 8 | 9 | 11 | 16 | 26 | 108..=112 | 114..=117 | 129 | 142
    )
}

pub(super) struct Renderer {
    device: alloc::boxed::Box<dyn Device>,
    name: alloc::string::String,
    drawable: u32,
    w: u32,
    h: u32,
    viewport: [u32; 4],
    matrices: Matrices,
    quad_indices: Vec<u16>,
    colors: [f32; 4],
    clear: [f32; 4],
    vertices: Vec<[f32; 8]>,
    primitive: Option<u32>,
    err: u32,
    read_buffer: u32,
    pixels: Vec<u32>,
    valid: bool,
}

impl Renderer {
    pub fn open(fallback: impl FnOnce() -> Option<Driver>) -> Option<Self> {
        // Only publish contexts from devices that can actually return pixels.
        let (device, name) = backend::hardware()
            .filter(backend::probe)
            .or_else(|| fallback().filter(backend::probe))?;
        let r = Self {
            device,
            name,
            drawable: 0,
            w: 4,
            h: 4,
            viewport: [0; 4],
            matrices: Matrices::default(),
            quad_indices: Vec::new(),
            colors: [1.; 4],
            clear: [0.; 4],
            vertices: Vec::new(),
            primitive: None,
            err: 0,
            read_buffer: BACK,
            pixels: Vec::new(),
            valid: false,
        };
        anyos_std::println!("lxe GLX: {} ready", r.name);
        Some(r)
    }

    fn resize(&mut self, w: u32, h: u32) -> bool {
        if w == 0 || h == 0 || w > 4096 || h > 4096 || w * h > 4096 * 2160 {
            return false;
        }
        if (w, h) != (self.w, self.h) {
            if !self.device.resize(w, h) {
                return false;
            }
            self.w = w;
            self.h = h;
            self.valid = false;
        }
        true
    }

    fn readback(&mut self) -> bool {
        if !self.valid {
            self.pixels.resize((self.w * self.h) as usize, 0);
            self.valid = self.device.readback(&mut self.pixels);
        }
        self.valid
    }
    fn draw(&mut self, mode: u32) -> Result<(), u32> {
        let count = self.vertices.len();
        if count < if mode == GL_QUADS { 4 } else { 3 } {
            return Ok(());
        }
        let matrix = self.matrices.uniform()?;
        let indices = (mode == GL_QUADS).then(|| quad_indices(&mut self.quad_indices, count));
        self.device.draw(mode, matrix, &self.vertices, indices)?;
        self.valid = false;
        Ok(())
    }

    fn set_error(&mut self, error: u32) {
        if self.err == 0 {
            self.err = error;
        }
    }

    fn render(&mut self, mut commands: &[u8]) -> bool {
        while !commands.is_empty() {
            if commands.len() < 4 {
                return false;
            }
            let len = word(commands, 0) as usize;
            if len < 4 || len % 4 != 0 || len > commands.len() {
                return false;
            }
            let op = word(commands, 2);
            let args = &commands[4..len];
            if let Err(code) = self.command(op, args) {
                self.set_error(code);
                if option_env!("LXE_X11_TRACE").is_some() {
                    anyos_std::println!("lxe GLX: render op={} bytes={} error={}", op, len, code);
                }
            }
            commands = &commands[len..];
        }
        true
    }

    fn command(&mut self, op: u16, b: &[u8]) -> Result<(), u32> {
        let f = |i| f32::from_bits(id(b, i));
        if self.primitive.is_some() && !matches!(op, 8 | 11 | 16 | 19 | 23 | 66 | 70 | 74) {
            return Err(GL_INVALID_OPERATION);
        }
        match (op, b.len()) {
            (4, 4) => {
                let mode = id(b, 0);
                if !matches!(mode, GL_TRIANGLES..=GL_QUADS) {
                    return Err(GL_INVALID_ENUM);
                }
                self.primitive = Some(mode);
            }
            (8, 12) | (16, 16) => {
                self.colors = [f(0), f(4), f(8), if op == 8 { 1. } else { f(12) }]
            }
            (11 | 19, 4) => {
                self.colors =
                    [b[0], b[1], b[2], if op == 11 { 255 } else { b[3] }].map(|v| v as f32 / 255.)
            }
            (66, 8) | (70, 12) | (74, 16) => {
                if self.primitive.is_none() {
                    return Err(GL_INVALID_OPERATION);
                }
                if self.vertices.len() >= 65536 {
                    return Err(0x505);
                }
                let [r, g, blue, a] = self.colors;
                self.vertices.push([
                    f(0),
                    f(4),
                    if op == 66 { 0. } else { f(8) },
                    if op == 74 { f(12) } else { 1. },
                    r,
                    g,
                    blue,
                    a,
                ]);
            }
            (23, 0) => {
                let mode = self.primitive.take().ok_or(GL_INVALID_OPERATION)?;
                let result = self.draw(mode);
                self.vertices.clear();
                result?;
            }
            (130, 16) => self.clear = [f(0), f(4), f(8), f(12)].map(|v| v.clamp(0., 1.)),
            (127, 4) => {
                let mask = id(b, 0);
                if mask & !0x4500 != 0 {
                    return Err(GL_INVALID_VALUE);
                }
                self.device.clear(mask, self.clear);
                self.valid = false;
            }
            (138 | 139, 4) if id(b, 0) == 0xb71 => self.device.depth(op == 139),
            (171, 4) if matches!(id(b, 0), BACK | FRONT) => self.read_buffer = id(b, 0),
            (191, 16) => {
                let (x, y, w, h) = (id(b, 0), id(b, 4), id(b, 8), id(b, 12));
                if x.saturating_add(w) > self.w || y.saturating_add(h) > self.h {
                    return Err(GL_INVALID_VALUE);
                }
                self.viewport = [x, y, w, h];
                self.device.viewport(x, self.h - y - h, w, h);
            }
            (175..=190, _) => self.matrices.command(op, b)?,
            (126, 4) if id(b, 0) == BACK => {}
            (104, 4) if id(b, 0) == 0x1d01 => {}
            _ => return Err(GL_INVALID_OPERATION),
        }
        Ok(())
    }

    fn read_pixels(&mut self, seq: u16, b: &[u8], tree: &Drawables) -> Option<Vec<u8>> {
        let (x, y, w, h) = (id(b, 8), id(b, 12), id(b, 16), id(b, 20));
        if id(b, 24) != 0x1908
            || id(b, 28) != 0x1401
            || x.saturating_add(w) > self.w
            || y.saturating_add(h) > self.h
        {
            self.set_error(GL_INVALID_VALUE);
            return Some(reply(seq, 0));
        }
        let src = if self.read_buffer == FRONT {
            let s = tree.get(self.drawable).ok()?;
            if (s.w as u32, s.h as u32) != (self.w, self.h) {
                return None;
            }
            &s.pixels
        } else {
            if !self.readback() {
                return None;
            }
            &self.pixels
        };
        let mut out = reply(seq, (w * h * 4) as usize);
        let mut dest = out[32..].chunks_exact_mut(4);
        for row in y..y + h {
            let start = ((self.h - 1 - row) * self.w + x) as usize;
            for p in &src[start..start + w as usize] {
                let [b, g, r, a] = p.to_le_bytes();
                dest.next()?.copy_from_slice(&[r, g, b, a]);
            }
        }
        Some(out)
    }
    pub fn request(
        &mut self,
        seq: u16,
        b: &[u8],
        glx: &Glx,
        tree: &mut Drawables,
        dirty: &mut bool,
    ) -> Option<Vec<u8>> {
        let op = b[1];
        let fail = |code, value| {
            let mut r = error(seq, code, OPCODE, value);
            put16(&mut r, 8, op as u16);
            Some(r.to_vec())
        };
        if op == 5 || op == 26 {
            let (drawable, context, old) = match (op, b.len()) {
                (5, 16) => (id(b, 4), id(b, 8), id(b, 12)),
                (26, 20) if id(b, 8) == id(b, 12) => (id(b, 8), id(b, 16), id(b, 4)),
                (26, 20) => return fail(8, id(b, 12)),
                _ => return fail(16, 0),
            };
            if old != 0 && (old != TAG || self.drawable == 0) {
                return fail(164, old);
            }
            let mut out = reply(seq, 0);
            if drawable == 0 && context == 0 {
                self.drawable = 0;
                return Some(out);
            }
            if Some(context) != glx.indirect {
                return fail(160, context);
            }
            let target = glx.target(drawable);
            let Ok(s) = tree.get(target) else {
                return fail(162, drawable);
            };
            if !self.resize(s.w as u32, s.h as u32) {
                return fail(11, drawable);
            }
            self.drawable = target;
            self.valid = false;
            self.viewport = [0, 0, self.w, self.h];
            self.device.viewport(0, 0, self.w, self.h);
            put32(&mut out, 8, TAG);
            return Some(out);
        }
        if b.len() < 8 {
            return fail(16, 0);
        }
        // A private request has its code where others have the context.
        let tag = if op == 16 && b.len() >= 12 { 8 } else { 4 };
        if self.drawable == 0 || id(b, tag) != TAG {
            return fail(164, id(b, tag));
        }
        match (op, b.len()) {
            (1, _) => {
                if !self.render(&b[8..]) {
                    return fail(16, 0);
                }
                None
            }
            (11, 12) => {
                let xid = glx.target(id(b, 8));
                if xid != self.drawable {
                    return fail(162, xid);
                }
                let Ok(s) = tree.get_mut(xid) else {
                    return fail(162, xid);
                };
                if self.w != s.w as u32 || self.h != s.h as u32 {
                    return fail(8, xid);
                }
                // A preceding glReadPixels already synchronized this frame.
                // Transfer ownership of that buffer. For ordinary swaps the
                // driver can fill the X11 backing store directly.
                if self.valid {
                    core::mem::swap(&mut self.pixels, &mut s.pixels);
                    self.valid = false;
                } else if !self.device.readback(&mut s.pixels) {
                    return fail(11, xid);
                }
                if s.depth != 32 {
                    for pixel in &mut s.pixels {
                        *pixel |= 0xff00_0000;
                    }
                }
                *dirty = true;
                None
            }
            (16, 32) if id(b, 4) == COPY_SUB_BUFFER => {
                let xid = glx.target(id(b, 12));
                let Some(s) = tree.get_mut(xid).ok().filter(|_| xid == self.drawable) else {
                    return fail(162, xid);
                };
                if self.w != s.w as u32 || self.h != s.h as u32 {
                    return fail(8, xid);
                }
                if !self.readback() {
                    return fail(11, xid);
                }
                let [x, y, w, h] = [16, 20, 24, 28].map(|at| id(b, at) as i32);
                let opaque = if s.depth == 32 { 0 } else { 0xff00_0000 };
                for row in part(x, y, w, h, self.w, self.h) {
                    for (to, from) in s.pixels[row.clone()].iter_mut().zip(&self.pixels[row]) {
                        *to = from | opaque;
                    }
                }
                *dirty = true;
                None
            }
            (8 | 9 | 142, 8) => {
                self.device.sync(false);
                None
            }
            (108, 8) => {
                self.device.sync(true);
                Some(reply(seq, 0))
            }
            (111, 36) => self
                .read_pixels(seq, b, tree)
                .or_else(|| fail(11, self.drawable)),
            (115, 8) => {
                let mut out = reply(seq, 0);
                put32(&mut out, 8, core::mem::take(&mut self.err));
                Some(out)
            }
            (129, 12) => {
                let value = match id(b, 8) {
                    0x1f00 => "anyOS",
                    0x1f01 => &self.name,
                    0x1f02 => "1.2 anyOS indirect subset",
                    0x1f03 => "",
                    _ => {
                        self.set_error(GL_INVALID_ENUM);
                        ""
                    }
                };
                let n = value.len();
                let mut out = reply(seq, n + 1);
                put32(&mut out, 12, n as u32 + 1);
                out[32..32 + n].copy_from_slice(value.as_bytes());
                Some(out)
            }
            (112 | 114 | 116 | 117, 12) => {
                if self.primitive.is_some() {
                    self.set_error(GL_INVALID_OPERATION);
                    return Some(reply(seq, 0));
                }
                let param = id(b, 8);
                if let Some(response) = self.matrices.query(seq, op, param) {
                    return Some(response);
                }
                let value = match param {
                    0xba2 => return Some(state_reply(seq, op, &self.viewport.map(f64::from))),
                    0xc02 => self.read_buffer,
                    0xc01 => BACK,
                    0xd52..=0xd55 => 8,
                    0xd56 => 24,
                    0xd57 => 8,
                    0xd05 | 0xcf5 => 4,
                    _ => {
                        self.set_error(GL_INVALID_ENUM);
                        return Some(reply(seq, 0));
                    }
                };
                Some(state_reply(seq, op, &[value as f64]))
            }
            _ => fail(1, 0),
        }
    }
}

/// Convert each four-vertex face into two triangles. Keep the last vertex
/// as the provoking vertex for both triangles. The GLX vertex cap is 65536.
fn quad_indices(cache: &mut Vec<u16>, vertices: usize) -> &[u16] {
    let count = vertices / 4 * 6;
    while cache.len() < count {
        let i = (cache.len() / 6 * 4) as u16;
        cache.extend_from_slice(&[i, i + 1, i + 3, i + 1, i + 2, i + 3]);
    }
    &cache[..count]
}
