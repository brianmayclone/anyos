//! Low-voltage spans and traffic during underground steam repairs.

use libanysky::play::act::{Closed, Tool};
use libanysky::rules::goods;
use libanysky::rules::island::{index, place, Ground, BURIED, CABLE, PIPE, PYLON};
use libanysky::rules::research::{Topic, TOPICS};
use libanysky::rules::{save, Command, Kind, Refused, World};
use libanysky::view::street::{Street, Who};

const MINUTE: u64 = 60_000;

fn island() -> World {
    let mut w = World::plain(7);
    w.known = (1 << TOPICS.len()) - 1;
    w.crowns = 1_000_000;
    w.stock = [100; goods::COUNT];
    w.anywhere = true;
    for y in 1..20 {
        for x in 1..40 {
            w.fields[index(x, y)].ground = Ground::Rock;
        }
    }
    w
}

fn build(w: &mut World, kind: Kind, x: i32, y: i32) -> u16 {
    w.run(Command::Build { kind, x, y, turn: 0 }).unwrap();
    w.field(x, y).building - 1
}

fn mechanics() -> World {
    let mut w = island();
    let house = build(&mut w, Kind::House, 35, 15);
    let residents = w.buildings[house as usize].as_mut().unwrap();
    residents.level = 2;
    residents.people = 16;
    w
}

#[test]
fn spans_measure_straight_line_distance_and_carry_current() {
    for (x, y, connected) in [(9, 4, true), (10, 4, false), (7, 8, true), (7, 9, false)] {
        let mut w = mechanics();
        let source = build(&mut w, Kind::Wind, 2, 4);
        let load = build(&mut w, Kind::DustTrap, x + 1, y);
        w.run(Command::Mast { voltage: 0, x: 4, y: 4 }).unwrap();
        w.run(Command::Mast { voltage: 0, x, y }).unwrap();
        assert_eq!(w.spans(4, 4).any(|p| p == [x, y]), connected);
        assert_eq!(w.spans(x, y).any(|p| p == [4, 4]), connected);
        assert_eq!(w.net_of(source, true).unwrap().members.contains(&load), connected);
        assert_eq!(w.building(load).unwrap().rate > 0, connected);
    }
}

#[test]
fn a_relay_over_empty_sky_survives_loading_and_can_be_taken_down() {
    let mut w = mechanics();
    let source = build(&mut w, Kind::Wind, 2, 4);
    let load = build(&mut w, Kind::DustTrap, 15, 4);
    w.fields[index(10, 4)].ground = Ground::Sky;
    for x in [4, 9, 14] {
        w.run(Command::Mast { voltage: 0, x, y: 4 }).unwrap();
    }
    assert_eq!(w.net_of(source, true), w.net_of(load, true));
    let mut w = save::read(&save::write(&mut w)).unwrap();
    assert_eq!(w.field(9, 4).above, CABLE | PYLON);
    assert_eq!(w.net_of(source, true), w.net_of(load, true));
    w.run(Command::Clear { x: 9, y: 4 }).unwrap();
    assert_eq!(w.field(9, 4).above, 0);
    assert_ne!(w.net_of(source, true), w.net_of(load, true));
    assert_eq!(w.building(load).unwrap().rate, 0);
}

#[test]
fn ordinary_cables_do_not_bridge_gaps_until_both_ends_have_masts() {
    let mut w = mechanics();
    for x in [3, 8] {
        w.run(Command::Cable { x, y: 2 }).unwrap();
    }
    w.run(Command::Mast { voltage: 0, x: 3, y: 2 }).unwrap();
    assert!(w.spans(3, 2).next().is_none());
    assert!(w.run(Command::Road { x: 3, y: 2 }).is_err());
    assert!(w.run(Command::SteamRoad { x: 3, y: 2 }).is_err());
    w.run(Command::Mast { voltage: 0, x: 8, y: 2 }).unwrap();
    assert_eq!(w.spans(3, 2).collect::<Vec<_>>(), [[8, 2]]);
}

