//! Research unlocks a design. Each drone keeps its own installed parts.
use libanysky::rules::carts::{Trip, LOADING};
use libanysky::rules::island::{index, Ground, SIDE};
use libanysky::rules::research::{Topic, TOPICS};
use libanysky::rules::sites::Site;
use libanysky::rules::space::Mission;
use libanysky::rules::time::Event;
use libanysky::rules::{goods, save, Command, Good, Kind, Refused, World};

const STAGES: [Topic; 4] = [Topic::Drones, Topic::DroneLift, Topic::DroneRotor, Topic::DroneNav];

fn workshop() -> World {
    let mut w = World::plain(1);
    w.anywhere = true;
    w.crowns = 1_000_000;
    w.stock = [200; goods::COUNT];
    w.known = (1 << TOPICS.len()) - 1;
    for x in 1..SIDE - 1 {
        for y in 1..SIDE - 1 {
            w.fields[index(x, y)].ground = Ground::Rock;
        }
    }
    w
}

fn build(w: &mut World, kind: Kind, x: i32, y: i32) -> u16 {
    w.run(Command::Build { kind, x, y, turn: 0 }).unwrap();
    w.field(x, y).building - 1
}

fn reload(w: &mut World) -> World {
    save::read(&save::write(w)).expect("drone save must load")
}

#[test]
fn the_lab_unlocks_one_design_at_a_time_even_across_saves() {
    let mut w = workshop();
    build(&mut w, Kind::Lab, 4, 4);
    w.known = 1 << Topic::Signals as u32;
    assert_eq!(w.drone_level(), 0);
    for (i, topic) in STAGES.into_iter().enumerate() {
        if let Some(&later) = STAGES.get(i + 1) {
            assert_eq!(w.run(Command::Study(later)), Err(Refused::Unknown));
        }
        w.run(Command::Study(topic)).unwrap();
        let (_, _, until) = w.studying.unwrap();
        w = reload(&mut w);
        w.advance(until - w.now - 1);
        assert_eq!(w.drone_level(), i as u8);
        w.advance(1);
        w = reload(&mut w);
        assert_eq!(w.drone_level(), i as u8 + 1);
        assert_eq!(w.drone_capacity(), [4, 6, 8, 10][i]);
        assert_eq!(w.drone_glide(), [110, 100, 85, 70][i]);
        assert_eq!(w.range(), [9, 10, 12, 14][i]);
        assert_eq!(w.leap(), [48, 54, 63, 75][i]);
    }
    w.flown[Mission::Satellite as usize] = 1;
    assert_eq!((w.range(), w.leap()), (19, 102));
}

#[test]
fn each_slot_pays_for_its_own_parts_and_keeps_them_after_loading() {
    let mut w = workshop();
    let tower = build(&mut w, Kind::Drones, 40, 10);
    let upgrade = Command::UpgradeDrone { building: tower, slot: 2 };
    let known = w.known;
    w.known &= !(1 << Topic::DroneLift as u32);
    let before = w.stock;
    let money = w.crowns;
    assert_eq!(w.run(upgrade), Err(Refused::Unknown));
    assert_eq!(w.stock, before);
    w.known = known;
    w.stock[Good::Brass as usize] = 5;
    let short = w.stock;
    assert_eq!(w.run(upgrade), Err(Refused::Missing(Good::Brass)));
    assert_eq!(w.stock, short);
    assert_eq!(w.crowns, money);
    w.stock = before;
    for (i, (cost, a, amount, b, units)) in [
        (180, Good::Gear, 4, Good::Brass, 6),
        (360, Good::Tube, 4, Good::Tool, 4),
        (650, Good::Radio, 2, Good::Alloy, 6),
    ]
    .into_iter()
    .enumerate()
    {
        let mut expected = w.stock;
        expected[a as usize] -= amount;
        expected[b as usize] -= units;
        let crowns = w.crowns;
        w.run(upgrade).unwrap();
        assert_eq!(w.crowns, crowns - cost);
        assert_eq!(w.stock, expected);
        w = reload(&mut w);
        let carts = &w.building(tower).unwrap().carts;
        assert_eq!(carts.iter().map(|c| c.drone_level).collect::<Vec<_>>(), [1, 1, i as u8 + 2, 1]);
        assert!(carts.iter().all(|c| !c.refit));
    }
    let stock = w.stock;
    assert!(w.run(upgrade).is_err());
    assert!(w.run(Command::UpgradeDrone { building: tower, slot: 4 }).is_err());
    assert_eq!(w.stock, stock);
}

/// Give the tower full power for the first dispatch, before the next weather tick.
fn dispatch(w: &mut World, tower: u16) {
    w.buildings[tower as usize].as_mut().unwrap().rate = 1000;
    w.storm = 0;
    w.advance(0);
}

