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
use super::{buildings, dress, loco, rail, ship, skin, tractor, vehicles};
use crate::math::*;
use crate::rules::island::{place, Ground, Top, CABLE, PIPE, SIDE};
use crate::rules::world::Building;
use crate::rules::{belts, goals, Kind, World};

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
    /// Corners of everything but clear glass, and of the glass behind them.
    count: i32,
    clear: i32,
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
    /// The parts of trains in the game, a little smaller.
    Engine,
    Tender,
    Tram,
    /// 0 open, 1 a tank.
    Wagon(u8),
}

impl Craft {
    fn shape(self, fine: bool) -> Shape {
        match self {
            Craft::Ship(look) => ship::airship(look, fine),
            Craft::Tractor => tractor::tractor(fine),
            Craft::LargeEngine => loco::large(fine),
            Craft::SmallEngine => loco::small(fine),
            Craft::Engine | Craft::Tender | Craft::Tram => rail::shape(self, fine),
            Craft::Wagon(kind) => rail::wagon(kind, fine),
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
    dress_page: u32,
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
    pub(super) simple: bool,
}

fn look_of(b: &Building) -> u32 {
    let h = hash2(b.x, b.y, 11);
    match (b.kind, b.level) {
        (Kind::House, 1) => h % 3,
        (Kind::House, _) => h % 4,
        _ => 0,
    }
}
pub(super) fn middle(b: &Building) -> V3 {
    let [w, h] = b.size();
    [b.x as f32 + w as f32 / 2.0, 0.0, b.y as f32 + h as f32 / 2.0]
}
/// Cosine and sine of a quarter turn, as the shaders use them.
fn quarter(turn: u8) -> [f32; 2] {
    [[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [0.0, -1.0]][turn as usize % 4]
}
pub(super) fn quarter_matrix(turn: u8) -> M4 {
    turned(1, -f32::from(turn % 4) * PI / 2.0)
}

/// Lamps, windows and fires, one point for each little neighbourhood.
fn glowing(s: &Shape) -> Vec<(V3, V3)> {
    let mut seen: BTreeMap<[i32; 3], (V3, V3)> = BTreeMap::new();
    for t in s.v.chunks_exact(3 * FLOATS).filter(|t| t[9] > 1.7 && t[9] < 3.0) {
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
            dress_page: gl.texture(None, [dress::PAGE as i32; 2], &dress::page(letters.scale), false),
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
        gl.texture(Some(self.dress_page), [dress::PAGE as i32; 2], &dress::page(letters.scale), false);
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

    fn load(gl: &mut dyn Gl, old: Option<u32>, mut s: Shape) -> Mesh {
        if !s.fine {
            s.no_glass();
        }
        let count = s.sort_glass();
        Mesh { id: gl.mesh(old, &s.v, false), count, clear: s.count() - count, glows: glowing(&s) }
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
            self.models.entry(key).or_insert_with(|| Painter::load(gl, None, buildings::model(key.0, key.1, key.2, fine)));
        }
        let lines = ground::lines(world, fine);
                if self.seen.1 != stand || self.island.is_none() {
            let island = ground::island(world, fine);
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
            self.island = Some(Painter::load(gl, self.island.as_ref().map(|m| m.id), island));
            self.shade_page = Some(gl.texture(self.shade_page, [shade.side as i32; 2], &shade.finish(), false));
        }
        self.lines = Some(Painter::load(gl, self.lines.as_ref().map(|m| m.id), lines));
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
        // Clear glass is drawn later: which mesh, where and turned how.
        let mut panes: Vec<(u32, i32, i32, V3, [f32; 2])> = Vec::new();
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
            if mesh.clear > 0 {
                panes.push((mesh.id, mesh.count, mesh.clear, m, [c, s]));
            }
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
            if b.kind == Kind::Station {
                let busy = world.line_of(n).and_then(|l| world.train(l.train?)).is_some_and(|t| t.stands && t.shunts == 0 && t.to == n);
                s.within(m, |s| rail::crane(s, t, if busy { 1.0 } else { 0.0 }));
            }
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
        self.trains(world, &mut s, [&mut smoke, &mut signals, &mut below], &mut crafts, face, t, signs, steam);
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
            let mesh = self.crafts.entry(craft).or_insert_with(|| Painter::load(gl, None, craft.shape(fine)));
            let (c, s) = (cos(turn), -sin(turn));
            gl.set(program, "uPlace", &[at[0], at[1], at[2], 1.0]);
            gl.set(program, "uTurn", &[c, s]);
            gl.draw(program, mesh.id, 0, mesh.count);
            if mesh.clear > 0 {
                panes.push((mesh.id, mesh.count, mesh.clear, at, [c, s]));
            }
            if fine && !signs {
                glows.extend(mesh.glows.iter().map(|(g, color)| ([g[0] * c - g[2] * s + at[0], g[1] + at[1], g[0] * s + g[2] * c + at[2]], *color, 1.0)));
            }
        }

        if !panes.is_empty() {
            // The farthest first, each one covers those behind it.
            let far = |p: V3| dot(sub(p, eye), sub(p, eye));
            panes.sort_by(|a, b| far(b.3).total_cmp(&far(a.3)));
            gl.state(if signs { Blend::Glow } else { Blend::Over }, true, false, true);
            for (id, first, count, at, turn) in panes {
                gl.set(program, "uPlace", &[at[0], at[1], at[2], 1.0]);
                gl.set(program, "uTurn", &turn);
                gl.draw(program, id, first, count);
            }
        }

        if let Some((kind, g)) = ghost.and_then(|g| Some((g.kind?, g))) {
            // The building to come, as light.
            let (key, fine) = ((kind, 1, 0), !self.simple);
            let mesh = self.models.entry(key).or_insert_with(|| Painter::load(gl, None, buildings::model(kind, 1, 0, fine)));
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

    fn front(&mut self, gl: &mut dyn Gl, front: &Plates) {
        let id = gl.mesh(self.front, &front.v, true);
        self.front = Some(id);
        gl.state(Blend::Over, false, false, false);
        let mut first = 0;
        for (page, count) in &front.runs {
            let (program, texture) = match page { 0 => (self.flat, self.letters_page), 1 => (self.picture, self.icons_page), _ => (self.picture, self.dress_page) };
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

fn frame(s: &mut Shape, [x, y]: [i32; 2], [w, h]: [i32; 2], paint: Paint) {
    let (x, y, w, h) = (x as f32, y as f32, w as f32, h as f32);
    s.paint(paint);
    for (px, pz, lx, lz) in [(x + w / 2.0, y, w, 0.06), (x + w / 2.0, y + h, w, 0.06), (x, y + h / 2.0, 0.06, h), (x + w, y + h / 2.0, 0.06, h)] {
        s.block([px, 0.02, pz], [lx + 0.06, 0.05, lz]);
    }
}
