//! Small things the wind carries, on strong cards: leaves that tumble out of
//! the trees, sand over the dunes, embers above a fire, and dust that lights
//! up where the sun falls in. Only for the eye, nothing touches the game.

use alloc::vec::Vec;
use libgl_client as gl;

use super::{blend_moving, compile_program};
use crate::block;
use crate::math::*;
use crate::world::World;

const LEAVES: usize = 70;
const GRAINS: usize = 90;
const EMBERS: usize = 120;
const MOTES: usize = 110;
/// Side of the box around the eye that has dust in it.
const ROOM: f32 = 11.0;
/// Place, corner and kind and opacity, colour, normal.
const FLOATS: usize = 13;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Leaf,
    Sand,
    Ember,
}

struct Bit {
    kind: Kind,
    pos: V3,
    vel: V3,
    age: f32,
    life: f32,
    size: f32,
    /// A number of its own, for its way and its colour.
    own: f32,
    lies: bool,
}

/// What the air is like.
pub struct Air<'a> {
    pub eye: V3,
    pub wind: [f32; 2],
    /// Colours of leaves in this season, see `Weather::tones`.
    pub tone: [f32; 4],
    /// 1 in autumn, when most of them fall.
    pub autumn: f32,
    /// How much of the land is dry sand.
    pub sand: f32,
    /// Foot, half width and size of the flames.
    pub fires: &'a [(V3, f32, f32)],
}

pub struct View<'a> {
    pub mvp: &'a [f32; 16],
    pub light_mvp: &'a [f32; 16],
    pub shadows: bool,
    pub eye: V3,
    pub right: V3,
    pub up: V3,
    pub sun_dir: V3,
    pub sun: V3,
    pub sky: V3,
}

pub struct Blown {
    program: u32,
    vbo: u32,
    bits: Vec<Bit>,
    random: Random,
    then: u32,
    /// Seconds, for everything that sways.
    time: f32,
}

impl Blown {
    pub fn new() -> Option<Self> {
        let program = compile_program(VS, FS);
        if !gl::get_program_link_status(program) {
            return None;
        }
        let mut ids = [0u32; 1];
        gl::gen_buffers(1, &mut ids);
        Some(Self { program, vbo: ids[0], bits: Vec::new(), random: Random(23), then: 0, time: 0.0 })
    }

    fn count(&self, kind: Kind) -> usize {
        self.bits.iter().filter(|b| b.kind == kind).count()
    }

