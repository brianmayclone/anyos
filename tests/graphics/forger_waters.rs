//! The level of the rivers, and snow on roofs that slides when it gets warm.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libforger/src/lib.rs"]
mod core_game;
pub use core_game::*;


use block::{AIR, DIRT, STONE, WATER, WOOD_PLANKS};
use weather::{Kind, Weather};
use world::cover::Cover;
use world::flood::{Sheet, REACH};
use world::{World, SEA_LEVEL};

/// A river along z, level banks on both sides.
fn river() -> World {
    let mut w = World::new(164);
    w.ensure_chunks_around(0, 0, 2);
    for (x, z) in (-24i32..=24).flat_map(|x| (-24..=24).map(move |z| (x, z))) {
        for y in SEA_LEVEL - 4..SEA_LEVEL + 40 {
            let id = if y > SEA_LEVEL { AIR } else if x.abs() <= 2 && y > SEA_LEVEL - 3 { WATER } else { DIRT };
            w.set_block(x, y, z, id);
        }
    }
    w
}

fn at(x: i32, up: f32) -> [f32; 3] {
    [x as f32 + 0.5, (SEA_LEVEL + 1) as f32 + up, 0.5]
}

#[test]
fn high_water_runs_over_the_bank_and_gets_flatter() {
    let mut w = river();
    assert!(w.is_under(at(0, -0.1)) && !w.is_under(at(0, 0.1)) && !w.is_under(at(4, 0.01)));
    w.rise = 0.9;
    assert!(w.is_under(at(0, 0.85)) && w.is_under(at(3, 0.6)));
    assert!(w.is_under(at(6, 0.2)) && !w.is_under(at(6, 0.7)), "flatter with the distance");
    assert!(!w.is_under(at(3 + REACH, 0.02)));
    // Nothing of it is a block.
    assert_eq!(w.get_block(4, SEA_LEVEL + 1, 0), AIR);
    w.rise = -0.35;
    assert!(!w.is_under(at(0, -0.2)) && w.is_under(at(0, -0.5)));
}

#[test]
fn a_dam_keeps_the_water_out() {
    let mut w = river();
    w.rise = 0.9;
    for z in -24..=24 {
        w.set_block(4, SEA_LEVEL + 1, z, STONE);
    }
    assert!(w.is_under(at(3, 0.5)) && !w.is_under(at(5, 0.05)) && !w.is_under(at(6, 0.05)));
    assert!(w.is_under(at(-5, 0.2)), "the other bank has none");
    // A hole in it lets the water through.
    w.set_block(4, SEA_LEVEL + 1, 0, AIR);
    assert!(w.is_under(at(5, 0.2)));
}

#[test]
fn the_surface_has_no_steps() {
    let w = river();
    let sheet = Sheet::new(&w, [-12, -12], [25, 25]);
    for x in -9..9 {
        let (Some(a), Some(b)) = (sheet.corners(x, 0), sheet.corners(x + 1, 0)) else { continue };
        assert_eq!((a[1], a[3]), (b[0], b[2]), "{x}");
    }
    assert_eq!(sheet.corners(0, 0), Some([0.0; 4]));
}

fn run(w: &mut Weather, kind: Kind, seconds: i32) {
    w.kind = kind;
    for _ in 0..seconds * 4 {
        w.step(0.25, true);
    }
}

#[test]
fn rain_and_melting_snow_raise_the_rivers() {
    let mut w = Weather::new(3);
    w.season = 0.5;
    run(&mut w, Kind::Storm, 240);
    assert!(w.stage > 0.9, "{}", w.stage);
    run(&mut w, Kind::Clear, 420);
    assert!(w.stage.abs() < 0.05, "{}", w.stage);
    let mut rain = Weather::new(3);
    rain.season = 0.5;
    run(&mut rain, Kind::Rain, 600);
    assert!((0.5..0.7).contains(&rain.stage), "{}", rain.stage);
    let mut thaw = Weather::new(3);
    (thaw.season, thaw.snow) = (0.3, 1.0);
    run(&mut thaw, Kind::Clear, 60);
    assert!(thaw.stage > 0.2 && thaw.snow < 1.0, "{} {}", thaw.stage, thaw.snow);
    let mut dry = Weather::new(3);
    dry.season = 1.1;
    run(&mut dry, Kind::Clear, 800);
    assert!(dry.stage < -0.6 && dry.rise() > -0.36);
}

