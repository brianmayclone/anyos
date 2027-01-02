//! Skin, hair, eyes and cloth of people and animals. Their corners stay among
//! all that moves, for shadows, mirrors and rays. Only the picture itself is
//! drawn here, with a program of its own and some more numbers per corner.

use alloc::vec::Vec;

use crate::math::*;
#[cfg(not(test))]
use libgl_client as gl;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Matter {
    Skin = 1,
    /// Long, with locks. Hair and fur shine along their strands.
    Hair = 2,
    Eye = 3,
    Cloth = 4,
    /// Short hair all over a body.
    Fur = 5,
}

/// What the next tubes are made of. The colour is as the eye sees it, 0 to 1.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Coat {
    pub matter: Matter,
    pub tone: V3,
    /// How far hair and fur stand off, in metres, up to 0.08.
    pub long: f32,
}

impl Coat {
    /// Matter and length in one number, for a tube as thick as `thick`.
    pub fn kind(&self, thick: f32) -> f32 {
        let long = if matches!(self.matter, Matter::Hair | Matter::Fur) { self.long.min(thick * 0.35).clamp(0.0, 0.08) } else { 0.0 };
        self.matter as u8 as f32 + long * LENGTH
    }
}

const LENGTH: f32 = 5.0;

/// Hair of one figure: where it is, its first corner among the grains and
/// among all, and how many.
pub struct Tuft {
    at: V3,
    own: usize,
    from: usize,
    count: usize,
    wet: f32,
}

/// So many sheets of hair, up to this distance.
const SHEETS: [(f32, usize); 3] = [(2.5, 12), (5.0, 7), (9.0, 4)];

/// Way of the strands, matter, colour, metres along and around.
pub const GRAIN: usize = 9;

#[derive(Default)]
pub struct Grains {
    /// Set while somebody living is drawn.
    pub coat: Option<Coat>,
    pub list: Vec<f32>,
    /// Corners among all that moves: the first one and how many.
    pub parts: Vec<(usize, usize)>,
    /// How wet whoever is drawn is, and the same for each of the parts.
    pub wet: f32,
    pub damp: Vec<f32>,
    pub tufts: Vec<Tuft>,
}

impl Grains {
    pub fn clear(&mut self) {
        self.coat = None;
        self.list.clear();
        self.parts.clear();
        self.damp.clear();
        self.tufts.clear();
    }

    /// Corners `from..to` have got their grain.
    pub fn close(&mut self, from: usize, to: usize) {
        match self.parts.last_mut() {
            Some(last) if last.0 + last.1 == from && self.damp.last() == Some(&self.wet) => last.1 += to - from,
            _ if to > from => {
                self.parts.push((from, to - from));
                self.damp.push(self.wet);
            }
            _ => {}
        }
    }

    /// Hair grows on the corners `from..to`, the last ones of the list. What
    /// lies between two tufts of the same figure is drawn along.
    pub fn grow(&mut self, at: V3, from: usize, to: usize) {
        let own = self.list.len() / GRAIN - (to - from);
        match self.tufts.last_mut() {
            Some(t) if t.wet == self.wet && length(sub(t.at, at)) < 2.0 && from - t.from == own - t.own => t.count = to - t.from,
            _ => self.tufts.push(Tuft { at, own, from, count: to - from, wet: self.wet }),
        }
    }

    /// What is left for everybody else of `count` corners.
    pub fn others(&self, count: usize) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        let mut at = 0;
        for &(from, long) in self.parts.iter().chain(&[(count, 0)]) {
            if from > at {
                out.push((at, from - at));
            }
            at = from + long;
        }
        out
    }
}

#[cfg(not(test))]
pub(super) struct Living {
    program: u32,
    vbo: u32,
    attributes: [u32; 6],
}

/// Name, numbers and offset in bytes. The first three are those of all corners.
#[cfg(not(test))]
const ATTRIBUTES: [(&str, i32, usize); 6] = [("aPosition", 3, 0), ("aLight", 1, 20), ("aNormal", 3, 24), ("aGrain", 4, 0), ("aTone", 3, 16), ("aWay", 2, 28)];

