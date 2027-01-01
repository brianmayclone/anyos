//! The electric boiler: steam from current.

use libanysky::rules::goods;
use libanysky::rules::goals::trouble;
use libanysky::rules::island::{index, Ground, SIDE};
use libanysky::rules::kinds::Kind;
use libanysky::rules::research::TOPICS;
use libanysky::rules::{save, Command, World};

const SECOND: u64 = 1000;

/// Rock from edge to edge, everything known and paid.
fn rich() -> World {
    let mut w = World::plain(1);
    for x in 1..SIDE - 1 {
        for y in 1..SIDE - 1 {
            w.fields[index(x, y)].ground = Ground::Rock;
        }
    }
    w.known = (1 << TOPICS.len()) - 1;
    w.anywhere = true;
    w
}
fn build(w: &mut World, kind: Kind, x: i32, y: i32) -> u16 {
    w.crowns = 1_000_000;
    w.stock = [400; goods::COUNT];
    w.run(Command::Build { kind, x, y, turn: 0 }).unwrap_or_else(|e| panic!("{kind:?} at {x},{y}: {e:?}"));
    let n = w.field(x, y).building - 1;
    w.buildings[n as usize].as_mut().unwrap().has = [500, 500, 0];
    // Something changes, so everybody looks at what has arrived.
    w.run(Command::Road { x: 50, y: 50 }).unwrap();
    w.run(Command::Clear { x: 50, y: 50 }).unwrap();
    n
}
/// Mechanics and workers enough for all.
fn people(w: &mut World) {
    for k in 0..12 {
        let n = build(w, Kind::House, 2 + k * 3, 60);
        let b = w.buildings[n as usize].as_mut().unwrap();
        b.level = 1 + (k % 2) as u8;
        b.people = libanysky::rules::people::beds(b.level);
    }
}
/// Batteries, an electric boiler and pipes along the row below it.
fn plant(batteries: i32) -> (World, u16) {
    let mut w = rich();
    people(&mut w);
    let n = build(&mut w, Kind::ElectricBoiler, 4, 4);
    for k in 0..batteries {
        let b = build(&mut w, Kind::Battery, 6 + k * 2, 2);
        w.buildings[b as usize].as_mut().unwrap().charge = 6000;
    }
    for x in 4..24 {
        w.run(Command::Pipe { x, y: 6 }).unwrap();
        w.run(Command::Cable { x, y: 1 }).unwrap();
    }
    for y in 1..5 {
        w.run(Command::Cable { x: 3, y }).unwrap();
    }
    w.run(Command::Cable { x: 4, y: 1 }).ok();
    (w, n)
}
fn draft(w: &World, n: u16, power: bool) -> i32 {
    w.drafts(n)[usize::from(power)].unwrap().kw
}

#[test]
fn current_becomes_steam_without_briquettes() {
    let (mut w, n) = plant(2);
    let foundry = build(&mut w, Kind::Foundry, 10, 7);
    w.advance(SECOND);
    let net = w.net_of(n, false).unwrap();
    assert!((70..=80).contains(&net.supply), "{net:?}");
    assert_eq!(net.share, 1000);
    assert!(w.building(foundry).unwrap().runs());
    assert_eq!(draft(&w, n, true), -100);
    assert!((20..=30).contains(&draft(&w, n, false)));
    assert_eq!(trouble(&w, n), None);
    let water = w.building(n).unwrap().has[0];
    w.advance(17 * SECOND);
    assert_eq!(water - w.building(n).unwrap().has[0], 2);
}

#[test]
fn it_rests_while_nobody_needs_steam() {
    let (mut w, n) = plant(2);
    w.advance(20 * SECOND);
    assert_eq!((draft(&w, n, true), w.net_of(n, true).unwrap().demand), (0, 0));
    assert_eq!(trouble(&w, n), Some(("Niemand braucht Dampf", None)));
    // The same when the last machine is stopped in the middle of a round.
    let foundry = build(&mut w, Kind::Foundry, 10, 7);
    w.advance(3 * SECOND);
    assert_eq!(draft(&w, n, true), -100);
    w.run(Command::Clear { x: 10, y: 7 }).unwrap();
    assert!(w.building(foundry).is_none());
    assert_eq!((draft(&w, n, true), w.net_of(n, true).unwrap().demand), (0, 0));
}

#[test]
fn half_the_current_gives_half_the_steam() {
    let (mut w, n) = plant(1);
    build(&mut w, Kind::DustTrap, 14, 2);
    build(&mut w, Kind::Foundry, 10, 7);
    w.advance(SECOND);
    let share = i32::from(w.net_of(n, true).unwrap().share);
    assert!(share < 1000);
    let supply = w.net_of(n, false).unwrap().supply;
    assert!((supply + 5 - 80 * share / 1000).abs() <= 1, "{supply} at {share}");
}

#[test]
fn with_a_turbine_it_never_keeps_itself_going() {
    let (mut w, n) = plant(1);
    let turbine = build(&mut w, Kind::Turbine, 8, 7);
    let boiler = build(&mut w, Kind::Boiler, 12, 7);
    // From the turbine to the other cables.
    for y in 1..11 {
        w.run(Command::Cable { x: 2, y }).unwrap();
    }
    for x in 2..12 {
        w.run(Command::Cable { x, y: 10 }).ok();
        w.run(Command::Cable { x, y: 9 }).ok();
    }
    assert_eq!(w.net_of(n, true), w.net_of(turbine, true));
    let foundry = build(&mut w, Kind::Foundry, 16, 7);
    w.advance(30 * SECOND);
    assert!(w.building(foundry).unwrap().runs());
    assert!(w.building(turbine).unwrap().rate > 0);
    w.run(Command::Clear { x: 16, y: 7 }).unwrap();
    // The battery may be filled, then all is quiet.
    w.advance(20 * SECOND);
    assert_eq!((w.building(turbine).unwrap().rate, w.building(n).unwrap().rate), (0, 0));
    let left = w.building(boiler).unwrap().has;
    w.advance(120 * SECOND);
    assert_eq!(w.building(boiler).unwrap().has, left, "no briquettes for nobody");
}

#[test]
fn it_is_kept_in_saved_games() {
    let (mut w, n) = plant(2);
    build(&mut w, Kind::Foundry, 10, 7);
    w.advance(5 * SECOND);
    let bytes = save::write(&mut w);
    let mut back = save::read(&bytes).unwrap();
    assert_eq!(back.building(n).unwrap().kind, Kind::ElectricBoiler);
    w.advance(60 * SECOND);
    back.advance(60 * SECOND);
    let state = |w: &World| w.all().map(|(n, b)| (n, b.has, b.rate, b.charge, b.work.map(|k| (k.left, k.since, k.rate)))).collect::<Vec<_>>();
    assert_eq!(state(&w), state(&back));
    assert!(save::write(&mut w) == save::write(&mut back));
}
