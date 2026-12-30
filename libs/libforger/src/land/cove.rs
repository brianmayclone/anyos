//! A still lake with a place for two at its shore, once in every world. It
//! looks to where the sun goes down.

use super::castle;
use super::clearing::Taken;
use super::{dice, mix, noise2d, smooth, unit, wild, Column, Lines, Origin, Region};
use crate::block;
use crate::math::{sin_cos, sqrt, V3};
use crate::world::{Chunk, SEA_LEVEL};

/// The first way of making land that has one.
pub const SINCE: u8 = 9;
/// Half the lake from side to side, and from the bench to the other shore.
const HALF: [f32; 2] = [38.0, 30.0];
/// Blocks from the bench to the water.
const BANK: f32 = 3.0;
/// Farthest column the lake shapes, from its middle.
const REACH: i32 = 152;
/// How far from the first station it lies.
const NEAR: f32 = 340.0;
/// Blocks from the bench to the far end of the sunflowers.
const FIELD: f32 = 63.0;
/// The level ground above the field: blocks behind the bench, its half width
/// and how high it is over the shore.
const HEIGHT: f32 = 76.0;
const COURT: f32 = 19.0;
const UP: f32 = 12.0;
/// Ground around the bench nobody changes.
const KEPT: i32 = 13;
/// Blocks of the trunk, and the middle of the crown above its foot.
const TRUNK: i32 = 6;
const CROWN: [f32; 3] = [5.4, 3.2, 5.0];
/// Where the big boughs end, from the foot.
const BOUGHS: [[f32; 3]; 6] = [[4.6, 6.3, 1.9], [2.9, 5.9, 0.0], [-3.6, 7.2, 2.1], [1.0, 7.6, -3.6], [-3.2, 8.4, -2.5], [2.1, 9.2, 2.7]];

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Cove {
    /// The ground of the bench. Its middle is the western edge of this block.
    pub pos: [i32; 3],
    seed: u32,
}

/// Where the line goes out to.
pub const AHEAD: V3 = [0.0, 0.0, 1.0];

/// The land as it was before anybody, in the way of each world.
fn raw(o: Origin, x: i32, z: i32) -> Column {
    if o.land > 0 {
        return wild(o.seed, x, z);
    }
    Column { height: crate::world::terrain_height(x, z, o.seed), region: Region::Meadow, trees: 0.0, rock: 0.0, fire: 0.0 }
}

/// Look for a place nobody has taken. The same question has always the same
/// answer, but whoever keeps a world keeps the place with it.
pub fn find(lines: &Lines, taken: &Taken) -> Option<Cove> {
    let o = lines.of;
    let [x0, _, z0] = if o.land == 0 { [0; 3] } else { super::line::first(o).map_or([0; 3], |s| s.pos) };
    let turn = unit(dice(o.seed, 0, 0, 120)) * core::f32::consts::TAU;
    // Level land first, whatever is dry after that.
    let kinds = [(9, true), (18, true), (40, true), (18, false), (40, false), (90, false)];
    // In a world full of things it may lie closer to them, or farther out.
    let ways = [(0..9000, true), (0..9000, false), (9000..36000, false)];
    ways.into_iter().flat_map(|way| kinds.map(|kind| (way.clone(), kind))).find_map(|((mut steps, alone), (rough, wide))| {
        steps.find_map(|i| {
            let (s, c) = sin_cos((i as f32 * 2.4 + turn) % core::f32::consts::TAU);
            let far = NEAR + i as f32 * 0.16;
            let (x, z) = (x0 + (s * far) as i32, z0 + (c * far) as i32);
            (fits(lines, x, z, rough, wide) && taken.free(x, z, REACH, alone)).then(|| Cove::at(o, [x, SEA_LEVEL + 1, z - (HALF[1] + BANK) as i32]))
        })
    })
}

