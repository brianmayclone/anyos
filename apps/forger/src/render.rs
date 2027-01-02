//! The picture: chunks, water, sky, shadows and everything that moves, through
//! OpenGL ES 2.0 with a graphics card or the processor. Reads the world and never
//! changes it. The time of day comes from `clock`.

extern crate alloc;

use alloc::collections::BTreeMap;
use libgl_client as gl;

use crate::settings::Smoothing;
use crate::materials::Reader;
use crate::weather::Weather;
use crate::world::World;
use crate::mesh::ChunkMesh;

#[path = "render/frame.rs"]
mod frame;
#[path = "render/chunks.rs"]
mod chunks;
#[path = "render/matrix.rs"]
mod matrix;
#[path = "render/program.rs"]
mod program;
#[path = "render/start.rs"]
mod start;
#[path = "render/sun.rs"]
mod sun;
#[path = "render/material.rs"]
mod material;
#[path = "render/waves.rs"]
pub mod waves;
#[path = "render/tread.rs"]
pub mod tread;
#[path = "render/veil.rs"]
pub mod veil;
#[path = "render/sheet.rs"]
mod sheet;
#[path = "render/tiles.rs"]
mod tiles;
#[path = "render/water.rs"]
mod water;
#[path = "render/fall.rs"]
mod fall;
#[path = "render/far.rs"]
mod far;
#[path = "render/phases.rs"]
mod phases;
#[path = "render/skies.rs"]
mod skies;
#[path = "render/shade.rs"]
mod shade;
#[path = "render/close_shadow.rs"]
mod close_shadow;
#[path = "render/layers.rs"]
mod layers;
pub use layers::work as takes_layers;
#[path = "render/shaders.rs"]
mod shaders;
#[path = "render/tint.rs"]
mod tint;
#[path = "render/gpu_shaders.rs"]
mod gpu_shaders;
#[path = "render/blown.rs"]
pub mod blown;
#[path = "render/natural.rs"]
pub mod natural;
#[path = "render/splendour.rs"]
pub mod splendour;
#[path = "render/basin.rs"]
mod basin;
#[path = "render/living_shader.rs"]
mod living_shader;
#[path = "render/living.rs"]
pub mod living;
#[path = "render/smoke.rs"]
pub mod smoke;
#[path = "render/lighthouse.rs"]
pub mod lighthouse;
#[path = "render/trains.rs"]
mod trains;
#[path = "render/overall.rs"]
mod overall;
#[path = "render/fsr.rs"]
mod fsr;
#[path = "render/strain.rs"]
pub mod strain;
pub mod size;
#[path = "render/edges.rs"]
mod edges;
#[path = "render/past.rs"]
mod past;
#[path = "render/motion.rs"]
pub mod motion;
#[path = "render/movers.rs"]
pub mod movers;
#[path = "render/insects.rs"]
pub mod insects;
#[path = "render/faces.rs"]
mod faces;
#[path = "render/sleepers.rs"]
pub mod sleepers;
#[path = "render/damp.rs"]
pub mod damp;
#[path = "render/footing.rs"]
pub mod footing;
#[path = "render/figures.rs"]
pub mod figures;
#[path = "render/swing.rs"]
mod swing;
#[path = "render/grasp.rs"]
pub mod grasp;
mod limb;
#[path = "render/detail.rs"]
pub mod detail;
#[path = "render/skin.rs"]
mod skin;
#[path = "render/flesh.rs"]
mod flesh;
#[path = "render/beasts.rs"]
mod beasts;
#[path = "render/cracks.rs"]
mod cracks;
#[path = "render/debris.rs"]
pub mod debris;
#[path = "render/dents.rs"]
mod dents;
#[path = "render/beckon.rs"]
mod beckon;
#[path = "render/field.rs"]
mod field;
#[path = "render/foliage.rs"]
mod foliage;
#[path = "render/mirror.rs"]
mod mirror;
#[path = "render/plane.rs"]
mod plane;
#[path = "render/froth.rs"]
mod froth;
#[path = "render/wildlife.rs"]
mod wildlife;
#[path = "render/spider.rs"]
mod spider;
#[path = "render/dwellers.rs"]
mod dwellers;
#[path = "render/spray.rs"]
pub mod spray;
#[path = "render/fireworks.rs"]
pub mod fireworks;
#[path = "render/bubbles.rs"]
pub mod bubbles;
#[path = "render/diver.rs"]
mod diver;
#[path = "render/glassware.rs"]
pub mod glassware;
#[path = "render/automaton.rs"]
mod automaton;
#[path = "render/machines.rs"]
mod machines;
#[path = "render/bowmen.rs"]
mod bowmen;
#[path = "render/tackle.rs"]
mod tackle;
#[path = "render/cove.rs"]
pub mod cove;
#[path = "render/glow.rs"]
mod glow;
#[path = "render/ice.rs"]
mod ice;
#[path = "render/shore.rs"]
mod shore;
#[path = "render/lamps.rs"]
mod lamps;
#[path = "render/air.rs"]
mod air;
#[path = "render/traced.rs"]
pub mod traced;
#[path = "render/focus.rs"]
pub mod focus;
#[path = "render/enlarge.rs"]
pub mod enlarge;
#[path = "render/post.rs"]
mod post;
mod pour;
use alloc::vec::Vec;
use program::{blend_moving, compile_program, texture};
use sun::{SunState, smoothstep};
use water::{Atmosphere, SurfaceMap, Water};

