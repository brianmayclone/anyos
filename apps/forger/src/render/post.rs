//! The scene as a texture and the passes that turn it into a picture.
//! Only used on graphics cards, see `gpu_shaders.rs`.

use super::gpu_shaders::*;
use super::{compile_program, splendour, edges, enlarge, focus::Ramp, fsr, motion, SunState};
use crate::settings::Smoothing;
use core::cell::Cell;
use libgl_client as gl;

/// Distances of the projection, shared with the passes that read depth.
pub const NEAR: f32 = 0.1;
pub const FAR: f32 = 1000.0;

struct Pass {
    program: u32,
    position: u32,
}

impl Pass {
    fn new(fragment: &str) -> Self {
        let program = compile_program(VS_SCREEN, fragment);
        Self { program, position: gl::get_attrib_location(program, "aPosition").max(0) as u32 }
    }

    fn at(&self, name: &str) -> i32 {
        gl::get_uniform_location(self.program, name)
    }

    /// Draw over all of `target` with the given textures.
    fn draw(&self, target: &Target, inputs: &[(&str, u32)], uniforms: impl FnOnce(&Self)) {
        gl::bind_framebuffer(gl::GL_FRAMEBUFFER, target.framebuffer);
        gl::viewport(0, 0, target.width as i32, target.height as i32);
        gl::use_program(self.program);
        for (unit, &(name, texture)) in inputs.iter().enumerate() {
            gl::active_texture(gl::GL_TEXTURE0 + unit as u32);
            gl::bind_texture(gl::GL_TEXTURE_2D, texture);
            gl::uniform1i(self.at(name), unit as i32);
        }
        uniforms(self);
        gl::enable_vertex_attrib_array(self.position);
        gl::vertex_attrib_pointer(self.position, 2, gl::GL_FLOAT, false, 8, 0);
        gl::draw_arrays(gl::GL_TRIANGLES, 0, 6);
        gl::disable_vertex_attrib_array(self.position);
        gl::active_texture(gl::GL_TEXTURE0);
    }
}

#[derive(Default)]
pub struct Target {
    pub framebuffer: u32,
    pub color: u32,
    depth: u32,
    width: u32,
    height: u32,
}

impl Target {
    pub fn new(width: u32, height: u32, hdr: bool, with_depth: bool) -> Self {
        let mut ids = [0; 2];
        gl::gen_textures(if with_depth { 2 } else { 1 }, &mut ids);
        let mut framebuffer = [0];
        gl::gen_framebuffers(1, &mut framebuffer);
        gl::bind_framebuffer(gl::GL_FRAMEBUFFER, framebuffer[0]);
        for (i, &id) in ids.iter().enumerate().filter(|(_, id)| **id != 0) {
            let depth = i == 1;
            let filter = if depth { gl::GL_NEAREST } else { gl::GL_LINEAR };
            gl::bind_texture(gl::GL_TEXTURE_2D, id);
            for (key, value) in [
                (gl::GL_TEXTURE_MIN_FILTER, filter),
                (gl::GL_TEXTURE_MAG_FILTER, filter),
                (gl::GL_TEXTURE_WRAP_S, gl::GL_CLAMP_TO_EDGE),
                (gl::GL_TEXTURE_WRAP_T, gl::GL_CLAMP_TO_EDGE),
            ] {
                gl::tex_parameteri(gl::GL_TEXTURE_2D, key, value as i32);
            }
            let (internal, format) = match (depth, hdr) {
                (true, _) => (gl::GL_DEPTH_COMPONENT, gl::GL_DEPTH_COMPONENT),
                (_, true) => (gl::GL_RGBA16F, gl::GL_RGBA),
                _ => (gl::GL_RGBA, gl::GL_RGBA),
            };
            gl::tex_storage_2d(internal, format, width as i32, height as i32);
            let place = if depth { gl::GL_DEPTH_ATTACHMENT } else { gl::GL_COLOR_ATTACHMENT0 };
            gl::framebuffer_texture_2d(gl::GL_FRAMEBUFFER, place, gl::GL_TEXTURE_2D, id, 0);
        }
        Self { framebuffer: framebuffer[0], color: ids[0], depth: ids[1], width, height }
    }

