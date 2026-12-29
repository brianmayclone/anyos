//! Puts one picture together: sky, island, machines, people, vehicles, smoke
//! and what lies in front of all.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use super::camera::Camera;
use super::gl::{Blend, Gl};
use super::ground::{self, BELT_HEIGHT, CABLE_HEIGHT, PIPE_HEIGHT};
use super::letters::{self, Letters, DOT};
use super::plates::{self, Plates, FLAT};
use super::shade::{self, Shade};
use super::shaders::*;
use super::shape::{Paint, Shape, FLOATS};
use super::{actors, buildings, vehicles};
use crate::math::*;
use crate::rules::carts::{Trip, LOADING};
use crate::rules::island::{place, Ground, Top, CABLE, PIPE, SIDE};
use crate::rules::world::Building;
use crate::rules::{belts, goals, trade, weather, Kind, World};

const SUN: V3 = [0.48, 0.74, 0.47];

/// What the player is about to build.
pub struct Ghost {
    pub kind: Option<Kind>,
    pub at: [i32; 2],
    pub size: [i32; 2],
    pub turn: u8,
    pub fits: bool,
}

struct Mesh {
    id: u32,
    count: i32,
    glows: Vec<V3>,
}

/// Corners of flat pictures that always look at the camera.
#[derive(Default)]
struct Sprites(Vec<f32>);

pub struct Painter {
    solid: u32,
    plain: u32,
    signal: u32,
    sky: u32,
    haze: u32,
    mask: u32,
    flat: u32,
    picture: u32,
    letters_page: u32,
    icons_page: u32,
    signs_page: u32,
    clouds_page: u32,
    shade_page: Option<u32>,
    models: BTreeMap<(Kind, u8, u32), Mesh>,
    island: Option<Mesh>,
    lines: Option<Mesh>,
    seen: (u32, u32),
    /// Time each machine has been running, for its wheels.
    phases: Vec<f32>,
    moving: Option<u32>,
    smoke: Option<u32>,
    front: Option<u32>,
    back: Option<u32>,
    pub letters: Letters,
    /// Fewer people, no smoke and plain light, for computers without a graphics card.
    pub simple: bool,
}

