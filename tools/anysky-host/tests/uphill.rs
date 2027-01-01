//! Masts, steam mains below roads and detours on ground that is not level:
//! what the hills brought and what the lines brought have to fit together.

use libanysky::rules::earth::Shaping;
use libanysky::rules::island::{index, Ground, Top, BURIED, CABLE, HIGH, MEDIUM, PIPE, PYLON, SIDE, STATION};
use libanysky::rules::land::BASE;
use libanysky::rules::links::Span;
use libanysky::rules::research::{Topic, TOPICS};
use libanysky::rules::{goods, maintenance, save, Command, Kind, Refused, World};
use libanysky::view::street::{Street, Who};

const M: i32 = SIDE / 2;
const ROW: i32 = SIDE + 1;

/// Rock whose height the test chooses, riches, and people of every trade.
fn world(height: impl Fn(i32, i32) -> u8) -> World {
    let mut w = World::plain(3);
    for y in M - 15..M + 15 {
        for x in M - 20..M + 22 {
            w.fields[index(x, y)].ground = Ground::Rock;
        }
    }
    for y in 0..ROW {
        for x in 0..ROW {
            w.land[(y * ROW + x) as usize] = height(x - M, y - M);
        }
    }
    (w.known, w.anywhere, w.crowns) = ((1 << TOPICS.len()) - 1, true, 1_000_000);
    w.known &= !(1 << Topic::Shield as u32);
    w.stock = [150; goods::COUNT];
    for (x, level) in [(-18, 2), (-15, 3), (-12, 4)] {
        let n = build(&mut w, Kind::House, x, -13);
        let house = w.buildings[usize::from(n)].as_mut().unwrap();
        (house.level, house.people) = (level, 16);
    }
    w
}
fn build(w: &mut World, kind: Kind, x: i32, y: i32) -> u16 {
    w.run(Command::Build { kind, x: M + x, y: M + y, turn: 0 }).unwrap_or_else(|e| panic!("{kind:?}: {e:?}"));
    w.field(M + x, M + y).building - 1
}
fn road(w: &mut World, from: [i32; 2], to: [i32; 2]) {
    for y in from[1]..=to[1] {
        for x in from[0]..=to[0] {
            if !w.field(M + x, M + y).top.road() {
                w.run(Command::Road { x: M + x, y: M + y }).unwrap_or_else(|e| panic!("road at {x} {y}: {e:?}"));
            }
        }
    }
}
fn mast(w: &mut World, x: i32, y: i32, voltage: u8) -> Result<(), Refused> {
    w.run(Command::Mast { x: M + x, y: M + y, voltage })
}
fn wired(w: &World, a: [i32; 2], b: [i32; 2]) -> bool {
    let goes = |a: [i32; 2], b: [i32; 2]| w.spans(M + a[0], M + a[1]).any(|p| p == [M + b[0], M + b[1]]);
    assert_eq!(goes(a, b), goes(b, a), "both ends agree");
    goes(a, b)
}
fn same(a: &World, b: &World) -> bool {
    a.fields.iter().zip(&b.fields).all(|(a, b)| (a.ground as u8, a.top, a.above, a.building, a.paved) == (b.ground as u8, b.top, b.above, b.building, b.paved))
}
/// The steam main below this road breaks.
fn burst(w: &mut World, x: i32, y: i32) {
    let site = index(M + x, M + y);
    w.fields[site].above = BURIED | PIPE;
    let mut wear = vec![0; 9];
    wear.extend(1u16.to_le_bytes());
    wear.extend(((SIDE * SIDE) as u16 + site as u16).to_le_bytes());
    wear.push(20);
    wear.extend(0u32.to_le_bytes());
    wear.extend(u64::MAX.to_le_bytes());
    wear.extend(w.now.to_le_bytes());
    wear.extend([0u8; 4]);
    w.maintenance = maintenance::decode(&wear).unwrap();
    assert!(w.road_closed(M + x, M + y));
}

