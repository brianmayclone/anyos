//! Select visible chunks and submit their geometry for each pass.
//! The shadow map and water reflection use their own views of the same meshes.

use libgl_client as gl;
use crate::mesh::{FLOATS_PER_VERTEX, Kind};
use super::matrix::{Mat4, look_matrix, mat4_mul, perspective};
use super::sun::SunState;
use super::{Renderer, far, mirror, post};

pub(super) const STRIDE: i32 = (FLOATS_PER_VERTEX * 4) as i32;

/// What the shadow of a bough needs to move with it.
pub(super) struct Boughs {
    wind: i32,
    gale: i32,
    /// Texture, normal and translucency of a corner.
    corner: [i32; 3],
}

impl Boughs {
    pub fn of(program: u32) -> Self {
        Self {
            wind: gl::get_uniform_location(program, "uWind"),
            gale: gl::get_uniform_location(program, "uGale"),
            corner: ["aTexCoord", "aNormal", "aTranslucency"].map(|name| gl::get_attrib_location(program, name)),
        }
    }

    /// Place, size and offset in bytes of each value.
    fn parts(&self) -> impl Iterator<Item = (u32, i32, usize)> {
        let [uv, normal, through] = self.corner;
        [(uv, 2, 12), (normal, 3, 24), (through, 1, 36)].into_iter().filter(|p| p.0 >= 0).map(|(at, size, offset)| (at as u32, size, offset))
    }
}

impl Renderer {
    pub(super) fn log_first_draw(&self, eye: [f32; 3], fog: [f32; 2], mvp: &Mat4) {
        let [cam_x, cam_y, cam_z] = eye;
        let [fog_start, fog_end] = fog;
        static mut DBG_ONCE: bool = true;
        unsafe {
            if DBG_ONCE {
                DBG_ONCE = false;
                anyos_std::println!(
                    "forger: block_prog={} sky_prog={}",
                    self.block_program,
                    self.sky_program
                );
                anyos_std::println!(
                    "forger: u_mvp={} a_pos={} a_uv={} a_light={}",
                    self.u_mvp,
                    self.a_position,
                    self.a_texcoord,
                    self.a_light
                );
                anyos_std::println!(
                    "forger: mvp diag: {},{},{},{}",
                    mvp[0] as i32,
                    mvp[5] as i32,
                    mvp[10] as i32,
                    mvp[15] as i32
                );
                anyos_std::println!(
                    "forger: cam=({},{},{}) fog_s={} fog_e={}",
                    cam_x as i32,
                    cam_y as i32,
                    cam_z as i32,
                    fog_start as i32,
                    fog_end as i32
                );
                let mut total_verts = 0u32;
                let mut drawn_chunks = 0u32;
                for (&(cx, cz), chunk) in &self.chunk_vbos {
                    let ccx = cx as f32 * 16.0 + 8.0;
                    let ccz = cz as f32 * 16.0 + 8.0;
                    let dx = ccx - cam_x;
                    let dz = ccz - cam_z;
                    let d = dx * dx + dz * dz;
                    if d <= self.fog_distance * self.fog_distance {
                        let (_, terrain) = chunk.ranges.draw(mvp, Kind::Terrain, d < 900.0, self.rise);
                        let (_, water) = chunk.ranges.draw(mvp, Kind::Water, false, self.rise);
                        total_verts += terrain + water;
                        if terrain + water > 0 {
                            drawn_chunks += 1;
                        }
                    }
                }
                anyos_std::println!(
                    "forger: drawing {} chunks, {} verts (fog_dist={})",
                    drawn_chunks,
                    total_verts,
                    self.fog_distance as i32
                );
            }
        }
    }

    fn visible_chunk_delta(
        &self,
        cx: i32,
        cz: i32,
        cam_x: f32,
        cam_z: f32,
    ) -> Option<(f32, f32, f32)> {
        let chunk_center_x = cx as f32 * 16.0 + 8.0;
        let chunk_center_z = cz as f32 * 16.0 + 8.0;
        let dx = chunk_center_x - cam_x;
        let dz = chunk_center_z - cam_z;
        let dist_sq = dx * dx + dz * dz;
        if dist_sq > self.fog_distance * self.fog_distance {
            None
        } else {
            Some((dx, dz, dist_sq))
        }
    }