struct ChunkBuffer {
    vbo: u32,
    ranges: crate::mesh::Ranges,
    torches: Vec<[f32; 3]>,
    /// The surface of its water, which waves cut into small pieces.
    water: Vec<f32>,
    bytes: usize,
}

/// Field of view of somebody who walks.
pub const FOV: f32 = 70.0;

pub struct Renderer {
    raytrace_enabled: bool,
    pub traced: traced::Traced,
    pub smoothing: Smoothing,
    /// The game chooses it, by how well the card keeps up.
    strain: Option<strain::Strain>,
    /// What the player chose, and the part of the window that is drawn now.
    wish: Smoothing,
    detail: size::Detail,
    /// The size that menus are laid out for.
    pub canvas: [u32; 2],
    part: size::Part,
    /// What only a strong card shows, `None` elsewhere.
    close_shadow: Option<close_shadow::Pass>,
    pub splendour: Option<splendour::Splendour>,
    pub blown: Option<blown::Blown>,
    /// See `uDrift` in `splendour.rs`.
    drifting: [f32; 3],
    pub focus: focus::Focus,
    /// How blurred things out of focus are, in parts of the height.
    pub blur: f32,
    /// Present while a graphics card draws the high quality picture.
    post: Option<post::Post>,
    /// Whether the programs below were built for a graphics driver.
    for_driver: bool,
    u_rich: [i32; 11],
    pub weather: Weather,
    fall: fall::Fall,
    pub smoke: smoke::Smoke,
    /// Fires that light the land besides the torches.
    pub fires: Vec<[f32; 3]>,
    /// Only with the high quality picture.
    far: Option<far::Far>,
    shore: Option<shore::Shore>,
    /// Made in the first winter somebody sees.
    ice: Option<ice::Sheet>,
    /// Centimetres of ice in the shallows.
    frost: f32,
    /// The land is visible up to the horizon, not only the chunks.
    wide: bool,
    /// How far there is land around the camera.
    horizon: f32,
    pub phases: phases::Phases,
    lamps: lamps::Lamps,
    foliage: foliage::Foliage,
    turf: foliage::Foliage,
    field: field::Field,
    /// Draws what water mirrors, and the water that shows it. Made for the
    /// first picture that needs it.
    mirror: Option<(mirror::Mirror, Water)>,
    /// Whether crowns have single leaves.
    pub leaves: bool,
    /// None whatever is set, to measure what they cost.
    pub bare: bool,
    pub block_program: u32,
    pub sky_program: u32,
    pub shadow_program: u32,
    pub atlas_tex: u32,
    /// Colours of the atlas as painted and the season it shows now.
    painted: Vec<u8>,
    dyed: (i32, i32),
    /// With borders on graphics cards, else the same as `atlas_tex`.
    /// Brings the large pictures while the coarse ones are in use.
    reader: Option<Reader>,
    /// The materials are layers, not tiles of one picture.
    layered: bool,
    upload: Option<layers::Upload>,
    u_near: i32,
    terrain_tex: u32,
    branches: Option<foliage::Branches>,
    /// Where puddles stand, for programs that show them.
    basin: Option<basin::Basin>,
    living: Option<living::Living>,
    normal_tex: u32,
    /// What the materials are like, zero where nobody asks.
    stuff_tex: u32,
    pub sky_vbo: u32,
    // Block shader uniform/attrib locations
    pub u_mvp: i32,
    pub u_fog_color: i32,
    pub u_fog_start: i32,
    pub u_fog_end: i32,
    pub u_texture: i32,
    u_normal_map: i32,
    u_variation: i32,
    pub u_sun_brightness: i32,
    pub u_block_sun_dir: i32,
    pub u_light_mvp: i32,
    pub u_shadow_map: i32,
    u_tint: i32,
    pub u_shadow_texel_size: i32,
    pub u_shadow_strength: i32,
    pub a_position: i32,
    pub a_texcoord: i32,
    pub a_light: i32,
    pub a_normal: i32,
    pub a_translucency: i32,
    pub u_shadow_pass_light_mvp: i32,
    pub a_shadow_position: i32,
    /// Only the shadows of a graphics card move with the wind.
    shadow_boughs: Option<chunks::Boughs>,
    // Sky shader locations
    sky: Atmosphere,
    water: [Water; 2],
    pools: water::Pools,
    glass: Water,
    clouds: u32,
    surface: SurfaceMap,
    white: u32,
    pub u_cam_fwd: i32,
    pub u_cam_right: i32,
    pub u_cam_up: i32,
    pub u_tan_half_fov: i32,
    pub u_aspect: i32,
    pub a_sky_pos: i32,
    // Only chunks with both a facade and a detailed interior.
    rooms: BTreeMap<(i32, i32), bool>,
    chunk_vbos: BTreeMap<(i32, i32), ChunkBuffer>,
    /// Everything that moves, filled before each picture.
    pub movers: movers::Movers,
    movers_vbo: u32,
    /// Where it all was, and that for the graphics card.
    past: motion::Past,
    past_vbo: u32,
    // Camera
    /// Upright field of view in degrees.
    pub fov: f32,
    pub yaw: f32,
    pub pitch: f32,
    // Fog
    pub fog_distance: f32,
    /// The eye is below the surface of water.
    pub under: bool,
    /// Height of that surface, and the part of the sky that shines in.
    above: [f32; 2],
    /// The water around the eye gives way.
    pub waves: waves::Waves,
    waves_changed: bool,
    /// Where grass lies down.
    pub treads: tread::Treads,
    pub trodden: [[f32; 4]; tread::COUNT],
    sheet: sheet::Sheet,
    sheet_vbo: u32,
    /// Draws no colour, made when there are waves for the first time.
    cover: Option<u32>,
    dived: u32,
    /// The eye is in lava.
    pub molten: bool,
    /// Shooting stars cross the night.
    pub falls: bool,
    /// How much of the light of `veil.rs` is seen.
    pub veil: f32,
    /// Blocks the rivers stand above their usual level.
    rise: f32,
    sea: crate::world::sea::Sea,
    /// Behind a mask, and how far the senses fade.
    pub mask: bool,
    /// Fog that lies over a place, 0 to 1.
    mist: f32,
    pub faint: f32,
    pub bubbles: bubbles::Bubbles,
    pub fireworks: fireworks::Fireworks,
    pub spray: spray::Spray,
    pub air: air::Air,
    pub target_fog_distance: f32,
    /// Chosen by the player.
    sight: Option<f32>,
    pub shadow_strength: f32,
    pub shadow_softness_scale: f32,
    /// Size of the shadow map to ask for.
    pub shadow_map: u32,
    shade: shade::Shade,
    skies: skies::Skies,
    /// Share of the light of the sky around the eye.
    bright: f32,
    /// Colours that glass gives the sunlight.
    tint: Option<tint::Tint>,
}