#[test]
fn a_refit_order_survives_a_save_and_waits_for_the_loaded_return() {
    let mut w = workshop();
    let tower = build(&mut w, Kind::Drones, 40, 10);
    let source = build(&mut w, Kind::Condenser, 48, 10);
    w.stock[Good::Water as usize] = 0;
    w.buildings[source as usize].as_mut().unwrap().done[0] = 8;
    dispatch(&mut w, tower);
    let launch = w.building(tower).unwrap().carts[0].clone();
    assert_eq!(launch.trip, Trip::Out);
    assert_eq!(launch.until - launch.since, LOADING + 8 * 110);
    let upgrade = Command::UpgradeDrone { building: tower, slot: 0 };
    w.run(upgrade).unwrap();
    let paid = (w.stock, w.crowns);
    assert_eq!(w.run(upgrade), Err(Refused::Busy));
    assert_eq!((w.stock, w.crowns), paid);
    w = reload(&mut w);
    w.advance(launch.until - w.now);
    let back = &w.building(tower).unwrap().carts[0];
    assert_eq!(back.trip, Trip::Back);
    assert_eq!(back.load, Some((Good::Water, 4)));
    assert_eq!(back.until - back.since, LOADING + 8 * 110);
    assert!(back.refit);
    assert_eq!(back.drone_level, 1);
    let landing = back.until;
    w.advance(landing - w.now);
    let landed = &w.building(tower).unwrap().carts[0];
    assert_eq!(landed.drone_level, 2);
    assert!(!landed.refit);
    assert_eq!(w.stock[Good::Water as usize], 4);
}

#[test]
fn the_longest_local_route_is_reserved_for_the_upgraded_drone() {
    let mut w = workshop();
    let tower = build(&mut w, Kind::Drones, 40, 10);
    let source = build(&mut w, Kind::Condenser, 54, 10);
    let upgrade = Command::UpgradeDrone { building: tower, slot: 0 };
    for _ in 0..3 {
        w.run(upgrade).unwrap();
    }
    w.stock[Good::Water as usize] = 0;
    w.buildings[source as usize].as_mut().unwrap().done[0] = 8;
    dispatch(&mut w, tower);
    let first = &w.building(tower).unwrap().carts[0];
    assert_eq!((first.trip, first.other), (Trip::Out, source));
    assert_eq!(first.until - first.since, LOADING + 14 * 70);
    w.advance(LOADING + 14 * 70);
    let carts = &w.building(tower).unwrap().carts;
    assert_eq!(carts[0].load, Some((Good::Water, 8)));
    assert!(carts[1..].iter().all(|c| c.trip == Trip::Idle));
}

#[test]
fn mixed_fleets_carry_different_loads_on_the_same_relay() {
    mixed_route(Site::Spring, 28);
    mixed_route(Site::Launch, 18);
}

fn mixed_route(site: Site, delivered: i32) {
    let mut w = workshop();
    w.calendar.push(w.now, 0, Event::Settle(site as u8));
    w.advance(0);
    w.visit(1);
    w.stock = [200; goods::COUNT];
    let (x, y) = (0..SIDE * SIDE)
        .map(|i| (i % SIDE, i / SIDE))
        .find(|&(x, y)| w.can_build(Kind::Drones, x, y, 0).is_ok())
        .unwrap();
    build(&mut w, Kind::Drones, x, y);
    w.stock[Good::Gear as usize] = 0;
    w.visit(0);
    let tower = build(&mut w, Kind::Drones, 40, 10);
    for slot in 1..4 {
        for _ in 0..slot {
            w.run(Command::UpgradeDrone { building: tower, slot }).unwrap();
        }
    }
    w.run(Command::Relay {
        building: tower,
        order: Some((1, Good::Gear)),
    })
    .unwrap();
    let available = w.stock[Good::Gear as usize];
    dispatch(&mut w, tower);
    w.advance(600);
    let carts = &w.building(tower).unwrap().carts;
    let distance = Site::Home.far(site);
    for (i, cart) in carts.iter().enumerate() {
        if site == Site::Launch && i < 2 {
            assert_eq!(cart.trip, Trip::Idle);
            assert!(cart.load.is_none());
            continue;
        }
        assert_eq!(cart.load, Some((Good::Gear, [4, 6, 8, 10][i])));
        assert_eq!(cart.until - cart.since, LOADING + distance * [700, 640, 540, 450][i]);
    }
    assert_eq!(w.stock[Good::Gear as usize], available - delivered);
    let arrived = carts.iter().map(|cart| cart.until).max().unwrap();
    w.run(Command::Relay {
        building: tower,
        order: None,
    })
    .unwrap();
    w.advance(arrived - w.now);
    assert_eq!(w.stock_of(1)[Good::Gear as usize], delivered);
}

#[test]
fn clearing_a_tower_returns_all_installed_stages() {
    let mut w = workshop();
    let before = (w.stock, w.crowns);
    let tower = build(&mut w, Kind::Drones, 40, 10);
    for slot in 0..4 {
        for _ in 0..3 {
            w.run(Command::UpgradeDrone { building: tower, slot }).unwrap();
        }
    }
    assert_eq!(w.demolition_value(tower).unwrap().0, before.1 - w.crowns);
    w.run(Command::Clear { x: 40, y: 10 }).unwrap();
    assert_eq!((w.stock, w.crowns), before);
}
