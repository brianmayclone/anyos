//! Draw one picture in pass order. Camera and lighting data live only for
//! this frame, while the renderer owns the buffers reused between pictures.

use libgl_client as gl;
use crate::clock::day_phase;
use crate::mesh::Kind;
use super::chunks::STRIDE;
use super::matrix::{Mat4, look_matrix, mat4_identity, mat4_mul, perspective};
use super::sun::{DIM, GLARE, MIST, SunState, compute_sun_state, dive, lerp3, overcast, shroud, sink, smoothstep};
use super::foliage::turn;
use super::motion;
use super::{Renderer, air, fall, far, ice, post, shade, shore, smoke, tint, traced};

/// The same camera, weather and light for every pass over the main target.
struct Frame {
    eye: [f32; 3],
    now: u32,
    day: f32,
    sun: SunState,
    fog: [f32; 2],
    size: [u32; 2],
    lens: post::Lens,
    shadows_ready: bool,
    light_mvp: Mat4,
}

pub(super) type RichLight = ([f32; 3], [f32; 2], [[f32; 3]; 5]);

/// The later passes reuse the terrain projection and its lighting results.
struct Terrain {
    mvp: Mat4,
    rich: Option<RichLight>,
    view: Option<traced::View>,
    traced: Option<f32>,
}

/// GL_ZERO, which the library does not name.
const NOTHING: u32 = 0;

impl Renderer {
    pub fn render(
        &mut self,
        world: &crate::world::World,
        eye: [f32; 3],
        width: u32,
        height: u32,
        shadows_enabled: bool,
        now: u32,
    ) {
        // The driver can appear or fail while the game runs. The programs
        // of one path are of no use on the other.
        if self.for_driver != gl::get_hw_backend() {
            self.rebuild();
        }
        self.refine();

        self.phases.mark(0);
        // A cave-in or an old save can leave the eye inside a block. Its
        // faces point outwards, so drawing from here would reveal every cave.
        if let Some(id) = crate::relief::buried(world, eye) {
            if let Some(post) = &self.post {
                post.forget();
            }
            let (r, g, b) = crate::block::block_color(id, false, false);
            gl::bind_framebuffer(gl::GL_FRAMEBUFFER, 0);
            gl::viewport(0, 0, width as i32, height as i32);
            gl::clear_color(r * 0.15, g * 0.15, b * 0.15, 1.0);
            gl::clear(gl::GL_COLOR_BUFFER_BIT | gl::GL_DEPTH_BUFFER_BIT);
            return;
        }
        self.fit([width, height]);
        self.upload_movers();
        self.pools.update(world, now);
        let day = day_phase(now);
        let (sun, fog) = self.daylight(eye, day);
        self.draw_shadows(eye, &sun, shadows_enabled, now);
        let shadows_ready = self.shade.matrix().is_some();
        let light_mvp = self.shade.matrix().unwrap_or_else(mat4_identity);

        self.phases.mark(1);
        let aspect = width as f32 / height as f32;
        // From here on the size of the picture, which may be smaller than the
        // window if the graphics card makes it larger at the end.
        let window = [width, height];
        let size = self.post.as_mut().map_or(window, |post| post.choose(self.smoothing, window, self.part));
        let mirrored = self.mirror_land(&sun, eye, size, &light_mvp, shadows_ready);
        let close = shadows_ready && !self.traced.on && !self.movers.low.is_empty()
            && self.splendour.is_some_and(|own| own.has(super::splendour::CONTACT));
        if let Some(pass) = self.close_shadow.as_ref().filter(|_| close) {
            pass.capture(&self.movers.low, self.movers_vbo, &sun);
        }
        let lens = self.draw_sky(now, eye, &sun, day, size, aspect);
        let frame = Frame { eye, now, day, sun, fog, size, lens, shadows_ready, light_mvp };

        self.phases.mark(2);
        let terrain = self.draw_terrain(&frame);
        if let Some(pass) = self.close_shadow.as_mut().filter(|_| close) {
            pass.draw(&self.movers.low, world, &terrain.mvp, &frame.sun, eye);
            // Water reuses the terrain arrays, including attribute zero.
            for at in [self.a_position, self.a_texcoord, self.a_light, self.a_normal, self.a_translucency] {
                gl::enable_vertex_attrib_array(at as u32);
            }
            gl::bind_texture(gl::GL_TEXTURE_2D, 0);
            gl::bind_texture(self.kind_of_tiles(), self.terrain_tex);
        }
        self.draw_water(&frame, &terrain, mirrored);
        self.phases.mark(4);
        self.draw_glass(&frame, &terrain.mvp);
        self.phases.mark(5);
        self.draw_particles(&frame, &terrain.mvp);
        if let Some(light) = &terrain.rich {
            self.draw_blown(&frame, &terrain.mvp, light);
        }
        self.phases.mark(6);
        self.finish_frame(&frame, &terrain, window);
    }

    fn upload_movers(&mut self) {
        self.skies.cover(&mut self.movers.vertices);
        if !self.movers.vertices.is_empty() {
            gl::bind_buffer(gl::GL_ARRAY_BUFFER, self.movers_vbo);
            super::pour::pour(&mut self.movers.vertices);
        }
        if let Some(living) = &self.living {
            living.upload(&mut self.movers.grains);
        }
        self.traced.movers(self.movers_vbo, &self.movers.vertices);
        if self.post.is_some() && self.smoothing.mixes() {
            self.past.follow(&self.movers.vertices, &self.movers.marks);
            if !self.past.was.is_empty() {
                gl::bind_buffer(gl::GL_ARRAY_BUFFER, self.past_vbo);
                super::pour::pour(&mut self.past.was);
            }
        }
    }

