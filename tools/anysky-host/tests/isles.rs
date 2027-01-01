//! Everything beyond the first island: stores, tractor, roller, drones, ships,
//! LOTSE and the way to the stars.

use libanysky::rules::goods::{self, Good};
use libanysky::rules::island::{index, Ground, SIDE};
use libanysky::rules::kinds::Kind;
use libanysky::rules::lotse::{Mode, Rule};
use libanysky::rules::research::{Topic, TOPICS};
use libanysky::rules::ships::Class;
use libanysky::rules::sites::Site;
use libanysky::rules::space::Mission;
use libanysky::rules::{save, Command, Refused, World};

const SECOND: u64 = 1000;
const MINUTE: u64 = 60 * SECOND;
const HOUR: u64 = 60 * MINUTE;

/// An island of rock from edge to edge, everything known and paid.
fn rich() -> World {
    let mut w = World::plain(1);
    for x in 1..SIDE - 1 {
        for y in 1..SIDE - 1 {
            w.fields[index(x, y)].ground = Ground::Rock;
        }
    }
    w.known = (1 << TOPICS.len()) - 1;
    w.anywhere = true;
    fill(&mut w);
    w
}
fn fill(w: &mut World) {
    w.crowns = 1_000_000;
    w.stock = [400; goods::COUNT];
}
fn build(w: &mut World, kind: Kind, x: i32, y: i32) -> u16 {
    fill(w);
    w.run(Command::Build { kind, x, y, turn: 0 }).unwrap_or_else(|e| panic!("{kind:?} at {x},{y}: {e:?}"));
    w.field(x, y).building - 1
}
fn lines(w: &mut World, from: i32, to: i32, y: i32) {
    for x in from..to {
        let _ = w.run(Command::Pipe { x, y });
        let _ = w.run(Command::Cable { x, y });
    }
}
/// Enough people of all levels, who never lack anything here.
fn people(w: &mut World, y: i32) {
    for level in 1..=4u8 {
        for k in 0..2 {
            let n = build(w, Kind::House, 2 + (i32::from(level) * 2 + k) * 3, y);
            let b = w.buildings[n as usize].as_mut().unwrap();
            (b.level, b.people) = (level, libanysky::rules::people::beds(level));
        }
    }
    w.run(Command::Road { x: 1, y: 1 }).unwrap();
    w.run(Command::Clear { x: 1, y: 1 }).unwrap();
}
/// Two isles with docks and a yard on the first one.
fn two() -> World {
    let mut w = rich();
    people(&mut w, 60);
    build(&mut w, Kind::Yard, 4, 4);
    build(&mut w, Kind::Boiler, 10, 4);
    build(&mut w, Kind::Boiler, 12, 4);
    lines(&mut w, 4, 16, 7);
    lines(&mut w, 8, 10, 5);
    for y in 5..8 {
        let _ = w.run(Command::Pipe { x: 9, y });
        let _ = w.run(Command::Pipe { x: 10, y: y + 1 });
    }
    for b in w.buildings.iter_mut().flatten().filter(|b| b.kind == Kind::Boiler) {
        b.has = [1000, 1000, 0];
    }
    w.advance(20 * SECOND);
    fill(&mut w);
    w.run(Command::Found(Site::Spring)).unwrap();
    w.advance(10 * MINUTE);
    assert_eq!(w.isle_at(Site::Spring), Some(1));
    w
}

#[test]
fn stores_carry_a_net_through_a_calm() {
    let mut w = rich();
    people(&mut w, 60);
    let store = build(&mut w, Kind::SteamTank, 4, 4);
    let boiler = build(&mut w, Kind::Boiler, 7, 4);
    let user = build(&mut w, Kind::Foundry, 10, 4);
    lines(&mut w, 4, 12, 6);
    w.buildings[boiler as usize].as_mut().unwrap().has = [500, 500, 0];
    w.buildings[user as usize].as_mut().unwrap().has = [500, 0, 0];
    w.run(Command::Road { x: 30, y: 30 }).unwrap();
    w.advance(3 * MINUTE);
    let full = w.building(store).unwrap().charge;
    assert_eq!(full, 8000);
    // The fire goes out, the foundry does not notice.
    w.buildings[boiler as usize].as_mut().unwrap().has = [0; 3];
    w.run(Command::Clear { x: 7, y: 4 }).unwrap();
    w.advance(MINUTE);
    let left = w.building(store).unwrap().charge;
    assert!(left < full && left > 0, "{left}");
    assert!(w.building(user).unwrap().rate > 900);
    w.advance(20 * MINUTE);
    assert_eq!((w.building(store).unwrap().charge, w.building(user).unwrap().rate), (0, 0));
}

