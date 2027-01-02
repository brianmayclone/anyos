//! Animals, night walkers and helpers, without a window.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libforger/src/block.rs"]
mod block;
#[path = "../../libs/libforger/src/life.rs"]
mod life;
#[path = "../../libs/libforger/src/math.rs"]
mod math;
#[path = "../../libs/libforger/src/noise.rs"]
mod noise;
#[path = "../../libs/libforger/src/physics.rs"]
mod physics;
#[path = "../../libs/libforger/src/land.rs"]
mod land;
#[path = "../../libs/libforger/src/prints.rs"]
mod prints;
#[path = "../../libs/libforger/src/relief.rs"]
mod relief;
#[path = "../../libs/libforger/src/world.rs"]
mod world;

use life::{errand::Errand, mind, path, Deed, Life, Order, Person, Species};
use physics::bodies::Bodies;
use physics::flow::Flow;
use world::World;

const DT: f32 = 1.0 / 60.0;

/// A level field high above the land.
fn field() -> World {
    let mut w = World::new(164);
    w.ensure_chunks_around(0, 0, 3);
    for x in -40..=40 {
        for z in -40..=40 {
            w.set_block(x, 150, z, block::BEDROCK);
        }
    }
    w
}

fn person(x: f32, z: f32) -> Person {
    Person { id: 1, pos: [x, 151.0, z], ahead: [0.0, 0.0, -1.0], hand: 0, mortal: true }
}

/// Run for some seconds, carry out what creatures ask for.
fn run(w: &mut World, life: &mut Life, who: Person, dark: bool, seconds: f32) -> Vec<Deed> {
    let mut all = Vec::new();
    let mut bodies = Bodies::new(1);
    let mut flow = Flow::default();
    for _ in 0..(seconds / DT) as usize {
        for deed in life.step(w, &[who], dark, DT) {
            match deed {
                Deed::Break([x, y, z]) => {
                    w.set_block(x, y, z, block::AIR);
                    bodies.collapse(w, &mut flow, &[[x, y, z]], [1.0, 0.0, 0.0]);
                }
                Deed::Place([x, y, z], id) => {
                    assert!(w.can_place(x, y, z));
                    w.set_block(x, y, z, id);
                }
                _ => {}
            }
            all.push(deed);
        }
        bodies.step(w, &mut flow, DT);
    }
    all
}

#[test]
fn ways_lead_around_walls_and_up_steps() {
    let mut w = field();
    for z in -6..=6 {
        for y in 151..=153 {
            w.set_block(3, y, z, block::STONE);
        }
    }
    let way = path::find(&w, [0, 151, 0], [6, 151, 0], 0, 2);
    assert_eq!(way.last(), Some(&[6, 151, 0]));
    assert!(way.iter().all(|&c| path::stands(&w, c, 2)));
    assert!(way.iter().any(|c| c[2].abs() == 7));
    w.set_block(10, 151, 10, block::STONE);
    w.set_block(11, 152, 10, block::STONE);
    let up = path::find(&w, [9, 151, 10], [11, 153, 10], 0, 2);
    assert_eq!(up, [[10, 152, 10], [11, 153, 10]]);
    // Without a way it still ends, at the place next to the goal.
    for (x, z) in [(20, 21), (22, 21), (21, 20), (21, 22), (20, 20), (22, 22), (20, 22), (22, 20)] {
        for y in 151..=154 {
            w.set_block(x, y, z, block::STONE);
        }
    }
    let shut = path::find(&w, [15, 151, 21], [21, 151, 21], 0, 2);
    assert!(shut.last() != Some(&[21, 151, 21]));
}

#[test]
fn a_night_walker_finds_and_strikes_and_dies_by_day() {
    let mut w = field();
    let mut life = Life::new(3);
    life.add(Species::Husk, [12.5, 151.0, 0.5]);
    for z in -3..=3 {
        w.set_block(6, 151, z, block::STONE);
        w.set_block(6, 152, z, block::STONE);
    }
    let deeds = run(&mut w, &mut life, person(0.5, 0.5), true, 9.0);
    let strikes = deeds.iter().filter(|d| matches!(d, Deed::Strike { person: 1, .. })).count();
    assert!((2..=12).contains(&strikes), "{strikes} strikes");
    let day = run(&mut w, &mut life, person(0.5, 0.5), false, 2.0);
    assert!(day.iter().any(|d| matches!(d, Deed::Gone { species: Species::Husk, .. })));
}

#[test]
fn a_helper_follows_builds_a_hut_and_guards() {
    let mut w = field();
    let mut life = Life::new(3);
    let who = person(0.5, 0.5);
    let helper = life.add(Species::Helper, [20.5, 151.0, 0.5]);
    helper.master = 1;
    run(&mut w, &mut life, who, false, 8.0);
    let at = |life: &Life| life.creatures.iter().find(|c| c.species == Species::Helper).unwrap().clone();
    assert!(math::length(math::sub(at(&life).pos, who.pos)) < 4.0);
    life.creatures.iter_mut().find(|c| c.species == Species::Helper).unwrap().order = Order::Build;
    let deeds = run(&mut w, &mut life, who, false, 60.0);
    let placed = deeds.iter().filter(|d| matches!(d, Deed::Place(..))).count();
    assert_eq!(placed, mind::plan().len());
    assert_eq!(at(&life).order, Order::Follow);
    // The hut stands by itself.
    let cells: Vec<_> = deeds.iter().filter_map(|d| if let Deed::Place(c, _) = d { Some(*c) } else { None }).collect();
    assert!(physics::structure::falling(&w, &cells).is_empty());
    life.creatures.iter_mut().find(|c| c.species == Species::Helper).unwrap().order = Order::Guard;
    life.add(Species::Husk, [0.5, 151.0, 9.5]);
    let deeds = run(&mut w, &mut life, who, true, 12.0);
    assert!(deeds.iter().any(|d| matches!(d, Deed::Gone { species: Species::Husk, .. })));
}

