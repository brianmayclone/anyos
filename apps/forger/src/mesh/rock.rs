//! Rock in caves as water leaves it: edges are worn and nooks filled. Only the
//! picture is bent, for walking and digging each cell stays a cube. What
//! somebody dug or built keeps its edges, and so does all that touches it.

use alloc::vec::Vec;

use super::cells::Cells;
use super::vegetation::{hash, unit};
use super::{CHUNK_X, CHUNK_Z, FLOATS_PER_VERTEX as N};
use crate::block;
use crate::math::*;
use crate::world::World;

/// Corners of a chunk to each side.
const WIDE: usize = CHUNK_X + 1;
/// Share of the way to a fully round shape.
const WORN: f32 = 0.85;
/// No wall is quite flat: this far to every side.
const ROUGH: f32 = 0.16;
/// How far a corner goes into the rock, and how far into the air: an eye comes
/// as close as 0.3 to a wall and 0.18 to a ceiling, and nothing nearer to it
/// than `post::NEAR` is drawn.
const MOST: f32 = 0.28;
const OUT: f32 = 0.12;
const DOWN: f32 = 0.0;
/// How far water reaches into the rock beside it.
const UNDER: f32 = 0.06;
/// Part of a tile at its edge that is left out, as in `FS_BLOCK`. Without it the
/// tile next to it shows.
const EDGE: f32 = 1.0 / 128.0;
/// The land above is drawn by `ground`, this much below it caves begin.
const COVER: i32 = 3;

/// Where a corner goes, and where the rock looks there.
type Bend = (V3, V3);

pub struct Rock {
    from: [i32; 2],
    /// One more than the place in `bends`, 0 for a corner that stays.
    corners: Vec<u16>,
    bends: Vec<Bend>,
}

pub(super) fn rock(id: block::Id) -> bool {
    matches!(id, block::STONE | block::LIMESTONE | block::FLOWSTONE | block::MOSS | block::GUANO | block::CAVE_ICE | block::GRAVEL | block::SAND | block::CLAY | block::IRON_ORE | block::COAL_ORE | block::GOLD_ORE | block::DIAMOND_ORE)
}

/// Whether cobble fell down in a cave. Other cobble is a wall.
fn fallen(world: &World, [x, y, z]: [i32; 3]) -> bool {
    let lies = || {
        let free = |[a, b, c]: [i32; 3]| matches!(world.get_block(x + a, y + b, z + c), block::AIR | block::TORCH);
        [[1, 0, 0], [-1, 0, 0], [0, 0, 1], [0, 0, -1], [0, 1, 0]].into_iter().all(free) && rock(world.get_block(x, y - 1, z))
    };
    lies() || world.lines.find(x, z).is_some_and(|f| f.cells.get(&[x, y, z]) == Some(&block::COBBLESTONE))
}

/// What stands or hangs in a cave. Rock around it keeps its height.
fn small(id: block::Id) -> bool {
    matches!(id, block::TORCH | block::GLOWCAP | block::STALACTITE | block::STALAGMITE | block::ICICLE | block::CRYSTAL | block::BONES | block::FERN)
}

/// The mean of all places where the rock ends between the middles of two
/// cells. `full` has one bit for each of the cells x + 2 y + 4 z.
fn bend(full: u8) -> Bend {
    let has = |i: usize| full >> i & 1 == 1;
    let (mut sum, mut many, mut out) = ([0.0; 3], 0.0, [0.0; 3]);
    for i in 0..8 {
        let at: V3 = core::array::from_fn(|k| (i >> k & 1) as f32 - 0.5);
        if has(i) {
            out = sub(out, at);
        }
        for k in (0..3).filter(|k| i >> k & 1 == 0 && has(i) != has(i | 1 << k)) {
            let mut mid = at;
            mid[k] = 0.0;
            sum = add(sum, mid);
            many += 1.0;
        }
    }
    let out = if dot(out, out) > 0.01 { normalize(out) } else { [0.0; 3] };
    (scale(sum, WORN / f32::max(many, 1.0)), out)
}