/// A house with a roof like stairs, and a flat one beside it.
fn houses() -> World {
    let mut w = river();
    for z in -10..=10 {
        for i in 0..4 {
            for y in SEA_LEVEL + 1..=SEA_LEVEL + 4 + i {
                w.set_block(10 + i, y, z, WOOD_PLANKS);
                w.set_block(17 - i, y, z, WOOD_PLANKS);
            }
        }
        for x in -20..-12 {
            (SEA_LEVEL + 1..=SEA_LEVEL + 4).for_each(|y| w.set_block(x, y, z, STONE));
        }
    }
    w
}

#[test]
fn snow_grows_on_roofs_only() {
    let mut w = houses();
    w.snow_on(Cover::of(1.0, false), &[], 0);
    let y = SEA_LEVEL + 4;
    assert_eq!((w.roof(10, 0), w.roof(-15, 0), w.roof(6, 0), w.roof(0, 0)), (Some(y), Some(y), None, None));
    assert!(w.cap(10, y, 0) > 0.35 && w.cap(-15, y, 0) > 0.35);
    assert_eq!(Cover::of(0.05, false).level, 0);
}

#[test]
fn it_slides_off_slopes_once_and_melts_on_flat_roofs() {
    let mut w = houses();
    w.snow_on(Cover::of(1.0, false), &[[13, 0]], 36);
    let mut seen = std::collections::BTreeMap::new();
    let mut days = std::collections::BTreeSet::new();
    for i in (0..=100).rev() {
        for (at, side) in w.snow_on(Cover::of(i as f32 / 100.0, true), &[[13, 0], [14, 1]], 36) {
            assert!(at[0] >= 10, "the flat roof keeps it");
            assert!(w.roof(at[0] + side[0], at[2] + side[1]).is_none_or(|y| y < at[1]));
            assert_eq!(w.cap(at[0], at[1], at[2]), 0.0);
            *seen.entry(at).or_insert(0) += 1;
            days.insert(i);
        }
    }
    assert_eq!(seen.len(), 8 * 21);
    assert!(seen.values().all(|n| *n == 1), "each part slides once");
    assert!(days.len() >= 3, "not everything at once: {days:?}");
}

/// A storm is seen before it breaks: first at one horizon, then over the sun,
/// and it leaves on the other side.
#[test]
fn a_storm_front_comes_from_one_side_and_passes() {
    let mut w = Weather::new(3);
    w.brew(Kind::Storm, 1e9);
    let far = |w: &Weather, k: f32| w.hides([w.from[0] * k, 0.12, w.from[1] * k]);
    let step = |w: &mut Weather, seconds: f32| (0..(seconds * 20.0) as usize).for_each(|_| w.step(0.05, true));
    step(&mut w, 28.0);
    assert!(far(&w, 1.0) > 0.9 && far(&w, -1.0) == 0.0 && w.gloom() == 0.0);
    assert!(w.fall == 0.0 && !w.storms());
    step(&mut w, weather::APPROACH - 26.0);
    assert!(w.storms() && w.gloom() > 0.9 && w.hides([0.0, 0.8, 0.6]) > 0.9, "{}", w.gloom());
    step(&mut w, 45.0);
    assert!(w.fall > 0.95 && far(&w, -1.0) > 0.9);
    // The sky opens where it came from, and closes last where it goes.
    w.brew(Kind::Clear, 1e9);
    step(&mut w, 27.0);
    assert!(far(&w, 1.0) < 0.1 && far(&w, -1.0) > 0.9);
    step(&mut w, 40.0);
    assert!(w.front == 0.0 && w.gloom() == 0.0 && w.fall == 0.0);
}