#[test]
fn a_helper_fells_trees_in_the_real_land() {
    let mut w = World::new(164);
    w.ensure_chunks_around(0, 0, 4);
    let (x, y, z) = w.spawn();
    let who = Person { id: 1, pos: [x, y, z], ahead: [0.0, 0.0, -1.0], hand: 0, mortal: true };
    let mut life = Life::new(3);
    let helper = life.add(Species::Helper, [x, y, z]);
    helper.master = 1;
    helper.order = Order::Gather;
    let deeds = run(&mut w, &mut life, who, false, 45.0);
    let felled = deeds.iter().filter(|d| matches!(d, Deed::Break(..))).count();
    assert!(felled >= 2, "{felled} trees");
}

#[test]
fn herds_stay_small_dry_and_out_of_blocks() {
    let mut w = World::new(164);
    w.ensure_chunks_around(0, 0, 4);
    let (x, y, z) = w.spawn();
    let who = Person { id: 1, pos: [x, y, z], ahead: [0.0, 0.0, -1.0], hand: 0, mortal: true };
    let mut life = Life::new(9);
    let start = std::time::Instant::now();
    run(&mut w, &mut life, who, false, 60.0);
    println!("a minute of life: {:?}, {} animals", start.elapsed(), life.creatures.len());
    assert!((4..=14).contains(&life.creatures.len()));
    for c in &life.creatures {
        let [x, y, z] = math::cell(math::add(c.pos, [0.0, 0.3, 0.0]));
        assert!(!relief::blocks(&w, x, y, z), "{:?} stuck", c.species);
    }
    run(&mut w, &mut life, who, true, 30.0);
    let husks = life.creatures.iter().filter(|c| c.species == Species::Husk).count();
    assert!((1..=7).contains(&husks), "{husks} at night");
}

/// The village nearest to the start, with everything around it loaded.
fn village(seed: u32) -> (World, land::Site) {
    let mut w = World::with_land(seed, 1);
    let site = (0..25)
        .filter_map(|i| w.village(w.start.0 + (i % 5 - 2) * 192, w.start.1 + (i / 5 - 2) * 192))
        .next()
        .expect("a village");
    w.ensure_chunks_around(site.pos[0], site.pos[2], 4);
    (w, site)
}

#[test]
fn people_live_in_villages_and_sleep_at_home() {
    let (mut w, site) = village(42);
    let [x, h, z] = site.pos;
    let homes: Vec<_> = land::houses(&site).collect();
    for house in &homes {
        assert!(path::stands(&w, house.bed(), 2), "{house:?}");
        assert!(path::stands(&w, house.step(), 2), "{house:?}");
        let way = path::find(&w, [x + 3, h + 1, z + 1], house.bed(), 0, 2);
        println!("house {} is {} steps away, arrived {}", house.number, way.len(), way.last() == Some(&house.bed()));
    }
    let mut life = Life::new(3);
    let who = Person { id: 1, pos: [x as f32 + 3.5, h as f32 + 1.0, z as f32 + 3.5], ahead: [0.0, 0.0, -1.0], hand: 0, mortal: false };
    run(&mut w, &mut life, who, false, 40.0);
    let people = |life: &Life| life.creatures.iter().filter(|c| c.species == Species::Villager).cloned().collect::<Vec<_>>();
    assert_eq!(people(&life).len(), homes.len());
    let walked = people(&life).iter().filter(|c| c.stride > 4.0).count();
    assert!(walked * 2 > homes.len(), "{walked} of {} went out", homes.len());
    run(&mut w, &mut life, who, true, 60.0);
    let home = people(&life).iter().filter(|c| math::length(math::sub(c.pos, physics::centre(c.mind.home.unwrap().bed))) < 2.0).count();
    assert!(home + 1 >= homes.len(), "{home} of {} at home", homes.len());
}