    fn daylight(&mut self, eye: [f32; 3], day_progress: f32) -> (SunState, [f32; 2]) {
        let mut sun = compute_sun_state(day_progress);
        self.movers.sun = sun.dir;
        overcast(&mut sun, &self.weather);
        shroud(&mut sun, self.mist);
        if self.under {
            dive(&mut sun, self.above[1]);
        }
        if self.molten {
            sink(&mut sun);
        }

        // Smooth fog distance
        let fog_speed = 0.02;
        self.fog_distance += (self.target_fog_distance - self.fog_distance) * fog_speed;

        // The haze moves away while the distant land arrives.
        self.horizon = self.far.as_ref().map_or(0.0, far::Far::reach);
        self.wide = self.horizon > self.fog_distance;
        let clear = 1.0 - 0.55 * self.weather.fall;
        let (fog_start, fog_end) = if self.wide { (self.horizon * 0.145 * clear, self.horizon * clear) } else { (self.fog_distance * 0.41, self.fog_distance) };
        let hidden = |clear, thick| self.hidden(clear, thick);
        let (fog_start, fog_end) = (hidden(fog_start, MIST[0]), hidden(fog_end, MIST[1]));
        // Air no light gets to does not shine.
        self.bright += (self.skies.at(eye) - self.bright) * 0.12;
        let fog_start = (fog_start / self.bright.max(0.04)).min(fog_end * 0.95).max(fog_start);
        let (fog_start, fog_end) = if self.molten { (0.0, GLARE) } else if self.under { (0.5, DIM) } else { (fog_start, fog_end) };
        (sun, [fog_start, fog_end])
    }

    fn draw_shadows(&mut self, eye: [f32; 3], sun: &SunState, shadows_enabled: bool, now: u32) {
        // Creatures walk slowly enough for the processor to refresh less often.
        let shadow_age = if !self.for_driver {
            150
        } else if self.movers.vertices.is_empty() {
            100
        } else {
            30
        };

        let shadow_map = gl::shadow_set_map_size(self.shadow_map).max(1);
        let shadow_radius = (self.fog_distance * 0.9).max(18.0).min(shade::reach(shadow_map));
        // Anchor the shadow volume to the player. Keep its origin stable
        // between texel boundaries instead of shifting it on every step.
        let texel = (2.0 * shadow_radius) / shadow_map as f32;
        let shadow_target = eye.map(|p| gl::floor(p / texel + 0.5) * texel);
        let shadow_distance = shadow_radius + 18.0;
        let shadow_light_x = shadow_target[0] + sun.dir[0] * shadow_distance;
        let shadow_light_y = shadow_target[1] + sun.dir[1] * shadow_distance;
        let shadow_light_z = shadow_target[2] + sun.dir[2] * shadow_distance;

        if !shadows_enabled || sun.elevation <= 0.02 || !gl::shadow_available() {
            self.shade.forget();
        }
        let wanted = shadows_enabled && sun.elevation > 0.02;
        // The land casts the same shadows for a while, only what moves is new.
        if wanted && self.for_driver && self.shade.fits(now, shadow_target, shadow_radius, if self.shadow_boughs.is_some() { shade::swaying(shadow_map) } else { shade::STILL }, true) && gl::shadow_pass_again() {
            if let Some(light_mvp) = self.shade.matrix() {
                self.render_shadows(&light_mvp, false, now);
            }
            gl::shadow_pass_end();
            return;
        }
        if wanted && !self.shade.fits(now, shadow_target, shadow_radius, shadow_age, self.for_driver) {
            self.shade.forget();
            let [x, y, z] = shadow_target;
            let begin = anyos_std::sys::uptime_ms();
            if gl::shadow_pass_begin(shadow_light_x, shadow_light_y, shadow_light_z, x, y, z, shadow_radius) {
                let ptr = gl::shadow_get_light_mvp();
                let light_mvp = if ptr.is_null() { None } else { Some(unsafe { *(ptr as *const Mat4) }) };
                if let Some(light_mvp) = &light_mvp {
                    self.render_shadows(light_mvp, true, now);
                }
                gl::shadow_pass_end();
                if let Some(light_mvp) = light_mvp.filter(|_| gl::shadow_available()) {
                    if !self.for_driver {
                        gl::flush();
                    }
                    let cost = anyos_std::sys::uptime_ms().wrapping_sub(begin);
                    self.shade.drew(now, cost, shadow_target, shadow_radius, light_mvp);
                    if let Some(tint) = &mut self.tint {
                        let panes: alloc::vec::Vec<_> = self.chunk_vbos.values()
                            .map(|chunk| (chunk.vbo, chunk.ranges.draw(&light_mvp, Kind::Glass, false, self.rise)))
                            .filter(|(_, (_, count))| *count > 0)
                            .map(|(vbo, (first, count))| (vbo, first as usize, count as usize))
                            .collect();
                        tint.draw(&light_mvp, &panes, STRIDE);
                    }
                }
            }
        }
    }

