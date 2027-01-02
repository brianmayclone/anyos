//! Everything built once and kept on the graphics card, each in up to four
//! grades: what is far away needs neither rivets nor round pipes. The island
//! lies there in tiles, so that a new road changes only the one below it.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use super::camera::{Camera, Sight};
use super::gl::Gl;
use super::ground::{self, Land, TILE};
use super::light::SUN;
use super::scene::{look_of, middle, quarter, Craft};
use super::shade::{Area, Shade, Stand};
use super::shape::{Detail, Shape, FLOATS};
use super::{buildings, skin, year};
use crate::math::*;
use crate::rules::island::{index, Ground, Top, PYLON, SIDE, STATION};
use crate::rules::land::{high, TOP};
use crate::rules::{Kind, World};

/// How large a pixel is at least, for each grade.
const GRADES: [f32; 4] = [0.0, 0.012, 0.026, 0.055];
/// The one that throws shadows, whose picture is no sharper.
const CASTS: usize = 2;
/// So many are built for one picture if there is another one to show.
const HASTE: u32 = 1;

pub(super) struct Mesh {
    pub id: u32,
    /// Corners of everything but clear glass, and of the glass behind them.
    pub count: i32,
    pub clear: i32,
    /// Place and colour of its lamps.
    pub glows: Vec<(V3, V3)>,
    pub dials: Vec<super::shape::Mounted>,
    /// The box around it.
    lo: V3,
    hi: V3,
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

fn load(gl: &mut dyn Gl, old: Option<u32>, mut s: Shape) -> Mesh {
    let dials = s.dials.take().unwrap_or_default();
    if !s.fine {
        s.no_glass();
    }
    let count = s.sort_glass();
    let (mut lo, mut hi) = ([0.0f32; 3], [0.0f32; 3]);
    for (i, v) in s.v.chunks_exact(FLOATS).enumerate() {
        for k in 0..3 {
            (lo[k], hi[k]) = if i == 0 { (v[k], v[k]) } else { (lo[k].min(v[k]), hi[k].max(v[k])) };
        }
    }
    Mesh { id: gl.mesh(old, &s.v, false), count, clear: s.count() - count, glows: glowing(&s), dials, lo, hi }
}

/// One thing in all its grades.
#[derive(Default)]
struct Model {
    /// With the number of the state it was built for.
    grades: [Option<(Mesh, u32)>; 4],
    state: u32,
}

impl Model {
    /// The mesh for this grade, or another one while there is no time to build it.
    fn get(&mut self, gl: &mut dyn Gl, grade: usize, haste: &mut u32, build: impl FnOnce(usize) -> Shape) -> &Mesh {
        let fresh = |g: &Option<(Mesh, u32)>| g.as_ref().is_some_and(|g| g.1 == self.state);
        let other = [grade, grade + 1, grade.wrapping_sub(1), grade + 2, grade.wrapping_sub(2), 3, 0].into_iter().find(|i| *i < 4 && fresh(&self.grades[*i]));
        // Rather the old one for a moment than a picture that comes late.
        let other = other.or_else(|| self.grades.iter().position(|g| *haste == 0 && g.is_some()));
        let show = match other {
            Some(i) if i == grade || *haste == 0 => i,
            _ => {
                *haste = haste.saturating_sub(1);
                let old = self.grades[grade].as_ref().map(|g| g.0.id);
                self.grades[grade] = Some((load(gl, old, build(grade)), self.state));
                grade
            }
        };
        &self.grades[show].as_ref().expect("built or found").0
    }
}

struct Tile {
    land: Model,
    lines: Model,
    /// Blossoms, leaves or frost.
    year: Model,
    /// The usual tile box misses the top of a tower and lines crossing into another tile.
    overhead: bool,
    /// What throws shadows on it, and how far.
    casts: [(Shape, Option<Area>); 2],
}

/// Ground and lines lie where they are built.
const HERE: Stand = Stand { at: [0.0; 3], turn: [1.0, 0.0] };

/// Where the shadow of a new shape differs from that of the old one. Both are
/// built field by field, so most of them begins and ends in the same way.
fn differs(shade: &Shade, old: &[f32], new: &[f32]) -> Option<Area> {
    const ONE: usize = 3 * FLOATS;
    let same = |a: &[f32], b: &[f32]| a == b;
    let front = old.chunks_exact(ONE).zip(new.chunks_exact(ONE)).take_while(|(a, b)| same(a, b)).count() * ONE;
    let (old, new) = (&old[front..], &new[front..]);
    let back = old.rchunks_exact(ONE).zip(new.rchunks_exact(ONE)).take_while(|(a, b)| same(a, b)).count() * ONE;
    [&old[..old.len() - back], &new[..new.len() - back]].into_iter().filter_map(|v| shade.reach(v, HERE)).reduce(Area::with)
}

/// A building as it was when its shadow was painted.
#[derive(Clone, Copy, PartialEq)]
struct Stood {
    key: Key,
    at: V3,
    turn: u8,
    reach: Area,
    below: Area,
}

pub(super) type Key = (Kind, u8, u32);

/// The models a picture needs, and who looks at them.
pub(super) struct Models {
    kinds: BTreeMap<Key, Model>,
    crafts: BTreeMap<Craft, Model>,
    tiles: Vec<Tile>,
    keel: Option<Mesh>,
    casts: BTreeMap<Key, Shape>,
    stood: Vec<Option<Stood>>,
    pub shade: Option<Shade>,
    land: Option<Land>,
    seen: (u32, u32),
    haste: u32,
    renewed: bool,
    simple: bool,
}

/// Eye, sides of the picture and size of a pixel.
pub(super) struct Looker<'a> {
    pub cam: &'a Camera,
    pub sight: Sight,
    pub eye: V3,
    /// Without a graphics card even less is shown.
    pub rough: f32,
}