#[test]
fn a_storm_raises_waves_that_fade_out_in_shallows() {
    let mut w = river();
    for (x, z) in (-24i32..=24).flat_map(|x| (-24..=24).map(move |z| (x, z))) {
        for y in SEA_LEVEL - 9..=SEA_LEVEL {
            // Deep in the west, a beach in the east.
            w.set_block(x, y, z, if y > SEA_LEVEL - 9.min(12 - x) && x < 12 { WATER } else { DIRT });
        }
    }
    let span = |w: &World, x: i32| {
        let tops = (0..400).map(|i| {
            let mut w2 = w.sea;
            w2.follow(1.0 + i as f32 * 0.0002, w.sea.force);
            w2.height(x as f32, 0.0)
        });
        tops.fold([f32::MAX, f32::MIN], |[a, b], v| [a.min(v), b.max(v)])
    };
    assert_eq!(w.swell(-10.0, 0.0), 0.0, "no wind, no waves");
    let mut weather = Weather::new(1);
    weather.set(1.2, Kind::Clear, 0.0, 0.0);
    weather.settle();
    w.sea.follow(weather.season, weather.waves);
    let calm = span(&w, -10);
    weather.set(1.2, Kind::Storm, 1.0, 0.0);
    weather.settle();
    w.sea.follow(weather.season, weather.waves);
    let wild = span(&w, -10);
    println!("calm {calm:?}, storm {wild:?}");
    assert!(calm[1] - calm[0] < 0.13 && wild[1] - wild[0] > 1.1 && wild[1] < 0.8);
    // The surface has no steps, and the beach is nearly level.
    let line: Vec<f32> = (0..340).map(|i| w.swell(-20.0 + i as f32 * 0.1, 3.3)).collect();
    assert!(line.windows(2).all(|p| (p[0] - p[1]).abs() < 0.09), "{line:?}");
    assert!(line[315].abs() < 0.2, "{}", line[315]);
    // Who swims is lifted: the level and what is below it follow the wave.
    let (x, z) = (0..24).map(|i| (i - 22, 0)).max_by(|a, b| w.swell(a.0 as f32 + 0.5, 0.5).total_cmp(&w.swell(b.0 as f32 + 0.5, 0.5))).unwrap();
    let lift = w.swell(x as f32 + 0.5, z as f32 + 0.5);
    if lift > 0.1 {
        assert!(w.is_under([x as f32 + 0.5, (SEA_LEVEL + 1) as f32 + lift - 0.05, 0.5]) && !w.is_under([x as f32 + 0.5, (SEA_LEVEL + 1) as f32 + lift + 0.05, 0.5]));
    }
}

fn pit(bed: block::Id, depth: i32) -> World {
    let mut w = World::new(0);
    w.chunks.insert((0, 0), world::Chunk::new());
    w.set_block(8, 79, 8, bed);
    for y in 80..80 + depth {
        for (x, z) in [(7, 8), (9, 8), (8, 7), (8, 9)] {
            w.set_block(x, y, z, STONE);
        }
        w.set_block(8, y, 8, AIR);
        w.catch_rain([8, y, 8], 0.0);
    }
    w
}

fn rain(w: &mut World, intensity: f32, seconds: usize) {
    for _ in 0..seconds * 60 {
        w.collect_rain(intensity, 1.0 / 60.0);
    }
}