    /// Another picture behind the same depth, which stays with its owner.
    fn sharing(&self) -> Self {
        let own = Self::new(self.width, self.height, true, false);
        gl::framebuffer_texture_2d(gl::GL_FRAMEBUFFER, gl::GL_DEPTH_ATTACHMENT, gl::GL_TEXTURE_2D, self.depth, 0);
        own
    }

    pub fn complete(&self) -> bool {
        gl::bind_framebuffer(gl::GL_FRAMEBUFFER, self.framebuffer);
        gl::check_framebuffer_status(gl::GL_FRAMEBUFFER) == gl::GL_FRAMEBUFFER_COMPLETE
    }

    pub fn release(&self) {
        gl::delete_framebuffers(1, &[self.framebuffer]);
        gl::delete_textures(&[self.color, self.depth][..if self.depth != 0 { 2 } else { 1 }]);
    }
}

/// Everything that depends on the size of the picture.
struct Targets {
    /// Drawn into first, if each point has several samples.
    samples: Option<edges::Samples>,
    way: Smoothing,
    window: [u32; 2],
    /// The picture in the size of the window, before it is sharpened.
    large: Option<Target>,
    scene: Target,
    /// Copy of the scene that glass looks through.
    behind: Target,
    occlusion: Target,
    rays: Target,
    /// Shafts of light with many looks, and one to blur them.
    beams: Option<[Target; 2]>,
    /// Mist or light under water.
    air: Target,
    /// Two of a quarter and two of a sixteenth of the size, for blurring.
    bloom: [Target; 4],
    /// The scene out of focus.
    soft: Target,
    picture: Target,
    /// The mixed picture and the one before it, with smoothing by pictures.
    mixed: Option<[Target; 2]>,
    /// Where each point was, if the card makes the picture larger.
    moves: Option<Target>,
    /// The ways of what moves by itself, for both.
    motion: Option<Target>,
}

impl Targets {
    fn new(w: u32, h: u32, way: Smoothing, window: [u32; 2], mighty: bool) -> Self {
        let part = |n: u32, hdr| Target::new((w / n).max(1), (h / n).max(1), hdr, false);
        let scene = Target::new(w, h, true, true);
        Self {
            way,
            window,
            samples: (way.samples() > 1).then(|| edges::Samples::new(w, h, way.samples())).flatten(),
            large: matches!(way, Smoothing::Small | Smoothing::Smaller).then(|| Target::new(window[0], window[1], false, false)),
            motion: way.mixes().then(|| scene.sharing()),
            scene,
            behind: part(1, true),
            occlusion: part(2, false),
            rays: part(4, false),
            beams: mighty.then(|| [part(2, true), part(2, true)]),
            air: part(2, true),
            bloom: [part(4, true), part(4, true), part(16, true), part(16, true)],
            soft: part(2, true),
            picture: part(1, false),
            mixed: way.gathers().then(|| [part(1, true), part(1, true)]),
            moves: way.quality().map(|_| part(1, true)),
        }
    }

    fn all(&self) -> impl Iterator<Item = &Target> {
        let [a, b, c, d] = &self.bloom;
        [&self.scene, &self.behind, &self.occlusion, &self.rays, &self.air, a, b, c, d, &self.soft, &self.picture].into_iter().chain(self.mixed.iter().flatten()).chain(&self.moves).chain(&self.motion).chain(&self.large).chain(self.beams.iter().flatten())
    }

    fn release(&self) {
        self.all().for_each(Target::release);
        self.samples.iter().for_each(edges::Samples::release);
    }

    /// Where the scene is drawn.
    fn drawn(&self) -> u32 {
        self.samples.as_ref().map_or(self.scene.framebuffer, |s| s.framebuffer)
    }

    /// Make the samples drawn so far one picture.
    fn resolve(&self, depth: bool) {
        if let Some(samples) = &self.samples {
            samples.resolve(self.scene.framebuffer, depth);
        }
    }
}

pub struct Post {
    occlusion: Pass,
    bright: Pass,
    blur: Pass,
    rays: Pass,
    shafts: Option<Pass>,
    mist: Pass,
    beams: Pass,
    focus: Pass,
    picture: Pass,
    smooth: Pass,
    gather: Pass,
    moves: Pass,
    motion: motion::Pass,
    sharp: Pass,
    easu: Pass,
    rcas: Pass,
    copy: Pass,
    smoothing: Smoothing,
    /// Number of the picture, and where the last one was taken from.
    number: u32,
    last: Cell<Option<([f32; 3], Lens, u32)>>,
    targets: Option<Targets>,
    /// Size of the finished picture.
    window: [u32; 2],
}

