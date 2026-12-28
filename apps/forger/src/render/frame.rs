//! One picture from the shadows to the last pass over it, and which chunks and
//! movers are drawn in it.

use libgl_client as gl;
use crate::clock::day_phase;
use crate::mesh::{FLOATS_PER_VERTEX, Kind};
use super::matrix::{Mat4, look_matrix, mat4_identity, mat4_mul, perspective};
use super::sun::{DIM, MIST, SunState, compute_sun_state, dive, lerp3, overcast, shroud, smoothstep};
use super::{Renderer, air, fall, far, ice, mirror, post, shade, shore, smoke, tint, traced};

impl Renderer {
    pub fn render(
        &mut self,
        cam_x: f32,
        cam_y: f32,
        cam_z: f32,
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
        self.skies.cover(&mut self.movers.vertices);
        if !self.movers.vertices.is_empty() {
            gl::bind_buffer(gl::GL_ARRAY_BUFFER, self.movers_vbo);
            gl::buffer_data_f32(gl::GL_ARRAY_BUFFER, &self.movers.vertices, gl::GL_STATIC_DRAW);
        }
        self.traced.movers(self.movers_vbo, &self.movers.vertices);
        // Creatures walk slowly enough for the processor to refresh less often.
        let shadow_age = if !self.for_driver {
            150
        } else if self.movers.vertices.is_empty() {
            100
        } else {
            30
        };

        // ── Day/Night cycle ──────────────────────────────────────────
        let day_progress = day_phase(now);
        let mut sun = compute_sun_state(day_progress);
        self.movers.sun = sun.dir;
        overcast(&mut sun, &self.weather);
        shroud(&mut sun, self.mist);
        if self.under {
            dive(&mut sun);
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
        self.bright += (self.skies.at([cam_x, cam_y, cam_z]) - self.bright) * 0.12;
        let fog_start = (fog_start / self.bright.max(0.04)).min(fog_end * 0.95).max(fog_start);
        let (fog_start, fog_end) = if self.under { (0.5, DIM) } else { (fog_start, fog_end) };
        let shadow_map = gl::shadow_set_map_size(self.shadow_map).max(1);
        let shadow_radius = (self.fog_distance * 0.9).max(18.0).min(shade::reach(shadow_map));
        // Anchor the shadow volume to the player. Keep its origin stable
        // between texel boundaries instead of shifting it on every step.
        let texel = (2.0 * shadow_radius) / shadow_map as f32;
        let shadow_target = [cam_x, cam_y, cam_z].map(|p| gl::floor(p / texel + 0.5) * texel);
        let shadow_distance = shadow_radius + 18.0;
        let shadow_light_x = shadow_target[0] + sun.dir[0] * shadow_distance;
        let shadow_light_y = shadow_target[1] + sun.dir[1] * shadow_distance;
        let shadow_light_z = shadow_target[2] + sun.dir[2] * shadow_distance;

        if !shadows_enabled || sun.elevation <= 0.02 || !gl::shadow_available() {
            self.shade.forget();
        }
        if shadows_enabled && sun.elevation > 0.02 && !self.shade.fits(now, shadow_target, shadow_radius, shadow_age, self.for_driver) {
            self.shade.forget();
            let [x, y, z] = shadow_target;
            let begin = anyos_std::sys::uptime_ms();
            if gl::shadow_pass_begin(shadow_light_x, shadow_light_y, shadow_light_z, x, y, z, shadow_radius) {
                let ptr = gl::shadow_get_light_mvp();
                let light_mvp = if ptr.is_null() { None } else { Some(unsafe { *(ptr as *const Mat4) }) };
                if let Some(light_mvp) = &light_mvp {
                    self.render_shadow_chunks(light_mvp);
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
                            .map(|chunk| (chunk.vbo, chunk.ranges.draw(&light_mvp, Kind::Glass, false)))
                            .filter(|(_, (_, count))| *count > 0)
                            .map(|(vbo, (first, count))| (vbo, first as usize, count as usize))
                            .collect();
                        tint.draw(&light_mvp, &panes, (FLOATS_PER_VERTEX * 4) as i32);
                    }
                }
            }
        }
        let shadows_ready = self.shade.matrix().is_some();
        let light_mvp = self.shade.matrix().unwrap_or_else(mat4_identity);

        self.phases.mark(1);
        // -- Depth clear + direct sky fill --
        let aspect = width as f32 / height as f32;
        // From here on the size of the picture, which may be smaller than the
        // window if the graphics card makes it larger at the end.
        let window = [width, height];
        let [width, height] = self.post.as_mut().map_or(window, |post| post.choose(self.smoothing, window));
        let mirrored = self.mirror_land(&sun, [cam_x, cam_y, cam_z], [width, height], &light_mvp, shadows_ready);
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
        // Browsers have a graphics card also for the plain picture.
        if gl::get_hw_backend() || cfg!(target_family = "wasm") {
            // The color target lives on the GPU. Filling the CPU backbuffer
            // here would be lost when the completed frame is read back.
            gl::disable(gl::GL_DEPTH_TEST);
            gl::disable(gl::GL_BLEND);
            gl::use_program(self.sky_program);
            self.sky
                .set(&sun, [cam_x, cam_y, cam_z], day_progress, self.clouds);
            for (loc, rgb) in [
                (self.u_cam_fwd, fwd),
                (self.u_cam_right, right),
                (self.u_cam_up, up),
            ] {
                gl::uniform3f(loc, rgb[0], rgb[1], rgb[2]);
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

        self.phases.mark(2);
        // -- Block pass (depth test ON, draws over sky) --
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

        // Debug: print first draw call info once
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
                        let (_, terrain) = chunk.ranges.draw(&mvp, Kind::Terrain, d < 900.0);
                        let (_, water) = chunk.ranges.draw(&mvp, Kind::Water, false);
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
        gl::uniform_matrix4fv(self.u_light_mvp, false, &light_mvp);
        let rich = self.post.is_some().then(|| self.set_rich_light(&sun, [cam_x, cam_y, cam_z], now));
        let view = rich.filter(|_| self.traced.on).map(|(dir, _, light)| traced::View {
            eye: [cam_x, cam_y, cam_z],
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

        let stride = (FLOATS_PER_VERTEX * 4) as i32;

        gl::enable_vertex_attrib_array(self.a_position as u32);
        gl::enable_vertex_attrib_array(self.a_texcoord as u32);
        gl::enable_vertex_attrib_array(self.a_light as u32);
        gl::enable_vertex_attrib_array(self.a_normal as u32);
        gl::enable_vertex_attrib_array(self.a_translucency as u32);

        gl::bind_texture(self.kind_of_tiles(), self.terrain_tex);
        if self.layered {
            // Whole numbers for every scale the shader lays a material in.
            let near = [cam_x, cam_y, cam_z].map(|v| gl::floor(v * 0.01) * 100.0);
            gl::uniform3f(self.u_near, near[0], near[1], near[2]);
        }
        gl::uniform1f(gl::get_uniform_location(self.block_program, "uStill"), 1.0);
        let morph = gl::get_uniform_location(self.block_program, "uMorph");
        let near = far::morph(self.fog_distance);
        gl::uniform4f(morph, near[0], near[1], near[2], near[3]);
        self.phases.mark(3);
        self.draw_chunk_group(cam_x, cam_z, stride, &mvp, Kind::Terrain);
        self.foliage.draw(&mvp, [cam_x, cam_y, cam_z], |vbo, count| self.draw_triangles(vbo, 0, count, stride));
        self.phases.mark(11);
        // The CPU rasterizer batches triangles across multiple workers.
        // Complete the terrain pass before reading the lake bed underneath.
        if traced.is_some() {
            // Rays only know the exact blocks.
            gl::uniform3f(gl::get_uniform_location(self.block_program, "uTracing"), 0.0, 0.0, 0.0);
        }
        self.look_beyond([cam_x, cam_y, cam_z], &mvp);
        self.draw_distant(stride, Kind::Terrain);
        self.phases.mark(12);
        gl::flush();
        self.phases.mark(3);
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
            .set(&sun, [cam_x, cam_y, cam_z], day_progress, self.clouds);
        if let Some(((mirror, water), level)) = shown {
            mirror.show(water.program, level, right);
        } else if mirrors {
            self.surface.bind(water, cam_x, cam_z, self.atlas_tex);
            gl::uniform1f(water.ray_shadows, if shadows_ready { 1.0 } else { 0.0 });
        }
        gl::uniform_matrix4fv(water.mvp, false, &mvp);
        gl::uniform1f(water.rise, self.rise);
        let swell = ([self.sea.phases[0], self.sea.phases[1], self.sea.phases[2], if self.shows_waves() { self.sea.force } else { 0.0 }], self.fog_distance - 20.0);
        gl::uniform4f(gl::get_uniform_location(water.program, "uSwell"), swell.0[0], swell.0[1], swell.0[2], swell.0[3]);
        gl::uniform1f(gl::get_uniform_location(water.program, "uSwellEnd"), swell.1);
        // As thick as the air over land at the height of the water.
        let air = rich.map_or([fog_start, fog_end], |(_, [thick, reach], _)| [thick * 0.52, reach]);
        gl::uniform2f(water.fog, air[0], air[1]);
        gl::uniform1f(water.brightness, sun.brightness * (0.5 + 0.5 * sun.direct));
        if self.traced.ready {
            self.traced.wet(water.program, view.as_ref(), width, height);
        }
        gl::blend_func_separate(
            gl::GL_SRC_ALPHA,
            gl::GL_ONE_MINUS_SRC_ALPHA,
            gl::GL_ONE,
            gl::GL_ONE_MINUS_SRC_ALPHA,
        );
        gl::enable(gl::GL_BLEND);
        self.draw_chunk_group(cam_x, cam_z, stride, &mvp, Kind::Water);
        self.draw_distant(stride, Kind::Water);
        if let (Some(shore), Some((_, fog, light))) = (&self.shore, rich) {
            let light = [0, 1, 2].map(|k| light[0][k] * 0.5 + light[1][k]);
            shore.begin(&shore::Scene { mvp: &mvp, eye: [cam_x, cam_y, cam_z], light, fog, now, clouds: self.clouds, rise: self.rise, swell }, &self.lamps);
            gl::depth_func(gl::GL_LEQUAL);
            self.draw_chunk_group(cam_x, cam_z, stride, &mvp, Kind::Water);
            gl::depth_func(gl::GL_LESS);
        }
        if let Some(sheet) = self.ice.as_ref().filter(|_| self.frost > 0.0) {
            let (light, sky, fog) = match &rich {
                Some((_, fog, light)) => ([0, 1, 2].map(|k| (light[0][k] * 0.5 + light[1][k]) * self.bright), sun.sky_horizon.map(|c| c * c * self.bright), *fog),
                None => ([sun.brightness * (0.5 + 0.5 * sun.direct); 3], sun.sky_horizon.map(|c| c * c), [1.0 / (fog_end * fog_end * 0.4), fog_end]),
            };
            sheet.begin(&ice::Scene {
                mvp: &mvp,
                eye: [cam_x, cam_y, cam_z],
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
            self.draw_chunk_group(cam_x, cam_z, stride, &mvp, Kind::Water);
            self.draw_distant(stride, Kind::Water);
            gl::depth_func(gl::GL_LESS);
        }
        gl::disable(gl::GL_BLEND);
        self.phases.mark(4);
        if self.glass_in_view([cam_x, cam_y, cam_z], &mvp) {
            gl::flush();
            let behind = self.post.as_ref().map(|post| post.behind(self.sky_vbo));
            // The copy pass uses attributes of its own.
            for at in [self.a_position, self.a_texcoord, self.a_light, self.a_normal, self.a_translucency] {
                gl::enable_vertex_attrib_array(at as u32);
            }
            let glass = &self.glass;
            gl::use_program(glass.program);
            glass.sky.set(&sun, [cam_x, cam_y, cam_z], day_progress, self.clouds);
            gl::uniform_matrix4fv(glass.mvp, false, &mvp);
            gl::uniform2f(glass.fog, fog_start, fog_end);
            gl::uniform1f(glass.brightness, sun.brightness);
            if let Some(behind) = behind {
                let at = |name| gl::get_uniform_location(glass.program, name);
                gl::uniform3f(at("uCamRight"), right[0], right[1], right[2]);
                gl::uniform3f(at("uCamUp"), up[0], up[1], up[2]);
                gl::active_texture(gl::GL_TEXTURE0 + 1);
                gl::bind_texture(gl::GL_TEXTURE_2D, behind);
                gl::uniform1i(at("uBehind"), 1);
                gl::active_texture(gl::GL_TEXTURE0);
            } else {
                gl::enable(gl::GL_BLEND);
            }
            self.draw_chunk_group(cam_x, cam_z, stride, &mvp, Kind::Glass);
            self.draw_distant(stride, Kind::Glass);
            gl::disable(gl::GL_BLEND);
        }
        gl::disable_vertex_attrib_array(self.a_position as u32);
        gl::disable_vertex_attrib_array(self.a_texcoord as u32);
        gl::disable_vertex_attrib_array(self.a_light as u32);
        gl::disable_vertex_attrib_array(self.a_normal as u32);
        gl::disable_vertex_attrib_array(self.a_translucency as u32);
        self.phases.mark(5);
        let air = if self.post.is_some() { sun.sky_horizon.map(|c| c * c * 1.25 + 0.012) } else { sun.sky_horizon.map(|c| c * 0.95) };
        // Clouds of smoke keep some grey in a red evening.
        let grey = (air[0] + air[1] + air[2]) / 3.0;
        let air = air.map(|c| c * 0.4 + grey * 0.6);
        self.smoke.draw(&mvp, [cam_x, cam_y, cam_z], right, up, air);
        let rockets = self.fireworks.sparks.iter().map(|s| smoke::Disc { pos: s.pos, wide: s.size, high: s.size, light: s.color, dense: s.glow() });
        self.smoke.also(rockets.collect(), &mvp, [cam_x, cam_y, cam_z], right, up, air);
        self.smoke.also(self.spray.discs(), &mvp, [cam_x, cam_y, cam_z], right, up, air);
        self.bubbles.draw(&mvp, [cam_x, cam_y, cam_z], right, up, if self.under { [0.42, 0.78, 0.82].map(|c| c * (0.15 + sun.brightness * 0.85)) } else { air });
        if self.weather.fall > 0.01 {
            // Drops take the light of the air around them.
            let color = if self.post.is_some() { sun.sky_horizon.map(|c| c * c * 1.2 + 0.012) } else { sun.sky_horizon };
            let eye = [cam_x, cam_y, cam_z];
            self.fall.draw(&self.weather, &fall::Scene { mvp: &mvp, eye, right, color, now });
        }
        self.phases.mark(6);
        if let Some(post) = &self.post {
            let lens = post::Lens { tan: tan_half_fov, aspect, right, up, forward: fwd };
            let eye = [cam_x, cam_y, cam_z];
            let mist = air::mist(day_progress, &self.weather);
            let (dir, _, light) = rich.unwrap_or(([0.0, 1.0, 0.0], [0.0; 2], [[0.0; 3]; 5]));
            let haze = post::Haze {
                place: eye,
                eye: air::near_origin(eye),
                dir,
                color: light[3].map(|c| c * 0.95 + 0.004),
                glow: if self.under { air::square(sun.color, 2.4 * sun.direct * sun.brightness) } else { light[0].map(|c| c * 0.55) },
                mist: if self.under { [0.11, crate::world::SEA_LEVEL as f32 + 1.0, 22.0] } else { [mist * 0.05 * self.bright, self.air.low() + 2.0, 110.0] },
                under: self.under,
                mask: self.mask,
                faint: self.faint,
                heats: air::heats(&self.fires, eye, &lens),
                pattern: self.clouds,
                now,
            };
            // Traced light knows its corners, and how dark it is.
            let depths = post::Depths { ramps: self.focus.ramps(), blur: self.blur };
            post.end(&lens, &sun, &haze, &depths, traced.map(|eyes| (self.white, eyes)), window, self.sky_vbo);
        }
    }

    /// Sun or moon, sky and haze in linear light.
    /// Returns what the distant land needs of it: direction, haze and light.
    pub(super) fn set_rich_light(&self, sun: &SunState, eye: [f32; 3], now: u32) -> ([f32; 3], [f32; 2], [[f32; 3]; 5]) {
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
        let w = &self.weather;
        let (reach, thick) = if self.wide { (self.horizon, 1.5 + 26.0 * w.fall + 3.0 * w.cloud) } else { (self.fog_distance.max(16.0), 1.1 + 4.5 * w.fall + 0.8 * w.cloud) };
        let (reach, thick) = (self.hidden(reach, MIST[1]), self.hidden(thick, 8.0));
        let (reach, thick) = if self.under { (DIM, 3.0) } else { (reach, thick) };
        let air = [thick * self.bright / (reach * reach), reach];
        gl::uniform2f(self.u_rich[5], air[0], air[1]);
        for (at, t) in self.u_rich[7..].iter().zip(w.tones()) {
            gl::uniform4f(*at, t[0], t[1], t[2], t[3]);
        }
        gl::uniform2f(self.u_rich[9], w.snow, w.wet);
        // Whole numbers of waves per minute, so nothing jumps when it wraps.
        let turn = (now % 62832) as f32 * (2.0 * gl::PI / 62832.0);
        let gust = 0.75 + 0.45 * gl::sin(turn * 3.0) * gl::sin(turn * 7.0);
        gl::uniform3f(self.u_rich[6], turn * 14.0, turn * 31.0, gust * (1.0 + 0.9 * w.fall));
        self.lamps.set(self.chunk_vbos.values().flat_map(|c| &c.torches).chain(&self.fires), eye, turn);
        (dir, air, [light, sky, bounce, fog, glow])
    }

    /// A value of clear air on its way to that of thick fog.
    pub(super) fn hidden(&self, clear: f32, thick: f32) -> f32 {
        clear + (thick - clear) * smoothstep(0.0, 0.5, self.mist)
    }

    pub(super) fn visible_chunk_delta(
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

    pub(super) fn render_shadow_chunks(&self, light_mvp: &Mat4) {
        gl::use_program(self.shadow_program);
        gl::uniform_matrix4fv(self.u_shadow_pass_light_mvp, false, light_mvp);
        gl::enable(gl::GL_DEPTH_TEST);
        gl::depth_func(gl::GL_LESS);
        gl::disable(gl::GL_BLEND);

        gl::enable_vertex_attrib_array(self.a_shadow_position as u32);
        let stride = (FLOATS_PER_VERTEX * 4) as i32;
        for chunk in self.chunk_vbos.values() {
            let (first, solid_count) = chunk.ranges.draw(light_mvp, Kind::Terrain, false);
            if solid_count == 0 {
                continue;
            }
            gl::bind_buffer(gl::GL_ARRAY_BUFFER, chunk.vbo);
            gl::vertex_attrib_pointer(
                self.a_shadow_position as u32,
                3,
                gl::GL_FLOAT,
                false,
                stride,
                0,
            );
            gl::draw_arrays(gl::GL_TRIANGLES, first as i32, solid_count as i32);
        }
        if !self.movers.vertices.is_empty() {
            gl::bind_buffer(gl::GL_ARRAY_BUFFER, self.movers_vbo);
            gl::vertex_attrib_pointer(self.a_shadow_position as u32, 3, gl::GL_FLOAT, false, stride, 0);
            gl::draw_arrays(gl::GL_TRIANGLES, 0, (self.movers.vertices.len() / FLOATS_PER_VERTEX) as i32);
        }
        gl::disable_vertex_attrib_array(self.a_shadow_position as u32);
    }

    /// Draw the land upside down for the nearest water in view and tell how
    /// high that stands. Water at another height mirrors only the sky.
    pub(super) fn mirror_land(&mut self, sun: &SunState, eye: [f32; 3], size: [u32; 2], light_mvp: &Mat4, shadows: bool) -> Option<f32> {
        if !self.raytrace_enabled || self.post.is_none() || self.under || self.traced.on {
            return None;
        }
        // Not at the start: small devices never need it. Not when water comes
        // into view either, that would halt the game.
        self.mirror.get_or_insert_with(mirror::with_water);
        let mvp = mat4_mul(&perspective(self.fov, size[0] as f32 / size[1] as f32, post::NEAR, post::FAR), &look_matrix(eye[0], eye[1], eye[2], self.yaw, self.pitch));
        let level = self.rise + self.chunk_vbos.iter()
            .filter_map(|(key, c)| Some((self.visible_chunk_delta(key.0, key.1, eye[0], eye[2])?.2, c.ranges.water_level(&mvp)?)))
            .min_by(|a, b| a.0.total_cmp(&b.0))?.1;
        let steep = gl::sin(self.pitch) + gl::cos(self.pitch) * gl::tan(self.fov * gl::PI / 360.0);
        let below = mirror::below(&mvp, level, steep).filter(|_| eye[1] > level + 0.1)?;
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
        let stride = (FLOATS_PER_VERTEX * 4) as i32;
        for (key, chunk) in &self.chunk_vbos {
            if self.visible_chunk_delta(key.0, key.1, eye[0], eye[2]).is_some_and(|d| d.2 < mirror::REACH * mirror::REACH) {
                let (first, count) = chunk.ranges.draw(&below, Kind::Terrain, false);
                if count > 0 {
                    mirror.draw(chunk.vbo, first as i32, count as i32, stride);
                }
            }
        }
        if !self.movers.vertices.is_empty() {
            mirror.draw(self.movers_vbo, 0, (self.movers.vertices.len() / FLOATS_PER_VERTEX) as i32, stride);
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
            self.visible_chunk_delta(cx, cz, eye[0], eye[2]).is_some() && chunk.ranges.draw(mvp, Kind::Glass, false).1 > 0
        })
    }

    pub(super) fn draw_chunk_group(&mut self, cam_x: f32, cam_z: f32, stride: i32, mvp: &Mat4, pass: Kind) {
        for (&(cx, cz), chunk) in &self.chunk_vbos {
            let Some((_, _, dist_sq)) = self.visible_chunk_delta(cx, cz, cam_x, cam_z) else {
                continue;
            };
            let (first, vert_count) = chunk.ranges.draw(mvp, pass, dist_sq < 900.0);
            if vert_count == 0 {
                continue;
            }

            self.draw_triangles(chunk.vbo, first as i32, vert_count as i32, stride);
        }
        if pass == Kind::Terrain && !self.movers.vertices.is_empty() {
            self.phases.mark(11);
            let count = self.movers.vertices.len() / FLOATS_PER_VERTEX;
            // Unknown to the shader of the lower quality, which ignores it.
            let still = gl::get_uniform_location(self.block_program, "uStill");
            gl::uniform1f(still, 0.0);
            self.draw_triangles(self.movers_vbo, 0, count as i32, stride);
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

    pub(super) fn draw_distant(&self, stride: i32, kind: Kind) {
        let Some(far) = self.far.as_ref().filter(|_| self.wide) else { return };
        let morph = gl::get_uniform_location(self.block_program, "uMorph");
        let level = |m: far::Morph| gl::uniform4f(morph, m[0], m[1], m[2], m[3]);
        far.draw(kind, level, |vbo, first, count| self.draw_triangles(vbo, first as i32, count as i32, stride));
    }

    pub(super) fn draw_triangles(&self, vbo: u32, first: i32, count: i32, stride: i32) {
        gl::bind_buffer(gl::GL_ARRAY_BUFFER, vbo);
        gl::vertex_attrib_pointer(self.a_position as u32, 3, gl::GL_FLOAT, false, stride, 0);
        gl::vertex_attrib_pointer(self.a_texcoord as u32, 2, gl::GL_FLOAT, false, stride, 12);
        gl::vertex_attrib_pointer(self.a_light as u32, 1, gl::GL_FLOAT, false, stride, 20);
        gl::vertex_attrib_pointer(self.a_normal as u32, 3, gl::GL_FLOAT, false, stride, 24);
        gl::vertex_attrib_pointer(self.a_translucency as u32, 1, gl::GL_FLOAT, false, stride, 36);
        gl::draw_arrays(gl::GL_TRIANGLES, first, count);
    }
}
