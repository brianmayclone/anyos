//! A step onto ice or a platform must not turn into a jump.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libforger/src/block.rs"]
mod block;
#[path = "../../libs/libforger/src/diving.rs"]
mod diving;
#[path = "../../libs/libforger/src/gait.rs"]
mod gait;
#[path = "../../libs/libforger/src/land.rs"]
mod land;
#[path = "../../libs/libforger/src/math.rs"]
mod math;
#[path = "../../libs/libforger/src/noise.rs"]
mod noise;
#[path = "../../libs/libforger/src/physics.rs"]
mod physics;
#[path = "../../libs/libforger/src/relief.rs"]
mod relief;
#[path = "../../libs/libforger/src/survival.rs"]
mod survival;
#[path = "../../libs/libforger/src/world.rs"]
mod world;
#[path = "../../apps/forger/src/player.rs"]
mod player;

// Link the physics library directly on the host.
extern crate self as libphysics_client;
use libphysics::{
    physics_create_player as create_player, physics_init, physics_is_flying as is_flying,
    physics_is_on_ground as is_on_ground, physics_set_flying as set_flying,
    physics_set_velocity as set_velocity, physics_step as step,
};

fn get_position(id: u32) -> (f32, f32, f32) {
    let [mut x, mut y, mut z] = [0.0; 3];
    libphysics::physics_get_position(id, &mut x, &mut y, &mut z);
    (x, y, z)
}

fn get_velocity(id: u32) -> (f32, f32, f32) {
    let [mut x, mut y, mut z] = [0.0; 3];
    libphysics::physics_get_velocity(id, &mut x, &mut y, &mut z);
    (x, y, z)
}

extern crate self as libgl_client;

fn sin(a: f32) -> f32 { a.sin() }
fn cos(a: f32) -> f32 { a.cos() }
use math::sqrt;
use player::Player;
use survival::{STEP, Vitals};
use world::{World, SEA_LEVEL};

mod state {
    pub extern "C" fn world_query(_: i32, y: i32, _: i32) -> bool {
        y < super::SEA_LEVEL - 3
    }
}

fn lake() -> World {
    let mut w = World::new(164);
    w.bare_chunk(0, 0);
    let chunk = w.chunks.get_mut(&(0, 0)).unwrap();
    for x in 0..16 {
        for z in 0..16 {
            let bed = SEA_LEVEL as usize - 4;
            chunk.set(x, bed, z, block::DIRT);
            for y in bed + 1..=SEA_LEVEL as usize {
                chunk.set(x, y, z, block::WATER);
            }
        }
    }
    w.ice.grown = 40.0;
    w
}

// libphysics has one global world, so run the cases in sequence.
#[test]
fn stepping_onto_ice_and_jumping_from_a_platform() {
    let mut w = lake();
    let h = w.level();
    physics_init(state::world_query);
    let mut p = Player::new(4.5, h - 0.8, 4.5);
    let mut life = Vitals::new(true);
    for tick in 0..300 {
        let (x, y, z) = p.position();
        let wet = w.is_under([x, y + 0.3, z]);
        p.floor = w.ice_floor([x, y, z]);
        p.lid = w.ice_lid([x, y, z]);
        if tick == 0 {
            assert!(wet && p.floor == Some(h));
        }
        p.update(&w, STEP, wet, false);
        let feet = p.position().1;
        assert!((feet - h).abs() < 0.01, "tick {tick}, feet {feet}, ice {h}");
        assert!(!life.step(feet, p.on_ground(), wet, false));
    }
    assert!(p.on_ground());
    assert_eq!(life.health, 100.0);

    // Jump just as the platform rises. Its step should never multiply the jump.
    for rise in [0.0, 0.35] {
        p.move_to(4.5, h, 4.5);
        p.floor = Some(h);
        p.update(&w, STEP, false, false);
        assert!(p.on_ground());
        p.floor = Some(h + rise);
        p.jump = true;
        p.update(&w, STEP, false, false);
        p.jump = false;
        let mut peak = p.position().1;
        for _ in 0..60 {
            p.update(&w, STEP, false, false);
            peak = peak.max(p.position().1);
        }
        assert!((0.90..1.10).contains(&(peak - h - rise)), "rise {rise}, peak {peak}");
        assert!(p.on_ground());
    }

    // Walk up the slope between two columns one block apart in height.
    let chunk = w.chunks.get_mut(&(0, 0)).unwrap();
    for x in 7..14 {
        for z in 3..6 {
            chunk.set(x, SEA_LEVEL as usize + 1 + usize::from(x >= 10), z, block::DIRT);
        }
    }
    chunk.survey();
    p.move_to(9.05, h + 1.025, 4.5);
    p.floor = None;
    p.right = true;
    for _ in 0..26 {
        p.update(&w, STEP, false, false);
        let (x, y, z) = p.position();
        let surface = relief::height(&w, [x, 200.0, z]).unwrap();
        let ground = relief::sill(&w, [x, surface, z], player::PLAYER_WIDTH * 0.5).unwrap_or(surface);
        assert!((y - ground).abs() < 0.01 && p.on_ground(), "x={x} y={y} ground={ground} on_ground={}", p.on_ground());
    }
    assert!(p.position().1 > h + 1.9);
    p.right = false;

    p.move_to(4.5, h + 10.0, 4.5);
    p.floor = Some(h);
    for _ in 0..60 {
        p.update(&w, STEP, false, false);
        assert!(!life.step(p.position().1, p.on_ground(), false, false));
    }
    assert!(p.on_ground() && life.health < 100.0);
}
