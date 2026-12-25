//! Torches near the camera as point lights of the terrain shader, and the
//! volume that says how far their light has come, see `glow.rs`.

use alloc::vec::Vec;
use core::cell::Cell;

use super::glow::{self, Flood};
use crate::world::World;
use libgl_client as gl;

/// Lights of the terrain shader, one uniform each.
pub const COUNT: usize = 8;
const NAMES: [&str; COUNT] =
    ["uLamp0", "uLamp1", "uLamp2", "uLamp3", "uLamp4", "uLamp5", "uLamp6", "uLamp7"];
/// Distance to the camera beyond which a torch lights nothing.
const REACH: f32 = 56.0;
/// Texture unit of the volume.
const UNIT: u32 = 4;
/// Shortest time between two floods in milliseconds, longer in a big fire.
const PAUSE: u32 = 200;
const CALM: u32 = 700;

pub struct Lamps {
    at: [i32; COUNT],
    volume: [i32; 2],
    texture: u32,
    /// Start of the volume and the flames it was made for.
    seen: Option<([i32; 3], Vec<[f32; 3]>)>,
    /// Blocks have changed since.
    stale: bool,
    last: u32,
    near: Cell<[[f32; 4]; COUNT]>,
}

impl Lamps {
    pub fn new(program: u32, rich: bool) -> Self {
        let texture = if rich {
            super::texture(glow::WIDTH as u32, glow::HEIGHT as u32, &alloc::vec![0; (glow::WIDTH * glow::HEIGHT * 4) as usize], gl::GL_LINEAR)
        } else {
            0
        };
        Self {
            at: NAMES.map(|name| gl::get_uniform_location(program, name)),
            volume: ["uFlood", "uFloodFrom"].map(|name| gl::get_uniform_location(program, name)),
            texture,
            seen: None,
            stale: false,
            last: 0,
            near: Cell::new([[0.0; 4]; COUNT]),
        }
    }

    /// A chunk was built again.
    pub fn changed(&mut self, cx: i32, cz: i32) {
        self.stale |= self.seen.as_ref().is_some_and(|(from, flames)| {
            let inside = |c: i32, from: i32| c * 16 < from + glow::SIZE[0] && c * 16 + 16 > from;
            !flames.is_empty() && inside(cx, from[0]) && inside(cz, from[2])
        });
    }

    /// Let the light spread again if the flames, the walls or the camera moved.
    pub fn spread<'a>(&mut self, world: &World, torches: impl Iterator<Item = &'a [f32; 3]>, eye: [f32; 3], now: u32) {
        let pause = if self.seen.as_ref().is_some_and(|s| s.1.len() > 6) { CALM } else { PAUSE };
        if self.texture == 0 || (self.seen.is_some() && now.wrapping_sub(self.last) < pause) {
            return;
        }
        let from = Flood::start(eye);
        let mut flames: Vec<[f32; 3]> = torches
            .copied()
            .filter(|p| (0..3).all(|k| p[k] >= from[k] as f32 && p[k] < (from[k] + glow::SIZE[k]) as f32))
            .collect();
        flames.sort_unstable_by(|a, b| a.partial_cmp(b).unwrap_or(core::cmp::Ordering::Equal));
        if !self.stale && self.seen.as_ref().is_some_and(|s| s.0 == from && s.1 == flames) {
            return;
        }
        let pixels = Flood::new(world, from, &flames).pixels();
        gl::bind_texture(gl::GL_TEXTURE_2D, self.texture);
        gl::tex_image_2d(gl::GL_TEXTURE_2D, 0, gl::GL_RGBA as i32, glow::WIDTH, glow::HEIGHT, 0, gl::GL_RGBA, gl::GL_UNSIGNED_BYTE, &pixels);
        self.seen = Some((from, flames));
        self.stale = false;
        self.last = now;
    }

    /// Hand the nearest torches to the shader. `turn` is a phase from 0 to
    /// 2 pi that lets the flames flicker.
    pub fn set<'a>(&self, torches: impl Iterator<Item = &'a [f32; 3]>, eye: [f32; 3], turn: f32) {
        let mut near: Vec<(f32, [f32; 3])> = torches
            .map(|&p| {
                let d = [p[0] - eye[0], p[1] - eye[1], p[2] - eye[2]];
                (d[0] * d[0] + d[1] * d[1] + d[2] * d[2], p)
            })
            .filter(|(far, _)| *far < REACH * REACH)
            .collect();
        near.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let mut lights = [[0.0; 4]; COUNT];
        for (light, &(far, [x, y, z])) in lights.iter_mut().zip(&near) {
            let own = x * 1.7 + z * 2.3;
            let flicker = 0.91 + 0.06 * gl::sin(turn * 47.0 + own) + 0.03 * gl::sin(turn * 111.0 + own * 3.0);
            // Fade in from afar instead of switching on.
            let fade = ((REACH - gl::sqrt(far)) * 0.1).clamp(0.0, 1.0);
            *light = [x, y, z, flicker * fade];
        }
        self.near.set(lights);
        self.hand_over(&self.at, self.volume);
    }


    /// The lights of this picture, the strength at the end.
    pub fn near(&self) -> [[f32; 4]; COUNT] {
        self.near.get()
    }

    /// The same lights for another program in use, as many as it has names.
    pub fn set_for(&self, program: u32, count: usize) {
        let at = NAMES.map(|name| gl::get_uniform_location(program, name));
        self.hand_over(&at[..count], ["uFlood", "uFloodFrom"].map(|name| gl::get_uniform_location(program, name)));
    }

    fn hand_over(&self, at: &[i32], volume: [i32; 2]) {
        for (&at, l) in at.iter().zip(self.near.get()) {
            gl::uniform4f(at, l[0], l[1], l[2], l[3]);
        }
        let from = self.seen.as_ref().map_or([0; 3], |s| s.0);
        gl::uniform3f(volume[1], from[0] as f32, from[1] as f32, from[2] as f32);
        gl::active_texture(gl::GL_TEXTURE0 + UNIT);
        gl::bind_texture(gl::GL_TEXTURE_2D, self.texture);
        gl::uniform1i(volume[0], UNIT as i32);
        gl::active_texture(gl::GL_TEXTURE0);
    }
}