#[test]
fn families_of_the_town_at_the_ford_stay_through_its_ages() {
    let mut world = World::with_land(44, land::NEWEST);
    world.found_cities(&Vec::new());
    let mut life = Life::new(3);
    let mut seen: Vec<Vec<(u8, u32)>> = Vec::new();
    for age in [1.0, 9.0] {
        let mut town = (**world.lines.ford.as_ref().unwrap()).clone();
        town.grow(age);
        let well = town.well();
        world.lines.ford = Some(town.into());
        world.chunks.clear();
        world.ensure_chunks_around(well[0], well[2], 6);
        life.creatures.clear();
        let who = Person { id: 1, pos: [well[0] as f32 + 0.5, well[1] as f32 + 1.0, well[2] as f32 + 0.5], ahead: [0.0, 0.0, -1.0], hand: 0, mortal: true };
        run(&mut world, &mut life, who, false, 90.0);
        let people: Vec<_> = life.creatures.iter().filter(|c| c.species == Species::Villager).collect();
        assert!(people.len() >= 4, "{} people at {age}", people.len());
        // By day somebody is out on the square.
        let out = people.iter().filter(|c| c.mind.home.is_some_and(|h| (c.pos[0] - h.bed[0] as f32).abs().max((c.pos[2] - h.bed[2] as f32).abs()) > 6.0)).count();
        assert!(out >= 2, "{out} of {} are out at {age}", people.len());
        // Everybody has a bed of their own, which they reach from the door.
        let homes: Vec<_> = people.iter().filter_map(|c| c.mind.home).collect();
        for (i, h) in homes.iter().enumerate() {
            let far = math::length([(h.step[0] - h.bed[0]) as f32, 0.0, (h.step[2] - h.bed[2]) as f32]);
            assert!(far <= 5.5, "{far} from the door to bed {} at {age}", h.address.1);
            assert!(homes[..i].iter().all(|o| o.bed != h.bed), "two in bed {} at {age}", h.address.1);
        }
        assert!(homes.iter().any(|h| homes.iter().any(|o| o.step == h.step && o.bed != h.bed)), "nobody lives together at {age}");
        assert!(life.creatures.iter().filter(|c| matches!(c.species, Species::Hen | Species::Deer)).count() <= 14);
        seen.push(people.iter().filter_map(|c| Some((c.mind.home?.address.1, c.master & 255))).collect());
    }
    // The same house has the same name over its door.
    for (house, name) in &seen[0] {
        assert!(seen[1].iter().filter(|(h, _)| h == house).all(|(_, n)| n == name), "house {house}");
    }
}

#[test]
fn nobody_walks_about_in_a_storm() {
    let (mut w, site) = village(42);
    let [x, h, z] = site.pos;
    let mut life = Life::new(3);
    let who = Person { id: 1, pos: [x as f32 + 3.5, h as f32 + 1.0, z as f32 + 3.5], ahead: [0.0, 0.0, -1.0], hand: 0, mortal: false };
    let inside = |life: &Life| life.creatures.iter().filter(|c| c.species == Species::Villager && math::length(math::sub(c.pos, physics::centre(c.mind.home.unwrap().bed))) < 2.0).count();
    run(&mut w, &mut life, who, false, 40.0);
    let all = life.creatures.iter().filter(|c| c.species == Species::Villager).count();
    assert!(inside(&life) + 1 < all);
    // In the middle of the day.
    life.village.indoors = true;
    run(&mut w, &mut life, who, false, 60.0);
    assert!(inside(&life) + 1 >= all, "{} of {all} at home", inside(&life));
    life.village.indoors = false;
    run(&mut w, &mut life, who, false, 40.0);
    assert!(inside(&life) + 1 < all);
}

#[test]
fn a_village_mends_a_broken_house_but_not_a_small_change() {
    let (mut w, site) = village(42);
    let [x, h, z] = site.pos;
    let bed = land::houses(&site).next().unwrap().bed();
    let mut life = Life::new(3);
    let who = Person { id: 1, pos: [x as f32 + 0.5, h as f32 + 1.0, z as f32 + 20.5], ahead: [0.0, 0.0, -1.0], hand: 0, mortal: false };
    let wall = |w: &World| (0..5).flat_map(|y| (-4..=4).flat_map(move |dx| (-4..=4).map(move |dz| [bed[0] + dx, bed[1] + y, bed[2] + dz]))).filter(|c| w.is_solid(c[0], c[1], c[2])).collect::<Vec<_>>();
    let whole = wall(&w);
    for c in &whole[..5] {
        w.set_block(c[0], c[1], c[2], block::AIR);
    }
    let deeds = run(&mut w, &mut life, who, false, 12.0);
    assert!(!deeds.iter().any(|d| matches!(d, Deed::Place(..))), "a player may change a house");
    for c in whole.iter().filter(|c| c[2] > bed[2]) {
        w.set_block(c[0], c[1], c[2], block::AIR);
    }
    let gap = whole.len() - wall(&w).len();
    run(&mut w, &mut life, who, false, 60.0);
    let left = whole.len() - wall(&w).len();
    println!("{gap} blocks were missing, {left} are left");
    assert!(gap > 20 && left * 8 < gap);
}

#[test]
fn people_ask_first_and_then_swap() {
    let (mut w, site) = village(42);
    let mut life = Life::new(3);
    let [x, h, z] = site.pos;
    let who = Person { id: 1, pos: [x as f32 + 3.5, h as f32 + 1.0, z as f32 + 3.5], ahead: [0.0, 0.0, -1.0], hand: 0, mortal: false };
    run(&mut w, &mut life, who, false, 2.0);
    let id = life.creatures.iter().find(|c| c.species == Species::Villager).unwrap().id;
    let first = life.talk(id, 1, |_| 99).unwrap();
    assert!(!first.thanks, "nothing is taken before the question");
    assert!(!life.talk(id, 2, |_| 99).unwrap().thanks, "asked somebody else");
    assert!(!life.talk(id, 1, |_| 0).unwrap().thanks, "nothing to give");
    assert!(life.talk(id, 1, |_| 99).unwrap().thanks);
    assert!(!life.talk(id, 1, |_| 99).unwrap().thanks, "the next wish starts with a question");
    assert_eq!(life.village.done.values().sum::<u16>(), 1);
}

