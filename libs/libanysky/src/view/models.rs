//! Everything built once and kept on the graphics card, each in up to four
//! grades: what is far away needs neither rivets nor round pipes. The island
//! lies there in tiles, so that a new road changes only the one below it.

use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::vec::Vec;

use super::camera::{Camera, Sight};
use super::gl::Gl;
use super::ground::{self, Land, TILE};
use super::light::SUN;
use super::scene::{look_of, middle, quarter, Craft};
use super::shade::{self, Shade};
use super::shape::{Detail, Shape, FLOATS};
use super::{buildings, skin};
use crate::math::*;
use crate::rules::island::{Ground, Top, SIDE};
use crate::rules::land::{high, TOP};
use crate::rules::{Kind, World};

/// How large a pixel is at least, for each grade.
const GRADES: [f32; 4] = [0.0, 0.012, 0.026, 0.055];
/// The one that throws shadows, whose picture is no sharper.
const CASTS: usize = 2;
/// So many are built for one picture if there is another one to show.
const HASTE: u32 = 2;

pub(super) struct Mesh {
    pub id: u32,
    /// Corners of everything but clear glass, and of the glass behind them.
    pub count: i32,
    pub clear: i32,
    /// Place and colour of its lamps.
    pub glows: Vec<(V3, V3)>,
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
    Mesh { id: gl.mesh(old, &s.v, false), count, clear: s.count() - count, glows: glowing(&s), lo, hi }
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
    /// What throws shadows on it.
    casts: [Shape; 2],
}

pub(super) type Key = (Kind, u8, u32);