/// Whether a lake may lie around this place.
fn fits(lines: &Lines, x: i32, z: i32, rough: i32, wide: bool) -> bool {
    let green = |x: i32, z: i32| {
        let c = raw(lines.of, x, z);
        matches!(c.region, Region::Meadow | Region::Forest) && (SEA_LEVEL + 2..=SEA_LEVEL + 4 + rough).contains(&c.height)
    };
    // The rise above the field is levelled, any dry land will do for it.
    let dry = |x: i32, z: i32| if wide { green(x, z) } else { raw(lines.of, x, z).height > SEA_LEVEL };
    let ring = |far: f32, n: i32, ok: &dyn Fn(i32, i32) -> bool| {
        (0..n).all(|i| {
            let (s, c) = sin_cos(i as f32 / n as f32 * core::f32::consts::TAU);
            ok(x + (s * far) as i32, z + (c * far) as i32)
        })
    };
    green(x, z)
        && ring(30.0, 6, &green)
        && ring(58.0, 12, &green)
        && [(-20, 60), (20, 60), (0, 75)].into_iter().all(|(a, b)| green(x + a, z - b))
        && [(-20, 109), (20, 109), (0, 128)].into_iter().all(|(a, b)| dry(x + a, z - b))
        // The first worlds have neither rails nor villages.
        && (lines.of.land == 0 || apart(lines, x, z))
}

/// Whether what people and mountains of fire made is far enough away.
fn apart(lines: &Lines, x: i32, z: i32) -> bool {
    let ring = |far: f32, n: i32, ok: &dyn Fn(i32, i32) -> bool| {
        (0..n).all(|i| {
            let (s, c) = sin_cos(i as f32 / n as f32 * core::f32::consts::TAU);
            ok(x + (s * far) as i32, z + (c * far) as i32)
        })
    };
    ring(30.0, 8, &|x, z| lines.bed(x, z - 109).is_none())
        && lines.bed(x, z).is_none()
        && ring(40.0, 8, &|x, z| lines.bed(x, z).is_none())
        && ring(80.0, 16, &|x, z| lines.bed(x, z).is_none() && lines.near(x, z).is_none_or(|s| s.reach(x, z) <= 0.0))
        && lines.near(x, z).is_none_or(|s| (s.pos[0] - x).abs().max((s.pos[2] - z).abs()) > 170)
        && ring(80.0, 8, &|x, z| lines.volcano(x, z).is_none_or(|v| v.far(x, z) > 130.0))
}

impl Cove {
    pub(super) fn at(o: Origin, pos: [i32; 3]) -> Self {
        Self { pos, seed: mix(o.seed ^ 0x51) }
    }

    /// 1 at the water, less in the lake and more on land.
    fn edge(&self, x: i32, z: i32) -> f32 {
        let (dx, dz) = ((x - self.pos[0]) as f32 + 0.5, (z - self.pos[2]) as f32 + 0.5);
        let v = (dz - BANK - HALF[1]) / HALF[1];
        let u = dx / HALF[0];
        let shift = (self.seed & 511) as f32;
        let wild = smooth(7.0, 24.0, sqrt(dx * dx + dz * dz));
        sqrt(u * u + v * v) + noise2d(x as f32 * 0.043 + shift, z as f32 * 0.043) * 0.17 * wild
    }

    /// Whether a column is near enough to ask for more.
    fn around(&self, x: i32, z: i32) -> bool {
        (x - self.pos[0]).abs() <= REACH && (z - self.pos[2] - (BANK + HALF[1]) as i32).abs() <= REACH
    }

    /// Blocks along the ground to the bench.
    fn far(&self, x: i32, z: i32) -> f32 {
        let (dx, dz) = ((x - self.pos[0]) as f32 + 0.5, (z - self.pos[2]) as f32);
        sqrt(dx * dx + dz * dz)
    }

