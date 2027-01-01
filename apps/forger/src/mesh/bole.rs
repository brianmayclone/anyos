//! The stem of a grown tree around the eye: it leans and bends a little, gets
//! thinner upwards and stands on roots that run out into the ground.

use super::vegetation::{hash, unit};
use super::{block, push_vertex, textures, Vec, World};
use crate::math::*;
use crate::relief::Slope;
use core::f32::consts::TAU;

const SIDES: usize = 12;
const ROOT_ROWS: usize = 6;
type Ring = [V3; SIDES];
/// Rings to a block.
const RINGS: i32 = 2;

pub struct Bole {
    seed: u32,
    foot: V3,
    height: f32,
    spruce: bool,
}

impl Bole {
    pub fn new([x, base, z]: [i32; 3], top: i32, spruce: bool) -> Self {
        Self { seed: hash(x, base, z), foot: [x as f32 + 0.5, base as f32, z as f32 + 0.5], height: (top - base) as f32, spruce }
    }

    /// Its middle at a height, also above its end, where the leader goes on.
    pub fn middle(&self, y: f32) -> V3 {
        let t = (y - self.foot[1]) / self.height;
        let k = t.clamp(0.0, 1.35);
        // A bow that is over where the crown begins.
        let arch = sin_cos(t.clamp(0.0, 1.0) * core::f32::consts::PI).0;
        let bow = arch * (self.height / 5.0).min(1.0) * if self.spruce { 0.085 } else { 0.16 };
        let (s, c) = sin_cos(unit(self.seed, 16) * TAU);
        [self.foot[0] + (unit(self.seed, 0) - 0.5) * 0.33 * k + c * bow, y, self.foot[2] + (unit(self.seed, 8) - 0.5) * 0.33 * k + s * bow]
    }

    /// Absolute height of the last full ring, where the oak forks.
    pub fn fork(&self) -> f32 {
        let start = self.height * (0.45 + 0.14 * unit(self.seed, 12));
        let level = (start * RINGS as f32 + 0.5) as i32;
        self.foot[1] + (level as f32 / RINGS as f32).max(1.5).min(self.height)
    }

    pub fn attachment(&self, y: f32) -> V3 {
        self.middle(y.clamp(self.foot[1] + 0.35, self.foot[1] + self.height))
    }

    pub fn radius(&self, y: f32) -> f32 {
        let t = ((y - self.foot[1]) / self.height).clamp(0.0, 1.3);
        // A young tree is slim.
        let age = (0.3 + 0.14 * self.height).min(1.0) * (0.86 + 0.28 * unit(self.seed, 24));
        age * if self.spruce { (0.27 * (1.0 - 0.97 * t) * (1.0 - 0.32 * t)).max(0.012) } else { (0.33 - 0.17 * t).max(0.05) }
    }

    /// Each buttress grows from the same rings as the stem. The ribs narrow
    /// above the soil and recede again below it, even on an exposed bank.
    fn ring(&self, level: i32, meadow: bool) -> Ring {
        let over = level as f32 / RINGS as f32;
        let y = self.foot[1] + over;
        let mid = self.middle(y);
        let radius = self.radius(y);
        let phase = unit(self.seed, 4) * TAU;
        let flare = 1.0 / (1.0 + 3.8 * over * over);
        core::array::from_fn(|i| {
            let angle = phase + i as f32 * TAU / SIDES as f32;
            let (s, c) = sin_cos(angle);
            let knots = sin_cos(angle * 2.0 + over * 1.9).0 * 0.045
                + sin_cos(angle * 3.0 - over * 2.7).0 * 0.03;
            let r = if self.spruce {
                radius * (1.0 + knots * 0.35 + flare * 0.12)
            } else {
                let rib = unit(hash(self.seed as i32, i as i32, 111), 8);
                let reach = 0.84 + 0.16 * sin_cos(angle + unit(self.seed, 12) * TAU).0;
                radius * (1.0 + knots + flare * (0.34 + 0.36 * rib * rib * reach))
            };
            // Keep the basal flare inside the trunk cell beside a cut.
            let shift = (mid[0] - self.foot[0]).abs().max((mid[2] - self.foot[2]).abs());
            let r = if meadow || level > 1 { r } else { r.min(0.49 - shift) };
            [mid[0] + c * r, y, mid[2] + s * r]
        })
    }

