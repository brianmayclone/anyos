//! The large dump truck fills the road: carts drive around it, turn back or
//! wait, and a second road or a shed on the shore keeps the traffic going.

use libanysky::rules::carts::{Trip, LOADING};
use libanysky::rules::earth::Task;
use libanysky::rules::goals::trouble;
use libanysky::rules::haul::MATERIAL;
use libanysky::rules::island::{index, Ground, Top, SIDE};
use libanysky::rules::research::TOPICS;
use libanysky::rules::{goods, save, Command, Good, Kind, World};
use libanysky::view::street::Street;

const ROAD: i32 = 34;

/// Rock from x = 8 to 52 with a depot at the left, one road to the shore at
/// the right and kitchens and houses along it. The yard is of level IV.
fn world(roads: i32) -> (World, u16) {
    let mut w = World::plain(3);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let i = index(x, y);
            w.fields[i].ground = if (8..52).contains(&x) && (20..46).contains(&y) { Ground::Rock } else { Ground::Sky };
            if w.fields[i].building == 0 { w.fields[i].top = Top::Free; }
        }
    }
    (w.crowns, w.stock, w.known) = (1_000_000, [900; goods::COUNT], (1 << TOPICS.len()) - 1);
    w.anywhere = true;
    let old: Vec<[i32; 2]> = w.all().filter(|(_, b)| b.kind == Kind::Depot).map(|(_, b)| [b.x, b.y]).collect();
    // The road passes south of the heart.
    let road = ROAD + 4;
    w.run(Command::Build { kind: Kind::Depot, x: 10, y: road - 2, turn: 0 }).unwrap();
    for [x, y] in old {
        w.run(Command::Clear { x, y }).unwrap();
    }
    for y in road..road + roads {
        for x in 10..52 {
            if w.field(x, y).building == 0 && !w.field(x, y).top.road() {
                w.run(Command::Road { x, y }).unwrap();
            }
        }
    }
    for x in [18, 24, 36, 42] {
        w.run(Command::Build { kind: Kind::Kitchen, x, y: road - 2, turn: 0 }).unwrap();
    }
    w.run(Command::Build { kind: Kind::Digger, x: 14, y: road + 4, turn: 0 }).unwrap();
    let n = w.field(14, road + 4).building - 1;
    (1..4).for_each(|_| w.run(Command::UpgradeDigger(n)).unwrap());
    (w, n)
}
fn pass(w: &mut World, ms: u64) {
    w.hands = [1000; 4];
    w.buildings.iter_mut().flatten().filter(|b| b.kind == Kind::Digger).for_each(|b| b.has[0] = 4);
    // The kitchens always want something, but leave the carts to a shed.
    let shed = w.count(Kind::TipperShed) > 0;
    w.buildings.iter_mut().flatten().filter(|b| b.kind == Kind::Kitchen).for_each(|b| { b.has = [if shed { 1000 } else { 0 }; 3]; b.done = [0; 3]; });
    w.advance(ms);
}
fn reclaim(w: &mut World) {
    w.run(Command::Reclaim { from: [52, 32], to: [59, 43], rise: 0 }).unwrap();
}
fn made(w: &World) -> usize {
    w.fields.iter().filter(|f| f.made).count()
}
/// Stock, carts, sheds, trucks, the site and what lies in finished land.
fn owned(w: &World) -> [i32; 3] {
    let mut all = MATERIAL.map(|g| w.stock[g as usize]);
    for (_, b) in w.all() {
        if b.kind == Kind::TipperShed {
            (0..3).for_each(|k| all[k] += i32::from(b.has[k]));
        }
        for (good, n) in b.carts.iter().filter_map(|c| c.load) {
            if let Some(k) = MATERIAL.iter().position(|g| *g == good) { all[k] += i32::from(n); }
        }
    }
    for d in &w.digs {
        let Task::Fill(f) = &d.task else { continue };
        (0..3).for_each(|k| all[k] += i32::from(f.delivered[k]) + f.trucks.iter().map(|t| i32::from(t.load[k])).sum::<i32>());
        all[0] += i32::from(f.spent.min(2));
    }
    let n = made(w) as i32;
    [all[0] + 2 * n, all[1], all[2] + n]
}
/// Fields in the middle of which a large truck is now.
fn truck_at(w: &World) -> Vec<(u16, u16)> {
    w.trucks().filter(|t| w.is_wide(t)).map(|t| {
        let ride = u64::from(*t.times.last().unwrap());
        let ms = if w.now < t.until { (w.now - t.since).min(ride) } else { ride.saturating_sub(w.now - t.until) };
        (t.route[t.times.partition_point(|m| u64::from(*m) <= ms) - 1], t.yard)
    }).collect()
}