    pub(super) fn shape(&self, x: i32, z: i32, c: &mut Column) {
        if !self.around(x, z) {
            return;
        }
        let edge = self.edge(x, z);
        if edge < 1.0 {
            c.height = SEA_LEVEL - 1 - (7.0 * smooth(0.0, 0.55, 1.0 - edge)) as i32;
            c.trees = 0.0;
            return;
        }
        let out = edge - 1.0;
        let to = smooth(0.08, 0.9, out);
        // The other shore rises a little, dark with trees.
        let across = smooth(0.0, 0.5, (z - self.pos[2]) as f32 / HALF[1] - 1.0);
        let hill = across * smooth(0.15, 0.5, out) * (1.0 - smooth(0.6, 1.0, out)) * 7.0;
        let flat = if out < 0.05 { SEA_LEVEL } else { SEA_LEVEL + 1 };
        let wild = (c.height - flat) as f32 * to + hill;
        // The sunflowers stand on a gentle rise that looks over the lake.
        let back = (self.pos[2] - z) as f32;
        let court = self.court(x, z);
        let field = 1.0 - smooth(3.0, 19.0, self.outside(x, z).min(court - COURT));
        let rise = 4.5 * smooth(7.0, 50.0, back);
        let rise = rise + (UP - rise) * (1.0 - smooth(COURT, COURT + 13.0, court));
        // Beyond all that the land is what it was.
        if to < 1.0 || hill > 0.0 || field > 0.0 {
            c.height = flat + crate::math::floor(wild + (rise - wild) * field + 0.5);
        }
        let far = self.far(x, z);
        c.trees *= smooth(0.12, 0.3, out) * smooth(9.0, 16.0, far);
        if self.open(x, z, 3) || court < COURT + 4.0 {
            c.trees = 0.0;
        }
        if out > 0.14 && out < 0.8 {
            c.trees = c.trees.max(62.0 * across);
        }
    }

    /// Whether a column has to be firm below its ground, with nothing on it
    /// that grew in the first land.
    pub fn firm(&self, x: i32, z: i32) -> bool {
        self.around(x, z) && (self.far(x, z) < KEPT as f32 + 4.0 || self.edge(x, z) < 1.3 || self.open(x, z, 4) || self.court(x, z) < COURT + 6.0)
    }

    /// Whether nobody may change a cell.
    pub fn keeps(&self, [x, y, z]: [i32; 3]) -> bool {
        y >= SEA_LEVEL - 9 && self.around(x, z) && (self.far(x, z) < KEPT as f32 || self.edge(x, z) < 1.06 || y > SEA_LEVEL && (self.open(x, z, 0) || self.court(x, z) < COURT))
    }

    /// The land of the sunflowers with their path, and `more` blocks around it.
    fn open(&self, x: i32, z: i32, more: i32) -> bool {
        self.outside(x, z) < more as f32
    }

    /// Blocks to the middle of the level ground above the field.
    fn court(&self, x: i32, z: i32) -> f32 {
        let (dx, dz) = ((x - self.pos[0]) as f32, (self.pos[2] - z) as f32 - HEIGHT);
        sqrt(dx * dx + dz * dz)
    }

    /// Blocks to the rim of that land, below zero inside.
    fn outside(&self, x: i32, z: i32) -> f32 {
        let (dx, back) = ((x - self.pos[0]) as f32, (self.pos[2] - z) as f32);
        // It begins narrow behind the bench and gets wide.
        let wide = 9.0 + 17.0 * smooth(3.0, 24.0, back) - 6.0 * smooth(44.0, FIELD, back) + noise2d(x as f32 * 0.09, z as f32 * 0.09 + 31.0) * 4.0;
        (dx.abs() - wide).max(8.0 - back).max(back - FIELD)
    }

    /// Blocks beside the middle of the path, which winds to the bench.
    fn beside(&self, x: i32, z: i32) -> f32 {
        let back = (self.pos[2] - z) as f32;
        let way = sin_cos(back * 0.13 + 0.4).0 * 4.2 * smooth(4.0, 16.0, back);
        // It ends at the gate.
        let way = way + (castle::GATE[0] as f32 + 1.0 - way) * smooth(46.0, 60.0, back);
        ((x - self.pos[0]) as f32 + 0.5 - way).abs()
    }

