//! The world beyond the exact blocks, up to the horizon. It is drawn with the
//! shader of the land and in the same materials, see `mesh::distant` for its
//! shapes. A chunk is drawn from here as long as the exact one is not.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::math::{floor, length};
use crate::mesh::distant::{Index, SIDE};
use crate::mesh::{in_view, Kind};
use crate::world::{Made, World};
use libgl_client as gl;

#[path = "far/worker.rs"]
mod worker;

/// Blocks along the side of a region.
const REGION: i32 = SIDE * 16;
/// Regions around the player in every direction.
const AROUND: i32 = 5;
/// The land has vanished in the haze here.
pub const HORIZON: f32 = 620.0;
/// Blocks beyond the exact view until the shapes get coarser, and where they
/// do so again.
const FINE: f32 = 110.0;
const AWAY: f32 = 430.0;
/// From the middle of a chunk to its corner, and a little more.
const CORNER: f32 = 12.0;

/// Level of every chunk of a region, `None` for those drawn exactly.
type Levels = [Option<u8>; (SIDE * SIDE) as usize];

struct Mesh {
    vbo: u32,
    index: Index,
    /// Changes of people in the region when it was made.
    stamp: u32,
}

pub struct Far {
    regions: BTreeMap<(i32, i32), Mesh>,
    /// On its way through the thread, with its stamp.
    ordered: Option<((i32, i32), u32)>,
    /// Region whose changes are looked at next.
    look: usize,
    /// World the regions belong to.
    of: Made,
    /// How far there is land in all directions, follows slowly.
    reach: f32,
    /// Regions of this picture and the levels of their chunks.
    seen: Vec<((i32, i32), Levels)>,
    ways: [Morph; 3],
}

/// Where the shapes of a level take on those of the next one: begin, one by
/// the length of the way, and the number of the level from one on.
pub type Morph = [f32; 3];

fn between(end: f32, level: f32) -> Morph {
    let end = end - CORNER;
    [end * 0.7, 1.0 / (end * 0.3).max(1.0), level]
}

/// The camera and what is drawn exactly.
pub struct View<'a> {
    pub mvp: &'a [f32; 16],
    pub eye: [f32; 3],
    /// How far exact blocks are drawn.
    pub exact: f32,
    pub shown: &'a dyn Fn(i32, i32) -> bool,
}

impl View<'_> {
    fn fine(&self) -> f32 {
        self.exact + FINE
    }

    fn away(&self) -> f32 {
        self.fine().max(AWAY)
    }

    fn level(&self, cx: i32, cz: i32) -> Option<u8> {
        if (self.shown)(cx, cz) {
            return None;
        }
        let far = length([cx as f32 * 16.0 + 8.0 - self.eye[0], 0.0, cz as f32 * 16.0 + 8.0 - self.eye[2]]);
        Some(if far < self.fine() { 0 } else if far < self.away() { 1 } else { 2 })
    }
}

impl Far {
    pub fn new() -> Self {
        Self { regions: BTreeMap::new(), ordered: None, look: 0, of: Made::default(), reach: 0.0, seen: Vec::new(), ways: [[0.0; 3]; 3] }
    }

    /// How far there is land all around.
    pub fn reach(&self) -> f32 {
        self.reach
    }

    /// Order what is missing, the nearest first, and take over what is ready.
    pub fn follow(&mut self, world: &World, x: f32, z: f32, exact: f32) {
        if self.of != world.made() {
            self.of = world.made();
            self.forget(|_| false);
            self.reach = 0.0;
        }
        if let Some(done) = worker::done() {
            let stamp = self.ordered.take().filter(|o| o.0 == done.key).map(|o| o.1);
            if let Some(stamp) = stamp.filter(|_| done.of == self.of) {
                self.forget(|key| *key != done.key);
                self.regions.insert(done.key, Mesh { vbo: upload(&done.region.vertices), index: done.region.index, stamp });
            }
        }
        let own = (floor(x).div_euclid(REGION), floor(z).div_euclid(REGION));
        let rings = |&(rx, rz): &(i32, i32)| (rx - own.0).abs().max((rz - own.1).abs());
        // Blocks to the nearest point of a region.
        let gap = |&(rx, rz): &(i32, i32)| {
            let side = |v: f32, r: i32| ((r * REGION) as f32 - v).max(v - ((r + 1) * REGION) as f32).max(0.0);
            length([side(x, rx), 0.0, side(z, rz)])
        };
        self.forget(|key| rings(key) <= AROUND + 1);
        let all = || (-AROUND..=AROUND).flat_map(|dz| (-AROUND..=AROUND).map(move |dx| (own.0 + dx, own.1 + dz)));
        let missing = all().filter(|key| !self.regions.contains_key(key)).map(|key| gap(&key)).fold(HORIZON, f32::min);
        self.reach += (missing - self.reach).clamp(-6.0, 3.0);

        if self.ordered.is_some() || !worker::ready() {
            return;
        }
        let fine = |key: &(i32, i32)| gap(key) < exact + FINE + 40.0;
        let wanted = |key: &(i32, i32)| self.regions.get(key).is_none_or(|m| fine(key) && !m.index.fine);
        let next = all().filter(wanted).min_by(|a, b| gap(a).total_cmp(&gap(b)));
        let next = next.or_else(|| {
            // One region at a time: did somebody build there?
            self.look = (self.look + 1) % self.regions.len().max(1);
            let (key, mesh) = self.regions.iter().nth(self.look)?;
            (stamp(world, *key) != mesh.stamp).then_some(*key)
        });
        if let Some(key) = next {
            let changes = world.changes([(key.0 * SIDE - 1) * 16, (key.1 * SIDE - 1) * 16], (SIDE + 2) * 16).collect();
            let trodden = world.lines.trodden.within([key.0 * SIDE - 1, key.1 * SIDE - 1], SIDE + 2);
            self.ordered = Some((key, stamp(world, key)));
            worker::order(worker::Order { of: self.of, key, fine: fine(&key), blooming: world.blooming, changes, trodden, cities: world.lines.cities.clone(), ford: world.lines.ford.clone() });
        }
    }

