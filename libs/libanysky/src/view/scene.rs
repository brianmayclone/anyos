//! Puts one picture together: sky, island, machines, people, vehicles, smoke
//! and what lies in front of all.

use alloc::boxed::Box;
use alloc::vec::Vec;

use super::camera::Camera;
use super::gl::{Blend, Gl};
use super::ground::{BELT_HEIGHT, CABLE_HEIGHT, PIPE_HEIGHT};
use super::letters::{self, Letters, WHITE};
use super::light::{Light, SUN};
use super::models::{self, Looker, Models};
use super::parts::Parts;
use super::plates::{self, Plates, FLAT};
use super::shaders::*;
use super::shape::{Detail, Paint, Shape, THRIFT};
use super::sign::{self, Sign};
use super::sprites::{Face, Sprites};
use super::street::Street;
use super::traffic::TRUCK;
use super::{actors, bodies, buildings, bus, diggers, ground, heart, leisure, links, loco, rail, reactor, ship, skin, springs, tractor, vehicles, yards};
use crate::math::*;
use crate::rules::island::{place, Top, BURIED, CABLE, HIGH, LEGACY, MEDIUM, PIPE, PYLON, SIDE, STATION, VOLTAGE};
use crate::rules::land::high;
use crate::rules::sites::Site;
use crate::rules::world::Building;
use crate::rules::{belts, goals, weather, Kind, World};

/// What the player is about to build.
pub struct Ghost {
    pub kind: Option<Kind>,
    pub at: [i32; 2],
    pub size: [i32; 2],
    pub turn: u8,
    /// The height of its floor.
    pub level: u8,
    pub fits: bool,
    /// Bars of light that show what is about to happen.
    pub marks: Vec<(V3, V3, Paint)>,
}

/// What moves as a whole. Its body is built once, only wheels are built anew.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Craft {
    /// See `ship::look`.
    Ship(u32),
    Omnibus,
    /// Small machines, what turns at them is in `vehicles`.
    Cart,
    Roller,
    Drone,
    /// A building below a crane ship.
    Hung(Kind, u8),
    Tractor,
    /// The same on the road, smaller.
    Truck,
    LargeEngine,
    SmallEngine,
    /// One field of track, for engines on show.
    Track,
    /// Eight people of this level in a row, for show too.
    People(u8),
    /// One person at each kind of work.
    Deeds,
    /// The parts of trains in the game, a little smaller.
    Engine,
    Tender,
    Tram,
    /// 0 open, 1 a tank.
    Wagon(u8),
    /// An airship on the slip, so many parts of 24 are done. Above them, from
    /// bit 8 on, is its look.
    Slip(u32),
    Rocket,
    /// The ship that goes far away.
    Farship,
}

impl Craft {
    /// On wheels, so it leans on a slope.
    fn drives(self) -> bool {
        matches!(self, Craft::Omnibus | Craft::Tractor | Craft::Truck | Craft::Engine | Craft::Tender | Craft::Tram | Craft::Wagon(_))
    }
    pub(super) fn shape(self, how: Detail) -> Shape {
        match self {
            Craft::Ship(look) => ship::airship(look, how),
            Craft::Slip(n) => ship::airship(n >> 8, how),
            Craft::Omnibus => bus::omnibus(how),
            Craft::Cart => bodies::cart(how),
            Craft::Roller => bodies::roller(how),
            Craft::Drone => bodies::drone(how),
            Craft::Hung(kind, level) => buildings::model(kind, level, 0, how),
            Craft::Rocket | Craft::Farship => {
                let mut s = Shape::new(how);
                super::works::rocket(&mut s, self == Craft::Farship);
                s
            }
            Craft::Tractor | Craft::Truck => tractor::tractor(how),
            Craft::LargeEngine => loco::large(how),
            Craft::SmallEngine => loco::small(how),
            Craft::Engine | Craft::Tender | Craft::Tram => rail::shape(self, how),
            Craft::Wagon(kind) => rail::wagon(kind, how),
            Craft::People(level) => {
                let mut s = Shape::new(how);
                for i in 0..8 {
                    s.within(moved([0.0, 0.0, i as f32 * 0.26 - 0.91]), |s| actors::person(s, level, i * 977 + 5, if i % 3 == 2 { 1.0 } else { 0.0 }));
                }
                s
            }
            Craft::Deeds => {
                use super::motion::{Age, Deed::*, Pose};
                let mut s = Shape::new(how);
                let all = [(Free, 1.3, Age::Grown), (Free, 2.9, Age::Child), (Free, 2.0, Age::Old), (Talk, 0.0, Age::Grown), (Listen, 0.0, Age::Grown), (Look, 0.0, Age::Grown), (Hoe, 0.0, Age::Grown), (Sow, 1.0, Age::Grown), (Mow, 0.0, Age::Grown), (Sweep, 0.0, Age::Grown), (Sit(1.0), 0.0, Age::Grown), (Drink, 0.0, Age::Grown), (Rest(true), 0.0, Age::Grown), (Shoulder(false), 4.0, Age::Grown)];
                for (i, (deed, step, age)) in all.into_iter().enumerate() {
                    let place = mul(&moved([0.0, 0.0, i as f32 * 0.32 - 2.08]), &turned(1, 0.5));
                    s.within(place, |s| actors::act(s, 1 + i as u8 % 2, i as u32 * 977 + 5, &Pose { deed, step, time: 3.7 + i as f32, age, lantern: i < 4 }));
                }
                s
            }
            Craft::Track => {
                let mut s = Shape::new(how);
                loco::track(&mut s, 1);
                s
            }
        }
    }
}

