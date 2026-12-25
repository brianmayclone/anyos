//! Bubbles of those who breathe out under water. They grow while they rise,
//! dance a little and burst at the surface.

use alloc::vec::Vec;

use libgl_client as gl;

use super::compile_program;
use super::shaders::{FS_BUBBLE, VS_SMOKE};
use super::smoke::{discs, Disc};
use crate::block;
use crate::diving::RHYTHM;
use crate::math::*;
use crate::world::World;

struct Bubble {
    pos: V3,
    size: f32,
    age: f32,
}

/// Somebody under water.
pub struct Diver {
    pub id: u32,
    pub mouth: V3,
    /// Breathes from a bottle. Without one only little escapes.
    pub bottle: bool,
}

pub struct Bubbles {
    program: u32,
    vbo: u32,
    list: Vec<Bubble>,
    clock: f32,
    last: u32,
    random: Random,
}

const MOST: usize = 160;

impl Bubbles {
    pub fn new() -> Self {
        let mut ids = [0u32; 1];
        gl::gen_buffers(1, &mut ids);
        Self { program: compile_program(VS_SMOKE, FS_BUBBLE), vbo: ids[0], list: Vec::new(), clock: 0.0, last: 0, random: Random(0xB0BB1E) }
    }

    /// Returns who breathes out just now.
    pub fn step(&mut self, world: &World, divers: &[Diver], now: u32) -> Vec<u32> {
        let dt = (now.wrapping_sub(self.last) as f32 * 0.001).min(0.1);
        self.last = now;
        let before = self.clock;
        self.clock = (self.clock + dt) % (RHYTHM * 1024.0);
        let mut out = Vec::new();
        for d in divers {
            // Everybody has an own beat.
            let beat = |t: f32| (t + d.id as f32 * 1.3) / RHYTHM;
            let phase = beat(self.clock) - floor(beat(self.clock)) as f32;
            if floor(beat(before)) != floor(beat(self.clock)) {
                out.push(d.id);
            }
            let rate = if phase > 0.3 { 0.6 } else if d.bottle { 34.0 } else { 9.0 };
            if self.random.unit() < rate * dt && self.list.len() < MOST {
                let size = 0.006 + self.random.unit() * self.random.unit() * if d.bottle { 0.03 } else { 0.014 };
                self.list.push(Bubble { pos: add(d.mouth, self.random.vector(0.06)), size, age: self.random.unit() * 6.0 });
            }
        }
        self.list.retain_mut(|b| {
            b.age += dt;
            let (s, c) = sin_cos(b.age * 7.0);
            // Large ones are faster.
            b.pos = add(b.pos, scale([s * 0.16, 0.7 + b.size * 16.0, c * 0.16], dt));
            b.size += b.size * 0.09 * dt;
            let [x, y, z] = cell(b.pos);
            world.get_block(x, y, z) == block::WATER && b.age < 20.0
        });
        out
    }

    /// `color` is the light in the water.
    pub fn draw(&self, mvp: &[f32; 16], eye: V3, right: V3, up: V3, color: V3) {
        let list = self.list.iter().map(|b| {
            let (s, _) = sin_cos(b.age * 11.0);
            let near = ((length(sub(b.pos, eye)) - 0.25) * 3.0).clamp(0.0, 1.0);
            // Water presses them flat.
            Disc { pos: b.pos, wide: b.size * (1.0 + s * 0.1), high: b.size * (0.8 - s * 0.08), light: 1.0, dense: near }
        });
        discs(self.program, self.vbo, list.collect(), mvp, eye, right, up, color);
    }
}
