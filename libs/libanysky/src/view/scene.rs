//! Puts one picture together: sky, island, machines, people, vehicles, smoke
//! and what lies in front of all.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use super::camera::Camera;
use super::gl::{Blend, Gl};
use super::ground::{self, BELT_HEIGHT, CABLE_HEIGHT, PIPE_HEIGHT};
use super::letters::{self, Letters, WHITE};
use super::light::{Light, SUN};
use super::plates::{self, Plates, FLAT};
use super::shade::Shade;
use super::shaders::*;
use super::shape::{Paint, Shape, FLOATS};
use super::sprites::{Face, Sprites};
use super::{actors, buildings, loco, ship, skin, tractor, vehicles};
use crate::math::*;
use crate::rules::carts::{Trip, LOADING};
use crate::rules::island::{place, Ground, Top, CABLE, PIPE, SIDE};
use crate::rules::world::Building;
use crate::rules::{belts, goals, trade, Kind, World};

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
    /// Place and colour of its lamps.
    glows: Vec<(V3, V3)>,
}

/// What moves as a whole. Its body is built once, only wheels are built anew.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Craft {
    Ship(u32),
    Tractor,
    LargeEngine,
    SmallEngine,
    /// One field of track, for engines on show.
    Track,
}

impl Craft {
    fn shape(self, fine: bool) -> Shape {
        match self {
            Craft::Ship(look) => ship::airship(look, fine),
            Craft::Tractor => tractor::tractor(fine),
            Craft::LargeEngine => loco::large(fine),
            Craft::SmallEngine => loco::small(fine),
            Craft::Track => {
                let mut s = Shape { fine, ..Shape::default() };
                loco::track(&mut s, 1);
                s
            }
        }
    }
}

pub struct Painter {
    solid: u32,
    plain: u32,
    signal: u32,
    sky: u32,
    haze: u32,
    mask: u32,
    puff: u32,
    flat: u32,
    picture: u32,
    letters_page: u32,
    icons_page: u32,
    signs_page: u32,
    clouds_page: u32,
    skin_page: Option<u32>,
    puffs_page: u32,
    shade_page: Option<u32>,
    models: BTreeMap<(Kind, u8, u32), Mesh>,
    crafts: BTreeMap<Craft, Mesh>,
    /// Engines and ships put somewhere by hand: which, where, turned how far, way rolled.
    pub shown: Vec<(Craft, V3, f32, f32)>,
    wet: f32,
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
    simple: bool,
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
fn glowing(s: &Shape) -> Vec<(V3, V3)> {
    let mut seen: BTreeMap<[i32; 3], (V3, V3)> = BTreeMap::new();
    for t in s.v.chunks_exact(3 * FLOATS).filter(|t| t[9] > 1.7) {
        let c: V3 = core::array::from_fn(|k| (t[k] + t[FLOATS + k] + t[2 * FLOATS + k]) / 3.0);
        seen.entry(c.map(|v| floor(v * 2.2) as i32)).or_insert((c, [t[6], t[7], t[8]]));
    }
    seen.into_values().collect()
}

impl Painter {
    pub fn new(gl: &mut dyn Gl, letters: Letters) -> Painter {
        let page = letters::PAGE as i32;
        let icons = plates::ICON_PAGE as i32;
        let signs = letters::SIGN_PAGE as i32;
        Painter {
            solid: gl.program(WORKS_VS, WORKS_FS, SOLID),
            plain: gl.program(PLAIN_VS, PLAIN_FS, SOLID),
            signal: gl.program(SOLID_VS, SIGNAL_FS, SOLID),
            sky: gl.program(SKY_VS, SKY_FS, PLATE),
            haze: gl.program(SKY_VS, HAZE_FS, PLATE),
            mask: gl.program(SPRITE_VS, MASK_FS, SPRITE),
            puff: gl.program(SPRITE_VS, PUFF_FS, SPRITE),
            flat: gl.program(PLATE_VS, MASK_FS, PLATE),
            picture: gl.program(PLATE_VS, PICTURE_FS, PLATE),
            letters_page: gl.texture(None, [page; 2], &letters.pixels, false),
            icons_page: gl.texture(None, [icons; 2], &plates::icons(), false),
            signs_page: gl.texture(None, [signs; 2], &letters::signs(), true),
            clouds_page: gl.texture(None, [skin::CLOUDS as i32; 2], &skin::clouds(), true),
            puffs_page: gl.texture(None, [skin::PUFFS as i32; 2], &skin::puffs(), false),
            skin_page: None,
            shade_page: None, models: BTreeMap::new(), crafts: BTreeMap::new(), shown: Vec::new(), wet: 0.0, island: None, lines: None, seen: (u32::MAX, u32::MAX),
            phases: Vec::new(), moving: None, smoke: None, front: None, back: None, letters, simple: false,
        }
    }