    fn normals(below: &Ring, ring: &Ring, above: &Ring) -> Ring {
        core::array::from_fn(|i| {
            let around = sub(ring[(i + 1) % SIDES], ring[(i + SIDES - 1) % SIDES]);
            normalize(cross(sub(above[i], below[i]), around))
        })
    }

    /// A spruce widens into one smooth collar, with twice as many sides
    /// just where the silhouette meets the ground. Fit each rim point to
    /// its own triangle, then return to the upright trunk over half a metre.
    fn collar(&self, out: &mut Vec<f32>, world: &World, deep: f32, stem: &Ring, next: &Ring) -> Ring {
        const N: usize = SIDES * 2;
        let [x, y, z] = cell(self.foot);
        let slope = Slope::of(world, x, z).filter(|s| s.cell == y - 1);
        let radius = self.radius(self.foot[1]);
        let phase = unit(self.seed, 4) * TAU;
        let (u, v, s, t) = textures::block_uv(textures::PINE_BARK);
        let mid = (v + t) * 0.5;
        let mut rim = [[0.; 3]; N];
        let mut under = rim;
        let mut shoulder = rim;
        for i in 0..N {
            let (dz, dx) = sin_cos(phase + i as f32 * TAU / N as f32);
            // A slight oval rather than separate buttresses. Stay inside
            // this cell even beside an excavated block.
            let spread = [dx * radius * 1.36, 0.0, dz * radius * 1.31];
            let mut p = add(self.foot, spread);
            let floor = slope.map_or(y as f32, |tile| tile.at(p[0] - x as f32, p[2] - z as f32));
            p[1] = (floor + 0.025).min(y as f32 + 0.12);
            rim[i] = p;
            under[i] = [p[0], floor.min(p[1]) - deep.min(0.35), p[2]];
            let shift = sub(self.middle(y as f32 + 0.18), self.foot);
            let mut q = add(add(self.foot, shift), scale(spread, 0.84));
            q[1] = p[1] + (y as f32 + 0.5 - p[1]) * 0.38;
            shoulder[i] = q;
        }
        let below = core::array::from_fn(|i| shoulder[i * 2]);
        let normals = Self::normals(&below, stem, next);
        let uv = |i: usize| {
            let k = i % (N / 2);
            -(u + (s - u) * (k.min(N / 2 - k) as f32 / (N / 4) as f32))
        };
        let rows = [under, rim, shoulder];
        let strip = core::array::from_fn::<_, 3, _>(|j| {
            core::array::from_fn::<_, N, _>(|i| {
                let around = sub(rows[j][(i + 1) % N], rows[j][(i + N - 1) % N]);
                let above = if j < 2 { rows[j + 1][i] } else if i % 2 == 0 { stem[i / 2] }
                    else { scale(add(stem[i / 2], stem[(i / 2 + 1) % SIDES]), 0.5) };
                let normal = normalize(cross(sub(above, rows[j.saturating_sub(1)][i]), around));
                (rows[j][i], (uv(i), [mid, t, t + (mid - t) * 0.38][j]), normal)
            })
        });
        let mut emit = |(p, uv, n)| push_vertex(out, p, uv, 0.98, n, 0.0);
        for pair in strip.windows(2) {
            for i in 0..N {
                let k = (i + 1) % N;
                for vert in [pair[0][i], pair[1][i], pair[1][k], pair[0][i], pair[1][k], pair[0][k]] {
                    emit(vert);
                }
            }
        }
        // Three triangles per pair of edges, no T-junction at the transition.
        let upper = |i: usize| (stem[i], (uv(i * 2), mid), normals[i]);
        for i in 0..SIDES {
            let k = (i + 1) % SIDES;
            let [a, b, c] = [2 * i, 2 * i + 1, 2 * k].map(|j| strip[2][j]);
            for vert in [a, upper(i), b, b, upper(i), upper(k), b, upper(k), c] {
                emit(vert);
            }
        }
        normals
    }

