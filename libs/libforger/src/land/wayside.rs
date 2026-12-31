//! Sunflowers nobody planted: a trace of them through the land that gets
//! denser towards the still lake. It takes the way somebody on foot would.

use alloc::collections::{BTreeMap, BinaryHeap};
use alloc::vec::Vec;
use core::cmp::Reverse;

use super::cove::raw;
use super::{campaign, dice, unit, Lines, Region};
use crate::block;
use crate::math::sqrt;
use crate::world::{Chunk, SEA_LEVEL};

/// Blocks between two places the way is looked for at, and how many more of
/// them on every side.
const STEP: i32 = 32;
const MORE: i32 = 8;
/// Most places of a way. No game puts a lake farther from the start.
const MOST: i64 = 1 << 16;
/// How far around the lake they grow without a way, in free worlds and in
/// campaigns, and blocks between two places for them.
const WIDE: f32 = 640.0;
const SMALL: f32 = 300.0;
const APART: i32 = 30;
/// Blocks from one group to the next, at the begin of the way and its end.
const GAPS: [f32; 2] = [20.0, 8.0];
/// Groups at the begin that are as large and close as those at the end.
const FIRST: i32 = 5;

/// A group of them: its middle, how far it reaches and how full it is.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Group {
    at: [f32; 2],
    reach: f32,
    full: f32,
}

/// So close to the lake nobody needs the way any more. How far from it others
/// still follow it, and how far ahead they look.
const THERE: f32 = 110.0;
const BESIDE: f32 = 64.0;
const AHEAD: f32 = 48.0;

/// All groups, by the chunks they reach into.
#[derive(Default)]
pub struct Wayside {
    groups: BTreeMap<(i32, i32), Vec<Group>>,
    /// From the first station to the lake. Empty in worlds without one.
    way: Vec<[f32; 2]>,
}

fn apart(a: [f32; 2], b: [f32; 2]) -> f32 {
    sqrt((a[0] - b[0]) * (a[0] - b[0]) + (a[1] - b[1]) * (a[1] - b[1]))
}

/// What a step over a place costs, twice the plain ground.
fn cost(lines: &Lines, x: i32, z: i32) -> i32 {
    if lines.volcano(x, z).is_some_and(|v| v.far(x, z) < 130.0) {
        return 30;
    }
    let c = raw(lines.of, x, z);
    match c.region {
        _ if c.height <= SEA_LEVEL + 1 => 24,
        Region::North | Region::Desert => 6,
        Region::Mountains => 5 + (c.height - 74).max(0) / 4,
        Region::Forest => 3,
        Region::Meadow => 2,
    }
}

/// The cheapest way from place to place, if they are not too far apart.
fn way(lines: &Lines, from: [i32; 2], to: [i32; 2]) -> Option<Vec<[f32; 2]>> {
    let [wide, long] = [0, 1].map(|i| (from[i] as i64 - to[i] as i64).abs() / STEP as i64 + 2 * MORE as i64 + 1);
    if wide * long > MOST {
        return None;
    }
    let low = [0, 1].map(|i| from[i].min(to[i]) - MORE * STEP);
    let size = [0, 1].map(|i| (from[i].max(to[i]) + MORE * STEP - low[i]) / STEP + 1);
    let place = |p: [i32; 2]| [0, 1].map(|i| (p[i] - low[i] + STEP / 2) / STEP);
    let index = |[x, z]: [i32; 2]| (z * size[0] + x) as usize;
    let (begin, end) = (place(from), place(to));
    let mut costs = alloc::vec![0i32; (size[0] * size[1]) as usize];
    let mut sums = alloc::vec![(i32::MAX, 0usize); costs.len()];
    let mut next = BinaryHeap::from([Reverse((0, index(begin)))]);
    sums[index(begin)] = (0, index(begin));
    while let Some(Reverse((sum, i))) = next.pop() {
        if i == index(end) {
            break;
        }
        if sum > sums[i].0 {
            continue;
        }
        let [x, z] = [i as i32 % size[0], i as i32 / size[0]];
        for (dx, dz) in [(1, 0), (0, 1), (-1, 0), (0, -1), (1, 1), (-1, 1), (-1, -1), (1, -1)] {
            let to = [x + dx, z + dz];
            if !(0..2).all(|k| (0..size[k]).contains(&to[k])) {
                continue;
            }
            let k = index(to);
            if costs[k] == 0 {
                costs[k] = cost(lines, low[0] + to[0] * STEP, low[1] + to[1] * STEP);
            }
            let sum = sum + costs[k] * if dx != 0 && dz != 0 { 14 } else { 10 };
            if sum < sums[k].0 {
                sums[k] = (sum, i);
                next.push(Reverse((sum, k)));
            }
        }
    }
    let mut all = alloc::vec![to.map(|v| v as f32)];
    let mut i = sums[index(end)].1;
    while i != index(begin) {
        all.push([low[0] + i as i32 % size[0] * STEP, low[1] + i as i32 / size[0] * STEP].map(|v| v as f32));
        i = sums[i].1;
    }
    all.push(from.map(|v| v as f32));
    all.reverse();
    (0..3).for_each(|_| all = rounded(&all));
    Some(all)
}

