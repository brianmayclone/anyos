//! Compresses pictures for graphics cards while anyOS is built: colours as
//! BC7, slopes as BC5. Every block of four by four points takes 16 bytes.

use alloc::vec::Vec;

pub const BYTES: usize = 16;

/// Blocks along an edge.
pub const fn along(points: usize) -> usize {
    (points + 3) / 4
}

type Point = [f32; 4];

/// Shares of the second colour in sixty-fourths, for four bits per point.
const SHARES: [i32; 16] = [0, 4, 9, 13, 17, 21, 26, 30, 34, 38, 43, 47, 51, 55, 60, 64];

fn dot(a: Point, b: Point) -> f32 {
    (0..4).map(|k| a[k] * b[k]).sum()
}

/// Seven bits per channel and one that all four share.
fn round(c: Point) -> ([i32; 4], i32) {
    let with = |p: i32| {
        let q = c.map(|v| (((v - p as f32) * 0.5 + 0.5) as i32).clamp(0, 127));
        let off: f32 = (0..4).map(|k| (q[k] * 2 + p) as f32 - c[k]).map(|d| d * d).sum();
        (off, q, p)
    };
    // Opaque stays opaque.
    let (even, odd) = (with(0), with(1));
    let best = if c[3] > 254.5 || odd.0 < even.0 { odd } else { even };
    (best.1, best.2)
}

struct Fit {
    ends: [([i32; 4], i32); 2],
    index: [usize; 16],
    off: i32,
}

/// The best shares for two colours.
fn fit(points: &[[u8; 4]; 16], ends: [Point; 2]) -> Fit {
    let ends = ends.map(|e| round(e.map(|v| v.clamp(0.0, 255.0))));
    let full = ends.map(|(q, p)| q.map(|v| v * 2 + p));
    let line: [[i32; 4]; 16] = SHARES.map(|w| core::array::from_fn(|k| ((64 - w) * full[0][k] + w * full[1][k] + 32) >> 6));
    let way: [i32; 4] = core::array::from_fn(|k| full[1][k] - full[0][k]);
    let long = way.iter().map(|v| v * v).sum::<i32>().max(1);
    let mut all = 0;
    let index = points.map(|p| {
        let along: i32 = (0..4).map(|k| (p[k] as i32 - full[0][k]) * way[k]).sum();
        let guess = ((along as f32 / long as f32).clamp(0.0, 1.0) * 15.0 + 0.5) as usize;
        let off = |i: usize| (0..4).map(|k| (line[i][k] - p[k] as i32).pow(2)).sum::<i32>();
        let (least, i) = (guess.saturating_sub(1)..=(guess + 1).min(15)).map(|i| (off(i), i)).min().unwrap();
        all += least;
        i
    });
    Fit { ends, index, off: all }
}