#[test]
fn a_wheel_turns_only_at_the_stream() {
    let mut w = rich();
    people(&mut w, 60);
    assert_eq!(w.run(Command::Build { kind: Kind::WaterWheel, x: 10, y: 10, turn: 0 }), Err(Refused::Stream));
    for y in 5..20 {
        w.fields[index(12, y)].ground = Ground::Water;
    }
    assert_eq!(w.run(Command::Build { kind: Kind::Tank, x: 12, y: 10, turn: 0 }), Err(Refused::Wet));
    let wheel = build(&mut w, Kind::WaterWheel, 10, 10);
    build(&mut w, Kind::DustTrap, 6, 10);
    lines(&mut w, 6, 12, 12);
    w.advance(10 * SECOND);
    assert_eq!(w.net_of(wheel, true).unwrap().supply, 50);
}

#[test]
fn a_field_needs_a_tractor_with_fuel() {
    let mut w = rich();
    people(&mut w, 60);
    let yard = build(&mut w, Kind::TractorYard, 20, 20);
    let acre = build(&mut w, Kind::Acre, 25, 20);
    let far = build(&mut w, Kind::Acre, 45, 20);
    for n in [acre, far] {
        w.buildings[n as usize].as_mut().unwrap().has = [500, 0, 0];
    }
    w.advance(MINUTE);
    assert_eq!(w.building(acre).unwrap().done[0], 0, "no fuel");
    w.buildings[yard as usize].as_mut().unwrap().has = [100, 0, 0];
    w.run(Command::Road { x: 30, y: 30 }).unwrap();
    w.advance(5 * MINUTE);
    assert!(w.building(acre).unwrap().done[0] >= 9);
    assert_eq!(w.building(far).unwrap().done[0], 0, "too far away");
}

#[test]
fn the_roller_makes_every_road_flat() {
    let mut w = rich();
    people(&mut w, 60);
    let y = SIDE / 2 + 2;
    build(&mut w, Kind::Paver, SIDE / 2 - 5, y + 1);
    w.advance(30 * MINUTE);
    let roads = w.fields.iter().filter(|f| f.top.road());
    assert!(roads.clone().count() >= 9 && roads.clone().all(|f| f.paved));
    let scrap = w.made[Good::Scrap as usize];
    assert_eq!(scrap, 0);
}

#[test]
fn drones_need_no_road_and_land_in_a_storm() {
    let mut w = rich();
    people(&mut w, 60);
    let tower = build(&mut w, Kind::Drones, 40, 10);
    let tank = build(&mut w, Kind::Tank, 45, 12);
    let boiler = build(&mut w, Kind::Boiler, 34, 10);
    build(&mut w, Kind::Turbine, 37, 10);
    w.buildings[boiler as usize].as_mut().unwrap().has = [5000, 5000, 0];
    lines(&mut w, 34, 42, 12);
    w.known &= !(1 << Topic::Shield as u32);
    while w.storm < 2 {
        w.advance(5 * SECOND);
    }
    assert!(!w.flies(tower));
    while w.storm > 0 {
        w.advance(5 * SECOND);
    }
    w.stock[Good::Algae as usize] = 0;
    w.advance(3 * MINUTE);
    assert!(w.flies(tower), "{:?}", w.net_of(tower, true));
    assert!(w.way_to_depot(tank).is_some() && w.made[Good::Algae as usize] > 0);
    assert!(w.stock[Good::Algae as usize] > 0);
}

#[test]
fn a_ship_carries_its_list_there_and_back() {
    let mut w = two();
    assert_eq!(w.run(Command::Ship { class: Class::Ferry, to: 1 }), Err(Refused::NoPad));
    w.run(Command::Ship { class: Class::Freighter, to: 1 }).unwrap();
    w.run(Command::Cargo { ship: 0, good: Good::Radio, way: 1 }).unwrap();
    w.isles[1].stock[Good::Herb as usize] = 100;
    w.run(Command::Cargo { ship: 0, good: Good::Herb, way: 2 }).unwrap();
    fill(&mut w);
    w.stock[Good::Herb as usize] = 0;
    w.advance(12 * MINUTE);
    assert!(w.stock_of(1)[Good::Radio as usize] > 0, "nothing arrived");
    assert!(w.stock[Good::Herb as usize] > 0, "nothing came back");
    let ship = w.ship(0).unwrap();
    assert!(ship.trips >= 2 && ship.count() <= ship.space());
    // Everything is given back when it is sold.
    let before = w.crowns;
    w.run(Command::SellShip { ship: 0 }).unwrap();
    assert_eq!(w.crowns, before + 1800);
}

