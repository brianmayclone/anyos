//! Smoke and steam of the engines: soft puffs that rise, grow and fade.

use alloc::vec::Vec;
use libgl_client as gl;

use super::compile_program;
use super::shaders::{FS_SMOKE, VS_SMOKE};
use crate::block::LOCO;
use crate::math::*;
use crate::physics::train::Seen;

const MOST: usize = 420;
/// Place, corner of the disc, brightness and opacity of a corner.
const FLOATS: usize = 7;

struct Puff {
    pos: V3,
    vel: V3,
    age: f32,
    life: f32,
    /// Radius at the start and what it gains in a second.
    size: f32,
    grows: f32,
    /// White steam is 1, coal smoke is dark.
    light: f32,
    dense: f32,
}

pub struct Smoke {
    program: u32,
    vbo: u32,
    puffs: Vec<Puff>,
    /// Way of the wheels since the last beat of an engine, by its number.
    beats: Vec<(u32, f32)>,
    random: Random,
    then: u32,
}

impl Smoke {
    pub fn new() -> Self {
        let mut ids = [0u32; 1];
        gl::gen_buffers(1, &mut ids);
        Self { program: compile_program(VS_SMOKE, FS_SMOKE), vbo: ids[0], puffs: Vec::new(), beats: Vec::new(), random: Random(11), then: 0 }
    }

    fn puff(&mut self, pos: V3, vel: V3, life: f32, size: f32, grows: f32, light: f32, dense: f32) {
        if self.puffs.len() >= MOST {
            self.puffs.remove(0);
        }
        let vel = add(vel, self.random.vector(0.45));
        self.puffs.push(Puff { pos: add(pos, self.random.vector(0.03)), vel, age: 0.0, life, size, grows, light, dense });
    }

    /// Let the engines breathe. `eye` is where somebody looks from.
    pub fn step(&mut self, seen: &[Seen], fires: &[V3], eye: V3, wind: f32, now: u32) {
        let dt = (now.wrapping_sub(self.then) as f32 * 0.001).min(0.1);
        self.then = now;
        for p in &mut self.puffs {
            p.age += dt;
            let slow = 1.0 - (1.6 * dt).min(1.0);
            p.vel = [wind + (p.vel[0] - wind) * slow, 0.55 + (p.vel[1] - 0.55) * slow, p.vel[2] * slow];
            p.pos = add(p.pos, scale(p.vel, dt));
        }
        self.puffs.retain(|p| p.age < p.life);
        for &chimney in fires.iter().filter(|c| length(sub(**c, eye)) < 80.0) {
            if self.random.unit() < dt * 5.0 {
                self.puff(chimney, [0.0, 1.5, 0.0], 2.6, 0.06, 0.3, 0.42, 0.4);
            }
        }
        let before = core::mem::take(&mut self.beats);
        for s in seen.iter().filter(|s| s.kind == LOCO && length(sub(s.pos, eye)) < 120.0) {
            let mut way = before.iter().find(|b| b.0 == s.id).map_or(0.0, |b| b.1);
            way += s.speed.abs() * dt;
            let ahead = scale(s.turn.0[2], -s.speed * 0.75);
            let chimney = s.point([0.0, 1.68, -1.18]);
            // Four blows in one turn of the wheels, seen as two.
            if s.works && way > 0.8 {
                way = 0.0;
                let force = 2.6 + 9.0 / (4.0 + s.speed.abs());
                self.puff(chimney, add(ahead, [0.0, force, 0.0]), 3.8, 0.12, 0.62, 0.5, 0.42);
                self.puff(add(chimney, scale(ahead, 0.06)), add(scale(ahead, 0.9), [0.0, force * 0.82, 0.0]), 3.2, 0.1, 0.5, 0.66, 0.4);
                self.puff(chimney, add(ahead, [0.0, force * 0.8, 0.0]), 2.4, 0.12, 0.5, 0.95, 0.5);
            } else if s.burns && self.random.unit() < dt * 4.0 {
                self.puff(chimney, add(ahead, [0.0, 0.9, 0.0]), 3.0, 0.08, 0.22, 0.38, 0.35);
            }
            let slow = s.speed.abs() < 3.0;
            if s.works && slow && self.random.unit() < dt * 14.0 {
                // Steam from the cylinders when it pulls away.
                let side = if self.random.unit() < 0.5 { 1.0 } else { -1.0 };
                let out = s.turn.apply([side * 1.6, 0.1, -0.4]);
                self.puff(s.point([side * 0.48, 0.28, -1.3]), add(out, ahead), 1.3, 0.07, 0.5, 1.0, 0.45);
            }
            if s.whistles {
                self.puff(s.point([0.12, 1.34, 0.08]), add(ahead, [0.0, 3.4, 0.0]), 0.9, 0.05, 0.45, 1.0, 0.55);
            }
            self.beats.push((s.id, way));
        }
    }

    pub fn clear(&mut self) {
        self.puffs.clear();
    }

    pub fn draw(&self, mvp: &[f32; 16], eye: V3, right: V3, up: V3, color: V3) {
        if self.puffs.is_empty() {
            return;
        }
        let mut order: Vec<(f32, &Puff)> = self.puffs.iter().map(|p| (length(sub(p.pos, eye)), p)).collect();
        order.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut points: Vec<f32> = Vec::with_capacity(order.len() * 6 * FLOATS);
        for (far, p) in order {
            // Quick at first, then slower.
            let radius = p.size + p.grows * sqrt(p.age);
            let left = 1.0 - p.age / p.life;
            // It must not cover the whole view of a driver.
            let near = ((far - 0.5) / 2.0).clamp(0.0, 1.0);
            let dense = p.dense * left * near * (p.age * 14.0).min(1.0);
            for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let at = add(p.pos, add(scale(right, x * radius), scale(up, y * radius)));
                points.extend([at[0], at[1], at[2], x, y, p.light, dense]);
            }
        }
        gl::use_program(self.program);
        let at = |name| gl::get_uniform_location(self.program, name);
        gl::uniform_matrix4fv(at("uMVP"), false, mvp);
        gl::uniform3f(at("uColor"), color[0], color[1], color[2]);
        gl::bind_buffer(gl::GL_ARRAY_BUFFER, self.vbo);
        gl::buffer_data_f32(gl::GL_ARRAY_BUFFER, &points, gl::GL_STATIC_DRAW);
        let (point, corner) = (gl::get_attrib_location(self.program, "aPosition") as u32, gl::get_attrib_location(self.program, "aPuff") as u32);
        gl::enable_vertex_attrib_array(point);
        gl::enable_vertex_attrib_array(corner);
        gl::vertex_attrib_pointer(point, 3, gl::GL_FLOAT, false, FLOATS as i32 * 4, 0);
        gl::vertex_attrib_pointer(corner, 4, gl::GL_FLOAT, false, FLOATS as i32 * 4, 12);
        gl::enable(gl::GL_BLEND);
        gl::disable(gl::GL_CULL_FACE);
        gl::depth_mask(false);
        gl::draw_arrays(gl::GL_TRIANGLES, 0, (points.len() / FLOATS) as i32);
        gl::depth_mask(true);
        gl::enable(gl::GL_CULL_FACE);
        gl::disable(gl::GL_BLEND);
        gl::disable_vertex_attrib_array(point);
        gl::disable_vertex_attrib_array(corner);
    }
}
