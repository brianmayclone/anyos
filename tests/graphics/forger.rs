//! Exercise production rules without a window or a running anyOS image.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libforger/src/research.rs"]
mod research;
#[path = "../../libs/libforger/src/block.rs"]
mod block;
#[path = "../../libs/libforger/src/inventory.rs"]
mod inventory;
#[path = "../../libs/libforger/src/noise.rs"]
mod noise;
#[path = "../../libs/libforger/src/diving.rs"]
mod diving;
#[path = "../../libs/libforger/src/survival.rs"]
mod survival;
#[path = "../../libs/libforger/src/math.rs"]
mod math;
#[path = "../../libs/libforger/src/land.rs"]
mod land;
#[path = "../../libs/libforger/src/relief.rs"]
mod relief;
#[path = "../../libs/libforger/src/world.rs"]
mod world;

use inventory::{Inventory, MATERIALS};
use survival::{Clock, Vitals};

#[test]
fn the_wheel_reaches_empty_slots_while_the_bag_is_open() {
    let mut inv = Inventory::new();
    inv.step_slot(-1);
    assert_eq!(inv.selected_slot(), 8);
    inv.step_slot(1);
    inv.step_slot(1);
    assert_eq!((inv.selected_slot(), inv.selected_block()), (1, None));
}

#[test]
fn full_palette_rebind_and_wheel() {
    let mut inv = Inventory::new();
    for b in MATERIALS {
        assert!(inv.add_block(b));
    }
    let first = inv.selected_block();
    inv.select_next_filled(1);
    assert_ne!(inv.selected_block(), first);
    inv.select_next_filled(-1);
    assert_eq!(inv.selected_block(), first);
    assert!(inv.bind(block::GLASS));
    assert_eq!(inv.selected_block(), Some(block::GLASS));
    assert!(inv.bind(block::STONE));
    assert_eq!(inv.slot_block(2), Some(block::GLASS));
    assert!(inv.consume_selected());
    assert_eq!(inv.selected_block(), None);
    assert_eq!(inv.slot_block(2), Some(block::GLASS));
    assert_eq!(inv.count(block::GRASS), 1);
}

#[test]
fn crafting_is_atomic_and_round_trips() {
    let mut inv = Inventory::new();
    assert!(!inv.craft(0, false, 0));
    inv.add_block(block::WOOD_LOG);
    assert!(inv.craft(0, false, 0));
    assert!(!inv.craft(0, false, 0));
    assert_eq!(inv.count(block::WOOD_LOG), 0);
    assert_eq!(inv.count(block::WOOD_PLANKS), 4);
    assert!(inv.craft(2, false, 0));
    // Bricks need a workbench, and all ingredients count.
    let mut mason = Inventory::new();
    for _ in 0..4 {
        mason.add_block(block::STONE);
    }
    assert!(!mason.craft(4, false, 0) && mason.craft(4, true, 0));
    mason.add_block(block::GLASS);
    assert!(!mason.craft(8, true, 0), "no cable for the lamp");
    assert_eq!(mason.count(block::GLASS), 1);
    let mut restored = Inventory::new();
    restored.restore_snapshot(
        inv.counts_snapshot(),
        inv.hotbar_snapshot(),
        inv.selected_slot(),
    );
    assert_eq!(restored.count(block::TORCH), 1);
    assert_eq!(restored.count(block::WOOD_PLANKS), 2);
    assert_eq!(restored.selected_block(), inv.selected_block());
}

#[test]
fn what_was_made_goes_to_the_chosen_slot_of_a_full_bar() {
    let mut inv = Inventory::new();
    let bench = inventory::RECIPES.iter().position(|r| r.product == block::WORKBENCH).unwrap();
    MATERIALS.into_iter().filter(|id| ![block::WORKBENCH, block::WOOD_PLANKS].contains(id)).take(9).for_each(|id| inv.gain(id, 1));
    inv.gain(block::WOOD_PLANKS, 4);
    inv.set_selected_slot(2);
    let before = inv.selected_block().unwrap();
    assert!(!inv.bind(block::WORKBENCH), "nothing was made yet");
    assert_eq!(inv.selected_block(), Some(before));
    assert!(inv.craft(bench, false, 0));
    assert_eq!(inv.selected_block(), Some(before), "the bar is full");
    assert!(inv.bind(block::WORKBENCH));
    assert_eq!(inv.slot_block(2), Some(block::WORKBENCH));
    assert_eq!(inv.count(before), 1);
}