    /// One patch across chunk boundaries. A missing tile blocks only roots
    /// that would touch it. Include the clearance needed by the raised ridge.
    fn soil(&self, world: &World) -> [Option<Slope>; 9] {
        let [x, y, z] = cell(self.foot);
        core::array::from_fn(|i| {
            let (a, b) = (x + i as i32 % 3 - 1, z + i as i32 / 3 - 1);
            let h = world.natural(a, b);
            if h == 0 || (h + 1 - y).abs() > 1
                || !matches!(world.get_block(a, h, b), block::GRASS | block::SNOW | block::DIRT | block::MOSS)
                || (h..=h + 2).any(|k| world.modifications.contains_key(&(a, k, b))) {
                return None;
            }
            for k in h + 1..=h + 2 {
                let id = world.get_block(a, k, b);
                if !(i == 4 && id == block::WOOD_LOG || id == block::AIR || id == block::FERN || block::is_flower(id)) {
                    return None;
                }
            }
            let tile = Slope::of(world, a, b).unwrap_or(Slope {
                cell: h, corners: [(h + 1) as f32; 4], shared: [false; 4],
            });
            let [p, q, r, s] = tile.corners;
            [p - q, p - r, q - s, r - s].iter().all(|d| d.abs() <= 1.0).then_some(tile)
        })
    }

    /// Check every column in the footprint, including corners straddled by
    /// triangles. A flat tile beside a slope can still leave a vertical wall.
    fn anchor(&self, tiles: &[Option<Slope>; 9], rows: &mut [[V3; 5]; ROOT_ROWS]) -> Option<()> {
        let [x, _, z] = cell(self.foot);
        let mut bounds = [1, 1, 1, 1];
        for p in rows.iter_mut().flatten() {
            let [a, _, b] = cell(*p);
            let (i, j) = (a - x + 1, b - z + 1);
            if !(0..3).contains(&i) || !(0..3).contains(&j) {
                return None;
            }
            let tile = tiles[(i + 3 * j) as usize]?;
            p[1] += tile.at(p[0] - a as f32, p[2] - b as f32) - self.foot[1];
            bounds[0] = bounds[0].min(i);
            bounds[1] = bounds[1].max(i);
            bounds[2] = bounds[2].min(j);
            bounds[3] = bounds[3].max(j);
        }
        let [left, right, near, far] = bounds;
        for j in near..=far {
            for i in left..=right {
                let k = (i + 3 * j) as usize;
                let [a, b, c, _] = tiles[k]?.corners;
                if i > left {
                    let other = tiles[k - 1]?.corners;
                    if (other[1] - a).abs() > 0.001 || (other[3] - c).abs() > 0.001 {
                        return None;
                    }
                }
                if j > near {
                    let other = tiles[k - 3]?.corners;
                    if (other[2] - a).abs() > 0.001 || (other[3] - b).abs() > 0.001 {
                        return None;
                    }
                }
            }
        }
        Some(())
    }