    fn forget(&mut self, keep: impl Fn(&(i32, i32)) -> bool) {
        self.regions.retain(|key, mesh| {
            keep(key) || {
                gl::delete_buffers(&[mesh.vbo]);
                false
            }
        });
    }

    /// Find out once per picture which regions are in view, and the level of
    /// each of their chunks.
    pub fn look(&mut self, view: &View) {
        self.ways = [between(view.fine(), 1.0), between(view.away(), 2.0), [0.0, 0.0, 3.0]];
        self.seen.clear();
        for (key, mesh) in &self.regions {
            let (x, z) = ((key.0 * REGION) as f32, (key.1 * REGION) as f32);
            let side = REGION as f32;
            if !in_view(view.mvp, [x, mesh.index.height[0], z], [x + side, mesh.index.height[1], z + side]) {
                continue;
            }
            let levels: Levels = core::array::from_fn(|i| {
                let level = view.level(key.0 * SIDE + i as i32 % SIDE, key.1 * SIDE + i as i32 / SIDE)?;
                // Until the finest shapes are there, the next ones do.
                Some(if mesh.index.fine { level } else { level.max(1) })
            });
            if levels.iter().any(Option::is_some) {
                self.seen.push((*key, levels));
            }
        }
    }

    /// Draw one kind of surface of what `look` has found. `level` tells the
    /// shader of the land how the shapes move, `draw` gets the buffer, the
    /// first vertex and their number.
    pub fn draw(&self, kind: Kind, mut level: impl FnMut(Morph), mut draw: impl FnMut(u32, u32, u32)) {
        let seen = || self.seen.iter().filter_map(|(key, levels)| Some((self.regions.get(key)?, levels)));
        if kind != Kind::Terrain {
            for (mesh, levels) in seen() {
                mesh.index.runs(levels, None, kind, |first, count| draw(mesh.vbo, first, count));
            }
            return;
        }
        for (k, way) in self.ways.into_iter().enumerate() {
            level(way);
            for (mesh, levels) in seen() {
                mesh.index.runs(levels, Some(k), kind, |first, count| draw(mesh.vbo, first, count));
            }
        }
    }
}

/// A number that differs once somebody has changed a region.
fn stamp(world: &World, (rx, rz): (i32, i32)) -> u32 {
    let changes = world.changes([rx * REGION, rz * REGION], REGION);
    // April only changes the meadow around the lake. Keep the rest of the
    // horizon when the flowers come and go, including on a loaded save.
    let blooming = world.blooming && world.lake().is_some_and(|[x, _, z]| {
        let near = |p, r| p >= r * REGION - 26 && p < (r + 1) * REGION + 26;
        near(x, rx) && near(z, rz)
    });
    let towns = world.lines.cities.iter().fold(0, |sum: u32, c| sum.rotate_left(9) ^ c.mark([rx * REGION, rz * REGION], REGION));
    let towns = towns ^ world.lines.ford.as_ref().map_or(0, |f| f.mark([rx * REGION, rz * REGION], REGION));
    changes.fold(u32::from(blooming) ^ towns, |sum, ([x, y, z], id)| (sum ^ (x ^ y << 10 ^ z << 18) as u32 ^ id as u32).wrapping_mul(0x9E37_79B1).rotate_left(7))
}

fn upload(vertices: &[f32]) -> u32 {
    let mut vbo = [0u32; 1];
    gl::gen_buffers(1, &mut vbo);
    gl::bind_buffer(gl::GL_ARRAY_BUFFER, vbo[0]);
    gl::buffer_data_f32(gl::GL_ARRAY_BUFFER, vertices, gl::GL_STATIC_DRAW);
    vbo[0]
}