#[test]
fn nobody_walks_through_a_player() {
    let (mut w, site) = village(42);
    let [x, h, z] = site.pos;
    let mut life = Life::new(3);
    let who = Person { id: 1, pos: [x as f32 + 3.5, h as f32 + 1.0, z as f32 + 3.5], ahead: [0.0, 0.0, -1.0], hand: 0, mortal: false };
    let mut nearest = f32::MAX;
    for _ in 0..600 {
        run(&mut w, &mut life, who, false, 0.1);
        for c in &life.creatures {
            nearest = nearest.min(math::length(math::sub(c.pos, who.pos)));
        }
    }
    assert!(nearest > 0.45, "{nearest}");
}

/// What a day in a village looks like: jumps without a step to climb, how
/// far people who stand are shoved, and seconds in which two overlap.
fn bustle(seed: u32) -> (usize, f32, f32, f32) {
    let (mut w, site) = village(seed);
    let [x, h, z] = site.pos;
    let mut life = Life::new(3);
    let who = Person { id: 1, pos: [x as f32 + 0.5, h as f32 + 1.0, z as f32 + 24.5], ahead: [0.0, 0.0, -1.0], hand: 0, mortal: false };
    run(&mut w, &mut life, who, false, 20.0);
    let people = |life: &Life| life.creatures.iter().filter(|c| c.species == Species::Villager).map(|c| (c.id, c.pos, c.vel, c.grounded)).collect::<Vec<_>>();
    let (mut hops, mut shoved, mut close, mut walked) = (0, 0.0, 0.0, 0.0);
    // Where somebody left the ground.
    let mut air: std::collections::BTreeMap<u32, f32> = Default::default();
    let mut before = people(&life);
    for _ in 0..60 * 120 {
        run(&mut w, &mut life, who, false, DT * 1.01);
        let now = people(&life);
        for (a, b) in before.iter().zip(&now) {
            let way = math::length([b.1[0] - a.1[0], 0.0, b.1[2] - a.1[2]]);
            walked += way;
            let rests = life.creatures.iter().any(|c| c.id == b.0 && c.mind.rests());
            if rests {
                shoved += way;
            }
            if b.2[1] > 4.0 && a.2[1] < 1.0 {
                air.insert(b.0, a.1[1]);
            }
            if b.3 {
                if let Some(from) = air.remove(&b.0) {
                    hops += (b.1[1] - from < 0.4) as usize;
                }
            }
        }
        for (i, a) in now.iter().enumerate() {
            close += now[..i].iter().filter(|b| math::length(math::sub(a.1, b.1)) < 0.42).count() as f32 * DT;
        }
        before = now;
    }
    (hops, shoved, close, walked)
}

#[test]
fn people_in_a_village_neither_hop_nor_jostle() {
    // Where two meet in a doorway is chance, so single villages differ a lot.
    // Eight of them together tell whether people keep out of each other's way.
    let days: Vec<_> = std::thread::scope(|all| {
        let hands: Vec<_> = [42, 164, 7, 1, 2, 3, 4, 5].map(|seed| all.spawn(move || bustle(seed))).into();
        hands.into_iter().map(|one| one.join().unwrap()).collect()
    });
    println!("useless hops, metres shoved, seconds inside each other, metres walked: {days:?}");
    for (hops, shoved, close, walked) in &days {
        assert!(*hops <= 2 && *shoved < 6.0 && *close < 5.0 && *walked > 100.0);
    }
    assert!(days.iter().map(|d| d.2).sum::<f32>() < 1.25 * days.len() as f32);
}

/// He saws while nobody looks, runs when somebody does, and is caught by
/// whoever runs a bit faster.
#[test]
fn who_cuts_the_line_can_be_caught() {
    let mast = [0, 151, 0];
    let begin = |life: &mut Life| {
        let c = life.add(Species::Villager, [0.5, 151.0, -14.5]);
        (c.master, c.mind.errand) = (23, Some(Errand::Fells(mast, 0.0)));
    };
    let errand = |life: &Life| life.creatures.iter().find(|c| c.master == 23).map(|c| (c.mind.errand, c.pos));
    // Somebody far off who looks away: the mast falls.
    let (mut w, mut life) = (field(), Life::new(3));
    w.set_block(mast[0], mast[1], mast[2], block::WOOD_LOG);
    begin(&mut life);
    let away = Person { ahead: [0.0, 0.0, 1.0], ..person(0.5, 24.0) };
    run(&mut w, &mut life, away, true, 25.0);
    assert_eq!(w.get_block(mast[0], mast[1], mast[2]), block::AIR);
    assert_eq!(errand(&life).unwrap().0, Some(Errand::Flees));
    // Somebody who looks: he runs before he is done, and is caught.
    let (mut w, mut life) = (field(), Life::new(3));
    w.set_block(mast[0], mast[1], mast[2], block::WOOD_LOG);
    begin(&mut life);
    let mut who = person(0.5, 10.5);
    let mut time = 0.0;
    while errand(&life).is_some_and(|e| e.0 != Some(Errand::Caught)) && time < 40.0 {
        life.step(&w, &[who], true, DT);
        let (now, at) = errand(&life).unwrap();
        if now == Some(Errand::Flees) {
            let way = math::normalize([at[0] - who.pos[0], 0.0, at[2] - who.pos[2]]);
            who.pos = math::add(who.pos, math::scale(way, 4.317 * DT));
            who.ahead = way;
        }
        time += DT;
    }
    assert_eq!(errand(&life).unwrap().0, Some(Errand::Caught), "after {time} s at {:?}", errand(&life));
    assert_eq!(w.get_block(mast[0], mast[1], mast[2]), block::WOOD_LOG);
    println!("caught after {time:.1} s");
}