    /// Continue the high ribs into rounded ridges. Their first sections
    /// are buried in the stem, both skirts and the last section in the turf.
    fn roots(&self, out: &mut Vec<f32>, tiles: &[Option<Slope>; 9], uv: (f32, f32, f32, f32)) {
        let (u, v, s, t) = uv;
        let count = 2 + ((self.seed >> 4) & 1) as i32;
        let size = (self.radius(self.foot[1]) / 0.32).clamp(0.50, 1.0);
        for i in 0..count {
            let seed = hash(self.seed as i32, i, 321);
            let shape = hash(i, self.seed as i32, 512);
            // Shift the starts within their sectors. The larger roots run
            // farther before disappearing and carry a broader shoulder.
            let spoke = i as f32 + 0.28 * (unit(shape, 0) - 0.5);
            let (dz, dx) = sin_cos((unit(self.seed, 4) + spoke / count as f32) * TAU);
            let weight = 0.6 * unit(seed, 0) + 0.4 * (i % 2) as f32;
            let reach = (0.78 + 0.32 * weight) * size;
            let turn = (unit(seed, 8) - 0.5) * 0.36 * reach;
            let curl = (unit(shape, 8) - 0.5) * 0.19 * reach;
            let width = (0.28 + 0.06 * weight + 0.04 * unit(seed, 16)) * size;
            let rise = (0.33 + 0.07 * weight + 0.06 * unit(seed, 24)) * size;
            let twist = (unit(shape, 16) - 0.5) * 0.32;
            // Distance, half-width and height. The last exposed crest and
            // the buried tip are also sampled by the sloping bank test.
            let sections = [
                (0.04, 0.36, 1.00),
                (0.30, 0.95, 0.82),
                (0.49, 1.00, 0.61),
                (0.65, 0.91, 0.42),
                (0.78, 0.78, 0.25),
                (1.00, 0.60, 0.00),
            ];
            let mut rows = sections.map(|(along, wide, high)| {
                let centre = add(self.foot, scale([dx, 0.0, dz], along * reach));
                // A gentle bend with a smaller, independent countercurve.
                // Parallel sections never fold back along the root.
                let arc = 4.0 * along * (1.0 - along);
                let bend = turn * along * along + curl * arc * (2.0 * along - 1.0);
                // The broad shoulder dives underground before it narrows.
                let crown = if high == 0.0 { 0.02 } else { rise * high + 0.08 };
                [(-1., 0.), (-0.68, 0.76), (0., 1.), (0.68, 0.76), (1., 0.)].map(|(side, arch)| {
                    let offset = bend + (side + twist * arch * arc) * wide * width;
                    add(centre, [-dz * offset, crown * arch - 0.10, dx * offset])
                })
            });
            if self.anchor(tiles, &mut rows).is_none() {
                continue;
            }
            let verts = core::array::from_fn::<_, ROOT_ROWS, _>(|j| {
                core::array::from_fn::<_, 5, _>(|k| {
                    let across = sub(rows[j][(k + 1).min(4)], rows[j][k.saturating_sub(1)]);
                    let along = sub(rows[(j + 1).min(ROOT_ROWS - 1)][k], rows[j.saturating_sub(1)][k]);
                    let uv = (-(u + (s - u) * k as f32 * 0.25), v + (t - v) * sections[j].0);
                    (rows[j][k], uv, normalize(cross(across, along)))
                })
            });
            for pair in verts.windows(2) {
                for k in 0..4 {
                    for (row, col) in [(0, k), (0, k + 1), (1, k), (1, k), (0, k + 1), (1, k + 1)] {
                        let (p, uv, n) = pair[row][col];
                        push_vertex(out, p, uv, 0.98, n, 0.0);
                    }
                }
            }
        }
    }

    pub fn build(&self, out: &mut Vec<f32>, deep: f32, world: &World) {
        let (u0, v0, u1, v1) = textures::block_uv(if self.spruce { textures::PINE_BARK } else { block::WOOD_LOG });
        // A spruce has a short flared collar, even on snow. Only an
        // established oak needs the wider bank of soil for exposed roots.
        let mut meadow = false;
        if !self.spruce && self.height >= 3.0 {
            let tiles = self.soil(world);
            meadow = tiles.iter().all(|t| t.is_some_and(|s| s.corners == [self.foot[1]; 4]));
            if tiles[4].is_some() {
                self.roots(out, &tiles, (u0, v0, u1, v1));
            }
        }
        let low = if self.spruce { 1 } else { -(deep * RINGS as f32) as i32 };
        let high = if self.spruce {
            (self.height * RINGS as f32) as i32
        } else {
            ((self.fork() - self.foot[1]) * RINGS as f32) as i32 + 1
        };
        let tip = self.middle(self.foot[1] + high as f32 / RINGS as f32);
        // Four mirrored strips meet on whole edges, including the wrap.
        let u = |i: usize| {
            let width = SIDES / 4;
            let k = i % (width * 2);
            let col = k.min(width * 2 - k);
            -(u0 + (u1 - u0) * (col as f32 / width as f32))
        };
        let v = |k: i32| v1 + (v0 - v1) * k as f32 / RINGS as f32;
        // Keep the next ring for the height tangent. Share positions and
        // normals across both triangles and the following strip.
        let mut bottom = self.ring(low, meadow);
        let mut top = self.ring(low + 1, meadow);
        let mut normals = if self.spruce {
            self.collar(out, world, deep, &bottom, &top)
        } else {
            Self::normals(&bottom, &bottom, &top)
        };
        for level in low..high {
            let part = level.rem_euclid(RINGS);
            let (a, b) = (v(part), v(part + 1));
            if level + 1 == high {
                for i in 0..SIDES {
                    let j = (i + 1) % SIDES;
                    let n = normalize(cross(sub(tip, bottom[i]), sub(bottom[j], bottom[i])));
                    push_vertex(out, bottom[i], (u(i), a), 0.98, normals[i], 0.0);
                    push_vertex(out, tip, ((u(i) + u(j)) * 0.5, b), 0.98, n, 0.0);
                    push_vertex(out, bottom[j], (u(j), a), 0.98, normals[j], 0.0);
                }
                break;
            }
            let next = if level + 2 == high { [tip; SIDES] } else { self.ring(level + 2, meadow) };
            let upper = Self::normals(&bottom, &top, &next);
            for i in 0..SIDES {
                let j = (i + 1) % SIDES;
                for (k, up) in [(i, false), (i, true), (j, true), (i, false), (j, true), (j, false)] {
                    let (p, n, t) = if up { (top[k], upper[k], b) } else { (bottom[k], normals[k], a) };
                    push_vertex(out, p, (u(k), t), 0.98, n, 0.0);
                }
            }
            bottom = top;
            normals = upper;
            top = next;
        }
    }
}