    fn draw_sky(&mut self, now: u32, eye: [f32; 3], sun: &SunState, day_progress: f32, size: [u32; 2], aspect: f32) -> post::Lens {
        let [width, height] = size;
        gl::viewport(0, 0, width as i32, height as i32);
        if let Some(post) = &mut self.post {
            post.begin(width, height);
        }
        gl::clear(gl::GL_DEPTH_BUFFER_BIT);
        let fov_rad = self.fov * gl::PI / 180.0;
        let tan_half_fov = gl::tan(fov_rad * 0.5);
        let cy = gl::cos(self.yaw);
        let sy = gl::sin(self.yaw);
        let cp = gl::cos(self.pitch);
        let sp = gl::sin(self.pitch);
        let fwd = [sy * cp, -sp, -cy * cp];
        let right = [cy, 0.0, sy];
        let up = [
            right[1] * fwd[2] - right[2] * fwd[1],
            right[2] * fwd[0] - right[0] * fwd[2],
            right[0] * fwd[1] - right[1] * fwd[0],
        ];
        if !gl::draws_in_memory() {
            // The color target lives on the GPU. Filling the CPU backbuffer
            // here would be lost when the completed frame is read back.
            gl::disable(gl::GL_DEPTH_TEST);
            gl::disable(gl::GL_BLEND);
            gl::use_program(self.sky_program);
            self.sky
                .set(sun, eye, day_progress, self.clouds);
            for (loc, rgb) in [
                (self.u_cam_fwd, fwd),
                (self.u_cam_right, right),
                (self.u_cam_up, up),
            ] {
                gl::uniform3f(loc, rgb[0], rgb[1], rgb[2]);
            }
            let fall = if self.falls { falling(now) } else { [[0.0; 3], [0.0, 1.0, 0.0], [0.0; 3]] };
            let loc = |name| gl::get_uniform_location(self.sky_program, name);
            gl::uniform3f(loc("uFallFrom"), fall[0][0], fall[0][1], fall[0][2]);
            gl::uniform3f(loc("uFallTo"), fall[1][0], fall[1][1], fall[1][2]);
            gl::uniform2f(loc("uFall"), fall[2][0], fall[2][1]);
            let [shown, time] = super::veil::light(self.veil, now);
            gl::uniform2f(loc("uCurtain"), shown, time);
            if let Some(own) = self.splendour {
                let puffs = if own.fine() { self.natural(super::splendour::CLOUDS, eye) } else { 0.0 };
                gl::uniform1f(loc("uPuffs"), puffs);
            }
            gl::uniform1f(self.u_tan_half_fov, tan_half_fov);
            gl::uniform1f(self.u_aspect, aspect);
            let pos = self.a_sky_pos as u32;
            gl::bind_buffer(gl::GL_ARRAY_BUFFER, self.sky_vbo);
            gl::enable_vertex_attrib_array(pos);
            gl::vertex_attrib_pointer(pos, 2, gl::GL_FLOAT, false, 8, 0);
            gl::draw_arrays(gl::GL_TRIANGLES, 0, 6);
            gl::disable_vertex_attrib_array(pos);
        } else {
            let sky_params = [
                sun.sky_top[0],
                sun.sky_top[1],
                sun.sky_top[2],
                sun.sky_horizon[0],
                sun.sky_horizon[1],
                sun.sky_horizon[2],
                sun.sky_bottom[0],
                sun.sky_bottom[1],
                sun.sky_bottom[2],
                sun.dir[0],
                sun.dir[1],
                sun.dir[2],
                sun.color[0],
                sun.color[1],
                sun.color[2],
                sun.visible_size,
                sun.visible_opacity,
                fwd[0],
                fwd[1],
                fwd[2],
                right[0],
                right[1],
                right[2],
                up[0],
                up[1],
                up[2],
                tan_half_fov,
                aspect,
            ];
            gl::forger_sky_fill(&sky_params);
        }
        post::Lens { tan: tan_half_fov, aspect, right, up, forward: fwd }
    }

