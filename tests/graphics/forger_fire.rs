//! Fire: fuel and air, wind, rain, water and closed rooms.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libforger/src/block.rs"]
mod block;
#[path = "../../libs/libforger/src/fire.rs"]
mod fire;
#[path = "../../libs/libforger/src/hearth.rs"]
mod hearth;
#[path = "../../libs/libforger/src/life.rs"]
mod life;
#[path = "../../libs/libforger/src/math.rs"]
mod math;
#[path = "../../libs/libforger/src/noise.rs"]
mod noise;
#[path = "../../libs/libforger/src/plants.rs"]
mod plants;
#[path = "../../libs/libforger/src/physics.rs"]
mod physics;
#[path = "../../libs/libforger/src/land.rs"]
mod land;
#[path = "../../libs/libforger/src/relief.rs"]
mod relief;
#[path = "../../libs/libforger/src/world.rs"]
mod world;

use block::*;
use fire::{Air, Fire, Sign, MOST};
use physics::Cell;
use world::World;

const DT: f32 = 1.0 / 60.0;
const CALM: Air = Air { wind: [0.0, 0.0], wet: 0.0, fall: 0.0 };

fn field(ground: block::Id) -> World {
    let mut w = World::new(164);
    w.ensure_chunks_around(0, 0, 3);
    for (x, z) in (-40..=40).flat_map(|x| (-40..=40).map(move |z| (x, z))) {
        for y in 151..=175 {
            if w.get_block(x, y, z) != AIR {
                w.set_block(x, y, z, AIR);
            }
        }
        w.set_block(x, 150, z, ground);
    }
    w
}

fn fill(w: &mut World, from: Cell, to: Cell, id: block::Id) {
    for x in from[0]..=to[0] {
        for y in from[1]..=to[1] {
            for z in from[2]..=to[2] {
                w.set_block(x, y, z, id);
            }
        }
    }
}

/// Burn for some seconds and change the world as the game does.
fn burn(w: &mut World, f: &mut Fire, air: Air, seconds: f32) -> Vec<Sign> {
    let mut all = Vec::new();
    for _ in 0..(seconds / DT) as usize {
        for sign in f.step(w, air, DT) {
            if let Sign::Burnt([x, y, z], id) = sign {
                w.set_block(x, y, z, id);
            }
            all.push(sign);
        }
    }
    all
}

fn burnt(all: &[Sign]) -> usize {
    all.iter().filter(|s| matches!(s, Sign::Burnt(..))).count()
}

#[test]
fn stone_does_not_burn_and_wood_does() {
    let mut w = field(STONE);
    let mut f = Fire::new(1);
    assert!(!f.light(&w, [0, 150, 0]) && !f.light(&w, [0, 151, 0]));
    fill(&mut w, [0, 151, 0], [0, 154, 0], WOOD_LOG);
    assert!(f.light(&w, [0, 151, 0]) && !f.light(&w, [0, 151, 0]));
    let all = burn(&mut w, &mut f, CALM, 240.0);
    assert_eq!((burnt(&all), f.flames.len()), (4, 0));
    assert_eq!(w.get_block(0, 154, 0), AIR);
}

#[test]
fn a_hut_burns_down_and_its_stones_stay() {
    let mut w = field(STONE);
    fill(&mut w, [-3, 151, -3], [3, 154, 3], WOOD_PLANKS);
    fill(&mut w, [-2, 151, -2], [2, 153, 2], AIR);
    fill(&mut w, [3, 151, 3], [3, 154, 3], BRICK);
    let mut f = Fire::new(5);
    assert!(f.light(&w, [-3, 151, 0]));
    let all = burn(&mut w, &mut f, CALM, 300.0);
    assert!(burnt(&all) > 80, "only {} burnt", burnt(&all));
    assert_eq!(w.get_block(3, 152, 3), BRICK);
}

#[test]
fn it_runs_with_the_wind() {
    let (mut with, mut against) = (0, 0);
    for seed in 1..=6 {
        let mut w = field(GRASS);
        let mut f = Fire::new(seed * 77);
        assert!(f.light(&w, [0, 150, 0]));
        let all = burn(&mut w, &mut f, Air { wind: [1.0, 0.0], ..CALM }, 45.0);
        for s in all {
            if let Sign::Burnt([x, ..], id) = s {
                assert_eq!(id, DIRT);
                with += (x > 2) as i32;
                against += (x < -2) as i32;
            }
        }
    }
    println!("{} cells with the wind, {} against it", with, against);
    // Without wind a meadow does not burn down from one spark.
    let mut calm = 0;
    for seed in 1..=6 {
        let mut w = field(GRASS);
        let mut f = Fire::new(seed * 77);
        f.light(&w, [0, 150, 0]);
        calm += burnt(&burn(&mut w, &mut f, CALM, 45.0));
    }
    println!("{} cells in calm air", calm);
    assert!(calm < with as usize);
    assert!(with > 60 && with > against * 4);
}