/// Does a guard who walks away along x and comes back notice somebody?
fn noticed(from: (f32, f32), wall: bool, seconds: f32) -> bool {
    let mut w = field();
    let y = 151;
    if wall {
        for (z, h) in (-6..=6).flat_map(|z| (0..4).map(move |h| (z, h))) {
            w.set_block(12, y + h, z, block::STONE);
        }
    }
    let mut life = Life::new(5);
    let c = life.add(Species::Villager, [0.5, y as f32, 0.5]);
    (c.master, c.ahead) = (9, [1.0, 0.0, 0.0]);
    c.mind.errand = Some(Errand::Paces([8, y, 0], [0, y, 0]));
    let who = person(from.0, from.1);
    let mut time = 0.0;
    while time < seconds {
        run(&mut w, &mut life, person(who.pos[0], who.pos[2]), true, 0.25);
        time += 0.25;
        if life.creatures.iter().any(|c| c.mind.errand == Some(Errand::Halts)) {
            return true;
        }
    }
    false
}

#[test]
fn guards_see_ahead_but_not_through_walls_or_behind_them() {
    assert!(noticed((15.5, 0.5), false, 6.0), "straight ahead");
    assert!(!noticed((15.5, 0.5), true, 12.0), "behind a wall");
    assert!(!noticed((-6.5, 0.5), false, 2.0), "at their back");
    assert!(noticed((-6.5, 0.5), false, 30.0), "until they turn");
}

#[test]
fn guards_keep_walking_to_and_fro() {
    for z in [-9, -3, 0, 4, 9] {
        let mut w = field();
        let mut life = Life::new(5);
        life.add(Species::Villager, [0.5, 151.0, 0.5]).mind.errand = Some(Errand::Paces([9, 151, z], [-9, 151, z]));
        let (mut turns, mut last) = (0, 1.0);
        for _ in 0..240 {
            run(&mut w, &mut life, person(0.5, -38.0), false, 0.25);
            let c = life.creatures.iter().find(|c| matches!(c.mind.errand, Some(Errand::Paces(..)))).unwrap();
            if c.ahead[0].abs() > 0.8 && c.ahead[0].signum() != last {
                (turns, last) = (turns + 1, c.ahead[0].signum());
            }
        }
        assert!(turns >= 3, "row {z}: {turns} turns in a minute");
    }
}

/// A pack and some sheep on a field at night.
fn pack(world: &World, life: &mut Life, at: [i32; 3]) {
    life.creatures.clear();
    assert_eq!(life.pack(world, at, 3, Some(Errand::Pack)), 3);
}

fn of(life: &Life, species: Species) -> usize {
    life.creatures.iter().filter(|c| c.species == species && !c.is_down()).count()
}

/// Sheep that are left after a night with wolves.
fn after_a_night(torches: bool, fence: bool) -> usize {
    let mut w = field();
    for i in -5..=5i32 {
        for (x, z) in [(i, -5), (i, 5), (-5, i), (5, i)] {
            if fence {
                w.set_block(x, 151, z, block::FENCE);
            }
        }
    }
    if torches {
        [(-3, -3), (3, -3), (-3, 3), (3, 3)].into_iter().for_each(|(x, z)| w.set_block(x, 151, z, block::TORCH));
    }
    let mut life = Life::new(3);
    pack(&w, &mut life, [22, 151, 0]);
    for (x, z) in [(-1.5, 0.5), (1.5, 1.5), (0.5, -1.5)] {
        life.add(Species::Woolly, [x, 151.0, z]).mind.errand = Some(Errand::Flock([0, 151, 0]));
    }
    // Nobody close enough to be noticed.
    let who = Person { mortal: false, ..person(0.0, -38.0) };
    for _ in 0..(70.0 / DT) as usize {
        life.step(&w, &[who], true, DT);
        life.creatures.retain(|c| c.mind.errand.is_some());
    }
    of(&life, Species::Woolly)
}

#[test]
fn wolves_take_sheep_but_not_from_the_light_or_behind_a_fence() {
    let (open, light, fence) = (after_a_night(false, false), after_a_night(true, false), after_a_night(false, true));
    println!("left of three: open {open}, light {light}, fence {fence}");
    assert!(open < 3 && light == 3 && fence == 3);
}

