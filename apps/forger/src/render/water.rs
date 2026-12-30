//! Programs of water and glass, the sky they mirror, and the coarse map of the
//! land for reflections without a second picture.

use alloc::collections::BTreeMap;
use alloc::string::String;
use libgl_client as gl;
use crate::surface;
use super::shaders::*;
use super::program::compile_program;
use super::sun::SunState;
use super::{gpu_shaders, traced};

/// One reusable buffer for all the rain in loaded excavations.
#[derive(Default)]
pub(super) struct Pools {
    sheet: crate::mesh::rain::Sheet,
    pub(super) vbo: u32,
    pub(super) count: i32,
}

impl Pools {
    pub(super) fn clear(&mut self) {
        self.sheet.clear();
        self.count = 0;
    }

    pub(super) fn update(&mut self, world: &crate::world::World, now: u32) {
        if !self.sheet.update(world, now) {
            return;
        }
        let vertices = &self.sheet.vertices;
        self.count = (vertices.len() / crate::mesh::FLOATS_PER_VERTEX) as i32;
        if self.count > 0 {
            if self.vbo == 0 {
                gl::gen_buffers(1, core::slice::from_mut(&mut self.vbo));
            }
            gl::bind_buffer(gl::GL_ARRAY_BUFFER, self.vbo);
            gl::buffer_data_f32(gl::GL_ARRAY_BUFFER, vertices, gl::GL_STATIC_DRAW);
        }
    }
}

pub(super) struct Atmosphere {
    pub(super) top: i32,
    pub(super) horizon: i32,
    pub(super) bottom: i32,
    pub(super) dir: i32,
    pub(super) color: i32,
    pub(super) size: i32,
    pub(super) opacity: i32,
    pub(super) eye: i32,
    pub(super) phase: i32,
    pub(super) clouds: i32,
    pub(super) veil: i32,
    pub(super) front: i32,
    pub(super) front_color: i32,
}

impl Atmosphere {
    pub(super) fn new(program: u32) -> Self {
        let loc = |name| gl::get_uniform_location(program, name);
        Self {
            top: loc("uSkyTop"),
            horizon: loc("uSkyHorizon"),
            bottom: loc("uSkyBottom"),
            dir: loc("uSunDir"),
            color: loc("uSunColor"),
            size: loc("uSunSize"),
            opacity: loc("uSunOpacity"),
            eye: loc("uEye"),
            phase: loc("uPhase"),
            clouds: loc("uClouds"),
            veil: loc("uVeil"),
            front: loc("uFront"),
            front_color: loc("uFrontColor"),
        }
    }

    pub(super) fn set(&self, sun: &SunState, eye: [f32; 3], phase: f32, texture: u32) {
        for (loc, rgb) in [
            (self.top, sun.sky_top),
            (self.horizon, sun.sky_horizon),
            (self.bottom, sun.sky_bottom),
            (self.dir, sun.dir),
            (self.color, sun.color),
            (self.eye, eye),
        ] {
            gl::uniform3f(loc, rgb[0], rgb[1], rgb[2]);
        }
        gl::uniform1f(self.size, sun.visible_size);
        gl::uniform1f(self.opacity, sun.visible_opacity);
        gl::uniform1f(self.phase, phase);
        gl::uniform1f(self.veil, sun.veil);
        // Only the sky itself shows it.
        if self.front >= 0 {
            let ([x, z, lead, trail], c) = (sun.front, sun.front_color);
            gl::uniform4f(self.front, x, z, lead, trail);
            gl::uniform3f(self.front_color, c[0], c[1], c[2]);
        }
        gl::active_texture(gl::GL_TEXTURE0);
        gl::bind_texture(gl::GL_TEXTURE_2D, texture);
        gl::uniform1i(self.clouds, 0);
    }
}

pub(super) struct Water {
    pub(super) program: u32,
    pub(super) sky: Atmosphere,
    pub(super) mvp: i32,
    pub(super) fog: i32,
    pub(super) brightness: i32,
    pub(super) terrain: i32,
    pub(super) blocks: i32,
    pub(super) ray_shadows: i32,
    pub(super) offset: i32,
    pub(super) rise: i32,
}