#[test]
fn steam_roads_need_completed_research_for_new_builds_and_upgrades() {
    let mut w = island();
    build(&mut w, Kind::Lab, 10, 5);
    w.known = 1 << Topic::Belts as u32;
    assert_eq!(w.run(Command::Study(Topic::SteamRoad)), Err(Refused::Unknown));
    w.run(Command::Road { x: 5, y: 5 }).unwrap();
    w.run(Command::Pipe { x: 4, y: 5 }).unwrap();
    w.run(Command::Study(Topic::Paving)).unwrap();
    w.advance(w.studying.unwrap().2 - w.now);

    let locked = |w: &mut World| {
        assert_eq!(Tool::SteamRoad.closed(w), Some(Closed::Unknown(Topic::SteamRoad)));
        let before = (w.crowns, w.stock);
        for x in [5, 6] {
            assert_eq!(w.steam_road_price(x, 5), Err(Refused::Unknown));
            assert_eq!(w.run(Command::SteamRoad { x, y: 5 }), Err(Refused::Unknown));
            assert_eq!(w.field(x, 5).above, 0);
            assert_eq!(w.field(x, 5).top.road(), x == 5);
        }
        assert_eq!((w.crowns, w.stock), before);
    };
    locked(&mut w);
    w.run(Command::Study(Topic::SteamRoad)).unwrap();
    let until = w.studying.unwrap().2;
    w = save::read(&save::write(&mut w)).unwrap();
    w.advance(until - w.now - 1);
    locked(&mut w);
    w.advance(1);
    w = save::read(&save::write(&mut w)).unwrap();
    assert_eq!(Tool::SteamRoad.closed(&w), None);
    for (x, price) in [(5, 2), (6, 3)] {
        assert_eq!(w.steam_road_price(x, 5), Ok(price));
        w.run(Command::SteamRoad { x, y: 5 }).unwrap();
        assert!(w.field(x, 5).top.road());
        assert_eq!(w.field(x, 5).above, PIPE | BURIED);
    }
}

#[test]
fn old_steam_roads_survive_without_unlocking_new_ones() {
    let mut w = save::read(include_bytes!("saves/v12.save")).unwrap();
    let roads: Vec<_> = w.fields.iter().enumerate().filter(|(_, f)| f.above & BURIED != 0).map(|(i, _)| place(i)).collect();
    assert_eq!(roads.len(), 6);
    w = save::read(&save::write(&mut w)).unwrap();
    assert!(!w.knows(Topic::SteamRoad));
    for [x, y] in roads {
        let f = w.field(x, y);
        assert!(f.top.road() && f.above & (PIPE | BURIED) == PIPE | BURIED);
        w.run(Command::Clear { x, y }).unwrap();
        assert!(w.field(x, y).top.road());
        assert_eq!(w.field(x, y).above, 0);
        assert_eq!(w.run(Command::SteamRoad { x, y }), Err(Refused::Unknown));
    }
}

#[test]
fn upgrading_a_road_is_atomic_and_keeps_the_surface() {
    let mut w = island();
    w.run(Command::Road { x: 5, y: 5 }).unwrap();
    w.fields[index(5, 5)].paved = true;
    w.crowns = 0;
    assert!(w.run(Command::SteamRoad { x: 5, y: 5 }).is_err());
    assert_eq!(w.field(5, 5).above, 0);
    w.crowns = 100;
    w.run(Command::SteamRoad { x: 5, y: 5 }).unwrap();
    let before = (w.crowns, w.stock);
    assert!(w.run(Command::SteamRoad { x: 5, y: 5 }).is_err());
    assert!(w.run(Command::SteamRoad { x: -1, y: 5 }).is_err());
    assert_eq!((w.crowns, w.stock), before);
    w.run(Command::Cable { x: 6, y: 5 }).unwrap();
    w.run(Command::Rail { x: 6, y: 5 }).unwrap();
    w.run(Command::SteamRoad { x: 6, y: 5 }).unwrap();
    let mut w = save::read(&save::write(&mut w)).unwrap();
    assert!(w.field(6, 5).top.road() && w.field(6, 5).top.rail());
    assert_eq!(w.field(6, 5).above, CABLE | PIPE | BURIED);
    let f = w.field(5, 5);
    assert!(f.top.road() && f.paved);
    assert_eq!(f.above & (PIPE | BURIED), PIPE | BURIED);
    w.run(Command::Clear { x: 5, y: 5 }).unwrap();
    assert_eq!(w.field(5, 5).above & (PIPE | BURIED), 0);
}