#[test]
fn wolves_fear_people_and_fire_and_follow_meat() {
    let w = field();
    let mut life = Life::new(4);
    let near = |life: &Life, who: &Person| life.creatures.iter().filter(|c| c.species == Species::Wolf).map(|c| math::length(math::sub(c.pos, who.pos))).fold(f32::MAX, f32::min);
    let mut go = |hand: block::Id, far: f32, seconds: f32| {
        pack(&w, &mut life, [0, 151, 0]);
        let who = Person { hand, ..person(0.0, far) };
        let mut struck = false;
        for _ in 0..(seconds / DT) as usize {
            struck |= life.step(&w, &[who], true, DT).iter().any(|d| matches!(d, Deed::Strike { .. }));
            life.creatures.retain(|c| c.species == Species::Wolf);
        }
        assert!(!struck, "bitten without reason");
        near(&life, &who)
    };
    let (bare, torch, meat) = (go(block::AIR, 8.0, 5.0), go(block::TORCH, 8.0, 5.0), go(block::MEAT, 30.0, 14.0));
    println!("closest wolf: bare hand {bare:.1}, torch {torch:.1}, meat {meat:.1}");
    assert!(torch > 14.0 && (5.0..13.0).contains(&meat) && bare > 4.0);
    // Meat on the ground brings them to it, and one that is hit runs.
    pack(&w, &mut life, [0, 151, 0]);
    life.litter = vec![(block::MEAT, [9.5, 151.1, 0.5])];
    let who = person(0.0, 32.0);
    let mut fed = false;
    for _ in 0..(8.0 / DT) as usize {
        life.step(&w, &[who], true, DT);
        let at = life.at_meat();
        fed |= !at.is_empty();
        at.iter().for_each(|m| life.fed(m.0));
    }
    assert!(fed);
    let (id, pos) = life.creatures.iter().find(|c| c.species == Species::Wolf).map(|c| (c.id, c.pos)).unwrap();
    life.hit(id, 9.0, math::add(pos, [1.0, 0.0, 0.0]), &mut Vec::new());
    let who = Person { pos: math::add(pos, [1.0, 0.0, 0.0]), ..who };
    let bites: usize = (0..(4.0 / DT) as usize).map(|_| life.step(&w, &[who], true, DT).iter().filter(|d| matches!(d, Deed::Strike { .. })).count()).sum();
    let left = life.creatures.iter().find(|c| c.id == id).map(|c| math::length(math::sub(c.pos, who.pos)));
    println!("after a blow {left:?} away, {bites} bites");
    assert!(left.is_some_and(|far| far > 10.0) && bites <= 3);
}

#[test]
fn the_trail_of_the_wolves_stays_on_dry_land() {
    use life::trail::{heading, steps, way, AWAY, TRAIL};
    let (mut far, mut gentle) = (Vec::new(), 0);
    for seed in 0..12u32 {
        let mut w = World::with_land(42 + seed * 977, 4);
        let Some(well) = w.lines.north().and_then(|n| n.village).map(|v| v.pos) else { continue };
        let all = way(&w, well);
        assert_eq!((all.len(), way(&w, well) == all), (TRAIL + AWAY, true), "seed {seed}");
        assert!(all.iter().all(|[x, z]| w.height(*x, *z) > 65));
        // No cliffs between the places.
        let began = std::time::Instant::now();
        way(&w, well);
        let took = began.elapsed().as_millis();
        let mut worst = 0;
        for p in all.windows(2) {
            let h = |i: i32| w.height(p[0][0] + (p[1][0] - p[0][0]) * i / 24, p[0][1] + (p[1][1] - p[0][1]) * i / 24);
            worst = worst.max((0..24).map(|i| (h(i + 1) - h(i)).abs()).max().unwrap_or(0));
        }
        println!("seed {seed}: steepest {worst} on 3 blocks, {took} ms");
        gentle += (worst <= 8) as usize;
        assert!(worst <= 16, "seed {seed}");
        far.push(math::length([(all[8][0] - well[0]) as f32, 0.0, (all[8][1] - well[2]) as f32]) as i32);
        if seed < 3 {
            w.ensure_chunks_around(all[0][0], all[0][1], 3);
            let near = [all[0][0] as f32, 0.0, all[0][1] as f32];
            let prints = steps(all[0], all[1], &w, near);
            assert!(prints.len() > 20, "seed {seed}: {}", prints.len());
        }
    }
    println!("from the well to the valley: {far:?}");
    // Only very steep land has nothing better.
    assert!(gentle + 2 >= far.len());
    assert!(far.len() > 6 && far.iter().all(|f| *f > 150));
    assert_eq!([heading([0, 0], [0, -9]), heading([0, 0], [9, 0]), heading([0, 0], [-9, 9])], ["to the north", "to the east", "to the southwest"]);
}

/// A closed hut of planks with an open door to the south, and a dark one.
fn hut(w: &mut World, light: bool) {
    for ([x, y, z], id) in mind::plan() {
        if light || id != block::TORCH {
            w.set_block(x - 2, 151 + y, z - 2, id);
        }
    }
    let open = (0..u16::MAX).find(|&id| block::set(id).is_some_and(|s| s.item == block::DOOR && s.open && !s.second)).unwrap();
    w.set_block(0, 151, 2, open);
}

/// Four walkers for a minute of night: strikes, how close the closest came,
/// and how many are left.
fn besieged(prepare: impl Fn(&mut World), who: Person) -> (usize, f32, usize) {
    let mut w = field();
    prepare(&mut w);
    let mut life = Life::new(5);
    for (x, z) in [(14.5, 0.5), (0.5, 14.5), (-13.5, 3.5), (2.5, -13.5)] {
        life.add(Species::Husk, [x, 151.0, z]);
    }
    let (mut strikes, mut close) = (0, f32::MAX);
    for _ in 0..(60.0 / DT) as usize {
        strikes += life.step(&w, &[who], true, DT).iter().filter(|d| matches!(d, Deed::Strike { .. })).count();
        life.creatures.retain(|c| c.id <= 4);
        close = life.creatures.iter().map(|c| math::length(math::sub(c.pos, who.pos))).fold(close, f32::min);
    }
    (strikes, close, of(&life, Species::Husk))
}

