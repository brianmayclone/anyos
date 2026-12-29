//! Sample the opening camera moves in a new campaign, without a renderer.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libforger/src/block.rs"]
mod block;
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
#[path = "../../libs/libforger/src/world.rs"]
mod world;
#[path = "../../apps/forger/src/intro/route.rs"]
mod route;

#[test]
fn seven_shots_clear_the_land_and_end_at_the_players_eyes() {
    for seed in [42, 164, 9001, 77_777, 111_111_030, 113_580_164, 246_913_400, 137_036_937, 220_987_493] {
        let of = land::for_story(seed);
        let mut world = world::World::with_land(of.seed, of.land);
        world.load_start();
        let (x, y, z) = world.spawn();
        let eye = [x, y + 1.62, z];
        let [sx, _, sz] = world.lines.home().unwrap();
        let yaw = math::atan2(sx as f32 - x, z - sz as f32);
        let shots = route::shots(&world, eye, yaw).unwrap_or_else(|| panic!("no intro for seed {seed}"));
        assert_eq!(shots.len(), 7);
        for (i, shot) in shots.iter().enumerate() {
            for step in 0..=32 {
                let (camera, target) = shot.view(step as f32 / 32.0);
                assert!(camera.into_iter().chain(target).all(f32::is_finite), "{seed} shot {i} step {step}");
                assert!(math::length(math::sub(target, camera)) > 1e-6, "{seed} shot {i} step {step}");
                let [a, b, c] = math::cell(camera);
                // Unloaded terrain reads as air. Load only the columns the camera visits.
                if !world.is_loaded(a, c) {
                    world.ensure_chunks_around(a, c, 0);
                }
                assert!(!world.is_solid(a, b, c), "{seed} shot {i} step {step} at {camera:?}");
            }
        }
        assert!(math::length(math::sub(shots[6].view(1.0).0, eye)) < 0.001, "seed {seed}");
    }
}
