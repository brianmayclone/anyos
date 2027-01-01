//! Smoke and steam of the engines: soft puffs that rise, grow and fade.

use alloc::vec::Vec;
use libgl_client as gl;

use super::compile_program;
use super::shaders::{FS_SMOKE, VS_SMOKE};
use crate::block::LOCO;
use crate::math::*;
use crate::physics::train::Seen;

const MOST: usize = 420;
/// Tongues of flame at the same time.
const TONGUES: usize = 900;
const HOT: f32 = 4.0;
/// The violet of thin gas that is hotter than the sun.
const PLASMA: f32 = 8.0;
/// The water over a core is at most this much higher than its middle.
const SURFACE: f32 = 1.7;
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
    /// Out of the wind.
    calm: bool,
}

pub struct Smoke {
    program: u32,
    vbo: u32,
    puffs: Vec<Puff>,
    /// Way of the wheels since the last beat of an engine, by its number.
    beats: Vec<(u32, f32)>,
    random: Random,
    then: u32,
    /// Seconds of the last step.
    passed: f32,
    tongues: Vec<Puff>,
    /// Cores that shine in this picture: place, strength, and whether they
    /// have molten.
    pub shines: Vec<(V3, f32, bool)>,
    /// Tokamaks with burning gas: the middle, and how bright it is.
    pub rings: Vec<(V3, f32)>,
    /// Beams of lighthouses.
    pub beams: Vec<Disc>,
}

impl Smoke {
    pub fn new() -> Self {
        let mut ids = [0u32; 1];
        gl::gen_buffers(1, &mut ids);
        Self { program: compile_program(VS_SMOKE, FS_SMOKE), vbo: ids[0], puffs: Vec::new(), beats: Vec::new(), random: Random(11), then: 0, passed: 0.0, tongues: Vec::new(), shines: Vec::new(), rings: Vec::new(), beams: Vec::new() }
    }

    fn puff(&mut self, pos: V3, vel: V3, life: f32, size: f32, grows: f32, light: f32, dense: f32) {
        if self.puffs.len() >= MOST {
            self.puffs.remove(0);
        }
        let vel = add(vel, self.random.vector(0.45));
        self.puffs.push(Puff { pos: add(pos, self.random.vector(0.03)), vel, age: 0.0, life, size, grows, light, dense, calm: false });
    }