/// A way along an axis within its limits. `out` is where the air is. A corner
/// of a floor may belong to a `ceiling` as well.
fn kept(axis: usize, out: f32, way: f32, ceiling: bool) -> f32 {
    let free = |sign: f32| {
        let down = axis == 1 && sign < 0.0;
        if out * sign < -0.2 && !(down && ceiling) { MOST } else if down { DOWN } else { OUT }
    };
    way.clamp(-free(-1.0), free(1.0))
}

/// What four cells of one height are.
#[derive(Clone, Copy, Default)]
struct Layer {
    full: u8,
    small: bool,
    air: bool,
    wet: bool,
    other: bool,
}

impl Rock {
    /// `None` where no corner is bent, as in most chunks.
    pub fn new(world: &World, cells: &Cells, cx: i32, cz: i32, high: usize) -> Option<Self> {
        let from = [cx * CHUNK_X as i32, cz * CHUNK_Z as i32];
        let mut this = Self { from, corners: Vec::new(), bends: Vec::new() };
        let line = (0..4).any(|i| world.lines.leg(from[0] - 1 + i % 2 * 17, from[1] - 1 + i / 2 * 17).is_some());
        let table: [Bend; 256] = core::array::from_fn(|i| bend(i as u8));
        for (x, z) in (0..WIDE).flat_map(|z| (0..WIDE).map(move |x| (from[0] + x as i32, from[1] + z as i32))) {
            let four = [0, 1, 2, 3].map(|i| [x - 1 + i % 2, z - 1 + i / 2]);
            let land = four.iter().map(|c| world.natural(c[0], c[1])).min().unwrap_or(0);
            // Walls of a railway tunnel are hewn, bricks lie on them.
            let bored = if line { four.iter().find_map(|c| world.lines.bore(c[0], c[1])).map(|b| b.y - 1..b.y + 8) } else { None };
            // Two layers of four cells, the upper one becomes the lower one.
            let layer = |y: i32| {
                let mut of = Layer::default();
                for (i, [x, z]) in four.iter().enumerate() {
                    let id = cells.get(*x, y, *z);
                    let rock = rock(id) || id == block::COBBLESTONE && fallen(world, [*x, y, *z]);
                    of.full |= (rock as u8) << (i % 2 + i / 2 * 4);
                    of.small |= small(id);
                    of.air |= id == block::AIR || small(id);
                    of.wet |= id == block::WATER;
                    of.other |= !(rock || small(id) || id == block::AIR || id == block::WATER);
                }
                of
            };
            let dug = |y: i32| four.iter().any(|c| world.modifications.get(&(c[0], y, c[1])).is_some_and(|id| !small(*id)));
            let mut below = layer(0);
            for y in 1..(land - COVER).min(high as i32) {
                let above = layer(y);
                let (low, upper) = (core::mem::replace(&mut below, above), above);
                let full = low.full | upper.full << 2;
                // Rock goes to the side there and takes the surface of the water along.
                let shore = (low.wet || upper.wet) && (low.air || upper.air);
                if full == 0 || full == 255 || low.other || upper.other || table[full as usize].1 == [0.0; 3] || bored.as_ref().is_some_and(|b| b.contains(&y)) || dug(y - 1) || dug(y) {
                    continue;
                }
                let (mut way, out) = table[full as usize];
                // Level floors stay, somebody walks on them.
                if way != [0.0; 3] || out[1] < 0.9 {
                    let own = hash(x, y, z);
                    let ceiling = full >> 2 & !full & 0b0011_0011 != 0;
                    way = core::array::from_fn(|k| kept(k, out[k], way[k] + (unit(own, k as u32 * 8) - 0.5) * 2.0 * ROUGH, ceiling));
                }
                if low.small || upper.small || shore {
                    way[1] = 0.0;
                }
                let bend = (way, out);
                if this.corners.is_empty() {
                    this.corners.resize(WIDE * WIDE * (high + 1), 0);
                }
                this.bends.push(bend);
                let at = this.at([x, y, z])?;
                this.corners[at] = this.bends.len() as u16;
            }
        }
        (!this.bends.is_empty()).then_some(this)
    }