#[cfg(not(test))]
impl Living {
    pub fn new(mighty: bool) -> Option<Self> {
        use super::{living_shader as shader, program};
        let fs = if mighty { super::splendour::below_clouds(shader::FS_LIVING) } else { shader::FS_LIVING.into() };
        let program = program::compile_program(shader::VS_LIVING, &fs);
        if !gl::get_program_link_status(program) {
            return None;
        }
        let mut id = [0];
        gl::gen_buffers(1, &mut id);
        Some(Self { program, vbo: id[0], attributes: ATTRIBUTES.map(|a| gl::get_attrib_location(program, a.0) as u32) })
    }

    pub fn upload(&self, grains: &mut Grains) {
        if !grains.list.is_empty() {
            gl::bind_buffer(gl::GL_ARRAY_BUFFER, self.vbo);
            super::pour::pour(&mut grains.list);
        }
    }

    /// Whoever asks has to choose the program of the land again.
    pub fn draw(&self, scene: &super::Renderer, mvp: &[f32; 16], shadow: &[f32; 16], shadows: bool, eye: V3, (dir, air, [sun, sky, bounce, fog, glow]): super::frame::RichLight, now: u32) {
        let grains = &scene.movers.grains;
        if grains.parts.is_empty() {
            return;
        }
        gl::use_program(self.program);
        let at = |name| gl::get_uniform_location(self.program, name);
        gl::uniform_matrix4fv(at("uMVP"), false, mvp);
        gl::uniform_matrix4fv(at("uLightMVP"), false, shadow);
        gl::uniform1i(at("uShadowMap"), gl::shadow_get_unit() as i32);
        gl::uniform1f(at("uShadowStrength"), if shadows { scene.shadow_strength } else { 0.0 });
        gl::uniform1f(at("uShadowTexel"), 1.0 / gl::shadow_get_map_size().max(1) as f32);
        for (name, [a, b, c]) in ["uEye", "uSunDir", "uSunLight", "uSkyLight", "uBounce", "uFogColor", "uGlow"].into_iter().zip([eye, dir, sun, sky, bounce, fog, glow]) {
            gl::uniform3f(at(name), a, b, c);
        }
        gl::uniform2f(at("uFog"), air[0], air[1]);
        let damp = at("uWet");
        scene.lamps.set_for(self.program, 2);
        scene.drift(self.program);
        for a in self.attributes {
            gl::enable_vertex_attrib_array(a);
        }
        let shell = at("uShell");
        gl::uniform1f(shell, 0.0);
        let [x, z] = scene.weather.wind();
        let (gust, _) = sin_cos((now % 62832) as f32 * 0.003);
        gl::uniform3f(at("uSway"), x * (0.6 + 0.4 * gust), z * (0.6 + 0.4 * gust), (now % 62832) as f32 * 0.005);
        let draw = |done: usize, from: usize, count: usize| {
            for (i, (a, (_, size, offset))) in self.attributes.into_iter().zip(ATTRIBUTES).enumerate() {
                let own = i >= 3;
                let (vbo, stride, first) = if own { (self.vbo, GRAIN as i32 * 4, done) } else { (scene.movers_vbo, super::chunks::STRIDE, from) };
                gl::bind_buffer(gl::GL_ARRAY_BUFFER, vbo);
                gl::vertex_attrib_pointer(a, size, gl::GL_FLOAT, false, stride, (first * stride as usize + offset) as _);
            }
            gl::draw_arrays(gl::GL_TRIANGLES, 0, count as i32);
        };
        let mut done = 0;
        for (&(from, count), wet) in grains.parts.iter().zip(&grains.damp) {
            gl::uniform1f(damp, *wet);
            draw(done, from, count);
            done += count;
        }
        for t in &grains.tufts {
            let far = length(sub(t.at, eye));
            let sheets = SHEETS.iter().find(|s| far < s.0).map_or(0, |s| s.1);
            gl::uniform1f(damp, t.wet);
            for i in 1..=sheets {
                gl::uniform1f(shell, i as f32 / (sheets as f32 + 0.5));
                draw(t.own, t.from, t.count);
            }
        }
        for a in self.attributes {
            gl::disable_vertex_attrib_array(a);
        }
    }
}