#[test]
fn two_isles_in_pieces_are_the_same_as_at_once() {
    let make = || {
        let mut w = two();
        w.run(Command::Ship { class: Class::Courier, to: 1 }).unwrap();
        w.run(Command::Cargo { ship: 0, good: Good::Cloth, way: 1 }).unwrap();
        w
    };
    let (mut a, mut b) = (make(), make());
    a.advance(3 * HOUR);
    let mut rest = 3 * HOUR;
    let mut step = 1;
    while rest > 0 {
        let t = step.min(rest);
        b.advance(t);
        // Looking at another isle changes nothing.
        b.visit((step % 2) as u8);
        rest -= t;
        step = step * 7 % 100_003 + 1;
    }
    b.visit(0);
    assert_eq!(save::write(&mut a), save::write(&mut b));
    let bytes = save::write(&mut a);
    let mut c = save::read(&bytes).expect("readable");
    c.advance(HOUR);
    a.advance(HOUR);
    assert_eq!(save::write(&mut a), save::write(&mut c));
}

#[test]
fn damaged_files_with_isles_never_crash() {
    let mut w = two();
    w.run(Command::Ship { class: Class::Liner, to: 1 }).unwrap();
    w.run(Command::Rule { n: 0, rule: Some(Rule::default()) }).unwrap();
    let good = save::write(&mut w);
    assert!(save::read(&good).is_some());
    let mut h = 7u32;
    for _ in 0..3000 {
        h = libanysky::math::hash(h);
        let mut bad = good.clone();
        let at = 8 + h as usize % (bad.len() - 12);
        bad[at] ^= 1 << (h >> 29);
        let n = bad.len() - 4;
        let s = bad[..n].iter().fold(0x811C_9DC5u32, |h, b| (h ^ u32::from(*b)).wrapping_mul(0x0100_0193));
        bad[n..].copy_from_slice(&s.to_le_bytes());
        if let Some(mut w) = save::read(&bad) {
            w.advance(MINUTE);
        }
    }
}

#[test]
fn lotse_works_a_day_without_ruining_anybody() {
    let mut w = two();
    let c = build(&mut w, Kind::Computer, 20, 4);
    build(&mut w, Kind::Computer, 24, 4);
    build(&mut w, Kind::Computer, 28, 4);
    build(&mut w, Kind::Dock, 40, 4);
    build(&mut w, Kind::Lab, 44, 4);
    for k in 0..4 {
        build(&mut w, Kind::Turbine, 20 + 3 * k, 8);
        let b = build(&mut w, Kind::Boiler, 20 + 3 * k, 11);
        w.buildings[b as usize].as_mut().unwrap().has = [60_000, 60_000, 0];
        let b = build(&mut w, Kind::Boiler, 32 + 3 * k, 11);
        w.buildings[b as usize].as_mut().unwrap().has = [60_000, 60_000, 0];
    }
    for y in [6, 7, 10] {
        lines(&mut w, 18, 46, y);
    }
    w.known &= !(1 << Topic::Synths as u32);
    w.advance(MINUTE);
    assert!(w.building(c).unwrap().rate > 0, "{:?}", w.thinking());
    for task in 0..3 {
        w.run(Command::Allow { task, mode: Mode::Act }).unwrap();
    }
    w.run(Command::Allow { task: 5, mode: Mode::Ask }).unwrap();
    assert!(w.awake(), "{:?}", w.thinking());
    fill(&mut w);
    w.advance(5 * MINUTE);
    assert!(w.lotse.wishes.iter().any(|w| w.task == 5), "no proposal for the lab");
    let n = w.lotse.wishes.iter().position(|w| w.task == 5).unwrap() as u8;
    w.run(Command::Answer { wish: n, yes: true }).unwrap();
    assert!(w.studying.is_some());
    w.advance(24 * HOUR);
    assert!(w.crowns > 0 && w.stock.iter().all(|n| *n >= 0));
    assert!(w.lotse.deeds > 1);
}