impl Renderer {
    pub fn reflections_available(&self) -> bool {
        self.surface.texture != 0 && gl::get_program_link_status(self.water[1].program)
    }

    pub fn set_reflections(&mut self, enabled: bool) -> bool {
        self.raytrace_enabled = enabled && self.reflections_available();
        if enabled {
            let path = if !self.raytrace_enabled {
                "unavailable, using plain water"
            } else if gl::get_hw_backend() {
                "driver fragment shader"
            } else {
                "CPU fragment shader"
            };
            anyos_std::println!("forger: water reflections via {}", path);
        }
        self.raytrace_enabled
    }

    /// Whether there is a pass that smooths edges.
    pub fn smooths(&self) -> bool {
        self.post.is_some()
    }

    /// Whether this card can follow rays of light.
    pub fn rays_available(&self) -> bool {
        self.traced.ready && traced::available()
    }

    /// Whether this card makes large pictures out of small ones.
    pub fn enlarges(&self) -> bool {
        self.post.is_some() && enlarge::size([1920, 1080], 1).is_some()
    }

    /// Whether a way to smooth edges works on this card.
    pub fn can(&self, way: Smoothing) -> bool {
        match way {
            _ if way.quality().is_some() => self.enlarges(),
            Smoothing::Shapes => edges::smaa_ready(),
            _ => way.samples() == 1 || way.samples() <= edges::most(),
        }
    }

