//! Builds all programs, textures and buffers, at the start and when the way of
//! drawing changes.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use libgl_client as gl;
use crate::materials::{Pictures, Reader};
use crate::weather::Weather;
use super::shaders::*;
use super::program::{compile_program, texture, tiles};
use super::water::{Atmosphere, SurfaceMap, Water};
use super::{FOV, Renderer, air, bubbles, chunks, fall, far, fireworks, gpu_shaders, lamps, layers, phases, post, shade, shore, skies, smoke, spray, tint, traced};

/// Values only the terrain shader for graphics cards has.
pub(super) const RICH: [&str; 11] =
    ["uEye", "uSunLight", "uSkyLight", "uBounce", "uGlow", "uFog", "uWind", "uMeadow", "uFoliage", "uGround", "uGale"];

impl Renderer {
    pub fn init(atlas: &crate::textures::Atlas, reader: Reader) -> Self {
        // -- Block shader program --
        let for_driver = gl::get_hw_backend();
        // Whoever draws with a processor, in a browser or in anyOS has enough to do.
        let mighty = reader.pictures == Pictures::Layers && !cfg!(any(target_os = "none", target_arch = "wasm32")) && !gl::has_extension("FORGER_drawn_by_processor");
        let mut post = post::Post::new(mighty);
        let mut block_program = 0;
        let mut traces = false;
        let layered = post.is_some() && reader.pictures == Pictures::Layers;
        if post.is_some() {
            let [vs, fs] = if layered { gpu_shaders::layered() } else { [gpu_shaders::VS_TERRAIN, gpu_shaders::FS_TERRAIN].map(String::from) };
            let fs = if cfg!(target_os = "none") { fs } else { gpu_shaders::furnished(&fs) };
            // Without a real card the many looks into the relief take too long.
            let strong = layered && !cfg!(target_os = "none") && !gl::has_extension("FORGER_drawn_by_processor");
            let fs = if strong { super::material::rich(&fs, [crate::block::WOOD_LOG, crate::textures::PINE_BARK].map(crate::textures::slot)).unwrap_or(fs) } else { fs };
            let clouded = |fs: String| if mighty { super::splendour::below_clouds(&super::splendour::soft_edges(&super::natural::weathered(&super::natural::meadows(&fs)))) } else { fs };
            if traced::available() {
                if let Some(fs) = traced::shader(&fs) {
                    block_program = compile_program(&vs, &clouded(fs));
                    traces = gl::get_program_link_status(block_program);
                }
            }
            if !traces {
                block_program = compile_program(&vs, &clouded(fs));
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
        let sky_source = if rich && mighty { super::natural::towering(&sky_source) } else { sky_source };
        let sky_program = compile_program(VS_SKY, &sky_source);
        let shadow_program = compile_program(if rich { gpu_shaders::VS_SHADOW } else { VS_SHADOW }, FS_SHADOW);

        let water = [FS_WATER, FS_REFLECT].map(|fs| {
            let fs = if rich && mighty { super::natural::clear_water(fs) } else { fs.into() };
            Water::new(&fs, rich, traces)
        });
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
        let mut stuff_tex = 0;
        if rich {
            let [w, h] = crate::textures::store::COARSE_SIZE;
            let mut all = [0; crate::textures::store::KINDS];
            reader.coarse(crate::splash::rest, |i, pixels| all[i] = if layered { layers::coarse(i, pixels) } else { tiles(w, h, pixels, 3) });
            [terrain_tex, normal_tex, stuff_tex] = all;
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
        let shadow_boughs = rich.then(|| chunks::Boughs::of(shadow_program));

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

        let branches = if rich { super::foliage::Branches::new(&atlas.sprays, mighty) } else { None };
        crate::mesh::foliage::without_shoots(branches.is_none());
        crate::mesh::foliage::with_fine_trees(mighty && branches.is_some());
        crate::mesh::firelight::want(!rich);
        Renderer {
            raytrace_enabled: false,
            traced: traced::Traced::new(traces),
            smoothing: crate::settings::Smoothing::Fast,
            strain: None,
            wish: crate::settings::Smoothing::Auto,
            detail: super::size::Detail::Auto,
            canvas: [0; 2],
            part: (1, 1),
            drifting: [0.0, 1.0, 0.0],
            blown: if rich && mighty { super::blown::Blown::new() } else { None },
            close_shadow: if rich && mighty { super::close_shadow::Pass::new() } else { None },
            splendour: (rich && mighty).then(Default::default),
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
            foliage: super::foliage::Foliage::new(super::foliage::LEAVES),
            field: super::field::Field::default(),
            turf: super::foliage::Foliage::new(super::foliage::TURF),
            mirror: None,
            leaves: true,
            bare: false,
            block_program,
            sky_program,
            shadow_program,
            atlas_tex,
            painted: atlas.color.clone(),
            dyed: (-1, -1),
            terrain_tex,
            branches,
            basin: (gl::get_uniform_location(block_program, "uBasin") >= 0).then(super::basin::Basin::default),
            living: if rich { super::living::Living::new(mighty) } else { None },
            normal_tex,
            stuff_tex,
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
            shadow_boughs,
            sky,
            water,
            pools: Default::default(),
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
            rooms: BTreeMap::new(),
            fov: FOV,
            yaw: 0.0,
            pitch: 0.0,
            fog_distance: 32.0,
            under: false,
            above: [crate::world::SEA_LEVEL as f32 + 1.0, 1.0],
            dived: 0,
            waves: super::waves::Waves::new(),
            waves_changed: true,
            treads: Default::default(),
            trodden: Default::default(),
            sheet: super::sheet::Sheet::new(if rich { super::waves::FINE } else { 2 }),
            sheet_vbo: 0,
            cover: None,
            molten: false,
            falls: false,
            veil: 0.0,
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
            past: Default::default(),
            past_vbo: { let mut id = [0u32; 1]; gl::gen_buffers(1, &mut id); id[0] },
            movers_vbo: { let mut id = [0u32; 1]; gl::gen_buffers(1, &mut id); id[0] },
        }
    }

    /// Build all programs and textures again and keep the world.
    pub(super) fn rebuild(&mut self) {
        // An older reader has to come to its end first.
        self.reader = None;
        let reader = Reader::start(Pictures::choose(gl::get_hw_backend()));
        let atlas = reader.small(crate::splash::rest);
        let fresh = Self::init(&atlas, reader);
        let old = core::mem::replace(self, fresh);
        self.chunk_vbos = old.chunk_vbos;
        self.surface.chunks = old.surface.chunks;
        self.foliage = old.foliage;
        self.turf = old.turf;
        self.field = old.field;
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
        self.strain = old.strain;
        (self.wish, self.detail, self.canvas) = (old.wish, old.detail, old.canvas);
        self.splendour = self.splendour.and(old.splendour);
        self.blur = old.blur;
        self.phases.on = old.phases.on;
    }
}