    /// Whether a sunflower stands in a column.
    fn flower(&self, x: i32, z: i32) -> bool {
        self.open(x, z, 0) && self.beside(x, z) > 1.15 && dice(self.seed, x, z, 123) % 100 < 88
    }

    /// The middle of the castle, in its floor.
    pub fn castle(&self) -> [i32; 3] {
        [self.pos[0], self.pos[1] + UP as i32, self.pos[2] - HEIGHT as i32]
    }

    /// Nothing that hunts comes to be here.
    pub fn quiet(&self, x: i32, z: i32) -> bool {
        self.around(x, z)
    }

    /// The feet of somebody who sits on the bench.
    pub fn seat(&self, i: usize) -> V3 {
        let [x, y, z] = self.pos.map(|v| v as f32);
        [x - 0.5 + i as f32, y + 0.58, z + 0.5]
    }

    /// The same for a rod that leans in its fork: it lies as if somebody held it.
    pub fn rest(&self, i: usize) -> V3 {
        let [x, y, z] = self.seat(i);
        [x, y + 0.42 - 0.86, z + 0.62]
    }

    /// Which seat belongs to a cell of the bench or of the rods.
    pub fn side(&self, [x, ..]: [i32; 3]) -> usize {
        (x >= self.pos[0]) as usize
    }

    /// The seat with somebody at this place.
    pub fn sits(&self, p: V3) -> Option<usize> {
        (0..2).find(|&i| {
            let s = self.seat(i);
            (0..3).all(|k| (s[k] - p[k]).abs() < 0.3)
        })
    }

    /// The lowest block of the old tree.
    pub fn tree(&self) -> [i32; 3] {
        let [x, y, z] = self.pos;
        [x - 5, y + 1, z - 1]
    }

    /// Where the lantern hangs, at the end of a bough.
    pub fn lantern(&self) -> V3 {
        let [x, y, z] = self.pos.map(|v| v as f32);
        [x - 1.9, y + 3.58, z + 0.9]
    }

    fn leaf(&self, x: i32, y: i32, z: i32) -> bool {
        let [tx, ty, tz] = self.tree();
        let (dx, dy, dz) = (x - tx, y - ty, z - tz);
        let level = |y: i32| {
            let [a, b, c] = [dx as f32 / CROWN[0], (y - TRUNK - 2) as f32 / CROWN[1], dz as f32 / CROWN[2]];
            let rough = noise2d(x as f32 * 0.31 + y as f32 * 0.2, z as f32 * 0.31) * 0.32;
            // Every bough carries its own part of the crown.
            let bough = |[bx, by, bz]: [f32; 3]| {
                let [a, b, c] = [dx as f32 - bx, (y as f32 - by) * 1.25, dz as f32 - bz];
                a * a + b * b + c * c + rough * 3.0 < 4.6
            };
            a * a + b * b + c * c + rough < 1.0 || BOUGHS.into_iter().any(bough)
        };
        if level(dy) {
            return true;
        }
        // Twigs hang down at the rim, but not before the eyes.
        let n = dice(self.seed, x, z, 121);
        let hangs = 1 + (n >> 4) as i32 % 3;
        let clear = (x - self.pos[0]).abs() < 4 && z >= self.pos[2] - 2;
        n % 5 == 0 && !clear && dx * dx + dz * dz > 14 && (1..=hangs).any(|k| level(dy + k))
    }