    /// The way that is used: the one for this card, or the next best if it
    /// does not have the wished one.
    pub fn suits(&self, wish: Smoothing) -> Smoothing {
        match wish {
            Smoothing::Auto if self.post.is_none() => Smoothing::Fast,
            Smoothing::Auto if self.enlarges() => Smoothing::CardFine,
            Smoothing::Auto => Smoothing::Pictures,
            _ if self.can(wish) => wish,
            _ if wish.quality().is_some() => Smoothing::Pictures,
            _ => Smoothing::Fast,
        }
    }

    pub fn set_rays(&mut self, enabled: bool) {
        let on = enabled && self.rays_available();
        if on == self.traced.on {
            return;
        }
        self.traced.on = on;
        anyos_std::println!("forger: ray tracing {}", if on { "on" } else { "off" });
        self.traced.colours(&self.painted);
        for chunk in self.chunk_vbos.values().chain(self.field.buffers.values()) {
            if on {
                self.traced.chunk_from_buffer(chunk.vbo, &chunk.ranges);
            } else {
                self.traced.gone(chunk.vbo);
            }
        }
    }

    /// Farthest ring of chunks worth loading.
    /// Chunks on the graphics card, their size in megabytes, and how far the
    /// exact view goes at the moment.
    pub fn stock(&self) -> (usize, usize, i32) {
        let bytes: usize = self.chunk_vbos.values().map(|c| c.bytes).sum();
        (self.chunk_vbos.len(), bytes >> 20, self.fog_distance as i32)
    }

    pub fn max_chunk_radius(&self) -> i32 {
        if self.post.is_some() { (self.target_fog_distance.max(self.fog_distance) / 16.0) as i32 + 2 } else { 4 }
    }

    pub fn clear_chunks(&mut self) {
        let mut ids = alloc::vec::Vec::new();
        for chunk in self.chunk_vbos.values() {
            self.traced.gone(chunk.vbo);
            ids.push(chunk.vbo);
        }
        if !ids.is_empty() {
            gl::delete_buffers(&ids);
        }
        self.chunk_vbos.clear();
        self.rooms.clear();
        self.pools.clear();
        self.foliage.clear();
        self.turf.clear();
        self.field.clear(&self.traced);
        self.surface.chunks.clear();
        self.shade.forget();
        self.surface.origin = None;
    }