/// A limb in two pieces that bends up or down on its way. Gives its bend.
pub fn bough(out: &mut Vec<f32>, from: V3, to: V3, lift: f32, thick: f32, thin: f32) -> V3 {
    let knee = add(scale(add(from, to), 0.5), [0.0, lift, 0.0]);
    let middle = (thick + thin) * 0.5;
    super::foliage::wood(out, from, knee, thick, middle);
    super::foliage::wood(out, knee, to, middle, thin);
    knee
}

/// A point on the way of such a limb.
pub fn on([from, knee, to]: [V3; 3], t: f32) -> V3 {
    let (a, b, k) = if t < 0.5 { (from, knee, t * 2.0) } else { (knee, to, t * 2.0 - 1.0) };
    add(a, scale(sub(b, a), k))
}

#[test]
fn spreading_roots_stop_at_cuts_and_buildings() {
    // At a chunk corner, the support checks must also see the other three chunks.
    let mut world = World::new(0);
    for cx in 0..2 {
        for cz in 0..2 {
            let mut chunk = crate::world::Chunk::new();
            for x in 0..16 {
                for z in 0..16 {
                    chunk.set(x, 3, z, block::GRASS);
                }
            }
            if (cx, cz) == (0, 0) {
                for y in 4..10 {
                    chunk.set(15, y, 15, block::WOOD_LOG);
                }
            }
            chunk.survey();
            world.chunks.insert((cx, cz), chunk);
        }
    }
    let tree = Bole::new([15, 4, 15], 10, false);
    let mut ridges = Vec::new();
    tree.roots(&mut ridges, &tree.soil(&world), textures::block_uv(block::WOOD_LOG));
    let stride = (ROOT_ROWS - 1) * 4 * 6 * super::FLOATS_PER_VERTEX;
    assert_eq!(ridges.len() % stride, 0);
    assert!((2..=3).contains(&(ridges.len() / stride)));
    let mut shortest = f32::MAX;
    let mut longest = 0.0f32;
    for root in ridges.chunks_exact(stride) {
        let last = &root[stride - 4 * 6 * super::FLOATS_PER_VERTEX..];
        let mut ends = Vec::new();
        for (i, v) in last.chunks_exact(super::FLOATS_PER_VERTEX).enumerate() {
            if matches!(i % 6, 2 | 3 | 5) {
                assert!(v[1] < 3.93);
                ends.push([v[0], v[1], v[2]]);
            }
        }
        assert!(ends.iter().any(|&a| ends.iter().any(|&b| length(sub(a, b)) > 0.30)));
        let mut reach = 0.0f32;
        for v in root.chunks_exact(super::FLOATS_PER_VERTEX) {
            assert!(v[1] < 4.45);
            reach = reach.max(length([v[0] - 15.5, 0.0, v[2] - 15.5]));
        }
        shortest = shortest.min(reach);
        longest = longest.max(reach);
    }
    assert!(longest - shortest > 0.1);
    let footprint = |world: &World| {
        let mut vertices = Vec::new();
        tree.build(&mut vertices, 1.0, world);
        assert!(vertices.iter().all(|v| v.is_finite()));
        let mut tiles = [false; 9];
        for v in vertices.chunks_exact(super::FLOATS_PER_VERTEX).filter(|v| v[1] < 4.5) {
            let [x, _, z] = cell([v[0], v[1], v[2]]);
            assert!((14..=16).contains(&x) && (14..=16).contains(&z));
            tiles[(x - 14 + (z - 14) * 3) as usize] = true;
        }
        tiles
    };
    let roots = footprint(&world);
    assert!(roots.iter().filter(|&&reached| reached).count() >= 4);
    // Block each previously reached column separately, then cut away the
    // soil below it. A root on the opposite side should still be visible.
    for (i, reached) in roots.into_iter().enumerate() {
        if i == 4 || !reached {
            continue;
        }
        let (x, z) = (14 + i % 3, 14 + i / 3);
        let chunk = ((x / 16) as i32, (z / 16) as i32);
        for (h, id, restore) in [(4, block::WOOD_LOG, block::AIR), (3, block::AIR, block::GRASS)] {
            world.chunks.get_mut(&chunk).unwrap().set(x % 16, h, z % 16, id);
            let clipped = footprint(&world);
            assert!(!clipped[i], "root in obstructed column {x},{z}");
            assert!(clipped.iter().filter(|&&reached| reached).count() > 1);
            world.chunks.get_mut(&chunk).unwrap().set(x % 16, h, z % 16, restore);
        }
    }
}