impl Looker<'_> {
    pub fn new(cam: &Camera, simple: bool) -> Looker<'_> {
        Looker { cam, sight: cam.sight(), eye: cam.eye(), rough: if simple { 2.2 } else { 1.0 } }
    }
    /// How large a pixel is on something at this place, `None` out of sight.
    pub fn dot(&self, at: V3, reach: f32) -> Option<f32> {
        let near = (length(sub(at, self.eye)) - reach * 0.3).max(0.5);
        self.sight.has(at.map(|v| v - reach), at.map(|v| v + reach)).then(|| self.cam.pixel(near) * self.rough)
    }
    fn dot_box(&self, lo: V3, hi: V3) -> Option<f32> {
        let near: V3 = core::array::from_fn(|k| self.eye[k].clamp(lo[k], hi[k]) - self.eye[k]);
        self.sight.has(lo, hi).then(|| self.cam.pixel(length(near)) * self.rough)
    }
}

fn grade(dot: f32) -> usize {
    GRADES.iter().rposition(|g| *g <= dot).unwrap_or(0)
}

impl Models {
    pub fn new(simple: bool) -> Models {
        Models { kinds: BTreeMap::new(), crafts: BTreeMap::new(), tiles: Vec::new(), keel: None, casts: BTreeMap::new(), stood: Vec::new(), shade: None, land: None, seen: (u32::MAX, u32::MAX), haste: 0, renewed: false, simple }
    }
    fn detail(simple: bool, grade: usize) -> Detail {
        Detail { fine: !simple, dot: GRADES[grade] }
    }