    pub fn remove_chunk(&mut self, cx: i32, cz: i32) {
        self.shade.changed(cx, cz);
        self.skies.take((cx, cz), None);
        if self.surface.chunks.remove(&(cx, cz)).is_some() {
            self.surface.invalidate_chunk(cx, cz);
        }
        self.lamps.changed(cx, cz);
        self.rooms.remove(&(cx, cz));
        if let Some(chunk) = self.chunk_vbos.remove(&(cx, cz)) {
            self.traced.gone(chunk.vbo);
            gl::delete_buffers(&[chunk.vbo]);
        }
    }

    pub fn rooms_changed(&self, center: (i32, i32)) -> impl Iterator<Item = (i32, i32)> + '_ {
        self.rooms.iter().filter_map(move |(&key, &was)| (was != crate::mesh::within_reach(center, key)).then_some(key))
    }

    pub fn upload_chunk(&mut self, cx: i32, cz: i32, mesh: ChunkMesh) {
        if mesh.vertices.is_empty() {
            self.remove_chunk(cx, cz);
            return;
        }
        let key = (cx, cz);
        if let Some(rooms) = mesh.rooms {
            self.rooms.insert(key, rooms);
        } else {
            self.rooms.remove(&key);
        }
        self.foliage.changed(key);
        self.turf.changed(key);
        self.field.changed(key);
        self.skies.take(key, mesh.sky);
        self.lamps.changed(cx, cz);
        self.shade.changed(cx, cz);
        if self.surface.chunks.get(&key) != mesh.surface.as_ref() {
            self.surface.invalidate_chunk(cx, cz);
            if let Some(tile) = mesh.surface {
                self.surface.chunks.insert(key, tile);
            } else {
                self.surface.chunks.remove(&key);
            }
        }

        let vbo = if let Some(existing) = self.chunk_vbos.get(&key) {
            existing.vbo
        } else {
            let mut ids = [0u32; 1];
            gl::gen_buffers(1, &mut ids);
            ids[0]
        };

        gl::bind_buffer(gl::GL_ARRAY_BUFFER, vbo);
        gl::buffer_data_f32(gl::GL_ARRAY_BUFFER, &mesh.vertices, gl::GL_STATIC_DRAW);
        self.traced.chunk(vbo, &mesh.vertices, &mesh.ranges);

        let (first, count) = mesh.ranges.all(crate::mesh::Kind::Water);
        let water = mesh.vertices[first as usize * crate::mesh::FLOATS_PER_VERTEX..(first + count) as usize * crate::mesh::FLOATS_PER_VERTEX].to_vec();
        self.waves_changed = true;
        self.chunk_vbos.insert(
            key,
            ChunkBuffer {
                water,
                vbo,
                ranges: mesh.ranges,
                torches: mesh.torches,
                bytes: mesh.vertices.len() * 4,
            },
        );
    }

    /// Prepare the distant land around the camera.
    pub fn look_far(&mut self, world: &World, x: f32, z: f32) {
        self.air.feel(world, x, z);
        if let Some(far) = &mut self.far {
            far.follow(world, x, z, self.fog_distance);
        }
    }

    /// Let the light of the torches spread around the camera.
    pub fn spread_light(&mut self, world: &World, eye: [f32; 3], feet: [f32; 3], now: u32) {
        self.field.turn(world, &self.chunk_vbos, &self.traced, [eye, feet], crate::clock::hour(now), now);
        if self.post.is_some() && self.leaves && !self.bare {
            let wide = self.fog_distance >= 190.0;
            self.foliage.grow(world, eye, wide);
            self.turf.grow(world, eye, wide);
        } else {
            self.foliage.clear();
            self.turf.clear();
        }
        self.lamps.spread(world, self.chunk_vbos.values().flat_map(|c| &c.torches).chain(&self.fires), eye, now);
    }

    /// Flames of the torches next to the eye, which are seen to move.
    pub fn torches(&self, world: &World, eye: [f32; 3]) -> Vec<[f32; 3]> {
        let far = |p: &[f32; 3]| crate::math::length(crate::math::sub(*p, eye));
        let all = self.chunk_vbos.values().flat_map(|c| &c.torches).copied().filter(|p| far(p) < 22.0);
        let mut near: Vec<_> = all.map(|p| (p, crate::math::cell(p))).filter(|(_, [x, y, z])| world.get_block(*x, *y, *z) == crate::block::TORCH).collect();
        near.sort_by(|a, b| far(&a.0).total_cmp(&far(&b.0)));
        near.truncate(8);
        near.into_iter().map(|(_, [x, y, z])| [x as f32 + 0.5, y as f32 + crate::mesh::torch::WICK, z as f32 + 0.5]).collect()
    }

    /// Whether waves lift the water. Without a graphics card it stays level.
    pub fn shows_waves(&self) -> bool {
        self.post.is_some()
    }

    /// Let the field of waves follow the eye. False where no water is near.
    pub fn stir(&mut self, world: &World, eye: [f32; 3]) -> bool {
        // The nearest surface below the eye, or the one it has just left.
        let [x, y, z] = crate::math::cell(eye);
        let top = |x: i32, z: i32| (y - 5..=y + 1).rev().find_map(|y| world.water_top(x, y, z));
        let near = (0..25).map(|i| [(i % 5 - 2) * 2, (i / 5 - 2) * 2]).filter_map(|[a, b]| Some((a * a + b * b, top(x + a, z + b)?)));
        let Some((_, level)) = near.min_by_key(|n| n.0) else { return false };
        // The swell of the sea and high water move it a little all the time.
        let level = if (level - self.waves.level).abs() < 0.45 { self.waves.level } else { crate::math::floor(level + 0.5) as f32 };
        let changed = core::mem::take(&mut self.waves_changed);
        let below = crate::math::floor(level - 0.5);
        self.waves.follow(eye, level, changed, |x, z| world.get_block(x, below, z) == crate::block::WATER && world.get_block(x, below + 1, z) != crate::block::WATER);
        true
    }

    /// What is above an eye below water, see `World::daylight_below`.
    pub fn submerge(&mut self, below: Option<[f32; 2]>, now: u32) {
        let passed = now.wrapping_sub(core::mem::replace(&mut self.dived, now)).min(1000) as f32 * 0.001;
        if let Some([height, open]) = below {
            // Light comes and goes within a second at the edge of a roof.
            let most = if self.under { passed * 1.2 } else { 1.0 };
            self.above = [height, self.above[1] + (open - self.above[1]).clamp(-most, most)];
        }
        self.under = below.is_some();
    }

    /// Whether distant mountains cast shadows by the horizons in the meshes.
    /// Cards that follow rays read the meshes themselves and need them plain.
    pub fn shades_far(&self) -> bool {
        self.post.is_some() && !self.traced.ready
    }

    /// Fog around the eye. The sky disappears in it as well.
    pub fn set_mist(&mut self, mist: f32) {
        self.mist = mist;
        self.weather.cloud = self.weather.cloud.max(mist);
    }

    /// Take over the weather of the world, `None` for eternal summer.
    pub fn set_weather(&mut self, weather: Option<&Weather>, world: &World, x: f32, z: f32, now: u32) {
        self.weather = weather.cloned().unwrap_or_else(|| Weather::new(1));
        self.rise = world.rise;
        self.sea = world.sea;
        self.frost = world.ice.grown;
        if self.frost > 0.0 {
            self.ice.get_or_insert_with(ice::Sheet::new).look(&world.ice, [x, 0.0, z], now);
        }
        if self.weather.fall > 0.01 {
            self.fall.look(world, x, z, now);
        }
        if let Some(basin) = &mut self.basin {
            basin.look(world, &self.weather, x, z, now, self.splendour.is_some_and(|own| own.has(splendour::FLOOR)));
        }
        // Without a graphics card, and in reflections, the colours of the
        // season are part of the texture. It changes only now and then.
        let shown = ((self.weather.season * 32.0) as i32, (self.weather.snow * 16.0 + 0.5) as i32);
        if self.dyed != shown {
            self.dyed = shown;
            let pixels = crate::textures::seasonal(&self.painted, &self.weather.tones(), shown.1 as f32 / 16.0);
            let (w, h) = (crate::textures::ATLAS_W as i32, crate::textures::ATLAS_H as i32);
            gl::bind_texture(gl::GL_TEXTURE_2D, self.atlas_tex);
            gl::tex_image_2d(gl::GL_TEXTURE_2D, 0, gl::GL_RGBA as i32, w, h, 0, gl::GL_RGBA, gl::GL_UNSIGNED_BYTE, &pixels);
        }
    }

    /// `off` has a bit for each effect that is not wanted.
    pub fn set_splendour(&mut self, off: u32) {
        if let Some(light) = &mut self.splendour {
            light.wish(off);
            let grows = off & splendour::FLOOR == 0;
            if crate::mesh::turf::undergrowth(grows) != grows {
                self.turf.clear();
            }
        }
    }

    pub fn set_smoothing(&mut self, wish: Smoothing, detail: size::Detail) {
        // Phones draw smaller pictures already.
        let auto = detail == size::Detail::Auto && !crate::touch::on();
        self.strain = auto.then(|| self.strain.unwrap_or_default());
        gl::shadow_spare(self.strain.is_some_and(|s| s.step > 0));
        [self.wish, self.smoothing] = [wish, self.suits(wish)];
        self.detail = detail;
    }

    /// The size of the land that is chosen by itself for a window.
    pub fn drawn(&self, window: [u32; 2]) -> [u32; 2] {
        let part = size::Detail::Auto.part(window, self.canvas, self.strain.map_or(0, |s| s.step));
        size::scaled(window, self.suits(self.wish).at(part, false).1)
    }

    /// Decide for a window of this size how edges get smooth and which part of
    /// its points is drawn.
    fn fit(&mut self, window: [u32; 2]) {
        let suits = self.suits(self.wish);
        if self.post.is_none() {
            self.smoothing = suits;
            return;
        }
        let part = self.detail.part(window, self.canvas, self.strain.map_or(0, |s| s.step));
        let (way, part) = suits.at(part, self.detail != size::Detail::Auto);
        if (way, part) != (self.smoothing, self.part) {
            let [w, h] = size::scaled(window, part);
            anyos_std::println!("forger: the land is {}x{} for {}x{}, {}", w, h, window[0], window[1], way.name());
        }
        (self.smoothing, self.part) = (way, part);
    }

    pub fn adapt_view_distance(&mut self, fps: f32) {
        if let Some(light) = &mut self.splendour {
            light.second(fps);
        }
        if self.strain.as_mut().is_some_and(|s| s.second(fps)) {
            gl::shadow_spare(true);
        }
        if self.sight.is_some() {
            return;
        }
        if self.post.is_some() {
            // A graphics card has room for a wider view.
            let step = if fps < 40.0 { -8.0 } else { 4.0 };
            self.target_fog_distance = (self.target_fog_distance + step).clamp(64.0, 160.0);
        } else if fps < 33.0 {
            self.target_fog_distance = (self.target_fog_distance - 9.0).max(30.0);
        } else if fps > 42.0 {
            self.target_fog_distance = (self.target_fog_distance + 3.0).min(72.0);
        }
    }

    /// `sight` is how far the player wants to see blocks, whatever it costs.
    pub fn set_view_quality(&mut self, distance: f32, sight: Option<f32>) {
        self.sight = sight.filter(|_| self.post.is_some());
        if let Some(blocks) = self.sight {
            // What is on the picture stays, the rest comes as it gets ready.
            self.target_fog_distance = blocks;
            return;
        }
        let distance = if self.post.is_some() { distance * 2.0 } else { distance };
        self.fog_distance = distance;
        self.target_fog_distance = distance;
    }

    pub fn set_shadow_quality(&mut self, strength: f32, softness_scale: f32, map: u32) {
        self.shadow_map = map;
        self.shadow_strength = strength;
        self.shadow_softness_scale = softness_scale;
    }
}

mod finishes;
mod portrait;
mod stag;
mod tailor;
mod stance;
mod stag_live;
mod support;
