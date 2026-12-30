//! What can be done at the still lake.

use alloc::vec::Vec;

use super::Sim;
use crate::block;
use crate::land::cove::{of, Cove};
use crate::land::NEWEST;
use crate::world::World;

/// A world with the land around the bench.
fn there(seed: u32) -> (Sim, Cove) {
    let cove = of(seed).expect("a place for two");
    let mut world = World::with_land(seed, NEWEST);
    let (cx, cz) = (cove.pos[0] >> 4, cove.pos[2] >> 4);
    for (x, z) in (-3..=3).flat_map(|x| (-6..=3).map(move |z| (cx + x, cz + z))) {
        world.generate_chunk(x, z);
    }
    (Sim::new(world), cove)
}

#[test]
fn the_field_grows_again_and_gives_seeds() {
    let (mut sim, cove) = there(7);
    let flowers = |sim: &Sim| {
        let [x, y, z] = cove.pos;
        (x - 26..x + 26).flat_map(|x| (z - 54..z - 7).flat_map(move |z| (y - 2..y + 8).map(move |y| [x, y, z]))).filter(|c| sim.world.get_block(c[0], c[1], c[2]) == block::SUNFLOWER).collect::<Vec<_>>()
    };
    let all = flowers(&sim);
    assert!(all.len() > 900, "{}", all.len());
    let one = all[all.len() / 2];
    let id = |sim: &Sim, up: i32| sim.world.get_block(one[0], one[1] + up, one[2]);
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
    let cells: Vec<_> = (x - 8..x + 8).flat_map(|x| (z - 6..z + 4).flat_map(move |z| (y - 2..y + 12).map(move |y| [x, y, z]))).collect();
    let look = |sim: &Sim| cells.iter().map(|c| sim.world.get_block(c[0], c[1], c[2])).collect::<Vec<_>>();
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
    let mut world = World::with_land(7, NEWEST);
    let [x, _, z] = [world.start.0, 0, world.start.1];
    world.load_start();
    let y = world.top(x, z);
    world.set_block(x, y, z, block::GRASS);
    let mut sim = Sim::new(world);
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
    let lines = |sim: &Sim| sim.angling.lines.iter().map(|l| l.person).collect::<Vec<_>>();
    assert!(lines(&sim).contains(&1) && lines(&sim).contains(&2) && lines(&sim).len() == 2, "{:?}", lines(&sim));
    sim.leave(1);
    assert!(sim.sits(2) && !sim.sits(1) && sim.sit(3, bench));
}
