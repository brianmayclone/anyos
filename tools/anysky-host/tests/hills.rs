//! Hills: how isles come to be, and what can be built on a slope.

use std::collections::VecDeque;

use libanysky::rules::island::{index, inside, place, Ground, Top, SIDE};
use libanysky::rules::land::{Lie, BASE, TOP};
use libanysky::rules::relief::{valley, CLIMB};
use libanysky::rules::sites::Site;
use libanysky::rules::{save, Command, Good, Kind, Refused, World};

const M: i32 = SIDE / 2;

/// All fields a road could lead to from the first one, without any bridge.
fn roads(w: &World) -> Vec<bool> {
    let mut seen = vec![false; w.fields.len()];
    let start = index(M - 3, M + 2);
    seen[start] = true;
    let mut open = VecDeque::from([start]);
    while let Some(i) = open.pop_front() {
        let [x, y] = place(i);
        for side in 0..4 {
            let [a, b] = World::neighbour(x, y, side);
            if !inside(a, b) || seen[index(a, b)] || w.field(a, b).building > 0 || !matches!(w.field(a, b).ground, Ground::Rock | Ground::Deck) {
                continue;
            }
            if matches!(w.lie(a, b), Lie::Flat | Lie::Ramp(_)) && w.joins(x, y, side) {
                seen[index(a, b)] = true;
                open.push_back(index(a, b));
            }
        }
    }
    seen
}

fn sound(site: Site, seeds: std::ops::Range<u32>) {
    let mut lost = Vec::new();
    let mut fair = [0u64; 3];
    for seed in seeds.clone() {
        let w = World::wild(site, seed);
        let say = |what: &str| format!("{site:?} {seed}: {what}");
        assert!(w.land.iter().all(|l| *l <= TOP), "{}", say("too high"));
        // The valley: level, dry and rock or deck.
        let low = |x: i32, y: i32| [(0, 0), (1, 0), (1, 1), (0, 1)].iter().all(|d| valley(x + d.0, y + d.1));
        for (x, y) in (M - 9..M + 10).flat_map(|x| (M - 7..M + 10).map(move |y| (x, y))).filter(|p| low(p.0, p.1)) {
            assert_eq!(w.corners(x, y), [BASE; 4], "{}", say(&format!("no level valley at {x} {y}")));
            assert!(matches!(w.field(x, y).ground, Ground::Rock | Ground::Deck), "{}", say("a hole in the valley"));
        }
        if site != Site::Home {
            let (_, dock) = w.all().find(|(_, b)| b.kind == Kind::Dock).expect("a dock");
            assert!(dock.around().any(|([x, y], _)| w.field(x, y).ground == Ground::Sky), "{}", say("the dock has no sky"));
            assert!(w.way_to_depot(w.field(dock.x, dock.y).building - 1).is_some(), "{}", say("no road to the dock"));
        }
        // Somewhere a road leads up, and there is room for houses.
        let seen = roads(&w);
        let high = (0..w.fields.len()).filter(|i| seen[*i]).filter(|i| { let [x, y] = place(*i); w.lie(x, y) == Lie::Flat && w.corners(x, y)[0] >= BASE + CLIMB }).count();
        if high < 3 {
            lost.push(seed);
        }
        // Streams only go down, and all of them reach the rim.
        for (i, side) in w.drains() {
            let [x, y] = place(i);
            let side = side.unwrap_or_else(|| panic!("{}", say(&format!("water stands at {x} {y}"))));
            let [a, b] = World::neighbour(x, y, side);
            let next = w.field(a, b);
            assert!(next.ground == Ground::Sky || next.level <= w.fields[i].level, "{}", say("water flows uphill"));
            assert!(w.soil(x, y).iter().all(|c| *c >= w.fields[i].level), "{}", say("a bank is too low"));
        }
        let ground = w.fields.iter().filter(|f| f.ground == Ground::Rock).count();
        let flat = (0..w.fields.len()).filter(|i| w.fields[*i].ground == Ground::Rock).filter(|i| { let [x, y] = place(*i); w.lie(x, y) == Lie::Flat }).count();
        for (sum, n) in fair.iter_mut().zip([ground, flat, high]) {
            *sum += n as u64;
        }
    }
    assert!(lost.is_empty(), "{site:?}: no way up on {}: {lost:?}", lost.len());
    println!("{site:?}: fields {}, flat {}, reached above the valley {}", fair[0] / seeds.len() as u64, fair[1] / seeds.len() as u64, fair[2] / seeds.len() as u64);
}

