//! Light of torches, lamps and lava on all that lies around them, for
//! pictures without a card for 3D. With one the shader reckons it for every
//! pixel, see `render/glow.rs`. Here each corner gets its share once, when the
//! chunk is built.

use alloc::vec::Vec;

use super::{block, CHUNK_X, CHUNK_Z, FLOATS_PER_VERTEX};
use crate::math::*;
use crate::world::World;

/// Cells that light gets across, and a straight and a diagonal step of it.
const REACH: i32 = block::FIRELIGHT;
const STRAIGHT: u8 = 5;
const ACROSS: u8 = 7;
const LIMIT: u8 = REACH as u8 * STRAIGHT;
const WIDE: i32 = CHUNK_X as i32 + 2 * REACH + 2;
const DARK: u8 = u8::MAX;
/// Above the light of the sky stands that of fire in so many steps, see
/// `VS_BLOCK`. No light of a corner is as large as the unit.
const STEPS: f32 = 60.0;
const ABOVE: f32 = 8.0;

/// Known once the renderer has started, before it asks for any land.
static WANTED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

pub fn want(yes: bool) {
    WANTED.store(yes, core::sync::atomic::Ordering::Relaxed);
}

pub(super) fn wanted() -> bool {
    WANTED.load(core::sync::atomic::Ordering::Relaxed)
}

/// Where light comes from in a cell, if it shines on others.
pub(super) fn flame(world: &World, id: block::Id, [x, y, z]: [i32; 3]) -> Option<V3> {
    let at = |dx: f32, dy: f32, dz: f32| Some([x as f32 + dx, y as f32 + dy, z as f32 + dz]);
    let open = || !block::is_solid(world.seen(x, y + 1, z));
    match id {
        block::TORCH => at(0.5, 0.8, 0.5),
        block::CANDLE => at(0.5, 0.5, 0.5),
        block::LANTERN => at(0.5, 0.3, 0.5),
        block::LAMP_ON => Some(super::lamp_glow(world, x, y, z)),
        block::GLOWCAP if (x * 3 + z) % 4 != 0 => at(0.5, 0.5, 0.5),
        // The fire of a generator shines out of its door.
        block::MELT => at(0.5, 1.0, 0.5),
        block::SLAG if open() && (x + z) % 2 == 0 => at(0.5, 1.1, 0.5),
        // A lake of it shines from a few places.
        block::LAVA if x % 4 == 0 && z % 4 == 0 && world.seen(x, y + 1, z) == block::AIR => at(0.5, 1.4, 0.5),
        id if block::fuel(id).is_some_and(|n| n > 0) => at(0.75, 0.35, 0.97),
        _ => None,
    }
}

pub struct Firelight {
    from: [i32; 3],
    high: i32,
    /// How far light has come to a cell, in fifths of a cell.
    way: Vec<u8>,
}

impl Firelight {
    /// `None` where no fire is near.
    pub fn new(world: &World, cx: i32, cz: i32) -> Option<Self> {
        let (x0, z0) = (cx * CHUNK_X as i32 - REACH - 1, cz * CHUNK_Z as i32 - REACH - 1);
        let mut flames: Vec<[i32; 3]> = Vec::new();
        for (x, z) in (0..WIDE * WIDE).map(|i| (x0 + i % WIDE, z0 + i / WIDE)) {
            let Some(chunk) = world.chunks.get(&(x >> 4, z >> 4)) else { continue };
            for y in 1..=chunk.max_y {
                let id = chunk.get((x & 15) as usize, y, (z & 15) as usize);
                // Most cells are of a kind that never shines.
                if id == block::AIR || id == block::STONE {
                    continue;
                }
                flames.extend(flame(world, id, [x, y as i32, z]).map(|p| p.map(floor)));
                // Flames of a camp are drawn with the smoke, not with the land.
                if block::item(id) == block::CAMPFIRE && block::is_light_source(id) {
                    flames.push([x, y as i32, z]);
                }
            }
        }
        let low = flames.iter().map(|f| f[1]).min()? - REACH;
        let high = flames.iter().map(|f| f[1]).max()? + REACH + 1 - low;
        let mut this = Self { from: [x0, low, z0], high, way: alloc::vec![DARK; (WIDE * WIDE * high) as usize] };
        let mut queues: Vec<Vec<[i32; 3]>> = alloc::vec![Vec::new(); (LIMIT + ACROSS) as usize + 1];
        for flame in flames {
            this.reach(flame, 0, &mut queues);
        }
        let open = |c: [i32; 3]| {
            let id = world.get_block(c[0], c[1], c[2]);
            block::is_transparent(id) && (block::item(id) != block::DOOR || block::set(id).is_some_and(|s| s.open))
        };
        for way in 0..LIMIT {
            while let Some(c) = queues[way as usize].pop() {
                if this.index(c).is_none_or(|i| this.way[i] != way) {
                    continue;
                }
                for (axis, sign) in (0..6).map(|i| (i / 2, i as i32 % 2 * 2 - 1)) {
                    let mut ahead = c;
                    ahead[axis] += sign;
                    if !open(ahead) {
                        continue;
                    }
                    this.reach(ahead, way + STRAIGHT, &mut queues);
                    for turn in [-1, 1] {
                        let (mut beside, mut both) = (c, ahead);
                        beside[(axis + 1) % 3] += turn;
                        both[(axis + 1) % 3] += turn;
                        if open(beside) && open(both) {
                            this.reach(both, way + ACROSS, &mut queues);
                        }
                    }
                }
            }
        }
        Some(this)
    }

