// SPDX-License-Identifier: MIT
//! GLX Render opcodes 175–190. OpenGL matrices are column-major and
//! operations postmultiply the active stack. Preserve the double-precision
//! input until the combined projection/modelview reaches the vertex shader.

use super::{put32, reply, GL_INVALID_ENUM, GL_INVALID_OPERATION, GL_INVALID_VALUE};
use alloc::vec::Vec;

const MODELVIEW: u32 = 0x1700;
const PROJECTION: u32 = 0x1701;
const STACK_OVERFLOW: u32 = 0x503;
const STACK_UNDERFLOW: u32 = 0x504;
const DEPTH: [usize; 2] = [32, 8];

type Matrix = [f64; 16];
const IDENTITY: Matrix = [
    1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
];

pub(super) struct Matrices {
    active: usize,
    current: [Matrix; 2],
    saved: [Vec<Matrix>; 2],
    dirty: bool,
}

impl Default for Matrices {
    fn default() -> Self {
        Self {
            active: 0,
            current: [IDENTITY; 2],
            saved: [Vec::new(), Vec::new()],
            dirty: true,
        }
    }
}

fn multiply(left: &Matrix, right: &Matrix) -> Matrix {
    core::array::from_fn(|i| {
        let row = i % 4;
        let col = i - row;
        left[row] * right[col]
            + left[4 + row] * right[col + 1]
            + left[8 + row] * right[col + 2]
            + left[12 + row] * right[col + 3]
    })
}

// Decode unaligned little-endian GLX parameters. Method selection comes
// from the opcode rather than guessing precision from a client byte count.
fn values<const N: usize>(data: &[u8], double: bool) -> Result<[f64; N], u32> {
    let size = if double { 8 } else { 4 };
    if data.len() != N * size {
        return Err(GL_INVALID_OPERATION);
    }
    let mut result = [0.; N];
    for (out, bytes) in result.iter_mut().zip(data.chunks_exact(size)) {
        *out = if double {
            f64::from_le_bytes(bytes.try_into().unwrap())
        } else {
            f32::from_le_bytes(bytes.try_into().unwrap()) as f64
        };
        if !out.is_finite() {
            return Err(GL_INVALID_VALUE);
        }
    }
    Ok(result)
}

// Reduce to the nearest quadrant before evaluating sin/cos. The argument
// of both series is at most pi/4, also for negative and multi-turn angles.
fn sin_cos(degrees: f64) -> (f64, f64) {
    let d = degrees % 360.;
    let q = ((d + 45.0f64.copysign(d)) / 90.) as i32;
    let x = (d - q as f64 * 90.) * (core::f64::consts::PI / 180.);
    let (mut s, mut c) = (x, 1.);
    let (mut ds, mut dc) = (s, c);
    for k in 1..=8 {
        let n = 2. * k as f64;
        ds *= -x * x / (n * (n + 1.));
        dc *= -x * x / (n * (n - 1.));
        s += ds;
        c += dc;
    }
    match q & 3 {
        0 => (s, c),
        1 => (c, -s),
        2 => (-s, -c),
        _ => (-c, s),
    }
}

fn rotate([angle, x, y, z]: [f64; 4]) -> Result<Matrix, u32> {
    // Normalize after rescaling, so the squared length stays in [1,3].
    let scale = x.abs().max(y.abs()).max(z.abs());
    if scale == 0. {
        return Err(GL_INVALID_VALUE);
    }
    let [x, y, z] = [x, y, z].map(|v| v / scale);
    let sum = x * x + y * y + z * z;
    let mut length = 1.;
    for _ in 0..5 {
        length = 0.5 * (length + sum / length);
    }
    let [x, y, z] = [x, y, z].map(|v| v / length);
    let (s, c) = sin_cos(angle);
    let t = 1. - c;
    Ok([
        t * x * x + c,
        t * x * y + z * s,
        t * x * z - y * s,
        0.,
        t * x * y - z * s,
        t * y * y + c,
        t * y * z + x * s,
        0.,
        t * x * z + y * s,
        t * y * z - x * s,
        t * z * z + c,
        0.,
        0.,
        0.,
        0.,
        1.,
    ])
}

