//! Straight RGBA for two oak twigs and two spruce fronds. Each grows from
//! the middle of its first row towards the last. Keep the outside transparent
//! and colour the air as well, so filtering across an edge picks up no black.

use super::fine::smooth;
use crate::math::{sin_cos, sqrt};
use alloc::vec::Vec;

const TILE: usize = 512;
pub const SIDE: usize = TILE * 2;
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
        let bend = self.vary() * 9.0;
        let width = 46.0 + self.vary() * 8.0;
        let hue = self.vary() * 12.0;
        let lift = self.vary() * 20.0;
        let ribs = 4.5 + self.vary() * 0.55;
        self.stroke(a, b, width * 1.1 + bend.abs(), |t, side| {
            let s = side - bend * (4.0 * t * (1.0 - t));
            let out = s.abs() / width;
            let arc = 2.0 * sqrt(t * (1.0 - t));
            let row = t * ribs - 0.51 * out + 0.09 * s / width;
            let line = (row - (row + 0.5) as i32 as f32).abs();
            let lobe = smooth(0.0, 0.48, line);
            let edge = width * arc * (0.72 + 0.37 * t) * (1.0 - 0.35 * lobe) - s.abs();
            let rib = 1.0 - smooth(0.4, 2.1 - t, s.abs());
            let vein = (1.0 - smooth(0.0, 0.073, line)) * (1.0 - out);
            let fold = s / width * 13.0 - out * 12.0 + 4.0 * sin_cos(s * 0.23 + t * 12.0).0;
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

pub fn image() -> Vec<u8> {
    let mut pixels = alloc::vec![0; SIDE * SIDE * 4];
    for index in 0..4 {
        let offset = (index / 2 * SIDE + index % 2) * TILE;
        let oak = index < 2;
        let air = if oak { [61, 110, 39, 0] } else { [44, 93, 65, 0] };
        for y in 0..TILE {
            let from = (offset + y * SIDE) * 4;
            for pixel in pixels[from..from + TILE * 4].chunks_exact_mut(4) {
                pixel.copy_from_slice(&air);
            }
        }
        let mut twig = Twig { pixels: &mut pixels, offset, seed: 3871 + index as u32 * 319 };
        if oak {
            twig.oak(index % 2 != 0);
        } else {
            twig.spruce(index % 2 != 0);
        }
    }
    pixels
}

#[test]
fn twig_cards_have_soft_edges_and_open_sky() {
    let pixels = image();
    assert_eq!(pixels.len(), SIDE * SIDE * 4);
    for index in 0..4 {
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
    }
}
