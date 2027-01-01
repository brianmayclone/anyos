//! The makerspace, its book of plans and the machines on the island.

use libanysky::rules::bench::{Design, LIMIT};
use libanysky::rules::{save, weather, Command, Good, Kind, Refused, World};

/// A town from before the bench, with a makerspace beside the depot.
fn town() -> World {
    let mut w = save::read(include_bytes!("saves/v5.save")).unwrap();
    w.stock = [100; libanysky::rules::goods::COUNT];
    w.crowns = 100_000;
    w
}

fn place(plan: u8, x: i32) -> Command {
    Command::BuildPlan { plan, x, y: 28, turn: 0 }
}

#[test]
fn only_usable_drawings_go_into_the_book() {
    let mut w = town();
    let d = Design::default();
    let shop = w.all().find(|(_, b)| b.kind == Kind::Makerspace).unwrap().0;
    w.run(Command::Switch { building: shop }).unwrap();
    assert_eq!(w.design("Maikäfer", d), Err(Refused::NoBench));
    w.run(Command::Switch { building: shop }).unwrap();
    assert_eq!(w.design(" \t ", d), Err(Refused::PlanName));
    for bad in [Design { gears: 0, ..d }, Design { board: 3, ..d }, Design { kind: Kind::Heart, ..d }] {
        assert_eq!(w.design("Maikäfer", bad), Err(Refused::Parts));
    }
    assert_eq!(w.design(" Maikäfer ", d), Ok(0));
    assert_eq!(w.design("Maikäfer", d), Err(Refused::PlanTaken));
    for i in 1..LIMIT {
        assert_eq!(w.design(&format!("Werk {i}"), d), Ok(i as u8));
    }
    assert_eq!(w.design("Noch eins", d), Err(Refused::PlanFull));
    assert_eq!(w.plans.len(), LIMIT);
    assert_eq!(w.plans[0].name, "Maikäfer");
    // A full book still has room for a revision. Its neighbours keep their numbers.
    let replacement = Design { tubes: 2, ..d };
    assert_eq!(w.replace_plan(1, "Maikäfer", replacement), Err(Refused::PlanTaken));
    assert_eq!(w.replace_plan(255, "Umbau", replacement), Err(Refused::Nothing));
    assert_eq!(w.replace_plan(1, "Werk 1", replacement), Ok(1));
    w.run(place(1, 28)).unwrap();
    assert_eq!(w.replace_plan(1, "Umbau", d), Err(Refused::PlanUsed));
    assert_eq!(w.plans[1].design, replacement);
    w.run(Command::Clear { x: 28, y: 28 }).unwrap();
    assert_eq!(w.replace_plan(1, "Umbau", d), Ok(1));
    assert_eq!((w.plans.len(), w.plans[0].name.as_str(), w.plans[1].name.as_str()), (LIMIT, "Maikäfer", "Umbau"));
}

#[test]
fn parts_and_machine_are_paid_and_refunded_together() {
    let mut w = town();
    let d = Design { boiler: 2, gears: 2, tubes: 1, board: 1, kind: Kind::GearShop };
    let plan = w.design("Messingkäfer", d).unwrap();
    // Four brass for the workshop itself, three for each boiler.
    w.stock[Good::Brass as usize] = 9;
    let before = (w.crowns, w.stock);
    assert_eq!(w.run(place(plan, 28)), Err(Refused::Missing(Good::Brass)));
    assert_eq!(w.run(place(255, 28)), Err(Refused::Nothing));
    assert_eq!((w.crowns, w.stock), before);
    assert_eq!(w.field(28, 28).building, 0);
    w.stock[Good::Brass as usize] = 10;
    let full = w.stock;
    let mut after = full;
    for (good, amount) in [(Good::Steel, 8), (Good::Brass, 10), (Good::Tube, 1), (Good::Gear, 2), (Good::Core, 1)] {
        after[good as usize] -= amount;
    }
    w.run(place(plan, 28)).unwrap();
    assert_eq!((w.crowns, w.stock), (before.0 - d.kind.spec().crowns, after));
    w.run(Command::Clear { x: 28, y: 28 }).unwrap();
    assert_eq!((w.crowns, w.stock), (before.0, full));
}