    fn draw_terrain(&mut self, frame: &Frame) -> Terrain {
        let eye @ [cam_x, cam_y, cam_z] = frame.eye;
        let [width, height] = frame.size;
        let [fog_start, fog_end] = frame.fog;
        let post::Lens { tan: tan_half_fov, aspect, right, up, forward: fwd } = frame.lens;
        let sun = &frame.sun;
        let now = frame.now;
        gl::enable(gl::GL_DEPTH_TEST);
        gl::depth_func(gl::GL_LESS);
        gl::disable(gl::GL_BLEND);

        gl::use_program(self.block_program);

        // Build view-projection matrix for block pass
        let mut proj = perspective(self.fov, aspect, post::NEAR, post::FAR);
        if let Some(post) = &self.post {
            [proj[8], proj[9]] = post.aside(width, height);
        }
        let view = look_matrix(cam_x, cam_y, cam_z, self.yaw, self.pitch);
        let mvp = mat4_mul(&proj, &view);

        self.log_first_draw(eye, frame.fog, &mvp);
        gl::uniform_matrix4fv(self.u_mvp, false, &mvp);
        gl::uniform3f(
            self.u_fog_color,
            sun.sky_horizon[0],
            sun.sky_horizon[1],
            sun.sky_horizon[2],
        );
        gl::uniform1f(self.u_fog_start, fog_start);
        gl::uniform1f(self.u_fog_end, fog_end);
        gl::uniform1f(self.u_sun_brightness, sun.brightness);
        gl::uniform3f(self.u_block_sun_dir, sun.dir[0], sun.dir[1], sun.dir[2]);
        gl::uniform_matrix4fv(self.u_light_mvp, false, &frame.light_mvp);
        super::foliage::ground(self.u_rich[9], self.u_rich[10], &self.weather);
        super::foliage::wind(self.u_rich[6], turn(now), self.weather.fall);
        if self.post.is_some() {
            super::foliage::treads(self.block_program, &self.trodden);
        }
        let clouded = self.splendour.is_some_and(|own| own.has(super::splendour::CLOUDS));
        self.drifting = [frame.day, sun.veil, if clouded { 0.72 * sun.visible_opacity * smoothstep(0.1, 0.35, sun.elevation) } else { 0.0 }];
        self.drift(self.block_program);
        if let Some(own) = self.splendour {
            // How wide the edge gets for every block between shadow and caster,
            // in the measures of the map.
            let m = &frame.light_mvp;
            let along = |k: usize| crate::math::length([m[k], m[k + 4], m[k + 8]]);
            let soft = if own.has(super::splendour::CONTACT) { 0.013 * along(0) / along(2).max(0.000001) } else { 0.0 };
            gl::uniform1f(gl::get_uniform_location(self.block_program, "uSoft"), soft);
        }
        let rich = self.post.is_some().then(|| self.set_rich_light(sun, eye, now));
        let view = rich.filter(|_| self.traced.on).map(|(dir, _, light)| traced::View {
            eye,
            right,
            up,
            ahead: fwd,
            tan: tan_half_fov,
            aspect,
            sun: dir,
            sunlight: light[0],
            sky: light[1],
            bounce: light[2],
            tones: self.weather.tones(),
            ground: [self.weather.snow, self.weather.wet],
            lamps: self.lamps.near(),
            glows: self.traced.glows,
        });
        let traced = self.traced.light(self.block_program, view.as_ref(), width, height, now);
        self.bind_terrain(eye, frame.shadows_ready, now);
        self.phases.mark(3);
        // Snow buries the grass.
        let above = 0.4 * (1.0 - self.weather.snow * 1.4).max(0.0);
        let thick = if above > 0.0 && self.turf.grows() { 1.0 / self.turf.reach()[0] } else { 0.0 };
        let below = gl::get_uniform_location(self.block_program, "uBelowTurf");
        gl::uniform1f(below, thick);
        // Where twigs are drawn, what stands for them in shadows is hidden.
        let hide = gl::get_uniform_location(self.block_program, "uHide");
        gl::uniform1f(hide, (!self.bare && self.branches.is_some()) as u8 as f32);
        self.draw_chunk_group(cam_x, cam_z, &mvp, Kind::Terrain);
        gl::uniform1f(hide, 0.0);
        gl::uniform1f(below, 0.0);
        self.foliage.draw(&mvp, eye, |vbo, count| self.draw_triangles(vbo, 0, count));
        if above > 0.0 {
            let turf = gl::get_uniform_location(self.block_program, "uTurf");
            let [none, span] = self.turf.reach();
            gl::uniform3f(turf, none, span, 0.4 - above);
            gl::disable(gl::GL_CULL_FACE);
            self.turf.draw(&mvp, eye, |vbo, count| self.draw_triangles(vbo, 0, count));
            gl::enable(gl::GL_CULL_FACE);
            gl::uniform3f(turf, 0.0, 0.0, 0.0);
        }
        self.phases.mark(11);
        // The CPU rasterizer batches triangles across multiple workers.
        // Complete the terrain pass before reading the lake bed underneath.
        if traced.is_some() {
            // Rays only know the exact blocks.
            gl::uniform3f(gl::get_uniform_location(self.block_program, "uTracing"), 0.0, 0.0, 0.0);
        }
        self.look_beyond(eye, &mvp);
        self.draw_distant(Kind::Terrain);
        if let (false, Some(branches), Some(light)) = (self.bare, &self.branches, rich) {
            branches.draw(self, &mvp, &frame.light_mvp, frame.shadows_ready, eye, light, now);
        }
        if let (Some(living), Some(light)) = (&self.living, rich) {
            living.draw(self, &mvp, &frame.light_mvp, frame.shadows_ready, eye, light, now);
        }
        self.phases.mark(12);
        gl::flush();
        self.phases.mark(3);
        Terrain { mvp, rich, view, traced }
    }

    fn bind_terrain(&self, eye: [f32; 3], shadows_ready: bool, now: u32) {
        let shadow_map_size = gl::shadow_get_map_size().max(1) as f32;
        gl::uniform2f(
            self.u_shadow_texel_size,
            self.shadow_softness_scale / shadow_map_size,
            self.shadow_softness_scale / shadow_map_size,
        );
        gl::uniform1f(
            self.u_shadow_strength,
            if shadows_ready {
                self.shadow_strength
            } else {
                0.0
            },
        );

        gl::active_texture(gl::GL_TEXTURE0);
        gl::uniform1i(self.u_texture, 0);
        // The water pass reuses these units. Restore both on every frame.
        gl::active_texture(gl::GL_TEXTURE0 + 1);
        gl::bind_texture(self.kind_of_tiles(), self.normal_tex);
        gl::uniform1i(self.u_normal_map, 1);
        if self.layered {
            gl::active_texture(gl::GL_TEXTURE0 + super::material::UNIT);
            gl::bind_texture(gl::GL_TEXTURE_2D_ARRAY, self.stuff_tex);
            gl::uniform1i(gl::get_uniform_location(self.block_program, "uStuff"), super::material::UNIT as i32);
        }
        gl::active_texture(gl::GL_TEXTURE0 + 2);
        gl::bind_texture(gl::GL_TEXTURE_2D, self.clouds);
        gl::uniform1i(self.u_variation, 2);
        gl::active_texture(gl::GL_TEXTURE0 + gl::shadow_get_unit());
        gl::bind_texture(
            gl::GL_TEXTURE_2D,
            if shadows_ready {
                gl::shadow_get_texture()
            } else {
                self.white
            },
        );
        gl::uniform1i(self.u_shadow_map, gl::shadow_get_unit() as i32);
        if self.tint.is_some() {
            let tint = self.tint.as_ref().filter(|_| shadows_ready).and_then(tint::Tint::texture);
            gl::active_texture(gl::GL_TEXTURE0 + tint::UNIT);
            gl::bind_texture(gl::GL_TEXTURE_2D, tint.unwrap_or(self.white));
            gl::uniform1i(self.u_tint, tint::UNIT as i32);
        }
        gl::active_texture(gl::GL_TEXTURE0);

        gl::enable_vertex_attrib_array(self.a_position as u32);
        gl::enable_vertex_attrib_array(self.a_texcoord as u32);
        gl::enable_vertex_attrib_array(self.a_light as u32);
        gl::enable_vertex_attrib_array(self.a_normal as u32);
        gl::enable_vertex_attrib_array(self.a_translucency as u32);

        gl::bind_texture(self.kind_of_tiles(), self.terrain_tex);
        if self.layered {
            // Whole numbers for every scale the shader lays a material in.
            let near = eye.map(|v| gl::floor(v * 0.01) * 100.0);
            gl::uniform3f(self.u_near, near[0], near[1], near[2]);
            gl::uniform1f(gl::get_uniform_location(self.block_program, "uFine"), self.smoothing.finer());
            let w = &self.weather;
            gl::uniform3f(gl::get_uniform_location(self.block_program, "uRain"), turn(now) * 10.0, w.fall * (1.0 - w.flakes), w.wet);
            if let Some(basin) = &self.basin {
                basin.bind(self.block_program);
                let leaves = self.splendour.is_some_and(|own| own.has(super::splendour::FLOOR));
                gl::uniform1f(gl::get_uniform_location(self.block_program, "uFloor"), leaves as u8 as f32);
            }
        }
        gl::uniform1f(gl::get_uniform_location(self.block_program, "uStill"), 1.0);
        let morph = gl::get_uniform_location(self.block_program, "uMorph");
        // The exact ground stays as it is.
        gl::uniform3f(morph, 0.0, 0.0, 0.0);
    }

