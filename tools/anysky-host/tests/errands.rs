//! Ships with errands of their own, drones between isles, the omnibus and the
//! warmth of computers.

use libanysky::rules::goods::{self, Good};
use libanysky::rules::island::{index, Ground, SIDE};
use libanysky::rules::kinds::Kind;
use libanysky::rules::research::{Topic, TOPICS};
use libanysky::rules::ships::Class;
use libanysky::rules::sites::Site;
use libanysky::rules::{save, Command, Refused, World};

const SECOND: u64 = 1000;
const MINUTE: u64 = 60 * SECOND;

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


fn quays(w: &mut World) {
    w.visit(1);
    let dock = w.count(Kind::Dock);
    assert_eq!(dock, 1);
    w.visit(0);
}
fn same_after_saving(w: &mut World) {
    let bytes = save::write(w);
    let mut other = save::read(&bytes).expect("a saved world");
    assert_eq!(save::write(&mut other), bytes);
    other.anywhere = w.anywhere;
    w.advance(5 * MINUTE);
    other.advance(5 * MINUTE);
    assert_eq!(save::write(&mut other), save::write(w), "another life after loading");
}

#[test]
fn a_crane_ship_moves_a_house_with_everybody_inside() {
    let mut w = two();
    quays(&mut w);
    let house = w.all().find(|(_, b)| b.kind == Kind::House && b.level == 3).unwrap().0;
    assert_eq!(w.run(Command::Hoist { ship: 0, building: house }), Err(Refused::NoCrane));
    w.run(Command::Ship { class: Class::Crane, to: 1 }).unwrap();
    assert_eq!(w.run(Command::Hoist { ship: 0, building: house }), Err(Refused::NoCrane), "still on the slip");
    w.advance(3 * MINUTE);
    fill(&mut w);
    let heart = w.all().find(|(_, b)| b.kind == Kind::Heart).unwrap().0;
    assert_eq!(w.run(Command::Hoist { ship: 0, building: heart }), Err(Refused::Fixed));
    let school = build(&mut w, Kind::School, 20, 55);
    w.birth(house);
    assert_eq!(w.building(house).unwrap().education.school, Some(school));
    w.buildings[house as usize].as_mut().unwrap().education.lessons = 1;
    let (count, people) = (w.count(Kind::House), w.building(house).unwrap().people);
    w.run(Command::Hoist { ship: 0, building: house }).unwrap();
    assert_eq!(w.count(Kind::House), count - 1);
    assert_eq!(w.run(Command::SetDown { ship: 0, x: 2, y: 2, turn: 0 }), Err(Refused::NoCrane), "it is on its way");
    same_after_saving(&mut w);
    w.advance(5 * MINUTE);
    w.visit(1);
    assert_eq!(w.crane_here(true), Some(0));
    let (sx, sy) = (0..SIDE * SIDE).map(|i| (i % SIDE, i / SIDE)).find(|(x, y)| w.can_build(Kind::School, *x, *y, 0).is_ok()).unwrap();
    let local = build(&mut w, Kind::School, sx, sy);
    let crowns = w.crowns;
    let (x, y) = (0..SIDE * SIDE).map(|i| (i % SIDE, i / SIDE)).find(|(x, y)| (sx - x).abs() <= 8 && (sy - y).abs() <= 8 && w.can_build(Kind::House, *x, *y, 0).is_ok()).unwrap();
    w.run(Command::SetDown { ship: 0, x, y, turn: 0 }).unwrap();
    assert_eq!(w.crowns, crowns);
    let b = w.building(w.field(x, y).building - 1).unwrap();
    assert_eq!((b.kind, b.level, b.people), (Kind::House, 3, people));
    assert_eq!((b.education.children, b.education.lessons, b.education.school), (2, 1, Some(local)));
    // Empty it flies home.
    w.run(Command::Send { ship: 0 }).unwrap();
    w.advance(10 * MINUTE);
    w.visit(0);
    assert_eq!(w.crane_here(false), Some(0));
}

#[test]
fn the_crane_carries_a_machine_and_its_plan_between_isles() {
    let mut w = two();
    let design = libanysky::rules::bench::Design { boiler: 1, ..Default::default() };
    build(&mut w, Kind::Makerspace, 36, 40);
    let plan = w.design("Dampfkäfer", design).unwrap();
    w.run(Command::Ship { class: Class::Crane, to: 1 }).unwrap();
    w.advance(3 * MINUTE);
    fill(&mut w);
    w.run(Command::BuildPlan { plan, x: 40, y: 40, turn: 0 }).unwrap();
    let building = w.field(40, 40).building - 1;
    w.run(Command::Hoist { ship: 0, building }).unwrap();
    let mut w = save::read(&save::write(&mut w)).unwrap();
    assert_eq!(w.replace_plan(plan, "Umbau", Default::default()), Err(Refused::PlanUsed));
    w.advance(5 * MINUTE);
    w.visit(1);
    assert_eq!(w.ship(0).unwrap().kit.unwrap().plan, Some(plan));
    let (x, y) = (0..SIDE * SIDE).map(|i| (i % SIDE, i / SIDE)).find(|(x, y)| w.can_build(design.kind, *x, *y, 0).is_ok()).unwrap();
    w.run(Command::SetDown { ship: 0, x, y, turn: 0 }).unwrap();
    let mut w = save::read(&save::write(&mut w)).unwrap();
    let b = w.building(w.field(x, y).building - 1).unwrap();
    assert_eq!(w.design_of(b), Some(design));
    w.visit(0);
    assert_eq!(w.replace_plan(plan, "Umbau", Default::default()), Err(Refused::PlanUsed));
    assert_eq!(w.plans[plan as usize].name, "Dampfkäfer");
}