/// A block of colours in the mode with one line of 16 shades and alpha.
pub fn bc7(points: &[[u8; 4]; 16]) -> [u8; BYTES] {
    let cloud = points.map(|p| p.map(|v| v as f32));
    let mean: Point = core::array::from_fn(|k| cloud.iter().map(|p| p[k]).sum::<f32>() / 16.0);
    let away = cloud.map(|p| core::array::from_fn::<f32, 4, _>(|k| p[k] - mean[k]));
    // The direction in which the colours differ most.
    // Begins with the most unusual one: a fixed start may stand at a right
    // angle to all of them, for example between red and green.
    let mut axis: Point = away.iter().copied().max_by(|a, b| dot(*a, *a).total_cmp(&dot(*b, *b))).unwrap_or([1.0; 4]);
    for _ in 0..6 {
        let mut next = [0.0; 4];
        for a in &away {
            let share = dot(*a, axis);
            (0..4).for_each(|k| next[k] += a[k] * share);
        }
        let most = next.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        if most < 0.0001 {
            break;
        }
        axis = next.map(|v| v / most);
    }
    let size = dot(axis, axis).max(0.0001);
    let places = away.map(|a| dot(a, axis) / size);
    let low = places.iter().copied().fold(f32::MAX, f32::min);
    let high = places.iter().copied().fold(f32::MIN, f32::max);
    let at = |t: f32| core::array::from_fn(|k| mean[k] + axis[k] * t);
    let mut best = fit(points, [at(low), at(high)]);
    for _ in 0..2 {
        // The colours that suit these shares best, by least squares.
        let (mut aa, mut ab, mut bb) = (0.0f32, 0.0f32, 0.0f32);
        let (mut ax, mut bx) = ([0.0f32; 4], [0.0f32; 4]);
        for (p, &i) in cloud.iter().zip(&best.index) {
            let b = SHARES[i] as f32 / 64.0;
            let a = 1.0 - b;
            aa += a * a;
            ab += a * b;
            bb += b * b;
            (0..4).for_each(|k| {
                ax[k] += a * p[k];
                bx[k] += b * p[k];
            });
        }
        let whole = aa * bb - ab * ab;
        if whole.abs() < 0.001 {
            break;
        }
        let ends = [core::array::from_fn(|k| (ax[k] * bb - bx[k] * ab) / whole), core::array::from_fn(|k| (bx[k] * aa - ax[k] * ab) / whole)];
        let other = fit(points, ends);
        if other.off >= best.off {
            break;
        }
        best = other;
    }
    // The first share is written without its highest bit.
    if best.index[0] > 7 {
        best.ends.swap(0, 1);
        best.index = best.index.map(|i| 15 - i);
    }
    let (mut out, mut place) = (0u128, 0);
    let mut write = |value: u128, bits: u32| {
        out |= value << place;
        place += bits;
    };
    write(1 << 6, 7);
    for k in 0..4 {
        best.ends.iter().for_each(|(q, _)| write(q[k] as u128, 7));
    }
    best.ends.iter().for_each(|(_, p)| write(*p as u128, 1));
    best.index.iter().enumerate().for_each(|(i, &v)| write(v as u128, if i == 0 { 3 } else { 4 }));
    out.to_le_bytes()
}

/// One channel of a block of slopes, eight shades between its ends.
fn channel(values: [u8; 16]) -> [u8; 8] {
    let (low, high) = (*values.iter().min().unwrap() as i32, *values.iter().max().unwrap() as i32);
    let mut out = (high | low << 8) as u64;
    if high > low {
        for (i, v) in values.iter().enumerate() {
            // Zero is the high end, one the low end, the rest lies between.
            let step = ((high - *v as i32) * 14 + (high - low)) / (2 * (high - low));
            let code = match step {
                0 => 0,
                7 => 1,
                s => s as u64 + 1,
            };
            out |= code << (16 + 3 * i);
        }
    }
    out.to_le_bytes()
}

pub fn bc5(points: &[[u8; 4]; 16]) -> [u8; BYTES] {
    let mut out = [0; BYTES];
    out[..8].copy_from_slice(&channel(points.map(|p| p[0])));
    out[8..].copy_from_slice(&channel(points.map(|p| p[1])));
    out
}

/// A square picture of four bytes a point in blocks.
pub fn squeeze(picture: &[u8], side: usize, block: impl Fn(&[[u8; 4]; 16]) -> [u8; BYTES]) -> Vec<u8> {
    let mut out = Vec::with_capacity(along(side) * along(side) * BYTES);
    for (by, bx) in (0..along(side)).flat_map(|y| (0..along(side)).map(move |x| (y, x))) {
        let points = core::array::from_fn(|i| {
            let (x, y) = ((bx * 4 + i % 4).min(side - 1), (by * 4 + i / 4).min(side - 1));
            let at = (y * side + x) * 4;
            [picture[at], picture[at + 1], picture[at + 2], picture[at + 3]]
        });
        out.extend(block(&points));
    }
    out
}