/// The same way with its corners cut.
fn rounded(way: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let mix = |a: [f32; 2], b: [f32; 2], k: f32| [0, 1].map(|i| a[i] + (b[i] - a[i]) * k);
    let cut = way.windows(2).flat_map(|p| [mix(p[0], p[1], 0.25), mix(p[0], p[1], 0.75)]);
    way.first().copied().into_iter().chain(cut).chain(way.last().copied()).collect()
}

fn between([a, b]: [f32; 2], k: f32) -> f32 {
    a + (b - a) * k
}

/// The way from the first station to the sunflowers of the lake.
#[allow(dead_code)] // Tests and tours ask it.
pub fn trace(lines: &Lines) -> Option<Vec<[f32; 2]>> {
    let ([x, _, z], cove) = (lines.home()?, lines.cove()?);
    way(lines, [x, z], cove.field())
}

impl Wayside {
    pub(super) fn new(lines: &Lines) -> Self {
        let mut all = Self::default();
        let Some(cove) = lines.cove() else { return all };
        let seed = lines.of.seed;
        let to = cove.field();
        let small = campaign(lines.of.land);
        if let Some(way) = small.then(|| trace(lines)).flatten() {
            all.along(lines, &way);
            all.way = way;
        }
        let wide = if small { SMALL } else { WIDE };
        let n = wide as i32 / APART + 1;
        for (a, b) in (-n..=n).flat_map(|a| (-n..=n).map(move |b| (a, b))) {
            let roll = |k: u32| unit(dice(seed, a, b, k));
            let at = [to[0] as f32 + (a as f32 + roll(141)) * APART as f32, to[1] as f32 + (b as f32 + roll(142)) * APART as f32];
            let near = 1.0 - sqrt((at[0] - to[0] as f32) * (at[0] - to[0] as f32) + (at[1] - to[1] as f32) * (at[1] - to[1] as f32)) / wide;
            if near > 0.0 && roll(143) < 0.08 + 0.8 * near * near {
                all.put(Group { at, reach: 1.2 + 3.4 * near * (0.5 + 0.5 * roll(144)), full: 0.4 + 0.35 * near });
            }
        }
        all
    }