    fn draw_water(&mut self, frame: &Frame, terrain: &Terrain, mirrored: Option<f32>) {
        let eye @ [cam_x, _, cam_z] = frame.eye;
        let sun = &frame.sun;
        let [fog_start, fog_end] = frame.fog;
        let [width, height] = frame.size;
        let right = frame.lens.right;
        let mvp = &terrain.mvp;
        let rich = terrain.rich;
        // Both the native driver and the CPU JIT run the water pass.
        // Each fragment reads immutable sky and terrain textures and blends
        // only its own destination pixel.
        // From below there is no land to mirror.
        let mirrors = self.raytrace_enabled && !self.under;
        let shown = self.mirror.as_ref().zip(mirrored);
        let water = shown.map_or(&self.water[mirrors as usize], |((_, water), _)| water);
        gl::use_program(water.program);
        water
            .sky
            .set(sun, eye, frame.day, self.clouds);
        if let Some(((mirror, water), level)) = shown {
            mirror.show(water.program, level, right);
        } else if mirrors {
            self.surface.bind(water, cam_x, cam_z, self.atlas_tex);
            gl::uniform1f(water.ray_shadows, if frame.shadows_ready { 1.0 } else { 0.0 });
        }
        gl::uniform_matrix4fv(water.mvp, false, mvp);
        gl::uniform1f(water.rise, self.rise);
        let swell = ([self.sea.phases[0], self.sea.phases[1], self.sea.phases[2], if self.shows_waves() { self.sea.force } else { 0.0 }], self.fog_distance - 20.0);
        gl::uniform4f(gl::get_uniform_location(water.program, "uSwell"), swell.0[0], swell.0[1], swell.0[2], swell.0[3]);
        gl::uniform1f(gl::get_uniform_location(water.program, "uSwellEnd"), swell.1);
        // As thick as the air over land at the height of the water.
        let air = rich.map_or([fog_start, fog_end], |(_, [thick, reach], _)| [thick * 0.52, reach]);
        gl::uniform2f(water.fog, air[0], air[1]);
        gl::uniform1f(water.brightness, sun.brightness * (0.5 + 0.5 * sun.direct));
        if self.splendour.is_some() {
            gl::uniform1f(gl::get_uniform_location(water.program, "uClear"), self.natural(super::splendour::CLEAR, eye));
        }
        if self.traced.ready {
            self.traced.wet(water.program, terrain.view.as_ref(), width, height);
        }
        gl::blend_func_separate(
            gl::GL_SRC_ALPHA,
            gl::GL_ONE_MINUS_SRC_ALPHA,
            gl::GL_ONE,
            gl::GL_ONE_MINUS_SRC_ALPHA,
        );
        gl::enable(gl::GL_BLEND);
        let program = water.program;
        let waves = self.lift_water(eye);
        if waves > 0 {
            self.draw_triangles(self.sheet_vbo, 0, waves);
            // The same places once more without a colour, as near as the calm
            // surface, so that the coarse water does not show there.
            gl::blend_func(NOTHING, gl::GL_ONE);
            let cover = *self.cover.get_or_insert_with(|| super::program::compile_program(super::shaders::VS_WATER, super::shaders::FS_COVER));
            gl::use_program(cover);
            let at = |name| gl::get_uniform_location(cover, name);
            gl::uniform_matrix4fv(at("uMVP"), false, mvp);
            gl::uniform1f(at("uRise"), self.rise);
            gl::uniform3f(at("uEye"), eye[0], eye[1], eye[2]);
            gl::uniform4f(at("uSwell"), swell.0[0], swell.0[1], swell.0[2], swell.0[3]);
            gl::uniform1f(at("uSwellEnd"), swell.1);
            self.draw_triangles(self.sheet_vbo, waves, waves);
            gl::use_program(program);
            gl::blend_func_separate(gl::GL_SRC_ALPHA, gl::GL_ONE_MINUS_SRC_ALPHA, gl::GL_ONE, gl::GL_ONE_MINUS_SRC_ALPHA);
        }
        self.draw_chunk_group(cam_x, cam_z, mvp, Kind::Water);
        if self.pools.count > 0 {
            self.draw_triangles(self.pools.vbo, 0, self.pools.count);
        }
        self.draw_distant(Kind::Water);
        if let (Some(shore), Some((_, fog, light))) = (&self.shore, rich) {
            let light = [0, 1, 2].map(|k| light[0][k] * 0.5 + light[1][k]);
            shore.begin(&shore::Scene { mvp, eye, light, fog, now: frame.now, clouds: self.clouds, rise: self.rise, swell }, &self.lamps);
            gl::depth_func(gl::GL_LEQUAL);
            self.draw_chunk_group(cam_x, cam_z, mvp, Kind::Water);
            if waves > 0 {
                self.draw_triangles(self.sheet_vbo, waves, waves);
            }
            gl::depth_func(gl::GL_LESS);
        }
        if let Some(sheet) = self.ice.as_ref().filter(|_| self.frost > 0.0) {
            let (light, sky, fog) = match &rich {
                Some((_, fog, light)) => ([0, 1, 2].map(|k| (light[0][k] * 0.5 + light[1][k]) * self.bright), sun.sky_horizon.map(|c| c * c * self.bright), *fog),
                None => ([sun.brightness * (0.5 + 0.5 * sun.direct); 3], sun.sky_horizon.map(|c| c * c), [1.0 / (fog_end * fog_end * 0.4), fog_end]),
            };
            sheet.begin(&ice::Scene {
                mvp,
                eye,
                light,
                sky,
                sun: rich.map_or([0.0, 1.0, 0.0], |(dir, _, _)| dir),
                fog,
                clouds: self.clouds,
                rise: self.rise,
                swell,
                grown: self.frost,
                snow: self.weather.snow,
                plain: rich.is_none(),
            });
            gl::depth_func(gl::GL_LEQUAL);
            self.draw_chunk_group(cam_x, cam_z, mvp, Kind::Water);
            self.draw_distant(Kind::Water);
            gl::depth_func(gl::GL_LESS);
        }
        gl::disable(gl::GL_BLEND);
    }

