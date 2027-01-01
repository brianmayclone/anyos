//! Looks down on the island from any side.

use crate::math::*;
use crate::rules::island::{Ground, SIDE};
use crate::rules::land::{high, TOP};
use crate::rules::World;

pub struct Camera {
    pub at: V3,
    pub turn: f32,
    pub tilt: f32,
    pub far: f32,
    /// Where it is moving to, so that every movement is soft.
    pub goal: (V3, f32, f32, f32),
    pub size: [f32; 2],
}

const FOV: f32 = 0.62;

impl Camera {
    pub fn new() -> Self {
        let mid = SIDE as f32 / 2.0;
        let goal = ([mid, 0.0, mid], 0.7, 0.72, 34.0);
        Camera { at: goal.0, turn: goal.1, tilt: goal.2, far: goal.3, goal, size: [1.0; 2] }
    }
    pub fn step(&mut self, dt: f32) {
        let g = &mut self.goal;
        let most = SIDE as f32;
        (g.0[0], g.0[2]) = (g.0[0].clamp(0.0, most), g.0[2].clamp(0.0, most));
        g.2 = g.2.clamp(0.16, 1.45);
        g.3 = g.3.clamp(3.2, 95.0);
        let k = (dt * 9.0).min(1.0);
        self.at = mix3(self.at, g.0, k);
        self.turn = mix(self.turn, g.1, k);
        self.tilt = mix(self.tilt, g.2, k);
        self.far = mix(self.far, g.3, k);
    }
    /// Follow the ground, softly over steps and walls.
    pub fn follow(&mut self, world: &World) {
        let [x, _, z] = self.goal.0;
        let around = [[0.0, 0.0], [1.5, 0.0], [-1.5, 0.0], [0.0, 1.5], [0.0, -1.5]];
        self.goal.0[1] = around.iter().map(|d| world.height_at(x + d[0], z + d[1])).sum::<f32>() / 5.0;
    }
    /// Along the ground, as seen on the screen.
    pub fn slide(&mut self, right: f32, back: f32) {
        let (s, c) = (sin(self.goal.1), cos(self.goal.1));
        self.goal.0[0] += right * c + back * s;
        self.goal.0[2] += back * c - right * s;
    }
    pub fn eye(&self) -> V3 {
        let (s, c) = (sin(self.turn), cos(self.turn));
        add(self.at, scale([s * cos(self.tilt), sin(self.tilt), c * cos(self.tilt)], self.far))
    }
    pub fn view(&self) -> M4 {
        let near = (self.far * 0.05).max(0.2);
        mul(&perspective(FOV, self.size[0] / self.size[1], near, 420.0), &look(self.eye(), self.at))
    }
    /// How large one pixel is at this distance.
    pub fn pixel(&self, far: f32) -> f32 {
        2.0 * sin(FOV / 2.0) / cos(FOV / 2.0) * far.max(0.5) / self.size[1]
    }
    pub fn sight(&self) -> Sight {
        let m = self.view();
        let row = |k: usize| [m[k], m[k + 4], m[k + 8], m[k + 12]];
        let w = row(3);
        let edge = |k: usize, sign: f32| { let r = row(k); core::array::from_fn(|i| w[i] + sign * r[i]) };
        Sight([edge(0, 1.0), edge(0, -1.0), edge(1, 1.0), edge(1, -1.0)])
    }
    /// Direction through a point of the screen, -1 to 1 from left below.
    pub fn ray(&self, x: f32, y: f32) -> V3 {
        let f = normalize(sub(self.at, self.eye()));
        let s = normalize(cross(f, [0.0, 1.0, 0.0]));
        let u = cross(s, f);
        let t = sin(FOV / 2.0) / cos(FOV / 2.0);
        add(f, add(scale(s, x * t * self.size[0] / self.size[1]), scale(u, y * t)))
    }
    /// The place on the isle below a pixel: where the look first meets the
    /// ground, or else the sky as high as the valley.
    pub fn below(&self, world: &World, px: f32, py: f32) -> Option<[f32; 2]> {
        let end = self.ground(px, py)?;
        let ray = self.ray(px / self.size[0] * 2.0 - 1.0, 1.0 - py / self.size[1] * 2.0);
        let eye = self.eye();
        let flat = sqrt(ray[0] * ray[0] + ray[2] * ray[2]);
        let (top, low) = (high(TOP) + 0.1, high(0));
        let (first, last) = (((eye[1] - top) / -ray[1]).max(0.0), (eye[1] - low) / -ray[1]);
        // Small steps, so that no ridge is missed.
        let step = 0.05 / flat.max(0.2);
        let mut k = first;
        while k <= last {
            let p = [eye[0] + ray[0] * k, eye[1] + ray[1] * k, eye[2] + ray[2] * k];
            let (x, y) = (floor(p[0]) as i32, floor(p[2]) as i32);
            if world.field(x, y).ground != Ground::Sky && p[1] <= world.height_at(p[0], p[2]) {
                return Some([p[0], p[2]]);
            }
            k += step;
        }
        Some(end)
    }
    /// The place below a pixel if all were as flat as the valley.
    pub fn ground(&self, px: f32, py: f32) -> Option<[f32; 2]> {
        self.plane(0.0, px, py)
    }
    /// The same for a plane at another height.
    pub fn plane(&self, high: f32, px: f32, py: f32) -> Option<[f32; 2]> {
        let ray = self.ray(px / self.size[0] * 2.0 - 1.0, 1.0 - py / self.size[1] * 2.0);
        let eye = self.eye();
        if ray[1] > -0.01 {
            return None;
        }
        let k = (high - eye[1]) / ray[1];
        Some([eye[0] + ray[0] * k, eye[2] + ray[2] * k])
    }
    /// Pixel of a place in the world, if it is in front.
    pub fn screen(&self, p: V3) -> Option<[f32; 2]> {
        let m = self.view();
        let w = m[3] * p[0] + m[7] * p[1] + m[11] * p[2] + m[15];
        let q = point(&m, p);
        (w > 0.1).then(|| [(q[0] / w + 1.0) / 2.0 * self.size[0], (1.0 - q[1] / w) / 2.0 * self.size[1]])
    }
}

/// The four sides of what the camera sees.
pub struct Sight([[f32; 4]; 4]);

impl Sight {
    /// Whether some of the box between these corners may be on the screen.
    pub fn has(&self, lo: V3, hi: V3) -> bool {
        self.0.iter().all(|p| {
            let far = |k: usize| p[k] * if p[k] > 0.0 { hi[k] } else { lo[k] };
            far(0) + far(1) + far(2) + p[3] > 0.0
        })
    }
}

impl Default for Camera {
    fn default() -> Self {
        Self::new()
    }
}
