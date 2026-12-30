//! Where a world that somebody already lives in still has room for the still
//! lake: far from everything people changed, from where they are and from
//! what the campaign needs.

use alloc::collections::BTreeSet;
use alloc::vec::Vec;

use super::{campaign, leak, mine, route, ruin, shed, shore, Lines};
use crate::snapshot::WorldSnapshot;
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
    /// Everything a save tells about a world.
    pub fn of(lines: &Lines, save: &WorldSnapshot) -> Self {
        let mut all = Self::default();
        // Edits are sorted by their column, most of them follow one another.
        let mut last = None;
        for &(x, y, z) in save.modifications.keys().filter(|c| (0..CHUNK_Y as i32).contains(&c.1)) {
            let key = (x >> 4, z >> 4);
            if last.replace(key) != Some(key) && y >= 0 {
                all.0.insert(key);
            }
        }
        let cell = |p: [f32; 3]| [p[0] as i32, p[2] as i32];
        if !save.player.new_spawn {
            all.settle(cell([save.player.x, 0.0, save.player.z]));
        }
        save.home.iter().for_each(|c| all.settle([c[0], c[2]]));
        for guest in &save.guests {
            all.settle(cell(guest.pos));
            guest.home.iter().for_each(|c| all.settle([c[0], c[2]]));
        }
        save.helper.iter().for_each(|h| all.settle(cell(h.pos)));
        save.animals.iter().for_each(|a| all.settle(cell(a.pos)));
        save.charts.iter().for_each(|c| all.settle([c.at[0], c.at[2]]));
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
fn told(lines: &Lines) -> Vec<[i32; 2]> {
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

#[cfg(test)]
mod tests {
    extern crate std;
    use super::super::{for_story, NEWEST};
    use super::*;
    use crate::block;
    use crate::snapshot::fresh_world;
    use crate::world::World;

    /// Everything the lake shapes lies this near to its middle.
    const HALF: i32 = 152;

    fn save(seed: u32, land: u8) -> WorldSnapshot {
        let mut save = fresh_world(seed, land, true);
        save.summary.id = "old".into();
        save.player.new_spawn = false;
        save
    }

    fn middle(lake: [i32; 3]) -> [i32; 2] {
        [lake[0], lake[2] + 33]
    }

    #[test]
    fn every_old_world_gets_one() {
        for land in 0..=NEWEST {
            for seed in [1, 7, 42, 1234] {
                let began = std::time::Instant::now();
                let mut save = save(seed, land);
                let world = save.world();
                let lake = world.lake().unwrap_or_else(|| panic!("no place in {seed} of land {land}"));
                std::println!("land {land} seed {seed}: {lake:?} in {:?}", began.elapsed());
                // The same again, with the place from the save and without it.
                assert_eq!(save.world().lake(), Some(lake));
                save.lake = None;
                assert_eq!(save.world().lake(), Some(lake));
            }
        }
    }

    #[test]
    fn it_is_a_walk_away_from_the_start() {
        for land in [0, 3, 7, 8] {
            for seed in 100..160 {
                let world = save(seed, land).world();
                let lake = world.lake().expect("a place");
                let far = crate::math::length([(lake[0] - world.start.0) as f32, 0.0, (lake[2] - world.start.1) as f32]);
                std::println!("far {land} {far:.0}");
                assert!((150.0..5000.0).contains(&far), "{seed} of land {land}: {far}");
            }
        }
    }

    #[test]
    fn it_keeps_away_from_what_people_made() {
        for land in [0, 3, 7, 8] {
            let mut first = save(5, land);
            let was = middle(first.world().lake().expect("a place"));
            // Somebody has built just there, and far and wide around home.
            let mut old = save(5, land);
            old.modifications.insert((was[0] + 90, 70, was[1] - 60), block::BRICK);
            for (x, z) in (-60..60).flat_map(|x| (-60..60).map(move |z| (x * 16, z * 16))) {
                old.modifications.insert((x, 70, z), block::BRICK);
            }
            old.home = Some([was[0], 70, was[1]]);
            let all = old.modifications.clone();
            let world = old.world();
            let [x, z] = middle(world.lake().expect("another place"));
            assert!(all.keys().all(|c| (c.0 - x).abs().max((c.2 - z).abs()) > HALF + 8), "land {land}");
            assert_eq!(world.modifications, all);
        }
    }

    #[test]
    fn the_campaign_keeps_its_places() {
        for (seed, land) in [(42, 8), (900, 8), (42, 4)] {
            let of = for_story(seed);
            let mut old = save(of.seed, land);
            let world = old.world();
            let [x, z] = middle(world.lake().expect("a place"));
            let told = told(&world.lines);
            assert!(told.len() > 40, "{}", told.len());
            assert!(told.iter().all(|c| (c[0] - x).abs().max((c[1] - z).abs()) > HALF + 40));
        }
    }

    #[test]
    fn beside_it_nothing_changes() {
        for (seed, land) in [(3, 0), (11, 0), (3, 2), (5, 5), (42, 8), (9, 7)] {
            let world = save(seed, land).world();
            let mut old = World::with_land(seed, land);
            old.settle(None);
            let mut new = World::with_land(seed, land);
            new.settle(world.lake());
            let [x, z] = middle(world.lake().expect("a place"));
            let (cx, cz) = (x >> 4, z >> 4);
            let mut same = 0;
            for (cx, cz) in (cx - 13..=cx + 13).flat_map(|a| (cz - 13..=cz + 13).map(move |b| (a, b))) {
                old.generate_chunk(cx, cz);
                new.generate_chunk(cx, cz);
                let inside = |v: i32, m: i32| (m - HALF..=m + HALF).contains(&v);
                for (lx, lz) in (0..16).flat_map(|a| (0..16).map(move |b| (a, b))) {
                    let (wx, wz) = (cx * 16 + lx, cz * 16 + lz);
                    if inside(wx, x) && inside(wz, z) {
                        continue;
                    }
                    assert!((0..256).all(|y| old.get_block(wx, y, wz) == new.get_block(wx, y, wz)), "land {land} at {wx} {wz}");
                    same += 1;
                }
            }
            assert!(same > 20_000);
            // And at the rim of the place the ground meets without a step.
            for k in -HALF..=HALF {
                for (a, b) in [(x + k, z - HALF), (x + k, z + HALF), (x - HALF, z + k), (x + HALF, z + k)] {
                    assert_eq!(old.height(a, b), new.height(a, b), "land {land} at {a} {b}");
                }
            }
        }
    }
}