    /// A new picture begins.
    pub fn begin(&mut self) {
        // Nothing of the last isle may be seen on this one.
        self.haste = if core::mem::take(&mut self.renewed) { u32::MAX } else { HASTE };
    }
    pub fn kind(&mut self, gl: &mut dyn Gl, key: Key, dot: f32) -> &Mesh {
        let simple = self.simple;
        self.kinds.entry(key).or_default().get(gl, grade(dot), &mut self.haste, |g| buildings::live(key.0, key.1, key.2, Models::detail(simple, g)))
    }
    pub fn craft(&mut self, gl: &mut dyn Gl, craft: Craft, dot: f32) -> &Mesh {
        let simple = self.simple;
        self.crafts.entry(craft).or_default().get(gl, grade(dot), &mut self.haste, |g| craft.shape(Models::detail(simple, g)))
    }
    /// All of the ground that can be seen.
    pub fn ground(&mut self, gl: &mut dyn Gl, world: &World, by: &Looker, mut show: impl FnMut(&mut dyn Gl, &Mesh)) {
        let (simple, tile) = (self.simple, TILE as f32);
        let Some(land) = &self.land else { return };
        for (i, t) in self.tiles.iter_mut().enumerate() {
            let at = [i as i32 % (SIDE / TILE), i as i32 / (SIDE / TILE)];
            let (x, z) = (at[0] as f32 * tile, at[1] as f32 * tile);
            let ground_dot = by.dot_box([x - 0.5, -land.deepest - 1.6, z - 0.5], [x + tile + 0.5, high(TOP) + 1.4, z + tile + 0.5]);
            for (model, lines) in [(&mut t.land, false), (&mut t.lines, true)] {
                let dot = if lines && t.overhead {
                    let reach = crate::rules::energy::SPAN as f32;
                    by.dot_box([x - reach, -land.deepest - 1.6, z - reach], [x + tile + reach, high(TOP) + ground::MAST_HEIGHT, z + tile + reach])
                } else {
                    ground_dot
                };
                let Some(dot) = dot else { continue };
                let mesh = model.get(gl, grade(dot), &mut self.haste, |g| {
                    let how = Models::detail(simple, g);
                    if lines { ground::lines(world, at, how) } else { ground::island(world, land, at, how) }
                });
                if mesh.count > 0 && by.sight.has(mesh.lo, mesh.hi) {
                    show(gl, mesh);
                }
            }
            if let Some(dot) = ground_dot.filter(|d| !simple && grade(*d) < 2) {
                let season = world.season_index() as usize % 4;
                t.year.state = hash(t.lines.state ^ t.land.state.rotate_left(5) ^ season as u32);
                let mesh = t.year.get(gl, grade(dot), &mut self.haste, |g| year::tile(world, at, season, Models::detail(simple, g)));
                if mesh.count > 0 && by.sight.has(mesh.lo, mesh.hi) {
                    show(gl, mesh);
                }
            }
        }
        if let Some(keel) = self.keel.as_ref().filter(|k| by.sight.has(k.lo, k.hi)) {
            show(gl, keel);
        }
    }

