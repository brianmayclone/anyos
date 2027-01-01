//! When the sunflowers turn to the lake, and which way that is.
#![allow(dead_code)]
extern crate alloc;
extern crate self as anyos_std;
pub mod i18n {
    pub fn lang() -> &'static str {
        "en"
    }
}
#[path = "../../libs/libforger/src/block.rs"]
mod block;
#[path = "../../libs/libforger/src/circuit.rs"]
mod circuit;
#[path = "../../libs/libforger/src/math.rs"]
mod math;
#[path = "../../libs/libforger/src/machines.rs"]
mod machines;
#[path = "../../libs/libforger/src/physics.rs"]
mod physics;
#[path = "../../apps/forger/src/mesh.rs"]
mod mesh;
#[path = "../../libs/libforger/src/noise.rs"]
mod noise;
#[path = "../../apps/forger/src/render/beckon.rs"]
mod beckon;
#[path = "../../apps/forger/src/render/glow.rs"]
mod glow;
#[path = "../../apps/forger/src/render/surface.rs"]
mod surface;
#[path = "../../apps/forger/src/textures.rs"]
mod textures;
#[path = "../../libs/libforger/src/land.rs"]
mod land;
#[path = "../../libs/libforger/src/relief.rs"]
mod relief;
#[path = "../../libs/libforger/src/tokamak.rs"]
mod tokamak;
#[path = "../../libs/libforger/src/world.rs"]
mod world;

use beckon::{around, between, night, Beckon, POINT, TURN, WAIT};
use math::V3;
use mesh::sunflower;

const HERE: V3 = [10.0, 70.0, 10.0];
const NOON: f32 = 12.0;

/// Let some seconds pass, 40 pictures in each. Returns how far they turned.
fn wait(b: &mut Beckon, feet: V3, close: bool, hour: f32, seconds: f32) -> f32 {
    (0..(seconds * 40.0) as u32).fold(0.0, |_, _| b.step(feet, close, hour, 25.0))
}

#[test]
fn they_turn_after_half_a_minute_point_and_turn_back() {
    let mut b = Beckon::default();
    assert_eq!(wait(&mut b, HERE, true, NOON, 29.8), 0.0);
    let mut all: Vec<f32> = (0..40 * 60).map(|_| b.step(HERE, true, NOON, 25.0)).collect();
    let begin = all.iter().position(|k| *k > 0.0).unwrap() as f32 * 0.025;
    let full = all.iter().filter(|k| **k >= 1.0).count() as f32 * 0.025;
    assert!((0.0..0.6).contains(&begin), "{begin}");
    assert!((full - POINT / 1000.0).abs() < 0.2, "{full}");
    // Slowly there and slowly back, never a jump.
    assert!(all.windows(2).all(|p| (p[1] - p[0]).abs() < 0.0065));
    let turning = all.iter().filter(|k| **k > 0.0 && **k < 1.0).count() as f32 * 0.025;
    assert!((turning - 2.0 * TURN / 1000.0).abs() < 0.3, "{turning}");
    // Once for whoever stands there, however long.
    assert_eq!(all.pop(), Some(0.0));
    assert_eq!(wait(&mut b, HERE, true, NOON, 300.0), 0.0);
    // A few steps, and they do it again after another half minute.
    let there = [12.0, 70.0, 10.0];
    assert_eq!(wait(&mut b, there, true, NOON, WAIT / 1000.0 - 0.2), 0.0);
    assert_eq!(wait(&mut b, there, true, NOON, 8.0), 1.0);
}

#[test]
fn whoever_leaves_too_early_sees_nothing() {
    let mut b = Beckon::default();
    // A step just before the time is over begins it again.
    assert_eq!(wait(&mut b, HERE, true, NOON, 29.0), 0.0);
    let near = [10.4, 70.0, 10.0];
    assert_eq!(wait(&mut b, near, true, NOON, 29.0), 0.0);
    // So does leaving and coming back.
    assert_eq!(wait(&mut b, [40.0, 70.0, 10.0], false, NOON, 5.0), 0.0);
    assert_eq!(wait(&mut b, near, true, NOON, 29.0), 0.0);
    assert!(wait(&mut b, near, true, NOON, 2.0) > 0.0);
    // Standing still elsewhere is nothing.
    assert_eq!(wait(&mut Beckon::default(), HERE, false, NOON, 100.0), 0.0);
    // Nobody stands still while walking slowly.
    let mut slow = Beckon::default();
    assert!((0..40 * 90).all(|i| slow.step([10.0 + i as f32 * 0.01, 70.0, 10.0], true, NOON, 25.0) == 0.0));
}

