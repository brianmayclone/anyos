//! Pictures in the size and direction of the page.
use crate::{ceil, floor, Area};
use alloc::vec::Vec;
use libpdf::draw::{at, inverse};
use libpdf::{root, Picture};

/// Larger points of a picture stay sharp, as those of a square code.
const SHARP: f64 = 4.;

pub fn area(m: [f64; 6]) -> Area {
    let corners = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]].map(|p| at(m, p));
    let side = |i: usize| corners.iter().fold((f64::MAX, f64::MIN), |s, c| (s.0.min(c[i]), s.1.max(c[i])));
    let (x, y) = (side(0), side(1));
    let (l, t) = (floor(x.0 + 0.02), floor(y.0 + 0.02));
    // The thinnest picture still shows.
    [l, t, ceil(x.1 - 0.02).max(l + 1), ceil(y.1 - 0.02).max(t + 1)]
}

pub struct Sampler<'a> {
    back: [f64; 6],
    width: usize,
    height: usize,
    /// A smaller copy with multiplied colours, if the picture is shown much smaller.
    small: Option<Vec<[u16; 4]>>,
    picture: &'a Picture,
    smooth: bool,
}

impl<'a> Sampler<'a> {
    pub fn new(picture: &'a Picture, m: [f64; 6]) -> Option<Self> {
        let (w, h) = (picture.width, picture.height);
        if w == 0 || h == 0 || picture.pixels.len() < w.checked_mul(h)?.checked_mul(4)? {
            return None;
        }
        let back = inverse(m)?;
        let (across, down) = (root(m[0] * m[0] + m[1] * m[1]), root(m[2] * m[2] + m[3] * m[3]));
        // Points of the picture for one pixel of the display.
        let factor = |points: usize, pixels: f64| ((points as f64 / pixels.max(1.)) as usize).clamp(1, points);
        let (fx, fy) = (factor(w, across), factor(h, down));
        let small = (fx > 1 || fy > 1).then(|| shrink(picture, fx, fy));
        Some(Sampler {
            back,
            width: w.div_ceil(fx),
            height: h.div_ceil(fy),
            small,
            picture,
            smooth: across / (w as f64) < SHARP && down / (h as f64) < SHARP,
        })
    }
    /// Colours multiplied by alpha.
    fn point(&self, x: i32, y: i32) -> [f32; 4] {
        let x = x.clamp(0, self.width as i32 - 1) as usize;
        let y = y.clamp(0, self.height as i32 - 1) as usize;
        let i = y * self.width + x;
        if let Some(small) = &self.small {
            return small[i].map(|v| v as f32);
        }
        let p = &self.picture.pixels[i * 4..i * 4 + 4];
        let alpha = p[3] as f32 / 255.;
        [p[0] as f32 * alpha, p[1] as f32 * alpha, p[2] as f32 * alpha, p[3] as f32]
    }
    /// Red, green, blue and alpha, not multiplied.
    pub fn colour(&self, x: i32, y: i32) -> Option<[u32; 4]> {
        let p = at(self.back, [x as f64 + 0.5, y as f64 + 0.5]);
        let (u, v) = (p[0] * self.width as f64, (1. - p[1]) * self.height as f64);
        let c = if self.smooth {
            let (u, v) = (u - 0.5, v - 0.5);
            let (i, j) = (floor(u), floor(v));
            let (a, b) = ((u - i as f64) as f32, (v - j as f64) as f32);
            let all = [self.point(i, j), self.point(i + 1, j), self.point(i, j + 1), self.point(i + 1, j + 1)];
            core::array::from_fn(|k| (all[0][k] * (1. - a) + all[1][k] * a) * (1. - b) + (all[2][k] * (1. - a) + all[3][k] * a) * b)
        } else {
            self.point(floor(u), floor(v))
        };
        if c[3] < 0.5 {
            return None;
        }
        let whole = |v: f32| ((v * 255. / c[3] + 0.5) as u32).min(255);
        Some([whole(c[0]), whole(c[1]), whole(c[2]), ((c[3] + 0.5) as u32).min(255)])
    }
}

fn shrink(p: &Picture, fx: usize, fy: usize) -> Vec<[u16; 4]> {
    let (w, h) = (p.width.div_ceil(fx), p.height.div_ceil(fy));
    let mut out = Vec::with_capacity(w * h);
    let mut sums = alloc::vec![[0u32; 5]; w];
    for rows in p.pixels.chunks(p.width * 4 * fy).take(h) {
        sums.fill([0; 5]);
        for row in rows.chunks_exact(p.width * 4) {
            for (sum, points) in sums.iter_mut().zip(row.chunks(fx * 4)) {
                for c in points.chunks_exact(4) {
                    let alpha = c[3] as u32;
                    for k in 0..3 {
                        sum[k] = sum[k].saturating_add(c[k] as u32 * alpha / 255);
                    }
                    sum[3] = sum[3].saturating_add(alpha);
                    sum[4] += 1;
                }
            }
        }
        out.extend(sums.iter().map(|s| core::array::from_fn(|k| ((s[k] + s[4] / 2) / s[4].max(1)) as u16)));
    }
    out.resize(w * h, [0; 4]);
    out
}