    /// The land, if it is not in the map already, and then all that moves.
    pub(super) fn render_shadows(&self, light_mvp: &Mat4, land: bool, now: u32) {
        gl::use_program(self.shadow_program);
        gl::uniform_matrix4fv(self.u_shadow_pass_light_mvp, false, light_mvp);
        gl::enable(gl::GL_DEPTH_TEST);
        gl::depth_func(gl::GL_LESS);
        gl::disable(gl::GL_BLEND);
        let position = self.a_shadow_position as u32;
        gl::enable_vertex_attrib_array(position);
        if let Some(boughs) = &self.shadow_boughs {
            super::foliage::wind(boughs.wind, super::foliage::turn(now), self.weather.fall);
            super::foliage::ground(-1, boughs.gale, &self.weather);
            boughs.parts().for_each(|(at, _, _)| gl::enable_vertex_attrib_array(at));
        }
        let draw = |vbo: u32, first: i32, count: i32| {
            gl::bind_buffer(gl::GL_ARRAY_BUFFER, vbo);
            gl::vertex_attrib_pointer(position, 3, gl::GL_FLOAT, false, STRIDE, 0);
            for (at, size, offset) in self.shadow_boughs.iter().flat_map(Boughs::parts) {
                gl::vertex_attrib_pointer(at, size, gl::GL_FLOAT, false, STRIDE, offset);
            }
            gl::draw_arrays(gl::GL_TRIANGLES, first, count);
        };
        if land {
            for chunk in self.chunk_vbos.values().chain(self.field.buffers.values()) {
                let (first, count) = chunk.ranges.draw(light_mvp, Kind::Terrain, false, self.rise);
                if count > 0 {
                    draw(chunk.vbo, first as i32, count as i32);
                }
            }
            if !self.movers.vertices.is_empty() {
                gl::shadow_pass_keep();
            }
        }
        if !self.movers.vertices.is_empty() {
            draw(self.movers_vbo, 0, (self.movers.vertices.len() / FLOATS_PER_VERTEX) as i32);
        }
        for (at, _, _) in self.shadow_boughs.iter().flat_map(Boughs::parts) {
            gl::disable_vertex_attrib_array(at);
        }
        gl::disable_vertex_attrib_array(position);
    }

    /// Draw the land upside down for the nearest water in view and tell how
    /// high that stands. Water at another height mirrors only the sky.
    pub(super) fn mirror_land(&mut self, sun: &SunState, eye: [f32; 3], size: [u32; 2], light_mvp: &Mat4, shadows: bool) -> Option<f32> {
        if !self.raytrace_enabled || self.post.is_none() || self.under {
            return None;
        }
        // Not at the start: small devices never need it. Not when water comes
        // into view either, that would halt the game.
        let (traces, mighty) = (self.traced.ready, self.splendour.is_some());
        self.mirror.get_or_insert_with(|| mirror::with_water(traces, mighty));
        let mvp = mat4_mul(&perspective(self.fov, size[0] as f32 / size[1] as f32, post::NEAR, post::FAR), &look_matrix(eye[0], eye[1], eye[2], self.yaw, self.pitch));
        let level = self.chunk_vbos.iter()
            .filter_map(|(key, c)| Some((self.visible_chunk_delta(key.0, key.1, eye[0], eye[2])?.2, c.ranges.water_level(&mvp, self.rise, eye[1])?)))
            .min_by(|a, b| a.0.total_cmp(&b.0))?.1;
        let steep = gl::sin(self.pitch) + gl::cos(self.pitch) * gl::tan(self.fov * gl::PI / 360.0);
        let below = mirror::below(&mvp, level, steep)?;
        let (mut mirror, water) = self.mirror.take()?;
        mirror.begin(&mirror::Scene {
            mvp: &below,
            light_mvp,
            eye,
            sun: sun.dir,
            color: sun.color.map(|c| c * sun.visible_opacity),
            bright: sun.brightness * (0.5 + 0.5 * sun.direct),
            snow: self.weather.snow,
            shadow: shadows.then(gl::shadow_get_texture),
            atlas: self.atlas_tex,
        }, size);
        for (key, chunk) in self.chunk_vbos.iter().chain(&self.field.buffers) {
            if self.visible_chunk_delta(key.0, key.1, eye[0], eye[2]).is_some_and(|d| d.2 < mirror::REACH * mirror::REACH) {
                let (first, count) = chunk.ranges.draw(&below, Kind::Terrain, false, self.rise);
                if count > 0 {
                    mirror.draw(chunk.vbo, first as i32, count as i32, STRIDE);
                }
            }
        }
        if !self.movers.vertices.is_empty() {
            mirror.draw(self.movers_vbo, 0, (self.movers.vertices.len() / FLOATS_PER_VERTEX) as i32, STRIDE);
        }
        mirror.end();
        self.mirror = Some((mirror, water));
        Some(level)
    }