    /// Small pieces of water around the eye with their waves. The number of
    /// corners, as many that cover the coarse water follow.
    fn lift_water(&mut self, eye: [f32; 3]) -> i32 {
        if self.under || self.frost > 0.0 || !self.waves.awake() {
            return 0;
        }
        let (from, side) = (self.waves.from, super::waves::BLOCKS);
        let near = |key: &(i32, i32)| [(key.0, from[0]), (key.1, from[1])].iter().all(|(c, from)| c * 16 < from + side && c * 16 + 16 > *from);
        let water = self.chunk_vbos.iter().filter(|(key, _)| near(key)).map(|(_, c)| &c.water[..]);
        self.sheet.build(&self.waves, water, eye);
        if self.sheet.count > 0 {
            if self.sheet_vbo == 0 {
                gl::gen_buffers(1, core::slice::from_mut(&mut self.sheet_vbo));
            }
            gl::bind_buffer(gl::GL_ARRAY_BUFFER, self.sheet_vbo);
            super::pour::pour(&mut self.sheet.vertices);
        }
        self.sheet.count as i32
    }

    fn draw_glass(&mut self, frame: &Frame, mvp: &Mat4) {
        let eye @ [cam_x, _, cam_z] = frame.eye;
        let sun = &frame.sun;
        let [fog_start, fog_end] = frame.fog;
        let post::Lens { right, up, .. } = frame.lens;
        if self.glass_in_view(eye, mvp) {
            gl::flush();
            let behind = self.post.as_ref().map(|post| post.behind(self.sky_vbo));
            // The copy pass uses attributes of its own.
            for at in [self.a_position, self.a_texcoord, self.a_light, self.a_normal, self.a_translucency] {
                gl::enable_vertex_attrib_array(at as u32);
            }
            let glass = &self.glass;
            gl::use_program(glass.program);
            glass.sky.set(sun, eye, frame.day, self.clouds);
            gl::uniform_matrix4fv(glass.mvp, false, mvp);
            gl::uniform2f(glass.fog, fog_start, fog_end);
            gl::uniform1f(glass.brightness, sun.brightness);
            if let Some(behind) = behind {
                let at = |name| gl::get_uniform_location(glass.program, name);
                gl::uniform3f(at("uCamRight"), right[0], right[1], right[2]);
                gl::uniform3f(at("uCamUp"), up[0], up[1], up[2]);
                gl::active_texture(gl::GL_TEXTURE0 + 1);
                gl::bind_texture(gl::GL_TEXTURE_2D, behind);
                gl::uniform1i(at("uBehind"), 1);
                gl::uniform2f(at("uRain"), if self.weather.fall > 0.05 { (frame.now % 1_000_000) as f32 * 0.001 } else { 0.0 }, self.weather.wet);
                gl::active_texture(gl::GL_TEXTURE0);
            } else {
                gl::enable(gl::GL_BLEND);
            }
            self.draw_chunk_group(cam_x, cam_z, mvp, Kind::Glass);
            self.draw_distant(Kind::Glass);
            gl::disable(gl::GL_BLEND);
        }
        gl::disable_vertex_attrib_array(self.a_position as u32);
        gl::disable_vertex_attrib_array(self.a_texcoord as u32);
        gl::disable_vertex_attrib_array(self.a_light as u32);
        gl::disable_vertex_attrib_array(self.a_normal as u32);
        gl::disable_vertex_attrib_array(self.a_translucency as u32);
    }

    /// What the wind carries, lit by the same sun as the land.
    fn draw_blown(&self, frame: &Frame, mvp: &Mat4, (dir, _, light): &RichLight) {
        let Some((blown, own)) = self.blown.as_ref().zip(self.splendour).filter(|b| b.1.has(super::splendour::BLOWN) && !self.under) else { return };
        let post::Lens { right, up, .. } = frame.lens;
        let dust = if own.has(super::splendour::SHAFTS) { 0.5 * frame.sun.visible_opacity * (1.0 - self.weather.fall) } else { 0.0 };
        let view = super::blown::View { mvp, light_mvp: &frame.light_mvp, shadows: frame.shadows_ready, eye: frame.eye, right, up, sun_dir: *dir, sun: light[0], sky: light[1] };
        blown.draw(&view, self.weather.tones()[1], dust);
    }