struct Watched {
    made: usize,
    /// Half seconds that carts stood because of a truck, and how many turned.
    jams: usize,
    turns: usize,
    meals: u64,
    both: usize,
}
fn watch(w: &mut World, seconds: u64) -> Watched {
    let (mut jams, mut turns, mut both) = (0, 0, 0);
    let earlier = owned(w);
    let food = w.stock[Good::Algae as usize];
    let mut routes: Vec<(u64, usize)> = Vec::new();
    for k in 0..seconds * 4 {
        pass(w, 250);
        assert_eq!(owned(w), earlier, "after {k}");
        let trucks = truck_at(w);
        both += usize::from(trucks.iter().filter(|t| w.fields[usize::from(t.0)].top.road()).count() > 1);
        let mut now = Vec::new();
        for (_, b) in w.all().filter(|(_, b)| b.kind == Kind::Depot) {
            for c in b.carts.iter().filter(|c| c.trip != Trip::Idle) {
                now.push((c.since, c.route.len()));
                if c.waiting.is_some() {
                    jams += 1;
                    continue;
                }
                // Evenly along the unpaved road.
                let gone = w.now.saturating_sub(c.since + LOADING) / 250;
                if w.now >= c.since + LOADING && (gone as usize) < c.route.len() {
                    let at = c.route[gone as usize];
                    assert!(trucks.iter().all(|t| t.0 != at), "a cart under a truck at {k}: {:?}", (at % 64, at / 64));
                }
            }
        }
        turns += now.iter().filter(|n| routes.iter().any(|r| r.0 == n.0 && n.1 > r.1)).count();
        routes = now;
    }
    Watched { made: made(w), jams, turns, both, meals: (food - w.stock[Good::Algae as usize]).max(0) as u64 }
}

#[test]
fn a_second_road_ends_the_jam() {
    let all = [1, 2].map(|roads| {
        let (mut w, _) = world(roads);
        reclaim(&mut w);
        let seen = watch(&mut w, 120);
        println!("{roads} roads: {} fields, {} jams, {} turned, {} algae, {} both on the road", seen.made, seen.jams, seen.turns, seen.meals, seen.both);
        seen
    });
    assert!(all[0].jams > 0, "nobody had to wait on the only road");
    assert_eq!(all[0].both, 0, "two large trucks on one road");
    assert!(all[1].both > 0, "two roads carry two trucks");
    assert!(all[1].jams < all[0].jams, "the second road does not help");
    assert!(all[1].meals > all[0].meals && all[1].made >= all[0].made);
}

#[test]
fn a_game_saved_in_a_jam_goes_on_the_same() {
    let (mut w, _) = world(1);
    reclaim(&mut w);
    let mut jams = 0;
    for _ in 0..240 {
        pass(&mut w, 250);
        if !w.all().any(|(_, b)| b.carts.iter().any(|c| c.waiting.is_some())) { continue; }
        jams += 1;
        if jams % 8 != 1 { continue; }
        let bytes = save::write(&mut w);
        let mut a = save::read(&bytes).expect("readable");
        let mut b = save::read(&bytes).expect("readable");
        a.advance(60_000);
        for _ in 0..240 { b.advance(250); }
        assert!(save::write(&mut a) == save::write(&mut b));
        assert!(a.all().flat_map(|(_, b)| &b.carts).all(|c| c.since <= a.now));
    }
    assert!(jams > 0);
}

