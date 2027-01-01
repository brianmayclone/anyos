//! A snake basks by day, a scorpion roams at night. Both defend their
//! ground only after a warning, and break contact after one strike.

use super::{mind, sight, Creature, Deed, Person, Species, Wish};
use crate::land::Region;
use crate::math::*;
use crate::physics::Cell;
use crate::world::World;
use crate::{block, relief};
use alloc::vec::Vec;

pub(super) fn protected(world: &World, x: i32, z: i32) -> bool {
    // The dry starting spot can be up to 24 cells from the nominal start.
    (x - world.start.0).abs().max((z - world.start.1).abs()) <= 48
        || world.lines.cove().is_some_and(|c| c.quiet(x, z))
        || world.village(x, z).is_some_and(|s| (s.pos[0] - x).abs() < 34 && (s.pos[2] - z).abs() < 34)
}

/// Sand can continue across a biome boundary. The original, unzoned
/// terrain has no regions and never spawns these animals.
fn territory(world: &World, x: i32, z: i32) -> bool {
    !protected(world, x, z) && (world.land == 0 || world.lines.region([x, 0, z]) == Region::Desert)
}

/// One chance per suitable surface picked by the usual spawn round.
pub(super) fn spawn(world: &World, at: Cell, dark: bool, animals: &[Creature], random: &mut Random) -> Option<Species> {
    let [x, y, z] = at;
    // Keep room for a scorpion when the snake goes to sleep and vice versa.
    let species = if dark { Species::Scorpion } else { Species::Snake };
    if world.land == 0 || world.get_block(x, y - 1, z) != block::SAND
        || world.get_block(x, y, z) != block::AIR || world.modifications.contains_key(&(x, y - 1, z))
        || !territory(world, x, z)
        || animals.iter().any(|c| c.species == species)
        || random.next() % 16 != 0 || super::lit(world, at)
    {
        return None;
    }
    Some(species)
}

fn rock(id: block::Id) -> bool {
    matches!(id, block::STONE | block::SANDSTONE | block::LIMESTONE | block::BASALT)
}

/// Find the nearest crevice under a stone. Looking only at the column's
/// surface would put a small animal on top of the rock instead.
fn shelter(world: &World, [x, y, z]: Cell) -> Option<Cell> {
    for r in 0i32..=3 {
        for dx in -r..=r {
            for dz in -r..=r {
                if dx.abs().max(dz.abs()) != r { continue; }
                let (u, v) = (x + dx, z + dz);
                for h in [y, y - 1, y + 1] {
                    if rock(world.get_block(u, h + 1, v)) && world.get_block(u, h, v) == block::AIR
                        && world.is_solid(u, h - 1, v) && territory(world, u, v)
                    {
                        return Some([u, h, v]);
                    }
                }
            }
        }
    }
    None
}

fn stroll(c: &mut Creature, world: &World, dark: bool, random: &mut Random, dt: f32) -> Wish {
    let awake = dark == (c.species == Species::Scorpion);
    c.mind.rest -= dt;
    if !c.mind.way.is_empty() && c.mind.work > 0.0 {
        let goal = c.mind.goal;
        return mind::go(c, world, goal, 0, 0.6, dt);
    }
    c.mind.way.clear();
    c.farm.lying = !awake && c.grounded;
    if c.mind.rest > 0.0 {
        return Wish::default();
    }
    let here = relief::standing(world, c.pos);
    let goal = if awake {
        // Long sunny pauses for the snake, short stops for the scorpion.
        c.mind.rest = if dark { 2.0 + random.unit() * 4.0 } else { 8.0 + random.unit() * 12.0 };
        let x = floor(c.pos[0] + random.around(4.0));
        let z = floor(c.pos[2] + random.around(4.0));
        super::ground(world, x, z)
            .filter(|&y| (y - here[1]).abs() <= 1 && territory(world, x, z)
                && matches!(world.get_block(x, y - 1, z), block::SAND | block::SANDSTONE | block::STONE))
            .map(|y| [x, y, z])
    } else {
        c.mind.rest = 9.0 + random.unit() * 5.0;
        shelter(world, here)
    };
    let Some(to) = goal.filter(|&p| p != here) else { return Wish::default() };
    c.mind.work = 5.0;
    c.farm.lying = false;
    mind::go(c, world, to, 0, 0.6, dt)
}

/// A detour to an open spot or a flight after biting can still cross a
/// protected boundary. Leave room to slow down before entering the cell.
fn outside(c: &mut Creature, world: &World, wish: Wish) -> Wish {
    if wish.go == [0.0; 3] {
        return wish;
    }
    let [x, _, z] = cell(c.pos);
    let [u, _, v] = cell(add(c.pos, scale(normalize(wish.go), 0.55)));
    if (u != x || v != z) && !territory(world, u, v) {
        c.mind.way.clear();
        return Wish::default();
    }
    wish
}