pub struct Painter {
    solid: u32,
    plain: u32,
    swift: u32,
    swift_sky: u32,
    signal: u32,
    sky: u32,
    haze: u32,
    mask: u32,
    puff: u32,
    dots: u32,
    picture: u32,
    plate_page: u32,
    chart_page: Option<u32>,
    icons: Vec<u8>,
    signs_page: u32,
    clouds_page: Option<u32>,
    skin_page: Option<u32>,
    puffs_page: u32,
    shade_page: Option<u32>,
    /// Shadows and clouds for the swift way without a graphics card.
    grey_page: Option<u32>,
    swift_clouds: Option<u32>,
    models: Models,
    /// Engines and ships put somewhere by hand: which, where, turned how far, way rolled.
    pub shown: Vec<(Craft, V3, f32, f32)>,
    /// The ship the camera follows to another isle.
    pub passage: Option<super::voyage::Passage>,
    /// In signal view, keep only dim outlines for things running normally.
    pub hide_green: bool,
    wet: f32,
    /// Time each machine has been running, for its wheels.
    phases: Vec<f32>,
    moving: Option<u32>,
    /// The corners of the last picture, whose room is used again, and the parts
    /// they were put together from.
    corners: Vec<f32>,
    parts: Option<Box<Parts>>,
    smoke: Option<u32>,
    reader: Option<super::reader::Machine>,
    front: Option<u32>,
    back: Option<u32>,
    /// The name of the game before everything, where and at which time.
    pub sign_at: Option<(plates::Area, f32)>,
    sign: Sign,
    /// Who drives and walks on the roads.
    pub street: Street,
    fleet: diggers::Fleet,
    vans: super::waste::Vans,
    sweepers: super::council::Sweepers,
    healers: super::care::Healers,
    watchmen: super::watch::Watchmen,
    pub letters: Letters,
    /// Fewer people, no smoke and plain light, for computers without a graphics card.
    pub(super) simple: bool,
}

/// No building or vehicle is larger, counted from its middle.
pub(super) const REACH: f32 = 4.6;