    pub fn step(&mut self, world: &World, air: &Air, now: u32) {
        let dt = (now.wrapping_sub(self.then) as f32 * 0.001).min(0.1);
        self.then = now;
        self.time = (self.time + dt) % 3600.0;
        let time = self.time;
        let [wx, wz] = air.wind;
        let force = sqrt(wx * wx + wz * wz);
        for b in &mut self.bits {
            b.age += dt;
            if b.lies {
                continue;
            }
            let (s, c) = sin_cos(time * (1.6 + b.own) + b.own * 40.0);
            match b.kind {
                // A leaf swings from side to side and sinks fastest in between.
                Kind::Leaf => b.vel = [wx * 1.5 + c * 0.7, -0.55 - 0.45 * s.abs(), wz * 1.5 + s * 0.6],
                Kind::Sand => b.vel[1] = s * 0.22,
                Kind::Ember => {
                    let k = (1.8 * dt).min(1.0);
                    b.vel = [b.vel[0] + (wx + c * 0.9 - b.vel[0]) * k, b.vel[1] + (0.9 - b.vel[1]) * k * 0.5, b.vel[2] + (wz + s * 0.9 - b.vel[2]) * k];
                }
            }
            b.pos = add(b.pos, scale(b.vel, dt));
            let [x, y, z] = cell(b.pos);
            if b.kind != Kind::Ember && block::is_solid(world.get_block(x, y, z)) {
                if b.kind == Kind::Leaf && b.vel[1] < 0.0 && !block::is_solid(world.get_block(x, y + 1, z)) {
                    (b.lies, b.pos[1]) = (true, y as f32 + 1.03);
                    b.life = b.life.min(b.age + 4.0);
                } else {
                    b.age = b.life;
                }
            }
        }
        let eye = air.eye;
        self.bits.retain(|b| b.age < b.life && length(sub(b.pos, eye)) < 60.0);
        // A few looks into the crowns around, most of them find no leaf.
        for _ in 0..if self.count(Kind::Leaf) < LEAVES { 6 } else { 0 } {
            if self.random.unit() > (0.05 + 0.5 * air.autumn + 0.35 * force) * dt * 30.0 {
                continue;
            }
            let at = add(eye, [self.random.around(17.0) - wx * 4.0, 1.0 + self.random.unit() * 13.0, self.random.around(17.0) - wz * 4.0]);
            let [x, y, z] = cell(at);
            if world.get_block(x, y, z) == block::LEAVES && world.get_block(x, y - 1, z) == block::AIR {
                let (own, size) = (self.random.unit(), 0.055 + 0.035 * self.random.unit());
                self.bits.push(Bit { kind: Kind::Leaf, pos: [at[0], y as f32 - 0.1, at[2]], vel: [0.0; 3], age: 0.0, life: 14.0, size, own, lies: false });
            }
        }
        let most = if air.sand > 0.3 && force > 0.12 { (GRAINS as f32 * (air.sand * force * 2.2).min(1.0)) as usize } else { 0 };
        let wanted = (dt * 55.0 + self.random.unit()) as usize;
        for _ in 0..wanted.min(most.saturating_sub(self.count(Kind::Sand))) {
            let (x, z) = (eye[0] + self.random.around(15.0), eye[2] + self.random.around(15.0));
            let [cx, _, cz] = cell([x, 0.0, z]);
            let top = world.top(cx, cz);
            if world.get_block(cx, top, cz) == block::SAND {
                let fast = 2.2 + 2.0 * self.random.unit();
                let pos = [x, top as f32 + 1.08 + self.random.unit() * 0.5, z];
                let (life, size, own) = (1.6 + self.random.unit(), 0.25 + 0.3 * self.random.unit(), self.random.unit());
                self.bits.push(Bit { kind: Kind::Sand, pos, vel: [wx / force * fast, 0.0, wz / force * fast], age: 0.0, life, size, own, lies: false });
            }
        }
        for &(foot, half, size) in air.fires.iter().filter(|f| f.1 > 0.035 && length(sub(f.0, eye)) < 45.0) {
            if self.random.unit() < dt * 9.0 * size && self.count(Kind::Ember) < EMBERS {
                let pos = add(foot, [self.random.around(half), 0.35 + size * 0.4, self.random.around(half)]);
                let vel = add([0.0, 2.1 + size, 0.0], self.random.vector(0.5));
                let (life, wide, own) = (1.8 + 2.6 * self.random.unit(), 0.011 + 0.010 * self.random.unit(), self.random.unit());
                self.bits.push(Bit { kind: Kind::Ember, pos, vel, age: 0.0, life, size: wide, own, lies: false });
            }
        }
    }