fn look_of(b: &Building) -> u32 {
    let h = hash2(b.x, b.y, 11);
    match (b.kind, b.level) {
        (Kind::House, 1) => h % 3,
        (Kind::House, _) => h % 4,
        _ => 0,
    }
}
fn middle(b: &Building) -> V3 {
    let [w, h] = b.size();
    [b.x as f32 + w as f32 / 2.0, 0.0, b.y as f32 + h as f32 / 2.0]
}
/// Cosine and sine of a quarter turn, as the shaders use them.
fn quarter(turn: u8) -> [f32; 2] {
    [[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [0.0, -1.0]][turn as usize % 4]
}
fn quarter_matrix(turn: u8) -> M4 {
    turned(1, -f32::from(turn % 4) * PI / 2.0)
}

/// Lamps, windows and fires, one point for each little neighbourhood.
fn glowing(s: &Shape) -> Vec<V3> {
    let mut seen: BTreeMap<[i32; 3], V3> = BTreeMap::new();
    for t in s.v.chunks_exact(3 * FLOATS).filter(|t| t[9] > 1.7) {
        let c: V3 = core::array::from_fn(|k| (t[k] + t[FLOATS + k] + t[2 * FLOATS + k]) / 3.0);
        seen.entry(c.map(|v| floor(v * 2.2) as i32)).or_insert(c);
    }
    seen.into_values().collect()
}

impl Painter {
    pub fn new(gl: &mut dyn Gl, letters: Letters) -> Painter {
        let page = letters::PAGE as i32;
        let icons = plates::ICON_PAGE as i32;
        let signs = letters::SIGN_PAGE as i32;
        Painter {
            solid: gl.program(SOLID_VS, WORKS_FS, SOLID),
            plain: gl.program(PLAIN_VS, PLAIN_FS, SOLID),
            signal: gl.program(SOLID_VS, SIGNAL_FS, SOLID),
            sky: gl.program(SKY_VS, SKY_FS, PLATE),
            haze: gl.program(SKY_VS, HAZE_FS, PLATE),
            mask: gl.program(SPRITE_VS, MASK_FS, SPRITE),
            flat: gl.program(PLATE_VS, MASK_FS, PLATE),
            picture: gl.program(PLATE_VS, PICTURE_FS, PLATE),
            letters_page: gl.texture(None, [page; 2], &letters.pixels, false),
            icons_page: gl.texture(None, [icons; 2], &plates::icons(), false),
            signs_page: gl.texture(None, [signs; 2], &letters::signs(), true),
            clouds_page: gl.texture(None, [256; 2], &letters::clouds(), true),
            shade_page: None, models: BTreeMap::new(), island: None, lines: None, seen: (u32::MAX, u32::MAX),
            phases: Vec::new(), moving: None, smoke: None, front: None, back: None, letters, simple: false,
        }
    }

    /// Letters for another size of the window.
    pub fn set_letters(&mut self, gl: &mut dyn Gl, letters: Letters) {
        gl.texture(Some(self.letters_page), [letters::PAGE as i32; 2], &letters.pixels, false);
        self.letters = letters;
    }

    fn load(gl: &mut dyn Gl, old: Option<u32>, s: &Shape) -> Mesh {
        Mesh { id: gl.mesh(old, &s.v, false), count: s.count(), glows: glowing(s) }
    }

    /// Whatever was built since the last picture.
    fn refresh(&mut self, gl: &mut dyn Gl, world: &World) {
        if self.seen.0 == world.changed {
            return;
        }
        // Ground and shadows need the most work, roads change neither.
        let mut stand = 17u32;
        for (n, b) in world.all() {
            stand = hash(stand ^ (u32::from(n) << 16 | (b.x * 64 + b.y) as u32) ^ (b.kind as u32) << 26 ^ u32::from(b.level) << 24);
        }
        for (i, f) in world.fields.iter().enumerate().filter(|(_, f)| f.ground == Ground::Deck || f.top != Top::Free || f.above != 0) {
            stand = hash(stand ^ i as u32 ^ u32::from(f.above) << 16 ^ u32::from(f.top != Top::Free) << 18);
        }
        for (_, b) in world.all() {
            let key = (b.kind, b.level, look_of(b));
            self.models.entry(key).or_insert_with(|| Painter::load(gl, None, &buildings::model(key.0, key.1, key.2)));
        }
        let lines = ground::lines(world);
        self.lines = Some(Painter::load(gl, self.lines.as_ref().map(|m| m.id), &lines));
        if self.seen.1 != stand || self.island.is_none() {
            self.island = Some(Painter::load(gl, self.island.as_ref().map(|m| m.id), &ground::island(world)));
            let mut shade = Shade::new();
            let mut known: BTreeMap<(Kind, u8, u32), Shape> = BTreeMap::new();
            for (_, b) in world.all() {
                let key = (b.kind, b.level, look_of(b));
                let model = known.entry(key).or_insert_with(|| buildings::model(key.0, key.1, key.2));
                let m = middle(b);
                shade.cast(model, [m[0], m[2]], quarter(b.turn), SUN);
                shade.stand([b.x, b.y], b.size());
            }
            shade.cast(&lines, [0.0; 2], [1.0, 0.0], SUN);
            self.shade_page = Some(gl.texture(self.shade_page, [shade::PIXELS as i32; 2], &shade.finish(), false));
        }
        self.seen = (world.changed, stand);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, gl: &mut dyn Gl, world: &World, cam: &Camera, dt: f32, signal: f32, chosen: Option<u16>, ghost: Option<&Ghost>, front: &Plates) {
        self.refresh(gl, world);
        let t = (world.now % 3_600_000) as f32 / 1000.0;
        self.phases.resize(world.buildings.len(), 0.0);
        for (n, b) in world.all() {
            if b.runs() {
                let speed = if b.kind.spec().recipe.is_some() || b.kind == Kind::Wind { f32::from(b.rate) / 1000.0 } else { 1.0 };
                self.phases[n as usize] += dt * speed;
            }
        }
        let signs = signal > 0.5;
        let view = cam.view();
        let eye = cam.eye();

        // Light of the hour.
        let p = (world.now % weather::DAY) as f32 / 1000.0;
        let half = weather::DAY as f32 / 2000.0;
        let day = smooth(-12.0, 25.0, p) * (1.0 - smooth(half - 25.0, half + 8.0, p)) + smooth(2.0 * half - 12.0, 2.0 * half + 25.0, p);
        let dusk = 4.0 * day * (1.0 - day);
        let night = 1.0 - day;
        let bolt = if world.storm > 0 && hash((world.now / 90) as u32) % 29 < u32::from(world.storm) { 0.9 } else { 0.0 };
        let grim = 1.0 - 0.14 * f32::from(world.storm);
        let sun_color = scale(add(mix3([0.20, 0.25, 0.42], [1.05, 0.93, 0.74], day), scale([0.40, 0.08, -0.10], dusk)), grim);
        let sky = add(scale(add(mix3([0.27, 0.30, 0.43], [0.44, 0.50, 0.60], day), scale([0.10, 0.02, 0.0], dusk)), grim), [bolt * 0.5, bolt * 0.55, bolt * 0.7]);
        let fog = scale(add(mix3([0.09, 0.11, 0.20], [0.60, 0.50, 0.42], day), scale([0.22, 0.02, -0.12], dusk)), grim);
        let top = scale(mix3([0.02, 0.03, 0.09], [0.24, 0.40, 0.58], day), grim);

        gl.begin(cam.size[0] as i32, cam.size[1] as i32);
        if !self.simple {
            self.sky(gl, cam, [top, fog, sun_color], night, t, if signs { 1.0 } else { 0.0 });
        } else if !signs {
            self.haze(gl, cam, [top, fog], t);
        }

        let program = if signs { self.signal } else if self.simple { self.plain } else { self.solid };
        gl.state(Blend::Off, true, true, true);
        gl.set(program, "uView", &view);
        gl.set(program, "uEye", &eye);
        if signs {
            gl.bind(0, self.signs_page);
            gl.set(program, "uSigns", &[0.0]);
            gl.set(program, "uTime", &[t % 600.0]);
        } else {
            gl.bind(0, self.shade_page.unwrap_or(self.signs_page));
            gl.set(program, "uShade", &[0.0]);
            gl.set(program, "uSun", &normalize(SUN));
            gl.set(program, "uSunColor", &sun_color);
            gl.set(program, "uSky", &sky);
            gl.set(program, "uFog", &fog);
            gl.set(program, "uNight", &[smooth(0.25, 0.8, night)]);
            gl.set(program, "uDim", &[1.0]);
        }
        let still = [0.0, 0.0, 0.0, 1.0];
        gl.set(program, "uPlace", &still);
        gl.set(program, "uTurn", &[1.0, 0.0]);
        const CALM: [f32; 4] = [0.05, 0.55, 0.25, 0.25];
        for mesh in [&self.island, &self.lines].into_iter().flatten() {
            gl.set(program, "uTint", &CALM);
            gl.draw(program, mesh.id, 0, mesh.count);
        }
        let mut glows: Vec<(V3, f32)> = Vec::new();
        for (n, b) in world.all() {
            let Some(mesh) = self.models.get(&(b.kind, b.level, look_of(b))) else { continue };
            let m = middle(b);
            let [c, s] = quarter(b.turn);
            gl.set(program, "uPlace", &[m[0], m[1], m[2], 1.0]);
            gl.set(program, "uTurn", &[c, s]);
            let bright = if b.kind == Kind::House {
                // Windows are lit as far as the people are happy.
                f32::from(b.people.min(1)) * (0.25 + 0.75 * (b.content.count_ones() as f32 / 2.0).min(1.0))
            } else if b.on { 1.0 } else { 0.0 };
            if signs {
                gl.set(program, "uTint", &tint(world, n, b));
            } else {
                gl.set(program, "uDim", &[bright]);
                if !self.simple {
                    glows.extend(mesh.glows.iter().map(|g| ([g[0] * c - g[2] * s + m[0], g[1], g[0] * s + g[2] * c + m[2]], bright)));
                }
            }
            gl.draw(program, mesh.id, 0, mesh.count);
        }

        let mut s = Shape::default();
        let mut smoke = Sprites::default();
        let mut signals = Sprites::default();
        let right = normalize(cross(sub(cam.at, eye), [0.0, 1.0, 0.0]));
        let up = cross(right, normalize(sub(cam.at, eye)));
        let face = (right, up);
        for (n, b) in world.all() {
            let phase = self.phases[n as usize];
            let light = if b.runs() { 1.0 } else { 0.0 };
            let m = mul(&moved(middle(b)), &quarter_matrix(b.turn));
            s.within(m, |s| buildings::moving(s, b.kind, b.level, phase, b.progress(world.now), light));
            let warm = b.runs() && (b.kind != Kind::House || b.people > 0);
            if warm && !signs && !self.simple {
                for (v, dark) in buildings::vents(b.kind, b.level) {
                    let k = if b.kind == Kind::House { 0.55 } else { 1.0 };
                    smoke.puffs(face, point(&m, *v), t + f32::from(n) * 0.37, *dark, k, add(sky, scale(sun_color, 0.55)));
                }
            }
            if signs && b.kind != Kind::House && light > 0.0 {
                // What it makes rises from it.
                let c = middle(b);
                for k in 0..3 {
                    let h = fract(phase * 0.3 + k as f32 / 3.0);
                    signals.sign(face, [c[0] + (k as f32 - 1.0) * 0.3, 1.2 + h * 1.6, c[2]], 0.22, hash(u32::from(n) * 7 + k), [0.4, 1.0, 0.6, 1.0 - h]);
                }
            }
        }
        self.goods_on_belts(world, &mut s, &mut signals, face, signs);
        if signs {
            self.currents(world, &mut signals, face, t);
        }
        self.traffic(world, &mut s, &mut smoke, &mut signals, face, t, signs, night, add(sky, scale(sun_color, 0.5)));
        self.ships(world, &mut s, &mut smoke, face, t, signs, add(sky, scale(sun_color, 0.5)));
        if let Some(b) = chosen.and_then(|n| world.building(n)) {
            frame(&mut s, [b.x, b.y], b.size(), if signs { [0.4, 1.0, 0.6, 1.9] } else { [1.0, 0.78, 0.35, 1.9] });
        }
        if let Some(g) = ghost {
            frame(&mut s, g.at, g.size, if g.fits { [0.35, 1.0, 0.5, 1.9] } else { [1.0, 0.25, 0.15, 1.9] });
        }
        gl.set(program, "uPlace", &still);
        gl.set(program, "uTurn", &[1.0, 0.0]);
        gl.set(program, "uDim", &[1.0]);
        gl.set(program, "uTint", &[0.12, 1.0, 0.45, 1.0]);
        let id = gl.mesh(self.moving, &s.v, true);
        self.moving = Some(id);
        gl.draw(program, id, 0, s.count());

        if let Some((kind, g)) = ghost.and_then(|g| Some((g.kind?, g))) {
            // The building to come, as light.
            let key = (kind, 1, 0);
            let mesh = self.models.entry(key).or_insert_with(|| Painter::load(gl, None, &buildings::model(kind, 1, 0)));
            let program = self.signal;
            gl.state(Blend::Glow, true, false, true);
            gl.bind(0, self.signs_page);
            gl.set(program, "uSigns", &[0.0]);
            gl.set(program, "uView", &view);
            gl.set(program, "uEye", &eye);
            gl.set(program, "uTime", &[t % 600.0]);
            let [c, sn] = quarter(g.turn);
            gl.set(program, "uPlace", &[g.at[0] as f32 + g.size[0] as f32 / 2.0, 0.02, g.at[1] as f32 + g.size[1] as f32 / 2.0, 1.0]);
            gl.set(program, "uTurn", &[c, sn]);
            gl.set(program, "uTint", if g.fits { &[0.35, 1.6, 0.7, 1.0] } else { &[1.8, 0.3, 0.15, 1.0] });
            gl.draw(program, mesh.id, 0, mesh.count);
        }

        let covers = smoke.count();
        if !signs {
            let warm = smooth(0.25, 0.8, night);
            if let Some(lines) = &self.lines {
                glows.extend(lines.glows.iter().map(|g| (*g, 1.0)));
            }
            for (g, k) in glows.into_iter().filter(|g| g.1 * warm > 0.05) {
                // A little nearer to the eye, or the wall cuts through it.
                let near = add(g, scale(normalize(sub(eye, g)), 0.25));
                smoke.dot(face, near, 0.62, [1.0, 0.62, 0.25, 0.30 * k * warm]);
            }
        }
        let id = gl.mesh(self.smoke, &smoke.0, true);
        self.smoke = Some(id);
        gl.set(self.mask, "uView", &view);
        gl.set(self.mask, "uMask", &[0.0]);
        gl.bind(0, self.letters_page);
        gl.state(Blend::Over, true, false, false);
        gl.draw(self.mask, id, 0, covers);
        gl.state(Blend::Glow, true, false, false);
        gl.draw(self.mask, id, covers, smoke.count() - covers);
        if signs {
            let id = gl.mesh(self.smoke, &signals.0, true);
            gl.bind(0, self.signs_page);
            gl.draw(self.mask, id, 0, signals.count());
        }
        self.front(gl, front);
    }

    /// The sky with little work for each pixel.
    fn haze(&mut self, gl: &mut dyn Gl, cam: &Camera, [top, fog]: [V3; 2], t: f32) {
        const W: usize = 18;
        const H: usize = 14;
        let eye = cam.eye();
        let corner = |i: usize, k: usize| {
            let (x, y) = (i as f32 / W as f32 * 2.0 - 1.0, k as f32 / H as f32 * 2.0 - 1.0);
            let ray = normalize(cam.ray(x, y));
            let far = (eye[1] + 30.0) / (-ray[1]).max(0.03) * 0.0063;
            let c = mix3(fog, top, (ray[1] * 1.8).clamp(0.0, 1.0));
            [x, y, eye[0] * 0.0063 + ray[0] * far + t * 0.0012, eye[2] * 0.0063 + ray[2] * far, c[0], c[1], c[2], (ray[1] * -10.0).clamp(0.0, 1.0)]
        };
        let mut v = Vec::with_capacity(W * H * 48);
        for i in 0..W {
            for k in 0..H {
                for (a, b) in [(0, 0), (1, 0), (1, 1), (0, 0), (1, 1), (0, 1)] {
                    v.extend_from_slice(&corner(i + a, k + b));
                }
            }
        }
        let id = gl.mesh(self.back, &v, true);
        self.back = Some(id);
        gl.state(Blend::Off, false, false, false);
        gl.bind(0, self.clouds_page);
        gl.set(self.haze, "uCloud", &[0.0]);
        gl.draw(self.haze, id, 0, (v.len() / 8) as i32);
    }

    fn sky(&mut self, gl: &mut dyn Gl, cam: &Camera, [top, fog, sun]: [V3; 3], night: f32, t: f32, signal: f32) {
        let mut v = Vec::new();
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let r = cam.ray(x, y);
            v.extend_from_slice(&[x, y, 0.0, 0.0, r[0], r[1], r[2], 1.0]);
        }
        let id = gl.mesh(self.back, &v, true);
        self.back = Some(id);
        let p = self.sky;
        gl.state(Blend::Off, false, false, false);
        gl.bind(0, self.clouds_page);
        gl.set(p, "uCloud", &[0.0]);
        gl.set(p, "uTop", &top);
        gl.set(p, "uFog", &fog);
        gl.set(p, "uSun", &normalize(SUN));
        gl.set(p, "uSunColor", &sun);
        gl.set(p, "uEye", &cam.eye());
        gl.set(p, "uTime", &[t]);
        gl.set(p, "uNight", &[night]);
        gl.set(p, "uSignal", &[signal]);
        gl.draw(p, id, 0, 6);
    }

    fn front(&mut self, gl: &mut dyn Gl, front: &Plates) {
        let id = gl.mesh(self.front, &front.v, true);
        self.front = Some(id);
        gl.state(Blend::Over, false, false, false);
        let mut first = 0;
        for (page, count) in &front.runs {
            let (program, texture) = if *page == 0 { (self.flat, self.letters_page) } else { (self.picture, self.icons_page) };
            gl.bind(0, texture);
            gl.set(program, "uMask", &[0.0]);
            gl.draw(program, id, first, *count);
            first += count;
        }
        debug_assert_eq!(first as usize * FLAT, front.v.len());
    }

    fn goods_on_belts(&self, world: &World, s: &mut Shape, signals: &mut Sprites, face: (V3, V3), signs: bool) {
        for (i, f) in world.fields.iter().enumerate() {
            let Some(item) = f.item else { continue };
            let (Top::Belt(to) | Top::Splitter(to)) = f.top else { continue };
            let [x, y] = place(i);
            let k = ((world.now - item.since) as f32 / belts::STEP as f32).min(1.0);
            // In from its side to the middle, out ahead.
            let [ax, ay] = World::neighbour(0, 0, item.from);
            let [bx, by] = World::neighbour(0, 0, to);
            let (dx, dy, r) = if k < 0.5 { (ax, ay, 0.5 - k) } else { (bx, by, k - 0.5) };
            let r = r.min(if item.stuck { 0.36 } else { 0.5 });
            let p = [x as f32 + 0.5 + dx as f32 * r, BELT_HEIGHT, y as f32 + 0.5 + dy as f32 * r];
            s.within(moved(p), |s| vehicles::piece(s, item.good));
            if signs {
                let c = if item.stuck { [1.0, 0.62, 0.12, 1.0] } else { [0.45, 1.0, 0.6, 1.0] };
                signals.sign(face, [p[0], 0.55, p[2]], 0.34, item.good as u32 * 31, c);
            }
        }
    }

    /// Signs that run along pipes and cables, as fast as there is energy.
    fn currents(&self, world: &World, signals: &mut Sprites, face: (V3, V3), t: f32) {
        for (i, f) in world.fields.iter().enumerate() {
            for (line, h) in [(PIPE, PIPE_HEIGHT), (CABLE, CABLE_HEIGHT)] {
                if f.above & line == 0 {
                    continue;
                }
                let [x, y] = place(i);
                let near = (0..4).find_map(|side| { let [a, b] = World::neighbour(x, y, side); let n = world.field(a, b).building.checked_sub(1)?; world.net_of(n, line == CABLE) });
                let live = near.is_none_or(|n| n.supply > 0);
                let k = fract(t * 1.4 - (x + y) as f32 * 0.17);
                let c = if !live { [1.0, 0.25, 0.12, 0.7] } else if line == PIPE { [0.85, 1.0, 0.80, 1.0 - k] } else { [0.35, 0.9, 1.0, 1.0 - k] };
                signals.sign(face, [x as f32 + 0.5, h, y as f32 + 0.5], 0.3, hash2(x, y, 5), c);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn traffic(&self, world: &World, s: &mut Shape, smoke: &mut Sprites, signals: &mut Sprites, face: (V3, V3), t: f32, signs: bool, night: f32, light: V3) {
        let mut longest: Option<&[[i32; 2]]> = None;
        for (d, depot) in world.all().filter(|(_, b)| b.kind == Kind::Depot) {
            for (c, cart) in depot.carts.iter().enumerate() {
                let way = depot.reach.iter().find(|r| r.0 == cart.other).map(|r| &r.2[..]);
                let load = cart.load.map(|l| l.0);
                let (at, turn, roll) = match way.filter(|_| cart.trip != Trip::Idle) {
                    Some(way) => {
                        let whole = (cart.until - cart.since).saturating_sub(LOADING).max(1) as f32;
                        let k = ((world.now - cart.since) as f32 - LOADING as f32).max(0.0) / whole;
                        let k = if cart.trip == Trip::Out { k } else { 1.0 - k };
                        let (p, turn) = along(way, k, if cart.trip == Trip::Out { 1.0 } else { -1.0 }, 0.21);
                        (p, turn, k * way.len() as f32)
                    }
                    None => {
                        let m = mul(&moved(middle(depot)), &quarter_matrix(depot.turn));
                        (point(&m, [c as f32 * 0.75 - 0.5, 0.12, 1.2]), -f32::from(depot.turn) * PI / 2.0, 0.0)
                    }
                };
                let m = mul(&moved(at), &turned(1, turn));
                s.within(m, |s| if c == 1 { vehicles::tractor(s, load, roll) } else { vehicles::cart(s, load, roll) });
                if signs {
                    if let Some(good) = load {
                        for k in 0..4 {
                            signals.sign(face, [at[0], 0.55 + k as f32 * 0.26, at[2]], 0.28, good as u32 * 31 + k, [0.45, 1.0, 0.6, 1.0 - k as f32 * 0.22]);
                        }
                    }
                } else if !self.simple {
                    let pipe = point(&m, if c == 1 { [0.38, 0.58, 0.0] } else { [0.28, 0.48, 0.0] });
                    smoke.puffs(face, pipe, t * 1.7 + c as f32 * 0.4 + f32::from(d), c == 1, 0.3, light);
                }
            }
            for r in &depot.reach {
                if longest.is_none_or(|l| r.2.len() > l.len()) {
                    longest = Some(&r.2);
                }
            }
        }
        // The roller has a long way and all the time in the world.
        if let Some(way) = longest.filter(|w| w.len() > 5) {
            let whole = way.len() as f32 * 3.0;
            let k = fract(t / (2.0 * whole)) * 2.0;
            let (k, dir) = if k < 1.0 { (k, 1.0) } else { (2.0 - k, -1.0) };
            let (p, turn) = along(way, k, dir, 0.22);
            let m = mul(&moved(p), &turned(1, turn));
            s.within(m, |s| vehicles::roller(s, k * way.len() as f32 * dir));
            if !signs && !self.simple {
                smoke.puffs(face, point(&m, [0.36, 0.72, 0.0]), t, true, 0.4, light);
            }
        }
        // People walk between home and depot. At night most stay in.
        for (n, house) in world.all().filter(|(_, b)| b.kind == Kind::House && b.people > 0) {
            let way = world.all().filter(|(_, b)| b.kind == Kind::Depot).flat_map(|(_, b)| &b.reach).filter(|r| r.0 == n).min_by_key(|r| r.1).map(|r| &r.2[..]);
            let Some(way) = way else { continue };
            let count = (house.people as u32).div_ceil(if self.simple { 8 } else { 3 });
            for k in 0..count {
                let h = hash(u32::from(n) * 131 + k);
                if unit(hash(h)) < night * 0.75 {
                    continue;
                }
                let whole = way.len().max(2) as f32 * (2.2 + unit(h));
                let r = fract(t / (2.0 * whole) + unit(hash(h ^ 5))) * 2.0;
                let (r, dir) = if r < 1.0 { (r, 1.0) } else { (2.0 - r, -1.0) };
                let (mut p, turn) = along(way, r, dir, 0.40);
                if way.len() == 1 {
                    p = add(p, [cos(h as f32) * 0.3, 0.0, 0.0]);
                }
                let step = t * 7.0 + unit(h) * 6.0;
                s.within(mul(&moved(p), &turned(1, turn)), |s| actors::person(s, house.level, h, step));
                if signs {
                    let need = house.content.count_ones() < crate::rules::people::needs(house.level).len() as u32;
                    signals.sign(face, [p[0], 0.58, p[2]], 0.2, h, if need { [1.0, 0.62, 0.12, 1.0] } else { [0.6, 1.0, 0.7, 0.9] });
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn ships(&self, world: &World, s: &mut Shape, smoke: &mut Sprites, face: (V3, V3), t: f32, signs: bool, light: V3) {
        let mut ship = |p: V3, turn: f32, look: u32| {
            let m = mul(&moved(p), &turned(1, turn));
            s.within(m, |s| vehicles::airship(s, look, t));
            if !signs && !self.simple {
                for z in [-0.55, 0.55] {
                    smoke.puffs(face, point(&m, [0.35, 0.74, z]), t + z, false, 0.6, light);
                }
            }
        };
        let mid = SIDE as f32 / 2.0;
        // One wide round belongs to every sky over this island.
        for (i, (r, h, speed)) in [(27.0, 5.5, 0.030), (41.0, 1.0, -0.019)].into_iter().enumerate() {
            let a = t * speed + i as f32 * 2.4 + 0.6;
            let p = [mid + cos(a) * r, h + sin(t * 0.3 + i as f32) * 0.3, mid + sin(a) * r];
            let ahead = [-sin(a) * speed, cos(a) * speed];
            ship(p, atan2(-ahead[1], ahead[0]), i as u32);
        }
        for (n, b) in world.all().filter(|(_, b)| b.kind == Kind::Dock) {
            let side = b.around().find(|([x, y], _)| world.field(*x, *y).ground == Ground::Sky).map_or(0, |a| a.1);
            let [ox, oy] = World::neighbour(0, 0, side).map(|v| v as f32);
            let m = middle(b);
            let berth = [m[0] + ox * 2.7, 0.15, m[2] + oy * 2.7];
            const GLIDE: f32 = 18.0;
            let Some(visit) = b.visit else { continue };
            let since = (world.now - visit) as f32 / 1000.0;
            let (every, stay) = (trade::EVERY as f32 / 1000.0, trade::STAY as f32 / 1000.0);
            // 0 at the berth, 1 far away; comes from one side, leaves to the other.
            let (k, dir) = if since < stay { (0.0, 1.0) } else if since < stay + GLIDE { ((since - stay) / GLIDE, 1.0) } else if since > every - GLIDE { ((every - since) / GLIDE, -1.0) } else { continue };
            let along_edge = [-oy, ox];
            let far = k * k * 75.0 * dir;
            let p = [berth[0] + along_edge[0] * far + ox * k * 14.0, berth[1] + k * k * 14.0 + 0.05 * sin(t), berth[2] + along_edge[1] * far + oy * k * 14.0];
            ship(p, atan2(-along_edge[1], along_edge[0]), u32::from(n) + (visit / trade::EVERY) as u32);
        }
    }
}

/// How a machine feels, as a colour, and how lively it is.
fn tint(world: &World, n: u16, b: &Building) -> [f32; 4] {
    if !b.on {
        return [0.35, 0.40, 0.42, 0.1];
    }
    match goals::trouble(world, n) {
        None => [0.10, 1.0, 0.42, 1.0],
        Some((_, Some(_))) => [1.15, 0.62, 0.08, 0.45],
        Some(_) if b.runs() && b.kind != Kind::House => [0.65, 0.95, 0.15, 0.7],
        Some(_) => [1.2, 0.22, 0.10, 0.35],
    }
}

/// The place on a way from 0 to 1 and the direction there. Everybody keeps to
/// the right by `lane`.
fn along(way: &[[i32; 2]], k: f32, dir: f32, lane: f32) -> (V3, f32) {
    let last = way.len() - 1;
    let at = |k: f32| {
        let k = k.clamp(0.0, last as f32);
        let i = (k as usize).min(last.saturating_sub(1));
        let (a, b) = (way[i], way[(i + 1).min(last)]);
        let f = k - i as f32;
        [mix(a[0] as f32, b[0] as f32, f) + 0.5, mix(a[1] as f32, b[1] as f32, f) + 0.5]
    };
    let x = k.clamp(0.0, 1.0) * last as f32;
    let (a, b) = (at(x - 0.3), at(x + 0.3));
    let d = [(b[0] - a[0]) * dir, (b[1] - a[1]) * dir];
    let l = sqrt(d[0] * d[0] + d[1] * d[1]);
    let d = if l > 0.01 { [d[0] / l, d[1] / l] } else { [1.0, 0.0] };
    let p = at(x);
    ([p[0] - d[1] * lane, 0.024, p[1] + d[0] * lane], atan2(-d[1], d[0]))
}

fn frame(s: &mut Shape, [x, y]: [i32; 2], [w, h]: [i32; 2], paint: Paint) {
    let (x, y, w, h) = (x as f32, y as f32, w as f32, h as f32);
    s.paint(paint);
    for (px, pz, lx, lz) in [(x + w / 2.0, y, w, 0.06), (x + w / 2.0, y + h, w, 0.06), (x, y + h / 2.0, 0.06, h), (x + w, y + h / 2.0, 0.06, h)] {
        s.block([px, 0.02, pz], [lx + 0.06, 0.05, lz]);
    }
}

impl Sprites {
    fn count(&self) -> i32 {
        (self.0.len() / 9) as i32
    }
    fn card(&mut self, (right, up): (V3, V3), p: V3, size: f32, uv: [f32; 4], c: [f32; 4]) {
        let (r, u) = (scale(right, size / 2.0), scale(up, size / 2.0));
        let q = [(sub(sub(p, r), u), uv[0], uv[3]), (sub(add(p, r), u), uv[2], uv[3]), (add(add(p, r), u), uv[2], uv[1]), (add(sub(p, r), u), uv[0], uv[1])];
        for i in [0, 1, 2, 0, 2, 3] {
            let (p, a, b) = q[i];
            self.0.extend_from_slice(&[p[0], p[1], p[2], a, b, c[0], c[1], c[2], c[3]]);
        }
    }
    fn dot(&mut self, face: (V3, V3), p: V3, size: f32, c: [f32; 4]) {
        self.card(face, p, size, DOT, c);
    }
    /// One of the signs, always the same for the same number.
    fn sign(&mut self, face: (V3, V3), p: V3, size: f32, which: u32, c: [f32; 4]) {
        let (x, y) = ((which % 16) as f32 / 16.0, (which / 16 % 16) as f32 / 16.0);
        self.card(face, p, size, [x, y, x + 0.0547, y + 0.0547], c);
    }
    /// A plume that needs no memory: every puff follows from the time.
    fn puffs(&mut self, face: (V3, V3), from: V3, t: f32, dark: bool, size: f32, light: V3) {
        const COUNT: usize = 7;
        let tone = if dark { 0.30 } else { 0.92 };
        for i in 0..COUNT {
            let run = t * 0.28 + i as f32 / COUNT as f32;
            let age = fract(run);
            let h = hash(floor(run) as i32 as u32 ^ (i as u32) << 20 ^ (from[0] * 8.0) as u32);
            let (a, b) = (unit(h) - 0.5, unit(hash(h)) - 0.5);
            let p = [from[0] + (age * 1.3 + a * age * 0.5) * size, from[1] + age * 1.9 * size, from[2] + (age * 0.5 + b * age * 0.5) * size];
            let fade = (1.0 - age) * smooth(0.0, 0.12, age);
            let c = scale(light, tone);
            self.dot(face, p, (0.28 + 1.0 * age) * size, [c[0], c[1], c[2], fade * if dark { 0.55 } else { 0.42 }]);
        }
    }
}