    fn at(&self, [x, y, z]: [i32; 3]) -> Option<usize> {
        let (x, z) = (x - self.from[0], z - self.from[1]);
        let inside = 0..WIDE as i32;
        let at = (y.max(0) as usize * WIDE + z as usize) * WIDE + x as usize;
        (inside.contains(&x) && inside.contains(&z) && y >= 0 && at < self.corners.len()).then_some(at)
    }

    fn corner(&self, at: [i32; 3]) -> Option<&Bend> {
        self.bends.get((self.corners[self.at(at)?] as usize).wrapping_sub(1))
    }

    /// Whether a face has a corner that moves. It has to be drawn alone.
    pub fn bent(&self, [x, y, z]: [i32; 3], face: usize) -> bool {
        let n = super::FACE_NORMALS[face];
        (0..8).map(|i| [i & 1, i >> 1 & 1, i >> 2]).any(|d| {
            let on = (0..3).all(|k| n[k] == 0.0 || (n[k] > 0.0) == (d[k] == 1));
            on && self.corner([x + d[0], y + d[1], z + d[2]]).is_some_and(|b| b.0 != [0.0; 3])
        })
    }

    /// Take the corners of water along with those of the rock around it, and a
    /// little further, so that no gap is ever seen.
    pub fn carry(&self, water: &mut [f32]) {
        for v in water.chunks_exact_mut(N) {
            let at = [v[0], v[1], v[2]].map(|v| floor(v + 0.5));
            if let Some((way, out)) = self.corner(at).filter(|_| (0..3).all(|k| (v[k] - at[k] as f32).abs() < 0.001)) {
                v[0] += way[0] - out[0] * UNDER;
                v[2] += way[2] - out[2] * UNDER;
            }
        }
    }

    /// Move the corners, once the light of all faces is known.
    pub fn wear(&self, vertices: &mut [f32]) {
        for side in vertices.chunks_exact_mut(3 * N).filter(|side| side[3] >= 0.0) {
            let bends: [Option<&Bend>; 3] = core::array::from_fn(|i| {
                let p = &side[i * N..i * N + 3];
                let at = [p[0], p[1], p[2]].map(|v| floor(v + 0.5));
                (0..3).all(|k| (p[k] - at[k] as f32).abs() < 0.001).then(|| self.corner(at)).flatten()
            });
            if bends.iter().flatten().all(|b| b.0 == [0.0; 3]) {
                continue;
            }
            // The shader lays the tile over the world along the axis of a face.
            // A bent one takes the same piece of it along.
            let n: V3 = [side[6], side[7], side[8]];
            let low: V3 = core::array::from_fn(|k| (0..3).map(|i| side[i * N + k]).fold(f32::MAX, f32::min));
            let tile = [3, 4].map(|k| floor((0..3).map(|i| side[i * N + k]).sum::<f32>() / 3.0 * [16.0, 8.0][k - 3]) as f32);
            for (v, bend) in side.chunks_exact_mut(N).zip(bends) {
                let [x, y, z]: V3 = core::array::from_fn(|k| v[k] - low[k]);
                let (s, t) = (if n[0] != 0.0 { z } else { x }, if n[1] != 0.0 { z } else { 1.0 - y });
                v[3] = -(tile[0] + s.clamp(EDGE, 1.0 - EDGE)) / 16.0;
                v[4] = (tile[1] + t.clamp(EDGE, 1.0 - EDGE)) / 8.0;
                if let Some((way, out)) = bend {
                    (0..3).for_each(|k| v[k] += way[k]);
                    v[6..9].copy_from_slice(out);
                }
            }
        }
    }
}

#[test]
fn rock_bends_by_what_lies_around() {
    // Level rock stays where it is and looks up.
    assert_eq!(bend(0b0011_0011), ([0.0; 3], [0.0, 1.0, 0.0]));
    // A lone cell is worn off, a lone hole filled, and they look apart.
    let (out, nook) = (bend(0b0000_0001), bend(0b1111_1110));
    assert!(out.0 == nook.0 && out.0.iter().all(|v| (*v + WORN / 3.0).abs() < 1e-5));
    assert!(dot(out.1, nook.1) < -0.99);
}