#[test]
fn water_rain_and_closed_rooms_end_it() {
    // Beside water nothing catches fire.
    let mut w = field(STONE);
    w.set_block(0, 151, 0, HAY);
    w.set_block(1, 151, 0, WATER);
    let mut f = Fire::new(2);
    assert!(!f.light(&w, [0, 151, 0]));
    // Rain puts out what is under the sky, not what is under a roof.
    let rain = Air { wet: 1.0, fall: 1.0, ..CALM };
    let (mut outside, mut inside) = (0, 0);
    for seed in 1..=20 {
        let mut w = field(STONE);
        w.set_block(0, 151, 0, WOOD_LOG);
        w.set_block(20, 151, 0, WOOD_LOG);
        w.set_block(20, 154, 0, STONE);
        let mut f = Fire::new(seed * 13);
        assert!(f.light(&w, [0, 151, 0]) && f.light(&w, [20, 151, 0]));
        burn(&mut w, &mut f, rain, 15.0);
        outside += f.flames.contains_key(&[0, 151, 0]) as i32;
        inside += f.flames.contains_key(&[20, 151, 0]) as i32;
    }
    assert!(outside <= 3 && inside == 20, "{} outside, {} inside", outside, inside);
    // Walled in, it has no air.
    let mut w = field(STONE);
    fill(&mut w, [-1, 151, -1], [1, 153, 1], STONE);
    w.set_block(0, 152, 0, HAY);
    let mut f = Fire::new(3);
    assert!(!f.light(&w, [0, 152, 0]));
    w.set_block(0, 153, 0, AIR);
    assert!(f.light(&w, [0, 152, 0]));
    w.set_block(0, 153, 0, STONE);
    burn(&mut w, &mut f, CALM, 0.1);
    assert!(f.flames.is_empty());
}

#[test]
fn a_forest_fire_stays_within_bounds_and_hurts() {
    let mut w = field(GRASS);
    fill(&mut w, [-14, 154, -14], [14, 157, 14], NEEDLES);
    let mut f = Fire::new(8);
    assert!(f.light(&w, [0, 154, 0]));
    let mut most = 0;
    for _ in 0..60 {
        burn(&mut w, &mut f, CALM, 1.0);
        most = most.max(f.flames.len());
    }
    assert!((60..=MOST).contains(&most), "{}", most);
    let mut w = field(STONE);
    w.set_block(0, 151, 0, WOOD_LOG);
    let mut f = Fire::new(8);
    f.light(&w, [0, 151, 0]);
    burn(&mut w, &mut f, CALM, 4.0);
    assert!(f.heat([0.5, 151.0, 1.4]) > 0.5 && f.heat([0.5, 151.0, 4.5]) == 0.0);
    assert_eq!(f.douse([0.5, 151.5, 0.5], 1.5), 1);
    // A charge beside it goes off.
    w.set_block(1, 151, 0, CHARGE);
    f.light(&w, [0, 151, 0]);
    assert!(burn(&mut w, &mut f, CALM, 30.0).contains(&Sign::Charge([1, 151, 0])));
}