#[test]
fn carts_fill_the_shed_and_the_truck_loads_there() {
    let (mut w, _) = world(1);
    w.run(Command::Build { kind: Kind::TipperShed, x: 48, y: ROAD + 2, turn: 0 }).unwrap();
    let shed = w.field(48, ROAD + 2).building - 1;
    let start = owned(&w);
    pass(&mut w, 30_000);
    assert_eq!(w.building(shed).unwrap().has, [0; 3], "nothing to do yet");
    assert_eq!(trouble(&w, shed), Some(("Kein Auftrag im Gelände", None)));
    reclaim(&mut w);
    let mut trips = 0;
    let mut seen = 0;
    for _ in 0..1200 {
        pass(&mut w, 500);
        assert_eq!(owned(&w), start);
        for t in w.trucks() {
            // It never goes back to the depot.
            assert!(t.route.iter().all(|i| i32::from(*i) % SIDE >= 48), "{:?}", t.route);
            trips += usize::from(t.since != seen);
            seen = t.since;
        }
        let bytes = save::write(&mut w);
        let again = save::read(&bytes).expect("readable");
        assert_eq!((owned(&again), &again.digs), (start, &w.digs));
        if w.digs.is_empty() { break; }
    }
    assert!(trips > 3 && w.digs.is_empty(), "{trips} trips, {} fields", made(&w));
    // What is left over comes back with the shed.
    assert!(w.building(shed).unwrap().has != [0; 3]);
    w.run(Command::Clear { x: 48, y: ROAD + 2 }).unwrap();
    assert_eq!(owned(&w), start);
}

#[test]
fn calling_off_with_a_shed_loses_nothing() {
    let (mut w, n) = world(2);
    w.run(Command::Build { kind: Kind::TipperShed, x: 48, y: ROAD + 2, turn: 0 }).unwrap();
    let start = owned(&w);
    reclaim(&mut w);
    for k in 0..160 {
        pass(&mut w, 500);
        let mut again = save::read(&save::write(&mut w)).unwrap();
        let n = [n];
        if k % 2 == 0 {
            again.run(Command::DropDig(0)).unwrap();
        } else {
            let b = again.building(n[0]).unwrap();
            let (x, y) = (b.x, b.y);
            again.run(Command::Clear { x, y }).unwrap();
        }
        assert_eq!(owned(&again), start, "at {k}");
        again.advance(30_000);
        assert_eq!(owned(&again), start, "after {k}");
    }
}

#[test]
fn nobody_drives_through_a_large_truck_in_the_picture() {
    for roads in [1, 2] {
        let (mut w, _) = world(roads);
        let mut street = Street::default();
        street.step(&w, 3, 0.0);
        reclaim(&mut w);
        let mut road = 0;
        for _ in 0..3600 {
            pass(&mut w, 33);
            let before = street.caught;
            street.step(&w, 3, 0.0);
            // They come closer in the gate of the depot, and where a cart
            // turns between two trucks on a double road.
            if truck_at(&w).iter().all(|t| t.0 % 64 > 13) { road += street.caught - before; }
        }
        println!("{roads} roads: touched in {} of 3600 pictures, {road} on the road, {} lost", street.caught, street.lost);
        assert!(road <= 5 && street.caught <= 60 && street.lost == 0);
    }
}

#[test]
fn a_truck_does_not_wait_for_carts_that_never_come() {
    let (mut w, _) = world(1);
    w.run(Command::Build { kind: Kind::TipperShed, x: 48, y: ROAD + 2, turn: 0 }).unwrap();
    let shed = w.field(48, ROAD + 2).building - 1;
    // High ground takes more spoil than the shed has, and every cart is busy.
    w.run(Command::Reclaim { from: [52, 32], to: [59, 43], rise: 8 }).unwrap();
    let start = owned(&w);
    for (good, n) in MATERIAL.into_iter().zip([32, 3, 17]) { w.stock[good as usize] -= n; }
    w.buildings[usize::from(shed)].as_mut().unwrap().has = [32, 3, 17];
    w.hands = [1000; 4];
    for (_, b) in w.buildings.iter_mut().enumerate().filter_map(|(n, b)| Some((n, b.as_mut()?))) {
        if b.kind == Kind::Digger { b.has[0] = 4; }
        if b.kind == Kind::Depot { b.carts.clear(); }
    }
    for _ in 0..40 {
        w.advance(500);
        assert_eq!(owned(&w), start);
        if w.trucks().next().is_some() { return; }
    }
    panic!("the truck stands at a shed with {:?}", w.building(shed).unwrap().has);
}