#[test]
fn a_broken_book_cannot_change_the_recipe_of_an_existing_machine() {
    let mut w = town();
    let plan = w.design("Dampfkäfer", Design::default()).unwrap();
    w.run(place(plan, 28)).unwrap();
    // The writer supplies a good checksum even for a bad part or reference.
    w.plans[0].design.gears = 3;
    assert!(save::read(&save::write(&mut w)).is_none());
    w.plans[0].design = Design { kind: Kind::Foundry, ..Default::default() };
    assert!(save::read(&save::write(&mut w)).is_none());
    w.plans.clear();
    assert!(save::read(&save::write(&mut w)).is_none());
}

#[test]
fn a_louder_gear_shop_is_heard_one_house_further_away() {
    let mut w = town();
    w.run(Command::Build { kind: Kind::House, x: 34, y: 28, turn: 0 }).unwrap();
    let house = w.field(34, 28).building - 1;
    w.run(Command::Build { kind: Kind::GearShop, x: 28, y: 28, turn: 0 }).unwrap();
    assert_eq!(w.noise(house), None);
    w.run(Command::Clear { x: 28, y: 28 }).unwrap();
    let plan = w.design("Ratterwerk", Design::default()).unwrap();
    w.run(place(plan, 28)).unwrap();
    let machine = w.field(28, 28).building - 1;
    assert_eq!(w.noise(house), Some(machine));
    w.run(Command::Switch { building: machine }).unwrap();
    assert_eq!(w.noise(house), None);
}

#[test]
fn a_custom_gear_shop_finishes_first_and_keeps_its_plan() {
    let mut w = town();
    let d = Design { gears: 2, ..Design::default() };
    let plan = w.design("Düsentrieb", d).unwrap();
    w.run(Command::Build { kind: Kind::Boiler, x: 25, y: 28, turn: 0 }).unwrap();
    w.run(place(plan, 28)).unwrap();
    w.run(Command::Build { kind: d.kind, x: 31, y: 28, turn: 0 }).unwrap();
    for x in 25..33 {
        w.run(Command::Pipe { x, y: 27 }).unwrap();
    }
    // Both shops and the boiler start with enough material for several rounds.
    for b in w.buildings.iter_mut().flatten().filter(|b| b.y == 28) {
        b.has = [8, 8, 0];
    }
    w.run(Command::Road { x: 36, y: 27 }).unwrap();
    let (fast, plain) = (w.field(28, 28).building - 1, w.field(31, 28).building - 1);
    assert_eq!(w.net_of(fast, false).unwrap().demand, d.steam() + d.kind.spec().steam);
    assert_eq!(w.drafts(fast)[0].unwrap().kw, -d.steam());
    let rate = |w: &World, n| i32::from(w.building(n).unwrap().rate);
    assert!(rate(&w, plain) > 0);
    assert_eq!(rate(&w, fast), rate(&w, plain) * d.speed() / 100);
    w.advance(1_000);
    let mut copy = save::read(&save::write(&mut w)).unwrap();
    assert_eq!(copy.plans, w.plans);
    assert_eq!(copy.design_of(copy.building(fast).unwrap()), Some(d));
    assert_eq!(copy.building(plain).unwrap().plan, None);
    for _ in 0..60 {
        if w.building(fast).unwrap().done[0] > 0 {
            break;
        }
        w.advance(500);
        copy.advance(500);
    }
    assert_eq!((w.building(fast).unwrap().done[0], w.building(plain).unwrap().done[0]), (1, 0));
    assert_eq!(save::write(&mut copy), save::write(&mut w));
}

#[test]
fn boards_keep_electric_machines_running_at_speed_in_a_moderate_storm() {
    let mut w = town();
    w.run(Command::Build { kind: Kind::Wind, x: 25, y: 28, turn: 0 }).unwrap();
    for board in 0..=2 {
        let d = Design { kind: Kind::DustTrap, board, ..Design::default() };
        let plan = w.design(&format!("Fänger {board}"), d).unwrap();
        w.run(place(plan, 28 + i32::from(board) * 3)).unwrap();
    }
    for x in 25..36 {
        w.run(Command::Cable { x, y: 27 }).unwrap();
    }
    let begin = (1..).find_map(|slot| weather::storm_in(w.seed, slot).filter(|s| s.2 == 2)).unwrap().0;
    w.advance(begin + 5_000 - w.now);
    assert_eq!(w.storm, 2);
    let rate = |x| w.building(w.field(x, 28).building - 1).unwrap().rate;
    assert!(rate(28) > 0 && rate(28) < rate(31) && rate(31) < rate(34));
}