#[test]
fn the_oak_forks_on_a_full_ring() {
    for h in 1..=16 {
        let tree = Bole::new([8, 70, 8], 70 + h, false);
        let fork = tree.fork() - 70.0;
        assert!(fork <= h as f32 && fork >= 1.5f32.min(h as f32));
        assert_eq!(fork * 2.0, floor(fork * 2.0) as f32);
        if h >= 4 {
            assert!((0.45 * h as f32 - 0.25..=0.59 * h as f32 + 0.25).contains(&fork));
        }
    }
}

#[test]
fn the_spruce_stops_at_its_collar_on_snow_and_grass() {
    let mut scene = World::new(0);
    let mut chunk = crate::world::Chunk::new();
    for x in 6..=10 {
        for z in 6..=10 {
            chunk.set(x, 3, z, block::SNOW);
        }
    }
    for y in 4..10 { chunk.set(8, y, 8, block::WOOD_LOG); }
    chunk.survey();
    scene.chunks.insert((0, 0), chunk);
    let mut mesh = Vec::new();
    let tree = Bole::new([8, 4, 8], 10, true);
    tree.build(&mut mesh, 1.0, &scene);
    let chunk = scene.chunks.get_mut(&(0, 0)).unwrap();
    for x in 6..=10 {
        for z in 6..=10 {
            chunk.set(x, 3, z, block::GRASS);
        }
    }
    chunk.survey();
    let mut grass = Vec::new();
    tree.build(&mut grass, 1.0, &scene);
    assert!(!mesh.is_empty() && mesh == grass);
    let mut rim = Vec::new();
    for p in mesh.chunks_exact(super::FLOATS_PER_VERTEX) {
        let xz = [p[0] - 8.5, 0.0, p[2] - 8.5];
        if (p[1] - 4.025).abs() < 0.001 && !rim.contains(&xz) {
            rim.push(xz);
        }
    }
    assert_eq!(rim.len(), SIDES * 2);
    let radius = tree.radius(4.0);
    assert!(rim.iter().all(|&p| (1.30..1.37).contains(&(length(p) / radius))));

    // The lower edge must be buried on both sides of a sloping snow line.
    let chunk = scene.chunks.get_mut(&(0, 0)).unwrap();
    for x in 6..=10 {
        for z in 6..=10 {
            let h = if x < 8 { 2 } else { 3 };
            chunk.set(x, 3, z, block::AIR);
            chunk.set(x, h, z, block::SNOW);
        }
    }
    chunk.survey();
    let slope = Slope::of(&scene, 8, 8).unwrap();
    mesh.clear();
    tree.build(&mut mesh, 1.0, &scene);
    for [dx, _, dz] in rim {
        let ground = slope.at(dx + 0.5, dz + 0.5);
        let mut below = false;
        let mut above = false;
        for p in mesh.chunks_exact(super::FLOATS_PER_VERTEX) {
            if p[0] - 8.5 == dx && p[2] - 8.5 == dz {
                below |= p[1] < ground - 0.1;
                above |= p[1] > ground;
            }
        }
        assert!(below && above);
    }
}