#[test]
fn whoever_leaves_later_sees_them_turn_back_slowly() {
    for seconds in [33.0, 40.0] {
        let mut b = Beckon::default();
        let was = wait(&mut b, HERE, true, NOON, seconds);
        assert!(was > 0.3);
        let away = [14.0, 70.0, 10.0];
        let first = b.step(away, true, NOON, 25.0);
        assert!(first <= was && was - first < 0.0065);
        assert_eq!(wait(&mut b, away, true, NOON, 6.1), 0.0);
        assert_eq!(wait(&mut b, away, true, NOON, 23.0), 0.0);
        assert_eq!(wait(&mut b, away, true, NOON, 8.0), 1.0);
    }
}

#[test]
fn at_night_they_look_there_all_the_time() {
    for hour in [18.0, 21.0, 23.99, 0.0, 3.0, 5.99] {
        assert_eq!(night(hour), 1.0, "{hour}");
        assert_eq!(Beckon::default().step(HERE, false, hour, 25.0), 1.0);
    }
    for hour in [6.5, 9.0, 12.0, 17.5] {
        assert_eq!(night(hour), 0.0, "{hour}");
    }
    // Neither dusk nor dawn makes them jump, also while they point somewhere.
    let mut b = Beckon::default();
    wait(&mut b, HERE, true, 17.5, 38.0);
    let mut last = 1.0;
    for i in 0..15_000 {
        let k = b.step(HERE, true, (17.5 + i as f32 * 0.001) % 24.0, 50.0);
        assert!((k - last).abs() < 0.013, "{i}: {last} {k}");
        last = k;
    }
    // By day the half minute begins at dawn.
    assert_eq!(last, 0.0);
    let mut b = Beckon::default();
    assert_eq!(wait(&mut b, HERE, true, 3.0, 100.0), 1.0);
    wait(&mut b, HERE, true, 6.5, 10.0);
    assert_eq!(wait(&mut b, HERE, true, 6.5, 19.0), 0.0);
}

/// Whatever the hour and wherever the lake is.
#[test]
fn heads_take_the_short_way_and_stay_one_long() {
    for step in 0..sunflower::STEPS {
        let sun = sunflower::facing(step as u8);
        for turn in 0..16 {
            let (s, c) = math::sin_cos(turn as f32 * 0.3927);
            let lake = math::normalize([s, 0.22, c]);
            let way = around(sun, lake, None);
            assert!(way.abs() < 3.1417);
            let mut last = sun;
            for k in 0..=100 {
                let look = between(sun, lake, way, k as f32 * 0.01);
                assert!((math::length(look) - 1.0).abs() < 0.01, "{look:?}");
                assert!(math::length(math::sub(look, last)) < 0.05, "{last:?} {look:?}");
                last = look;
            }
            assert!(math::length(math::sub(between(sun, lake, way, 0.0), sun)) < 0.02);
            assert!(math::length(math::sub(last, lake)) < 0.02);
        }
    }
}

/// Following the heads one gets to the water, from the first village too.
#[test]
fn they_lead_to_the_lake() {
    for seed in [42, 7, 900, 1234, 815310592] {
        let of = land::for_story(seed);
        // As a new world keeps it.
        let lake = land::cove::find(&land::Lines::new(of), &Default::default()).map(|c| c.pos);
        let lines = land::Lines::with_lake(of, lake);
        let water = lines.cove().unwrap().water().map(|v| v as f32);
        let home = lines.home().unwrap();
        for from in [[home[0], home[2]], [water[0] as i32 + 200, water[1] as i32 - 150], [water[0] as i32 - 90, water[1] as i32 + 20]] {
            let mut at = from.map(|v| v as f32);
            let mut steps = 0;
            while (at[0] - water[0]).abs().max((at[1] - water[1]).abs()) > 12.0 {
                let way = lines.lakeward(at.map(|v| v as i32)).unwrap();
                assert!((way[0] * way[0] + way[1] * way[1] - 1.0).abs() < 0.001);
                at = [0, 1].map(|i| at[i] + way[i] * 8.0);
                steps += 1;
                assert!(steps < 2000, "{seed}: lost at {at:?}, water {water:?}");
            }
        }
    }
    // Worlds without the lake have no way there.
    assert_eq!(land::Lines::with_lake(land::for_story(42), None).lakeward([0, 0]), None);
}