#[test]
fn night_walkers_stay_out_of_the_light_and_of_houses() {
    let who = person(0.5, 0.5);
    let open = besieged(|_| {}, who);
    let torch = besieged(|w| { w.set_block(1, 151, 1, block::TORCH); }, who);
    let held = besieged(|_| {}, Person { hand: block::TORCH, ..who });
    let dark_hut = besieged(|w| hut(w, false), who);
    let wall = besieged(|w| hut(w, false), person(-0.5, 0.5));
    println!("strikes, closest, left: open {open:?}, torch {torch:?}, held {held:?}, dark hut {dark_hut:?}, by the wall {wall:?}");
    assert!(open.0 > 0);
    for safe in [torch, held, dark_hut, wall] {
        assert_eq!(safe.0, 0, "{safe:?}");
    }
    assert!(torch.1 > 5.0 && held.1 > 4.5);
}

#[test]
fn they_go_away_from_who_is_safe_and_from_who_was_struck_down() {
    let distance = |life: &Life, who: &Person| life.creatures.iter().filter(|c| c.species == Species::Husk).map(|c| math::length(math::sub(c.pos, who.pos))).fold(f32::MAX, f32::min);
    let mut w = field();
    let who = person(0.5, 0.5);
    let mut life = Life::new(5);
    let id = life.add(Species::Husk, [3.5, 151.0, 0.5]).id;
    let struck = (0..(5.0 / DT) as usize).any(|_| life.step(&w, &[who], true, DT).iter().any(|d| matches!(d, Deed::Strike { .. })));
    assert!(struck);
    life.spare(who.id);
    for _ in 0..(12.0 / DT) as usize {
        assert!(!life.step(&w, &[who], true, DT).iter().any(|d| matches!(d, Deed::Strike { .. })), "struck again at once");
        life.creatures.retain(|c| c.id == id);
    }
    let spared = distance(&life, &who);
    // Beside a torch: they come, wait, and are off.
    w.set_block(1, 151, 1, block::TORCH);
    let mut life = Life::new(5);
    let id = life.add(Species::Husk, [12.5, 151.0, 0.5]).id;
    let mut waits = f32::MAX;
    for i in 0..(35.0 / DT) as usize {
        life.step(&w, &[who], true, DT);
        life.creatures.retain(|c| c.id == id);
        if i as f32 * DT < 8.0 { waits = waits.min(distance(&life, &who)) }
    }
    println!("spared {spared:.1}, waited at {waits:.1}, then {:.1}", distance(&life, &who));
    assert!(spared > 14.0 && waits < 12.6 && distance(&life, &who) > 18.0);
}

#[test]
fn light_turns_night_walkers_to_dust() {
    let mut w = field();
    let mut life = Life::new(5);
    life.add(Species::Husk, [3.5, 151.0, 0.5]);
    // A ring of walls keeps it in the light.
    for i in -1..=1 {
        for h in 0..3 {
            [(3 + i, -1), (3 + i, 1), (2, i), (4, i)].into_iter().for_each(|(x, z)| w.set_block(x, 151 + h, z, block::STONE));
        }
    }
    w.set_block(0, 151, 0, block::TORCH);
    let who = Person { mortal: false, ..person(0.5, 20.5) };
    let deeds = run(&mut w, &mut life, who, true, 8.0);
    assert!(deeds.iter().any(|d| matches!(d, Deed::Gone { species: Species::Husk, .. })));
}

#[test]
fn the_first_nights_are_quiet() {
    let w = field();
    let mut life = Life::new(9);
    let mut most = [0; 9];
    for night in &mut most {
        for i in 0..(150.0 / DT) as usize {
            life.step(&w, &[person(0.5, 0.5)], i as f32 * DT < 140.0, DT);
            *night = of(&life, Species::Husk).max(*night);
        }
    }
    println!("at once {most:?}, {} nights", life.lore.nights);
    assert!(most[0] <= 1 && most[1] <= 2 && most[8] > 3 && life.lore.nights == 9);
    assert!(life::dread::blow(0) < life::dread::blow(9));
}