/// The models a picture needs, and who looks at them.
pub(super) struct Models {
    kinds: BTreeMap<Key, Model>,
    crafts: BTreeMap<Craft, Model>,
    tiles: Vec<Tile>,
    keel: Option<Mesh>,
    casts: BTreeMap<Key, Shape>,
    land: Option<Land>,
    /// Heights below all shadows, and what they were made from.
    base: Option<(u32, Rc<Vec<u8>>)>,
    seen: (u32, u32),
    haste: u32,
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
        Models { kinds: BTreeMap::new(), crafts: BTreeMap::new(), tiles: Vec::new(), base: None, keel: None, casts: BTreeMap::new(), land: None, seen: (u32::MAX, u32::MAX), haste: 0, simple }
    }
    fn detail(simple: bool, grade: usize) -> Detail {
        Detail { fine: !simple, dot: GRADES[grade] }
    }

    /// A new picture begins.
    pub fn begin(&mut self) {
        self.haste = HASTE;
    }
    pub fn kind(&mut self, gl: &mut dyn Gl, key: Key, dot: f32) -> &Mesh {
        let simple = self.simple;
        self.kinds.entry(key).or_default().get(gl, grade(dot), &mut self.haste, |g| buildings::model(key.0, key.1, key.2, Models::detail(simple, g)))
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
            let Some(dot) = by.dot_box([x - 0.5, -land.deepest - 1.6, z - 0.5], [x + tile + 0.5, high(TOP) + 1.4, z + tile + 0.5]) else { continue };
            for (model, lines) in [(&mut t.land, false), (&mut t.lines, true)] {
                let mesh = model.get(gl, grade(dot), &mut self.haste, |g| {
                    let how = Models::detail(simple, g);
                    if lines { ground::lines(world, at, how) } else { ground::island(world, land, at, how) }
                });
                if mesh.count > 0 && by.sight.has(mesh.lo, mesh.hi) {
                    show(gl, mesh);
                }
            }
        }
        if let Some(keel) = self.keel.as_ref().filter(|k| by.sight.has(k.lo, k.hi)) {
            show(gl, keel);
        }
    }

    /// Whatever was built since the last picture. Returns new shadows.
    pub fn refresh(&mut self, gl: &mut dyn Gl, world: &World) -> Option<Shade> {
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
        if self.land.is_none() || self.seen.1 != rock {
            self.land = Some(Land::new(world));
            let old = self.keel.take().map(|k| k.id);
            self.keel = Some(load(gl, old, ground::keel(world.site, Models::detail(simple, 1))));
        }
        self.seen = (world.changed, rock);
        let land = self.land.as_ref()?;
        // Another height of the ground anywhere, also below buildings.
        let lies = (0..SIDE * SIDE).fold(17u32, |h, i| hash(h ^ u32::from_le_bytes(world.corners(i % SIDE, i / SIDE))));
        let base = match &self.base {
            Some((seen, base)) if *seen == lies => base.clone(),
            _ => Rc::new(shade::ground(world, simple)),
        };
        self.base = Some((lies, base.clone()));
        let mut changed = false;
        for i in 0..(SIDE / TILE) * (SIDE / TILE) {
            let at = [i % (SIDE / TILE), i / (SIDE / TILE)];
            if self.tiles.len() <= i as usize {
                let none = || Shape { thrift: 1.0, ..Shape::new(casts) };
                self.tiles.push(Tile { land: Model { state: 1, ..Model::default() }, lines: Model { state: 1, ..Model::default() }, casts: [none(), none()] });
            }
            let tile = &mut self.tiles[i as usize];
            // One field around it counts too, there lines and kerbs join.
            let (mut below, mut above) = (hash(rock) | 2, 2u32);
            for y in at[1] * TILE - 1..=(at[1] + 1) * TILE {
                for x in at[0] * TILE - 1..=(at[0] + 1) * TILE {
                    let f = world.field(x, y);
                    let lies = u32::from_le_bytes(world.corners(x, y)) ^ u32::from_le_bytes(world.soil(x, y)).rotate_left(3);
                    below = hash(hash(below ^ f.ground as u32) ^ lies);
                    above = hash(above ^ lies);
                    let inside = x >= at[0] * TILE && y >= at[1] * TILE && x < (at[0] + 1) * TILE && y < (at[1] + 1) * TILE;
                    if inside {
                        let free = f.top == Top::Free && f.above == 0 && f.building == 0;
                        below = hash(below ^ u32::from(free));
                    }
                    let top = match f.top { Top::Free => 0, Top::Road => 1, Top::Rail => 2, Top::Crossing => 3, Top::Belt(n) => 4 + u32::from(n), Top::Splitter(n) => 8 + u32::from(n) };
                    let kind = f.building.checked_sub(1).and_then(|n| world.building(n)).map_or(0, |b| b.kind as u32 + 1 + u32::from(b.level) * 64 + u32::from(b.turn) * 512);
                    above = hash(above ^ (top | kind << 4 | u32::from(f.above) << 16 | (f.ground as u32) << 24 | u32::from(f.paved) << 28));
                }
            }
            if tile.land.state != below {
                tile.land.state = below;
                tile.casts[0] = ground::island(world, land, at, casts);
                changed = true;
            }
            if tile.lines.state != above {
                tile.lines.state = above;
                tile.casts[1] = ground::lines(world, at, casts);
                changed = true;
            }
        }
        if !changed {
            return None;
        }
        let mut shade = Shade::new(simple, base, SUN);
        for shape in self.tiles.iter().flat_map(|t| &t.casts) {
            shade.cast(shape, [0.0; 3], [1.0, 0.0]);
        }
        for (_, b) in world.all() {
            let key = (b.kind, b.level, look_of(b));
            let model = self.casts.entry(key).or_insert_with(|| buildings::model(key.0, key.1, key.2, Detail { fine: true, ..casts }));
            shade.cast(model, middle(world, b), quarter(b.turn));
            shade.stand([b.x, b.y], b.size());
        }
        Some(shade)
    }
}

/// The page of surfaces.
pub(super) fn skins(gl: &mut dyn Gl) -> u32 {
    gl.texture(None, [skin::WIDE as i32, skin::HIGH as i32], &skin::page(), false)
}
