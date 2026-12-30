//! Where a world that somebody already lives in still has room for the still
//! lake: far from everything people changed, from where they are and from
//! what the campaign needs.

use alloc::collections::BTreeSet;
use alloc::vec::Vec;

use super::{campaign, leak, mine, route, ruin, shed, shore, Lines};
use crate::world::CHUNK_Y;

/// Blocks around the lake that have to be free, and how many more would be nice.
const APART: i32 = 24;
const ALONE: i32 = 96;
/// Chunks around somebody that count as lived in.
const HOME: i32 = 4;
/// Stops of the line the campaign goes to.
const STOPS: core::ops::RangeInclusive<i32> = -1..=12;

/// Chunks that belong to somebody.
#[derive(Default)]
pub struct Taken(BTreeSet<(i32, i32)>);

impl Taken {
    /// What people changed, sorted by column, and where they or something of
    /// theirs is.
    pub fn new(lines: &Lines, edits: impl Iterator<Item = (i32, i32, i32)>, lived: impl Iterator<Item = [i32; 2]>) -> Self {
        let mut all = Self::default();
        // Most edits follow one another in the same chunk.
        let mut last = None;
        for (x, _, z) in edits.filter(|c| (0..CHUNK_Y as i32).contains(&c.1)) {
            let key = (x >> 4, z >> 4);
            if last.replace(key) != Some(key) {
                all.0.insert(key);
            }
        }
        lived.for_each(|c| all.settle(c));
        if campaign(lines.of.land) {
            told(lines).into_iter().for_each(|c| all.settle(c));
        }
        all
    }

    fn settle(&mut self, [x, z]: [i32; 2]) {
        let around = |v: i32| (v >> 4) - HOME..=(v >> 4) + HOME;
        self.0.extend(around(x).flat_map(|cx| around(z).map(move |cz| (cx, cz))));
    }

    /// Whether nobody has a square of this half side, or one much wider.
    pub fn free(&self, x: i32, z: i32, half: i32, alone: bool) -> bool {
        let half = half + if alone { ALONE } else { APART };
        self.0.is_empty() || {
            let mut rows = (x - half) >> 4..=(x + half) >> 4;
            rows.all(|cx| self.0.range((cx, (z - half) >> 4)..=(cx, (z + half) >> 4)).next().is_none())
        }
    }
}

/// Where the campaign sends people to, or has them build.
pub(crate) fn told(lines: &Lines) -> Vec<[i32; 2]> {
    let flat = |c: [i32; 3]| [c[0], c[2]];
    let mut all: Vec<[i32; 2]> = STOPS.filter_map(|k| lines.village(k)).map(flat).collect();
    all.extend(lines.home().map(flat));
    all.extend(lines.north().map(|n| flat(n.pos)));
    for which in [route::STRAIGHT, route::COAST] {
        // Between two points of a way there are a few steps more.
        for pair in route::way(lines, which).unwrap_or_default().windows(2) {
            let steps = (pair[1][0] - pair[0][0]).abs().max((pair[1][1] - pair[0][1]).abs()) / 48 + 1;
            all.extend((0..=steps).map(|i| [0, 1].map(|k| pair[0][k] + (pair[1][k] - pair[0][k]) * i / steps)));
        }
    }
    if let Some(ruin) = ruin::Ruin::of(lines) {
        all.push(flat(ruin.core()));
        all.extend(leak::pockets(lines, &ruin).into_iter().map(flat));
    }
    all.extend(mine::mine(lines).map(|m| flat(m.mouth())));
    all.extend(shed::shed(lines).map(|s| flat(s.yard())));
    all.extend(shore::yards(lines).iter().map(|y| flat(y.middle())));
    all
}