#[test]
fn a_rule_stops_and_starts_machines() {
    let mut w = rich();
    w.known |= 1 << Topic::Lotse as u32;
    people(&mut w, 60);
    let tank = build(&mut w, Kind::Tank, 50, 50);
    // Without a computer nobody follows it.
    w.run(Command::Rule { n: 0, rule: Some(Rule { good: Good::Water, above: false, level: 50, kind: Kind::Tank, on: false }) }).unwrap();
    w.stock[Good::Water as usize] = 0;
    w.advance(MINUTE);
    assert!(w.building(tank).unwrap().on);
    build(&mut w, Kind::Computer, 20, 4);
    build(&mut w, Kind::Solar, 24, 4);
    build(&mut w, Kind::Battery, 26, 4);
    lines(&mut w, 20, 28, 6);
    w.stock[Good::Water as usize] = 0;
    w.advance(MINUTE);
    assert!(w.awake(), "{:?}", w.thinking());
    assert!(!w.building(tank).unwrap().on);
    w.stock[Good::Water as usize] = 100;
    w.advance(20 * SECOND);
    assert!(w.building(tank).unwrap().on);
}

fn fusion_with_load(w: &mut World) -> u16 {
    // LOTSE's own cores control the chamber even when the grid goes dark.
    w.lotse.own = 10;
    let chamber = build(w, Kind::Fusion, 34, 4);
    w.buildings[chamber as usize].as_mut().unwrap().has = [400, 400, 0];
    build(w, Kind::Drones, 40, 6);
    lines(w, 34, 42, 8);
    chamber
}

#[test]
fn fusion_needs_a_full_overhaul_after_an_emergency_stop() {
    let mut w = rich();
    people(&mut w, 60);
    let chamber = fusion_with_load(&mut w);
    let switch = Command::Switch { building: chamber };

    // Ordinary wear to 40 % must not look like a patched emergency stop.
    w.advance((20 + 60) * MINUTE);
    assert_eq!(w.condition(chamber), 40);
    w.run(switch).unwrap();
    w.run(switch).unwrap();
    w.advance(15 * MINUTE);
    assert_eq!(w.condition(chamber), 25);
    assert!(w.building(chamber).unwrap().runs());
    assert!(w.net_of(chamber, true).unwrap().supply > 0);
    assert_eq!(w.thinking().1, 10);

    w.advance(MINUTE);
    assert_eq!(w.condition(chamber), 24);
    assert!(!w.building(chamber).unwrap().on);
    assert!(!w.building(chamber).unwrap().runs());
    assert_eq!(w.net_of(chamber, true).unwrap().supply, 0);
    assert_eq!(w.thinking().1, 0);
    assert_eq!(w.run(switch), Err(Refused::FusionRevision));

    w.repair_action(chamber, 2).unwrap();
    w.advance(2 * MINUTE);
    assert_eq!(w.condition(chamber), 40);
    let mut w = save::read(&save::write(&mut w)).unwrap();
    assert!(w.fusion_locked(chamber));
    assert_eq!(w.run(switch), Err(Refused::FusionRevision));
    assert_eq!(w.net_of(chamber, true).unwrap().supply, 0);

    w.repair_action(chamber, 1).unwrap();
    let (_, travel, _) = w.repair_status(chamber).unwrap();
    w.advance(travel * SECOND);
    let (_, work, _) = w.repair_status(chamber).unwrap();
    w.advance(work * SECOND - 1);
    assert_eq!(w.run(switch), Err(Refused::FusionRevision));
    w.advance(1);
    assert_eq!(w.condition(chamber), 100);
    assert!(!w.fusion_locked(chamber));
    w.run(switch).unwrap();
    assert!(w.building(chamber).unwrap().runs());
    assert!(w.net_of(chamber, true).unwrap().supply > 0);
}

#[test]
fn a_legacy_save_stops_a_worn_fusion_chamber_before_the_first_tick() {
    let mut w = rich();
    people(&mut w, 60);
    let chamber = fusion_with_load(&mut w);
    w.advance(20 * MINUTE);
    assert!(w.building(chamber).unwrap().runs());

    // Old saves could have an active chamber at 24 % without a shutdown flag.
    let mut wear = vec![0; 9];
    wear.extend(1u16.to_le_bytes());
    wear.extend(chamber.to_le_bytes());
    wear.push(24);
    wear.extend(0u32.to_le_bytes());
    wear.extend(w.now.to_le_bytes());
    wear.extend(w.now.to_le_bytes());
    wear.extend([0; 4]);
    w.maintenance = libanysky::rules::maintenance::decode(&wear).unwrap();
    let mut w = save::read(&save::write(&mut w)).unwrap();
    assert_eq!(w.condition(chamber), 24);
    assert!(!w.building(chamber).unwrap().on);
    assert!(w.fusion_locked(chamber));
    assert_eq!(w.net_of(chamber, true).unwrap().supply, 0);
    assert_eq!(w.thinking().1, 0);
    assert_eq!(w.run(Command::Switch { building: chamber }), Err(Refused::FusionRevision));
}

