//! Sunflowers turn with the sun all day, and to the lake at night. So they are
//! not part of the land they stand on: each chunk has a buffer with nothing
//! else in it, which is made again every now and then, one after the other.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use super::beckon::{around, between, night, Beckon, CLOSE};
use super::foliage::far;
use super::ChunkBuffer;
use crate::math::{self, V3};
use crate::mesh::sunflower::{self, Plant};
use crate::mesh::{Kind, Ranges};
use crate::world::World;
use libgl_client as gl;

type Key = (i32, i32);

/// Blocks up to which a chunk has every petal, and has petals at all.
const NEAR: f32 = 9.0;
const PETALS: f32 = 52.0;
/// Milliseconds between two chunks that only turn.
const PAUSE: u32 = 90;
/// Numbers in the mesh of a chunk for each of them while the heads turn to
/// somebody, and how far away chunks take part.
const SHARE: usize = 24_000;
const AROUND: f32 = 40.0;
/// How far a head looks aside before it is drawn again, for each level.
const ASIDE: [f32; 3] = [0.035, 0.035, 0.24];

struct Stand {
    plants: Vec<Plant>,
    look: V3,
    /// The way to the lake.
    lake: Option<V3>,
    /// How far around it is there from the sun, while they are between both.
    way: Option<f32>,
    level: u8,
    blooming: bool,
    /// The chunk was built again since.
    stale: bool,
}

#[derive(Default)]
pub struct Field {
    stands: BTreeMap<Key, Stand>,
    pub buffers: BTreeMap<Key, ChunkBuffer>,
    last: u32,
    /// Milliseconds the next chunk has to wait while the heads turn quickly.
    pause: u32,
    beckon: Beckon,
    was: u32,
}

impl Field {
    pub fn changed(&mut self, key: Key) {
        if let Some(stand) = self.stands.get_mut(&key) {
            stand.stale = true;
        }
    }

    pub fn clear(&mut self, traced: &super::traced::Traced) {
        let all: Vec<_> = self.stands.keys().copied().collect();
        all.into_iter().for_each(|key| self.remove(key, traced));
    }

    fn remove(&mut self, key: Key, traced: &super::traced::Traced) {
        self.stands.remove(&key);
        if let Some(old) = self.buffers.remove(&key) {
            traced.gone(old.vbo);
            gl::delete_buffers(&[old.vbo]);
        }
    }

    /// Bring one chunk of those that are drawn up to date.
    pub fn turn(&mut self, world: &World, drawn: &BTreeMap<Key, ChunkBuffer>, traced: &super::traced::Traced, [eye, feet]: [V3; 2], hour: f32, now: u32) {
        // Nothing goes on here while the game is paused.
        let dt = now.wrapping_sub(core::mem::replace(&mut self.was, now)).min(250) as f32;
        let close = self.stands.iter().any(|(key, s)| far(*key, feet) < CLOSE && s.plants.iter().any(|p| p.near(feet, CLOSE)));
        let turned = self.beckon.step(feet, close, hour, dt);
        if let Some(key) = self.stands.keys().find(|key| !drawn.contains_key(key)).copied() {
            return self.remove(key, traced);
        }
        let sun = sunflower::facing(sunflower::step(hour));
        let dark = night(hour);
        let part = |key: &Key| if far(*key, feet) < AROUND { turned } else { dark };
        for (key, s) in &mut self.stands {
            let between = part(key) > 0.0 && part(key) < 1.0;
            s.way = s.lake.filter(|_| between).map(|lake| around(sun, lake, s.way));
        }
        let look = |key: &Key, lake: Option<V3>, way: Option<f32>| lake.map_or(sun, |lake| between(sun, lake, way.unwrap_or_else(|| around(sun, lake, None)), part(key)));
        let quick = turned > 0.0 && turned < 1.0;
        let level = |key: &Key, old: Option<u8>| {
            let far = far(*key, eye);
            // Whoever stands at the border does not make it change all the time.
            let more = |level: u8| if old.is_some_and(|old| old <= level) { 4.0 } else { 0.0 };
            if far < NEAR + more(0) { 0 } else if far < PETALS + more(1) { 1 } else { 2 }
        };
        // What is missing or wrong comes before what looks a little aside.
        let turns = now.wrapping_sub(self.last) >= if quick { self.pause } else { PAUSE };
        let next = drawn.keys().filter(|key| world.chunks.get(key).is_some_and(|c| c.sunflowers)).filter_map(|key| {
            let wants = level(key, self.stands.get(key).map(|s| s.level));
            let aside = self.stands.get(key).map_or(0.0, |s| math::length(math::sub(s.look, look(key, s.lake, s.way))) / ASIDE[s.level as usize]);
            let first = match self.stands.get(key) {
                None => 0,
                Some(s) if s.stale || s.blooming != world.blooming => 0,
                Some(s) if s.level != wants => 1,
                // Nobody sees the small ones turn a little.
                Some(_) if turns && aside >= 1.0 => 2,
                _ => return None,
            };
            // Those that look aside most are next, or they would not turn together.
            Some((first, if first == 2 { -aside } else { far(*key, eye) }, *key, wants))
        });
        let Some((first, _, key, level)) = next.min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))) else { return };
        self.last = now;
        let old = self.stands.remove(&key);
        let way = old.as_ref().and_then(|s| s.way);
        let (plants, lake) = match old {
            Some(old) if first > 0 => (old.plants, old.lake),
            _ => (sunflower::find(world, key.0, key.1), world.lines.lakeward([key.0 * 16 + 8, key.1 * 16 + 8]).map(|[x, z]| math::normalize([x, 0.22, z]))),
        };
        let look = look(&key, lake, way);
        let mut mesh = sunflower::draw(&plants, look, level);
        self.pause = (mesh.len() / SHARE) as u32;
        self.stands.insert(key, Stand { plants, look, lake, way, level, blooming: world.blooming, stale: false });
        if mesh.is_empty() {
            if let Some(old) = self.buffers.remove(&key) {
                traced.gone(old.vbo);
                gl::delete_buffers(&[old.vbo]);
            }
            return;
        }
        let mut ids = [self.buffers.get(&key).map_or(0, |b| b.vbo)];
        if ids[0] == 0 {
            gl::gen_buffers(1, &mut ids);
        }
        let (mut ranges, mut vertices) = (Ranges::default(), Vec::new());
        ranges.append(&mut vertices, &mut mesh, Kind::Terrain);
        gl::bind_buffer(gl::GL_ARRAY_BUFFER, ids[0]);
        gl::buffer_data_f32(gl::GL_ARRAY_BUFFER, &vertices, gl::GL_STATIC_DRAW);
        traced.chunk(ids[0], &vertices, &ranges);
        self.buffers.insert(key, ChunkBuffer { vbo: ids[0], ranges, torches: Vec::new(), water: Vec::new(), bytes: vertices.len() * 4 });
    }
}