    pub(super) fn glass_in_view(&self, eye: [f32; 3], mvp: &Mat4) -> bool {
        let mut beyond = false;
        if let Some(far) = self.far.as_ref().filter(|_| self.wide) {
            far.draw(Kind::Glass, |_| {}, |_, _, _| beyond = true);
        }
        beyond || self.chunk_vbos.iter().any(|(&(cx, cz), chunk)| {
            self.visible_chunk_delta(cx, cz, eye[0], eye[2]).is_some() && chunk.ranges.draw(mvp, Kind::Glass, false, self.rise).1 > 0
        })
    }

    pub(super) fn draw_chunk_group(&mut self, cam_x: f32, cam_z: f32, mvp: &Mat4, pass: Kind) {
        for (&(cx, cz), chunk) in self.chunk_vbos.iter().chain(&self.field.buffers) {
            let Some((_, _, dist_sq)) = self.visible_chunk_delta(cx, cz, cam_x, cam_z) else {
                continue;
            };
            let (first, vert_count) = chunk.ranges.draw(mvp, pass, dist_sq < 900.0, self.rise);
            if vert_count == 0 {
                continue;
            }

            self.draw_triangles(chunk.vbo, first as i32, vert_count as i32);
        }
        if pass == Kind::Terrain && !self.movers.vertices.is_empty() {
            self.phases.mark(11);
            let count = self.movers.vertices.len() / FLOATS_PER_VERTEX;
            // Unknown to the shader of the lower quality, which ignores it.
            let still = gl::get_uniform_location(self.block_program, "uStill");
            gl::uniform1f(still, 0.0);
            if self.living.is_some() {
                for (from, count) in self.movers.grains.others(count) {
                    self.draw_triangles(self.movers_vbo, from as i32, count as i32);
                }
            } else {
                self.draw_triangles(self.movers_vbo, 0, count as i32);
            }
            gl::uniform1f(still, 1.0);
            self.phases.mark(13);
        }
    }

    /// Choose what is drawn of the world beyond the exact blocks.
    pub(super) fn look_beyond(&mut self, eye: [f32; 3], mvp: &Mat4) {
        let Some(mut far) = self.far.take() else { return };
        if self.wide {
            let shown = |cx, cz| self.chunk_vbos.contains_key(&(cx, cz)) && self.visible_chunk_delta(cx, cz, eye[0], eye[2]).is_some();
            far.look(&far::View { mvp, eye, exact: self.fog_distance, shown: &shown });
        }
        self.far = Some(far);
    }

    pub(super) fn draw_distant(&self, kind: Kind) {
        let Some(far) = self.far.as_ref().filter(|_| self.wide) else { return };
        let morph = gl::get_uniform_location(self.block_program, "uMorph");
        let level = |m: far::Morph| gl::uniform3f(morph, m[0], m[1], m[2]);
        far.draw(kind, level, |vbo, first, count| self.draw_triangles(vbo, first as i32, count as i32));
    }

    pub(super) fn draw_triangles(&self, vbo: u32, first: i32, count: i32) {
        gl::bind_buffer(gl::GL_ARRAY_BUFFER, vbo);
        gl::vertex_attrib_pointer(self.a_position as u32, 3, gl::GL_FLOAT, false, STRIDE, 0);
        gl::vertex_attrib_pointer(self.a_texcoord as u32, 2, gl::GL_FLOAT, false, STRIDE, 12);
        gl::vertex_attrib_pointer(self.a_light as u32, 1, gl::GL_FLOAT, false, STRIDE, 20);
        gl::vertex_attrib_pointer(self.a_normal as u32, 3, gl::GL_FLOAT, false, STRIDE, 24);
        gl::vertex_attrib_pointer(self.a_translucency as u32, 1, gl::GL_FLOAT, false, STRIDE, 36);
        gl::draw_arrays(gl::GL_TRIANGLES, first, count);
    }
}
