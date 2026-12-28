extern crate alloc;

use alloc::collections::BTreeMap;
use libgl_client as gl;

use crate::materials::{Pictures, Reader};
use crate::weather::Weather;
use crate::world::World;
use crate::mesh::{ChunkMesh, Kind, FLOATS_PER_VERTEX};

// ---------------------------------------------------------------------------
// Type alias
// ---------------------------------------------------------------------------
type Mat4 = [f32; 16];

fn mat4_identity() -> Mat4 {
    [
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ]
}

// ---------------------------------------------------------------------------
// Day/Night cycle constants
// ---------------------------------------------------------------------------

/// Full day cycle duration in milliseconds (10 minutes).
const DAY_CYCLE_MS: u32 = 10 * 60 * 1000;
/// Length of a day, shorter in demonstrations.
static DAY_LENGTH_MS: AtomicU32 = AtomicU32::new(DAY_CYCLE_MS);
/// Phase of the day at `uptime` zero, as a part of 65536.
static DAY_START: AtomicU32 = AtomicU32::new(65536 / 8);

/// Let a day take `seconds` and begin now, at `hour`.
pub fn set_day(seconds: u32, hour: f32) {
    let length = seconds.clamp(10, 86400) * 1000;
    DAY_LENGTH_MS.store(length, Ordering::Relaxed);
    let passed = (anyos_std::sys::uptime_ms() % length) as f32 / length as f32;
    let start = (hour / 24.0 + 1.75 - passed) * 65536.0;
    DAY_START.store(start as u32 % 65536, Ordering::Relaxed);
}
/// Change the length of a day and stay at the present hour.
pub fn set_day_length(seconds: u32) {
    if DAY_LENGTH_MS.load(Ordering::Relaxed) != seconds * 1000 {
        let now = day_phase(anyos_std::sys::uptime_ms());
        set_day(seconds, now * 24.0 + 6.0);
    }
}
/// Hour of the day in the world, 0 to 24.
pub fn hour(now_ms: u32) -> f32 {
    (day_phase(now_ms) * 24.0 + 6.0) % 24.0
}
/// Night walkers are about.
pub use crate::rest::dark;
const SUN_VISIBLE_SIZE: f32 = 0.9985;
const SUN_HIDDEN_SIZE: f32 = 2.0;

// ---------------------------------------------------------------------------
// Shaders
// ---------------------------------------------------------------------------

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
#[path = "render/layers.rs"]
mod layers;
pub use layers::work as takes_layers;
#[path = "render/shaders.rs"]
mod shaders;
#[path = "render/tint.rs"]
mod tint;
#[path = "render/gpu_shaders.rs"]
mod gpu_shaders;
#[path = "render/smoke.rs"]
pub mod smoke;
#[path = "render/trains.rs"]
mod trains;
#[path = "render/overall.rs"]
mod overall;
#[path = "render/movers.rs"]
pub mod movers;
#[path = "render/faces.rs"]
mod faces;
#[path = "render/sleepers.rs"]
pub mod sleepers;
#[path = "render/footing.rs"]
pub mod footing;
#[path = "render/figures.rs"]
pub mod figures;
#[path = "render/detail.rs"]
pub mod detail;
#[path = "render/skin.rs"]
mod skin;
#[path = "render/flesh.rs"]
mod flesh;
#[path = "render/beasts.rs"]
mod beasts;
#[path = "render/dents.rs"]
mod dents;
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
use crate::surface;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};
use shaders::*;

/// Values only the terrain shader for graphics cards has.
const RICH: [&str; 10] =
    ["uEye", "uSunLight", "uSkyLight", "uBounce", "uGlow", "uFog", "uWind", "uMeadow", "uFoliage", "uGround"];

// ---------------------------------------------------------------------------
// Renderer
// ---------------------------------------------------------------------------

struct ChunkBuffer {
    vbo: u32,
    ranges: crate::mesh::Ranges,
    torches: Vec<[f32; 3]>,
    bytes: usize,
}

/// Field of view of somebody who walks.
pub const FOV: f32 = 70.0;