    fn draw_particles(&mut self, frame: &Frame, mvp: &Mat4) {
        let eye = frame.eye;
        let sun = &frame.sun;
        let post::Lens { right, up, .. } = frame.lens;
        let air = if self.post.is_some() { sun.sky_horizon.map(|c| c * c * 1.25 + 0.012) } else { sun.sky_horizon.map(|c| c * 0.95) };
        // Clouds of smoke keep some grey in a red evening.
        let grey = (air[0] + air[1] + air[2]) / 3.0;
        let air = air.map(|c| c * 0.4 + grey * 0.6);
        self.smoke.draw(mvp, eye, right, up, air);
        let rockets = self.fireworks.sparks.iter().map(|s| smoke::Disc { pos: s.pos, wide: s.size, high: s.size, light: s.color, dense: s.glow() });
        self.smoke.also(rockets.collect(), mvp, eye, right, up, air);
        self.smoke.also(self.movers.insects.discs(), mvp, eye, right, up, air);
        self.smoke.also(self.spray.discs(), mvp, eye, right, up, air);
        for (tone, discs) in self.spray.clouds() {
            self.smoke.also(discs, mvp, eye, right, up, [0, 1, 2].map(|k| air[k] * tone[k]));
        }
        self.bubbles.draw(mvp, eye, right, up, if self.under { [0.42, 0.78, 0.82].map(|c| c * (0.15 + sun.brightness * 0.85)) } else { air });
        if self.weather.fall > 0.01 {
            // Drops take the light of the air around them.
            let color = if self.post.is_some() { sun.sky_horizon.map(|c| c * c * 1.2 + 0.012) } else { sun.sky_horizon };
            self.fall.draw(&self.weather, &fall::Scene { mvp, eye, right, color, now: frame.now });
        }
    }

    fn finish_frame(&self, frame: &Frame, terrain: &Terrain, window: [u32; 2]) {
        if let Some(post) = &self.post {
            let lens = &frame.lens;
            let eye = frame.eye;
            let sun = &frame.sun;
            let mist = air::mist(frame.day, &self.weather);
            let (dir, _, light) = terrain.rich.unwrap_or(([0.0, 1.0, 0.0], [0.0; 2], [[0.0; 3]; 5]));
            let haze = post::Haze {
                place: eye,
                eye: air::near_origin(eye),
                dir,
                color: light[3].map(|c| c * 0.95 + 0.004),
                glow: if self.under { air::square(sun.color, 2.4 * sun.direct * sun.brightness * self.above[1]) } else { light[0].map(|c| c * 0.55) },
                mist: if self.under { [0.11, self.above[0], 22.0] } else { [mist * 0.05 * self.bright, self.air.low() + 2.0, 110.0] },
                under: self.under,
                mask: self.mask,
                faint: self.faint,
                heats: air::heats(&self.fires, eye, lens),
                pattern: self.clouds,
                light: self.splendour.map(|own| self.light(own, frame, light[3])),
                now: frame.now,
            };
            let movers = motion::Movers { vbo: self.movers_vbo, was: self.past_vbo, count: (self.past.was.len() / motion::EACH) as i32 };
            post.follow(&movers, &terrain.mvp, eye, lens);
            // Traced light knows its corners, and how dark it is.
            let depths = post::Depths { ramps: self.focus.ramps(), blur: self.blur };
            post.end(lens, sun, &haze, &depths, terrain.traced.map(|eyes| (self.white, eyes)), window, self.sky_vbo);
        }
    }

    /// Where the shadows of the clouds are, for a program that shows them.
    pub(super) fn drift(&self, program: u32) {
        if self.splendour.is_some() {
            let [x, veil, dark] = self.drifting;
            gl::uniform3f(gl::get_uniform_location(program, "uDrift"), x, veil, dark);
            gl::uniform1i(gl::get_uniform_location(program, "uVariation"), 2);
        }
    }

    /// How much of an effect of `natural.rs` there is where the eye is.
    pub(super) fn natural(&self, what: u32, eye: [f32; 3]) -> f32 {
        let away = self.movers.bench.map(|c| crate::math::length([c.pos[0] as f32 - eye[0], 0.0, c.pos[2] as f32 - eye[2]]));
        if self.splendour.is_some_and(|own| own.has(what)) { super::natural::strength(away) } else { 0.0 }
    }

    /// Blocks up to which there is land to see.
    fn reach(&self) -> f32 {
        if self.wide { self.horizon } else { self.fog_distance.max(16.0) }
    }

    fn light(&self, own: super::splendour::Splendour, frame: &Frame, fog: [f32; 3]) -> post::Light {
        use super::splendour::{CONTACT, DEEP, HEAT, LAYERS, SHAFTS};
        let sun = &frame.sun;
        let day = sun.visible_opacity * sun.direct;
        let w = &self.weather;
        // A low sun shines through more of it, and after rain the air is moist.
        let low = 1.0 - smoothstep(0.15, 0.75, sun.elevation);
        let dust = (0.0032 + 0.0026 * low + 0.004 * w.wet + 0.006 * self.air.sand()) * (1.0 - 0.8 * w.fall);
        post::Light {
            shadow: frame.shadows_ready.then_some(frame.light_mvp),
            drift: self.drifting,
            dust: [if own.has(SHAFTS) { dust * day } else { 0.0 }, self.air.low() + 6.0, 90.0],
            looks: own.looks(),
            small: if own.has(CONTACT) { day } else { 0.0 },
            hot: if own.has(HEAT) { self.air.sand() * day * smoothstep(0.35, 0.8, sun.elevation) * (1.0 - w.wet) } else { 0.0 },
            deep: if own.has(DEEP) && !self.under { 0.3 + 0.7 * smoothstep(-0.05, 0.25, sun.elevation) } else { 0.0 },
            // Rain and thick fog hide the hills by themselves.
            layers: [self.natural(LAYERS, frame.eye) * 1.5 * smoothstep(-0.05, 0.2, sun.elevation) * (1.0 - w.fall) * (1.0 - self.mist).max(0.0) / self.reach(), self.air.low(), self.reach()],
            blue: [fog[0] * 0.50, fog[1] * 0.66, fog[2] * 0.86],
        }
    }