/// The camera as the passes need it.
#[derive(Clone, Copy)]
pub struct Lens {
    pub tan: f32,
    pub aspect: f32,
    pub right: [f32; 3],
    pub up: [f32; 3],
    pub forward: [f32; 3],
}

/// What is out of focus, `blur` in parts of the height of the picture.
pub struct Depths {
    pub ramps: [Ramp; 2],
    pub blur: f32,
}

/// What a strong card adds, see `splendour.rs`.
pub struct Light {
    /// From the world into the shadow map, if there is one.
    pub shadow: Option<[f32; 16]>,
    pub drift: [f32; 3],
    /// How much dust, the height it lies below, and how far it is looked at.
    pub dust: [f32; 3],
    pub looks: f32,
    /// Strength of the small shadows, and of hot air.
    pub small: f32,
    pub hot: f32,
    /// How dark shade gets, less at night.
    pub deep: f32,
    /// Blue air for each block, the height of the valleys, and how far the
    /// land reaches. Then the colour of that air.
    pub layers: [f32; 3],
    pub blue: [f32; 3],
}

/// What is in the air of this picture.
pub struct Haze {
    /// Where the camera is.
    pub place: [f32; 3],
    pub eye: [f32; 3],
    /// Towards the sun or the moon.
    pub dir: [f32; 3],
    pub color: [f32; 3],
    pub glow: [f32; 3],
    /// Strength, height of its top or of the water, and reach.
    pub mist: [f32; 3],
    pub under: bool,
    pub mask: bool,
    pub faint: f32,
    pub heats: [[f32; 4]; super::air::HEATS],
    pub light: Option<Light>,
    pub pattern: u32,
    pub now: u32,
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl Post {
    /// `None` if the driver cannot draw into textures or rejects a shader.
    pub fn new(mighty: bool) -> Option<Self> {
        if !gl::get_hw_backend() {
            return None;
        }
        let probe = Target::new(16, 16, true, true);
        let usable = probe.complete();
        gl::bind_framebuffer(gl::GL_FRAMEBUFFER, 0);
        probe.release();
        if !usable {
            anyos_std::println!("forger: no textures to draw into, using the simple picture");
            return None;
        }
        let post = Self {
            occlusion: if mighty { Pass::new(&splendour::small_shadows(FS_OCCLUSION)) } else { Pass::new(FS_OCCLUSION) },
            shafts: mighty.then(|| Pass::new(splendour::FS_SHAFTS)).filter(|p| gl::get_program_link_status(p.program)),
            bright: Pass::new(FS_BRIGHT),
            blur: Pass::new(FS_BLUR),
            rays: Pass::new(FS_RAYS),
            mist: Pass::new(FS_MIST),
            beams: Pass::new(FS_BEAMS),
            focus: Pass::new(FS_FOCUS),
            picture: if mighty { Pass::new(&super::natural::layers(&splendour::deep_colours(&splendour::hot_air(FS_PICTURE)))) } else { Pass::new(FS_PICTURE) },
            smooth: Pass::new(FS_SMOOTH),
            gather: Pass::new(FS_GATHER),
            moves: Pass::new(FS_MOVES),
            motion: motion::Pass::new(),
            sharp: Pass::new(FS_SHARP),
            easu: Pass::new(fsr::FS_EASU),
            rcas: Pass::new(fsr::FS_RCAS),
            smoothing: Smoothing::Fast,
            number: 0,
            last: Cell::new(None),
            copy: Pass::new(FS_COPY),
            targets: None,
            window: [0; 2],
        };
        let linked = [&post.occlusion, &post.bright, &post.blur, &post.rays, &post.mist, &post.beams, &post.focus, &post.picture, &post.smooth, &post.gather, &post.moves, &post.sharp, &post.easu, &post.rcas, &post.copy]
            .iter()
            .all(|p| gl::get_program_link_status(p.program)) && post.motion.ready();
        if mighty {
            anyos_std::println!("forger: beams of the sun, ready={}", post.shafts.is_some());
        }
        anyos_std::println!("forger: high quality picture on the graphics card, ready={}", linked);
        linked.then_some(post)
    }

    /// Decide how edges get smooth in this picture, and how large it is drawn
    /// for the window.
    pub fn choose(&mut self, way: Smoothing, window: [u32; 2], part: super::size::Part) -> [u32; 2] {
        let small = way.quality().map(|q| enlarge::size(window, q));
        self.smoothing = match small {
            // Without DLSS for this size FSR draws as many points.
            Some(None) if part.0 == part.1 => Smoothing::Pictures,
            Some(None) if part.0 * 5 < part.1 * 3 => Smoothing::Smaller,
            Some(None) => Smoothing::Small,
            _ => way,
        };
        self.window = window;
        match self.smoothing {
            Smoothing::Small | Smoothing::Smaller => super::size::scaled(window, part),
            _ => small.flatten().unwrap_or(window),
        }
    }

    /// After an interruption, start with the next picture alone.
    pub fn forget(&self) {
        self.last.set(None);
    }

    /// Draw the scene into the texture from now on.
    pub fn begin(&mut self, width: u32, height: u32) {
        self.number = self.number.wrapping_add(1);
        let fits = self.targets.as_ref().is_some_and(|t| (t.scene.width, t.scene.height, t.way, t.window) == (width, height, self.smoothing, self.window));
        if !fits {
            if let Some(old) = self.targets.take() {
                old.release();
            }
            self.targets = Some(Targets::new(width, height, self.smoothing, self.window, self.shafts.is_some()));
            self.last.set(None);
        }
        gl::bind_framebuffer(gl::GL_FRAMEBUFFER, self.targets.as_ref().unwrap().drawn());
        gl::viewport(0, 0, width as i32, height as i32);
    }

    /// How far aside this picture is taken, for the projection. Halton's
    /// numbers fill a point evenly.
    pub fn aside(&self, width: u32, height: u32) -> [f32; 2] {
        // The smaller the picture, the more places a point of the large one
        // has in it.
        let many = match self.smoothing {
            _ if !self.smoothing.mixes() => return [0.0; 2],
            Smoothing::Small | Smoothing::CardFine => 18,
            Smoothing::Smaller | Smoothing::CardFast => 32,
            _ => 16,
        };
        let halton = |base: u32| {
            let (mut n, mut part, mut sum) = (self.number % many + 1, 1.0, 0.0);
            while n > 0 {
                part /= base as f32;
                sum += part * (n % base) as f32;
                n /= base;
            }
            sum - 0.5
        };
        [halton(2) * 2.0 / width as f32, halton(3) * 2.0 / height as f32]
    }

    /// Copy what is drawn so far and go on with the scene.
    pub fn behind(&self, quad: u32) -> u32 {
        let Some(t) = &self.targets else { return 0 };
        gl::disable(gl::GL_DEPTH_TEST);
        gl::disable(gl::GL_BLEND);
        t.resolve(false);
        gl::bind_buffer(gl::GL_ARRAY_BUFFER, quad);
        self.copy.draw(&t.behind, &[("uScene", t.scene.color)], |_| {});
        gl::bind_framebuffer(gl::GL_FRAMEBUFFER, t.drawn());
        gl::viewport(0, 0, t.scene.width as i32, t.scene.height as i32);
        gl::enable(gl::GL_DEPTH_TEST);
        t.behind.color
    }

    /// Note where everything that moves was in the last picture.
    pub(super) fn follow(&self, movers: &motion::Movers, mvp: &[f32; 16], place: [f32; 3], lens: &Lens) {
        let Some(motion) = self.targets.as_ref().and_then(|t| t.motion.as_ref()) else { return };
        gl::bind_framebuffer(gl::GL_FRAMEBUFFER, motion.framebuffer);
        gl::viewport(0, 0, motion.width as i32, motion.height as i32);
        gl::disable(gl::GL_BLEND);
        gl::clear_color(0.0, 0.0, 0.0, 0.0);
        gl::clear(gl::GL_COLOR_BUFFER_BIT);
        if let Some((before, was, _)) = self.last.get().filter(|_| movers.count > 0) {
            self.motion.draw(movers, mvp, [(place, lens), (before, &was)]);
        }
    }

    /// The sun in the air, where the card has time for it.
    fn draw_shafts(&self, t: &Targets, lens: &Lens, haze: &Haze, [sx, sy]: [f32; 2]) -> Option<u32> {
        let (pass, [beams, other]) = self.shafts.as_ref().zip(t.beams.as_ref())?;
        let light = haze.light.as_ref().filter(|l| l.dust[0] > 0.0 && !haze.under)?;
        let shadow = light.shadow.as_ref()?;
        pass.draw(beams, &[("uDepth", t.scene.depth), ("uVariation", haze.pattern)], |p| {
            let k = 1.0 / (FAR - NEAR);
            gl::uniform1i(p.at("uShadowMap"), gl::shadow_get_unit() as i32);
            gl::uniform_matrix4fv(p.at("uLightMVP"), false, shadow);
            gl::uniform4f(p.at("uLens"), sx, sy, FAR * NEAR * k, FAR * k);
            gl::uniform2f(p.at("uTexel"), 1.0 / beams.width as f32, 1.0 / beams.height as f32);
            for (name, v) in [("uRight", lens.right), ("uUp", lens.up), ("uForward", lens.forward), ("uEye", haze.place), ("uSunDir", haze.dir), ("uDrift", light.drift)] {
                gl::uniform3f(p.at(name), v[0], v[1], v[2]);
            }
            let [dust, top, reach] = light.dust;
            gl::uniform4f(p.at("uDust"), dust, top, reach, 0.62);
            // Where pictures are mixed, each takes other points.
            let turn = if self.smoothing.mixes() { (self.number % 64) as f32 } else { 0.0 };
            gl::uniform4f(p.at("uLooks"), light.looks, turn, 0.0, 0.0);
        });
        for (from, to, x, y) in [(beams, other, 1.0, 0.0), (other, beams, 0.0, 1.0)] {
            self.blur.draw(to, &[("uScene", from.color)], |p| gl::uniform2f(p.at("uStep"), x / to.width as f32, y / to.height as f32));
        }
        Some(beams.color)
    }

    /// Finish the picture and leave it in the window. `traced` has what
    /// takes the place of the dark corners, and how wide the eyes are open.
    pub(super) fn end(&self, lens: &Lens, sun: &SunState, haze: &Haze, depths: &Depths, traced: Option<(u32, f32)>, [width, height]: [u32; 2], quad: u32) {
        let Some(t) = &self.targets else { return };
        gl::disable(gl::GL_DEPTH_TEST);
        gl::disable(gl::GL_BLEND);
        t.resolve(true);
        gl::bind_buffer(gl::GL_ARRAY_BUFFER, quad);
        let texel = |p: &Pass, of: &Target| {
            gl::uniform2f(p.at("uTexel"), 1.0 / of.width as f32, 1.0 / of.height as f32)
        };
        let (sx, sy) = (2.0 * lens.tan * lens.aspect, 2.0 * lens.tan);
        self.occlusion.draw(&t.occlusion, &[("uDepth", t.scene.depth)], |p| {
            let k = 1.0 / (FAR - NEAR);
            gl::uniform4f(p.at("uLens"), sx, sy, FAR * NEAR * k, FAR * k);
            texel(p, &t.occlusion);
            gl::uniform2f(p.at("uPoint"), 1.0 / t.scene.width as f32, 1.0 / t.scene.height as f32);
            if let Some(light) = &haze.light {
                let d = haze.dir;
                gl::uniform4f(p.at("uToSun"), dot(d, lens.right), -dot(d, lens.up), dot(d, lens.forward), light.small);
            }
        });
        self.bright.draw(&t.bloom[0], &[("uScene", t.scene.color)], |p| texel(p, &t.scene));
        for pair in [0, 2] {
            // The wide glow starts from the finished narrow one.
            for (source, to, x, y) in [(0, pair + 1, 1.0, 0.0), (pair + 1, pair, 0.0, 1.0)] {
                let (input, output) = (&t.bloom[source], &t.bloom[to]);
                self.blur.draw(output, &[("uScene", input.color)], |p| {
                    gl::uniform2f(p.at("uStep"), x / output.width as f32, y / output.height as f32)
                });
            }
        }
        let ahead = dot(sun.dir, lens.forward);
        let shafts = ((ahead - 0.1) * 2.0).clamp(0.0, 1.0) * sun.visible_opacity;
        let depth = ahead.max(0.05);
        self.rays.draw(&t.rays, &[("uDepth", t.scene.depth)], |p| {
            gl::uniform3f(
                p.at("uSun"),
                0.5 + dot(sun.dir, lens.right) / (depth * sx),
                0.5 - dot(sun.dir, lens.up) / (depth * sy),
                shafts,
            );
            texel(p, &t.rays);
        });
        let beams = self.draw_shafts(t, lens, haze, [sx, sy]);
        let hazy = haze.mist[0] > 0.0005;
        if hazy {
            let pass = if haze.under { &self.beams } else { &self.mist };
            pass.draw(&t.air, &[("uDepth", t.scene.depth), ("uVariation", haze.pattern)], |p| {
                let k = 1.0 / (FAR - NEAR);
                gl::uniform4f(p.at("uLens"), sx, sy, FAR * NEAR * k, FAR * k);
                texel(p, &t.air);
                let all = [("uRight", lens.right), ("uUp", lens.up), ("uForward", lens.forward), ("uEye", haze.eye), ("uSunDir", haze.dir), ("uColor", haze.color), ("uGlow", haze.glow), ("uMist", haze.mist)];
                for (name, v) in all {
                    gl::uniform3f(p.at(name), v[0], v[1], v[2]);
                }
                // A whole number of rounds, so nothing jumps when it wraps.
                gl::uniform1f(p.at("uTime"), (haze.now % 262_144) as f32 / 262_144.0 * if haze.under { 2.0 } else { 4.0 });
            });
        }
        let k = 1.0 / (FAR - NEAR);
        let focus = |p: &Pass| {
            for (name, r) in ["uFar", "uClose"].into_iter().zip(depths.ramps) {
                gl::uniform3f(p.at(name), r.start, r.rate, r.most);
            }
        };
        let blurs = depths.blur > 0.0;
        if blurs {
            self.focus.draw(&t.soft, &[("uScene", t.scene.color), ("uDepth", t.scene.depth)], |p| {
                gl::uniform4f(p.at("uLens"), sx, sy, FAR * NEAR * k, FAR * k);
                gl::uniform2f(p.at("uReach"), depths.blur / lens.aspect, depths.blur);
                focus(p);
            });
        }
        let inputs = [
            ("uSoft", if blurs { t.soft.color } else { t.scene.color }),
            // Never read what nothing has been drawn into.
            ("uAir", if hazy { t.air.color } else { t.rays.color }),
            ("uDepth", t.scene.depth),
            ("uScene", t.scene.color),
            ("uOcclusion", traced.map_or(t.occlusion.color, |t| t.0)),
            ("uBloom", t.bloom[0].color),
            ("uWide", t.bloom[2].color),
            ("uRays", beams.unwrap_or(t.rays.color)),
        ];
        self.picture.draw(&t.picture, &inputs, |p| {
            texel(p, &t.occlusion);
            let c = sun.color.map(|c| c * c * if beams.is_some() { 1.0 } else { 0.16 });
            gl::uniform3f(p.at("uRayColor"), c[0], c[1], c[2]);
            // The line where land and sky meet is the hottest.
            let level = 0.5 + lens.forward[1] / (lens.up[1].max(0.2) * sy);
            gl::uniform2f(p.at("uHot"), haze.light.as_ref().map_or(0.0, |l| l.hot), level);
            gl::uniform1f(p.at("uDeep"), haze.light.as_ref().map_or(0.0, |l| l.deep));
            if let Some(light) = &haze.light {
                let ([a, b, c], [r, g, blue]) = (light.layers, light.blue);
                gl::uniform3f(p.at("uLayers"), if haze.under { 0.0 } else { a }, b, c);
                gl::uniform3f(p.at("uBlue"), r, g, blue);
                gl::uniform3f(p.at("uSlant"), haze.place[1], lens.forward[1], lens.up[1] * sy);
            }
            for (name, h) in ["uHeat0", "uHeat1", "uHeat2", "uHeat3"].into_iter().zip(haze.heats) {
                gl::uniform4f(p.at(name), h[0], h[1], h[2], h[3]);
            }
            gl::uniform1f(p.at("uClock"), (haze.now % 6283) as f32 * 0.001);
            gl::uniform1f(p.at("uSway"), if haze.under { 0.0025 } else { 0.0 });
            gl::uniform2f(p.at("uSenses"), if haze.mask { 1.0 } else { 0.0 }, haze.faint);
            gl::uniform1f(p.at("uHazy"), if hazy { 1.0 } else { 0.0 });
            gl::uniform2f(p.at("uLens"), FAR * NEAR * k, FAR * k);
            // From one point on only the soft picture counts.
            gl::uniform1f(p.at("uBlur"), depths.blur * t.scene.height as f32 * 0.8);
            focus(p);
            // Eyes adapt to the night, though not completely.
            gl::uniform1f(p.at("uExposure"), (1.7 - 0.95 * sun.brightness) * traced.map_or(1.0, |t| t.1));
        });
        let window = Target { width, height, ..Target::default() };
        // Where a point of this picture was in the last one.
        let camera = |p: &Pass, old: Option<([f32; 3], Lens, u32)>| {
            let (place, was, _) = old.unwrap_or((haze.place, *lens, haze.now));
            let k = 1.0 / (FAR - NEAR);
            texel(p, &t.picture);
            gl::uniform4f(p.at("uLens"), sx, sy, FAR * NEAR * k, FAR * k);
            let way = [0, 1, 2].map(|i| haze.place[i] - place[i]);
            for (name, v) in [("uRight", lens.right), ("uUp", lens.up), ("uForward", lens.forward), ("uWay", way), ("uOldRight", was.right), ("uOldUp", was.up), ("uOldForward", was.forward)] {
                gl::uniform3f(p.at(name), v[0], v[1], v[2]);
            }
        };
        if let Some(moves) = &t.moves {
            let old = self.last.replace(Some((haze.place, *lens, haze.now)));
            self.moves.draw(moves, &[("uDepth", t.scene.depth), ("uMoves", t.scene.color), ("uMotion", t.motion.as_ref().map_or(0, |m| m.color))], |p| {
                camera(p, old);
                gl::uniform1f(p.at("uNear"), NEAR);
            });
            let size = [t.scene.width, t.scene.height];
            let aside = self.aside(size[0], size[1]);
            let large = enlarge::enlarge(&enlarge::Small {
                color: t.picture.framebuffer,
                about: moves.framebuffer,
                size,
                large: [width, height],
                quality: self.smoothing.quality().unwrap_or(0),
                aside: [aside[0] * -0.5 * size[0] as f32, aside[1] * 0.5 * size[1] as f32],
                fresh: old.is_none(),
                milliseconds: old.map_or(16.0, |o| haze.now.wrapping_sub(o.2) as f32).clamp(1.0, 200.0),
            });
            self.sharp.draw(&window, &[("uScene", large.unwrap_or(t.picture.color))], |p| {
                texel(p, &window);
                gl::uniform1f(p.at("uSharp"), 0.0);
            });
        } else if let Some(mixed) = &t.mixed {
            let turn = (self.number & 1) as usize;
            let (now, before) = (&mixed[turn], &mixed[1 - turn]);
            let old = self.last.replace(Some((haze.place, *lens, haze.now)));
            self.gather.draw(now, &[("uScene", t.picture.color), ("uBefore", before.color), ("uDepth", t.scene.depth), ("uMoves", t.scene.color), ("uMotion", t.motion.as_ref().map_or(0, |m| m.color))], |p| {
                camera(p, old);
                let aside = self.aside(t.scene.width, t.scene.height);
                gl::uniform2f(p.at("uAside"), aside[0] * -0.5, aside[1] * 0.5);
                gl::uniform1f(p.at("uFresh"), if old.is_some() { 0.0 } else { 1.0 });
            });
            if let Some(large) = &t.large {
                self.easu.draw(large, &[("uScene", now.color)], |p| texel(p, now));
                self.rcas.draw(&window, &[("uScene", large.color)], |p| {
                    texel(p, large);
                    gl::uniform1f(p.at("uSharp"), 0.87);
                });
                return;
            }
            self.sharp.draw(&window, &[("uScene", now.color)], |p| {
                texel(p, now);
                gl::uniform1f(p.at("uSharp"), 0.25);
            });
        } else if self.smoothing == Smoothing::Shapes && edges::smaa(t.picture.color, [width, height]) {
            // Done.
        } else if self.smoothing == Smoothing::Off || t.samples.is_some() {
            self.sharp.draw(&window, &[("uScene", t.picture.color)], |p| {
                texel(p, &t.picture);
                gl::uniform1f(p.at("uSharp"), 0.0);
            });
        } else {
            self.smooth.draw(&window, &[("uScene", t.picture.color)], |p| texel(p, &t.picture));
        }
    }
}