#[test]
fn stale_and_malformed_snapshot_is_sanitized() {
    let mut inv = Inventory::new();
    inv.restore_snapshot(
        [65535; block::KINDS],
        [255, 0, 6, 18, 1, 1, 1, 1, 1],
        99,
    );
    assert_eq!(inv.hotbar_snapshot(), [0, 0, 0, 0, 1, 0, 0, 0, 0]);
    assert!(!inv.add_block(255));
    assert!(!inv.add_block(block::WOOD_PLANKS));
    assert!(!inv.craft(0, false, 0));
    assert_eq!(inv.count(block::WOOD_LOG), 65535);
}

#[test]
fn ground_fall_water_and_rescue() {
    let mut v = Vitals::new(true);
    assert!(!v.step(17.0, false, false, false));
    assert!(!v.step(10.0, true, false, false));
    assert!((v.health - 72.0).abs() < 0.001);
    v.step(40.0, false, false, false);
    v.step(10.0, true, true, true);
    assert!((v.health - 72.0).abs() < 0.001);
    for _ in 0..1100 {
        if v.step(10.0, false, true, true) {
            break;
        }
    }
    assert!(v.health <= 0.0);
    assert_eq!((v.deaths, v.dead), (1, Some(survival::Cause::Drowned)));
    // Nobody dies twice, and nothing heals or hurts the dead.
    v.hurt(50.0, survival::Cause::Wolf);
    assert!((0..600).all(|_| !v.step(-40.0, true, false, false)));
    assert_eq!((v.deaths, v.dead, v.health), (1, Some(survival::Cause::Drowned), 0.0));
    v.rescue();
    assert_eq!((v.deaths, v.dead), (1, None));
    assert_eq!(v.health, 100.0);
    assert_eq!(v.breath.air, diving::LUNGS);
    let mut free = Vitals::new(false);
    for _ in 0..1200 {
        assert!(!free.step(0.0, false, true, true));
    }
}

#[test]
fn motion_uses_wall_time_and_caps_catchup() {
    for fps in [15u32, 30, 60, 144] {
        let mut clock = Clock::default();
        let ticks: u32 = (0..=fps)
            .map(|i| clock.steps((u32::MAX - 100).wrapping_add(i * 1000 / fps)))
            .sum();
        assert_eq!(ticks, 60);
        assert!(clock.steps(10_000) <= 9);
    }
}

#[test]
fn spawn_has_headroom_and_no_cell_can_be_placed_inside_player() {
    for seed in [42, 164, 1, 99] {
        let mut w = world::World::new(seed);
        w.ensure_chunks_around(0, 0, 2);
        let spawn = w.spawn();
        let (x, y, z) = (
            spawn.0.floor() as i32,
            spawn.1 as i32,
            spawn.2.floor() as i32,
        );
        assert!(!w.is_solid(x, y, z) && !w.is_solid(x, y + 1, z));
        assert!(w.is_solid(x, y - 1, z) || w.get_block(x, y - 1, z) == block::WATER);
        for dy in [0, 1] {
            assert!(survival::overlaps_player(spawn, 0.6, 1.8, (x, y + dy, z)));
        }
        assert!(!survival::overlaps_player(spawn, 0.6, 1.8, (x, y - 1, z)));
        assert!(!w.can_place(x, -1, z));
        assert!(!w.can_place(1000, y, 1000));
    }
}

#[test]
fn streaming_evicts_far_chunks_and_replays_player_edits() {
    let mut w = world::World::new(164);
    w.stream_around(&[(-1, -1, 1)], 99, |_, _| panic!());
    w.set_block(-1, 180, -1, block::TORCH);
    assert!(!w.is_solid(-1, 180, -1));
    let mut freed = Vec::new();
    for x in 0..15 {
        w.stream_around(&[(x * 16, 0, 1)], 99, |x, z| freed.push((x, z)));
        assert!(w.chunks.len() <= 25);
    }
    assert!(freed.contains(&(-1, -1)));
    assert_eq!(w.get_block(-1, 180, -1), block::AIR);
    w.stream_around(&[(-1, -1, 1)], 99, |_, _| {});
    assert_eq!(w.get_block(-1, 180, -1), block::TORCH);
}