#[test]
fn rain_reaches_only_fresh_excavations_open_to_the_sky() {
    let mut w = pit(STONE, 6);
    w.set_block(8, 90, 8, WOOD_PLANKS);
    rain(&mut w, 1.0, 30);
    assert_eq!(w.get_block(8, 80, 8), AIR);
    w.set_block(8, 90, 8, AIR);
    rain(&mut w, 1.0, 2);
    assert_eq!(w.get_block(8, 80, 8), AIR);
    rain(&mut w, 1.0, 80);
    assert_eq!(w.get_block(8, 83, 8), WATER);
    assert_eq!(w.get_block(8, 84, 8), AIR);
    assert!(w.is_under([8.5, 81.7, 8.5]));
    let mut old = pit(STONE, 2);
    old.rain = Default::default();
    rain(&mut old, 1.0, 80);
    assert_eq!(old.get_block(8, 80, 8), AIR);
}

#[test]
fn water_drains_through_sand_before_earth_and_clay() {
    for (bed, seconds) in [(block::SAND, 23), (DIRT, 45), (block::CLAY, 115), (STONE, 115)] {
        let mut w = pit(bed, 1);
        rain(&mut w, 1.0, 15);
        assert_eq!(w.get_block(8, 80, 8), WATER);
        rain(&mut w, 0.0, seconds - 10);
        assert_eq!(w.get_block(8, 80, 8), WATER);
        rain(&mut w, 0.0, 10);
        assert_eq!(w.get_block(8, 80, 8), AIR);
    }
}

#[test]
fn opening_the_rim_drains_the_trench_but_never_another_water_source() {
    let mut w = pit(STONE, 1);
    w.set_block(9, 80, 8, AIR);
    w.catch_rain([9, 80, 8], 0.0);
    w.set_block(9, 79, 8, STONE);
    for (x, z) in [(9, 7), (9, 9), (10, 8)] {
        w.set_block(x, 80, z, STONE);
    }
    rain(&mut w, 1.0, 15);
    assert_eq!(w.get_block(8, 80, 8), WATER);
    assert_eq!(w.get_block(9, 80, 8), WATER);
    w.set_block(10, 80, 8, AIR);
    rain(&mut w, 1.0, 4);
    assert_eq!(w.get_block(8, 80, 8), AIR);
    assert_eq!(w.get_block(9, 80, 8), AIR);
    w.set_block(9, 80, 8, WATER);
    rain(&mut w, 0.0, 150);
    assert_eq!(w.get_block(9, 80, 8), WATER);
}

#[test]
fn distant_excavations_do_not_change_rain_or_drying_time() {
    let mut alone = pit(STONE, 1);
    let mut far = pit(STONE, 1);
    for x in 100..1299 {
        far.catch_rain([x, 80, 8], 0.0);
    }
    for (fall, seconds) in [(0.8, 4), (0.0, 3), (0.8, 8), (0.0, 120)] {
        for _ in 0..seconds * 60 {
            alone.collect_rain(fall, 1.0 / 60.0);
            far.collect_rain(fall, 1.0 / 60.0);
            let at = [8, 80, 8];
            assert_eq!(alone.rain.stored[&at], far.rain.stored[&at]);
            assert_eq!(alone.get_block(8, 80, 8), far.get_block(8, 80, 8));
        }
    }
    assert_eq!(far.get_block(8, 80, 8), AIR);
    assert_eq!(far.rain.stored[&[100, 80, 8]], 0.0);
}

#[test]
fn an_unloaded_bank_is_not_a_drain() {
    let mut w = World::new(0);
    w.generate_chunk(0, 0);
    w.generate_chunk(1, 0);
    for (x, z) in [(14, 8), (16, 8), (15, 7), (15, 9)] {
        w.set_block(x, 150, z, STONE);
    }
    w.set_block(15, 149, 8, STONE);
    w.set_block(15, 150, 8, WATER);
    let at = [15, 150, 8];
    w.catch_rain(at, 1.0);
    w.stream_around(&[(-16, 8, 0)], 1, |_, _| {});
    assert!(w.known(15, 8) && !w.known(16, 8));
    rain(&mut w, 0.0, 10);
    assert_eq!(w.rain.stored[&at], 1.0);
    w.generate_chunk(1, 0);
    assert_eq!(w.get_block(16, 150, 8), STONE);
    rain(&mut w, 0.0, 5);
    assert_eq!(w.get_block(15, 150, 8), WATER);
    assert!(w.rain.stored[&at] < 1.0);
    w.stream_around(&[(160, 8, 0)], 1, |_, _| {});
    let before = w.rain.stored[&at];
    rain(&mut w, 0.0, 180);
    w.generate_chunk(0, 0);
    w.generate_chunk(1, 0);
    assert_eq!(w.rain.stored[&at], before);
    rain(&mut w, 0.0, 1);
    assert_eq!(w.get_block(15, 150, 8), WATER);
    assert!(w.rain.stored[&at] < before);
}