pub(super) fn roam(c: &mut Creature, world: &World, people: &[Person], dark: bool, random: &mut Random,
                   deeds: &mut Vec<Deed>, dt: f32) -> Wish {
    c.wary.flees = (c.wary.flees - dt).max(0.0);
    if c.wary.flees > 0.0 {
        let away = sub(c.pos, c.wary.from);
        let go = normalize([away[0], 0.0, away[2] + 0.001]);
        return outside(c, world, Wish { go, ..Wish::default() });
    }
    // Check at ankle height. A high line of sight can cross a low wall.
    let near = mind::nearest(people, c.pos, |p| {
        let gap = sub(p.pos, c.pos);
        p.mortal && dot(gap, gap) < 9.0
            && territory(world, floor(p.pos[0]), floor(p.pos[2]))
            && sight::clear(world, add(c.pos, [0.0, 0.25, 0.0]), add(p.pos, [0.0, 0.35, 0.0]))
    }).filter(|_| territory(world, floor(c.pos[0]), floor(c.pos[2])));
    // A newcomer gets the whole warning, even if somebody else just left.
    let target = near.map(|(p, _)| p.id);
    // Lower the head or tail for several network updates. The rising
    // edge plays the warning on both host and guests, then the timer runs.
    if target != c.mind.prey && c.mind.prey.is_some() {
        c.nature.warned = -0.2;
    } else if c.nature.warned < 0.0 {
        c.nature.warned = (c.nature.warned + dt).min(0.0);
    } else if target.is_some() && target == c.mind.prey {
        c.nature.warned += dt;
    } else {
        c.nature.warned = 0.0;
    }
    c.mind.prey = target;
    c.nature.rears = near.is_some() && c.nature.warned >= 0.0;
    let Some((who, far)) = near else {
        let wish = stroll(c, world, dark, random, dt);
        return outside(c, world, wish);
    };
    c.farm.lying = false;
    c.farm.alert = true;
    c.mind.way.clear();
    let gap = sub(who.pos, c.pos);
    // Crowd steering keeps a stationary animal about one metre away.
    let (reach, damage) = if c.species == Species::Snake { (1.22, 12.0) } else { (1.10, 8.0) };
    if far < reach && gap[1].abs() < 0.65 && c.nature.warned >= 1.25 && c.mind.strike <= 0.0 {
        deeds.push(Deed::Strike { person: who.id, damage, from: c.pos, by: c.species });
        c.mind.strike = 5.0;
        c.mind.prey = None;
        (c.nature.rears, c.nature.warned) = (false, 0.0);
        (c.wary.flees, c.wary.from) = (2.5, who.pos);
    }
    Wish { look: Some(gap), ..Wish::default() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::land;

    #[test]
    fn wild_sand_has_one_visitor_by_day_and_another_by_night() {
        let mut world = World::with_land(42, land::NEWEST);
        // Generate only candidate chunks. Sand also occurs on river banks.
        let at = (1..=64).flat_map(|i| (-8..=8).map(move |j| (128 * i + 8, 128 * j + 8)))
            .find_map(|(x, z)| {
                if world.lines.region([x, 0, z]) != Region::Desert || protected(&world, x, z) {
                    return None;
                }
                world.generate_chunk(x.div_euclid(16), z.div_euclid(16));
                let y = super::super::ground(&world, x, z)?;
                let at = [x, y, z];
                (world.get_block(x, y - 1, z) == block::SAND && world.get_block(x, y, z) == block::AIR
                    && !super::super::lit(&world, at)).then_some(at)
            }).expect("dry sand in the desert");
        let [x, y, z] = at;
        // Repeat exactly the same successful draw for the exclusion cases.
        let seed = (0..256).find(|&i| spawn(&world, at, false, &[], &mut Random(i)).is_some()).unwrap();
        let pick = |w: &World, dark, animals: &[Creature]| spawn(w, at, dark, animals, &mut Random(seed));
        let pos = [x as f32 + 0.5, y as f32, z as f32 + 0.5];
        for (dark, kind) in [(false, Species::Snake), (true, Species::Scorpion)] {
            assert_eq!(pick(&world, dark, &[]), Some(kind));
            let present = [Creature::shown(1, kind, pos)];
            assert_eq!(pick(&world, dark, &present), None);
            assert!(pick(&world, !dark, &present).is_some());
        }
        let start = world.start;
        world.start = (x - 48, z);
        assert_eq!(pick(&world, false, &[]), None);
        world.start = start;
        world.set_block(x, y - 1, z, block::SAND);
        assert_eq!(pick(&world, true, &[]), None);

        // A sandy surface outside the desert must fail the same draw even
        // when there is no player edit, light, village or water nearby.
        let u = (1..=128).map(|i| i * 128 + 8).find(|&u| {
            !protected(&world, u, 8) && world.lines.region([u, 101, 8]) != Region::Desert
        }).unwrap();
        let mut sand = crate::world::Chunk::new();
        sand.set(8, 100, 8, block::SAND);
        sand.survey();
        world.chunks.insert((u / 16, 0), sand);
        assert_eq!(spawn(&world, [u, 101, 8], false, &[], &mut Random(seed)), None);
    }

    #[test]
    fn the_desert_edge_stops_flight_and_a_new_target_hears_a_fresh_warning() {
        let world = World::with_land(42, land::NEWEST);
        let z = 8;
        let x = (96..8192).find(|&x| {
            territory(&world, x, z) && !protected(&world, x + 1, z)
                && world.lines.region([x + 1, 0, z]) != Region::Desert
        }).expect("east edge of a desert");
        let here = [x as f32 + 0.5, 151.0, z as f32 + 0.5];
        let first = Person { id: 1, pos: here, ahead: [1., 0., 0.], hand: block::AIR, mortal: true };
        let other = Person { id: 2, ..first };
        let across = Person { pos: add(here, [1., 0., 0.]), ..first };
        for kind in [Species::Snake, Species::Scorpion] {
            let mut c = Creature::shown(1, kind, here);
            let outward = Wish { go: [1., 0., 0.], ..Wish::default() };
            assert_eq!(outside(&mut c, &world, outward).go, [0.; 3]);
            let mut deeds = Vec::new();
            let mut random = Random(31);
            let mut step = |person| {
                roam(&mut c, &world, &[person], false, &mut random, &mut deeds, 1.0 / 60.0);
                c.nature.rears
            };
            for _ in 0..90 { assert!(!step(across)); }
            for _ in 0..60 { assert!(step(first)); }
            for _ in 0..9 { assert!(!step(other)); }
            for _ in 0..65 { step(other); }
            assert!(step(other));
            assert!(deeds.is_empty());
        }
    }

    #[test]
    fn the_station_village_and_cove_are_safe_even_far_from_the_start() {
        let mut world = World::with_land(42, land::NEWEST);
        let [x, _, z] = world.lines.home().unwrap();
        let village = world.village(x, z).unwrap().pos;
        let lake = world.lines.cove().unwrap();
        world.start = (100_000, 100_000);
        assert!(!lake.quiet(village[0], village[2]));
        assert!(protected(&world, village[0] + 30, village[2]));
        let [x, _, z] = lake.pos;
        assert!(world.village(x, z).is_none_or(|s| (s.pos[0] - x).abs().max((s.pos[2] - z).abs()) >= 34));
        assert!(protected(&world, x, z));
    }

    #[test]
    fn shelter_is_under_the_rock_and_flight_stops_before_the_start() {
        let mut world = World::new(42);
        world.bare_chunk(49, 8);
        for x in 48..=54 {
            world.set_block(x, 100, 8, block::BEDROCK);
        }
        // The closer overhang would lead into the protected starting area.
        for x in [48, 51] {
            world.set_block(x, 102, 8, block::SANDSTONE);
        }
        let here = [49, 101, 8];
        assert_eq!(shelter(&world, here), Some([51, 101, 8]));
        for (kind, dark) in [(Species::Snake, true), (Species::Scorpion, false)] {
            let mut c = Creature::shown(1, kind, [49.5, 101.0, 8.5]);
            c.grounded = true;
            let mut random = Random(17);
            let mut deeds = Vec::new();
            let dt = 1.0 / 60.0;
            let wish = roam(&mut c, &world, &[], dark, &mut random, &mut deeds, dt);
            assert!(wish.go[0] > 0.0);
            assert_eq!(c.mind.goal, [51, 101, 8]);
            c.pos[0] = 51.5;
            c.wary.flees = 3.0;
            c.wary.from = [52.5, 101.0, 8.5];
            for _ in 0..165 {
                c.mind.tick(dt);
                let wish = roam(&mut c, &world, &[], dark, &mut random, &mut deeds, dt);
                c.walk(&world, wish, &[], dt);
                assert!(c.pos[0] >= 49.0);
            }
            assert!(c.pos[0] < 50.0);
        }
    }
}