#[test]
fn worn_rock_has_no_cracks() {
    use super::FACE_NORMALS;
    let mut world = World::with_land(42, 9);
    for (x, z) in [(0, 0), (64, 0), (0, 64), (64, 64)] {
        world.ensure_chunks_around(x, z, 2);
    }
    let make = |cx: i32, cz: i32| {
        let high = world.chunks.get(&(cx, cz)).unwrap().max_y + 1;
        Rock::new(&world, &Cells::new(&world, cx, cz, high), cx, cz, high)
    };
    let moved = |rock: &Option<Rock>, at: [i32; 3]| rock.as_ref().and_then(|r| r.corner(at)).copied();
    let keys: Vec<(i32, i32)> = world.chunks.keys().copied().filter(|k| world.enclosed(k.0, k.1)).collect();
    let (mut bent, mut whole, mut shared, mut wet) = (0, 0, 0, 0);
    for &(cx, cz) in &keys {
        let rock = make(cx, cz);
        let Some(some) = &rock else { continue };
        let mesh = super::build_chunk_mesh(&world, cx, cz);
        let solid = &mesh.vertices[..mesh.solid_vertex_count as usize * N];
        bent += solid.chunks_exact(3 * N).filter(|t| t[3] < 0.0 && t[9] == 0.0).count();
        // No face drawn in one piece passes over a corner that has moved.
        for t in solid.chunks_exact(3 * N).filter(|t| t[3] >= 0.0 && FACE_NORMALS.iter().any(|n| n[..] == t[6..9])) {
            let p: [V3; 3] = core::array::from_fn(|i| [t[i * N], t[i * N + 1], t[i * N + 2]]);
            if p.iter().flatten().any(|v| *v != floor(*v) as f32) || p[0][1] > 60.0 {
                continue;
            }
            whole += 1;
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                let way = sub(p[b], p[a]);
                let steps = way.iter().fold(0.0, |m: f32, v| m.max(v.abs())) as i32;
                // Diagonals cross no other corner of a single cell.
                for k in 0..=steps {
                    let at: V3 = core::array::from_fn(|i| p[a][i] + way[i] * k as f32 / steps as f32);
                    if at.iter().all(|v| *v == floor(*v) as f32) {
                        let bend = some.corner(at.map(floor));
                        assert!(bend.is_none_or(|b| b.0 == [0.0; 3]), "{at:?} in {p:?}");
                    }
                }
            }
        }
        // Water ends where the rock begins, and not before.
        let (first, count) = mesh.ranges.all(super::Kind::Water);
        let water = &mesh.vertices[first as usize * N..(first + count) as usize * N];
        for t in water.chunks_exact(3 * N).filter(|t| t[7] > 0.9 && t[1] < 60.0) {
            let p: [V3; 3] = core::array::from_fn(|i| [t[i * N], t[i * N + 1], t[i * N + 2]]);
            let on = p.map(|p| p.map(|v| floor(v + 0.5)));
            for (p, at) in p.iter().zip(on) {
                let Some((way, out)) = some.corner(at) else { continue };
                // Seen from the water the rock begins before the water ends.
                let over = (0..3).step_by(2).map(|k| (at[k] as f32 + way[k] - p[k]) * out[k]).sum::<f32>();
                assert!(way[1] == 0.0 && over >= 0.0, "{at:?} {way:?} {p:?}");
                wet += (over > 0.0) as u32;
            }
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                let way: [i32; 3] = core::array::from_fn(|k| on[b][k] - on[a][k]);
                let steps = way.iter().fold(0, |m, v| m.max(v.abs()));
                for k in (1..steps).filter(|k| way.iter().all(|w| w * k % steps == 0)) {
                    let at = core::array::from_fn(|i| on[a][i] + way[i] * k / steps);
                    assert!(some.corner(at).is_none_or(|b| b.0 == [0.0; 3]), "water passes {at:?}");
                }
            }
        }
        // Both chunks at a border agree.
        for (next, x, z) in [((cx + 1, cz), 16, 0), ((cx, cz + 1), 0, 16)] {
            if !keys.contains(&next) {
                continue;
            }
            let other = make(next.0, next.1);
            for (k, y) in (0..=16).flat_map(|k| (1..60).map(move |y| (k, y))) {
                let at = [cx * 16 + if x == 16 { 16 } else { k }, y, cz * 16 + if z == 16 { 16 } else { k }];
                assert_eq!(moved(&rock, at), moved(&other, at), "{at:?}");
                shared += moved(&rock, at).is_some() as u32;
            }
        }
    }
    assert!(bent > 1000 && whole > 100 && shared > 50 && wet > 50, "{bent} {whole} {shared} {wet}");
}