fn project([l, r, b, t, n, f]: [f64; 6], perspective: bool) -> Result<Matrix, u32> {
    if l == r || b == t || n == f || (perspective && (n <= 0. || f <= 0.)) {
        return Err(GL_INVALID_VALUE);
    }
    let (dx, dy, dz) = (r - l, t - b, f - n);
    let mut m = IDENTITY;
    if perspective {
        m[0] = 2. * n / dx;
        m[5] = 2. * n / dy;
        m[8] = (r + l) / dx;
        m[9] = (t + b) / dy;
        m[10] = -(f + n) / dz;
        m[11] = -1.;
        m[14] = -2. * f * n / dz;
        m[15] = 0.;
    } else {
        m[0] = 2. / dx;
        m[5] = 2. / dy;
        m[10] = -2. / dz;
        m[12] = -(r + l) / dx;
        m[13] = -(t + b) / dy;
        m[14] = -(f + n) / dz;
    }
    Ok(m)
}

impl Matrices {
    pub(super) fn command(&mut self, op: u16, data: &[u8]) -> Result<(), u32> {
        let i = self.active;
        let top = &self.current[i];
        let next = match op {
            175 | 182 => multiply(top, &project(values(data, true)?, op == 175)?),
            176 if data.is_empty() => IDENTITY,
            177 | 178 => values(data, op == 178)?,
            179 if data.len() == 4 => {
                self.active = match u32::from_le_bytes(data.try_into().unwrap()) {
                    MODELVIEW => 0,
                    PROJECTION => 1,
                    _ => return Err(GL_INVALID_ENUM),
                };
                return Ok(());
            }
            180 | 181 => multiply(top, &values(data, op == 181)?),
            183 if data.is_empty() => self.saved[i].pop().ok_or(STACK_UNDERFLOW)?,
            184 if data.is_empty() => {
                if self.saved[i].len() + 1 >= DEPTH[i] {
                    return Err(STACK_OVERFLOW);
                }
                self.saved[i].push(*top);
                return Ok(());
            }
            185 | 186 => multiply(top, &rotate(values(data, op == 185)?)?),
            187 | 188 => {
                let [x, y, z] = values(data, op == 187)?;
                let mut m = IDENTITY;
                m[0] = x;
                m[5] = y;
                m[10] = z;
                multiply(top, &m)
            }
            189 | 190 => {
                let mut m = IDENTITY;
                m[12..15].copy_from_slice(&values::<3>(data, op == 189)?);
                multiply(top, &m)
            }
            _ => return Err(GL_INVALID_OPERATION),
        };
        if next.iter().any(|&v| !(v as f32).is_finite()) {
            return Err(GL_INVALID_VALUE);
        }
        self.current[i] = next;
        self.dirty = true;
        Ok(())
    }

    /// The driver retains the constant buffer between draw calls.
    pub(super) fn uniform(&mut self) -> Result<Option<[f32; 16]>, u32> {
        if !self.dirty {
            return Ok(None);
        }
        let m = multiply(&self.current[1], &self.current[0]).map(|v| v as f32);
        if m.iter().any(|v| !v.is_finite()) {
            return Err(GL_INVALID_VALUE);
        }
        self.dirty = false;
        Ok(Some(m))
    }

    pub(super) fn query(&self, seq: u16, op: u8, pname: u32) -> Option<Vec<u8>> {
        let scalar = match pname {
            0xba0 => [MODELVIEW, PROJECTION][self.active],
            0xba3 => 1 + self.saved[0].len() as u32,
            0xba4 => 1 + self.saved[1].len() as u32,
            0xba6 | 0xba7 => {
                return Some(state_reply(
                    seq,
                    op,
                    &self.current[(pname - 0xba6) as usize],
                ))
            }
            0xd36 => DEPTH[0] as u32,
            0xd38 => DEPTH[1] as u32,
            _ => return None,
        };
        Some(state_reply(seq, op, &[scalar as f64]))
    }
}

/// A GLX single reply stores one value at byte 16 or an array after
/// the 32-byte header. The size field counts elements, not bytes.
pub(super) fn state_reply(seq: u16, op: u8, values: &[f64]) -> Vec<u8> {
    let width = match op {
        112 => 1,
        114 => 8,
        _ => 4,
    };
    let size = values.len() * width;
    let inline = values.len() == 1;
    let mut out = reply(seq, if inline { 0 } else { size });
    put32(&mut out, 12, values.len() as u32);
    let start = if inline { 16 } else { 32 };
    for (&v, dst) in values.iter().zip(out[start..].chunks_exact_mut(width)) {
        match op {
            112 => dst[0] = u8::from(v != 0.),
            114 => dst.copy_from_slice(&v.to_le_bytes()),
            116 => dst.copy_from_slice(&(v as f32).to_le_bytes()),
            117 => dst.copy_from_slice(&((v + 0.5f64.copysign(v)) as i32).to_le_bytes()),
            _ => unreachable!(),
        }
    }
    out
}