    /// Letters for another size of the window.
    pub fn set_letters(&mut self, gl: &mut dyn Gl, letters: Letters) {
        gl.texture(Some(self.letters_page), [letters::PAGE as i32; 2], &letters.pixels, false);
        self.letters = letters;
    }

    /// Other shapes and another map of shadows belong to the plain light.
    pub fn set_simple(&mut self, simple: bool) {
        if self.simple != simple {
            self.simple = simple;
            self.seen = (u32::MAX, u32::MAX);
            self.models.clear();
            self.crafts.clear();
        }
    }

    fn load(gl: &mut dyn Gl, old: Option<u32>, s: &Shape) -> Mesh {
        Mesh { id: gl.mesh(old, &s.v, false), count: s.count(), glows: glowing(s) }
    }

    /// Whatever was built since the last picture.
    fn refresh(&mut self, gl: &mut dyn Gl, world: &World) {
        if self.skin_page.is_none() && !self.simple {
            self.skin_page = Some(gl.texture(None, [skin::WIDE as i32, skin::HIGH as i32], &skin::page(), false));
        }
        if self.seen.0 == world.changed {
            return;
        }
        let fine = !self.simple;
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
            self.models.entry(key).or_insert_with(|| Painter::load(gl, None, &buildings::model(key.0, key.1, key.2, fine)));
        }
        let lines = ground::lines(world, fine);
        self.lines = Some(Painter::load(gl, self.lines.as_ref().map(|m| m.id), &lines));
        if self.seen.1 != stand || self.island.is_none() {
            let island = ground::island(world, fine);
            self.island = Some(Painter::load(gl, self.island.as_ref().map(|m| m.id), &island));
            let mut shade = Shade::new(self.simple);
            shade.cast(&island, [0.0; 2], [1.0, 0.0], SUN);
            let mut known: BTreeMap<(Kind, u8, u32), Shape> = BTreeMap::new();
            for (_, b) in world.all() {
                let key = (b.kind, b.level, look_of(b));
                let model = known.entry(key).or_insert_with(|| buildings::model(key.0, key.1, key.2, fine));
                let m = middle(b);
                shade.cast(model, [m[0], m[2]], quarter(b.turn), SUN);
                shade.stand([b.x, b.y], b.size());
            }
            shade.cast(&lines, [0.0; 2], [1.0, 0.0], SUN);
            self.shade_page = Some(gl.texture(self.shade_page, [shade.side as i32; 2], &shade.finish(), false));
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

        let light = Light::now(world, self.simple);
        let (sun_color, sky, fog, top, night) = (light.sun, light.sky, light.fog, light.top, light.night);
        let steam = light.steam(self.simple);
        // Stones dry slower than the rain ends.
        let goal = smooth(0.05, 0.5, light.rain);
        self.wet += (goal - self.wet) * if dt <= 0.0 { 1.0 } else { (dt * if goal > self.wet { 0.5 } else { 0.05 }).min(1.0) };

        gl.begin(cam.size[0] as i32, cam.size[1] as i32);
        if !self.simple {
            self.sky(gl, cam, [top, fog, sun_color], t, if signs { 1.0 } else { 0.0 });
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
            if !self.simple {
                for (unit, name, page) in [(1, "uSkin", self.skin_page.unwrap_or(self.signs_page)), (2, "uCloud", self.clouds_page), (3, "uSigns", self.signs_page)] {
                    gl.bind(unit, page);
                    gl.set(program, name, &[unit as f32]);
                }
                gl.set(program, "uTop", &top);
                gl.set(program, "uWet", &[self.wet]);
                gl.set(program, "uTime", &[t]);
                // Texels of a surface below one pixel, one field away.
                gl.set(program, "uFine", &[105.0 / cam.size[1]]);
            }
        }
        let still = [0.0, 0.0, 0.0, 1.0];
        gl.set(program, "uPlace", &still);
        gl.set(program, "uTurn", &[1.0, 0.0]);
        const CALM: [f32; 4] = [0.05, 0.55, 0.25, 0.25];
        for mesh in [&self.island, &self.lines].into_iter().flatten() {
            gl.set(program, "uTint", &CALM);
            gl.draw(program, mesh.id, 0, mesh.count);
        }
        let mut glows: Vec<(V3, V3, f32)> = Vec::new();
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
                    glows.extend(mesh.glows.iter().map(|(g, color)| ([g[0] * c - g[2] * s + m[0], g[1], g[0] * s + g[2] * c + m[2]], *color, bright)));
                }
            }
            gl.draw(program, mesh.id, 0, mesh.count);
        }

        let mut s = Shape { far: self.simple || cam.far > 24.0, ..Shape::default() };
        let mut below = Sprites::default();
        let mut smoke = Sprites::default();
        let mut crafts: Vec<(Craft, V3, f32)> = Vec::new();
        let mut signals = Sprites::default();
        let right = normalize(cross(sub(cam.at, eye), [0.0, 1.0, 0.0]));
        let up = cross(right, normalize(sub(cam.at, eye)));
        let face = (right, up);
        if !signs && !self.simple {
            smoke.banks(face, eye, SIDE as f32 / 2.0, t, scale(light.steam(false), 0.80));
        }
        for (n, b) in world.all() {
            let phase = self.phases[n as usize];
            let light = if b.runs() { 1.0 } else { 0.0 };
            let m = mul(&moved(middle(b)), &quarter_matrix(b.turn));
            s.within(m, |s| buildings::moving(s, b.kind, b.level, phase, b.progress(world.now), light));
            let warm = b.runs() && (b.kind != Kind::House || b.people > 0);
            if warm && !signs && !self.simple {
                for (v, dark) in buildings::vents(b.kind, b.level) {
                    let k = if b.kind == Kind::House { 0.55 } else { 1.0 };
                    smoke.puffs(face, point(&m, *v), t + f32::from(n) * 0.37, *dark, k, steam);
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
        self.traffic(world, &mut s, [&mut smoke, &mut signals, &mut below], &mut crafts, face, t, signs, night, steam);
        self.ships(world, &mut s, &mut smoke, &mut crafts, face, t, signs, steam);
        self.show(&mut s, &mut smoke, &mut below, &mut crafts, face, t, signs, steam);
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
        for (craft, at, turn) in crafts {
            let fine = !self.simple;
            let mesh = self.crafts.entry(craft).or_insert_with(|| Painter::load(gl, None, &craft.shape(fine)));
            let (c, s) = (cos(turn), -sin(turn));
            gl.set(program, "uPlace", &[at[0], at[1], at[2], 1.0]);
            gl.set(program, "uTurn", &[c, s]);
            gl.draw(program, mesh.id, 0, mesh.count);
            if fine && !signs {
                glows.extend(mesh.glows.iter().map(|(g, color)| ([g[0] * c - g[2] * s + at[0], g[1] + at[1], g[0] * s + g[2] * c + at[2]], *color, 1.0)));
            }
        }

        if let Some((kind, g)) = ghost.and_then(|g| Some((g.kind?, g))) {
            // The building to come, as light.
            let (key, fine) = ((kind, 1, 0), !self.simple);
            let mesh = self.models.entry(key).or_insert_with(|| Painter::load(gl, None, &buildings::model(kind, 1, 0, fine)));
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

        // In front of it all: shadows, smoke, light, rain, signs, one after the other.
        let mut shine = Sprites::default();
        let mut drops = Sprites::default();
        if !signs {
            let warm = 0.18 + 0.82 * smooth(0.25, 0.8, night);
            if let Some(lines) = self.lines.as_ref().filter(|_| !self.simple) {
                glows.extend(lines.glows.iter().map(|(g, c)| (*g, *c, 1.0)));
            }
            for (g, c, k) in glows.into_iter().filter(|g| g.2 * warm > 0.05) {
                // A little nearer to the eye, or the wall cuts through it.
                let near = add(g, scale(normalize(sub(eye, g)), 0.25));
                shine.dot(face, near, 0.34, [c[0], c[1], c[2], 0.34 * k * warm]);
                shine.dot(face, near, 1.15, [c[0], c[1] * 0.9, c[2] * 0.8, 0.20 * k * warm]);
            }
            if !self.simple && light.rain > 0.02 {
                drops.rain(face, eye, cam.at, cam.far, t, light.rain);
                signals.runes(face, eye, cam.at, cam.far, t, light.rain);
            }
        }
        for (sprites, program, page, blend) in [(&below, self.mask, self.letters_page, Blend::Over), (&smoke, self.puff, self.puffs_page, Blend::Over), (&shine, self.mask, self.letters_page, Blend::Glow), (&drops, self.mask, self.letters_page, Blend::Over), (&signals, self.mask, self.signs_page, Blend::Glow)] {
            if sprites.count() == 0 {
                continue;
            }
            let id = gl.mesh(self.smoke, &sprites.0, true);
            self.smoke = Some(id);
            gl.bind(0, page);
            gl.set(program, "uView", &view);
            gl.set(program, "uMask", &[0.0]);
            gl.state(blend, true, false, false);
            gl.draw(program, id, 0, sprites.count());
        }
        if !self.simple {
            self.corners(gl);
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

    fn sky(&mut self, gl: &mut dyn Gl, cam: &Camera, [top, fog, sun]: [V3; 3], t: f32, signal: f32) {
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
        gl.set(p, "uSignal", &[signal]);
        gl.draw(p, id, 0, 6);
    }

    /// The picture gets darker towards its corners.
    fn corners(&mut self, gl: &mut dyn Gl) {
        const N: usize = 24;
        let mut v = Vec::with_capacity(N * 9 * 8);
        let at = |i: usize, r: f32, dark: f32| { let a = i as f32 * TAU / N as f32; [cos(a) * r, sin(a) * r, WHITE[0], WHITE[1], 0.0, 0.015, 0.015, dark] };
        for i in 0..N {
            for (k, r, d) in [(i, 0.75, 0.0), (i + 1, 0.75, 0.0), (i + 1, 1.5, 0.62), (i, 0.75, 0.0), (i + 1, 1.5, 0.62), (i, 1.5, 0.62)] {
                v.extend_from_slice(&at(k, r, d));
            }
        }
        let id = gl.mesh(self.back, &v, true);
        self.back = Some(id);
        gl.state(Blend::Over, false, false, false);
        gl.bind(0, self.letters_page);
        gl.set(self.flat, "uMask", &[0.0]);
        gl.draw(self.flat, id, 0, (v.len() / 8) as i32);
    }

    /// Engines and ships that were put somewhere by hand.
    #[allow(clippy::too_many_arguments)]
    fn show(&self, s: &mut Shape, smoke: &mut Sprites, below: &mut Sprites, crafts: &mut Vec<(Craft, V3, f32)>, face: Face, t: f32, signs: bool, steam: V3) {
        for (craft, at, turn, roll) in &self.shown {
            crafts.push((*craft, *at, *turn));
            let m = mul(&moved(*at), &turned(1, *turn));
            let vents: &[(V3, bool, f32)] = match craft {
                Craft::LargeEngine => &loco::LARGE_VENTS,
                Craft::SmallEngine => &loco::SMALL_VENTS,
                Craft::Tractor => &[([0.50, 0.70, 0.0], true, 0.35), ([0.32, 0.52, 0.03], false, 0.22)],
                _ => &[],
            };
            s.within(m, |s| match craft {
                Craft::LargeEngine => loco::large_moving(s, *roll),
                Craft::SmallEngine => loco::small_moving(s, *roll),
                Craft::Tractor => tractor::moving(s, None, *roll),
                Craft::Ship(_) => ship::propellers(s, t),
                Craft::Track => {}
            });
            if !signs && !self.simple {
                if matches!(craft, Craft::LargeEngine | Craft::SmallEngine | Craft::Tractor) {
                    below.below(*at, *turn, if *craft == Craft::LargeEngine { [4.4, 1.0] } else { [1.8, 0.9] }, 0.75);
                }
                for (v, dark, k) in vents {
                    smoke.puffs(face, point(&m, *v), t + v[0], *dark, *k, steam);
                }
            }
        }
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

    fn goods_on_belts(&self, world: &World, s: &mut Shape, signals: &mut Sprites, face: Face, signs: bool) {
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
    fn currents(&self, world: &World, signals: &mut Sprites, face: Face, t: f32) {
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
    fn traffic(&self, world: &World, s: &mut Shape, [smoke, signals, below]: [&mut Sprites; 3], crafts: &mut Vec<(Craft, V3, f32)>, face: Face, t: f32, signs: bool, night: f32, light: V3) {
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
                if c == 1 {
                    crafts.push((Craft::Tractor, at, turn));
                    s.within(m, |s| tractor::moving(s, load, roll));
                    below.below(at, turn, [1.7, 0.7], 0.7);
                } else {
                    s.within(m, |s| vehicles::cart(s, load, roll));
                    below.below(at, turn, [0.95, 0.5], 0.65);
                }
                if signs {
                    if let Some(good) = load {
                        for k in 0..4 {
                            signals.sign(face, [at[0], 0.55 + k as f32 * 0.26, at[2]], 0.28, good as u32 * 31 + k, [0.45, 1.0, 0.6, 1.0 - k as f32 * 0.22]);
                        }
                    }
                } else if !self.simple {
                    let pipe = point(&m, if c == 1 { [0.50, 0.70, 0.0] } else { [0.28, 0.48, 0.0] });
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
            below.below(p, turn, [1.2, 0.6], 0.7);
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
                if !self.simple {
                    below.below(p, 0.0, [0.26, 0.26], 0.6);
                }
                s.within(mul(&moved(p), &turned(1, turn)), |s| actors::person(s, house.level, h, step));
                if signs {
                    let need = house.content.count_ones() < crate::rules::people::needs(house.level).len() as u32;
                    signals.sign(face, [p[0], 0.58, p[2]], 0.2, h, if need { [1.0, 0.62, 0.12, 1.0] } else { [0.6, 1.0, 0.7, 0.9] });
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn ships(&self, world: &World, s: &mut Shape, smoke: &mut Sprites, crafts: &mut Vec<(Craft, V3, f32)>, face: Face, t: f32, signs: bool, light: V3) {
        let mut ship = |p: V3, turn: f32, look: u32| {
            let m = mul(&moved(p), &turned(1, turn));
            crafts.push((Craft::Ship(look % 4), p, turn));
            s.within(m, |s| ship::propellers(s, t));
            if !signs && !self.simple {
                smoke.puffs(face, point(&m, [-0.25, 0.88, 0.0]), t, true, 0.45, light);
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