    /// Put everything of the place into its chunks.
    pub(super) fn build(&self, x0: i32, z0: i32, height: &dyn Fn(i32, i32) -> i32, chunk: &mut Chunk) {
        if !self.around(x0 + 8, z0 + 8) {
            return;
        }
        let [px, py, pz] = self.pos;
        for (lx, lz) in (0..16).flat_map(|lx| (0..16).map(move |lz| (lx, lz))) {
            let (x, z) = (x0 + lx, z0 + lz);
            let mut put = |y: i32, id: block::Id| chunk.set(lx as usize, y as usize, lz as usize, id);
            let (h, far, edge) = (height(x, z), self.far(x, z), self.edge(x, z));
            let n = dice(self.seed, x, z, 122);
            // Grass down to the water, only a strip of sand is left.
            if edge > 1.05 && h == SEA_LEVEL + 1 && far < 15.0 + unit(n) * 3.0 {
                put(h, block::GRASS);
            }
            if edge > 1.0 && edge < 1.09 && h <= SEA_LEVEL + 1 && far > 6.5 && noise2d(x as f32 * 0.11, z as f32 * 0.11 + 7.0) > -0.12 && n % 10 < 7 {
                put(h + 1, if n % 23 == 0 { block::IRIS } else { block::REEDS });
            }
            if (px - 1..=px).contains(&x) {
                match z - pz {
                    0 => put(py + 1, if x == px { block::BENCH } else { block::BENCH + 1 }),
                    1 => put(py + 1, block::RODS),
                    _ => {}
                }
            }
            if self.flower(x, z) && far > 5.5 && edge > 1.1 && h > SEA_LEVEL {
                put(h, block::GRASS);
                put(h + 1, block::SUNFLOWER);
            }
            let [cx, cy, cz] = self.castle();
            let (a, b) = (x - cx, cz - z);
            if castle::beside(a, b) <= 7 {
                for y in castle::DEEP..=castle::TOP {
                    if let Some(id) = castle::cell(self.seed, a, b, y) {
                        put(cy + y, id);
                    }
                }
            }
            let [tx, ty, tz] = self.tree();
            if (x, z) == (tx, tz) {
                (0..TRUNK).for_each(|k| put(ty + k, if k == 0 { block::OLD_TREE } else { block::OLD_TREE + 1 }));
            }
            if (x - tx).abs() <= 8 && (z - tz).abs() <= 8 {
                for y in ty + 2..ty + TRUNK + 7 {
                    if ((x, z) != (tx, tz) || y >= ty + TRUNK) && self.leaf(x, y, z) {
                        put(y, block::LEAVES);
                    }
                }
            }
        }
    }

    /// Whether a column belongs to the grass around the bench.
    pub fn meadow(&self, x: i32, z: i32) -> bool {
        let far = self.far(x, z);
        (1.8..26.0).contains(&far) && self.edge(x, z) > 1.04
    }
}

