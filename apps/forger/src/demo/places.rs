//! Places where light shows what it can: --glade in a wood against the sun,
//! --dunes in a desert, --open-land over open land. --one-oak=8 and
//! --one-spruce=8 show a single tree from that far away.

use super::{camera, Demo, Scene};
use crate::land::{self, Region};
use crate::math::*;
use crate::state::GameState;

#[derive(Clone, Copy, PartialEq)]
pub enum Place {
    Glade,
    Dunes,
    Wide,
}

pub fn place(s: &mut GameState, kind: Place) -> Demo {
    let seed = s.sim.world.seed;
    let (x0, z0) = s.sim.world.start;
    let region = [Region::Forest, Region::Desert, Region::Meadow][kind as usize];
    // At noon a cloud stands right above its shadow: one in front, none here.
    let clouds = crate::textures::cloud_density();
    let size = crate::textures::CLOUD_SIZE;
    let dense = |x: i32, z: i32| {
        let at = |v: f32| ((v - floor(v) as f32) * size as f32) as usize % size;
        clouds[(at(z as f32 * 0.0032) * size + at(x as f32 * 0.0024 + 0.25)) * 4]
    };
    let edge = |x: i32, z: i32| dense(x, z - 45) > 165 && dense(x, z - 5) < 105;
    let spot = (0..40_000i32).find_map(|i| {
        let (sin, cos) = sin_cos(i as f32 * 0.37 % 6.283);
        let (x, z) = (x0 + (sin * i as f32 * 0.25) as i32, z0 + (cos * i as f32 * 0.25) as i32);
        let all = [(0, 0), (24, 0), (-24, 0), (0, -24), (0, -48)];
        let same = all.iter().all(|&(dx, dz)| {
            land::column(seed, x + dx, z + dz, None, None).region == region
        });
        (same && s.sim.world.height(x, z) > 67 && (kind != Place::Wide || edge(x, z))).then_some((x, z))
    });
    if spot.is_none() {
        anyos_std::println!("forger: no such place near the start");
    }
    let (x, z) = spot.unwrap_or((x0, z0));
    s.sim.weather.set(1.0, crate::weather::Kind::Clear, 0.0, 0.0);
    s.sim.weather.settle();
    s.sim.weather.cloud = if kind == Place::Wide { 0.42 } else { 0.1 };
    s.sim.world.ensure_chunks_around(x, z, 5);
    let ground = s.sim.world.height(x, z) as f32 + 1.0;
    // The sun rises in the direction of the negative Z.
    let (high, down) = match kind {
        Place::Glade => (1.7, -1.5),
        Place::Dunes => (2.2, 1.8),
        Place::Wide => (42.0, 16.0),
    };
    Demo::of(Scene::always(move |_, s, beat| {
        let t = (beat.ms % 20_000) as f32 * 0.00005;
        let eye = [x as f32 + 0.5 + 2.5 * t, ground + high, z as f32 + 0.5];
        camera::look(s, sub(eye, [0.0, 1.6, 0.0]), add(eye, [5.0 - 3.0 * t, -down, -26.0]));
    }))
}

/// A tree of one kind near the start that stands free towards the eye.
pub fn tree(s: &mut GameState, needles: bool, away: i32) -> Demo {
    use crate::block;
    let (x0, z0) = s.sim.world.start;
    s.sim.weather.set(1.0, crate::weather::Kind::Clear, 0.0, 0.0);
    s.sim.weather.settle();
    s.sim.weather.cloud = 0.1;
    let leaves = if needles { block::NEEDLES } else { block::LEAVES };
    let mut found = None;
    for ring in 0..24 {
        let (x, z) = (x0 + [0, 60, -60, 0, 0, 90, -90, 90][ring % 8] * (1 + ring as i32 / 8), z0 + [0, 0, 0, 60, -60, 90, 90, -90][ring % 8] * (1 + ring as i32 / 8));
        s.sim.world.ensure_chunks_around(x, z, 4);
        let world = &s.sim.world;
        found = (0..48 * 48).map(|i| (x + i % 48 - 24, z + i / 48 - 24)).find_map(|(x, z)| {
            let mut foot = world.height(x, z) + 1;
            while world.get_block(x, foot, z) == block::WOOD_LOG && world.get_block(x, foot - 1, z) == block::WOOD_LOG {
                foot -= 1;
            }
            let tall = (0..12).take_while(|i| world.get_block(x, foot + i, z) == block::WOOD_LOG).count() as i32;
            let free = (if needles { 5..10 } else { 3..14 }).all(|d| (1..6).all(|up| (-1..=1).all(|k| world.get_block(x + k, foot + up, z + d) == block::AIR)));
            let level = (world.height(x, z + 8) - foot).abs() < 3 && world.height(x, z + 8) > 65;
            (tall >= 5 && world.get_block(x, foot + tall, z) == leaves && free && level).then_some((x, foot, z, tall))
        });
        if found.is_some() {
            break;
        }
    }
    let Some((x, foot, z, tall)) = found else {
        anyos_std::println!("forger: no such tree near the start");
        return place(s, Place::Glade);
    };
    anyos_std::println!("forger: a tree at {} {} {}, {} high", x, foot, z, tall);
    let eye = [x as f32 + 0.5 + away as f32 * 0.25, (foot as f32 + 1.7).max(s.sim.world.height(x, z + away) as f32 + 2.6), z as f32 + 0.5 + away as f32];
    let to = [x as f32 + 0.5, foot as f32 + if away < 5 { 1.3 } else { tall as f32 * 0.62 }, z as f32 + 0.5];
    Demo::of(Scene::always(move |_, s, _| camera::look(s, sub(eye, [0.0, 1.6, 0.0]), to)))
}