    /// Let the engines breathe. `eye` is where somebody looks from.
    pub fn step(&mut self, seen: &[Seen], fires: &[V3], eye: V3, wind: [f32; 2], now: u32) {
        let dt = (now.wrapping_sub(self.then) as f32 * 0.001).min(0.1);
        self.then = now;
        self.passed = dt;
        for p in &mut self.puffs {
            p.age += dt;
            let slow = 1.0 - (if p.calm { 0.5 } else { 1.6 } * dt).min(1.0);
            let (wind, up) = if p.calm { ([0.03, 0.05], 0.4) } else { (wind, 0.55) };
            p.vel = [wind[0] + (p.vel[0] - wind[0]) * slow, up + (p.vel[1] - up) * slow, wind[1] + (p.vel[2] - wind[1]) * slow];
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

    /// A thin ribbon that rises indoors, wavers and spreads. Now and then it
    /// swells for a moment.
    pub fn reek(&mut self, at: V3, night: bool) {
        // By night the lamps light it.
        let (light, thin) = if night { (10.0, 0.4) } else { (1.1, 1.0) };
        let t = (self.then % 3_600_000) as f32 * 0.001 + at[0] * 3.0;
        let swell = sin_cos(t * 0.63).0.max(0.0);
        let swell = swell * swell * swell;
        if self.random.unit() > self.passed * (13.0 + 9.0 * swell) {
            return;
        }
        if self.puffs.len() >= MOST {
            self.puffs.remove(0);
        }
        // What leaves at the same time goes the same way.
        let sway = [sin_cos(t * 0.9).0 * 0.13 + sin_cos(t * 2.3).0 * 0.05, 0.0, 0.07 + sin_cos(t * 0.7 + 1.0).0 * 0.06];
        let vel = add(add(sway, [0.0, 0.5 + 0.1 * swell, 0.0]), self.random.vector(0.025));
        let from = add(at, self.random.vector(0.018));
        self.puffs.push(Puff { pos: from, vel, age: 0.0, life: 3.0 + self.random.unit() * 1.4, size: 0.022, grows: 0.085 + 0.05 * swell, light, dense: thin * (0.26 + 0.12 * swell), calm: true });
    }

    /// Tongues, sparks and dark smoke over everything that burns. A fire is
    /// its foot, the half of its width and the size of its flames.
    pub fn burn(&mut self, fires: &[(V3, f32, f32)], eye: V3, wind: [f32; 2]) {
        let dt = self.passed;
        for p in &mut self.tongues {
            p.age += dt;
            // Hot air pulls them together and up.
            p.vel[0] += (wind[0] * 0.8 - p.vel[0]) * (2.5 * dt).min(1.0);
            p.vel[2] += (wind[1] * 0.8 - p.vel[2]) * (2.5 * dt).min(1.0);
            p.vel[1] += 1.8 * dt;
            p.vel[2] *= 1.0 - (2.5 * dt).min(1.0);
            p.pos = add(p.pos, scale(p.vel, dt));
        }
        self.tongues.retain(|p| p.age < p.life);
        let near = fires.iter().filter(|f| length(sub(f.0, eye)) < 90.0);
        let rate = (TONGUES as f32 * 1.4 / near.clone().count().max(1) as f32).min(24.0);
        for &(foot, half, size) in near {
            if self.random.unit() < dt * rate && self.tongues.len() < TONGUES {
                let (x, z) = (self.random.around(half), self.random.around(half));
                // The middle burns highest.
                let tall = size * (1.15 - (x.abs() + z.abs()) / (half * 2.0) * 0.7);
                let vel = [-x * 0.9, 0.7 + tall * 1.3, -z * 0.9];
                self.tongues.push(Puff { pos: add(foot, [x, 0.0, z]), vel, age: 0.0, life: 0.3 + 0.45 * tall, size: 0.09 + half * 0.55 * tall, grows: 0.0, light: HOT, dense: 0.72, calm: false });
            }
            if self.random.unit() < dt * rate * if half > 0.035 { 0.09 } else { 0.02 } && self.tongues.len() < TONGUES {
                // A spark.
                let vel = add([wind[0] * 0.5, 2.2 + size, wind[1] * 0.5], self.random.vector(0.8));
                self.tongues.push(Puff { pos: add(foot, [0.0, 0.4, 0.0]), vel, age: 0.0, life: 1.3, size: 0.016, grows: 0.0, light: HOT, dense: 1.0, calm: false });
            }
            // A torch or a burner hardly smokes.
            if half > 0.035 && self.random.unit() < dt * (rate * 0.14).min(2.4) * size {
                self.puff(add(foot, [0.0, 0.7 + size * 0.5, 0.0]), [wind[0] * 0.3, 1.5, wind[1] * 0.3], 3.6, 0.16 + half * 0.2, 0.5 + half * 0.4, 0.3, 0.3 + half * 0.2);
            }
        }
    }

    /// White steam from something that boils or is eaten by acid.
    pub fn vapour(&mut self, at: V3, strength: f32) {
        if self.random.unit() < self.passed * strength * 9.0 {
            let side = self.random.vector(0.05);
            self.puff(add(at, scale(side, strength)), [side[0], 0.35 + strength * 0.2, side[2]], 1.5, 0.035 + strength * 0.03, 0.16, 0.95, 0.3);
        }
    }

    /// The long dark plume over a chimney.
    pub fn plume(&mut self, top: V3, fire: f32, wind: [f32; 2]) {
        if self.random.unit() < self.passed * (2.0 + fire * 4.0) {
            let vel = [wind[0] * 0.4, 2.2 + fire * 2.4, wind[1] * 0.4];
            let from = add(top, self.random.vector(0.2));
            self.puff(from, vel, 7.5 + fire * 2.0, 0.3, 0.55 + fire * 0.4, 0.3, 0.2 + fire * 0.22);
        }
    }

    /// Dark clouds over a crater, and glowing drops while it spits.
    pub fn eruption(&mut self, mouth: V3, force: f32, spits: bool, wind: [f32; 2]) {
        let part = self.passed * force;
        if self.random.unit() < part * 13.0 {
            let from = add(mouth, [self.random.around(4.0), 0.0, self.random.around(4.0)]);
            let up = 16.0 + 70.0 * force * self.random.unit();
            self.puff(from, [wind[0], up, wind[1]], 15.0, 2.2 + force * 1.6, 2.4 + force * 1.4, 0.2, 0.3 + 0.35 * force);
        }
        if !spits {
            return;
        }
        for _ in 0..2 {
            if self.random.unit() < part * 38.0 && self.tongues.len() < TONGUES {
                let vel = [self.random.around(7.0), 9.0 + 17.0 * self.random.unit(), self.random.around(7.0)];
                let from = add(mouth, [self.random.around(3.0), 0.0, self.random.around(3.0)]);
                self.tongues.push(Puff { pos: from, vel, age: 0.0, life: 0.7 + self.random.unit() * 0.8, size: 0.25 + self.random.unit() * 0.7, grows: 0.0, light: HOT, dense: 0.85, calm: false });
            }
        }
    }

    /// A cloud of steam at once.
    pub fn steam(&mut self, at: V3, puffs: usize) {
        for _ in 0..puffs {
            let side = self.random.vector(0.9);
            self.puff(add(at, side), [side[0] * 0.5, 1.3, side[2] * 0.5], 2.6, 0.18, 0.6, 0.95, 0.42);
        }
    }

    pub fn clear(&mut self) {
        self.puffs.clear();
        self.tongues.clear();
        self.shines.clear();
        self.rings.clear();
        self.beams.clear();
    }

    pub fn draw(&self, mvp: &[f32; 16], eye: V3, right: V3, up: V3, color: V3) {
        let list = self.puffs.iter().chain(&self.tongues).map(|p| {
            // Quick at first, then slower.
            let radius = p.size + p.grows * if p.calm { p.age } else { sqrt(p.age) };
            let left = 1.0 - p.age / p.life;
            let left = if p.calm { left * left } else { left };
            // It must not cover the whole view of a driver.
            let near = ((length(sub(p.pos, eye)) - 0.5) / 2.0).clamp(0.0, 1.0);
            let dense = p.dense * left * near * (p.age * 14.0).min(1.0);
            // Tongues get thin and red towards their tips.
            let hot = p.light >= HOT && p.light < 9.0;
            let (wide, high) = if hot { (radius * (0.35 + 0.65 * left), radius * (2.1 - left * 0.8)) } else { (radius, radius) };
            Disc { pos: p.pos, wide, high, light: if hot { HOT + left } else { p.light }, dense }
        });
        // The light hangs before the water that carries it, so the surface
        // does not cut it.
        let shines = self.shines.iter().flat_map(|&(at, strength, molten)| {
            let way = sub(eye, at);
            let far = length(way).max(0.1);
            [(2.4, 0.5), (1.0, 0.55)].map(|(wide, dense)| {
                // So near that its lower rim is above the surface too.
                let part = if way[1] > SURFACE { ((way[1] - SURFACE) / (way[1] + wide * up[1].max(0.0))).clamp(0.12, 1.0) } else { 1.0 };
                let dense = dense * strength * (far * part * 2.0 - 0.4).clamp(0.0, 1.0);
                Disc { pos: add(at, scale(way, 1.0 - part)), wide: wide * part, high: wide * part, light: if molten { HOT + 0.8 } else { -1.0 }, dense }
            })
        });
        // Over every window of the ring.
        let halos = self.rings.iter().flat_map(|&(at, glow)| {
            (0..8).map(move |i| {
                let (s, c) = sin_cos((i as f32 * 2.0 + 1.0) * core::f32::consts::PI / 8.0);
                let pos = add(at, [c * 3.62, 0.62, s * 3.62]);
                let near = (length(sub(eye, pos)) - 0.4).clamp(0.0, 1.0);
                Disc { pos, wide: 1.15, high: 0.95, light: PLASMA, dense: 0.26 * glow * near }
            })
        });
        let list = list.chain(shines).chain(halos);
        let beams = self.beams.iter().map(|d| Disc { ..*d });
        discs(self.program, self.vbo, list.chain(beams).collect(), mvp, eye, right, up, color);
    }
}

impl Smoke {
    /// Draw discs of others with the same light.
    pub(super) fn also(&self, list: Vec<Disc>, mvp: &[f32; 16], eye: V3, right: V3, up: V3, color: V3) {
        discs(self.program, self.vbo, list, mvp, eye, right, up, color);
    }
}

/// Something round that always faces the eye.
pub struct Disc {
    pub pos: V3,
    pub wide: f32,
    pub high: f32,
    pub light: f32,
    pub dense: f32,
}

/// Draw translucent discs, the farthest first.
#[allow(clippy::too_many_arguments)]
pub(super) fn discs(program: u32, vbo: u32, mut list: Vec<Disc>, mvp: &[f32; 16], eye: V3, right: V3, up: V3, color: V3) {
    if list.is_empty() {
        return;
    }
    let far = |d: &Disc| length(sub(d.pos, eye));
    list.sort_by(|a, b| far(b).total_cmp(&far(a)));
    let mut points: Vec<f32> = Vec::with_capacity(list.len() * 6 * FLOATS);
    for d in &list {
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let at = add(d.pos, add(scale(right, x * d.wide), scale(up, y * d.high)));
            points.extend([at[0], at[1], at[2], x, y, d.light, d.dense]);
        }
    }
    gl::use_program(program);
    let at = |name| gl::get_uniform_location(program, name);
    gl::uniform_matrix4fv(at("uMVP"), false, mvp);
    gl::uniform3f(at("uColor"), color[0], color[1], color[2]);
    gl::bind_buffer(gl::GL_ARRAY_BUFFER, vbo);
    gl::buffer_data_f32(gl::GL_ARRAY_BUFFER, &points, gl::GL_STATIC_DRAW);
    let (point, corner) = (gl::get_attrib_location(program, "aPosition") as u32, gl::get_attrib_location(program, "aPuff") as u32);
    gl::enable_vertex_attrib_array(point);
    gl::enable_vertex_attrib_array(corner);
    gl::vertex_attrib_pointer(point, 3, gl::GL_FLOAT, false, FLOATS as i32 * 4, 0);
    gl::vertex_attrib_pointer(corner, 4, gl::GL_FLOAT, false, FLOATS as i32 * 4, 12);
    super::blend_moving(true);
    gl::disable(gl::GL_CULL_FACE);
    gl::depth_mask(false);
    gl::draw_arrays(gl::GL_TRIANGLES, 0, (points.len() / FLOATS) as i32);
    gl::depth_mask(true);
    gl::enable(gl::GL_CULL_FACE);
    super::blend_moving(false);
    gl::disable_vertex_attrib_array(point);
    gl::disable_vertex_attrib_array(corner);
}