/// The land the lake may be looked for in.
#[allow(dead_code)]
pub fn of(o: impl Into<Origin>) -> Option<Cove> {
    Lines::new(o.into()).cove()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_world_has_one_and_it_stays_where_it_is() {
        for seed in 1..=24 {
            let cove = of(seed).expect("a place for two");
            assert_eq!(of(seed), Some(cove));
            let home = super::super::line::first(seed.into()).map_or([0; 3], |s| s.pos);
            let far = (cove.pos[0] - home[0]).abs().max((cove.pos[2] - home[2]).abs());
            assert!((150..1900).contains(&far), "{seed}: {far}");
        }
    }

    #[test]
    fn older_land_is_as_it_was() {
        assert_eq!(of(Origin { seed: 5, land: SINCE - 1 }), None);
    }

    /// A world with the land around the bench.
    fn there(seed: u32) -> (crate::sim::Sim, Cove) {
        let cove = of(seed).expect("a place for two");
        let mut world = crate::world::World::with_land(seed, super::super::NEWEST);
        let (cx, cz) = (cove.pos[0] >> 4, cove.pos[2] >> 4);
        for (x, z) in (-3..=3).flat_map(|x| (-6..=3).map(move |z| (cx + x, cz + z))) {
            world.generate_chunk(x, z);
        }
        (crate::sim::Sim::new(world), cove)
    }

    #[test]
    fn the_field_grows_again_and_gives_seeds() {
        let (mut sim, cove) = there(7);
        let flowers = |sim: &crate::sim::Sim| {
            let [x, y, z] = cove.pos;
            (x - 26..x + 26).flat_map(|x| (z - 54..z - 7).flat_map(move |z| (y - 2..y + 8).map(move |y| [x, y, z]))).filter(|c| sim.world.get_block(c[0], c[1], c[2]) == block::SUNFLOWER).collect::<alloc::vec::Vec<_>>()
        };
        let all = flowers(&sim);
        assert!(all.len() > 900, "{}", all.len());
        let one = all[all.len() / 2];
        let id = |sim: &crate::sim::Sim, up: i32| sim.world.get_block(one[0], one[1] + up, one[2]);
        sim.dig(one, [0.0; 3]);
        assert_eq!(id(&sim, 0), block::SPROUT);
        // Neither the ground nor what is left can be taken.
        sim.dig(one, [0.0; 3]);
        sim.dig([one[0], one[1] - 1, one[2]], [0.0; 3]);
        assert_eq!((id(&sim, 0), id(&sim, -1)), (block::SPROUT, block::GRASS));
        assert!(!sim.world.can_place(one[0], one[1] + 1, one[2]));
        sim.world.set_block(one[0], one[1], one[2], block::SUNFLOWER);
        assert_eq!(flowers(&sim).len(), all.len());
    }

    #[test]
    fn bench_rods_and_tree_stay() {
        let (mut sim, cove) = there(3);
        let [x, y, z] = cove.pos;
        let cells: alloc::vec::Vec<_> = (x - 8..x + 8).flat_map(|x| (z - 6..z + 4).flat_map(move |z| (y - 2..y + 12).map(move |y| [x, y, z]))).collect();
        let look = |sim: &crate::sim::Sim| cells.iter().map(|c| sim.world.get_block(c[0], c[1], c[2])).collect::<alloc::vec::Vec<_>>();
        let before = look(&sim);
        assert!(before.contains(&block::BENCH) && before.contains(&block::RODS) && before.contains(&block::OLD_TREE));
        cells.iter().for_each(|c| sim.dig(*c, [0.0; 3]));
        for ((now, was), at) in look(&sim).into_iter().zip(before).zip(&cells) {
            // Only the first sunflowers can be picked.
            assert!(now == was || was == block::SUNFLOWER, "{at:?}: {was} became {now}");
        }
    }

    #[test]
    fn seeds_grow_at_home() {
        let mut world = crate::world::World::with_land(7, super::super::NEWEST);
        let [x, _, z] = [world.start.0, 0, world.start.1];
        world.load_start();
        let y = world.top(x, z);
        world.set_block(x, y, z, block::GRASS);
        let mut sim = crate::sim::Sim::new(world);
        assert_eq!(sim.tend([x, y, z], block::SEEDS), Some(true));
        assert_eq!(sim.world.get_block(x, y + 1, z), block::SPROUT);
        for _ in 0..400 {
            sim.plants.fertilize(&mut sim.world, [x, y + 1, z]);
        }
        assert_eq!(sim.world.get_block(x, y + 1, z), block::SUNFLOWER);
        sim.dig([x, y + 1, z], [0.0; 3]);
        assert_eq!(sim.world.get_block(x, y + 1, z), block::AIR);
    }

    #[test]
    fn two_sit_side_by_side_with_two_lines() {
        let (mut sim, cove) = there(5);
        let [x, y, z] = cove.pos;
        let bench = [x, y + 1, z];
        assert_eq!(sim.world.get_block(x, y + 1, z), block::BENCH);
        assert!(sim.sit(1, bench) && !sim.sit(1, bench));
        assert!(sim.sit(2, bench), "the other side is free");
        assert!(!sim.sit(3, bench), "it is for two");
        let lines = |sim: &crate::sim::Sim| sim.angling.lines.iter().map(|l| l.person).collect::<alloc::vec::Vec<_>>();
        assert!(lines(&sim).contains(&1) && lines(&sim).contains(&2) && lines(&sim).len() == 2, "{:?}", lines(&sim));
        sim.leave(1);
        assert!(sim.sits(2) && !sim.sits(1) && sim.sit(3, bench));
    }
}