    /// Whatever was built since the last picture. Returns where the shadows in
    /// `shade` are new.
    pub fn refresh(&mut self, gl: &mut dyn Gl, world: &World) -> Option<Area> {
        if self.seen.0 == world.changed {
            return None;
        }
        let simple = self.simple;
        let casts = Detail { fine: false, dot: GRADES[CASTS] };
        // Ground and shadows need the most work, roads change neither.
        let mut rock = 17u32;
        for f in &world.fields {
            rock = hash(rock ^ u32::from(matches!(f.ground, Ground::Rock | Ground::Water) || f.posts));
        }
        rock ^= world.site as u32;
        let renewed = self.land.is_none() || self.seen.1 != rock;
        if renewed {
            self.renewed = true;
            self.land = Some(Land::new(world));
            let old = self.keel.take().map(|k| k.id);
            self.keel = Some(load(gl, old, ground::keel(world.site, Models::detail(simple, 1))));
        }
        self.seen = (world.changed, rock);
        let land = self.land.as_ref()?;
        let mut changed = if self.shade.is_none() { Some(Shade::new(simple, SUN)) } else { None }.map(|s| self.shade.insert(s).whole());
        let shade = self.shade.as_mut()?;
        let more = |a: Option<Area>, b: Option<Area>| a.into_iter().chain(b).reduce(Area::with);
        changed = more(changed, shade.lay(world));
        for i in 0..(SIDE / TILE) * (SIDE / TILE) {
            let at = [i % (SIDE / TILE), i / (SIDE / TILE)];
            if self.tiles.len() <= i as usize {
                let none = || Shape { thrift: 1.0, ..Shape::new(casts) };
                self.tiles.push(Tile { land: Model { state: 1, ..Model::default() }, lines: Model { state: 1, ..Model::default() }, year: Model::default(), overhead: false, casts: [(none(), None), (none(), None)] });
            }
            let tile = &mut self.tiles[i as usize];
            tile.overhead = false;
            // One field around it counts too, there lines and kerbs join.
            let (mut below, mut above) = (hash(rock) | 2, 2u32);
            for y in at[1] * TILE - 1..=(at[1] + 1) * TILE {
                for x in at[0] * TILE - 1..=(at[0] + 1) * TILE {
                    let f = world.field(x, y);
                    let lies = u32::from_le_bytes(world.corners(x, y)) ^ u32::from_le_bytes(world.soil(x, y)).rotate_left(3);
                    let dry = f.ground == Ground::Water && world.runs_dry(index(x, y));
                    below = hash(hash(below ^ f.ground as u32 ^ u32::from(f.made) << 4 ^ u32::from(dry) << 5) ^ lies);
                    above = hash(above ^ lies);
                    let links = world.links.iter().filter(|l| l.covers(index(x, y)) || l.ends().contains(&[x, y])).fold(0u32, |h, l| hash(h ^ (l.span as u32 + 1) << 28 ^ u32::from(l.from) << 13 ^ u32::from(l.to)));
                    above = hash(above ^ links);
                    let inside = x >= at[0] * TILE && y >= at[1] * TILE && x < (at[0] + 1) * TILE && y < (at[1] + 1) * TILE;
                    if inside {
                        let free = f.top == Top::Free && f.above == 0 && f.building == 0 && !world.overbuilt(x, y);
                        below = hash(below ^ u32::from(free));
                    }
                    let top = match f.top { Top::Free => 0, Top::Road => 1, Top::Rail => 2, Top::Crossing => 3, Top::Belt(n) => 4 + u32::from(n), Top::Splitter(n) => 8 + u32::from(n) };
                    let kind = f.building.checked_sub(1).and_then(|n| world.building(n)).map_or(0, |b| b.kind as u32 + 1 + u32::from(b.level) * 128 + u32::from(b.turn) * 1024);
                    above = hash(above ^ (top | kind << 4 | u32::from(f.above) << 16 | (f.ground as u32) << 24 | u32::from(f.paved) << 28 | u32::from(world.road_closed(x, y)) << 29));
                    if inside && f.above & (PYLON | STATION) != 0 {
                        tile.overhead = true;
                    }
                    if inside && f.above & PYLON != 0 {
                        // The other end may be far outside this tile.
                        for [a, b] in world.spans(x, y) {
                            above = hash(hash2(a, b, above) ^ u32::from_le_bytes(world.corners(a, b)));
                        }
                    }
                }
            }
            if tile.land.state != below {
                tile.land.state = below;
                let new = ground::island(world, land, at, casts);
                changed = more(changed, differs(shade, &tile.casts[0].0.v, &new.v));
                tile.casts[0] = (new, None);
            }
            if tile.lines.state != above {
                tile.lines.state = above;
                let new = ground::lines(world, at, casts);
                changed = more(changed, differs(shade, &tile.casts[1].0.v, &new.v));
                tile.casts[1] = (new, None);
            }
            for (shape, reach) in tile.casts.iter_mut().filter(|c| c.1.is_none()) {
                *reach = shade.reach(&shape.v, HERE);
            }
        }
        self.stood.resize(self.stood.len().max(world.buildings.len()), None);
        for (n, stood) in self.stood.iter_mut().enumerate() {
            let old = *stood;
            let b = world.building(n as u16);
            if b.map(|b| ((b.kind, b.level, look_of(b)), middle(world, b), b.turn)) == old.map(|o| (o.key, o.at, o.turn)) {
                continue;
            }
            *stood = b.map(|b| {
                let key = (b.kind, b.level, look_of(b));
                let model = self.casts.entry(key).or_insert_with(|| buildings::model(key.0, key.1, key.2, Detail { fine: true, ..casts }));
                let below = shade.below([b.x, b.y], b.size());
                let reach = shade.reach(&model.v, standing(b.turn, middle(world, b))).map_or(below, |r| r.with(below));
                Stood { key, at: middle(world, b), turn: b.turn, reach, below }
            });
            changed = more(changed, more(old.map(|o| o.reach), stood.map(|o| o.reach)));
        }
        let part = changed?;
        shade.clear(part);
        for (shape, _) in self.tiles.iter().flat_map(|t| &t.casts).filter(|c| c.1.is_some_and(|r| r.meets(part))) {
            shade.cast(&shape.v, HERE, part);
        }
        for (b, stood) in self.stood.iter().enumerate().filter_map(|(n, s)| Some((world.building(n as u16)?, s.filter(|s| s.reach.meets(part))?))) {
            if let Some(model) = self.casts.get(&stood.key) {
                shade.cast(&model.v, standing(b.turn, middle(world, b)), part);
            }
            shade.stand(stood.below, part);
        }
        Some(shade.around(part))
    }
}

fn standing(turn: u8, m: V3) -> Stand {
    Stand { at: m, turn: quarter(turn) }
}

/// The page of surfaces.
pub(super) fn skins(gl: &mut dyn Gl) -> u32 {
    gl.texture(None, [skin::WIDE as i32, skin::HIGH as i32], &skin::page(), false)
}