    pub fn draw(&self, v: &View, tone: [f32; 4], haze: f32) {
        let mut points: Vec<f32> = Vec::with_capacity((self.bits.len() + MOTES) * 6 * FLOATS);
        let mut quad = |pos: V3, a: V3, b: V3, kind: f32, dense: f32, color: V3| {
            let n = normalize(cross(a, b));
            for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                points.extend(add(pos, add(scale(a, x), scale(b, y))));
                points.extend([x, y, kind, dense]);
                points.extend(color);
                points.extend(n);
            }
        };
        let way = |b: &Bit| (length(sub(b.pos, v.eye)) * 1.3 - 0.5).clamp(0.0, 1.0);
        for b in &self.bits {
            let fade = (b.age * 5.0).min(1.0) * ((b.life - b.age) * 1.2).min(1.0) * way(b);
            match b.kind {
                Kind::Leaf => {
                    let t = self.time * (2.0 + 3.0 * b.own) + b.own * 50.0;
                    let ((s, c), (ts, tc)) = (sin_cos(b.own * 40.0 + t * 0.3), sin_cos(if b.lies { 0.1 } else { sin_cos(t).0 * 1.1 }));
                    let long = scale([c * tc, ts, s * tc], b.size);
                    let wide = scale([-s, if b.lies { 0.05 } else { sin_cos(t * 1.3).0 * 0.6 }, c], b.size * 0.62);
                    let mix = tone[3];
                    let base = [0.10 + 0.05 * b.own, 0.20, 0.035];
                    let luma = 0.15 + 0.06 * b.own;
                    quad(b.pos, long, wide, 0.0, fade, [0, 1, 2].map(|k| base[k] + (tone[k] * luma - base[k]) * mix));
                }
                Kind::Sand => {
                    // Long in the direction it flies, as a veil and not as grains.
                    let ahead = normalize(b.vel);
                    quad(b.pos, scale(ahead, b.size * 3.0), scale(v.up, b.size * 0.42), 1.0, fade * 0.34, [0.84, 0.70, 0.49]);
                }
                Kind::Ember => {
                    let left = 1.0 - b.age / b.life;
                    let flicker = 0.75 + 0.25 * sin_cos(self.time * (9.0 + 9.0 * b.own)).0;
                    let hot = [5.0 * flicker, 2.3 * left * flicker, 0.5 * left * left];
                    quad(b.pos, scale(v.right, b.size * 1.6), scale(v.up, b.size * 1.6), 2.0, fade * left.min(0.5) * 2.0, hot);
                }
            }
        }
        // Dust stays where it is, so walking goes through it.
        let mut random = Random(91);
        for _ in 0..if haze > 0.0 { MOTES } else { 0 } {
            let home = [random.unit(), random.unit(), random.unit()];
            let own = random.unit() * 6.28;
            let sway = [sin_cos(self.time * 0.31 + own).0, sin_cos(self.time * 0.23 + own * 2.0).0, sin_cos(self.time * 0.27 + own * 3.0).0];
            let pos: V3 = core::array::from_fn(|k| {
                let at = home[k] * ROOM + sway[k] * 0.35 - v.eye[k];
                at - floor(at / ROOM + 0.5) as f32 * ROOM + v.eye[k]
            });
            let far = length(sub(pos, v.eye));
            let fade = ((far - 0.7) * 1.5).clamp(0.0, 1.0) * (1.0 - far / (ROOM * 0.5)).clamp(0.0, 1.0);
            if fade > 0.0 {
                let size = 0.0045 + 0.0012 * far;
                quad(pos, scale(v.right, size), scale(v.up, size), 3.0, fade * haze, [1.0, 0.95, 0.82]);
            }
        }
        if points.is_empty() {
            return;
        }
        gl::use_program(self.program);
        let at = |name| gl::get_uniform_location(self.program, name);
        gl::uniform_matrix4fv(at("uMVP"), false, v.mvp);
        gl::uniform_matrix4fv(at("uLightMVP"), false, v.light_mvp);
        for (name, c) in [("uEye", v.eye), ("uSunDir", v.sun_dir), ("uSunLight", v.sun), ("uSkyLight", v.sky)] {
            gl::uniform3f(at(name), c[0], c[1], c[2]);
        }
        gl::uniform1f(at("uShadows"), v.shadows as u8 as f32);
        gl::uniform1i(at("uShadowMap"), gl::shadow_get_unit() as i32);
        gl::bind_buffer(gl::GL_ARRAY_BUFFER, self.vbo);
        gl::buffer_data_f32(gl::GL_ARRAY_BUFFER, &points, gl::GL_STATIC_DRAW);
        let parts = [("aPosition", 3, 0), ("aPuff", 4, 3), ("aColor", 3, 7), ("aNormal", 3, 10)].map(|(name, n, from)| (gl::get_attrib_location(self.program, name), n, from));
        for (place, n, from) in parts.into_iter().filter(|p| p.0 >= 0) {
            gl::enable_vertex_attrib_array(place as u32);
            gl::vertex_attrib_pointer(place as u32, n, gl::GL_FLOAT, false, FLOATS as i32 * 4, from * 4);
        }
        blend_moving(true);
        gl::disable(gl::GL_CULL_FACE);
        gl::depth_mask(false);
        gl::draw_arrays(gl::GL_TRIANGLES, 0, (points.len() / FLOATS) as i32);
        gl::depth_mask(true);
        gl::enable(gl::GL_CULL_FACE);
        blend_moving(false);
        for (place, ..) in parts.into_iter().filter(|p| p.0 >= 0) {
            gl::disable_vertex_attrib_array(place as u32);
        }
    }
}