pub struct Renderer {
    raytrace_enabled: bool,
    pub traced: traced::Traced,
    pub smoothing: crate::settings::Smoothing,
    pub focus: focus::Focus,
    /// How blurred things out of focus are, in parts of the height.
    pub blur: f32,
    /// Present while a graphics card draws the high quality picture.
    post: Option<post::Post>,
    /// Whether the programs below were built for a graphics driver.
    for_driver: bool,
    u_rich: [i32; 10],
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
    /// Draws what water mirrors, and the water that shows it.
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
    normal_tex: u32,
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
    // Sky shader locations
    sky: Atmosphere,
    water: [Water; 2],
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
    chunk_vbos: BTreeMap<(i32, i32), ChunkBuffer>,
    /// Everything that moves, filled before each picture.
    pub movers: movers::Movers,
    movers_vbo: u32,
    // Camera
    /// Upright field of view in degrees.
    pub fov: f32,
    pub yaw: f32,
    pub pitch: f32,
    // Fog
    pub fog_distance: f32,
    /// The eye is below the surface of water.
    pub under: bool,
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
    air: air::Air,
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

struct SunState {
    dir: [f32; 3],
    elevation: f32,
    color: [f32; 3],
    brightness: f32,
    sky_top: [f32; 3],
    sky_horizon: [f32; 3],
    sky_bottom: [f32; 3],
    visible_size: f32,
    visible_opacity: f32,
    /// Density of the sky from which on it counts as a cloud.
    veil: f32,
    /// Direct light that comes through the clouds.
    direct: f32,
    /// Where a storm front comes from, where it begins and ends.
    front: [f32; 4],
    front_color: [f32; 3],
}

struct Atmosphere {
    top: i32,
    horizon: i32,
    bottom: i32,
    dir: i32,
    color: i32,
    size: i32,
    opacity: i32,
    eye: i32,
    phase: i32,
    clouds: i32,
    veil: i32,
    front: i32,
    front_color: i32,
}

impl Atmosphere {
    fn new(program: u32) -> Self {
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

    fn set(&self, sun: &SunState, eye: [f32; 3], phase: f32, texture: u32) {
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

struct Water {
    program: u32,
    sky: Atmosphere,
    mvp: i32,
    fog: i32,
    brightness: i32,
    terrain: i32,
    blocks: i32,
    ray_shadows: i32,
    offset: i32,
    rise: i32,
}

impl Water {
    fn new(fragment: &str, linear: bool, traces: bool) -> Self {
        let linear = linear.then(|| Self::linear(fragment));
        let fragment = linear.as_deref().unwrap_or(fragment);
        if let Some(traced) = traces.then(|| traced::water(fragment)).flatten() {
            let program = compile_program(VS_WATER, &traced);
            if gl::get_program_link_status(program) {
                return Self::of(program);
            }
        }
        Self::of(compile_program(VS_WATER, fragment))
    }

    /// The shader for the linear light of the high quality picture.
    fn linear(fragment: &str) -> String {
        fragment.replace(gpu_shaders::WATER_HAZE, gpu_shaders::WATER_AIR).replace(gpu_shaders::WATER_END, gpu_shaders::WATER_LINEAR)
    }

    /// The uniforms glass and water have in common.
    fn of(program: u32) -> Self {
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
struct SurfaceMap {
    chunks: BTreeMap<(i32, i32), surface::Tile>,
    origin: Option<(i32, i32)>,
    texture: u32,
}

impl SurfaceMap {
    fn invalidate_chunk(&mut self, cx: i32, cz: i32) {
        if self
            .origin
            .is_some_and(|(x, z)| (x..x + 8).contains(&cx) && (z..z + 8).contains(&cz))
        {
            self.origin = None;
        }
    }

    fn bind(&mut self, water: &Water, x: f32, z: f32, atlas: u32) {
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

fn texture(width: u32, height: u32, pixels: &[u8], filter: u32) -> u32 {
    let mut ids = [0];
    gl::gen_textures(1, &mut ids);
    gl::bind_texture(gl::GL_TEXTURE_2D, ids[0]);
    for key in [gl::GL_TEXTURE_MIN_FILTER, gl::GL_TEXTURE_MAG_FILTER] {
        gl::tex_parameteri(gl::GL_TEXTURE_2D, key, filter as i32);
    }
    gl::tex_image_2d(
        gl::GL_TEXTURE_2D,
        0,
        gl::GL_RGBA as i32,
        width as i32,
        height as i32,
        0,
        gl::GL_RGBA,
        gl::GL_UNSIGNED_BYTE,
        pixels,
    );
    ids[0]
}

/// Materials for graphics cards. The smaller levels keep eight texels per
/// tile. Below that neighbouring materials would run together.
fn tiles(w: usize, h: usize, pixels: &[u8], levels: i32) -> u32 {
    let id = texture(w as u32, h as u32, pixels, gl::GL_LINEAR);
    gl::tex_parameteri(gl::GL_TEXTURE_2D, gl::GL_TEXTURE_MIN_FILTER, gl::GL_LINEAR_MIPMAP_LINEAR as i32);
    gl::tex_parameteri(gl::GL_TEXTURE_2D, gl::GL_TEXTURE_MAX_LEVEL, levels);
    gl::generate_mipmap(gl::GL_TEXTURE_2D);
    id
}

pub struct SunDebugInfo {
    pub day_progress: f32,
    pub hour: u32,
    pub minute: u32,
    pub elevation_deg: f32,
    pub dir: [f32; 3],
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

    pub fn set_rays(&mut self, enabled: bool) {
        let on = enabled && self.rays_available();
        if on == self.traced.on {
            return;
        }
        self.traced.on = on;
        anyos_std::println!("forger: ray tracing {}", if on { "on" } else { "off" });
        self.traced.colours(&self.painted);
        for chunk in self.chunk_vbos.values() {
            if on {
                self.traced.chunk_from_buffer(chunk.vbo, &chunk.ranges);
            } else {
                self.traced.gone(chunk.vbo);
            }
        }
    }

    pub fn init(atlas: &crate::textures::Atlas, reader: Reader) -> Self {
        // -- Block shader program --
        let for_driver = gl::get_hw_backend();
        let mut post = post::Post::new();
        let mut block_program = 0;
        let mut traces = false;
        let layered = post.is_some() && reader.pictures == Pictures::Layers;
        if post.is_some() {
            let [vs, fs] = if layered { gpu_shaders::layered() } else { [gpu_shaders::VS_TERRAIN, gpu_shaders::FS_TERRAIN].map(String::from) };
            if traced::available() {
                if let Some(fs) = traced::shader(&fs) {
                    block_program = compile_program(&vs, &fs);
                    traces = gl::get_program_link_status(block_program);
                }
            }
            if !traces {
                block_program = compile_program(&vs, &fs);
            }
            if !gl::get_program_link_status(block_program) {
                post = None;
            }
        }
        let rich = post.is_some();
        if !rich {
            block_program = compile_program(VS_BLOCK, FS_BLOCK);
        }
        let u_rich = RICH.map(|name| gl::get_uniform_location(block_program, name));

        // -- Sky shader program --
        let sky_source = if rich {
            FS_SKY.replace(gpu_shaders::SKY_END, gpu_shaders::SKY_LINEAR)
        } else {
            String::from(FS_SKY)
        };
        let sky_program = compile_program(VS_SKY, &sky_source);
        let shadow_program = compile_program(VS_SHADOW, FS_SHADOW);

        let water = [Water::new(FS_WATER, rich, traces), Water::new(FS_REFLECT, rich, traces)];
        let glass = Water::of(compile_program(VS_GLASS, if rich { FS_GLASS_REFRACT } else { FS_GLASS }));
        let resolution = crate::textures::CLOUD_SIZE as u32;
        let clouds = texture(
            resolution,
            resolution,
            &crate::textures::cloud_density(),
            gl::GL_LINEAR,
        );
        // If-conversion can sample a disabled shadow branch. Always bind a
        // valid, fully lit depth value, including on the very first frame.
        let white = texture(1, 1, &[255; 4], gl::GL_NEAREST);
        let atlas_w = crate::textures::ATLAS_W as u32;
        let atlas_h = crate::textures::ATLAS_H as u32;
        let atlas_tex = texture(atlas_w, atlas_h, &atlas.color, gl::GL_LINEAR);
        let mut terrain_tex = atlas_tex;
        let normal_tex;
        if rich {
            let [w, h] = crate::textures::store::COARSE_SIZE;
            let mut pair = [0; 2];
            reader.coarse(crate::splash::rest, |i, pixels| pair[i] = if layered { layers::coarse(i, pixels) } else { tiles(w, h, pixels, 3) });
            [terrain_tex, normal_tex] = pair;
        } else {
            normal_tex = texture(atlas_w, atlas_h, &atlas.normals, gl::GL_LINEAR);
        }

        // -- Sky quad VBO --
        let sky_verts: [f32; 12] = [
            -1.0, -1.0, 1.0, -1.0, 1.0, 1.0, -1.0, -1.0, 1.0, 1.0, -1.0, 1.0,
        ];
        let mut vbo_ids = [0u32; 1];
        gl::gen_buffers(1, &mut vbo_ids);
        let sky_vbo = vbo_ids[0];
        gl::bind_buffer(gl::GL_ARRAY_BUFFER, sky_vbo);
        gl::buffer_data_f32(gl::GL_ARRAY_BUFFER, &sky_verts, gl::GL_STATIC_DRAW);

        // -- Query locations --
        let u_mvp = gl::get_uniform_location(block_program, "uMVP");
        let u_fog_color = gl::get_uniform_location(block_program, "uFogColor");
        let u_fog_start = gl::get_uniform_location(block_program, "uFogStart");
        let u_fog_end = gl::get_uniform_location(block_program, "uFogEnd");
        let u_texture = gl::get_uniform_location(block_program, "uTexture");
        let u_normal_map = gl::get_uniform_location(block_program, "uNormalMap");
        let u_variation = gl::get_uniform_location(block_program, "uVariation");
        let u_sun_brightness = gl::get_uniform_location(block_program, "uSunBrightness");
        let u_block_sun_dir = gl::get_uniform_location(block_program, "uSunDir");
        let u_light_mvp = gl::get_uniform_location(block_program, "uLightMVP");
        let u_shadow_map = gl::get_uniform_location(block_program, "uShadowMap");
        let u_tint = gl::get_uniform_location(block_program, "uTint");
        let tint = if post.is_some() { tint::Tint::new() } else { None };
        let u_shadow_texel_size = gl::get_uniform_location(block_program, "uShadowTexelSize");
        let u_shadow_strength = gl::get_uniform_location(block_program, "uShadowStrength");

        let a_position = gl::get_attrib_location(block_program, "aPosition");
        let a_texcoord = gl::get_attrib_location(block_program, "aTexCoord");
        let a_light = gl::get_attrib_location(block_program, "aLight");
        let a_normal = gl::get_attrib_location(block_program, "aNormal");
        let a_translucency = gl::get_attrib_location(block_program, "aTranslucency");
        let u_shadow_pass_light_mvp = gl::get_uniform_location(shadow_program, "uLightMVP");
        let a_shadow_position = gl::get_attrib_location(shadow_program, "aPosition");

        let sky = Atmosphere::new(sky_program);
        let u_cam_fwd = gl::get_uniform_location(sky_program, "uCamFwd");
        let u_cam_right = gl::get_uniform_location(sky_program, "uCamRight");
        let u_cam_up = gl::get_uniform_location(sky_program, "uCamUp");
        let u_tan_half_fov = gl::get_uniform_location(sky_program, "uTanHalfFov");
        let u_aspect = gl::get_uniform_location(sky_program, "uAspect");
        let a_sky_pos = gl::get_attrib_location(sky_program, "aPosition");

        anyos_std::println!(
            "forger: block prog={} sky prog={}",
            block_program,
            sky_program
        );
        anyos_std::println!(
            "forger: u_mvp={} u_fog_c={} u_fog_s={} u_fog_e={} u_tex={}",
            u_mvp,
            u_fog_color,
            u_fog_start,
            u_fog_end,
            u_texture
        );
        anyos_std::println!(
            "forger: a_pos={} a_uv={} a_light={}",
            a_position,
            a_texcoord,
            a_light
        );

        Renderer {
            raytrace_enabled: false,
            traced: traced::Traced::new(traces),
            smoothing: crate::settings::Smoothing::Fast,
            focus: Default::default(),
            blur: 0.0,
            reader: rich.then_some(reader),
            post,
            for_driver,
            u_rich,
            weather: Weather::new(1),
            fall: fall::Fall::new(rich),
            smoke: smoke::Smoke::new(),
            fires: Vec::new(),
            far: rich.then(far::Far::new),
            shore: rich.then(shore::Shore::new),
            ice: None,
            frost: 0.0,
            wide: false,
            horizon: 0.0,
            phases: phases::Phases::default(),
            lamps: lamps::Lamps::new(block_program, rich),
            foliage: Default::default(),
            mirror: rich.then(|| (mirror::Mirror::new(), Water::of(compile_program(&mirror::vertex(), &Water::linear(&mirror::fragment()))))),
            leaves: true,
            bare: false,
            block_program,
            sky_program,
            shadow_program,
            atlas_tex,
            painted: atlas.color.clone(),
            dyed: (-1, -1),
            terrain_tex,
            normal_tex,
            sky_vbo,
            u_mvp,
            u_fog_color,
            u_fog_start,
            u_fog_end,
            u_texture,
            u_normal_map,
            u_variation,
            u_sun_brightness,
            u_block_sun_dir,
            u_light_mvp,
            u_shadow_map,
            u_tint,
            layered,
            upload: None,
            u_near: gl::get_uniform_location(block_program, "uNear"),
            u_shadow_texel_size,
            u_shadow_strength,
            a_position,
            a_texcoord,
            a_light,
            a_normal,
            a_translucency,
            u_shadow_pass_light_mvp,
            a_shadow_position,
            sky,
            water,
            glass,
            clouds,
            surface: SurfaceMap {
                chunks: BTreeMap::new(),
                origin: None,
                texture: texture(1, 1, &[0; 4], gl::GL_NEAREST),
            },
            white,
            u_cam_fwd,
            u_cam_right,
            u_cam_up,
            u_tan_half_fov,
            u_aspect,
            a_sky_pos,
            chunk_vbos: BTreeMap::new(),
            fov: FOV,
            yaw: 0.0,
            pitch: 0.0,
            fog_distance: 32.0,
            under: false,
            rise: 0.0,
            sea: Default::default(),
            mask: false,
            mist: 0.0,
            faint: 0.0,
            bubbles: bubbles::Bubbles::new(),
            fireworks: fireworks::Fireworks::new(77),
            spray: spray::Spray::new(41),
            air: air::Air::default(),
            target_fog_distance: 32.0,
            sight: None,
            shadow_strength: 0.72,
            shadow_softness_scale: 1.5,
            shadow_map: 1024,
            shade: shade::Shade::default(),
            skies: skies::Skies::default(),
            bright: 1.0,
            tint,
            movers: Default::default(),
            movers_vbo: { let mut id = [0u32; 1]; gl::gen_buffers(1, &mut id); id[0] },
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
        self.foliage.clear();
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
        if let Some(chunk) = self.chunk_vbos.remove(&(cx, cz)) {
            self.traced.gone(chunk.vbo);
            gl::delete_buffers(&[chunk.vbo]);
        }
    }

    pub fn upload_chunk(&mut self, cx: i32, cz: i32, mesh: ChunkMesh) {
        if mesh.vertices.is_empty() {
            self.remove_chunk(cx, cz);
            return;
        }
        let key = (cx, cz);
        self.foliage.changed(key);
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

        self.chunk_vbos.insert(
            key,
            ChunkBuffer {
                vbo,
                ranges: mesh.ranges,
                torches: mesh.torches,
                bytes: mesh.vertices.len() * 4,
            },
        );
    }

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
    fn set_rich_light(&self, sun: &SunState, eye: [f32; 3], now: u32) -> ([f32; 3], [f32; 2], [[f32; 3]; 5]) {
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

    /// Prepare the distant land around the camera.
    pub fn look_far(&mut self, world: &World, x: f32, z: f32) {
        self.air.feel(world, x, z);
        if let Some(far) = &mut self.far {
            far.follow(world, x, z, self.fog_distance);
        }
    }

    /// Let the light of the torches spread around the camera.
    pub fn spread_light(&mut self, world: &World, eye: [f32; 3], now: u32) {
        if self.post.is_some() && self.leaves && !self.bare {
            self.foliage.grow(world, eye);
        } else {
            self.foliage.clear();
        }
        self.lamps.spread(world, self.chunk_vbos.values().flat_map(|c| &c.torches).chain(&self.fires), eye, now);
    }

    /// Are the large pictures of the materials still on their way?
    pub fn refining(&self) -> bool {
        self.reader.is_some() || self.upload.is_some()
    }

    /// Take over the large pictures of the materials, at most one per frame.
    pub fn refine(&mut self) {
        if let Some(mut upload) = self.upload.take() {
            if !upload.step() {
                self.upload = Some(upload);
                return;
            }
            let error = gl::get_error();
            anyos_std::println!("forger: layers {} on the card, {} points, error {}", upload.kind, upload.side(), error);
            if error == gl::GL_NO_ERROR {
                self.replace_tiles(upload.kind, upload.id);
            } else {
                // The coarse ones stay.
                gl::delete_textures(&[upload.id]);
            }
            return;
        }
        use crate::textures::{store::HEAD, HIGH, WIDE};
        let Some(reader) = &mut self.reader else { return };
        let Some((i, file)) = reader.next() else {
            if reader.done() {
                self.reader = None;
            }
            return;
        };
        if self.layered {
            self.upload = Some(layers::Upload::new(i, file));
            return;
        }
        let begin = anyos_std::sys::uptime_ms();
        self.replace_tiles(i, tiles(WIDE, HIGH, &file[HEAD..], 5));
        anyos_std::println!("forger: large picture {} taken over in {} ms", i, anyos_std::sys::uptime_ms().wrapping_sub(begin));
    }

    fn replace_tiles(&mut self, kind: usize, fresh: u32) {
        let place = if kind == 0 { &mut self.terrain_tex } else { &mut self.normal_tex };
        let old = core::mem::replace(place, fresh);
        gl::delete_textures(&[old]);
    }

    fn kind_of_tiles(&self) -> u32 {
        if self.layered { gl::GL_TEXTURE_2D_ARRAY } else { gl::GL_TEXTURE_2D }
    }

    /// Build all programs and textures again and keep the world.
    fn rebuild(&mut self) {
        // An older reader has to come to its end first.
        self.reader = None;
        let reader = Reader::start(Pictures::choose(gl::get_hw_backend()));
        let atlas = reader.small(crate::splash::rest);
        let fresh = Self::init(&atlas, reader);
        let old = core::mem::replace(self, fresh);
        self.chunk_vbos = old.chunk_vbos;
        self.surface.chunks = old.surface.chunks;
        self.foliage = old.foliage;
        self.leaves = old.leaves;
        self.bare = old.bare;
        self.movers = old.movers;
        self.yaw = old.yaw;
        self.pitch = old.pitch;
        self.fog_distance = old.fog_distance;
        self.target_fog_distance = old.target_fog_distance;
        self.sight = old.sight;
        self.shadow_strength = old.shadow_strength;
        self.shadow_softness_scale = old.shadow_softness_scale;
        self.shadow_map = old.shadow_map;
        self.set_reflections(old.raytrace_enabled);
        self.set_rays(old.traced.on);
        self.smoothing = old.smoothing;
        self.blur = old.blur;
        self.phases.on = old.phases.on;
    }

    /// Whether waves lift the water. Without a graphics card it stays level.
    pub fn shows_waves(&self) -> bool {
        self.post.is_some()
    }

    /// Whether distant mountains cast shadows by the horizons in the meshes.
    /// Cards that follow rays read the meshes themselves and need them plain.
    pub fn shades_far(&self) -> bool {
        self.post.is_some() && !self.traced.ready
    }

    /// Take over the weather of the world, `None` for eternal summer.
    /// A value of clear air on its way to that of thick fog.
    fn hidden(&self, clear: f32, thick: f32) -> f32 {
        clear + (thick - clear) * smoothstep(0.0, 0.5, self.mist)
    }

    /// Fog around the eye. The sky disappears in it as well.
    pub fn set_mist(&mut self, mist: f32) {
        self.mist = mist;
        self.weather.cloud = self.weather.cloud.max(mist);
    }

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

    fn render_shadow_chunks(&self, light_mvp: &Mat4) {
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
    fn mirror_land(&mut self, sun: &SunState, eye: [f32; 3], size: [u32; 2], light_mvp: &Mat4, shadows: bool) -> Option<f32> {
        if !self.raytrace_enabled || self.under || self.traced.on {
            return None;
        }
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

    fn glass_in_view(&self, eye: [f32; 3], mvp: &Mat4) -> bool {
        let mut beyond = false;
        if let Some(far) = self.far.as_ref().filter(|_| self.wide) {
            far.draw(Kind::Glass, |_| {}, |_, _, _| beyond = true);
        }
        beyond || self.chunk_vbos.iter().any(|(&(cx, cz), chunk)| {
            self.visible_chunk_delta(cx, cz, eye[0], eye[2]).is_some() && chunk.ranges.draw(mvp, Kind::Glass, false).1 > 0
        })
    }

    fn draw_chunk_group(&mut self, cam_x: f32, cam_z: f32, stride: i32, mvp: &Mat4, pass: Kind) {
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
    fn look_beyond(&mut self, eye: [f32; 3], mvp: &Mat4) {
        let Some(mut far) = self.far.take() else { return };
        if self.wide {
            let shown = |cx, cz| self.chunk_vbos.contains_key(&(cx, cz)) && self.visible_chunk_delta(cx, cz, eye[0], eye[2]).is_some();
            far.look(&far::View { mvp, eye, exact: self.fog_distance, shown: &shown });
        }
        self.far = Some(far);
    }

    fn draw_distant(&self, stride: i32, kind: Kind) {
        let Some(far) = self.far.as_ref().filter(|_| self.wide) else { return };
        let morph = gl::get_uniform_location(self.block_program, "uMorph");
        let level = |m: far::Morph| gl::uniform4f(morph, m[0], m[1], m[2], m[3]);
        far.draw(kind, level, |vbo, first, count| self.draw_triangles(vbo, first as i32, count as i32, stride));
    }

    fn draw_triangles(&self, vbo: u32, first: i32, count: i32, stride: i32) {
        gl::bind_buffer(gl::GL_ARRAY_BUFFER, vbo);
        gl::vertex_attrib_pointer(self.a_position as u32, 3, gl::GL_FLOAT, false, stride, 0);
        gl::vertex_attrib_pointer(self.a_texcoord as u32, 2, gl::GL_FLOAT, false, stride, 12);
        gl::vertex_attrib_pointer(self.a_light as u32, 1, gl::GL_FLOAT, false, stride, 20);
        gl::vertex_attrib_pointer(self.a_normal as u32, 3, gl::GL_FLOAT, false, stride, 24);
        gl::vertex_attrib_pointer(self.a_translucency as u32, 1, gl::GL_FLOAT, false, stride, 36);
        gl::draw_arrays(gl::GL_TRIANGLES, first, count);
    }

    pub fn adapt_view_distance(&mut self, fps: f32) {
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

// ---------------------------------------------------------------------------
// Day/Night cycle — sky color computation
// ---------------------------------------------------------------------------

/// Linearly interpolate two RGB colors.
fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn lerp1(a: f32, b: f32, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    a + (b - a) * t
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    if edge0 == edge1 {
        return if x < edge0 { 0.0 } else { 1.0 };
    }
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn compute_sun_state(day_progress: f32) -> SunState {
    // Follow a clean 180 degree arc in the vertical Y/Z plane:
    // 0.0 = sunrise at the forward horizon, 0.25 = noon overhead,
    // 0.5 = sunset at the rear horizon, 0.75 = midnight below the world.
    let sun_angle = day_progress * 2.0 * gl::PI;
    let elevation = gl::sin(sun_angle);
    let sun_x = 0.0;
    let sun_y = elevation;
    let sun_z = -gl::cos(sun_angle);
    let dir = [sun_x, sun_y, sun_z];
    let (sky_top, sky_horizon, sky_bottom, color, brightness) = compute_sky_colors(elevation);
    let sun_visibility = smoothstep(-0.16, 0.05, elevation);
    let visible_size = lerp1(0.9965, SUN_VISIBLE_SIZE, sun_visibility);
    SunState {
        dir,
        elevation,
        color,
        brightness,
        sky_top,
        sky_horizon,
        sky_bottom,
        visible_size,
        visible_opacity: sun_visibility,
        veil: 0.49,
        direct: 1.0,
        front: [1.0, 0.0, 9.0, 9.0],
        front_color: [0.0; 3],
    }
}

/// Where thick fog begins to hide things, and where nothing is left.
const MIST: [f32; 2] = [5.0, 74.0];
/// How far one sees under water, in blocks.
const DIM: f32 = 26.0;

/// Light below the surface: water swallows red first, and what is far away
/// ends in green and blue instead of the sky.
fn dive(sun: &mut SunState) {
    let day = 0.12 + 0.88 * sun.brightness;
    sun.sky_horizon = [0.09 * day, 0.33 * day, 0.39 * day];
    sun.sky_top = [0.30 * day, 0.62 * day, 0.66 * day];
    sun.sky_bottom = [0.03 * day, 0.16 * day, 0.21 * day];
    sun.color = [sun.color[0] * 0.55, sun.color[1] * 0.85, sun.color[2] * 0.95];
    sun.visible_opacity = 0.0;
}

/// In thick fog the whole sky has the colour of the air, a sallow grey.
fn shroud(sun: &mut SunState, mist: f32) {
    let k = smoothstep(0.1, 0.8, mist);
    let air = [0.90, 0.90, 0.80];
    for (c, tone) in sun.sky_horizon.iter_mut().zip(air) {
        *c *= 1.0 - (1.0 - tone) * k;
    }
    sun.sky_top = lerp3(sun.sky_top, sun.sky_horizon, k);
    sun.sky_bottom = lerp3(sun.sky_bottom, sun.sky_horizon, k);
    sun.visible_opacity *= 1.0 - k;
    sun.direct *= 1.0 - 0.7 * k;
}

/// Clouds take colour and light from the day, lightning gives some back.
fn overcast(sun: &mut SunState, weather: &Weather) {
    let cloud = weather.cloud.clamp(0.0, 1.0);
    let shut = smoothstep(0.3, 0.95, cloud);
    sun.veil = 0.53 - 0.36 * cloud;
    let (hidden, gloom) = (weather.hides(sun.dir), weather.gloom());
    let ([x, z], [lead, trail]) = (weather.from, weather.edges());
    sun.front = [x, z, lead, trail];
    sun.direct = (1.0 - 0.9 * shut) * (1.0 - 0.94 * hidden);
    sun.visible_opacity *= (1.0 - shut) * (1.0 - hidden);
    let flash = [weather.flash * 0.45, weather.flash * 0.47, weather.flash * 0.55];
    for (color, dark) in [(&mut sun.sky_top, 0.56), (&mut sun.sky_horizon, 0.70), (&mut sun.sky_bottom, 0.62)] {
        let grey = color[0] * 0.3 + color[1] * 0.55 + color[2] * 0.15;
        let dull = [grey * 0.94, grey, grey * 1.06].map(|v| v * (dark + (1.0 - weather.fall) * 0.2));
        *color = lerp3(*color, dull, shut * 0.92).map(|v| v * (1.0 - 0.36 * gloom));
        for (c, f) in color.iter_mut().zip(flash) {
            *c = (*c + f * (1.0 - *c * 0.5)).min(1.2);
        }
    }
    sun.color = lerp3(sun.color, sun.sky_horizon, shut * 0.8);
    // From afar much darker than the open sky, overhead about like it.
    let grey = sun.sky_horizon[0] * 0.3 + sun.sky_horizon[1] * 0.55 + sun.sky_horizon[2] * 0.15;
    let k = 0.50 + 0.30 * gloom;
    sun.front_color = [grey * 0.88 * k, grey * 0.97 * k, grey * 1.14 * k];
    // Below it all air is as dark as the clouds, also what water mirrors.
    sun.sky_horizon = lerp3(sun.sky_horizon, sun.front_color, gloom);
    sun.brightness = (sun.brightness * (1.0 - 0.3 * shut) * (1.0 - 0.30 * gloom) + weather.flash * 0.3).min(1.0);
}

fn day_phase(now_ms: u32) -> f32 {
    // Start near midmorning so new sessions have enough sunlight.
    let length = DAY_LENGTH_MS.load(Ordering::Relaxed);
    let start = DAY_START.load(Ordering::Relaxed) as f32 / 65536.0;
    let phase = (now_ms % length) as f32 / length as f32 + start;
    if phase >= 1.0 { phase - 1.0 } else { phase }
}

pub fn compute_sun_debug(now_ms: u32) -> SunDebugInfo {
    let day_progress = day_phase(now_ms);
    let sun = compute_sun_state(day_progress);

    // Map the cycle to a civil clock where sunrise starts at 06:00.
    let clock_hours = (day_progress * 24.0 + 6.0) % 24.0;
    let total_minutes = (clock_hours * 60.0) as u32;
    let hour = (total_minutes / 60) % 24;
    let minute = total_minutes % 60;
    let sun_angle_deg = day_progress * 360.0;
    let elevation_deg = if sun_angle_deg <= 90.0 {
        sun_angle_deg
    } else if sun_angle_deg <= 270.0 {
        180.0 - sun_angle_deg
    } else {
        sun_angle_deg - 360.0
    };

    SunDebugInfo {
        day_progress,
        hour,
        minute,
        elevation_deg,
        dir: sun.dir,
    }
}

/// Compute sky colors, sun color, and block brightness from sun elevation (-1..1).
fn compute_sky_colors(sun_elev: f32) -> ([f32; 3], [f32; 3], [f32; 3], [f32; 3], f32) {
    // Sky palettes for different times of day
    //                 top              horizon          bottom (ground haze)
    let day_top = [0.16, 0.48, 0.82];
    let day_horiz = [0.77, 0.89, 0.96];
    let day_bottom = [0.48, 0.72, 0.82];

    let sunset_top = [0.28, 0.31, 0.59];
    let sunset_horiz = [1.0, 0.60, 0.36];
    let sunset_bottom = [0.58, 0.33, 0.29];

    let night_top = [0.01, 0.01, 0.05];
    let night_horiz = [0.02, 0.02, 0.08];
    let night_bottom = [0.01, 0.01, 0.03];

    let sun_color_day = [1.0, 0.95, 0.8];
    let sun_color_sunset = [1.0, 0.5, 0.1];
    let twilight = smoothstep(-0.28, 0.12, sun_elev);
    let daylight = smoothstep(-0.02, 0.35, sun_elev);
    let zenith = smoothstep(0.18, 0.92, sun_elev.max(0.0));

    let mut top = lerp3(night_top, sunset_top, twilight);
    let mut horiz = lerp3(night_horiz, sunset_horiz, twilight);
    let mut bottom = lerp3(night_bottom, sunset_bottom, twilight);
    top = lerp3(top, day_top, daylight);
    horiz = lerp3(horiz, day_horiz, daylight);
    bottom = lerp3(bottom, day_bottom, daylight);

    let mut sun_col = lerp3([0.3, 0.1, 0.05], sun_color_sunset, twilight);
    sun_col = lerp3(sun_col, sun_color_day, daylight);

    let brightness = (0.10 + 0.22 * twilight + 0.40 * daylight + 0.28 * zenith).clamp(0.10, 1.0);
    (top, horiz, bottom, sun_col, brightness)
}

// ---------------------------------------------------------------------------
// Shader compilation helpers
// ---------------------------------------------------------------------------

fn compile_program(vs_src: &str, fs_src: &str) -> u32 {
    crate::splash::tick();
    let vs = gl::create_shader(gl::GL_VERTEX_SHADER);
    gl::shader_source(vs, vs_src);
    gl::compile_shader(vs);
    if !gl::get_shader_compile_status(vs) {
        let log = gl::get_shader_info_log(vs);
        anyos_std::println!("forger: VS compile FAILED: {}", log);
    }

    let fs = gl::create_shader(gl::GL_FRAGMENT_SHADER);
    gl::shader_source(fs, fs_src);
    gl::compile_shader(fs);
    if !gl::get_shader_compile_status(fs) {
        let log = gl::get_shader_info_log(fs);
        anyos_std::println!("forger: FS compile FAILED: {}", log);
    }

    let program = gl::create_program();
    gl::attach_shader(program, vs);
    gl::attach_shader(program, fs);
    gl::link_program(program);
    if !gl::get_program_link_status(program) {
        anyos_std::println!("forger: program link FAILED");
    }

    program
}

// ---------------------------------------------------------------------------
// Matrix math (column-major)
// ---------------------------------------------------------------------------

fn mat4_mul(a: &Mat4, b: &Mat4) -> Mat4 {
    let mut out = [0.0f32; 16];
    for col in 0..4 {
        for row in 0..4 {
            let mut sum = 0.0f32;
            for k in 0..4 {
                sum += a[k * 4 + row] * b[col * 4 + k];
            }
            out[col * 4 + row] = sum;
        }
    }
    out
}

fn perspective(fov_deg: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let fov_rad = fov_deg * gl::PI / 180.0;
    let f = 1.0 / gl::tan(fov_rad * 0.5);
    let nf = 1.0 / (near - far);

    let mut m = [0.0f32; 16];
    m[0] = f / aspect;
    m[5] = f;
    m[10] = (far + near) * nf;
    m[11] = -1.0;
    m[14] = 2.0 * far * near * nf;
    m
}

/// Lay something over the picture that moves by itself, such as rain. It takes
/// from the alpha what it covers, FS_GATHER asks for that.
fn blend_moving(on: bool) {
    const ZERO: u32 = 0;
    let alpha = if on { ZERO } else { gl::GL_ONE };
    gl::blend_func_separate(gl::GL_SRC_ALPHA, gl::GL_ONE_MINUS_SRC_ALPHA, alpha, gl::GL_ONE_MINUS_SRC_ALPHA);
    if on {
        gl::enable(gl::GL_BLEND);
    } else {
        gl::disable(gl::GL_BLEND);
    }
}

fn look_matrix(x: f32, y: f32, z: f32, yaw: f32, pitch: f32) -> Mat4 {
    let cy = gl::cos(yaw);
    let sy = gl::sin(yaw);
    let cp = gl::cos(pitch);
    let sp = gl::sin(pitch);

    // Forward vector
    let fx = sy * cp;
    let fy = -sp;
    let fz = -cy * cp;

    // Right vector (forward x world_up)
    let rx = cy;
    let ry = 0.0;
    let rz = sy;

    // Correct up: right x forward
    let ux2 = ry * fz - rz * fy;
    let uy2 = rz * fx - rx * fz;
    let uz2 = rx * fy - ry * fx;

    // Column-major view matrix: rotation then translation
    let mut m = [0.0f32; 16];
    m[0] = rx;
    m[1] = ux2;
    m[2] = -fx;
    m[3] = 0.0;

    m[4] = ry;
    m[5] = uy2;
    m[6] = -fy;
    m[7] = 0.0;

    m[8] = rz;
    m[9] = uz2;
    m[10] = -fz;
    m[11] = 0.0;

    m[12] = -(rx * x + ry * y + rz * z);
    m[13] = -(ux2 * x + uy2 * y + uz2 * z);
    m[14] = -(-fx * x + -fy * y + -fz * z);
    m[15] = 1.0;

    m
}
