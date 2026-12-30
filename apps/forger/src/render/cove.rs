//! The lantern at the still lake. It is lit as long as the sun is down.

use super::smoke::Disc;
use crate::land::castle::{CROSS, WINDOWS};
use alloc::vec::Vec;

use super::flesh::Stand;
use super::movers::Movers;
use crate::block;
use crate::math::*;
use crate::textures::{DARK, FLAME, METAL};

/// Length of the cord.
const CORD: f32 = 0.62;

pub fn lit(hour: f32) -> bool {
    !(6.4..17.4).contains(&hour)
}

impl Movers {
    /// Draw it with the air moving it a little. Hands back where its light is.
    pub fn lantern(&mut self, at: V3, lit: bool, now: u32) -> V3 {
        let t = (now % 3_600_000) as f32 * 0.001;
        let strong = 0.02 + 0.03 * length([self.wind[0], 0.0, self.wind[1]]).min(2.0);
        let (a, b) = (sin_cos(t * 1.7).0 * strong, sin_cos(t * 1.3 + 0.8).0 * strong * 0.6);
        let up = normalize([a, 1.0, b]);
        let right = normalize(cross(up, [0.0, 0.0, 1.0]));
        let hook = add(at, [0.0, CORD, 0.0]);
        let middle = sub(hook, scale(up, CORD));
        let on = Stand { pos: middle, turn: Turn([right, up, cross(right, up)]), size: 1.0, hurt: false, sides: 10 };
        self.mark(super::motion::Whose::Group(6));
        self.tube(&on, &[([0.0, 0.2, 0.0], 0.007, 0.007), ([0.0, CORD, 0.0], 0.007, 0.007)], DARK, 0.0);
        self.tube(&on, &[([0.0, -0.17, 0.0], 0.075, 0.075), ([0.0, -0.14, 0.0], 0.08, 0.08), ([0.0, -0.125, 0.0], 0.06, 0.06)], METAL, 0.0);
        self.tube(&on, &[([0.0, 0.1, 0.0], 0.085, 0.085), ([0.0, 0.125, 0.0], 0.08, 0.08), ([0.0, 0.2, 0.0], 0.02, 0.02)], METAL, 0.0);
        for (x, z) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            self.tube(&on, &[([x * 0.068, -0.13, z * 0.068], 0.005, 0.005), ([x * 0.068, 0.11, z * 0.068], 0.005, 0.005)], DARK, 0.0);
        }
        if lit {
            self.cuboid(middle, &on.turn, [0.034, 0.075, 0.034], FLAME, 1.0, 0x3F);
        } else {
            self.tube(&on, &[([0.0, -0.13, 0.0], 0.02, 0.02), ([0.0, -0.02, 0.0], 0.02, 0.02)], block::WOOL, 0.0);
        }
        middle
    }

    /// A long cloth on a pole, whichever way the wind blows.
    pub fn flag(&mut self, at: V3, now: u32) {
        let [wx, wz] = self.wind;
        let strong = length([wx, 0.0, wz]);
        let away = if strong > 0.01 { [wx / strong, 0.0, wz / strong] } else { [1.0, 0.0, 0.0] };
        let side = [away[2], 0.0, -away[0]];
        // It hangs down without wind.
        let lift = (0.35 + strong * 0.5).clamp(0.0, 0.94);
        let t = (now % 3_600_000) as f32 * 0.001 * (3.0 + 3.0 * strong.min(1.5));
        let place = |u: f32, v: f32| {
            let wave = sin_cos(u * 3.1 - t + v * 0.7).0 * 0.16 * u.min(1.0) + sin_cos(u * 5.3 - t * 1.7).0 * 0.05 * u;
            let down = u * u * (1.0 - lift) * 0.55;
            add(at, add(add(scale(away, u * lift.max(0.4)), scale(side, wave)), [0.0, -v - down, 0.0]))
        };
        const LONG: f32 = 2.6;
        const PARTS: usize = 12;
        let mut cloth = Vec::new();
        let mut piece = |p: [V3; 4], tile: block::Id, light: f32| {
            let (u0, v0, u1, v1) = crate::textures::block_uv(tile);
            let uv = [(0.2, 0.2), (0.7, 0.2), (0.7, 0.7), (0.2, 0.7)].map(|(u, v)| (-(u0 + (u1 - u0) * u), v0 + (v1 - v0) * v));
            let n = normalize(cross(sub(p[1], p[0]), sub(p[3], p[0])));
            for (order, n) in [([0, 1, 2, 0, 2, 3], n), ([0, 2, 1, 0, 3, 2], scale(n, -1.0))] {
                for i in order {
                    crate::mesh::push_vertex(&mut cloth, sub(p[i], at), uv[i], light, n, 0.12);
                }
            }
        };
        for i in 0..PARTS {
            let [a, b] = [i, i + 1].map(|k| k as f32 / PARTS as f32 * LONG);
            // It gets narrower to two points.
            let half = |u: f32| 0.62 - 0.12 * u / LONG;
            let gap = |u: f32| ((u - LONG * 0.72).max(0.0) * 0.6).min(0.44);
            for up in [-1.0f32, 1.0] {
                let v = |u: f32, k: f32| 0.62 + up * k * half(u);
                piece([place(a, v(a, gap(a) / half(a))), place(b, v(b, gap(b) / half(b))), place(b, v(b, 1.0)), place(a, v(a, 1.0))], block::WOOLS + block::BLUE, 0.95);
                piece([place(a, v(a, 0.9)), place(b, v(b, 0.9)), place(b, v(b, 1.02)), place(a, v(a, 1.02))].map(|p| add(p, scale(side, 0.004))), crate::textures::PETAL, 0.95);
            }
        }
        self.shape(&cloth, at, &Turn([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]), 1.0);
    }

    /// The green light on the old screen in the castle, whose floor has its
    /// middle at `foot`.
    pub fn picture(&mut self, foot: V3, spots: &[([f32; 2], [f32; 2], f32)]) {
        use crate::mesh::study::{screen, PICTURE};
        let middle = add(foot, screen());
        let (u0, v0, u1, v1) = crate::textures::block_uv(crate::textures::SHIRT + 1);
        let uv = [-(u0 + u1) * 0.5, (v0 + v1) * 0.5];
        self.mark(super::motion::Whose::Group(6));
        for &([x, y], [w, h], light) in spots {
            // Who sits before it has the west at the right hand.
            let at = |i: f32, j: f32| add(middle, [-(x + w * i) * PICTURE[0], (y + h * j) * PICTURE[1], 0.0]);
            for p in [at(-1.0, -1.0), at(1.0, -1.0), at(1.0, 1.0), at(-1.0, -1.0), at(1.0, 1.0), at(-1.0, 1.0)] {
                self.vertex(p, uv, 1.6 + 3.4 * light, [0.0, 0.0, -1.0], 0.0);
            }
        }
    }
}