#[test]
fn loaded_pits_share_a_bounded_round_across_a_weather_change() {
    let mut w = World::new(0);
    // 25 chunks, each with 48 separate pits. At four visits per tick the
    // last four pits first see the weather after five simulated seconds.
    for chunk in 0..25 {
        w.chunks.insert((chunk, 1), world::Chunk::new());
        w.chunks.insert((chunk, 0), world::Chunk::new());
        for x in (1..=11).step_by(2).map(|local| chunk * 16 + local) {
            for z in (1..=15).step_by(2) {
                w.set_block(x, 79, z, STONE);
                for (a, b) in [(x - 1, z), (x + 1, z), (x, z - 1), (x, z + 1)] {
                    w.set_block(a, 80, b, STONE);
                }
                w.catch_rain([x, 80, z], 0.0);
            }
        }
    }
    for tick in 1..=300 {
        w.collect_rain(if tick <= 150 { 1.0 } else { 0.0 }, 1.0 / 60.0);
        assert_eq!(w.rain.stored.values().filter(|&&v| v > 0.0).count(), tick * 4);
    }
    // Four low banks, 2.5 seconds of rain, five seconds of loss on stone.
    let last = w.rain.stored[&[24 * 16 + 11, 80, 15]];
    assert!((last - (0.165 * 2.5 - 0.009 * 5.0)).abs() < 0.0001);
}

fn full_stone_basin() -> World {
    let mut w = World::new(0);
    w.chunks.insert((0, 0), world::Chunk::new());
    for x in 0..=14 {
        for z in 0..=9 {
            w.set_block(x, 79, z, STONE);
            if (1..=12).contains(&x) && (1..=8).contains(&z) {
                w.catch_rain([x, 80, z], 0.0);
            } else {
                w.set_block(x, 80, z, STONE);
            }
        }
    }
    rain(&mut w, 1.0, 12);
    assert_eq!(w.rain.stored.len(), 96);
    assert!(w.rain.stored.values().all(|&v| v == 1.0));
    assert!(w.rain.stored.keys().all(|&[x, y, z]| w.get_block(x, y, z) == WATER));
    w
}

#[test]
fn a_closed_layer_holds_96_cells_and_drains_at_97() {
    let mut w = full_stone_basin();
    // The extra cell has a floor and three solid sides. The rim stays closed.
    w.set_block(13, 80, 4, AIR);
    w.catch_rain([13, 80, 4], 0.0);
    rain(&mut w, 1.0, 4);
    assert_eq!(w.rain.stored.len(), 97);
    assert!(w.rain.stored.keys().all(|&[x, y, z]| w.get_block(x, y, z) == AIR));
}

#[test]
fn falling_water_changes_the_surface_before_a_layer_fills() {
    let mut w = pit(STONE, 2);
    w.catch_rain([8, 80, 8], 0.5);
    w.set_block(8, 81, 8, WATER);
    w.catch_rain([8, 81, 8], 0.75);
    w.flow_rain(1.0 / 32.0);
    assert_eq!(w.water_top(8, 80, 8), Some(80.75));
    assert_eq!(w.get_block(8, 80, 8), AIR);
    assert_eq!(w.water_top(8, 81, 8), Some(81.5));
    assert!(w.is_under([8.5, 81.49, 8.5]));
    assert!(!w.is_under([8.5, 81.5, 8.5]));
    w.flow_rain(1.0 / 32.0);
    assert_eq!(w.get_block(8, 80, 8), WATER);
    assert_eq!(w.water_top(8, 80, 8), Some(81.0));
    assert_eq!(w.water_top(8, 81, 8), Some(81.25));
}