#[test]
fn a_hill_stands_in_the_way_of_wires() {
    // Flat ground, a low rise and a mountain between two masts.
    for (rise, clear) in [(0, true), (4, true), (12, false)] {
        for (voltage, far) in [(MEDIUM, 10), (HIGH, 14)] {
            let mut w = world(|x, _| BASE + if (12..=14).contains(&x) { rise } else { 0 });
            mast(&mut w, 8, 8, voltage).unwrap();
            mast(&mut w, 8 + far.min(13), 8, voltage).unwrap();
            assert_eq!(wired(&w, [8, 8], [8 + far.min(13), 8]), clear, "{rise} steps, {voltage}");
        }
    }
    // A third one on the top leads over it.
    let mut w = world(|x, _| BASE + if (12..=14).contains(&x) { 12 } else { 0 });
    for x in [8, 13, 18] {
        mast(&mut w, x, 8, MEDIUM).unwrap();
    }
    assert!(wired(&w, [8, 8], [13, 8]) && wired(&w, [13, 8], [18, 8]) && !wired(&w, [8, 8], [18, 8]));
    // Not on the wall itself.
    assert_eq!(mast(&mut w, 11, 5, MEDIUM), Err(Refused::Slope));
    assert_eq!(w.run(Command::SteamRoad { x: M + 11, y: M + 5 }), Err(Refused::Slope));
}

#[test]
fn masts_and_viaducts_keep_apart() {
    let gorge = |x: i32, _: i32| if (9..=13).contains(&x) { BASE - 3 } else { BASE };
    let span = Command::Span { span: Span::Viaduct, from: [M + 7, M + 2], to: [M + 15, M + 2] };
    for x in [7, 11, 15] {
        let mut w = world(gorge);
        mast(&mut w, x, 2, 0).unwrap();
        assert_eq!(w.run(span), Err(Refused::Taken), "mast at {x}");
    }
    let mut w = world(gorge);
    w.run(span).unwrap();
    assert_eq!(mast(&mut w, 11, 2, 0), Err(Refused::Low));
    assert_eq!(w.run(Command::Substation { x: M + 11, y: M + 2, voltage: MEDIUM }), Err(Refused::Low));
}

/// Watch carts of the picture for a while. Returns what fields they were on.
fn watch(w: &mut World, seconds: usize) -> Vec<[i32; 2]> {
    let mut street = Street::default();
    let mut seen = Vec::new();
    for _ in 0..seconds * 20 {
        w.advance(50);
        street.step(w, 3, 0.0);
        seen.extend(street.movers.iter().filter(|m| m.out && matches!(m.who, Who::Cart(..))).map(|m| [m.at[0] as i32 - M, m.at[2] as i32 - M]));
    }
    assert_eq!(street.lost, 0);
    seen
}

#[test]
fn roadworks_below_a_viaduct_stop_nobody_on_it() {
    let mut w = world(|x, _| if (9..=13).contains(&x) { BASE - 3 } else { BASE });
    road(&mut w, [11, -3], [11, 5]);
    road(&mut w, [5, 2], [6, 2]);
    w.run(Command::Span { span: Span::Viaduct, from: [M + 7, M + 2], to: [M + 15, M + 2] }).unwrap();
    let kitchen = build(&mut w, Kind::Kitchen, 15, 3);
    burst(&mut w, 11, 2);
    w.run(Command::Road { x: M - 10, y: M + 12 }).unwrap();
    let seen = watch(&mut w, 40);
    assert!(w.road_closed(M + 11, M + 2));
    assert!(seen.contains(&[11, 2]), "nobody drives over the viaduct");
    assert!(w.everyone().flat_map(|b| &b.carts).all(|c| c.waiting.is_none()));
    assert!(w.building(kitchen).unwrap().has.iter().any(|n| *n > 0));
}

#[test]
fn a_detour_leads_over_a_viaduct() {
    // The straight road goes down into the valley, the viaduct a longer way around it.
    let mut w = world(|_, _| BASE);
    road(&mut w, [5, 2], [17, 2]);
    road(&mut w, [7, -4], [7, 1]);
    road(&mut w, [15, -4], [15, 1]);
    w.run(Command::Span { span: Span::Viaduct, from: [M + 7, M - 4], to: [M + 15, M - 4] }).unwrap();
    let kitchen = build(&mut w, Kind::Kitchen, 18, 2);
    w.advance(1500);
    assert!(w.everyone().flat_map(|b| &b.carts).any(|c| c.other == kitchen && c.route.contains(&(index(M + 11, M + 2) as u16))));
    burst(&mut w, 11, 2);
    w.run(Command::Road { x: M - 10, y: M + 12 }).unwrap();
    let over = index(M + 11, M - 4) as u16;
    let routes: Vec<_> = w.everyone().flat_map(|b| &b.carts).filter(|c| c.other == kitchen).collect();
    assert!(!routes.is_empty() && routes.iter().all(|c| c.waiting.is_none() && c.route.contains(&over)), "{routes:?}");
    // The same after loading, and the goods arrive while the road is closed.
    let mut w = save::read(&save::write(&mut w)).unwrap();
    w.advance(20_000);
    assert!(w.road_closed(M + 11, M + 2));
    assert!(w.building(kitchen).unwrap().has.iter().any(|n| *n > 0));
    // Without the viaduct they wait, with everything they carry.
    w.run(Command::Clear { x: M + 7, y: M - 4 }).unwrap();
    assert!(w.links.is_empty());
    w.advance(30_000);
    let again = save::read(&save::write(&mut w)).unwrap();
    assert_eq!(w.stock, again.stock);
}