/// Nobody sees the sky through the back of a head.
#[test]
fn heads_are_closed_from_behind() {
    const F: usize = mesh::FLOATS_PER_VERTEX;
    let look = math::normalize([0.0, 0.22, 1.0]);
    let mut whole = Vec::new();
    sunflower::plant(&mut whole, [0.0; 3], 77, look, 1.0);
    let high = whole.chunks_exact(F).map(|v| v[1]).fold(0.0, f32::max);
    // The middle of the seeds is where most corners meet.
    let mut all = std::collections::BTreeMap::<[u32; 3], (usize, V3)>::new();
    for v in whole.chunks_exact(F).filter(|v| v[1] > high - 0.5) {
        all.entry([v[0], v[1], v[2]].map(f32::to_bits)).or_insert((0, [v[0], v[1], v[2]])).0 += 1;
    }
    let mut ends: Vec<_> = all.values().filter(|c| c.0 == 12).map(|c| c.1).collect();
    ends.sort_by(|a, b| a[2].total_cmp(&b[2]));
    assert_eq!(ends.len(), 2, "one tip in front, one behind: {ends:?}");
    assert!((0.08..0.16).contains(&math::length(math::sub(ends[1], ends[0]))), "{ends:?}");
}

/// How long the mesh of a dense chunk takes, for `field::SHARE`.
#[test]
#[ignore = "only a measurement"]
fn time_of_a_dense_chunk() {
    let of = land::for_story(42);
    let lake = land::cove::find(&land::Lines::new(of), &Default::default()).map(|c| c.pos);
    let mut w = world::World::with_land(of.seed, of.land);
    w.settle(lake, Default::default(), Default::default());
    let [x, z] = w.lines.cove().unwrap().field();
    w.ensure_chunks_around(x, z, 2);
    let plants = sunflower::find(&w, x >> 4, z >> 4);
    for level in 0..3 {
        let began = std::time::Instant::now();
        let n: usize = (0..20).map(|_| sunflower::draw(&plants, sunflower::facing(50), level).len()).sum();
        println!("level {level}: {} plants, {} numbers, {:?}", plants.len(), n / 20, began.elapsed() / 20);
    }
}

/// The sun goes on while they turn, and the short way may change its side.
#[test]
fn heads_keep_their_side_at_dawn_and_dusk() {
    for (from, degrees) in [5.95f32, 17.55].into_iter().flat_map(|h| (0..360).map(move |d| (h, d))) {
        let (s, c) = math::sin_cos(degrees as f32 * 0.0174533);
        let lake = math::normalize([s, 0.22, c]);
        let (mut way, mut last) = (None, None::<V3>);
        for i in 0..1000 {
            let hour = from + i as f32 * 0.0005;
            let (sun, k) = (sunflower::facing(sunflower::step(hour)), night(hour));
            way = (k > 0.0 && k < 1.0).then(|| around(sun, lake, way));
            let look = between(sun, lake, way.unwrap_or_else(|| around(sun, lake, None)), k);
            let jump = last.map_or(0.0, |last| math::length(math::sub(look, last)));
            assert!(jump < 0.12, "lake at {degrees}, {hour}: {jump}");
            last = Some(look);
        }
    }
}

/// In the wind a head moves as one, however dark its middle is, and no part of
/// the middle floats above the petals.
#[test]
fn the_middle_stays_with_the_petals() {
    const F: usize = mesh::FLOATS_PER_VERTEX;
    let of = land::for_story(42);
    let lake = land::cove::find(&land::Lines::new(of), &Default::default()).map(|c| c.pos);
    let mut w = world::World::with_land(of.seed, of.land);
    w.settle(lake, Default::default(), Default::default());
    let [x, z] = w.lines.cove().unwrap().field();
    w.ensure_chunks_around(x, z, 1);
    let plants = sunflower::find(&w, x >> 4, z >> 4);
    let inside = |v: &[f32], tile: block::Id| {
        let (u0, v0, u1, v1) = textures::block_uv(tile);
        (u0..=u1).contains(&-v[3]) && (v0..=v1).contains(&v[4])
    };
    for level in 0..3 {
        let look = math::normalize([0.0, 0.22, 1.0]);
        let one: Vec<f32> = sunflower::draw(&plants[..1], look, level);
        let part = |tile| one.chunks_exact(F).filter(|v| inside(v, tile)).collect::<Vec<_>>();
        let (seeds, petals) = (part(textures::HAIR), part(textures::PETAL));
        assert!(!seeds.is_empty() && !petals.is_empty(), "{level}");
        assert!(seeds.iter().chain(&petals).all(|v| (v[F - 1] - 0.22).abs() < 0.001), "{level}");
        // The rim of the middle lies behind where the petals pass it.
        let back = seeds.iter().map(|v| v[2]).fold(f32::MAX, f32::min);
        let front = petals.iter().map(|v| v[2]).fold(f32::MIN, f32::max);
        assert!(back < front, "{level}: {back} {front}");
    }
}