/// Light that falls through the windows of the hall, with dust in it.
pub fn daylight(floor: V3, eye: V3, sun: V3, now: u32) -> Vec<Disc> {
    let day = (sun[1] * 4.0 + 0.3).clamp(0.0, 1.0);
    let mut out = Vec::new();
    if day <= 0.0 {
        return out;
    }
    let t = (now % 3_600_000) as f32 * 0.001;
    let windows = WINDOWS.iter().filter(|w| if w.along_a { w.at > 0 } else { w.from > CROSS });
    for (n, w) in windows.enumerate() {
        let along = w.from as f32 + (w.wide - 1) as f32 * 0.5;
        let up = w.sill as f32 - 1.0 + w.tall as f32 * 0.5;
        let side = w.at.signum() as f32;
        let (from, into) = if w.along_a { ([along, up, -(w.at as f32) + 0.5], [0.0, 0.0, 1.0]) } else { ([w.at as f32 - side * 0.5, up, -along], [-side, 0.0, 0.0]) };
        // The sun itself, or else the bright sky.
        let direct = smooth((-dot(sun, into) - 0.12) * 5.0);
        let sky = normalize(add(into, [0.0, -0.72, 0.0]));
        let way = normalize(add(scale(sky, 1.0 - direct), scale(sun, -direct)));
        let long = ((from[1] - 0.1) / (-way[1]).max(0.2)).min(7.5);
        let (half, tall) = (w.wide as f32 * 0.5, w.tall as f32 * 0.5);
        let strong = day * (0.02 + 0.006 * direct);
        let steps = (long / 0.35) as usize;
        for i in 0..steps {
            let k = i as f32 / steps as f32;
            for lane in 0..w.wide {
                let aside = lane as f32 - half + 0.5;
                let across = if w.along_a { [aside, 0.0, 0.0] } else { [0.0, 0.0, aside] };
                let pos = add(floor, add(from, add(across, scale(way, k * long))));
                let near = ((length(sub(eye, pos)) - 0.8) / 2.0).clamp(0.0, 1.0);
                out.push(Disc { pos, wide: 0.62 + 0.12 * k, high: tall * 0.66 + 0.1 * k, light: 10.0, dense: strong * (1.0 - k * 0.75) * near });
            }
        }
        // Dust that floats and shines only in the light.
        for i in 0..34 {
            let own = |s: u32| (((i as u32 * 7919 + n as u32 * 104_729 + s * 31_337).wrapping_mul(2_654_435_761) >> 12) & 1023) as f32 / 1023.0;
            let k = (own(1) + t * 0.006 * (0.5 + own(2))).fract();
            let sway = sin_cos(t * (0.12 + 0.2 * own(3)) + own(4) * 6.3).0 * 0.16;
            let aside = (own(5) * 2.0 - 1.0) * half + sway;
            let across = if w.along_a { [aside, 0.0, 0.0] } else { [0.0, 0.0, aside] };
            let pos = add(floor, add(from, add(add(across, scale(way, k * long)), [0.0, (own(6) - 0.5) * tall + sway * 0.4, 0.0])));
            let size = 0.006 + 0.006 * own(7);
            out.push(Disc { pos, wide: size, high: size, light: 10.0, dense: day * (0.35 + 0.4 * direct) * (1.0 - k) * (k * 8.0).min(1.0) });
        }
    }
    out
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}