#[test]
fn a_cart_survives_the_end_of_its_bridge() {
    for ms in (1_000..6_000).step_by(250) {
        let mut w = world(|x, _| if (9..=13).contains(&x) { BASE - 3 } else { BASE });
        road(&mut w, [5, 2], [6, 2]);
        w.run(Command::Span { span: Span::Viaduct, from: [M + 7, M + 2], to: [M + 15, M + 2] }).unwrap();
        build(&mut w, Kind::Kitchen, 15, 3);
        w.advance(ms);
        w.run(Command::Clear { x: M + 11, y: M + 2 }).unwrap();
        assert!(w.links.is_empty());
        w.advance(5_000);
        w.run(Command::Span { span: Span::Viaduct, from: [M + 7, M + 2], to: [M + 15, M + 2] }).unwrap();
        w.advance(60_000);
        assert!(w.everyone().flat_map(|b| &b.carts).all(|c| c.waiting.is_none()), "after {ms} ms");
    }
}

#[test]
fn masts_and_slopes_are_saved() {
    let mut w = world(|x, _| BASE + (x - 6).clamp(0, 6) as u8);
    for (x, v) in [(5, 0), (8, 0), (14, MEDIUM), (16, HIGH)] {
        mast(&mut w, x, 9, v).unwrap();
    }
    w.run(Command::Substation { x: M + 15, y: M + 9, voltage: HIGH }).unwrap();
    w.run(Command::SteamRoad { x: M + 9, y: M + 11 }).unwrap();
    let again = save::read(&save::write(&mut w)).expect("readable");
    assert!(w.land == again.land && same(&w, &again));
    assert!(wired(&again, [5, 9], [8, 9]));
    assert_eq!(again.field(M + 15, M + 9).above, CABLE | STATION | HIGH);
    // Earth moves below a mast, and it stays where it is.
    assert!(w.survey(Shaping::Lower, [M + 13, M + 8], [M + 14, M + 10]).is_ok());
    assert_eq!(w.field(M + 14, M + 9).above & PYLON, PYLON);
}

/// Written by the game just before the hills came to it, with masts of all
/// three voltages, steam mains below roads and carts on their way.
#[test]
fn a_game_with_masts_outlives_the_coming_of_hills() {
    let mut w = save::read(include_bytes!("saves/v12.save")).expect("version 12");
    assert!(w.land.iter().all(|l| *l == BASE) && w.links.is_empty());
    let with = |bits: u8| w.fields.iter().filter(|f| f.above & bits == bits).count();
    assert_eq!((with(PYLON), with(PYLON | MEDIUM), with(PYLON | HIGH), with(BURIED)), (7, 2, 2, 6));
    assert!(w.fields.iter().filter(|f| f.above & BURIED != 0).all(|f| matches!(f.top, Top::Road | Top::Crossing)));
    assert!(w.knows(Topic::HighVoltage) && !w.knows(Topic::Earth) && !w.knows(Topic::Rack));
    assert!(w.everyone().flat_map(|b| &b.carts).any(|c| !c.route.is_empty()));
    let again = save::read(&save::write(&mut w)).expect("readable");
    assert!(w.stock == again.stock && same(&w, &again) && w.known == again.known);
    w.advance(600_000);
}

/// The same with drones that were refitted one by one.
#[test]
fn a_game_with_refitted_drones_outlives_the_coming_of_hills() {
    let mut w = save::read(include_bytes!("saves/v13.save")).expect("version 13");
    assert!(w.land.iter().all(|l| *l == BASE));
    assert!(w.knows(Topic::DroneNav) && !w.knows(Topic::Earth) && !w.knows(Topic::Rack));
    let levels = |w: &World| w.all().find(|(_, b)| b.kind == Kind::Drones).unwrap().1.carts.iter().map(|c| c.drone_level).collect::<Vec<_>>();
    assert_eq!(levels(&w), [3, 2, 2, 1]);
    assert_eq!(levels(&save::read(&save::write(&mut w)).expect("readable")), [3, 2, 2, 1]);
    w.advance(600_000);
}
