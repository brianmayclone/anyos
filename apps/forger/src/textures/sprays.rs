//! Straight RGBA for two oak twigs and two spruce fronds, and below them the
//! same once more with many small leaves, for trees that stand around the eye. Each grows from
//! the middle of its first row towards the last. Keep the outside transparent
//! and colour the air as well, so filtering across an edge picks up no black.

use super::fine::smooth;
use crate::math::{sin_cos, sqrt};
use alloc::vec::Vec;

const TILE: usize = 512;
pub const SIDE: usize = TILE * 2;
pub const HIGH: usize = TILE * 4;
type Point = [f32; 2];
type Colour = [f32; 3];

fn along([x, y]: Point, [u, v]: Point, t: f32) -> Point {
    [x + t * (u - x), y + t * (v - y)]
}

struct Twig<'a> {
    pixels: &'a mut [u8],
    offset: usize,
    seed: u32,
}

impl Twig<'_> {
    fn vary(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.seed >> 8) as f32 / 8388608.0 - 1.0
    }

    /// The brush returns a signed distance in pixels and a colour. Only
    /// visit the rectangle enclosing this stroke, even for the short needles.
    fn stroke(&mut self, a: Point, b: Point, radius: f32, brush: impl Fn(f32, f32) -> (f32, Colour)) {
        let [dx, dy] = [b[0] - a[0], b[1] - a[1]];
        let len = sqrt(dx * dx + dy * dy);
        let (c, s) = (dx / len, dy / len);
        let range = |i: usize, pad: f32| {
            let from = (a[i].min(b[i]) - pad - 1.0) as usize;
            let to = (a[i].max(b[i]) + pad + 2.0) as usize;
            from.max(6)..to.min(TILE - 6)
        };
        let row = range(0, radius * s.abs());
        for v in range(1, radius * c.abs()) {
            for u in row.clone() {
                let (x, y) = (u as f32 + 0.5 - a[0], v as f32 + 0.5 - a[1]);
                let d = x * c + y * s;
                let side = y * c - x * s;
                if d < -1.0 || d > len + 1.0 || side.abs() > radius + 1.0 {
                    continue;
                }
                let (edge, colour) = brush((d / len).clamp(0.0, 1.0), side);
                let cover = smooth(-0.95, 0.95, edge.min(d).min(len - d));
                if cover == 0.0 {
                    continue;
                }
                let i = (self.offset + v * SIDE + u) * 4;
                let dst = &mut self.pixels[i..i + 4];
                let behind = (1.0 - cover) * dst[3] as f32 / 255.0;
                let opacity = cover + behind;
                for (old, value) in dst[..3].iter_mut().zip(colour) {
                    *old = ((value * cover + *old as f32 * behind) / opacity + 0.5) as u8;
                }
                dst[3] = (opacity * 255.0 + 0.5) as u8;
            }
        }
    }

    fn wood(&mut self, a: Point, b: Point, thick: f32) {
        self.stroke(a, b, thick, |t, side| {
            let light = side / thick * 21.0 + t * 9.0;
            (thick * (1.0 - t * 0.46) - side.abs(), [98.0 + light, 71.0 + light, 39.0 + light])
        });
    }

    /// The midrib curves with the blade. Each pair of lobes takes a
    /// side vein from the midrib, slightly offset on the two halves.
    fn blade(&mut self, a: Point, b: Point) {
        self.leaf(a, b, 46.0, 0.0);
    }

    fn leaf(&mut self, a: Point, b: Point, wide: f32, shade: f32) {
        let bend = self.vary() * 0.195 * wide;
        let width = wide + self.vary() * 0.17 * wide;
        let grain = 10.6 / wide;
        let hue = self.vary() * 12.0;
        let lift = self.vary() * 20.0 - shade;
        let ribs = 4.5 + self.vary() * 0.55;
        self.stroke(a, b, width * 1.1 + bend.abs(), |t, side| {
            let s = side - bend * (4.0 * t * (1.0 - t));
            let out = s.abs() / width;
            let arc = 2.0 * sqrt(t * (1.0 - t));
            let row = t * ribs - 0.51 * out + 0.09 * s / width;
            let line = (row - (row + 0.5) as i32 as f32).abs();
            let lobe = smooth(0.0, 0.48, line);
            let edge = width * arc * (0.72 + 0.37 * t) * (1.0 - 0.35 * lobe) - s.abs();
            let rib = 1.0 - smooth(0.4, (2.1 - t) * (0.5 + wide * 0.0109), s.abs());
            let vein = (1.0 - smooth(0.0, 0.073, line)) * (1.0 - out);
            let fold = s / width * 13.0 - out * 12.0 + 4.0 * sin_cos(s * grain + t * 12.0).0;
            let light = lift + fold + t * 26.0 + rib * 38.0 + vein * 22.0 - lobe * 5.0;
            (edge, [58.0 + hue + light, 112.0 + light, 37.0 + 0.50 * light])
        });
    }

    fn oak(&mut self, alternate: bool) {
        // Six forks. Coordinates are junction, outer bud, then three tips.
        // Overlap some leaves and keep windows between adjacent forks.
        let forks = [
            ([247., 64.], [155., 105.], [[39., 61.], [39., 181.], [153., 225.]]),
            ([244., 90.], [339., 118.], [[453., 61.], [470., 170.], [311., 253.]]),
            ([263., 158.], [144., 233.], [[33., 266.], [80., 360.], [222., 346.]]),
            ([268., 193.], [367., 224.], [[479., 265.], [422., 365.], [293., 332.]]),
            ([250., 247.], [192., 331.], [[60., 417.], [165., 464.], [234., 411.]]),
            ([247., 294.], [275., 352.], [[260., 486.], [367., 462.], [442., 415.]]),
        ];
        let shift = |[x, y]: Point| {
            if alternate {
                [512.0 - x, y + 22.0 * sin_cos(x * 0.021).0]
            } else {
                [x, y]
            }
        };
        let mut start = [256., 8.];
        for (i, (node, bud, tips)) in forks.into_iter().enumerate() {
            let (node, bud) = (shift(node), shift(bud));
            self.wood(start, node, 5.8 - i as f32 * 0.7);
            self.wood(node, bud, 3.2);
            start = node;
            for (j, tip) in tips.into_iter().enumerate() {
                let tip = shift(tip);
                let tip = [(tip[0] + self.vary() * 9.0).clamp(34., 478.), (tip[1] + self.vary() * 11.0).clamp(50., 479.)];
                let origin = along(node, bud, [0.64, 1.0, 0.28][j]);
                let base = along(origin, tip, 0.095);
                self.wood(origin, base, 1.7);
                self.blade(base, tip);
            }
        }
    }

    /// Three rounded pairs of lobes and the terminal lobe. On a short blade
    /// the tips of the lobes must stay several pixels apart after filtering.
    fn oaklet(&mut self, a: Point, b: Point, wide: f32, tint: Colour) {
        let bend = self.vary() * wide * 0.23;
        let offset = self.vary() * 0.11;
        self.stroke(a, b, wide + bend.abs(), |t, side| {
            let arc = 4.0 * t * (1.0 - t);
            let s = side - bend * arc;
            let out = s.abs() / wide;
            // Lead each lobe forwards from its vein. Stagger the two edges
            // without moving the junctions on the midrib.
            let row = t * 3.8 - 0.37 * out + offset * s / wide;
            let line = (row - (row + 0.5) as i32 as f32).abs();
            let lobe = 1.0 - smooth(0.06, 0.50, line);
            let rim = wide * sqrt(arc) * (0.74 + 0.34 * t) * (0.62 + 0.38 * lobe);
            let rib = 1.0 - smooth(0.12, 1.14 - 0.55 * t, s.abs());
            let vein = (1.0 - smooth(0.0, 0.10, line)) * (1.0 - out);
            let light = t * 16.0 + s * 0.9 - out * 13.0 + rib * 36.0 + vein * 17.0;
            (rim - s.abs(), [tint[0] + light, tint[1] + light, tint[2] + light * 0.55])
        });
    }

    /// Interleave the darker back twigs with the front ones so the blades
    /// have room to separate even towards the narrow end of the branch.
    fn bough(&mut self, alternate: bool) {
        let sway = if alternate { 1.0 } else { -1.0 };
        let stem = |t: f32| [256.0 + sway * 24.0 * sin_cos(t * 3.4).0, 8.0 + 400.0 * t];
        for layer in 0..2 {
            // Few twigs that keep away from each other: the sky between them
            // must last when the picture is only some points wide.
            for i in 0..5 {
                let t = 0.10 + 0.17 * i as f32 + 0.02 * self.vary() + 0.06 * layer as f32;
                let from = stem(t);
                let side = if (i + layer) % 2 == 0 { sway } else { -sway };
                let long = (222.0 - 70.0 * t + 20.0 * self.vary()) * if layer == 0 { 0.74 } else { 1.0 };
                let (s, c) = sin_cos(1.20 - 0.50 * t + 0.14 * self.vary());
                let to = [(from[0] + side * s * long).clamp(40., 472.), (from[1] + c * long).min(470.0)];
                self.wood(from, to, 2.3);
                self.row(from, to, 8, layer == 0);
            }
            if layer == 0 {
                for k in 0..8 {
                    self.wood(stem(k as f32 / 8.0), stem((k + 1) as f32 / 8.0), 5.2 - 0.5 * k as f32);
                }
            }
        }
        self.row(stem(0.72), [256.0 + sway * 8.0, 470.0], 6, false);
    }

    /// Leaves in turn to both sides of a twig, and one at its end.
    fn row(&mut self, a: Point, b: Point, count: i32, behind: bool) {
        let [dx, dy] = [b[0] - a[0], b[1] - a[1]];
        let len = sqrt(dx * dx + dy * dy);
        let (c, s) = (dx / len, dy / len);
        for i in 0..=count {
            let last = i == count;
            let t = i as f32 / count as f32;
            let foot = along(a, b, 0.18 + 0.82 * t);
            let side = if last { 0.0 } else if i % 2 == 0 { 1.0 } else { -1.0 };
            let (across, ahead) = sin_cos(side * (0.95 + 0.22 * self.vary()) + 0.12 * self.vary());
            let long = 40.0 + 7.0 * self.vary();
            let way = [c * ahead - s * across, s * ahead + c * across];
            let base = [foot[0] + way[0] * 4.0, foot[1] + way[1] * 4.0];
            let tip = [(base[0] + way[0] * long).clamp(12., 500.), (base[1] + way[1] * long).clamp(12., 500.)];
            let wide = 11.5 + 1.6 * self.vary();
            let light = t * 0.65 + self.vary() * 0.38 - if behind { 0.48 } else { 0.0 };
            let tint = if light < 0.0 {
                [39., 84., 36.]
            } else if light < 0.48 {
                [58., 111., 36.]
            } else {
                [83., 132., 41.]
            };
            self.wood(foot, along(base, tip, 0.04), 0.92);
            self.oaklet(base, tip, wide, tint);
        }
    }

    /// A flat frond: side shoots in pairs, with shoots of their own.
    fn frond(&mut self, alternate: bool) {
        let sway = if alternate { 1.0 } else { -1.0 };
        let stem = |y: f32| [256.0 + sway * 9.0 * sin_cos(y * 0.013).0, y];
        let mut start = [256., 4.];
        // Needles right from the seat. A bare stem there is gone in the
        // smaller pictures, and the rest would float below the bough.
        for side in [-1.0, 0.0, 1.0] {
            self.needles([256.0 + side * 5.0, 4.0], [256.0 + side * 34.0, 74.0], 17.0, -6.0);
        }
        for i in 0..20 {
            let t = i as f32 / 20.0;
            let at = stem(16.0 + 382.0 * t + 6.0 * self.vary());
            self.wood(start, at, 5.6 - t * 3.6);
            start = at;
            let side = if i % 2 == 0 { sway } else { -sway };
            let span = (208.0 * (1.0 - t * t * 0.72) * (0.55 + 1.9 * t).min(1.0) + self.vary() * 20.0).min(226.0);
            let end = [256.0 + span * side, at[1] + span * 0.52 + 12.0 * self.vary()];
            for k in 0..3 {
                let p = along(at, end, 0.34 + 0.2 * k as f32);
                let turn = if k % 2 == 0 { 1.0 } else { -0.35 };
                let long = (span * 0.30).max(18.0) * (1.0 - 0.2 * k as f32);
                let tip = [p[0] + side * long * (0.72 - 0.35 * turn), (p[1] + long * (0.55 + 0.45 * turn)).min(498.0)];
                self.needles(p, [tip[0].clamp(12., 500.), tip[1]], 11.0, -8.0);
            }
            self.needles(at, end, 14.0, 0.0);
        }
        self.needles(start, [256.0, 478.0], 14.0, 6.0);
    }

    fn needles(&mut self, a: Point, b: Point, long: f32, bright: f32) {
        let [dx, dy] = [b[0] - a[0], b[1] - a[1]];
        let len = sqrt(dx * dx + dy * dy);
        let (c, s) = (dx / len, dy / len);
        let tint = bright + 11.0 * self.vary();
        self.wood(a, b, 1.3);
        let count = (len * 0.62) as usize;
        for i in 0..count * 2 {
            let t = (i as f32 * 0.5 + 0.5 * self.vary()).max(0.0) / count as f32;
            let [x, y] = along(a, b, t);
            let side = if i % 2 == 0 { 1.0 } else { -1.0 };
            let (across, ahead) = sin_cos(side * (0.95 - 0.45 * t * t + 0.24 * self.vary()));
            let reach = long * (1.0 - 0.3 * t + 0.2 * self.vary());
            let tip = [x + reach * (c * ahead - s * across), y + reach * (s * ahead + c * across)];
            let base = tint + 12.0 * self.vary() + 16.0 * t;
            let radius = 0.95 + 0.2 * self.vary();
            self.stroke([x, y], tip, radius, |p, side| {
                let light = base + p * 24.0 + side * 4.0;
                (radius * (1.0 - p * p * 0.8) - side.abs(), [21.0 + light * 0.77, 65.0 + light, 46.0 + light * 0.72])
            });
        }
    }

    fn shoot(&mut self, a: Point, b: Point) {
        let [dx, dy] = [b[0] - a[0], b[1] - a[1]];
        let len = sqrt(dx * dx + dy * dy);
        let (c, s) = (dx / len, dy / len);
        let bend = self.vary() * 0.06 + 0.086;
        let spine = |t: f32| [a[0] + dx * t, a[1] + dy * t - len * bend * t * (1.0 - t) * 4.0];
        let tint = 15.0 * self.vary();
        // Sweep out the two flanks first, then the shorter needles facing
        // the viewer. Keep some warm bark visible between the ranks.
        for rank in 0..3 {
            if rank == 2 {
                for j in 0..7 {
                    self.wood(spine(j as f32 / 7.0), spine((j + 1) as f32 / 7.0), 1.65);
                }
            }
            let count = (len * 0.46) as usize;
            for i in 0..count {
                let t = (i as f32 + 0.5 + self.vary() * 0.46) / count as f32;
                let [x, y] = spine(t);
                let angle = match rank {
                    0 => -1.02 + self.vary() * 0.40,
                    1 => 1.02 + self.vary() * 0.40,
                    _ => self.vary() * 0.75,
                };
                let (across, ahead) = sin_cos(angle * (1.0 - 0.74 * t * t));
                let reach = (28.0 + self.vary() * 7.0) * (1.0 - 0.25 * t) * if rank == 2 { 0.72 } else { 1.0 };
                let tip = [x + reach * (c * ahead - s * across), y + reach * (s * ahead + c * across + (t - 0.5) * bend * 4.0)];
                let base = tint + self.vary() * 15.0 + 13.0 * t + 6.0 * rank as f32;
                let radius = 1.02 + self.vary() * 0.26;
                self.stroke([x, y], tip, radius, |p, side| {
                    let light = base + p * 26.0 + side * 4.0;
                    let edge = radius * (1.0 - p * p * 0.85) - side.abs();
                    (edge, [21.0 + light * 0.77, 65.0 + light, 46.0 + light * 0.72])
                });
            }
        }
    }

    fn spruce(&mut self, alternate: bool) {
        let sway = if alternate { 1.0 } else { -1.0 };
        let stem = |y: f32| [256.0 + sway * 13.0 * sin_cos(y * 0.015).0, y];
        let mut start = [256., 8.];
        for i in 0..16 {
            let t = i as f32 / 16.0;
            let y = 52.0 + 331.0 * t + 9.0 * self.vary();
            let at = stem(y);
            self.wood(start, at, 5.2 - t * 3.2);
            start = at;
            let side = if i % 2 == 0 { sway } else { -sway };
            let span = (190.0 - 107.0 * t * t + self.vary() * 22.0).min(205.0);
            let sag = 77.0 + self.vary() * 28.0;
            self.shoot(at, [256.0 + span * side, y + sag]);
        }
        self.shoot(start, [252.0 + 28.0 * sway, 464.0]);
    }
}