#[test]
fn water_crosses_a_dry_channel_one_cell_at_a_time_in_either_direction() {
    for step in [-1, 1] {
        let mut w = pit(STONE, 1);
        w.catch_rain([8, 80, 8], 0.8);
        for i in 1..=3 {
            let x = 8 + step * i;
            w.set_block(x, 79, 8, STONE);
            w.set_block(x, 80, 8, AIR);
            w.catch_rain([x, 80, 8], 0.0);
        }
        for tick in 1..=180 {
            w.flow_rain(1.0 / 60.0);
            let total = w.rain.stored.values().sum::<f32>();
            assert!((total - 0.8).abs() < 0.00001);
            for i in 0..=3 {
                let amount = w.rain.stored[&[8 + step * i, 80, 8]];
                assert_eq!(amount > 0.0, i <= tick);
                if tick == 180 {
                    assert!((amount - 0.2).abs() < 0.0001);
                }
            }
        }
    }
}

/// Two adjacent shafts with stone walls. The right one is one block deeper.
fn stepped_pit() -> World {
    let mut w = pit(STONE, 1);
    w.set_block(9, 78, 8, STONE);
    for y in 79..=80 {
        for (x, z) in [(9, 7), (9, 9), (10, 8)] {
            w.set_block(x, y, z, STONE);
        }
        w.set_block(9, y, 8, AIR);
        w.catch_rain([9, y, 8], 0.0);
    }
    w
}

#[test]
fn overflow_fills_the_deeper_side_before_settling_at_a_common_height() {
    let mut w = stepped_pit();
    w.set_block(8, 80, 8, WATER);
    w.catch_rain([8, 80, 8], 1.0);
    w.catch_rain([9, 80, 8], 0.5);
    for _ in 0..180 {
        w.flow_rain(1.0 / 60.0);
    }
    assert_eq!(w.get_block(9, 79, 8), WATER);
    assert_eq!(w.rain.stored[&[9, 79, 8]], 1.0);
    for x in [8, 9] {
        assert!((w.water_top(x, 80, 8).unwrap() - 80.25).abs() < 0.0001);
    }
}

#[test]
fn a_closed_step_is_not_a_drain_while_water_is_falling() {
    let mut w = stepped_pit();
    w.catch_rain([8, 80, 8], 0.8);
    rain(&mut w, 0.0, 1);
    let total = w.rain.stored.values().sum::<f32>();
    // At most three exposed cells losing 0.009 each on stone.
    assert!((0.772..=0.80001).contains(&total), "retained {total}");
    assert!(w.rain.stored[&[9, 79, 8]] > 0.7);
}

#[test]
fn the_first_drop_rises_gradually_and_a_new_neighbour_takes_its_share() {
    let mut w = pit(STONE, 1);
    let at = [8, 80, 8];
    let mut last = 0.0;
    for _ in 0..100 {
        w.collect_rain(1.0, 0.05);
        let v = w.rain.stored[&at];
        assert!(v > last && v - last < 0.01);
        last = v;
    }
    w.flow_rain(0.1);
    w.set_block(9, 80, 8, AIR);
    w.catch_rain([9, 80, 8], 0.0);
    for tick in 0..100 {
        w.flow_rain(1.0 / 60.0);
        let a = w.rain.stored[&at];
        let b = w.rain.stored[&[9, 80, 8]];
        assert!((a + b - last).abs() < 0.000001 && b > 0.0);
        if tick == 0 { assert!(a > b); }
    }
    assert!((w.rain.stored[&at] - last * 0.5).abs() < 0.00001);
}