    fn index(&self, c: [i32; 3]) -> Option<usize> {
        let [x, y, z] = [0, 1, 2].map(|k| c[k] - self.from[k]);
        let inside = (0..WIDE).contains(&x) && (0..WIDE).contains(&z) && (0..self.high).contains(&y);
        inside.then(|| ((y * WIDE + z) * WIDE + x) as usize)
    }

    fn reach(&mut self, c: [i32; 3], way: u8, queues: &mut [Vec<[i32; 3]>]) {
        if let Some(i) = self.index(c).filter(|i| way < self.way[*i]) {
            self.way[i] = way;
            queues[way as usize].push(c);
        }
    }

    /// From 1 beside a flame to 0 where its light ends.
    fn cell(&self, c: [i32; 3]) -> Option<f32> {
        let way = self.way[self.index(c)?];
        (way != DARK).then(|| {
            let near = 1.0 - (way as f32 / LIMIT as f32).min(1.0);
            near * near * (0.55 + 0.45 * near)
        })
    }

    /// Whether the light on a face differs from place to place.
    pub(super) fn shines(&self, [x, y, z]: [i32; 3], face: usize) -> bool {
        let n = super::FACE_NORMALS[face].map(|n| n as i32);
        self.cell([x + n[0], y + n[1], z + n[2]]).is_some_and(|l| l > 0.0)
    }

    /// Light that comes to a point of a surface from in front of it.
    fn at(&self, p: V3, n: V3) -> f32 {
        let q: V3 = core::array::from_fn(|k| p[k] + n[k] * 0.5 - 0.5);
        let low = q.map(floor);
        let (mut sum, mut all) = (0.0, 0.0);
        for i in 0..8 {
            let d = [i & 1, i >> 1 & 1, i >> 2];
            let weight: f32 = (0..3).map(|k| { let part = q[k] - low[k] as f32; if d[k] == 1 { part } else { 1.0 - part } }).product();
            if weight > 0.001 {
                if let Some(light) = self.cell([0, 1, 2].map(|k| low[k] + d[k])) {
                    (sum, all) = (sum + light * weight, all + weight);
                }
            }
        }
        if all > 0.0 { sum / all } else { 0.0 }
    }

    /// Put it into the light values of all corners.
    pub fn mark(&self, vertices: &mut [f32]) {
        for v in vertices.chunks_exact_mut(FLOATS_PER_VERTEX).filter(|v| (0.0..ABOVE).contains(&v[5])) {
            let light = self.at([v[0], v[1], v[2]], normalize([v[6], v[7], v[8]]));
            v[5] += ABOVE * floor(light * STEPS + 0.5) as f32;
        }
    }
}

#[cfg(test)]
fn cave() -> World {
    let mut world = World::with_land(42, 9);
    world.ensure_chunks_around(8, 8, 2);
    for (x, y, z) in (2..30).flat_map(|x| (20..28).flat_map(move |y| (2..14).map(move |z| (x, y, z)))) {
        let wall = x == 2 || x == 29 || y == 20 || y == 27 || z == 2 || z == 13;
        world.set_block(x, y, z, if wall { block::STONE } else { block::AIR });
    }
    world
}

#[test]
fn fire_lights_what_is_near_and_nothing_behind_a_wall() {
    let mut world = cave();
    assert!(Firelight::new(&world, 0, 0).is_none_or(|f| f.at([13.0, 21.0, 8.0], [0.0, 1.0, 0.0]) == 0.0));
    world.set_block(13, 21, 8, block::TORCH);
    let light = |world: &World, x: f32| Firelight::new(world, 0, 0).unwrap().at([x, 21.0, 8.5], [0.0, 1.0, 0.0]);
    let steps = [12.5, 10.5, 8.5, 6.5].map(|x| light(&world, x));
    assert!(steps.windows(2).all(|s| s[0] > s[1]) && steps[0] > 0.6 && steps[3] > 0.0, "{steps:?}");
    for (y, z) in (21..27).flat_map(|y| (3..13).map(move |z| (y, z))) {
        world.set_block(9, y, z, block::STONE);
    }
    assert_eq!(light(&world, 8.0), 0.0);
}

#[test]
fn firelight_has_no_edge_between_chunks() {
    let mut world = cave();
    world.set_block(13, 21, 8, block::TORCH);
    let [west, east] = [0, 1].map(|cx| Firelight::new(&world, cx, 0).unwrap());
    let mut lit = 0;
    for (y, z) in (21..27).flat_map(|y| (3..14).map(move |z| (y as f32, z as f32))) {
        for n in [[0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, -1.0]] {
            let [a, b] = [&west, &east].map(|f| f.at([16.0, y, z], n));
            assert!((a - b).abs() < 1e-5, "{a} {b} at {y} {z}");
            lit += (a > 0.0) as u32;
        }
    }
    assert!(lit > 50);
}

#[test]
fn firelight_keeps_the_light_of_the_sky() {
    let mut world = cave();
    world.set_block(13, 21, 8, block::TORCH);
    let mut v = [12.0, 21.0, 8.0, 0.0, 0.0, 0.55, 0.0, 1.0, 0.0, 0.0];
    Firelight::new(&world, 0, 0).unwrap().mark(&mut v);
    let fire = floor(v[5] / ABOVE) as f32;
    assert!(fire > 20.0 && fire <= STEPS && (v[5] - fire * ABOVE - 0.55).abs() < 1e-3);
}