/// Keep a real mixed line under pressure until shortly before its first break.
/// The boiler and foundry are off the delivery road so neither needs a cart.
fn street(detour: bool, kitchen_x: i32) -> (World, u16, u16) {
    let mut w = island();
    let boiler = build(&mut w, Kind::Boiler, 11, 6);
    w.buildings[boiler as usize].as_mut().unwrap().has = [900, 900, 0];
    let foundry = build(&mut w, Kind::Foundry, 11, 11);
    for y in [8, 10] {
        w.run(Command::Pipe { x: 11, y }).unwrap();
    }
    w.run(Command::SteamRoad { x: 11, y: 9 }).unwrap();
    assert!(w.net_of(boiler, false).unwrap().members.contains(&foundry));
    assert!(w.net_of(boiler, false).unwrap().supply > 0);
    let depot = build(&mut w, Kind::Depot, 2, 8);
    for x in 5..kitchen_x {
        if x != 11 {
            w.run(Command::Road { x, y: 9 }).unwrap();
        }
    }
    if detour {
        for x in 6..=15 {
            w.run(Command::Road { x, y: 13 }).unwrap();
        }
        for x in [6, 15] {
            for y in 10..13 {
                w.run(Command::Road { x, y }).unwrap();
            }
        }
    }
    w.advance(180 * MINUTE - 2_400);
    assert!(!w.road_closed(11, 9));
    let kitchen = build(&mut w, Kind::Kitchen, kitchen_x, 9);
    (w, depot, kitchen)
}

fn drive(w: &mut World, street: &mut Street, depot: u16, ms: usize) -> Vec<[f32; 2]> {
    let mut seen = Vec::new();
    for _ in 0..ms / 50 {
        w.advance(50);
        street.step(w, 3, 0.0);
        for m in &street.movers {
            if m.out && matches!(m.who, Who::Cart(n, _) if n == depot) {
                let [x, _, y] = m.at;
                assert!(!w.road_closed(x.floor() as i32, y.floor() as i32), "cart at {x},{y}");
                seen.push([x, y]);
            }
        }
    }
    seen
}

#[test]
fn a_queue_keeps_its_cargo_through_a_save_and_moves_again_after_repairs() {
    let (mut w, depot, kitchen) = street(false, 17);
    let mut street = Street::default();
    drive(&mut w, &mut street, depot, 2_400);
    assert!(w.road_closed(11, 9));
    assert!(!w.road_closed(10, 9));
    let reserved = w.building(kitchen).unwrap().coming;
    assert!(reserved[0] > 0);
    let queue = drive(&mut w, &mut street, depot, 55_000);
    assert!(queue.iter().all(|p| p[0] < 11.0));
    let mut positions = street.movers.iter()
        .filter(|m| m.out && matches!(m.who, Who::Cart(n, _) if n == depot))
        .map(|m| m.at[0]).collect::<Vec<_>>();
    positions.sort_by(f32::total_cmp);
    assert!(positions.len() >= 2, "no queue: {positions:?}");
    assert!(positions.last().unwrap() > &9.0, "too far from closure: {positions:?}");
    assert!(positions.windows(2).all(|p| p[1] - p[0] > 0.6), "overlap: {positions:?}");
    assert_eq!(street.lost, 0);
    assert_eq!(w.building(kitchen).unwrap().coming, reserved);
    assert_eq!(w.building(kitchen).unwrap().has, [0, 0, 0]);
    let mut loaded = save::read(&save::write(&mut w)).unwrap();
    assert!(loaded.road_closed(11, 9));
    assert_eq!(loaded.building(kitchen).unwrap().coming, reserved);
    let resumed = drive(&mut w, &mut street, depot, 80_000);
    assert!(resumed.iter().any(|p| p[0] > 12.0));
    loaded.advance(80_000);
    for game in [&w, &loaded] {
        assert!(!game.road_closed(11, 9));
        assert_eq!(game.building(kitchen).unwrap().coming, [0, 0, 0]);
        assert!(game.building(kitchen).unwrap().has[0] > 0);
    }
    assert_eq!(w.stock, loaded.stock);
}

#[test]
fn an_outbound_cart_turns_back_to_the_last_junction_and_takes_the_detour() {
    let (mut w, depot, kitchen) = street(true, 17);
    let mut street = Street::default();
    let approach = drive(&mut w, &mut street, depot, 2_400);
    assert!(w.road_closed(11, 9));
    assert!(approach.iter().any(|p| p[0] > 6.8), "approach ended at {:?}", approach.last());
    let detour = drive(&mut w, &mut street, depot, 20_000);
    assert!(w.road_closed(11, 9));
    assert!(detour.iter().any(|p| p[1] > 13.0), "no vehicle on the detour");
    assert!(w.building(kitchen).unwrap().has[0] > 0);
    assert_eq!(street.lost, 0);
}

/// The old loading bay itself is fenced off. A newly laid side road leads
/// to another door, without connecting back to the original bay.
#[test]
fn a_waiting_cart_drives_to_the_other_side_of_the_kitchen() {
    for side_by_side in [true, false] {
        other_gate(side_by_side);
    }
}