/// A helper in a pasture whose only way out is a gate, or a door in a wall.
#[test]
fn a_helper_opens_the_gate_and_shuts_it_behind_its_back() {
    for item in [block::PADDOCK, block::DOOR] {
        let mut w = field();
        let part = |second, open| block::set_cell(block::Set { item, direction: 1, second, open });
        for i in -5..=5 {
            for (x, z) in [(i, -5), (i, 5), (-5, i), (5, i)] {
                (151..=if item == block::DOOR { 153 } else { 151 }).for_each(|y| w.set_block(x, y, z, if item == block::DOOR { block::STONE } else { block::FENCE }));
            }
        }
        w.set_block(5, 151, 0, part(false, false));
        if item == block::DOOR {
            w.set_block(5, 152, 0, part(true, false));
        }
        // Without hands there is no way out.
        assert_ne!(path::find(&w, [0, 151, 0], [12, 151, 0], 0, 2).last(), Some(&[12, 151, 0]));
        assert!(path::find_with(&w, [0, 151, 0], [12, 151, 0], 0, 2, &|_| 0, true).contains(&[5, 151, 0]));
        let mut life = Life::new(3);
        let id = life.add(Species::Helper, [0.5, 151.0, 0.5]).id;
        let sheep = life.add(Species::Woolly, [-3.5, 151.0, -3.5]).id;
        let c = life.creatures.iter_mut().find(|c| c.id == id).unwrap();
        c.master = 1;
        c.order(Order::Follow);
        let (mut opened, mut shut) = (0, 0);
        for _ in 0..(20.0 / DT) as usize {
            for deed in life.step(&w, &[person(12.5, 0.5)], false, DT) {
                if let Deed::Latch([x, y, z], open) = deed {
                    *(if open { &mut opened } else { &mut shut }) += 1;
                    w.set_block(x, y, z, part(false, open));
                    if item == block::DOOR {
                        w.set_block(x, y + 1, z, part(true, open));
                    }
                }
            }
        }
        let at = |id: u32| life.creatures.iter().find(|c| c.id == id).unwrap().pos;
        assert!(at(id)[0] > 7.0, "{:?}", at(id));
        assert!(at(sheep)[0] < 5.5, "{:?}", at(sheep));
        assert_eq!((opened, shut), (1, 1));
        assert!(life::latch::shut(&w, [5, 151, 0]));
    }
}

/// Whoever walks leaves prints in soft ground, left and right in turn, none on
/// stone. Grass gets up soon, snow keeps them until it snows again.
#[test]
fn walkers_leave_prints_in_soft_ground() {
    use prints::{Shape, Sky, Tracks, LASTS};
    let walk = |ground: block::Id| {
        let mut w = World::new(5);
        w.ensure_chunks_around(0, 0, 1);
        for (x, z) in (-8..=8).flat_map(|x| (-8..=8).map(move |z| (x, z))) {
            w.set_block(x, 190, z, ground);
        }
        let mut t = Tracks::default();
        for i in 0..100 {
            t.step(&w, &[], &[(7, [0.5, 191.0, 6.0 - i as f32 * 0.1], [0.0, 0.0, -1.0])], Sky::default(), 0.02);
        }
        (w, t)
    };
    assert!(walk(block::STONE).1.prints.is_empty());
    let (w, mut snow) = walk(block::SNOW);
    assert!((11..=14).contains(&snow.prints.len()), "{:?}", snow.prints.iter().map(|p| p.at).collect::<Vec<_>>());
    let count = snow.prints.len();
    for p in snow.prints.windows(2) {
        assert!((p[0].at[0] - 0.5) * (p[1].at[0] - 0.5) < 0.0, "left and right in turn");
        assert!(p[0].at[2] > p[1].at[2] && p[0].shape == Shape::Boot);
        assert!((p[0].at[1] - 191.0).abs() < 0.01 && p[0].turn.0[1][1] > 0.99);
    }
    let count = snow.prints.len();
    // The walker stands still now.
    let here = [(7, [0.5, 191.0, -3.9], [0.0, 0.0, -1.0])];
    let mut pass = |t: &mut Tracks, w: &World, sky: Sky, seconds: f32| {
        (0..100).for_each(|_| t.step(w, &[], &here, sky, seconds * 0.01));
        t.prints.len()
    };
    assert_eq!(pass(&mut snow, &w, Sky::default(), LASTS * 2.0), count);
    assert_eq!(pass(&mut snow, &w, Sky { white: true, falls: true }, LASTS * 1.3), 0);
    let (w, mut grass) = walk(block::GRASS);
    assert_eq!(grass.prints.len(), count);
    assert_eq!(pass(&mut grass, &w, Sky::default(), LASTS * 0.3), 0);
}

#[test]
fn desert_animals_warn_each_player_and_strike_only_once() {
    let mut world = World::new(1);
    world.start = (200, 200);
    let mut chunk = world::Chunk::new();
    for x in 0..16 {
        for z in 0..16 {
            chunk.set(x, 150, z, block::SAND);
        }
    }
    chunk.survey();
    world.chunks.insert((0, 0), chunk);
    let who = person(9.48, 8.5);
    for kind in [Species::Snake, Species::Scorpion] {
        let mut life = Life::new(3);
        let id = life.add(kind, [8.5, 151.0, 8.5]).id;
        assert!(life.care(id, who.id, block::ROPE).is_none());
        let next = |life: &mut Life, p: Person| life.step(&world, &[p], false, DT).into_iter()
            .filter(|d| matches!(*d, Deed::Strike { by, .. } if by == kind)).collect::<Vec<_>>();
        for _ in 0..65 {
            assert!(next(&mut life, who).is_empty());
        }
        assert!(life.creatures[0].nature.rears);
        let other = Person { id: 2, ..who };
        for _ in 0..70 {
            assert!(next(&mut life, other).is_empty());
        }
        let strikes: Vec<_> = (0..100).flat_map(|_| next(&mut life, other)).collect();
        assert!(matches!(strikes.as_slice(), [Deed::Strike { person: 2, damage, .. }] if *damage > 0.0 && *damage < 20.0), "{kind:?} {strikes:?}");
        for safe in [false, true] {
            let mut life = Life::new(3);
            life.add(kind, [8.5, 151.0, 8.5]);
            if safe { life.spare(who.id); }
            for _ in 0..120 {
                assert!(next(&mut life, Person { mortal: safe, ..who }).is_empty());
                assert!(!life.creatures[0].nature.rears);
            }
        }
    }
}
