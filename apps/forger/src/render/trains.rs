//! Steam engines and wagons, built from plates with broken edges and round
//! parts.

#[path = "express.rs"]
mod express;

use super::movers::Movers;
use crate::block::{self, CABLE, COACH, EXPRESS, HOPPER, LAYER, LOCO, SALOON, WOOD_LOG, WOOD_PLANKS};
use crate::math::*;
use crate::mesh::FLOATS_PER_VERTEX;
use crate::physics::train::{size, Seen, LOAD, STOCK};
use crate::textures::{self, Face, DARK, FLAME, METAL, RED};

/// From here on fewer corners are enough.
const NEAR: f32 = 34.0;
const TURN: f32 = core::f32::consts::TAU;

/// How much a material shines: lacquer up to a half, metal at one.
fn polish(id: block::Id) -> f32 {
    match id {
        EXPRESS => 0.5,
        LOCO | COACH | LAYER => 0.45,
        HOPPER => 0.2,
        DARK | RED => 0.3,
        METAL | CABLE => 1.0,
        _ => 0.0,
    }
}

/// A vehicle while it is drawn. Places are given in it: right, up, back.
struct Frame<'a> {
    out: &'a mut Movers,
    at: &'a Seen,
    near: bool,
}

/// A round part: its axes, the last one along it, and what of the circle.
#[derive(Clone, Copy)]
struct Round {
    axes: [V3; 3],
    outer: f32,
    /// Zero is a solid part.
    inner: f32,
    half: f32,
    /// Start and end in turns.
    arc: (f32, f32),
    sides: usize,
}