#[test]
fn a_crane_cannot_bypass_a_fusion_overhaul() {
    let mut w = two();
    w.run(Command::Ship { class: Class::Crane, to: 1 }).unwrap();
    let chamber = fusion_with_load(&mut w);
    w.advance(96 * MINUTE);
    assert!(w.fusion_locked(chamber));
    w.repair_action(chamber, 2).unwrap();
    w.advance(2 * MINUTE);
    assert_eq!(w.condition(chamber), 40);

    w.run(Command::Hoist { ship: 0, building: chamber }).unwrap();
    let mut w = save::read(&save::write(&mut w)).unwrap();
    w.advance(5 * MINUTE);
    w.visit(1);
    let (x, y) = (0..SIDE * SIDE).map(|i| (i % SIDE, i / SIDE))
        .find(|(x, y)| w.can_build(Kind::Fusion, *x, *y, 0).is_ok()).unwrap();
    w.run(Command::SetDown { ship: 0, x, y, turn: 0 }).unwrap();
    let moved = w.field(x, y).building - 1;
    assert_eq!(w.condition(moved), 40);
    assert!(!w.building(moved).unwrap().on);
    assert!(w.fusion_locked(moved));
    assert_eq!(w.run(Command::Switch { building: moved }), Err(Refused::FusionRevision));
}

/// From the yard to the ship that goes far away, with everything paid.
#[test]
fn the_way_to_the_stars_is_open() {
    let mut w = two();
    w.run(Command::Found(Site::Launch)).unwrap();
    assert_eq!(w.run(Command::Launch(Mission::Satellite)), Err(Refused::NoPad));
    w.advance(10 * MINUTE);
    let launch = w.isle_at(Site::Launch).unwrap();
    w.visit(launch);
    w.anywhere = true;
    for x in 1..SIDE - 1 {
        for y in 1..SIDE - 1 {
            if w.field(x, y).ground == Ground::Sky && !(SIDE / 2 + 10..).contains(&x) {
                w.fields[index(x, y)].ground = Ground::Rock;
            }
        }
    }
    people(&mut w, 60);
    let pad = build(&mut w, Kind::Pad, 10, 10);
    build(&mut w, Kind::Fusion, 15, 10);
    for k in 0..3 {
        build(&mut w, Kind::Solar, 10 + 2 * k, 16);
        build(&mut w, Kind::Wind, 16 + 2 * k, 16);
    }
    lines(&mut w, 8, 24, 15);
    lines(&mut w, 8, 24, 18);
    for y in 11..19 {
        let _ = w.run(Command::Cable { x: 9, y });
    }
    // Whatever the hour, there is a little sun or wind.
    for _ in 0..500 {
        if w.building(pad).unwrap().rate == 0 {
            w.advance(5 * SECOND);
        }
    }
    assert!(w.building(pad).unwrap().rate > 0, "{:?}", w.net_of(pad, true));
    fill(&mut w);
    w.run(Command::Launch(Mission::Satellite)).unwrap();
    fill(&mut w);
    w.run(Command::Launch(Mission::Station)).unwrap();
    w.advance(6 * MINUTE);
    assert!(w.flew(Mission::Satellite) && w.flew(Mission::Station));
    let orbit = w.isle_at(Site::Orbit).expect("the station");
    fill(&mut w);
    w.run(Command::Ship { class: Class::Ferry, to: orbit }).unwrap();
    w.run(Command::Cargo { ship: 0, good: Good::Hull, way: 1 }).unwrap();
    w.advance(6 * MINUTE);
    assert!(w.stock_of(orbit)[Good::Hull as usize] > 0);
    // Nobody sent fuel up there, and still it came back.
    assert_eq!(w.stock_of(orbit)[Good::Fuel as usize], 0);
    assert!(w.ship(0).unwrap().trips >= 2);
    // With nothing to carry it stays and burns nothing.
    w.stock[Good::Hull as usize] = 0;
    w.advance(3 * MINUTE);
    let fuel = w.stock[Good::Fuel as usize];
    w.advance(6 * MINUTE);
    assert_eq!(w.stock[Good::Fuel as usize], fuel);
    w.visit(orbit);
    assert_eq!(w.storm_at(w.now), 0);
    fill(&mut w);
    assert_eq!(w.run(Command::Build { kind: Kind::House, x: 30, y: 30, turn: 0 }), Err(Refused::NoAir));
    w.run(Command::Launch(Mission::Farship)).unwrap();
    w.advance(11 * MINUTE);
    assert!((1..=3).contains(&w.ending));
}