impl Water {
    pub(super) fn new(fragment: &str, linear: bool, traces: bool) -> Self {
        let linear = linear.then(|| Self::linear(fragment));
        Self::lit(VS_WATER, linear.as_deref().unwrap_or(fragment), traces)
    }

    /// With the light of rays if the card can follow them.
    pub(super) fn lit(vertex: &str, fragment: &str, traces: bool) -> Self {
        if let Some(traced) = traces.then(|| traced::water(fragment)).flatten() {
            let program = compile_program(vertex, &traced);
            if gl::get_program_link_status(program) {
                return Self::of(program);
            }
        }
        Self::of(compile_program(vertex, fragment))
    }

    /// The shader for the linear light of the high quality picture.
    pub(super) fn linear(fragment: &str) -> String {
        fragment.replace(gpu_shaders::WATER_HAZE, gpu_shaders::WATER_AIR).replace(gpu_shaders::WATER_END, gpu_shaders::WATER_LINEAR)
    }

    /// The uniforms glass and water have in common.
    pub(super) fn of(program: u32) -> Self {
        Self {
            program,
            sky: Atmosphere::new(program),
            mvp: gl::get_uniform_location(program, "uMVP"),
            fog: gl::get_uniform_location(program, "uFog"),
            brightness: gl::get_uniform_location(program, "uBrightness"),
            terrain: gl::get_uniform_location(program, "uTerrain"),
            blocks: gl::get_uniform_location(program, "uBlocks"),
            ray_shadows: gl::get_uniform_location(program, "uRayShadows"),
            offset: gl::get_uniform_location(program, "uOffset"),
            rise: gl::get_uniform_location(program, "uRise"),
        }
    }
}

/// Only rebuild the local reflection volume after a move to a new chunk or
/// a change to the material or occupancy of a voxel in the current volume.
pub(super) struct SurfaceMap {
    pub(super) chunks: BTreeMap<(i32, i32), surface::Tile>,
    pub(super) origin: Option<(i32, i32)>,
    pub(super) texture: u32,
}

impl SurfaceMap {
    pub(super) fn invalidate_chunk(&mut self, cx: i32, cz: i32) {
        if self
            .origin
            .is_some_and(|(x, z)| (x..x + 8).contains(&cx) && (z..z + 8).contains(&cz))
        {
            self.origin = None;
        }
    }

    pub(super) fn bind(&mut self, water: &Water, x: f32, z: f32, atlas: u32) {
        let ox = gl::floor(x / 16.0) as i32 - 4;
        let oz = gl::floor(z / 16.0) as i32 - 4;
        gl::active_texture(gl::GL_TEXTURE0 + 1);
        gl::bind_texture(gl::GL_TEXTURE_2D, self.texture);
        if self.origin != Some((ox, oz)) {
            let mut pixels =
                alloc::vec![surface::EMPTY; surface::SIZE * surface::SIZE * surface::HEIGHT];
            for cz in 0..8 {
                for cx in 0..8 {
                    if let Some(tile) = self.chunks.get(&(ox + cx, oz + cz)) {
                        surface::copy_tile(&mut pixels, cx as usize, cz as usize, tile);
                    }
                }
            }
            gl::tex_image_2d(
                gl::GL_TEXTURE_2D,
                0,
                gl::GL_RGBA as i32,
                surface::SIZE as i32,
                (surface::SIZE * surface::HEIGHT) as i32,
                0,
                gl::GL_RGBA,
                gl::GL_UNSIGNED_BYTE,
                pixels.as_flattened(),
            );
            self.origin = Some((ox, oz));
        }
        gl::uniform1i(water.terrain, 1);
        gl::uniform3f(
            water.offset,
            (ox * 16) as f32,
            surface::BASE as f32,
            (oz * 16) as f32,
        );
        gl::active_texture(gl::GL_TEXTURE0 + 2);
        gl::bind_texture(gl::GL_TEXTURE_2D, atlas);
        gl::uniform1i(water.blocks, 2);
        gl::active_texture(gl::GL_TEXTURE0);
    }
}