macro_rules! isles {
    ($($name:ident $site:ident)*) => { $(#[test] fn $name() { sound(Site::$site, 0..1000); })* };
}
isles! { home Home  spring Spring  glass Glass  storm Storm  growth Growth  archive Archive  launch Launch  wreck Wreck }

/// A flat isle with one long slope to the right of the depot: up by one step
/// between x = 40 and 41, and once more between 43 and 44.
fn slope() -> World {
    let mut w = World::plain(1);
    w.anywhere = true;
    (w.crowns, w.known) = (1_000_000, u64::MAX >> 28);
    w.stock.iter_mut().for_each(|n| *n = 180);
    for f in (22..46).flat_map(|y| (28..50).map(move |x| index(x, y))) {
        w.fields[f].ground = Ground::Rock;
    }
    for y in 0..65 {
        for x in 0..65 {
            w.land[y * 65 + x] = BASE + u8::from(x > 40) + u8::from(x > 43);
        }
    }
    w
}

#[test]
fn building_on_a_slope() {
    let mut w = slope();
    assert_eq!(w.lie(39, 30), Lie::Flat);
    assert_eq!(w.lie(40, 30), Lie::Ramp(0));
    // A house stands on a base over one step, a field of grain does not.
    assert_eq!(w.can_build(Kind::House, 40, 30, 0), Ok(()));
    assert_eq!(w.can_build(Kind::Acre, 38, 28, 0), Err(Refused::Steep));
    assert_eq!(w.can_build(Kind::Acre, 36, 28, 0), Ok(()));
    w.run(Command::Build { kind: Kind::House, x: 40, y: 30, turn: 0 }).unwrap();
    assert_eq!(w.corners(40, 30), [BASE + 1; 4]);
    // It goes, and the slope is there again.
    w.run(Command::Clear { x: 40, y: 30 }).unwrap();
    assert_eq!(w.lie(40, 30), Lie::Ramp(0));
    // Across a wall of two steps nothing stands.
    w.land.iter_mut().for_each(|l| if *l > BASE { *l += 1 });
    assert_eq!(w.lie(40, 30), Lie::Cliff);
    assert_eq!(w.can_build(Kind::House, 40, 30, 0), Err(Refused::Steep));
    assert_eq!(w.run(Command::Road { x: 40, y: 30 }), Err(Refused::Slope));
    assert_eq!(w.run(Command::Pipe { x: 40, y: 30 }), Ok(()));
}

#[test]
fn carts_climb_and_do_not_jump() {
    let mut w = slope();
    for x in 37..46 {
        let _ = w.run(Command::Road { x, y: 34 });
    }
    w.run(Command::Build { kind: Kind::Condenser, x: 44, y: 35, turn: 0 }).unwrap();
    let n = w.field(44, 35).building - 1;
    assert!(w.way_to_depot(n).is_some());
    let before = w.made[Good::Water as usize];
    w.run(Command::Build { kind: Kind::House, x: 35, y: 35, turn: 0 }).unwrap();
    w.advance(120_000);
    assert!(w.made[Good::Water as usize] > before);
    // The road ends below a wall: nobody gets up there.
    let mut w = slope();
    for y in 0..65 {
        for x in 41..65 {
            w.land[y * 65 + x] = BASE + 3;
        }
    }
    for x in 37..46 {
        let _ = w.run(Command::Road { x, y: 34 });
    }
    assert!(w.field(39, 34).top.road() && !w.field(40, 34).top.road() && w.field(41, 34).top.road());
    w.run(Command::Build { kind: Kind::Condenser, x: 44, y: 35, turn: 0 }).unwrap();
    assert_eq!(w.way_to_depot(w.field(44, 35).building - 1), None);
}

#[test]
fn belts_and_track_on_a_ramp() {
    let mut w = slope();
    for x in 38..46 {
        w.run(Command::Belt { x, y: 36, to: 0 }).unwrap();
        w.run(Command::Rail { x, y: 40 }).unwrap();
    }
    // Two ramps behind each other are too steep for a train.
    let mut w = slope();
    w.known &= !(1 << libanysky::rules::research::Topic::Rack as u32);
    for y in 0..65 {
        for x in 42..65 {
            w.land[y * 65 + x] = BASE + 2;
        }
    }
    w.run(Command::Rail { x: 40, y: 40 }).unwrap();
    assert_eq!(w.run(Command::Rail { x: 41, y: 40 }), Err(Refused::Level));
    // Until there is a rack between the rails.
    w.known |= 1 << libanysky::rules::research::Topic::Rack as u32;
    assert_eq!(w.run(Command::Rail { x: 41, y: 40 }), Ok(()));
    assert_eq!(w.run(Command::Road { x: 41, y: 41 }), Ok(()));
}

#[test]
fn platforms_stand_on_posts() {
    let mut w = slope();
    for y in 0..65 {
        for x in 41..65 {
            w.land[y * 65 + x] = BASE + 3;
        }
    }
    let [px, py] = World::piece(40, 32);
    assert!((px..px + 4).contains(&40));
    w.run(Command::Platform { x: 40, y: 32 }).unwrap();
    assert_eq!((w.field(40, py).ground, w.field(40, py).level, w.field(40, py).posts), (Ground::Deck, BASE + 3, true));
    assert!(w.joins(40, py, 0));
    assert_eq!(w.run(Command::Road { x: 40, y: py }), Ok(()));
}

#[test]
fn heights_are_saved() {
    for site in [Site::Home, Site::Spring] {
        let mut w = World::wild(site, 7);
        w.advance(60_000);
        let bytes = save::write(&mut w);
        let mut r = save::read(&bytes).expect("a whole save");
        r.visit(w.here);
        assert_eq!((&r.land, r.fields.iter().map(|f| (f.level, f.posts, f.ground)).collect::<Vec<_>>()), (&w.land, w.fields.iter().map(|f| (f.level, f.posts, f.ground)).collect::<Vec<_>>()));
        assert_eq!(save::write(&mut r), bytes);
        assert_eq!(w.fields.iter().filter(|f| f.top == Top::Road).count(), r.fields.iter().filter(|f| f.top == Top::Road).count());
    }
}

/// A stream down the slope: over x 38 to 47 in row 30, one step at 41 and 44.
fn brook() -> World {
    let mut w = slope();
    for x in 30..48 {
        let level = w.soil(x, 30).into_iter().min().unwrap();
        w.fields[index(x, 30)].ground = Ground::Water;
        w.fields[index(x, 30)].level = level;
    }
    w.fields[index(29, 30)].ground = Ground::Sky;
    w
}

#[test]
fn a_step_drives_one_wheel() {
    let mut w = brook();
    for (x, fall) in [(40, 1), (42, 1), (34, 0)] {
        w.run(Command::Build { kind: Kind::WaterWheel, x, y: 28, turn: 0 }).unwrap();
        let n = w.field(x, 28).building - 1;
        assert_eq!(w.building(n).unwrap().fall, fall, "wheel at {x}");
    }
    // On the other bank there is no step left.
    w.run(Command::Build { kind: Kind::WaterWheel, x: 40, y: 31, turn: 0 }).unwrap();
    assert_eq!(w.building(w.field(40, 31).building - 1).unwrap().fall, 0);
    // The first one goes, and the step is free again.
    w.run(Command::Clear { x: 40, y: 28 }).unwrap();
    assert_eq!(w.building(w.field(40, 31).building - 1).unwrap().fall, 1);
}

#[test]
fn height_is_worth_something() {
    let mut w = slope();
    w.land.iter_mut().for_each(|l| if *l > BASE + 1 { *l = BASE + 5 });
    w.run(Command::Build { kind: Kind::House, x: 45, y: 28, turn: 0 }).unwrap();
    w.run(Command::Build { kind: Kind::House, x: 35, y: 28, turn: 0 }).unwrap();
    w.run(Command::Build { kind: Kind::Wind, x: 45, y: 32, turn: 0 }).unwrap();
    let at = |w: &World, x: i32, y: i32| w.building(w.field(x, y).building - 1).unwrap().clone();
    assert_eq!((w.view(&at(&w, 45, 28)), w.view(&at(&w, 35, 28))), (4, 0));
    assert_eq!(w.breeze(&at(&w, 45, 32)), 125);
}

#[test]
fn a_hill_keeps_the_noise_away() {
    let mut w = slope();
    w.land = vec![BASE; 65 * 65];
    w.run(Command::Build { kind: Kind::House, x: 36, y: 28, turn: 0 }).unwrap();
    w.run(Command::Build { kind: Kind::Press, x: 41, y: 28, turn: 0 }).unwrap();
    let n = w.field(36, 28).building - 1;
    assert!(w.noise(n).is_some());
    for (x, y) in (39..41).flat_map(|x| (26..33).map(move |y| (x, y))) {
        w.land[y * 65 + x] = BASE + 3;
    }
    assert!(w.noise(n).is_none());
}