/// The picture in halves, quarters and so on. Small leaves and the sky between
/// them would run into one grey mean there, and a whole twig into a plate. So
/// in each size as much of a twig stays open as in the first one: where the
/// mean has the least of it.
pub fn smaller(image: &[u8], count: usize) -> Vec<Vec<u8>> {
    let tiles = HIGH / TILE * 2;
    let place = |index: usize, side: usize, i: usize| {
        (index / 2 * side + i / side) * side * 2 + index % 2 * side + i % side
    };
    let closed: Vec<usize> = (0..tiles)
        .map(|index| (0..TILE * TILE).filter(|&i| image[place(index, TILE, i) * 4 + 3] >= 128).count())
        .collect();
    // Colours by their share, or the air between leaves would dye them.
    let mut mean: Vec<[f32; 4]> = image
        .chunks_exact(4)
        .map(|p| {
            let a = p[3] as f32 / 255.0;
            [p[0] as f32 * a, p[1] as f32 * a, p[2] as f32 * a, a]
        })
        .collect();
    (1..=count)
        .map(|level| {
            let (wide, side) = (SIDE >> level, TILE >> level);
            mean = (0..wide * (HIGH >> level))
                .map(|i| {
                    let from = i / wide * 4 * wide + i % wide * 2;
                    let four = [from, from + 1, from + 2 * wide, from + 2 * wide + 1];
                    [0, 1, 2, 3].map(|c| four.iter().map(|&j| mean[j][c]).sum::<f32>() * 0.25)
                })
                .collect();
            let mut out = alloc::vec![0; mean.len() * 4];
            for index in 0..tiles {
                let mut shares = [0; 256];
                for i in 0..side * side {
                    shares[(mean[place(index, side, i)][3] * 255.0) as usize] += 1;
                }
                let (mut edge, mut sum) = (255, shares[255]);
                while edge > 1 && sum < closed[index] >> (2 * level) {
                    edge -= 1;
                    sum += shares[edge];
                }
                let edge = (edge as f32 / 255.0).min(0.98);
                for i in 0..side * side {
                    let at = place(index, side, i);
                    let [r, g, b, a] = mean[at];
                    let air = place(index, TILE, 0) * 4;
                    let open = if a < edge { a / edge * 0.5 } else { 0.5 + 0.5 * (a - edge) / (1.0 - edge) };
                    for (c, v) in [r, g, b].into_iter().enumerate() {
                        out[at * 4 + c] = if a > 0.004 { (v / a).min(255.0) as u8 } else { image[air + c] };
                    }
                    out[at * 4 + 3] = (open * 255.0 + 0.5) as u8;
                }
            }
            out
        })
        .collect()
}