    /// Sun or moon, sky and haze in linear light.
    /// Returns what the distant land needs of it: direction, haze and light.
    fn set_rich_light(&self, sun: &SunState, eye: [f32; 3], now: u32) -> RichLight {
        let square = |c: [f32; 3], k: f32| c.map(|v| v * v * k);
        let day = smoothstep(-0.05, 0.25, sun.elevation);
        let moon = 1.0 - smoothstep(-0.12, 0.02, sun.elevation);
        // The moon stands opposite the sun.
        let dir = if sun.elevation < -0.06 { sun.dir.map(|v| -v) } else { sun.dir };
        let mut light = square(sun.color, 2.3 * day * sun.direct);
        let mut sky = square(lerp3(sun.sky_top, sun.sky_horizon, 0.5), 1.7);
        // Squaring makes the blue of the sky stronger than its light is.
        let grey = sky[0] * 0.3 + sky[1] * 0.6 + sky[2] * 0.1;
        sky = lerp3(sky, [grey; 3], 0.58);
        let mut bounce = square(sun.sky_horizon, 0.6);
        for (i, tone) in [0.42, 0.58, 1.0].into_iter().enumerate() {
            light[i] += 0.26 * moon * tone;
            sky[i] += 0.085 * moon * tone + 0.006;
            bounce[i] += 0.03 * moon * tone + 0.004;
        }
        let mut fog = square(sun.sky_horizon, 1.25);
        for (f, dark) in fog.iter_mut().zip([0.008, 0.013, 0.03]) {
            *f += dark * moon;
        }
        let glow = square(sun.color, 0.55 * sun.visible_opacity);
        gl::uniform3f(self.u_block_sun_dir, dir[0], dir[1], dir[2]);
        gl::uniform3f(self.u_fog_color, fog[0], fog[1], fog[2]);
        let (f, dark) = (sun.front, square(sun.front_color, 1.25));
        gl::uniform4f(gl::get_uniform_location(self.block_program, "uFront"), f[0], f[1], f[2], f[3]);
        gl::uniform3f(gl::get_uniform_location(self.block_program, "uFrontAir"), dark[0], dark[1], dark[2]);
        for (at, v) in self.u_rich.iter().zip([eye, light, sky, bounce, glow]) {
            gl::uniform3f(*at, v[0], v[1], v[2]);
        }
        if self.splendour.is_some() {
            gl::uniform1f(gl::get_uniform_location(self.block_program, "uField"), self.natural(super::splendour::DEEP, eye));
        }
        let w = &self.weather;
        let (reach, thick) = if self.wide { (self.horizon, 1.5 + 26.0 * w.fall + 3.0 * w.cloud) } else { (self.fog_distance.max(16.0), 1.1 + 4.5 * w.fall + 0.8 * w.cloud) };
        let (reach, thick) = (self.hidden(reach, MIST[1]), self.hidden(thick, 8.0));
        let (reach, thick) = if self.molten { (GLARE, 5.0) } else if self.under { (DIM, 3.0) } else { (reach, thick) };
        let air = [thick * self.bright / (reach * reach), reach];
        gl::uniform2f(self.u_rich[5], air[0], air[1]);
        for (at, t) in self.u_rich[7..].iter().zip(w.tones()) {
            gl::uniform4f(*at, t[0], t[1], t[2], t[3]);
        }
        self.lamps.set(self.chunk_vbos.values().flat_map(|c| &c.torches).chain(&self.fires), eye, turn(now));
        (dir, air, [light, sky, bounce, fog, glow])
    }

    /// A value of clear air on its way to that of thick fog.
    fn hidden(&self, clear: f32, thick: f32) -> f32 {
        clear + (thick - clear) * smoothstep(0.0, 0.5, self.mist)
    }
}

/// The shooting star of this moment: begin and end of its way, how far it has
/// come and how bright it is. One follows the other after some seconds.
fn falling(now: u32) -> [[f32; 3]; 3] {
    use crate::math::{normalize, sin_cos};
    const EACH: u32 = 3_400;
    const LASTS: f32 = 1.15;
    let n = crate::land::mix(now / EACH + 77);
    let part = |shift: u32| (n >> shift & 255) as f32 / 255.0;
    let after = (now % EACH) as f32 * 0.001 - part(0) * 2.2;
    let t = after / LASTS;
    if !(0.0..1.0).contains(&t) {
        return [[0.0; 3], [0.0, 1.0, 0.0], [0.0; 3]];
    }
    // Most of them over the water, where the bench looks to.
    let (turn, high) = ((part(8) - 0.5) * 3.4, 0.32 + part(16) * 0.5);
    let point = |turn: f32, high: f32| {
        let ((s, c), (up, level)) = (sin_cos(turn), sin_cos(high));
        normalize([s * level, up, c * level])
    };
    let side = 0.24 + part(4) * 0.26;
    [point(turn, high), point(turn - side, high - side * 0.62), [t, (1.2 + part(12) * 2.6) * (t * 6.0).min(1.0) * (1.0 - t * t), 0.0]]
}
