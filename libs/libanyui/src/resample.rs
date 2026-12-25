//! Pictures in another size, without jagged edges.

use alloc::vec;
use alloc::vec::Vec;

/// The part of a picture that is shown.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Part {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// For every new pixel the first old one and the weights from there on.
/// Together they are `ONE`.
struct Axis {
    from: Vec<u32>,
    weights: Vec<u32>,
    taps: usize,
}

const ONE: u32 = 1 << 12;

impl Axis {
    /// A tent around the middle of the new pixel. It is one old pixel wide
    /// when enlarging, and as wide as the new one when shrinking.
    fn new(old: u32, new: u32) -> Self {
        // In 1/256 of an old pixel.
        let step = ((old as u64) << 8) / new as u64;
        let reach = step.max(256) as i64;
        let taps = ((2 * reach + 255) / 256 + 1).min(old as i64) as usize;
        let mut from = Vec::with_capacity(new as usize);
        let mut weights = Vec::with_capacity(new as usize * taps);
        for i in 0..new as u64 {
            let middle = ((((2 * i + 1) * old as u64) << 8) / (2 * new as u64)) as i64;
            let first = ((middle - reach) >> 8).clamp(0, old as i64 - taps as i64);
            let at = |t: usize| (reach - (((first + t as i64) << 8) + 128 - middle).abs()).max(0) as u64;
            let sum = (0..taps).map(at).sum::<u64>().max(1);
            let start = weights.len();
            weights.extend((0..taps).map(|t| (at(t) * ONE as u64 / sum) as u32));
            let missing = ONE - weights[start..].iter().sum::<u32>();
            let heaviest = (0..taps).max_by_key(|&t| at(t)).unwrap_or(0);
            weights[start + heaviest] += missing;
            from.push(first as u32);
        }
        Self { from, weights, taps }
    }

    fn at(&self, i: usize) -> (usize, &[u32]) {
        (self.from[i] as usize, &self.weights[i * self.taps..][..self.taps])
    }
}

/// Clear pixels have a color too. It must not show at the edges.
fn weighted(p: u32) -> [u32; 4] {
    let a = p >> 24;
    // Four more bits keep faint colors.
    [a << 4, (p >> 16 & 255) * a * 16 / 255, (p >> 8 & 255) * a * 16 / 255, (p & 255) * a * 16 / 255]
}

fn plain(c: [u32; 4]) -> u32 {
    let a = (c[0] + 8) >> 4;
    if a == 0 {
        return 0;
    }
    let color = |v: u32| ((v * 255 + c[0] / 2) / c[0]).min(255);
    a.min(255) << 24 | color(c[1]) << 16 | color(c[2]) << 8 | color(c[3])
}

/// `part` of a picture with rows of `stride` pixels, in the size `w` x `h`.
/// Empty if the part is not inside the picture.
pub fn resize(src: &[u32], stride: u32, part: Part, w: u32, h: u32) -> Vec<u32> {
    let inside = part.x as u64 + part.w as u64 <= stride as u64
        && (part.y as u64 + part.h as u64) * stride as u64 <= src.len() as u64;
    if !inside || part.w == 0 || part.h == 0 || w == 0 || h == 0 {
        return Vec::new();
    }
    let (across, down) = (Axis::new(part.w, w), Axis::new(part.h, h));
    let width = w as usize;
    // Rows that are already narrow or wide enough, each only once.
    let mut rows = vec![[0u32; 4]; width * down.taps];
    let mut held = vec![u32::MAX; down.taps];
    let mut out = Vec::with_capacity(width * h as usize);
    for y in 0..h as usize {
        let (top, weights) = down.at(y);
        for row in top..top + down.taps {
            let slot = row % down.taps;
            if held[slot] == row as u32 {
                continue;
            }
            held[slot] = row as u32;
            let line = &src[(part.y as usize + row) * stride as usize + part.x as usize..][..part.w as usize];
            for (x, cell) in rows[slot * width..][..width].iter_mut().enumerate() {
                let (left, weights) = across.at(x);
                let mut sum = [ONE / 2; 4];
                for (&p, &weight) in line[left..].iter().zip(weights) {
                    for (s, v) in sum.iter_mut().zip(weighted(p)) {
                        *s += v * weight;
                    }
                }
                *cell = sum.map(|s| s / ONE);
            }
        }
        for x in 0..width {
            let mut sum = [ONE / 2; 4];
            for (t, &weight) in weights.iter().enumerate() {
                let cell = rows[(top + t) % down.taps * width + x];
                for (s, v) in sum.iter_mut().zip(cell) {
                    *s += v * weight;
                }
            }
            out.push(plain(sum.map(|s| s / ONE)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whole(w: u32, h: u32) -> Part {
        Part { x: 0, y: 0, w, h }
    }

    #[test]
    fn one_color_stays_the_same() {
        for (from, to) in [(19, 24), (24, 19), (1, 7), (400, 3), (3, 400), (16, 16)] {
            for color in [0xffffffff, 0xff007aff, 0x80ff8000, 0] {
                let out = resize(&vec![color; (from * from) as usize], from, whole(from, from), to, to);
                assert_eq!(out.len(), (to * to) as usize);
                let near = |p: u32| [24, 16, 8, 0].iter().all(|s| (p >> s & 255).abs_diff(color >> s & 255) <= 1);
                assert!(out.iter().all(|&p| near(p)), "{from} {to} {color:x} {:x}", out[0]);
            }
        }
    }

    #[test]
    fn edges_become_soft_without_a_foreign_color() {
        // White next to clear black: the edge must not turn grey.
        let out = resize(&[0xffffffff, 0x00000000], 2, whole(2, 1), 6, 1);
        assert_eq!((out[0], out[5]), (0xffffffff, 0));
        assert!(out.windows(2).all(|p| p[0] >> 24 >= p[1] >> 24));
        assert!(out.iter().any(|p| (1..255).contains(&(p >> 24))));
        assert!(out.iter().all(|p| p >> 24 == 0 || p & 0xffffff == 0xffffff));
    }

    #[test]
    fn shrinking_uses_every_pixel() {
        let stripes: Vec<u32> = (0..100).map(|i| if i % 2 == 0 { 0xffffffff } else { 0xff000000 }).collect();
        let out = resize(&stripes, 100, whole(100, 1), 10, 1);
        assert!(out.iter().all(|p| (120..136).contains(&(p & 255))), "{out:x?}");
    }

    #[test]
    fn only_the_part_counts() {
        let mut picture = vec![0xffff0000; 64];
        for y in 2..6 {
            picture[y * 8 + 2..y * 8 + 6].fill(0xff00ff00);
        }
        let out = resize(&picture, 8, Part { x: 2, y: 2, w: 4, h: 4 }, 9, 5);
        assert!(out.iter().all(|&p| p == 0xff00ff00));
        assert!(resize(&picture, 8, Part { x: 5, y: 0, w: 4, h: 4 }, 9, 5).is_empty());
        assert!(resize(&picture, 8, Part { x: 0, y: 5, w: 4, h: 4 }, 9, 5).is_empty());
    }
}