#[test]
fn twigs_stay_as_open_when_they_get_smaller() {
    let image = image();
    let share = |pixels: &[u8], side: usize, index: usize| {
        let row = |y: usize| (index / 2 * side + y) * side * 2 + index % 2 * side;
        let closed = (0..side * side).filter(|i| pixels[(row(i / side) + i % side) * 4 + 3] >= 128).count();
        closed as f32 / (side * side) as f32
    };
    for (level, pixels) in smaller(&image, 5).iter().enumerate() {
        let side = TILE >> (level + 1);
        assert_eq!(pixels.len(), side * side * 32);
        for index in 0..8 {
            let (first, here) = (share(&image, TILE, index), share(pixels, side, index));
            assert!((first - here).abs() < 0.04, "{index} at {side}: {first} {here}");
        }
    }
}

pub fn image() -> Vec<u8> {
    let mut pixels = alloc::vec![0; SIDE * HIGH * 4];
    for index in 0..8 {
        let offset = (index / 2 * SIDE + index % 2) * TILE;
        let oak = index % 4 < 2;
        let air = if oak { [61, 110, 39, 0] } else { [44, 93, 65, 0] };
        for y in 0..TILE {
            let from = (offset + y * SIDE) * 4;
            for pixel in pixels[from..from + TILE * 4].chunks_exact_mut(4) {
                pixel.copy_from_slice(&air);
            }
        }
        let mut twig = Twig { pixels: &mut pixels, offset, seed: 3871 + index as u32 * 319 };
        if index >= 6 {
            twig.frond(index % 2 != 0);
        } else if index >= 4 {
            twig.bough(index % 2 != 0);
        } else if oak {
            twig.oak(index % 2 != 0);
        } else {
            twig.spruce(index % 2 != 0);
        }
    }
    pixels
}