#[test]
fn a_campfire_eats_wood_and_grills() {
    use hearth::{Hearths, Sign, LOG};
    let mut w = field(STONE);
    let mut h = Hearths::new(4);
    let c = [0, 151, 0];
    w.set_block(0, 151, 0, CAMPFIRE);
    assert_eq!(h.tend(&mut w, c, FISH), None, "cold");
    assert_eq!(h.tend(&mut w, c, LIGHTER), Some(false));
    assert_eq!(h.tend(&mut w, c, WOOD_LOG), None, "full");
    assert_eq!((h.tend(&mut w, c, FISH), h.tend(&mut w, c, FISH)), (Some(true), None));
    let mut signs = Vec::new();
    let mut run = |w: &mut World, h: &mut Hearths, air, seconds: f32| {
        for _ in 0..(seconds / DT) as usize {
            signs.extend(h.step(w, air, DT));
        }
        std::mem::take(&mut signs)
    };
    assert_eq!(run(&mut w, &mut h, CALM, 16.0), [Sign::Done(c, GRILLED)]);
    run(&mut w, &mut h, CALM, LOG);
    assert_eq!(logs(w.get_block(0, 151, 0)), Some(Logs::Burning(3)));
    assert_eq!(h.tend(&mut w, c, WOOD_LOG), Some(true));
    assert_eq!(run(&mut w, &mut h, CALM, LOG * 4.0 + 2.0), [Sign::Out(c)]);
    assert_eq!(w.get_block(0, 151, 0), ASHES);
    assert!(!yields(ASHES) && yields(CAMPFIRE) && w.hearths.is_empty());
    // New wood, and then a wall of water.
    assert_eq!((h.tend(&mut w, c, LIGHTER), h.tend(&mut w, c, WOOD_LOG), h.tend(&mut w, c, LIGHTER)), (None, Some(true), Some(false)));
    h.tend(&mut w, c, FISH);
    w.set_block(1, 151, 0, WATER);
    run(&mut w, &mut h, CALM, 0.1);
    assert_eq!(w.get_block(0, 151, 0), ASHES);
    // Hay does not belong beside it.
    w.set_block(1, 151, 0, HAY);
    h.tend(&mut w, c, WOOD_LOG);
    h.tend(&mut w, c, LIGHTER);
    assert!(run(&mut w, &mut h, CALM, 120.0).contains(&Sign::Catches([1, 151, 0])));
}

#[test]
fn numbers_of_new_things_are_apart() {
    for id in 0..=u16::MAX {
        assert!(!known(id) || !is_carried(id), "{}", id);
        if is_collectible(id) {
            assert!(!name(id).is_empty() && (id as usize) < KINDS, "{}", id);
        }
    }
    assert!((1..=LOGS).all(|n| known(burning(n)) && item(burning(n)) == CAMPFIRE && is_light_source(burning(n))));
    assert!(is_collectible(LIGHTER) && !known(LIGHTER) && !is_light_source(ASHES));
}

#[test]
fn a_bucket_takes_water_and_puts_flames_out() {
    use fire::bucket::*;
    let mut w = field(STONE);
    fill(&mut w, [0, 149, 0], [3, 150, 3], WATER);
    let eye = [1.5, 152.6, 1.5];
    let down = [0.0, -1.0, 0.0];
    assert_eq!(scoops(&w, eye, down), Some([1, 150, 1]));
    assert_eq!(scoops(&w, [9.5, 152.6, 9.5], down), None, "stone is no water");
    assert_eq!((left(BUCKET), left(BUCKET_FULL), left(STONE)), (Some(BUCKET_FULL), Some(BUCKET), None));
    // A wall in flames in front of somebody.
    fill(&mut w, [10, 151, 10], [14, 153, 10], WOOD_PLANKS);
    let mut f = Fire::new(5);
    for x in 10..=14 {
        (151..=153).for_each(|y| assert!(f.light(&w, [x, y, 10])));
    }
    let to = lands(&w, [12.5, 152.6, 15.5], [0.0, 0.0, -1.0]);
    assert_eq!((to[0], to[2]), (12, 10), "{to:?}");
    let out = f.douse(to.map(|v| v as f32 + 0.5), SPLASH);
    assert!((6..=14).contains(&out), "{out} of fifteen");
    // Thrown to the sky it comes down again, and not far away.
    let up = lands(&w, [30.5, 152.6, 30.5], [0.0, 0.6, -0.8]);
    assert!((3..=10).contains(&(30 - up[2])), "{up:?}");
}

#[test]
fn rainwater_reaching_a_burning_wall_puts_it_out_even_after_rain() {
    let mut w = field(STONE);
    for (x, z) in [(0, 1), (0, -1), (-1, 0), (1, 0)] {
        w.set_block(x, 151, z, WOOD_PLANKS);
    }
    let mut fire = Fire::new(17);
    assert!(fire.light(&w, [1, 151, 0]));
    w.catch_rain([0, 151, 0], 0.0);
    for _ in 0..20 {
        w.collect_rain(1.0, 0.5);
    }
    assert_eq!(w.get_block(0, 151, 0), WATER);
    fire.step(&w, CALM, 0.5);
    assert!(fire.flames.is_empty());
}
