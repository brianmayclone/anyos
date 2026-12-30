//! The lantern at the still lake. It is lit as long as the sun is down.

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