#[test]
fn small_oak_blade_has_separate_lobes_and_a_continuous_midrib() {
    let mut pixels = alloc::vec![0; SIDE * 32 * 4];
    let mut twig = Twig { pixels: &mut pixels, offset: 0, seed: 3871 };
    twig.oaklet([12., 16.], [46., 16.], 9.4, [58., 111., 36.]);
    let width = |x: usize| (0..32).filter(|&y| pixels[4 * (y * SIDE + x + 8) + 3] >= 128).count();
    assert!((5..37).all(|x| width(x) > 0));
    for (left, notch, right) in [(12..17, 17..21, 21..26), (21..26, 26..30, 30..35)] {
        let waist = notch.map(width).min().unwrap();
        assert!(left.map(width).max().unwrap() >= waist + 2);
        assert!(right.map(width).max().unwrap() >= waist + 2);
    }
}

#[test]
fn twig_cards_have_soft_edges_and_open_sky() {
    let pixels = image();
    assert_eq!(pixels.len(), SIDE * HIGH * 4);
    for index in 0..8 {
        let offset = (index / 2 * SIDE + index % 2) * TILE;
        let alpha = |u: usize, v: usize| pixels[4 * (offset + v * SIDE + u) + 3];
        let (mut solid, mut soft) = (0, 0);
        for y in 0..TILE {
            for x in 0..TILE {
                let a = alpha(x, y);
                if x.min(y).min(TILE - 1 - x.max(y)) < 6 {
                    assert_eq!(a, 0);
                }
                solid += usize::from(a >= 128);
                soft += usize::from(a > 0 && a < 255);
            }
        }
        assert!(alpha(256, 10) >= 128);
        assert!(solid > TILE * TILE / 6 && solid < TILE * TILE * 2 / 3);
        assert!(soft > TILE * 4);
        if index == 4 || index == 5 {
            // Count gaps between shoots well inside the card, away from the border.
            let mut gaps = 0;
            let mut tones = [0; 3];
            for y in 128..384 {
                for x in 128..384 {
                    let i = 4 * (offset + y * SIDE + x);
                    let green = pixels[i + 1];
                    if alpha(x, y) == 0 {
                        gaps += 1;
                    } else if alpha(x, y) == 255 && green > pixels[i] {
                        tones[usize::from(green >= 98) + usize::from(green >= 124)] += 1;
                    }
                }
            }
            assert!(gaps > 256 * 256 / 6);
            assert!(tones.iter().all(|&count| count > 512));
        }
    }
}

/// The seat of a hanging spruce twig has needles in every size, or it would
/// float below its bough.
#[test]
fn spruce_twigs_reach_their_bough_at_every_size() {
    let image = image();
    let all = smaller(&image, 5);
    for (level, pixels) in core::iter::once(&image).chain(&all).enumerate() {
        let (side, wide) = (TILE >> level, SIDE >> level);
        for right in 0..2 {
            let top = HIGH / TILE - 1;
            let closed = (0..side / 8).filter(|y| {
                let from = (top * side + y) * wide + right * side;
                (from..from + side).any(|i| pixels[i * 4 + 3] >= 128)
            });
            assert!(closed.count() * 10 >= side / 8 * 7, "twig {right} at {side} points");
        }
    }
}