#[test]
fn a_crane_moves_the_refitted_excavator_and_its_full_purchase_value() {
    let mut w = two();
    w.run(Command::Ship { class: Class::Crane, to: 1 }).unwrap();
    w.advance(3 * MINUTE);
    let yard = build(&mut w, Kind::Digger, 40, 40);
    for _ in 1..4 {
        w.run(Command::UpgradeDigger(yard)).unwrap();
    }
    let paid = (1_000_000 - w.crowns, w.stock.map(|left| 400 - left));
    w.run(Command::Hoist { ship: 0, building: yard }).unwrap();
    let mut w = save::read(&save::write(&mut w)).unwrap();
    let kit = w.ship(0).unwrap().kit.unwrap();
    assert_eq!(kit.level, 4);
    let (crowns, goods) = kit.value(&w);
    let mut parts = [0; goods::COUNT];
    for (g, n) in goods {
        parts[g as usize] += i32::from(n);
    }
    assert_eq!((crowns, parts), paid);
    w.advance(5 * MINUTE);
    w.visit(1);
    let (x, y) = (0..SIDE * SIDE).map(|i| (i % SIDE, i / SIDE))
        .find(|&(x, y)| w.can_build(Kind::Digger, x, y, 0).is_ok()).unwrap();
    w.run(Command::SetDown { ship: 0, x, y, turn: 0 }).unwrap();
    assert_eq!(w.building(w.field(x, y).building - 1).unwrap().level, 4);
}

#[test]
fn an_old_crane_ship_gives_back_what_hangs_below() {
    let mut w = two();
    w.run(Command::Ship { class: Class::Crane, to: 1 }).unwrap();
    w.advance(3 * MINUTE);
    let lab = build(&mut w, Kind::Lab, 40, 40);
    fill(&mut w);
    let steel = w.stock[Good::Steel as usize];
    w.run(Command::Hoist { ship: 0, building: lab }).unwrap();
    w.run(Command::SellShip { ship: 0 }).unwrap();
    assert_eq!(w.stock[Good::Steel as usize], steel + 60 + 8);
    w.advance(10 * MINUTE);
}

#[test]
fn a_research_ship_helps_the_labs_and_finds_the_lost_isle() {
    let mut w = two();
    assert_eq!(w.can_found(Site::Wreck), Err(Refused::Unseen));
    w.run(Command::Ship { class: Class::Scout, to: 1 }).unwrap();
    build(&mut w, Kind::Lab, 40, 40);
    w.advance(2 * MINUTE + SECOND);
    w.known &= !(1 << Topic::Fusion as u32);
    fill(&mut w);
    w.run(Command::Study(Topic::Fusion)).unwrap();
    let until = w.studying.unwrap().2;
    same_after_saving(&mut w);
    assert!(w.soundings >= 2);
    assert!(w.studying.unwrap().2 + 15_000 * u64::from(w.soundings) <= until);
    w.advance(15 * MINUTE);
    assert!(w.studying.is_none() && w.knows(Topic::Fusion));
    assert!(w.soundings >= 6);
    fill(&mut w);
    w.run(Command::Found(Site::Wreck)).unwrap();
    w.advance(10 * MINUTE);
    assert!(w.isle_at(Site::Wreck).is_some());
    same_after_saving(&mut w);
}

/// Current for what stands at this row of cables.
fn wheels(w: &mut World, y: i32) {
    for k in 0..4 {
        build(w, Kind::Wind, 20 + 3 * k, y);
    }
    lines(w, 18, 40, y + 2);
}