fn other_gate(side_by_side: bool) {
    let (mut w, depot, kitchen) = street(false, 12);
    let mut street = Street::default();
    drive(&mut w, &mut street, depot, 12_400);
    assert!(w.road_closed(11, 9));
    let queue = street.movers.iter().find(|m| m.out && matches!(m.who, Who::Cart(n, _) if n == depot) && m.at[0] > 9.5).expect("cart waiting at the barrier");
    let (who, before) = (queue.who, queue.at);
    assert_eq!(w.building(kitchen).unwrap().has, [0, 0, 0]);
    if side_by_side {
        for x in 7..=12 {
            w.run(Command::Road { x, y: 8 }).unwrap();
        }
    } else {
        for x in [7, 13] {
            for y in 5..=8 {
                w.run(Command::Road { x, y }).unwrap();
            }
        }
        for x in 8..13 {
            w.run(Command::Road { x, y: 5 }).unwrap();
        }
    }
    let mut turned = false;
    let mut delivered = false;
    let mut old = before;
    for _ in 0..400 {
        drive(&mut w, &mut street, depot, 50);
        let m = street.movers.iter().find(|m| m.who == who).unwrap();
        if !m.out { break; }
        assert!((old[0] - m.at[0]).abs() + (old[2] - m.at[2]).abs() < 0.6, "cart jumped");
        old = m.at;
        turned |= m.at[0] < 8.0 && !delivered;
        delivered |= m.at[0] >= 12.0 && (8.0..9.0).contains(&m.at[2]);
    }
    assert!((side_by_side || turned) && delivered, "no alternative loading stop: {turned}, {delivered}, {old:?}");
    assert!(w.road_closed(11, 9));
    assert!(w.building(kitchen).unwrap().has[0] > 0);
    assert_eq!(street.lost, 0);
}

/// Beside a building on any side, a row of cables goes down once, into a box
/// that stands on its own fields. Nothing ends in the air before the walls.
#[test]
fn cables_go_down_into_a_box_beside_a_building() {
    use libanysky::view::{ground, shape::{Detail, FLOATS}};
    let (x, y) = (6, 6);
    let mut w = island();
    build(&mut w, Kind::Wind, x, y);
    let [wide, deep] = w.building(w.field(x, y).building - 1).unwrap().size();
    // Before and behind on both axes: the row, and the line its boxes stand on.
    for (row, along_x, edge) in [(y - 1, true, y), (y + deep, true, y + deep), (x - 1, false, x), (x + wide, false, x + wide)] {
        let (from, long) = if along_x { (x, wide) } else { (y, deep) };
        for k in from..from + long {
            let [a, b] = if along_x { [k, row] } else { [row, k] };
            w.fields[index(a, b)].above = CABLE;
        }
        let with = ground::lines(&w, [0, 0], Detail::BEST);
        // Places on the boxes: low and close to the building.
        let boxes: std::collections::BTreeSet<i32> = with.v.chunks_exact(FLOATS).filter_map(|v| {
            let (across, along) = if along_x { (v[2], v[0]) } else { (v[0], v[2]) };
            assert!((across - row as f32 - 0.5).abs() <= 0.5 + 0.02, "row {row}: {across} reaches beyond its field");
            (v[1] - w.plane(x, y)[0] < 0.2 && (across - edge as f32).abs() < 0.13).then_some(along.floor() as i32)
        }).collect();
        assert_eq!(boxes.into_iter().collect::<Vec<_>>(), [from], "row {row}, along x: {along_x}");
        w.fields.iter_mut().for_each(|f| f.above = 0);
    }
}

/// Needles on buildings and substations say what the bar says for their net.
#[test]
fn gauges_follow_the_net_they_hang_on() {
    use libanysky::view::dials::{reading, terminal, Dial};
    let mut w = mechanics();
    let source = build(&mut w, Kind::Wind, 2, 4);
    let load = build(&mut w, Kind::DustTrap, 10, 4);
    w.run(Command::Mast { voltage: 0, x: 4, y: 4 }).unwrap();
    assert_eq!(reading(&w, source, Dial::Power), 0.0, "nobody needs anything");
    w.run(Command::Mast { voltage: 0, x: 9, y: 4 }).unwrap();
    let net = w.net_of(source, true).unwrap();
    assert!(net.demand > 0);
    let share = (net.demand as f32 / net.supply.max(1) as f32 * 0.8).min(1.0);
    for value in [reading(&w, source, Dial::Power), reading(&w, load, Dial::Power), terminal(&w, 9, 4)] {
        assert!((value - share).abs() < 1e-5, "{value} instead of {share}");
    }
    assert_eq!(terminal(&w, 20, 10), 0.0);
    let (tons, most) = w.weight();
    assert!((reading(&w, load, Dial::Load) - (tons as f32 / most as f32 * 0.8).min(1.0)).abs() < 1e-5);
}