#[test]
fn rock_beside_a_tunnel_stays_hewn() {
    use crate::land;
    let mut world = World::with_land(land::mix(42), land::NEWEST);
    let [hx, _, hz] = world.lines.home().unwrap();
    let leg = world.lines.leg(hx + 9, hz).unwrap();
    // In the middle of a tunnel, some steps from both ends.
    let deep = |s: i32| (s - 12..=s + 12).all(|s| { let [x, z] = leg.column(s); world.lines.bore(x, z).is_some_and(|b| b.mouth == [false; 2]) });
    let [x, z] = leg.column((12..leg.long() - 12).find(|s| deep(*s)).unwrap());
    world.ensure_chunks_around(x, z, 2);
    let y = world.lines.bore(x, z).unwrap().y;
    let (cx, cz) = (x >> 4, z >> 4);
    let high = world.chunks.get(&(cx, cz)).unwrap().max_y + 1;
    let rock = Rock::new(&world, &Cells::new(&world, cx, cz, high), cx, cz, high);
    for (a, b, up) in (-2..=3).flat_map(|a| (-2..=3).flat_map(move |b| (0..=6).map(move |up| (a, b, up)))) {
        let at = [x + a, y + up, z + b];
        // Corners with a column that belongs to the tunnel.
        if (0..4).any(|i| world.lines.bore(at[0] - i % 2, at[2] - i / 2).is_some()) {
            assert!(rock.as_ref().and_then(|r| r.corner(at)).is_none(), "{at:?}");
        }
    }
}

#[test]
fn no_eye_gets_behind_worn_rock() {
    let mut world = World::with_land(42, 9);
    world.ensure_chunks_around(8, 8, 3);
    // Of a player: half the width, the height, and the eyes.
    let (half, tall, eyes) = (0.3, 1.8, 1.62);
    let (mut places, mut close) = (0, f32::MAX);
    for (cx, cz) in (0..25).map(|i| (i % 5 - 2, i / 5 - 2)) {
        let mesh = super::build_chunk_mesh(&world, cx, cz);
        let solid = &mesh.vertices[..mesh.solid_vertex_count as usize * N];
        let mut near: alloc::collections::BTreeMap<[i32; 3], Vec<[V3; 3]>> = Default::default();
        let high = world.chunks.get(&(cx, cz)).unwrap().max_y + 1;
        let Some(rock) = Rock::new(&world, &Cells::new(&world, cx, cz, high), cx, cz, high) else { continue };
        let fine = |p: V3| p.map(|v| floor(v * 1000.0 + 0.5));
        let ends: alloc::collections::BTreeSet<[i32; 3]> = (0..rock.corners.len()).filter(|i| rock.corners[*i] > 0).map(|i| {
            let at = [cx * 16 + (i % WIDE) as i32, (i / WIDE / WIDE) as i32, cz * 16 + (i / WIDE % WIDE) as i32];
            fine(add(at.map(|v| v as f32), rock.corner(at).unwrap().0))
        }).collect();
        // Only worn rock, not what hangs from it.
        for t in solid.chunks_exact(3 * N).filter(|t| t[3] < 0.0 && t[9] == 0.0) {
            let p: [V3; 3] = core::array::from_fn(|i| [t[i * N], t[i * N + 1], t[i * N + 2]]);
            if !p.iter().any(|p| ends.contains(&fine(*p))) {
                continue;
            }
            near.entry(core::array::from_fn(|k| floor((p[0][k] + p[1][k] + p[2][k]) / 3.0))).or_default().push(p);
        }
        let free = |at: V3| {
            let (low, high) = ([at[0] - half + 0.001, at[1] + 0.001, at[2] - half + 0.001].map(floor), [at[0] + half - 0.001, at[1] + tall - 0.001, at[2] + half - 0.001].map(floor));
            (low[0]..=high[0]).all(|x| (low[1]..=high[1]).all(|y| (low[2]..=high[2]).all(|z| world.get_block(x, y, z) == block::AIR)))
        };
        for (x, y, z) in (1..15).flat_map(|x| (12..50).flat_map(move |y| (1..15).map(move |z| (cx * 16 + x, y, cz * 16 + z)))) {
            if world.get_block(x, y, z) != block::AIR || !(0..27).any(|i| near.contains_key(&[x + i % 3 - 1, y + i / 3 % 3 - 1, z + i / 9 - 1])) {
                continue;
            }
            // Against each wall and in each nook, on the floor and at the ceiling.
            for (a, b, c) in (0..18).map(|i| ([half, 0.5, 1.0 - half][i % 3], [half, 0.5, 1.0 - half][i / 3 % 3], [0.0, 2.0 - tall][i / 9])) {
                let foot = [x as f32 + a, y as f32 - 1.0 + c, z as f32 + b];
                if !free(foot) {
                    continue;
                }
                places += 1;
                let eye = add(foot, [0.0, eyes, 0.0]);
                let middle = [x, y, z].map(|v| v as f32 + 0.5);
                for t in (0..27).filter_map(|i| near.get(&[x + i % 3 - 1, y + i / 3 % 3 - 1, z + i / 9 - 1])).flatten() {
                    // On a ray to the middle of the cell or close to the eye.
                    let n = normalize(cross(sub(t[1], t[0]), sub(t[2], t[0])));
                    let on = |p: V3| (0..3).all(|i| dot(cross(sub(t[(i + 1) % 3], t[i]), sub(p, t[i])), n) >= -1e-4);
                    let (from, to) = (dot(sub(eye, t[0]), n), dot(sub(middle, t[0]), n));
                    if from * to < 0.0 {
                        let hit = add(eye, scale(sub(middle, eye), from / (from - to)));
                        assert!(!on(hit), "behind {t:?} at {eye:?}");
                    }
                    if on(sub(eye, scale(n, from))) {
                        close = close.min(from.abs());
                    }
                }
            }
        }
    }
    assert!(places > 1000 && close > 0.17, "{places} places, {close}");
}