#[test]
fn drones_fly_from_isle_to_isle() {
    let mut w = two();
    wheels(&mut w, 20);
    let tower = build(&mut w, Kind::Drones, 34, 20);
    assert_eq!(w.run(Command::Relay { building: tower, order: Some((1, Good::Gear)) }), Err(Refused::NoTower));
    w.visit(1);
    fill(&mut w);
    let (x, y) = (0..SIDE * SIDE).map(|i| (i % SIDE, i / SIDE)).find(|(x, y)| w.can_build(Kind::Drones, *x, *y, 0).is_ok()).unwrap();
    w.run(Command::Build { kind: Kind::Drones, x, y, turn: 0 }).unwrap();
    w.stock[Good::Gear as usize] = 0;
    w.visit(0);
    fill(&mut w);
    w.run(Command::Relay { building: tower, order: Some((1, Good::Gear)) }).unwrap();
    w.advance(MINUTE);
    same_after_saving(&mut w);
    let there = w.stock_of(1)[Good::Gear as usize];
    assert!((8..200).contains(&there), "{there} gears over there");
    let flying: i32 = w.building(tower).unwrap().carts.iter().filter_map(|c| c.load).map(|l| i32::from(l.1)).sum();
    assert_eq!(w.stock[Good::Gear as usize] + there + flying, 400, "nothing gets lost");
    w.run(Command::Relay { building: tower, order: None }).unwrap();
    w.advance(5 * MINUTE);
    assert_eq!(w.stock[Good::Gear as usize] + w.stock_of(1)[Good::Gear as usize], 400);
}

#[test]
fn the_omnibus_saves_the_way_to_work() {
    let mut w = rich();
    people(&mut w, 60);
    for k in 0..12 {
        build(&mut w, Kind::Kitchen, 2 + 3 * k, 20);
    }
    w.advance(10 * SECOND);
    let before = w.hands[0];
    let yard = build(&mut w, Kind::BusYard, 20, 30);
    w.buildings[yard as usize].as_mut().unwrap().has = [4, 0, 0];
    w.run(Command::Switch { building: yard }).unwrap();
    w.run(Command::Switch { building: yard }).unwrap();
    w.advance(6 * SECOND);
    assert!(before < 800 && w.hands[0] > before, "{before} and {}", w.hands[0]);
    w.advance(5 * MINUTE);
    assert!(w.building(yard).unwrap().work.is_none(), "without fuel it stands");
    assert!(w.hands[0] <= before);
}

#[test]
fn a_computer_warms_the_pipes() {
    let mut w = rich();
    people(&mut w, 60);
    wheels(&mut w, 20);
    let c = build(&mut w, Kind::Computer, 34, 20);
    w.advance(10 * SECOND);
    assert!(w.building(c).unwrap().rate > 500);
    let bakery = build(&mut w, Kind::Bakery, 38, 20);
    w.advance(10 * SECOND);
    assert!(w.building(bakery).unwrap().rate > 500, "no boiler, but warm water: {:?}", w.net_of(bakery, false));
}

#[test]
fn a_ship_keeps_its_name_and_colours() {
    let mut w = two();
    w.run(Command::Ship { class: Class::Courier, to: 1 }).unwrap();
    w.run(Command::Dress { ship: 0, paint: 5, crest: 3 }).unwrap();
    w.christen(0, "  Müller Lüdenscheidt der Dritte\n");
    let w = save::read(&save::write(&mut w)).unwrap();
    let s = w.ship(0).unwrap();
    assert_eq!((s.paint, s.crest, s.name.as_str()), (5, 3, "Müller Lüdenscheid"));
}

#[test]
fn the_crane_preserves_paid_equipment() {
    for kind in [Kind::TractorYard, Kind::RepairShop, Kind::Drones] {
        let mut w = two();
        let n = build(&mut w, kind, 36, 40);
        if kind == Kind::Drones {
            w.run(Command::UpgradeDrone { building: n, slot: 2 }).unwrap();
        } else if kind == Kind::RepairShop {
            w.run(Command::Repair { building: n, action: 4 }).unwrap();
            w.run(Command::Repair { building: n, action: 3 }).unwrap();
        } else {
            w.ideas |= 1 << libanysky::rules::ideas::SEEDER;
            w.run(Command::Crop { building: n, action: 1 }).unwrap();
        }
        w.run(Command::Ship { class: Class::Crane, to: 1 }).unwrap();
        w.advance(3 * MINUTE);
        w.run(Command::Hoist { ship: 0, building: n }).unwrap();
        let mut w = save::read(&save::write(&mut w)).unwrap();
        w.advance(10 * MINUTE);
        w.visit(1);
        fill(&mut w);
        w.anywhere = true;
        let (x, y) = (0..SIDE * SIDE).map(|i| (i % SIDE, i / SIDE))
            .find(|(x, y)| w.can_build(kind, *x, *y, 0).is_ok()).unwrap();
        w.run(Command::SetDown { ship: 0, x, y, turn: 0 }).unwrap();
        let n = w.field(x, y).building - 1;
        if kind == Kind::Drones {
            let levels: Vec<_> = w.building(n).unwrap().carts.iter().map(|c| c.drone_level).collect();
            assert_eq!(levels, [1, 1, 2, 1]);
        } else if kind == Kind::RepairShop {
            assert!(w.electric_service(n));
            assert_eq!(w.repair_mode(n), 1);
        } else {
            assert_eq!(w.crop_status(n).attachment, 1);
        }
    }
}