    fn along(&mut self, lines: &Lines, way: &[[f32; 2]]) {
        let far = |p: &[[f32; 2]]| sqrt((p[1][0] - p[0][0]) * (p[1][0] - p[0][0]) + (p[1][1] - p[0][1]) * (p[1][1] - p[0][1]));
        let whole: f32 = way.windows(2).map(far).sum();
        let (mut gone, mut next, mut n) = (0.0, 0.0, 0);
        for piece in way.windows(2) {
            let long = far(piece);
            while next < gone + long {
                let on = (next - gone) / long.max(0.01);
                let at = [0, 1].map(|i| piece[0][i] + (piece[1][i] - piece[0][i]) * on);
                let k = next / whole.max(1.0);
                next += if n < FIRST { GAPS[1] + 2.0 } else { between(GAPS, k) };
                let [x, z] = at.map(|v| v as i32);
                if lines.near(x, z).is_some_and(|s| s.reach(x, z) > 0.4) {
                    continue;
                }
                // Nobody should have to look for its begin.
                let dense = if n < FIRST { 0.8 } else { k };
                let roll = |i: u32| unit(dice(lines.of.seed, n, 0, i));
                let aside = |i: u32| (roll(i) - 0.5) * 7.0;
                self.put(Group { at: [at[0] + aside(145), at[1] + aside(146)], reach: between([1.7, 4.2], dense) + roll(147), full: between([0.5, 0.75], dense) });
                // Single ones in between.
                self.put(Group { at, reach: 9.0, full: between([0.02, 0.09], k) });
                n += 1;
            }
            gone += long;
        }
    }

    /// Where to go next from a place on the way to the lake.
    pub(super) fn next(&self, cove: &super::cove::Cove, at: [f32; 2]) -> [f32; 2] {
        let water = cove.water().map(|v| v as f32);
        let close = (0..self.way.len()).min_by(|&a, &b| apart(self.way[a], at).total_cmp(&apart(self.way[b], at)));
        match close.filter(|&i| apart(at, cove.field().map(|v| v as f32)) > THERE && apart(self.way[i], at) < BESIDE) {
            Some(i) => self.way[i..].iter().find(|p| apart(**p, self.way[i]) > AHEAD).copied().unwrap_or(water),
            None => water,
        }
    }

    fn put(&mut self, group: Group) {
        let around = |v: f32| (v - group.reach) as i32 >> 4..=((v + group.reach) as i32 + 1) >> 4;
        for key in around(group.at[0]).flat_map(|cx| around(group.at[1]).map(move |cz| (cx, cz))) {
            self.groups.entry(key).or_default().push(group);
        }
    }

    /// Whether one grows in a column, where the ground lets it.
    fn grows(groups: &[Group], seed: u32, x: i32, z: i32) -> bool {
        let n = unit(dice(seed, x, z, 148));
        groups.iter().any(|g| {
            let (dx, dz) = (x as f32 + 0.5 - g.at[0], z as f32 + 0.5 - g.at[1]);
            let far = (dx * dx + dz * dz) / (g.reach * g.reach);
            // Fewer at the rim.
            far < 1.0 && n < g.full * (1.0 - 0.5 * far)
        })
    }

    pub(super) fn build(&self, lines: &Lines, [cx, cz]: [i32; 2], height: &dyn Fn(i32, i32) -> i32, chunk: &mut Chunk) {
        let Some(groups) = self.groups.get(&(cx, cz)).filter(|_| !lines.trodden.holds(cx, cz)) else { return };
        for (lx, lz) in (0..16).flat_map(|lx| (0..16).map(move |lz| (lx, lz))) {
            let (x, z) = (cx * 16 + lx, cz * 16 + lz);
            if !Self::grows(groups, lines.of.seed, x, z) || lines.cove().is_some_and(|c| c.firm(x, z)) {
                continue;
            }
            let (h, bed) = (height(x, z), lines.bed(x, z).is_some());
            let (x, y, z) = (lx as usize, h as usize, lz as usize);
            // A little soil has gathered where they stand in sand.
            let soil = match chunk.get(x, y, z) {
                id @ (block::GRASS | block::SNOW) => id,
                block::SAND | block::GRAVEL if h > SEA_LEVEL && !bed => block::GRASS,
                _ => continue,
            };
            if matches!(chunk.get(x, y + 1, z), block::AIR | block::FLOWERS..=block::TANSY) {
                chunk.set(x, y, z, soil);
                chunk.set(x, y + 1, z, block::SUNFLOWER);
            }
        }
    }
}