#[test]
fn walls_beside_a_find_stay_straight() {
    let mut world = World::with_land(42, 9);
    let (x0, z0) = world.start;
    let all: Vec<_> = (-8..8).flat_map(|i| (-8..8).map(move |j| (i, j))).filter_map(|(i, j)| world.lines.find(x0 + i * 64, z0 + j * 64)).collect();
    let find = all.iter().find(|f| f.cells.values().filter(|id| **id == block::COBBLESTONE).count() > 3).unwrap();
    let [x, y, z] = find.at;
    world.ensure_chunks_around(x, z, 2);
    // A wall as buildings of the land have them, which nobody has put there.
    let wall = |i: i32| [x + 6 + i % 4, y + i / 4, z + 5];
    for (c, id) in (0..12).map(|i| (wall(i), block::COBBLESTONE)).chain((0..12).flat_map(|i| [-1, 1].map(|d| ([wall(i)[0], wall(i)[1], z + 5 + d], block::AIR)))) {
        world.chunks.get_mut(&(c[0] >> 4, c[2] >> 4)).unwrap().set((c[0] & 15) as usize, c[1] as usize, (c[2] & 15) as usize, id);
    }
    assert!((0..12).all(|i| !fallen(&world, wall(i))));
    let heap: Vec<_> = find.cells.iter().filter(|(_, id)| **id == block::COBBLESTONE).map(|(c, _)| *c).collect();
    assert!(heap.iter().all(|c| fallen(&world, *c)));
    let moved = |c: [i32; 3]| {
        let (cx, cz) = (c[0] >> 4, c[2] >> 4);
        let high = world.chunks.get(&(cx, cz)).unwrap().max_y + 1;
        let rock = Rock::new(&world, &Cells::new(&world, cx, cz, high), cx, cz, high);
        (0..6).any(|face| rock.as_ref().is_some_and(|r| r.bent(c, face)))
    };
    assert!((0..12).all(|i| !moved(wall(i))) && heap.iter().any(|c| moved(*c)));
}