#[test]
fn a_late_level_replaces_the_static_surface_only_once() {
    let mut w = pit(STONE, 1);
    let at = [8, 80, 8];
    w.set_block(8, 80, 8, WATER);
    for (v, dirty) in [(Some(1.0), true), (Some(0.5), false), (None, true)] {
        w.chunks.get_mut(&(0,0)).unwrap().dirty = false;
        w.receive_rain(at, v);
        assert_eq!(w.chunks.get(&(0, 0)).unwrap().dirty, dirty);
    }
}

#[test]
fn a_saturated_basin_stays_still_in_rain_then_dries_as_one_surface() {
    let mut w = full_stone_basin();
    let full = w.rain.revision();
    for fall in [1.0, 0.5] {
        rain(&mut w, fall, 1);
        assert_eq!(w.rain.revision(), full);
        assert_eq!(w.rain.visible().count(), 96);
        assert!(w.rain.stored.values().all(|&v| v == 1.0));
    }

    let mut previous = 1.0;
    for tick in 1..=120 {
        let revision = w.rain.revision();
        w.collect_rain(0.0, 1.0 / 60.0);
        let level = w.rain.stored[&[1, 80, 1]];
        assert!(level <= previous);
        assert_eq!(w.rain.revision() != revision, level != previous);
        assert!(w.rain.stored.values().all(|&v| (v - level).abs() < 0.000001),
            "uneven surface at tick {tick}");
        previous = level;
    }
    // At most one outstanding round of 96 cells at four visits per tick.
    assert!((previous - (1.0 - 2.0 * 0.009)).abs() < 0.004);
}

#[test]
fn opening_a_wall_wakes_a_full_basin_even_if_the_rain_continues() {
    let mut w = full_stone_basin();
    let full = w.rain.revision();
    for x in [14, 13] {
        w.set_block(x, 80, 4, AIR);
    }
    rain(&mut w, 1.0, 4);
    assert_ne!(w.rain.revision(), full);
    assert_eq!(w.rain.stored.len(), 96);
    assert!(w.rain.stored.values().all(|&v| v == 0.0));
    assert_eq!(w.rain.visible().count(), 0);
    assert_eq!(w.get_block(1, 80, 1), AIR);
}

#[test]
fn dry_holes_wake_again_and_follow_changes_in_rain_intensity() {
    let mut w = pit(STONE, 1);
    let at = [8, 80, 8];
    let dry = w.rain.revision();
    rain(&mut w, 0.0, 3);
    assert_eq!(w.rain.revision(), dry);
    // A sheltered stone pit gains 0.165 per second in full rain and loses 0.009.
    let mut expected = 0.0;
    for fall in [0.5, 1.0, 0.25] {
        let revision = w.rain.revision();
        rain(&mut w, fall, 1);
        expected += fall * 0.165 - 0.009;
        assert!((w.rain.stored[&at] - expected).abs() < 0.00001);
        assert_ne!(w.rain.revision(), revision);
    }
    rain(&mut w, 0.0, 30);
    assert_eq!(w.rain.stored[&at], 0.0);
    let dry = w.rain.revision();
    rain(&mut w, 0.0, 3);
    assert_eq!(w.rain.revision(), dry);
    rain(&mut w, 1.0, 1);
    assert!((w.rain.stored[&at] - 0.156).abs() < 0.00001);
    assert_ne!(w.rain.revision(), dry);
}

#[test]
fn raising_a_bank_above_the_runoff_limit_wakes_its_neighbour() {
    let mut w = pit(STONE, 1);
    let at = [8, 80, 8];
    w.set_block(8, 80, 8, WATER);
    w.catch_rain(at, 1.0);
    rain(&mut w, 0.057, 10);
    assert_eq!(w.rain.stored[&at], 1.0);
    w.set_block(9, 85, 8, STONE);
    rain(&mut w, 0.057, 2);
    assert!(w.rain.stored[&at] < 0.9995);
}