pub(super) fn look_of(b: &Building) -> u32 {
    let h = hash2(b.x, b.y, 11);
    match (b.kind, b.level) {
        (Kind::House, 1) => h % 3,
        (Kind::House, _) => h % 4,
        (Kind::Fusion, _) if b.small => buildings::SMALL,
        _ => 0,
    }
}
/// The middle of a building on the map, without its height.
pub(super) fn centre(b: &Building) -> V3 {
    let [w, h] = b.size();
    [b.x as f32 + w as f32 / 2.0, 0.0, b.y as f32 + h as f32 / 2.0]
}
pub(super) fn middle(world: &World, b: &Building) -> V3 {
    let [w, h] = b.size();
    [b.x as f32 + w as f32 / 2.0, high(world.floor(b)), b.y as f32 + h as f32 / 2.0]
}
/// How much the ground goes up along something that stands here, over so many
/// fields ahead and back.
pub(super) fn lean(world: &World, at: V3, turn: f32, half: f32) -> f32 {
    let d = [cos(turn) * half, -sin(turn) * half];
    if links::on_lift(world, at) {
        return 0.0;
    }
    (world.surface(at[0] + d[0], at[1], at[2] + d[1]) - world.surface(at[0] - d[0], at[1], at[2] - d[1])) / (2.0 * half)
}
/// Put on wheels: on the ground, turned and leaning with it.
pub(super) fn upon(world: &World, at: V3, turn: f32, half: f32) -> M4 {
    let mut m = mul(&moved(at), &turned(1, turn));
    m[1] += lean(world, at, turn, half);
    m
}
/// Cosine and sine of a quarter turn, as the shaders use them.
pub(super) fn quarter(turn: u8) -> [f32; 2] {
    [[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [0.0, -1.0]][turn as usize % 4]
}
pub(super) fn quarter_matrix(turn: u8) -> M4 {
    turned(1, -f32::from(turn % 4) * PI / 2.0)
}

impl Painter {
    pub fn new(gl: &mut dyn Gl, mut letters: Letters) -> Painter {
        let icons = plates::icons();
        let signs = letters::SIGN_PAGE as i32;
        Painter {
            hide_green: false,
            solid: gl.program(WORKS_VS, WORKS_FS, SOLID),
            plain: gl.program(PLAIN_VS, PLAIN_FS, SOLID),
            swift: gl.program(SWIFT_VS, SWIFT_FS, SOLID),
            swift_sky: gl.program(SWIFT_SKY_VS, SWIFT_FS, PLATE),
            signal: gl.program(SOLID_VS, SIGNAL_FS, SOLID),
            sky: gl.program(SKY_VS, SKY_FS, PLATE),
            haze: gl.program(SKY_VS, HAZE_FS, PLATE),
            mask: gl.program(SPRITE_VS, MASK_FS, SPRITE),
            puff: gl.program(SPRITE_VS, PUFF_FS, SPRITE),
            dots: gl.program(SPRITE_VS, PICTURE_FS, SPRITE),
            picture: gl.program(PLATE_VS, PICTURE_FS, PLATE),
            chart_page: None,
            plate_page: gl.texture(None, plates::ATLAS, &plates::atlas(&mut letters, &icons), false),
            icons,
            signs_page: gl.texture(None, [signs; 2], &letters::signs(), true),
            clouds_page: None,
            puffs_page: gl.texture(None, [skin::PUFFS as i32; 2], &skin::puffs(), false),
            skin_page: None,
            shade_page: None, grey_page: None, swift_clouds: None, models: Models::new(false), shown: Vec::new(), passage: None, wet: 0.0,
            phases: Vec::new(), moving: None, corners: Vec::new(), parts: Some(Box::default()), smoke: None, reader: None, front: None, back: None, sign_at: None, sign: Sign::default(), street: Street::default(), fleet: Default::default(), vans: Default::default(), sweepers: Default::default(), healers: Default::default(), watchmen: Default::default(), letters, simple: false,
        }
    }

    /// Letters for another size of the window.
    pub fn set_letters(&mut self, gl: &mut dyn Gl, mut letters: Letters) {
        gl.texture(Some(self.plate_page), plates::ATLAS, &plates::atlas(&mut letters, &self.icons), false);
        self.letters = letters;
    }

    /// Other shapes and another map of shadows belong to the plain light.
    pub fn set_simple(&mut self, simple: bool) {
        if self.simple != simple {
            self.simple = simple;
            self.models = Models::new(simple);
        }
    }

    /// The simple sky also uses the full cloud texture at the horizon.
    fn cloud_page(&mut self, gl: &mut dyn Gl) -> u32 {
        if let Some(page) = self.clouds_page {
            if !self.simple || self.swift_clouds.is_some() {
                return page;
            }
        }
        let clouds = skin::clouds();
        if self.simple {
            let swift = skin::swift_clouds(&clouds);
            self.swift_clouds = Some(gl.texture(None, [skin::SWIFT_CLOUDS as i32; 2], &swift, true));
        }
        *self.clouds_page.get_or_insert_with(|| gl.texture(None, [skin::CLOUDS as i32; 2], &clouds, true))
    }

    /// Whatever was built since the last picture.
    fn refresh(&mut self, gl: &mut dyn Gl, world: &World) {
        if self.skin_page.is_none() && !self.simple {
            self.skin_page = Some(models::skins(gl));
        }
        let Some(part) = self.models.refresh(gl, world) else { return };
        let Some(shade) = &self.models.shade else { return };
        let load = |gl: &mut dyn Gl, page: &mut Option<u32>, pixels: Vec<u8>| match *page {
            Some(page) if part != shade.whole() => gl.patch(page, part.lo.map(|v| v as i32), part.size().map(|v| v as i32), &pixels),
            old => *page = Some(gl.texture(old, [shade.side as i32; 2], &pixels, false)),
        };
        if self.simple {
            load(gl, &mut self.grey_page, shade.grey(part));
        }
        load(gl, &mut self.shade_page, shade.picture(part));
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, gl: &mut dyn Gl, world: &World, cam: &Camera, dt: f32, signal: f32, chosen: Option<u16>, marked: &[u16], ghost: Option<&Ghost>, front: &Plates) {
        if front.reader.is_some() {
            gl.begin(cam.size[0] as i32,cam.size[1] as i32);
            self.front(gl,front);
            return;
        }
        let clouds = self.cloud_page(gl);
        self.refresh(gl, world);
        self.models.begin();
        let by = Looker::new(cam, self.simple);
        let t = (world.now % 3_600_000) as f32 / 1000.0;
        self.phases.resize(world.buildings.len(), 0.0);
        for (n, b) in world.all() {
            if world.running(b) {
                let speed = if b.kind.spec().recipe.is_some() || b.kind == Kind::Wind { f32::from(b.rate) / 1000.0 } else { 1.0 };
                self.phases[n as usize] += dt * speed;
            }
        }
        let signs = signal > 0.5;
        let filtered = signs && self.hide_green;
        let view = cam.view();
        let eye = cam.eye();

        let light = Light::now(world, self.simple);
        let (sun_color, sky, fog, top, night) = (light.sun, light.sky, light.fog, light.top, light.night);
        let steam = light.steam(self.simple);
        // Stones dry slower than the rain ends.
        let goal = smooth(0.05, 0.5, light.rain);
        self.wet += (goal - self.wet) * if dt <= 0.0 { 1.0 } else { (dt * if goal > self.wet { 0.5 } else { 0.05 }).min(1.0) };

        gl.begin(cam.size[0] as i32, cam.size[1] as i32);
        // Close by the single pixels of the swift shadows would show.
        let swift = self.simple && !signs && cam.far > 12.0;
        let program = if signs { self.signal } else if swift { self.swift } else if self.simple { self.plain } else { self.solid };
        gl.state(Blend::Off, true, true, true);
        gl.set(program, "uView", &view);
        gl.set(program, "uEye", &eye);
        if signs {
            gl.bind(0, self.signs_page);
            gl.set(program, "uSigns", &[0.0]);
            gl.set(program, "uTime", &[t % 600.0]);
            gl.set(program, "uLie", &[1.0]);
        } else {
            let page = if swift { self.grey_page } else { self.shade_page };
            gl.bind(0, page.unwrap_or(self.signs_page));
            gl.set(program, if swift { "uPicture" } else { "uShade" }, &[0.0]);
            gl.set(program, "uLie", &[1.0]);
            gl.set(program, "uSun", &normalize(SUN));
            gl.set(program, "uSunColor", &sun_color);
            gl.set(program, "uSky", &sky);
            gl.set(program, "uFog", &fog);
            gl.set(program, "uNight", &[smooth(0.25, 0.8, night)]);
            gl.set(program, "uDim", &[1.0]);
            if !self.simple {
                for (unit, name, page) in [(1, "uSkin", self.skin_page.unwrap_or(self.signs_page)), (2, "uCloud", clouds), (3, "uSigns", self.signs_page)] {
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
        gl.set(program, "uRise", &[0.0]);
        const CALM: [f32; 4] = [0.05, 0.55, 0.25, 0.25];
        gl.set(program, "uTint", if filtered { &OUTLINE } else { &CALM });
        let mut glows: Vec<(V3, V3, f32)> = Vec::new();
        let simple = self.simple;
        // Instruments in sight: where, which, how large and what they show.
        let mut dials: Vec<(super::shape::Mounted, f32)> = Vec::new();
        self.models.ground(gl, world, &by, |gl, mesh| {
            dials.extend(mesh.dials.iter().map(|d| (*d, super::dials::terminal(world, floor(d.0[12]) as i32, floor(d.0[14]) as i32))));
            gl.draw(program, mesh.id, 0, mesh.count);
            if !simple && !signs {
                glows.extend(mesh.glows.iter().map(|(g, c)| (*g, *c, 1.0)));
            }
        });
        gl.set(program, "uLie", &[0.0]);
        gl.set(program, "uFoot", &[1.0]);
        // Clear glass is drawn later: which mesh, where and turned how.
        let mut panes: Vec<(u32, i32, i32, V3, [f32; 2], f32)> = Vec::new();
        for (n, b) in world.all() {
            let m = middle(world, b);
            let Some(dot) = by.dot(m, buildings::reach(b.kind)) else { continue };
            let mesh = self.models.kind(gl, (b.kind, b.level, look_of(b)), dot);
            let [c, s] = quarter(b.turn);
            gl.set(program, "uPlace", &[m[0], m[1], m[2], 1.0]);
            gl.set(program, "uTurn", &[c, s]);
            let bright = if b.kind == Kind::House {
                // Windows are lit as far as the people are happy.
                f32::from(b.people.min(1)) * (0.25 + 0.75 * f32::from(b.mood) / 100.0)
            } else if b.on { 1.0 } else { 0.0 };
            if signs {
                gl.set(program, "uTint", &tint(world, n, b, filtered));
            } else {
                gl.set(program, "uDim", &[bright]);
                if !self.simple {
                    glows.extend(mesh.glows.iter().map(|(g, color)| ([g[0] * c - g[2] * s + m[0], g[1] + m[1], g[0] * s + g[2] * c + m[2]], *color, bright)));
                }
            }
            // No needle is seen from farther away.
            if dot < 0.06 && !mesh.dials.is_empty() {
                let stand = mul(&moved(m), &quarter_matrix(b.turn));
                dials.extend(mesh.dials.iter().map(|(at, dial, r)| ((mul(&stand, at), *dial, *r), super::dials::reading(world, n, *dial))));
            }
            gl.draw(program, mesh.id, 0, mesh.count);
            if mesh.clear > 0 {
                panes.push((mesh.id, mesh.count, mesh.clear, m, [c, s], 0.0));
            }
        }

        self.corners.clear();
        let mut s = Shape { v: core::mem::take(&mut self.corners), parts: self.parts.take(), thrift: if self.simple { THRIFT } else { 1.0 }, ..Shape::default() };
        let mut below = Sprites::default();
        let mut smoke = Sprites::default();
        let mut crafts: Vec<(Craft, V3, f32)> = Vec::new();
        let mut hearts: Vec<(M4, f32)> = Vec::new();
        let mut chambers: Vec<(M4, f32)> = Vec::new();
        let mut signals = Sprites::default();
        let right = normalize(cross(sub(cam.at, eye), [0.0, 1.0, 0.0]));
        let up = cross(right, normalize(sub(cam.at, eye)));
        let face = (right, up);
        if !signs && !self.simple {
            if world.site != Site::Orbit {
                smoke.banks(face, eye, SIDE as f32 / 2.0, t, scale(light.steam(false), 0.80));
            }
        }
        for (k, ((m, dial, r), value)) in dials.into_iter().enumerate() {
            let Some(dot) = by.dot([m[12], m[13], m[14]], r) else { continue };
            s.dot = dot;
            if s.pixels(r) < 2.0 { continue; }
            // Steam and current never stand quite still.
            let value = if value > 0.0 { value + 0.008 * sin(t * 7.0 + k as f32 * 1.7) } else { 0.0 };
            s.within(m, |s| super::dials::needle(s, dial, r, value));
        }
        for (n, b) in world.all() {
            // Its smoke may be seen without it.
            let Some(dot) = by.dot(add(middle(world, b), [0.0, 1.5, 0.0]), REACH + 1.5) else { continue };
            s.dot = dot;
            // All street clocks show island time, including after loading a game.
            let phase = if matches!(b.kind, Kind::ClockColumn | Kind::Council | Kind::School | Kind::Playground) { (world.now % weather::DAY) as f32 / 1000.0 } else { self.phases[n as usize] };
            let active = world.running(b);
            let light = if active { 1.0 } else { 0.0 };
            let mut m = mul(&moved(middle(world, b)), &quarter_matrix(b.turn));
            if b.small { m = mul(&m, &sized([buildings::SHRUNK; 3])); }
            let level = if b.kind == Kind::Acre { world.crop_status(n).current } else { b.level };
            if b.kind == Kind::Observatory {
                let tower = world.scope(n);
                s.within(m, |s| leisure::telescope(s, tower.level, phase, world.tracking(n)));
            } else {
                let progress = if b.kind == Kind::Playground {
                    let day = world.now % weather::DAY;
                    let playing = (weather::DAY / 4..weather::DAY / 2).contains(&day)
                        && world.opened(n) && world.guests(n).any(|h| h.education.children > 0);
                    u8::from(playing) as f32
                } else { b.progress(world.now) };
                s.within(m, |s| buildings::moving(s, b.kind, level, phase, progress, light));
            }
            if b.kind == Kind::Playground && world.season_index() % 4 == 3 && s.dot < 0.02 && world.opened(n) && (0.06..0.48).contains(&((world.now % weather::DAY) as f32 / weather::DAY as f32)) {
                super::year::sledge(&mut s, world, n, phase);
            }
            if let Some(part) = b.raising(world.now) {
                s.within(m, |s| super::scaffold::scaffold(s, part));
            }
            if b.kind == Kind::House && world.feasts(n) {
                s.within(m, |s| leisure::feast(s, t, world.feast.is_some_and(|f| f.house == n)));
            }
            if b.kind == Kind::Station {
                let busy = world.line_of(n).and_then(|l| world.train(l.train?)).is_some_and(|t| t.stands && t.shunts == 0 && t.to == n);
                s.within(m, |s| rail::crane(s, t, if busy { 1.0 } else { 0.0 }));
            }
            if b.kind == Kind::Heart {
                hearts.push((m, phase));
            }
            if b.kind == Kind::Fusion && active {
                chambers.push((m, phase));
            }
            let warm = active && (b.kind != Kind::House || b.people > 0);
            if warm && !signs && !self.simple {
                for (v, dark) in buildings::vents(b.kind, b.level) {
                    let k = match b.kind { Kind::House => 0.55, Kind::Heart => 0.45, _ => 1.0 };
                    smoke.puffs(face, point(&m, *v), t + f32::from(n) * 0.37, *dark, k, steam);
                }
            }
            if signs && !filtered && b.kind != Kind::House && !b.kind.decoration() && light > 0.0 {
                // What it makes rises from it.
                let c = middle(world, b);
                for k in 0..3 {
                    let h = fract(phase * 0.3 + k as f32 / 3.0);
                    signals.sign(face, [c[0] + (k as f32 - 1.0) * 0.3, c[1] + 1.2 + h * 1.6, c[2]], 0.22, hash(u32::from(n) * 7 + k), [0.4, 1.0, 0.6, 1.0 - h]);
                }
            }
        }
        // One pass over the delivered copies, including yesterday's until the next visit.
        for b in world.filled_boxes().filter_map(|n| world.building(n)) {
            let at = middle(world, b);
            if let Some(dot) = by.dot(at, 2.0) {
                s.dot = dot;
                s.within(mul(&moved(at), &quarter_matrix(b.turn)), buildings::delivered);
            }
        }
        if !signs {
            if !self.simple {
                super::leaks::draw(world, &by, &mut smoke, face, t, steam);
            }
            for [x, y] in world.roadworks() {
                let at = [x as f32 + 0.5, 0.16 + world.plane(x, y)[0], y as f32 + 0.5];
                if by.dot(at, 1.0).is_some() {
                    smoke.puffs(face, at, t + (x + y) as f32 * 0.37, false, 0.62, steam);
                }
            }
        }
        self.goods_on_belts(world, &by, &mut s, &mut signals, face, signs);
        if signs {
            self.currents(world, &mut signals, face, t);
        }
        // Lanterns in people's hands.
        let mut lamps: Vec<V3> = Vec::new();
        if let Some((at, turn)) = yards::roller_at(world, t) {
            self.street.roller(world, at, turn);
        }
        self.street.step(world, if self.simple { 8 } else { 3 }, night);
        self.traffic(world, &by, &mut s, [&mut smoke, &mut signals, &mut below], &mut lamps, night, &mut crafts, face, t, signs, steam);
        self.life(world, &by, &mut s, &mut below, &mut lamps, signs);
        self.trains(world, &by, &mut s, [&mut smoke, &mut signals, &mut below], &mut crafts, face, t, signs, steam);
        self.ships(world, &by, &mut s, &mut smoke, &mut crafts, face, t, signs, steam);
        self.yards(world, &by, &mut s, [&mut smoke, &mut signals, &mut below], &mut crafts, face, t, signs, steam);
        springs::dowser(world, &by, &mut s, &mut below, signs);
        self.vans.draw(world, &by, &mut s, [&mut smoke, &mut below], face, t, signs || self.simple, steam);
        self.sweepers.draw(world, &by, &mut s, [&mut smoke, &mut below], face, t, signs || self.simple, steam);
        self.healers.draw(world, &by, &mut s, [&mut smoke, &mut below], &mut lamps, face, t, night, signs || self.simple, steam);
        self.watchmen.draw(world, &by, &mut s, [&mut smoke, &mut below], &mut lamps, face, t, night, signs || self.simple, steam);
        super::services::draw(world, &by, &mut s, [&mut smoke, &mut below], &mut lamps, face, night, signs || self.simple, steam);
        self.fleet.step(world, dt);
        self.fleet.draw(world, &by, &mut s, [&mut smoke, &mut below], face, t, signs || self.simple, steam);
        links::moving(&mut s, world, t, |at| by.dot(at, 1.5));
        self.flights(world, &by, &mut s, [&mut smoke, &mut signals], &mut crafts, face, t, signs, steam);
        self.show(&by, &mut s, &mut smoke, &mut below, &mut crafts, face, t, signs, steam);
        self.voyage(eye, &mut s, [&mut smoke, &mut signals], &mut crafts, face, signs, steam);
        s.dot = 0.0;
        let frames = s.count();
        for b in marked.iter().filter(|n| Some(**n) != chosen).filter_map(|n| world.building(*n)) {
            frame(&mut s, high(world.floor(b)), [b.x, b.y], b.size(), [1.0, 0.36, 0.16, 1.9]);
        }
        if let Some(b) = chosen.and_then(|n| world.building(n)) {
            frame(&mut s, high(world.floor(b)), [b.x, b.y], b.size(), if signs { [0.4, 1.0, 0.6, 1.9] } else { [1.0, 0.78, 0.35, 1.9] });
        }
        if let Some(g) = ghost {
            let paint = if g.fits { [0.35, 1.0, 0.5, 1.9] } else { [1.0, 0.25, 0.15, 1.9] };
            for (a, b, paint) in &g.marks {
                s.paint(*paint).tube(*a, *b, 0.03, 0.03, 4);
            }
            if g.size == [0, 0] {
                // Only the bars.
            } else if g.size == [1, 1] {
                // A single field leans as the ground does.
                s.within(ground::lean(world, g.at[0], g.at[1]), |s| frame(s, 0.0, g.at, g.size, paint));
            } else {
                frame(&mut s, high(g.level), g.at, g.size, paint);
            }
        }
        gl.set(program, "uPlace", &still);
        gl.set(program, "uTurn", &[1.0, 0.0]);
        gl.set(program, "uDim", &[1.0]);
        gl.set(program, "uFoot", &[0.0]);
        const MOVING: [f32; 4] = [0.12, 1.0, 0.45, 1.0];
        let moving = if filtered { &OUTLINE } else { &MOVING };
        gl.set(program, "uTint", moving);
        let id = gl.mesh(self.moving, &s.v, true);
        self.moving = Some(id);
        // Keep selection and construction frames visible above the quiet machines.
        if filtered && frames < s.count() {
            gl.draw(program, id, 0, frames);
            gl.set(program, "uTint", &MOVING);
            gl.draw(program, id, frames, s.count() - frames);
            gl.set(program, "uTint", moving);
        } else {
            gl.draw(program, id, 0, s.count());
        }
        (self.corners, self.parts) = (s.v, s.parts);
        for (craft, at, turn) in crafts {
            let Some(dot) = by.dot(at, REACH) else { continue };
            // What is not finished yet shows the first of its parts.
            let (craft, part) = if let Craft::Slip(n) = craft { (Craft::Ship(n >> 8), (n & 255) as i32) } else { (craft, 24) };
            let (craft, size) = if craft == Craft::Truck { (Craft::Tractor, TRUCK) } else { (craft, 1.0) };
            let mesh = self.models.craft(gl, craft, dot);
            let (c, s) = (cos(turn) * size, -sin(turn) * size);
            // What drives leans with the ground, what flies does not.
            let rise = if craft.drives() { lean(world, at, turn, 0.4) } else { 0.0 };
            gl.set(program, "uRise", &[rise]);
            gl.set(program, "uFoot", &[if craft.drives() { 1.0 } else { 0.0 }]);
            gl.set(program, "uPlace", &[at[0], at[1], at[2], size]);
            gl.set(program, "uTurn", &[c, s]);
            gl.draw(program, mesh.id, 0, mesh.count / 3 * part / 24 * 3);
            if part < 24 {
                continue;
            }
            if mesh.clear > 0 {
                panes.push((mesh.id, mesh.count, mesh.clear, at, [c, s], rise));
            }
            if !simple && !signs {
                glows.extend(mesh.glows.iter().map(|(g, color)| ([g[0] * c - g[2] * s + at[0], g[1] * size + at[1], g[0] * s + g[2] * c + at[2]], *color, 1.0)));
            }
        }

        // The sky behind all that, only where it can be seen.
        gl.state(Blend::Off, true, true, false);
        if !self.simple && !filtered {
            self.sky(gl, cam, clouds, [top, fog, sun_color], t, if signs { 1.0 } else { 0.0 });
        } else if !signs {
            self.haze(gl, cam, clouds, [top, fog], t);
        }
        gl.bind(0, if signs { self.signs_page } else { self.shade_page.unwrap_or(self.signs_page) });

        if !panes.is_empty() {
            // The farthest first, each one covers those behind it.
            let far = |p: V3| dot(sub(p, eye), sub(p, eye));
            panes.sort_by(|a, b| far(b.3).total_cmp(&far(a.3)));
            gl.state(if signs { Blend::Glow } else { Blend::Over }, true, false, true);
            for (id, first, count, at, turn, rise) in panes {
                gl.set(program, "uRise", &[rise]);
                gl.set(program, "uPlace", &[at[0], at[1], at[2], 1.0]);
                gl.set(program, "uTurn", &turn);
                gl.draw(program, id, first, count);
            }
        }

        if let Some((kind, g)) = ghost.and_then(|g| Some((g.kind?, g))) {
            // The building to come, as light.
            let mesh = self.models.kind(gl, (kind, 1, 0), 0.02);
            let program = self.signal;
            gl.set(program, "uRise", &[0.0]);
            gl.set(program, "uLie", &[0.0]);
            gl.state(Blend::Glow, true, false, true);
            gl.bind(0, self.signs_page);
            gl.set(program, "uSigns", &[0.0]);
            gl.set(program, "uView", &view);
            gl.set(program, "uEye", &eye);
            gl.set(program, "uTime", &[t % 600.0]);
            let [c, sn] = quarter(g.turn);
            gl.set(program, "uPlace", &[g.at[0] as f32 + g.size[0] as f32 / 2.0, high(g.level) + 0.02, g.at[1] as f32 + g.size[1] as f32 / 2.0, 1.0]);
            gl.set(program, "uTurn", &[c, sn]);
            gl.set(program, "uTint", if g.fits { &[0.35, 1.6, 0.7, 1.0] } else { &[1.8, 0.3, 0.15, 1.0] });
            gl.draw(program, mesh.id, 0, mesh.count);
        }

        // In front of it all: shadows, smoke, light, rain, signs, one after the other.
        let mut shine = Sprites::default();
        let mut drops = Sprites::default();
        if !signs {
            if light.stars > 0.02 {
                shine.stars(face, eye, light.stars);
            }
            let warm = 0.18 + 0.82 * smooth(0.25, 0.8, night);
            for (g, c, k) in glows.into_iter().filter(|g| g.2 * warm > 0.05) {
                // A little nearer to the eye, or the wall cuts through it.
                let near = add(g, scale(normalize(sub(eye, g)), 0.25));
                shine.dot(face, near, 0.34, [c[0], c[1], c[2], 0.34 * k * warm]);
                shine.dot(face, near, 1.15, [c[0], c[1] * 0.9, c[2] * 0.8, 0.20 * k * warm]);
            }
            for (m, phase) in hearts {
                heart::shine(&mut shine, face, eye, &m, phase, warm, self.simple);
            }
            for (m, phase) in chambers {
                reactor::shine(&mut shine, face, eye, &m, phase, warm, self.simple);
            }
            for p in lamps {
                let near = add(p, scale(normalize(sub(eye, p)), 0.05));
                shine.dot(face, near, 0.16, [1.0, 0.72, 0.34, 0.60 * warm]);
                shine.dot(face, near, 0.62, [1.0, 0.58, 0.24, 0.22 * warm]);
                // And the light on the stones around the feet.
                let ground = if p[1] > 0.22 { 0.112 } else { 0.036 };
                shine.dot(([1.0, 0.0, 0.0], [0.0, 0.0, -1.0]), [p[0], ground, p[2]], 1.25, [1.0, 0.60, 0.26, 0.42 * warm]);
            }
            let season = world.season_index() as usize % 4;
            if !signs && world.site != Site::Orbit {
                drops.drift(face, cam.at, cam.far, t, season, light.rain);
            }
            if !self.simple && light.rain > 0.02 {
                if season != 3 { drops.rain(face, eye, cam.at, cam.far, t, light.rain); }
                signals.runes(face, eye, cam.at, cam.far, t, light.rain);
            }
        }
        for (sprites, program, page, blend) in [(&below, self.dots, self.plate_page, Blend::Over), (&smoke, self.puff, self.puffs_page, Blend::Over), (&shine, self.dots, self.plate_page, Blend::Glow), (&drops, self.dots, self.plate_page, Blend::Over), (&signals, self.mask, self.signs_page, Blend::Glow)] {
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
            self.corners(gl, 0.0);
        }
        if let Some((area, clock)) = self.sign_at {
            let by = sign::Tools {
                solid: if self.simple { self.plain } else { self.solid },
                puff: self.puff,
                dots: self.dots,
                puffs_page: self.puffs_page,
                plate_page: self.plate_page,
                shade_page: self.shade_page.unwrap_or(self.signs_page),
            };
            self.sign.draw(gl, &by, &mut self.models, self.simple, area, cam.size, clock);
        }
        self.front(gl, front);
    }

    /// The sky with little work for each pixel.
    fn haze(&mut self, gl: &mut dyn Gl, cam: &Camera, clouds: u32, [top, fog]: [V3; 2], t: f32) {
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
        // Fields all over the clouds or all above them go the swift way.
        let mut v = [Vec::with_capacity(W * H * 48), Vec::new()];
        for i in 0..W {
            for k in 0..H {
                let mut c = [(0, 0), (1, 0), (1, 1), (0, 1)].map(|(a, b)| corner(i + a, k + b));
                let swift = c.iter().all(|c| c[7] >= 1.0) || c.iter().all(|c| c[7] <= 0.0);
                if swift {
                    for c in &mut c {
                        let above = c[7] <= 0.0;
                        if above {
                            (c[2], c[3]) = (0.0, 0.0);
                        }
                        for n in 4..7 {
                            c[n] /= skin::CALM;
                        }
                    }
                }
                for n in [0, 1, 2, 0, 2, 3] {
                    v[usize::from(!swift)].extend_from_slice(&c[n]);
                }
            }
        }
        for (v, program, page, name) in [(&v[0], self.swift_sky, self.swift_clouds, "uPicture"), (&v[1], self.haze, Some(clouds), "uCloud")] {
            if let Some(page) = page.filter(|_| !v.is_empty()) {
                let id = gl.mesh(self.back, v, true);
                self.back = Some(id);
                gl.bind(0, page);
                gl.set(program, name, &[0.0]);
                gl.draw(program, id, 0, (v.len() / 8) as i32);
            }
        }
    }

    fn sky(&mut self, gl: &mut dyn Gl, cam: &Camera, clouds: u32, [top, fog, sun]: [V3; 3], t: f32, signal: f32) {
        let mut v = Vec::new();
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let r = cam.ray(x, y);
            v.extend_from_slice(&[x, y, 0.0, 0.0, r[0], r[1], r[2], 1.0]);
        }
        let id = gl.mesh(self.back, &v, true);
        self.back = Some(id);
        let p = self.sky;
        gl.bind(0, clouds);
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
    /// `veil` darkens all of it as well.
    fn corners(&mut self, gl: &mut dyn Gl, veil: f32) {
        const N: usize = 24;
        let mut v = Vec::with_capacity(N * 9 * 8);
        let at = |i: usize, r: f32, dark: f32| { let a = i as f32 * TAU / N as f32; [cos(a) * r, sin(a) * r, WHITE[0] * 0.5, WHITE[1] * 0.5, 0.0, 0.015, 0.015, dark] };
        for i in 0..N {
            for (k, r, d) in [(i, 0.75, 0.0), (i + 1, 0.75, 0.0), (i + 1, 1.5, 0.62), (i, 0.75, 0.0), (i + 1, 1.5, 0.62), (i, 1.5, 0.62)] {
                v.extend_from_slice(&at(k, r, d));
            }
        }
        if veil > 0.0 {
            for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                v.extend_from_slice(&[x, y, WHITE[0] * 0.5, WHITE[1] * 0.5, 0.02, 0.012, 0.008, veil]);
            }
        }
        let id = gl.mesh(self.back, &v, true);
        self.back = Some(id);
        gl.state(Blend::Over, false, false, false);
        gl.bind(0, self.plate_page);
        gl.set(self.picture, "uMask", &[0.0]);
        gl.draw(self.picture, id, 0, (v.len() / 8) as i32);
    }

    fn front(&mut self, gl: &mut dyn Gl, front: &Plates) {
        let id = gl.mesh(self.front, &front.v, true);
        self.front = Some(id);
        gl.state(Blend::Over, false, false, false);
        gl.bind(0, self.plate_page);
        gl.set(self.picture, "uMask", &[0.0]);
        let mut first = 0;
        let mut veil = 0.0;
        if let Some(reader) = front.reader {
            if self.reader.as_ref().is_some_and(|m| m.is_simple() != self.simple) {
                self.reader = None;
            }
            let (case, simple) = (&self.letters.case, self.simple);
            let machine = self.reader.get_or_insert_with(|| super::reader::Machine::new(gl, case, simple));
            machine.draw(gl, reader, id, case, &front.marks, self.puffs_page);
            veil = machine.veil(reader.clock);
            first = reader.end;
        }
        if first > 0 {
            self.corners(gl, veil);
            gl.state(Blend::Over, false, false, false);
            gl.bind(0, self.plate_page);
        }
        let mut first = first / FLAT;
        if let Some(chart) = &front.chart {
            gl.draw(self.picture, id, first as i32, (chart.start - first) as i32);
            let page = *self.chart_page.get_or_insert_with(|| super::chart::upload(gl));
            gl.bind(0, page);
            gl.draw(self.picture, id, chart.start as i32, chart.len() as i32);
            gl.bind(0, self.plate_page);
            first = chart.end;
        }
        gl.draw(self.picture, id, first as i32, (front.v.len() / FLAT - first) as i32);
    }

    fn goods_on_belts(&self, world: &World, looker: &Looker, s: &mut Shape, signals: &mut Sprites, face: Face, signs: bool) {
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
            let (px, pz) = (x as f32 + 0.5 + dx as f32 * r, y as f32 + 0.5 + dy as f32 * r);
            let p = [px, BELT_HEIGHT + world.height_at(px, pz), pz];
            let Some(dot) = looker.dot(p, 0.4) else { continue };
            s.dot = dot;
            s.within(moved(p), |s| vehicles::piece(s, item.good));
            if signs && (item.stuck || !self.hide_green) {
                let c = if item.stuck { [1.0, 0.62, 0.12, 1.0] } else { [0.45, 1.0, 0.6, 1.0] };
                signals.sign(face, [p[0], p[1] + 0.35, p[2]], 0.34, item.good as u32 * 31, c);
            }
        }
    }

    /// Signs that run along pipes and cables, as fast as there is energy.
    fn currents(&self, world: &World, signals: &mut Sprites, face: Face, t: f32) {
        let staffed = [0, MEDIUM, HIGH].map(|v| world.qualified(v));
        for (i, f) in world.fields.iter().enumerate() {
            for (line, h) in [(PIPE, PIPE_HEIGHT), (CABLE, CABLE_HEIGHT)] {
                if f.above & line == 0 {
                    continue;
                }
                let [x, y] = place(i);
                let voltage = f.above & VOLTAGE;
                let (h, live) = if line == CABLE && f.above & (STATION | PYLON) != 0 {
                    let height = if f.above & PYLON != 0 {
                        super::ground::pylons::wire_height(f.above) - 0.18
                    } else if voltage == HIGH { 2.0 } else { 1.4 };
                    let crew = match voltage { HIGH => staffed[2], MEDIUM => staffed[1], _ => staffed[0] };
                    (height, crew || f.above & LEGACY != 0)
                } else {
                    let near = (0..4).find_map(|side| {
                        let [a, b] = World::neighbour(x, y, side);
                        let n = world.field(a, b).building.checked_sub(1)?;
                        world.net_of(n, line == CABLE)
                    });
                    let buried = line == PIPE && f.above & BURIED != 0;
                    let live = !(buried && world.road_closed(x, y)) && near.is_none_or(|n| n.supply > 0);
                    (if buried { 0.12 } else { h }, live)
                };
                let k = fract(t * 1.4 - (x + y) as f32 * 0.17);
                let c = match (live, line, voltage) {
                    (false, _, _) => [1.0, 0.25, 0.12, 0.7],
                    (_, PIPE, _) if self.hide_green => continue,
                    (_, PIPE, _) => [0.85, 1.0, 0.80, 1.0 - k],
                    (_, _, MEDIUM) => [1.0, 0.78, 0.23, 1.0 - k],
                    (_, _, HIGH) => [0.92, 0.55, 1.0, 1.0 - k],
                    _ => [0.35, 0.9, 1.0, 1.0 - k],
                };
                signals.sign(face, [x as f32 + 0.5, h + world.plane(x, y)[0], y as f32 + 0.5], 0.3, hash2(x, y, 5), c);
            }
        }
    }

}

/// Zero speed also silences the signs on the surface in the signal shader.
const OUTLINE: [f32; 4] = [0.28, 0.31, 0.34, 0.0];

/// How a machine feels, as a colour, and how lively it is.
fn tint(world: &World, n: u16, b: &Building, hide_green: bool) -> [f32; 4] {
    if !b.on && !world.fusion_locked(n) {
        return [0.35, 0.40, 0.42, 0.1];
    }
    match goals::trouble(world, n) {
        None if hide_green && (b.kind != Kind::House || b.mood >= 80) => OUTLINE,
        None if b.kind == Kind::House => {
            // From amber to green.
            let k = ((f32::from(b.mood) - 40.0) / 40.0).clamp(0.0, 1.0);
            [mix(1.15, 0.10, k), mix(0.62, 1.0, k), mix(0.08, 0.42, k), mix(0.45, 1.0, k)]
        }
        None => [0.10, 1.0, 0.42, 1.0],
        Some((_, Some(_))) => [1.15, 0.62, 0.08, 0.45],
        Some(_) if world.running(b) && b.kind != Kind::House => [0.65, 0.95, 0.15, 0.7],
        Some(_) => [1.2, 0.22, 0.10, 0.35],
    }
}

fn frame(s: &mut Shape, floor: f32, [x, y]: [i32; 2], [w, h]: [i32; 2], paint: Paint) {
    let (x, y, w, h) = (x as f32, y as f32, w as f32, h as f32);
    s.paint(paint);
    for (px, pz, lx, lz) in [(x + w / 2.0, y, w, 0.06), (x + w / 2.0, y + h, w, 0.06), (x, y + h / 2.0, 0.06, h), (x + w, y + h / 2.0, 0.06, h)] {
        s.block([px, floor + 0.02, pz], [lx + 0.06, 0.05, lz]);
    }
}