impl Frame<'_> {
    fn vertex(&mut self, p: V3, uv: [f32; 2], n: V3, id: block::Id) {
        let light = match id {
            FLAME => 5.0,
            textures::LAMP_LIT => 1.5,
            _ => 0.95,
        };
        let (p, n) = (self.at.point(p), self.at.turn.apply(n));
        self.out.vertex(p, uv, light, n, -polish(id));
    }

    fn face(&mut self, p: [V3; 4], n: [V3; 4], wide: f32, high: f32, id: block::Id) {
        let (u0, v0, u1, v1) = textures::block_uv(textures::face_block_id(id, Face::North));
        let (u1, low) = (u0 + (u1 - u0) * wide.clamp(0.04, 1.0), v0 + (v1 - v0) * high.clamp(0.04, 1.0));
        let uv = [[-u0, low], [-u1, low], [-u1, v0], [-u0, v0]];
        // Seen from the side its normals point to.
        let right = dot(cross(sub(p[1], p[0]), sub(p[2], p[0])), add(n[0], n[2])) > 0.0;
        let order = if right { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] };
        // A side without length leaves one triangle of the two.
        let flat = p[0] == p[3];
        for &k in &order[..if flat { 3 } else { 6 }] {
            self.vertex(p[k], uv[k], n[k], id);
        }
    }

    /// A box, nearby with broken edges that catch the light.
    fn part(&mut self, middle: V3, half: V3, id: block::Id) {
        self.tilted(middle, half, id, 0.0);
    }

    /// The same, turned around the axis that goes across.
    fn tilted(&mut self, middle: V3, half: V3, id: block::Id, angle: f32) {
        let least = half[0].min(half[1]).min(half[2]);
        let cut = if self.near && least > 0.011 && polish(id) > 0.0 { (least * 0.4).min(0.014) } else { 0.0 };
        let (s, c) = sin_cos(angle);
        let lean = |v: V3| [v[0], v[1] * c - v[2] * s, v[1] * s + v[2] * c];
        for k in 0..3 {
            let (a, b) = ((k + 1) % 3, (k + 2) % 3);
            for end in [-1.0, 1.0] {
                let at = |x: f32, y: f32, z: f32| {
                    let mut p = [0.0; 3];
                    (p[k], p[a], p[b]) = (z * end, x, y);
                    add(middle, lean(p))
                };
                let mut n = [0.0; 3];
                n[k] = end;
                let (x, y) = (half[a] - cut, half[b] - cut);
                let p = [at(-x, -y, half[k]), at(x, -y, half[k]), at(x, y, half[k]), at(-x, y, half[k])];
                self.face(p, [lean(n); 4], x * 2.0, y * 2.0, id);
                if cut == 0.0 {
                    continue;
                }
                // The edges to the sides of the next axis, along the third.
                for side in [-1.0, 1.0] {
                    let mut n = [0.0; 3];
                    (n[k], n[a]) = (end * 0.707, side * 0.707);
                    let (high, low) = (half[k], half[k] - cut);
                    let p = [at(side * x, -y, high), at(side * half[a], -y, low), at(side * half[a], y, low), at(side * x, y, high)];
                    self.face(p, [lean(n); 4], cut, y * 2.0, id);
                }
            }
        }
    }

    /// A square beam between two points of one long side.
    fn beam(&mut self, a: V3, b: V3, half: f32, id: block::Id) {
        let (from, to) = if a[2] < b[2] { (a, b) } else { (b, a) };
        let way = sub(to, from);
        self.tilted(scale(add(from, to), 0.5), [half, half, length(way) * 0.5], id, -atan2(way[1], way[2]));
    }

    /// Both sides of the vehicle at once.
    fn pair(&mut self, [x, y, z]: V3, half: V3, id: block::Id) {
        self.part([x, y, z], half, id);
        self.part([-x, y, z], half, id);
    }

    fn round(&mut self, middle: V3, r: Round, id: block::Id) {
        let sides = if self.near { r.sides } else { (r.sides / 2).max(5) };
        let way = scale(r.axes[2], r.half);
        let spoke = |i: usize| {
            let (s, c) = sin_cos((r.arc.0 + (r.arc.1 - r.arc.0) * i as f32 / sides as f32) * TURN);
            add(scale(r.axes[0], c), scale(r.axes[1], s))
        };
        let long = TURN * r.outer / sides as f32;
        for i in 0..sides {
            let (m, n) = (spoke(i), spoke(i + 1));
            let at = |d: V3, radius: f32, end: f32| add(middle, add(scale(d, radius), scale(way, end)));
            self.face([at(m, r.outer, -1.0), at(n, r.outer, -1.0), at(n, r.outer, 1.0), at(m, r.outer, 1.0)], [m, n, n, m], long, r.half * 2.0, id);
            if r.inner > 0.0 {
                let (a, b) = (scale(m, -1.0), scale(n, -1.0));
                self.face([at(m, r.inner, -1.0), at(n, r.inner, -1.0), at(n, r.inner, 1.0), at(m, r.inner, 1.0)], [a, b, b, a], long, r.half * 2.0, id);
            }
            for end in [-1.0, 1.0] {
                self.face([at(m, r.inner, end), at(m, r.outer, end), at(n, r.outer, end), at(n, r.inner, end)], [scale(r.axes[2], end); 4], r.outer - r.inner, long, id);
            }
        }
    }

    /// A solid round part along one axis of the vehicle.
    fn tube(&mut self, middle: V3, axis: usize, radius: f32, half: f32, id: block::Id) {
        let unit = |k: usize| core::array::from_fn(|i| (i == k % 3) as u8 as f32);
        let sides = if radius > 0.2 { 28 } else if radius > 0.05 { 16 } else { 8 };
        self.round(middle, Round { axes: [unit(axis + 1), unit(axis + 2), unit(axis)], outer: radius, inner: 0.0, half, arc: (0.0, 1.0), sides }, id);
    }

    /// A bowl on top of a tube.
    fn dome(&mut self, middle: V3, radius: f32, id: block::Id) {
        let rings = if self.near { 5 } else { 2 };
        for i in 0..rings {
            let (s, c) = sin_cos((i as f32 + 0.5) / rings as f32 * TURN / 4.0);
            let half = radius / rings as f32 * 0.5;
            self.tube(add(middle, [0.0, s * radius * 0.8, 0.0]), 1, c * radius, half, id);
        }
    }

    /// A curved roof along the vehicle.
    fn roof(&mut self, top: f32, z: f32, wide: f32, half: f32) {
        let radius = wide * 1.35;
        let r = Round { axes: [[0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]], outer: radius, inner: radius - 0.035, half, arc: (-0.132, 0.132), sides: 10 };
        self.round([0.0, top - radius, z], r, DARK);
    }

    /// Spoked wheels on their axle.
    fn wheels(&mut self, z: f32, radius: f32, share: f32) {
        // Ahead is -z: rolling on turns the top to there.
        let angle = -self.at.roll * share;
        let turned = |angle: f32| {
            let (s, c) = sin_cos(angle);
            [[0.0, c, s], [0.0, -s, c], [1.0, 0.0, 0.0]]
        };
        for x in [-0.33, 0.33f32] {
            let middle = [x, radius, z];
            let part = |outer, inner, half, sides| Round { axes: turned(angle), outer, inner, half, arc: (0.0, 1.0), sides };
            self.round(middle, part(radius, radius * 0.86, 0.034, 24), METAL);
            // The flange runs inside of the rail.
            self.round([x - 0.036 * x.signum(), radius, z], part(radius + 0.025, radius * 0.86, 0.008, 24), METAL);
            self.round(middle, part(radius * 0.87, radius * 0.74, 0.024, 20), RED);
            self.round(middle, part(radius * 0.24, 0.0, 0.04, 12), RED);
            self.round(middle, part(radius * 0.12, 0.0, 0.052, 8), METAL);
            if !self.near {
                self.round(middle, part(radius * 0.75, 0.0, 0.008, 10), RED);
                continue;
            }
            for i in 0..8 {
                let turn = angle + i as f32 / 8.0 * TURN;
                let (s, c) = sin_cos(turn);
                let far = radius * 0.49;
                self.tilted([x, radius + c * far, z + s * far], [0.012, radius * 0.27, 0.016], RED, turn);
            }
        }
        self.tube([0.0, radius, z], 0, 0.03, 0.31, DARK);
    }

    fn buffers(&mut self, end: f32) {
        let way = end.signum();
        self.part([0.0, 0.42, end - 0.03 * way], [0.43, 0.08, 0.03], RED);
        for x in [-0.28, 0.28] {
            self.tube([x, 0.42, end + 0.02 * way], 2, 0.05, 0.03, DARK);
            self.tube([x, 0.42, end + 0.055 * way], 2, 0.03, 0.03, METAL);
            self.tube([x, 0.42, end + 0.09 * way], 2, 0.075, 0.01, METAL);
        }
        // Hook and chain.
        self.part([0.0, 0.42, end + 0.03 * way], [0.02, 0.035, 0.045], METAL);
        for i in 0..3 {
            self.tube([0.0, 0.37 - i as f32 * 0.045, end + 0.05 * way], i % 2 * 2, 0.022, 0.008, METAL);
        }
    }

    /// Lumps heaped up in a box: half its size, and how full it is.
    fn heap(&mut self, middle: V3, half: [f32; 2], high: f32, id: block::Id, full: f32) {
        self.part([middle[0], middle[1] + high * 0.5, middle[2]], [half[0], high * 0.5, half[1]], id);
        if !self.near {
            return;
        }
        const LUMP: f32 = 0.065;
        let (nx, nz) = ((half[0] / LUMP / 1.5) as i32, (half[1] / LUMP / 1.5) as i32);
        for (i, k) in (-nx..=nx).flat_map(|i| (-nz..=nz).map(move |k| (i, k))) {
            let n = (i * 7919 + k * 104_729 + 77_777) as u32;
            let odd = |shift: u32| (n.wrapping_mul(2_654_435_761) >> shift & 255) as f32 / 255.0 - 0.5;
            let (x, z) = (i as f32 / nx.max(1) as f32, k as f32 / nz.max(1) as f32);
            let rise = (1.0 - x * x) * (1.0 - z * z) * 0.13 * full;
            let size = LUMP * (0.8 + odd(3) * 0.5);
            let at = [middle[0] + x * (half[0] - LUMP), middle[1] + high + rise + odd(9) * 0.02, middle[2] + z * (half[1] - LUMP)];
            self.tilted(at, [size, size * 0.8, size * 0.9], id, odd(16) * 2.4);
        }
    }

    fn lamp(&mut self, [x, y, z]: V3, way: f32) {
        self.tube([x, y, z], 2, 0.075, 0.06, DARK);
        self.tube([x, y, z + 0.062 * way], 2, 0.08, 0.012, CABLE);
        self.tube([x, y, z + 0.072 * way], 2, 0.06, 0.006, FLAME);
        self.tube([x, y + 0.09, z], 1, 0.03, 0.02, DARK);
    }

    fn engine(&mut self) {
        let (half, over) = size(LOCO);
        let end = half + over;
        self.pair([0.24, 0.4, 0.0], [0.03, 0.07, end - 0.05], RED);
        self.part([0.0, 0.42, 0.0], [0.22, 0.04, end - 0.06], DARK);
        self.buffers(-end + 0.03);
        self.buffers(end - 0.03);
        for z in [-0.78, -0.14, 0.5] {
            self.wheels(z, 0.27, 1.0);
        }
        // Cylinders, and the rods that drive the wheels.
        for (x, shift) in [(0.41, 0.0), (-0.41, TURN / 4.0)] {
            let side: f32 = if x > 0.0 { 1.0 } else { -1.0 };
            let (s, c) = sin_cos(-self.at.roll + shift);
            let (y, z) = (0.27 + c * 0.13, s * 0.13);
            self.part([x, y, -0.14 + z], [0.012, 0.024, 0.68], METAL);
            for wheel in [-0.78, -0.14, 0.5] {
                self.tube([x + 0.012 * side, y, wheel + z], 0, 0.04, 0.02, METAL);
            }
            // The piston goes straight, its rod swings to the crank.
            let cross = -0.72 + z;
            let lean = atan2(y - 0.3, 0.58);
            self.tilted([x + 0.034 * side, (y + 0.3) * 0.5, cross + 0.29], [0.012, 0.02, 0.3], METAL, -lean);
            self.part([x + 0.034 * side, 0.3, cross], [0.022, 0.04, 0.04], METAL);
            self.tube([x + 0.034 * side, 0.3, cross - 0.17], 2, 0.014, 0.17, METAL);
            self.tube([x + 0.02 * side, 0.32, -1.16], 2, 0.105, 0.15, LOCO);
            for face in [-1.31, -1.01] {
                self.tube([x + 0.02 * side, 0.32, face], 2, 0.115, 0.014, METAL);
            }
            self.part([x + 0.0 * side, 0.46, -1.16], [0.07, 0.05, 0.13], LOCO);
            // Steps up to the cab.
            for step in [0.17, 0.33] {
                self.part([x, step, 0.98], [0.06, 0.01, 0.1], DARK);
            }
            self.part([x + 0.04 * side, 0.32, 0.88], [0.012, 0.18, 0.012], DARK);
            self.part([x + 0.04 * side, 0.32, 1.08], [0.012, 0.18, 0.012], DARK);
            // Splashers, a tank along the boiler and a rail to hold on.
            self.part([x * 1.03, 0.55, -0.42], [0.085, 0.014, 0.9], DARK);
            self.part([x * 1.23, 0.55, -0.42], [0.008, 0.02, 0.9], CABLE);
            self.tube([x * 0.86, 0.98, -0.42], 2, 0.012, 0.82, CABLE);
            for z in [-1.18, -0.68, -0.16, 0.34] {
                self.tube([x * 0.82, 0.98, z], 0, 0.014, 0.03, CABLE);
            }
            self.tube([x * 0.7, 0.66, -0.4], 2, 0.018, 0.75, CABLE);
        }
        // Boiler with brass bands, smokebox and its door.
        self.tube([0.0, 0.86, -0.38], 2, 0.31, 0.78, LOCO);
        for z in [-1.03, -0.72, -0.26, 0.2] {
            self.tube([0.0, 0.86, z], 2, 0.316, 0.014, CABLE);
        }
        self.tube([0.0, 0.86, -1.2], 2, 0.325, 0.16, DARK);
        self.tube([0.0, 0.86, -1.37], 2, 0.33, 0.012, METAL);
        self.tube([0.0, 0.86, -1.385], 2, 0.25, 0.014, DARK);
        for y in [0.78, 0.94] {
            self.part([0.06, y, -1.403], [0.19, 0.014, 0.006], METAL);
        }
        self.tube([0.0, 0.86, -1.42], 2, 0.035, 0.022, CABLE);
        self.tilted([0.0, 0.86, -1.445], [0.012, 0.075, 0.008], METAL, 0.0);
        if self.near {
            for i in 0..18 {
                let (s, c) = sin_cos(i as f32 / 18.0 * TURN);
                self.tube([s * 0.292, 0.86 + c * 0.292, -1.383], 2, 0.011, 0.008, METAL);
            }
        }
        self.part([0.0, 0.57, -1.18], [0.2, 0.08, 0.16], DARK);
        // Chimney with a wider foot and a brass crown.
        self.tube([0.0, 1.2, -1.18], 1, 0.135, 0.04, DARK);
        self.tube([0.0, 1.38, -1.18], 1, 0.09, 0.2, DARK);
        self.tube([0.0, 1.585, -1.18], 1, 0.125, 0.03, CABLE);
        self.tube([0.0, 1.62, -1.18], 1, 0.105, 0.01, DARK);
        // Domes for steam and sand, whistle and valves.
        self.tube([0.0, 1.2, -0.5], 1, 0.14, 0.07, CABLE);
        self.dome([0.0, 1.26, -0.5], 0.14, CABLE);
        self.tube([0.0, 1.19, -0.86], 1, 0.09, 0.05, LOCO);
        self.dome([0.0, 1.23, -0.86], 0.09, LOCO);
        self.tube([0.12, 1.22, 0.08], 1, 0.022, 0.06, CABLE);
        self.tube([0.12, 1.32, 0.08], 1, 0.032, 0.035, CABLE);
        for x in [-0.12, -0.04] {
            self.tube([x, 1.21, 0.1], 1, 0.02, 0.06, CABLE);
        }
        self.lamp([0.0, 1.27, -1.38], -1.0);
        self.cab();
    }

    fn cab(&mut self) {
        self.part([0.0, 0.5, 0.9], [0.42, 0.03, 0.52], WOOD_PLANKS);
        for x in [-0.44, 0.44f32] {
            let out = x + 0.024 * x.signum();
            self.part([x, 0.8, 0.88], [0.022, 0.32, 0.46], LOCO);
            // Brass lines and the number of the engine.
            for (y, z, h, l) in [(1.05, 0.88, 0.006, 0.39), (0.56, 0.88, 0.006, 0.39), (0.805, 0.49, 0.25, 0.006), (0.805, 1.27, 0.25, 0.006)] {
                self.part([out, y, z], [0.004, h, l], CABLE);
            }
            self.part([out, 0.81, 0.88], [0.006, 0.07, 0.15], CABLE);
            self.part([out + 0.004 * x.signum(), 0.81, 0.88], [0.005, 0.052, 0.13], RED);
            self.part([x, 1.13, 0.88], [0.034, 0.016, 0.47], CABLE);
            for z in [0.44, 1.32] {
                self.tube([x, 1.48, z], 1, 0.022, 0.36, DARK);
            }
            self.tube([out + 0.025 * x.signum(), 0.98, 1.34], 1, 0.012, 0.36, CABLE);
            self.part([x * 0.7, 0.98, 0.42], [0.12, 0.46, 0.018], LOCO);
        }
        self.part([0.0, 1.85, 0.42], [0.42, 0.04, 0.018], LOCO);
        self.roof(1.98, 0.87, 0.52, 0.58);
        // The end of the boiler with door, gauges and pipes.
        self.tube([0.0, 0.92, 0.44], 2, 0.3, 0.02, DARK);
        self.round([0.0, 0.78, 0.465], Round { axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], outer: 0.13, inner: 0.1, half: 0.012, arc: (0.0, 1.0), sides: 16 }, METAL);
        self.tube([0.0, 0.78, 0.462], 2, 0.1, 0.008, if self.at.burns { FLAME } else { DARK });
        for (x, part) in [(-0.09, self.at.steam), (0.09, self.at.water)] {
            self.tube([x, 1.08, 0.475], 2, 0.055, 0.014, CABLE);
            self.tube([x, 1.08, 0.49], 2, 0.045, 0.003, block::SNOW);
            let (s, c) = sin_cos((part - 0.5) * 4.0);
            self.part([x + s * 0.018, 1.08 + c * 0.018, 0.495], [0.005, 0.018, 0.002], RED);
        }
        self.tube([0.0, 1.17, 0.47], 0, 0.012, 0.2, CABLE);
        self.tilted([0.2, 1.0, 0.52], [0.01, 0.11, 0.01], METAL, 0.5);
        self.tube([0.2, 1.1, 0.57], 0, 0.02, 0.02, RED);
        // Bunker behind the driver.
        self.part([0.0, 0.76, 1.36], [0.42, 0.28, 0.018], LOCO);
        self.part([0.0, 0.7, 1.1], [0.42, 0.18, 0.014], WOOD_LOG);
        if self.at.coal > 0 {
            let full = self.at.coal as f32 / 32.0;
            self.heap([0.0, 0.53, 1.23], [0.4, 0.11], 0.08 + full * 0.22, DARK, full);
        }
    }

    fn frame(&mut self, kind: block::Id) -> f32 {
        let (half, over) = size(kind);
        let end = half + over;
        self.pair([0.27, 0.37, 0.0], [0.03, 0.055, end - 0.06], DARK);
        self.part([0.0, 0.39, 0.0], [0.24, 0.03, end - 0.06], DARK);
        self.buffers(-end + 0.03);
        self.buffers(end - 0.03);
        for z in [-half, half] {
            self.wheels(z, 0.2, 1.35);
            // Boxes of the axles under their springs.
            self.pair([0.4, 0.2, z], [0.03, 0.05, 0.05], DARK);
            for i in 0..3 {
                self.pair([0.4, 0.275 + i as f32 * 0.018, z], [0.022, 0.007, 0.1 + i as f32 * 0.045], METAL);
            }
        }
        end - 0.05
    }

    fn coach(&mut self) {
        let end = self.frame(COACH);
        self.part([0.0, 0.46, 0.0], [0.46, 0.03, end], WOOD_PLANKS);
        self.pair([0.5, 0.3, 0.0], [0.05, 0.012, 0.55], WOOD_PLANKS);
        for z in [-0.45, 0.45] {
            self.pair([0.47, 0.38, z], [0.01, 0.08, 0.012], DARK);
        }
        self.pair([0.45, 0.76, 0.0], [0.02, 0.27, end], COACH);
        for z in [-end, end] {
            self.part([0.0, 0.76, z], [0.45, 0.27, 0.02], COACH);
            self.part([0.0, 1.05, z], [0.46, 0.016, 0.03], CABLE);
            self.tube([0.3, 0.85, z + 0.05 * z.signum()], 1, 0.011, 0.24, CABLE);
        }
        // Panels with golden lines, a rail to lean on.
        for x in [-0.472, 0.472] {
            for i in -1..=1 {
                let z = i as f32 * end * 0.667;
                for y in [0.58, 0.96] {
                    self.part([x, y, z], [0.004, 0.006, end * 0.27], CABLE);
                }
                for side in [-1.0, 1.0] {
                    self.part([x, 0.77, z + side * end * 0.27], [0.004, 0.19, 0.006], CABLE);
                }
            }
        }
        self.pair([0.45, 1.05, 0.0], [0.034, 0.016, end + 0.02], CABLE);
        for z in [-end, -end / 3.0, end / 3.0, end] {
            self.pair([0.45, 1.39, z], [0.022, 0.33, 0.026], COACH);
        }
        self.pair([0.45, 1.68, 0.0], [0.024, 0.06, end + 0.02], COACH);
        for z in [-end, end] {
            self.part([0.0, 1.7, z], [0.45, 0.06, 0.02], COACH);
        }
        self.roof(1.9, 0.0, 0.54, end + 0.09);
        for z in [-0.62, 0.0, 0.7] {
            self.part([0.0, 0.62, z], [0.41, 0.03, 0.14], WOOD_PLANKS);
            self.part([0.0, 0.665, z], [0.39, 0.018, 0.125], LOCO);
            self.tilted([0.0, 0.83, z + 0.15], [0.41, 0.16, 0.014], WOOD_PLANKS, 0.12);
            self.pair([0.36, 0.55, z], [0.014, 0.06, 0.11], DARK);
        }
        for z in [-0.4, 0.4] {
            self.tube([0.0, 1.78, z], 1, 0.008, 0.08, CABLE);
            self.tube([0.0, 1.69, z], 1, 0.05, 0.012, CABLE);
            self.tube([0.0, 1.645, z], 1, 0.034, 0.034, FLAME);
        }
    }

    /// The track wagon: stacks of rails, and a crane that carries the next
    /// ones over the front.
    fn layer(&mut self) {
        let end = self.frame(LAYER);
        self.part([0.0, 0.46, 0.0], [0.46, 0.03, end], WOOD_PLANKS);
        self.pair([0.47, 0.44, 0.0], [0.015, 0.05, end], LAYER);
        // Rails of the supply, layer on layer.
        let rows = (self.at.load.1 as f32 / STOCK as f32 * 6.0).min(6.0);
        for row in 0..rows as usize + (rows > 0.0) as usize {
            let y = 0.53 + row as f32 * 0.07;
            for z in [-0.1, 0.35, 0.8] {
                self.part([0.0, y, z], [0.33, 0.012, 0.03], WOOD_LOG);
            }
            for i in -3..=3 {
                self.part([i as f32 * 0.092, y + 0.036, 0.36], [0.018, 0.022, 0.66], METAL);
            }
        }
        for z in [-0.18, 0.9] {
            self.pair([0.41, 0.76, z], [0.016, 0.27, 0.016], DARK);
        }
        self.crane();
    }

    /// The crane of the track wagon: two lattice girders on splayed legs, a
    /// winch in its house at the back, and a trolley that runs between them.
    fn crane(&mut self) {
        const SIDE: f32 = 0.34;
        const LOW: f32 = 1.5;
        const HIGH: f32 = 1.84;
        const BACK: f32 = 1.06;
        const STEP: f32 = 0.34;
        const TIP: f32 = BACK - 9.5 * STEP;
        // The upper beam comes down to the lower one at the tip.
        let top = |z: f32| if z < -1.2 { HIGH - (-1.2 - z) / (-1.2 - TIP) * (HIGH - LOW - 0.07) } else { HIGH };
        for x in [-SIDE, SIDE] {
            self.beam([x, LOW, BACK], [x, LOW, TIP], 0.028, LAYER);
            self.beam([x, HIGH, BACK], [x, HIGH, -1.2], 0.022, LAYER);
            self.beam([x, HIGH, -1.2], [x, top(TIP), TIP], 0.022, LAYER);
            self.beam([x, LOW, BACK], [x, HIGH, BACK], 0.02, LAYER);
            for i in 0..9 {
                let (a, m, b) = (BACK - i as f32 * STEP, BACK - (i as f32 + 0.5) * STEP, BACK - (i as f32 + 1.0) * STEP);
                self.beam([x, LOW, a], [x, top(m), m], 0.012, LAYER);
                self.beam([x, top(m), m], [x, LOW, b], 0.012, LAYER);
            }
            // Legs that stand wide, on plates.
            for (z, wide) in [(-0.42, 0.2), (0.84, 0.18)] {
                let x = x + 0.07 * x.signum();
                for foot in [z - wide, z + wide] {
                    self.beam([x, 0.48, foot], [x, LOW, z], 0.026, LAYER);
                    self.part([x, 0.5, foot], [0.045, 0.014, 0.06], DARK);
                }
                self.part([x, 0.9, z], [0.018, 0.018, wide * 0.62], LAYER);
                self.part([x - 0.03 * x.signum(), LOW - 0.02, z], [0.05, 0.07, 0.09], DARK);
            }
        }
        for z in [-1.2, -0.42, 0.3] {
            self.part([0.0, HIGH, z], [SIDE, 0.018, 0.018], LAYER);
        }
        // The end is striped, so nobody walks into it.
        for i in 0..8 {
            self.part([(i as f32 - 3.5) * 0.095, LOW, TIP - 0.03], [0.0475, 0.05, 0.022], if i % 2 == 0 { DARK } else { LAYER });
        }
        // House of the winch, with vents and an exhaust.
        self.part([0.0, HIGH + 0.03, 0.8], [0.37, 0.016, 0.3], DARK);
        self.part([0.0, HIGH + 0.15, 0.86], [0.35, 0.11, 0.24], LAYER);
        self.tilted([0.0, HIGH + 0.285, 0.85], [0.39, 0.014, 0.3], DARK, -0.1);
        for i in 0..3 {
            self.pair([0.353, HIGH + 0.1 + i as f32 * 0.045, 0.86], [0.006, 0.012, 0.14], DARK);
        }
        self.tube([0.22, HIGH + 0.36, 0.98], 1, 0.024, 0.1, DARK);
        self.tube([0.0, HIGH + 0.12, 0.54], 0, 0.07, 0.2, CABLE);
        for x in [-0.21, 0.21] {
            self.tube([x, HIGH + 0.12, 0.54], 0, 0.1, 0.012, DARK);
        }
        // The trolley runs out with a piece of track and comes back empty.
        let way = self.at.roll / TURN;
        let out = if way < 0.6 { way / 0.6 } else { (1.0 - way) / 0.4 };
        let z = -0.72 - out * 1.1;
        self.part([0.0, LOW + 0.06, z], [0.26, 0.03, 0.12], DARK);
        for z in [z - 0.08, z + 0.08] {
            self.pair([0.29, LOW + 0.06, z], [0.03, 0.012, 0.012], METAL);
            for x in [-0.3, 0.3] {
                self.tube([x, LOW + 0.066, z], 0, 0.038, 0.014, METAL);
            }
        }
        for x in [-0.1, 0.1] {
            self.tube([x, LOW + 0.12, z], 0, 0.05, 0.014, METAL);
            self.beam([x, HIGH + 0.06, 0.52], [x, LOW + 0.16, z], 0.006, DARK);
        }
        // Block, hook and a spreader that keeps the track level.
        let loaded = way < 0.6 && self.at.load.1 > 0;
        let low = if loaded { 0.72 - out * 0.36 } else { 1.12 };
        for x in [-0.05, 0.05] {
            self.tube([x, (LOW + low + 0.2) * 0.5, z], 1, 0.006, (LOW - low - 0.2) * 0.5, DARK);
        }
        self.part([0.0, low + 0.2, z], [0.075, 0.06, 0.035], RED);
        self.part([0.0, low + 0.1, z], [0.026, 0.026, 0.36], LAYER);
        for z in [z - 0.33, z + 0.33] {
            self.part([0.0, low + 0.1, z], [0.31, 0.018, 0.022], LAYER);
            for x in [-0.3, 0.3] {
                self.tube([x, low + 0.05, z], 1, 0.007, 0.05, DARK);
            }
        }
        if loaded {
            self.pair([0.3, low - 0.02, z], [0.018, 0.03, 0.42], METAL);
            for k in [-0.3, -0.1, 0.1, 0.3] {
                self.part([0.0, low - 0.065, z + k], [0.42, 0.018, 0.05], WOOD_LOG);
            }
        }
        // Lanterns for the night.
        for x in [-0.42, 0.42] {
            self.tube([x, 1.3, -0.52], 2, 0.05, 0.03, DARK);
            self.tube([x, 1.3, -0.555], 2, 0.036, 0.008, FLAME);
        }
    }

    fn hopper(&mut self) {
        let end = self.frame(HOPPER);
        self.part([0.0, 0.47, 0.0], [0.42, 0.04, end], HOPPER);
        self.pair([0.45, 0.76, 0.0], [0.018, 0.29, end], HOPPER);
        for z in [-end, end] {
            self.part([0.0, 0.76, z], [0.45, 0.29, 0.018], HOPPER);
            self.pair([0.24, 0.76, z + 0.03 * z.signum()], [0.022, 0.29, 0.014], DARK);
        }
        for i in -2..=2 {
            let z = i as f32 * end * 0.48;
            self.pair([0.485, 0.76, z], [0.018, 0.29, 0.022], DARK);
            if self.near {
                for y in [0.54, 0.7, 0.86, 1.0] {
                    for x in [-0.505, 0.505] {
                        self.tube([x, y, z], 0, 0.013, 0.008, METAL);
                    }
                }
            }
        }
        self.pair([0.455, 1.06, 0.0], [0.045, 0.018, end + 0.04], DARK);
        for z in [-end, end] {
            self.part([0.0, 1.06, z], [0.42, 0.018, 0.045], DARK);
        }
        // Wheel of the brake.
        self.tube([0.36, 1.2, end + 0.06], 1, 0.01, 0.2, METAL);
        self.round([0.36, 1.4, end + 0.06], Round { axes: [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]], outer: 0.085, inner: 0.065, half: 0.01, arc: (0.0, 1.0), sides: 14 }, RED);
        self.part([0.36, 1.4, end + 0.06], [0.07, 0.006, 0.01], RED);
        let (id, count) = self.at.load;
        if count > 0 {
            let full = count as f32 / LOAD as f32;
            let id = match id {
                block::COAL_ORE => DARK,
                id if block::is_slim(id) => WOOD_PLANKS,
                id => id,
            };
            self.heap([0.0, 0.5, 0.0], [0.43, end - 0.02], 0.06 + full * 0.44, id, full);
        }
    }
}

impl Movers {
    pub fn vehicle(&mut self, seen: &Seen) {
        // Without a graphics card every corner costs time.
        if self.gaze.misses(seen.pos) {
            return;
        }
        let near = libgl_client::get_hw_backend() && length(sub(seen.pos, self.eye)) < NEAR;
        self.vertices.reserve(if near { 9000 } else { 3000 } * FLOATS_PER_VERTEX);
        let mut frame = Frame { out: self, at: seen, near };
        match seen.kind {
            LOCO => frame.engine(),
            COACH => frame.coach(),
            LAYER => frame.layer(),
            EXPRESS => frame.express(),
            SALOON => frame.saloon(),
            _ => frame.hopper(),
        }
    }
}