const VS: &str = "attribute vec3 aPosition;
attribute vec4 aPuff;
attribute vec3 aColor;
attribute vec3 aNormal;
uniform mat4 uMVP;
uniform mat4 uLightMVP;
varying vec4 vPuff;
varying vec3 vColor;
varying vec3 vNormal;
varying vec3 vWorld;
varying vec3 vShadow;
void main() {
    vPuff = aPuff;
    vColor = aColor;
    vNormal = aNormal;
    vWorld = aPosition;
    vec3 s = (uLightMVP * vec4(aPosition, 1.0)).xyz;
    vShadow = vec3(s.x * 0.5 + 0.5, 0.5 - s.y * 0.5, s.z * 0.5 + 0.5);
    gl_Position = uMVP * vec4(aPosition, 1.0);
}
";

const FS: &str = "varying vec4 vPuff;
varying vec3 vColor;
varying vec3 vNormal;
varying vec3 vWorld;
varying vec3 vShadow;
uniform sampler2D uShadowMap;
uniform float uShadows;
uniform vec3 uEye;
uniform vec3 uSunDir;
uniform vec3 uSunLight;
uniform vec3 uSkyLight;
void main() {
    vec2 rim = abs(vShadow.xy - 0.5);
    float inside = uShadows * step(max(rim.x, rim.y), 0.499);
    float lit = mix(1.0, step(vShadow.z - 0.0012, texture2D(uShadowMap, vShadow.xy).r), inside);
    float toward = max(dot(normalize(vWorld - uEye), uSunDir), 0.0);
    float kind = vPuff.z;
    vec2 p = vPuff.xy;
    vec3 rgb;
    float shape;
    if (kind < 0.5) {
        // Pointed at both ends, widest behind the middle, with a rib.
        float half0 = (1.0 - p.x * p.x) * (0.92 - 0.25 * p.x);
        shape = clamp((half0 - abs(p.y)) * 7.0, 0.0, 1.0);
        float rib = clamp(1.0 - abs(p.y) * 14.0, 0.0, 1.0);
        float facing = dot(vNormal, uSunDir);
        // Light from behind makes a leaf glow.
        rgb = vColor * (1.0 + 0.35 * rib) * (uSkyLight + uSunLight * lit * (0.25 + 0.6 * abs(facing) + 0.9 * toward * toward));
    } else if (kind < 1.5) {
        float soft = clamp(1.0 - dot(p, p), 0.0, 1.0);
        shape = soft * soft;
        rgb = vColor * (uSkyLight + uSunLight * lit * (0.6 + 0.7 * toward));
    } else if (kind < 2.5) {
        shape = clamp(1.0 - dot(p, p), 0.0, 1.0);
        rgb = vColor;
    } else {
        // Only dust in the sun is seen, best of all against it.
        shape = clamp(1.0 - dot(p, p), 0.0, 1.0) * lit * (0.12 + 0.88 * toward * toward * toward);
        rgb = vColor * (uSkyLight + uSunLight * 1.6);
    }
    gl_FragColor = vec4(rgb, shape * vPuff.w);
}
";
