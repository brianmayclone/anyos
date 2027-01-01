//! The steam press shares a morning run, while the reader always gets the news.

use libanysky::rules::island::{index, Ground};
use libanysky::rules::pleas::Plea;
use libanysky::rules::sites::Site;
use libanysky::rules::time::Event;
use libanysky::rules::weather::DAY;
use libanysky::rules::{goods, land, research, save, Command, Good, Kind, World};

fn build(w: &mut World, kind: Kind, x: i32, y: i32) -> u16 {
    w.run(Command::Build { kind, x, y, turn: 0 }).unwrap_or_else(|why| panic!("{kind:?} at {x},{y}: {why:?}"));
    w.field(x, y).building - 1
}

/// A street with a steam supply but no depot traffic or other users of cloth.
/// The press stands above the left end of the street, the box above the right.
fn street(w: &mut World) -> (u16, u16) {
    w.land = land::flat();
    for y in 1..10 {
        for x in 1..23 {
            let f = &mut w.fields[index(x, y)];
            f.ground = Ground::Rock;
            f.level = land::BASE;
        }
    }
    w.known = (1 << research::COUNT) - 1;
    w.crowns = 100_000;
    w.stock = [100; goods::COUNT];
    w.paper.press_on = true;
    let boiler = build(w, Kind::Boiler, 1, 4);
    w.buildings[boiler as usize].as_mut().unwrap().has = [100, 100, 0];
    let press = build(w, Kind::Printworks, 4, 4);
    w.run(Command::Pipe { x: 3, y: 4 }).unwrap();
    for x in 6..=17 {
        w.run(Command::Road { x, y: 6 }).unwrap();
    }
    let reader = build(w, Kind::ReadingBox, 17, 5);
    assert!(w.building(press).unwrap().rate > 0);
    (press, reader)
}

#[test]
fn the_bicycle_uses_the_street_and_resumes_mid_ride() {
    let mut w = World::plain(1);
    let (press, reader) = street(&mut w);
    let other = build(&mut w, Kind::ReadingBox, 9, 5);
    assert_eq!(w.press_reach(press), 2);
    w.stock[Good::Cloth as usize] = 2;
    w.advance(DAY);
    let ride = w.deliveries().next().unwrap();
    assert_eq!((ride.press, ride.reader), (press, other));
    assert_eq!(ride.route, (6..=9).map(|x| [x, 6]).collect::<Vec<_>>());
    let (arrival, back) = (ride.until, ride.back);
    assert_eq!(w.box_arrival(other), Some(arrival));
    w.advance(arrival - w.now - 1);
    assert_eq!(w.box_issue(other), None);
    let mut loaded = save::read(&save::write(&mut w)).unwrap();
    assert_eq!(loaded.deliveries().next().unwrap().until, arrival);
    loaded.advance(1);
    assert_eq!(loaded.box_issue(other), Some(1));
    assert_eq!(loaded.box_arrival(other), None);
    assert_eq!(loaded.box_issue(reader), None);
    loaded.advance(back - loaded.now);
    assert_eq!(loaded.deliveries().next().unwrap().reader, reader);
    loaded.advance(60_000);
    assert_eq!(loaded.box_issue(reader), Some(1));
    assert_eq!(loaded.stock[Good::Cloth as usize], 1);
    w.catch_up(loaded.now - w.now);
    assert_eq!(save::write(&mut w), save::write(&mut loaded));
    let loaded = save::read(&save::write(&mut w)).unwrap();
    assert_eq!((loaded.box_issue(other), loaded.box_issue(reader)), (Some(1), Some(1)));
}

#[test]
fn an_in_flight_bundle_needs_an_arrival_event_on_the_right_island() {
    let mut w = World::wild(Site::Spring, 1);
    let (_, reader) = street(&mut w);
    w.advance(DAY);
    let until = w.box_arrival(reader).unwrap();
    let mut missing = false;
    let mut calendar = core::mem::take(&mut w.calendar);
    while let Some((when, isle, event)) = calendar.pop_until(u64::MAX) {
        if (when, isle, event) == (until, 1, Event::Paper(reader)) {
            missing = true;
        } else {
            w.calendar.push(when, isle, event);
        }
    }
    assert!(missing);
    assert!(save::read(&save::write(&mut w)).is_none());
    w.calendar.push(until, 0, Event::Paper(reader));
    assert!(save::read(&save::write(&mut w)).is_none());
    w.calendar.push(until, 1, Event::Paper(reader));
    assert!(save::read(&save::write(&mut w)).is_some());
}

#[test]
fn adjacent_buildings_need_at_least_one_common_road_tile() {
    let mut w = World::plain(1);
    let (press, _) = street(&mut w);
    w.run(Command::Clear { x: 6, y: 6 }).unwrap();
    let nearby = build(&mut w, Kind::ReadingBox, 7, 4);
    assert!(!w.box_connected(nearby));
    assert_eq!(w.press_reach(press), 0);
    w.run(Command::Road { x: 7, y: 5 }).unwrap();
    assert_eq!(w.press_reach(press), 2);
    assert!(w.box_connected(nearby));
    w.advance(DAY);
    assert_eq!(w.deliveries().next().unwrap().route, [[7, 5]]);
}

#[test]
fn the_nearer_press_serves_each_box_just_once() {
    let mut w = World::plain(1);
    let (first, reader) = street(&mut w);
    let other = build(&mut w, Kind::ReadingBox, 9, 5);
    let boiler = build(&mut w, Kind::Boiler, 12, 2);
    w.buildings[boiler as usize].as_mut().unwrap().has = [100, 100, 0];
    let second = build(&mut w, Kind::Printworks, 15, 2);
    w.run(Command::Pipe { x: 14, y: 2 }).unwrap();
    for y in [4, 5] {
        w.run(Command::Road { x: 16, y }).unwrap();
    }
    assert_eq!((w.press_reach(first), w.press_reach(second)), (2, 2));
    w.stock[Good::Cloth as usize] = 1;
    w.advance(DAY);
    let mut rides = w.deliveries().map(|r| (r.press, r.reader)).collect::<Vec<_>>();
    rides.sort_unstable();
    assert_eq!(rides, [(first, other), (second, reader)]);
    w.advance(60_000);
    assert!(w.deliveries().next().is_none());
    assert_eq!((w.box_issue(other), w.box_issue(reader)), (Some(1), Some(1)));
    assert_eq!(w.stock[Good::Cloth as usize], 0);
}

#[test]
fn the_archive_keeps_appearing_when_the_press_cannot_print() {
    for cause in ["off", "no cloth", "no steam", "road cut", "no box"] {
        let mut w = World::plain(1);
        let (press, _) = street(&mut w);
        build(&mut w, Kind::Makerspace, 11, 2);
        match cause {
            "off" => w.paper.press_on = false,
            "no cloth" => w.stock[Good::Cloth as usize] = 0,
            "no steam" => w.run(Command::Clear { x: 3, y: 4 }).unwrap(),
            "road cut" => w.run(Command::Clear { x: 12, y: 6 }).unwrap(),
            _ => w.run(Command::Clear { x: 17, y: 5 }).unwrap(),
        }
        let cloth = w.stock[Good::Cloth as usize];
        w.advance(DAY + 60_000);
        assert_eq!(w.paper.issues().next().unwrap().number, 1, "{cause}");
        assert_eq!(w.stock[Good::Cloth as usize], cloth, "{cause}");
        assert_eq!(w.paper.delivered, 0, "{cause}");
        assert!(w.deliveries().next().is_none(), "{cause}");
        if cause == "no steam" {
            assert_eq!(w.building(press).unwrap().rate, 0);
        }
    }
}

#[test]
fn a_broken_street_or_a_replaced_box_cannot_receive_a_bundle_in_flight() {
    for [x, y] in [[12, 6], [17, 5], [4, 4]] {
        let mut w = World::plain(1);
        let (_, reader) = street(&mut w);
        w.advance(DAY + 1);
        assert_eq!(w.deliveries().next().unwrap().reader, reader);
        w.run(Command::Clear { x, y }).unwrap();
        match x {
            12 => w.run(Command::Road { x, y }).unwrap(),
            17 => assert_eq!(build(&mut w, Kind::ReadingBox, x, y), reader),
            _ => {}
        }
        w.advance(60_000);
        assert_eq!(w.box_issue(reader), None, "cleared {x},{y}");
        assert!(w.deliveries().next().is_none());
        assert!(save::read(&save::write(&mut w)).is_some());
    }
}

#[test]
fn a_shortcut_built_after_departure_does_not_move_the_bicycle() {
    let mut w = World::plain(1);
    let (_, reader) = street(&mut w);
    w.run(Command::Clear { x: 12, y: 6 }).unwrap();
    for x in 11..=13 {
        w.run(Command::Road { x, y: 7 }).unwrap();
    }
    w.advance(DAY + 1);
    let ride = w.deliveries().next().unwrap();
    let (route, until) = (ride.route.clone(), ride.until);
    assert!(route.contains(&[12, 7]));
    w.run(Command::Road { x: 12, y: 6 }).unwrap();
    assert_eq!(w.deliveries().next().unwrap().route, route);
    let mut w = save::read(&save::write(&mut w)).unwrap();
    assert_eq!(w.deliveries().next().unwrap().route, route);
    w.run(Command::Clear { x: 12, y: 7 }).unwrap();
    assert!(w.box_connected(reader));
    w.advance(until - w.now);
    assert_eq!(w.box_issue(reader), None);
}

#[test]
fn delivered_copies_stay_readable_until_replaced_or_the_box_is_razed() {
    let mut w = World::plain(1);
    let (_, reader) = street(&mut w);
    w.advance(2 * DAY);
    let until = w.box_arrival(reader).unwrap();
    assert_eq!(w.box_issue(reader), Some(1));
    let mut w = save::read(&save::write(&mut w)).unwrap();
    assert_eq!(w.box_issue(reader), Some(1));
    w.advance(until - w.now);
    assert_eq!(w.box_issue(reader), Some(2));
    w.run(Command::Clear { x: 4, y: 4 }).unwrap();
    w.advance(DAY);
    let mut w = save::read(&save::write(&mut w)).unwrap();
    assert_eq!(w.box_issue(reader), Some(2));
    w.run(Command::Clear { x: 17, y: 5 }).unwrap();
    let new_box = build(&mut w, Kind::ReadingBox, 17, 5);
    assert_eq!(w.box_issue(new_box), None);
}

#[test]
fn a_new_house_cannot_inherit_a_delivered_advertisement() {
    let mut w = World::plain(1);
    let (_, reader) = street(&mut w);
    let house = build(&mut w, Kind::House, 14, 4);
    w.buildings[house as usize].as_mut().unwrap().people = 5;
    let plea = Plea { house, what: 1, until: DAY + 90_000 };
    w.plea = Some(plea);
    w.advance(DAY + 30_000);
    assert_eq!(w.box_plea(reader), Some(plea));
    w.run(Command::Clear { x: 14, y: 4 }).unwrap();
    assert_eq!(build(&mut w, Kind::House, 14, 4), house);
    w.buildings[house as usize].as_mut().unwrap().people = 5;
    w.plea = Some(plea);
    assert_eq!(w.box_plea(reader), None);
    let w = save::read(&save::write(&mut w)).unwrap();
    assert_eq!(w.box_issue(reader), Some(1));
    assert_eq!(w.box_plea(reader), None);
}

#[test]
fn each_island_pays_once_and_only_its_own_live_notice_is_visible() {
    let mut w = World::wild(Site::Spring, 1);
    let (_, reader) = street(&mut w);
    let house = build(&mut w, Kind::House, 14, 4);
    w.buildings[house as usize].as_mut().unwrap().people = 5;
    let plea = Plea { house, what: 1, until: DAY + 90_000 };
    w.plea = Some(plea);
    w.stock[Good::Cloth as usize] = 1;
    w.visit(0);
    w.stock[Good::Cloth as usize] = 7;
    w.advance(DAY);
    assert_eq!(w.stock[Good::Cloth as usize], 7);
    assert!(w.deliveries().next().is_none());
    w.visit(1);
    assert_eq!(w.stock[Good::Cloth as usize], 0);
    assert_eq!(w.box_plea(reader), None);
    let until = w.deliveries().next().unwrap().until;
    w.visit(0);
    let mut loaded = save::read(&save::write(&mut w)).unwrap();
    loaded.catch_up(until - loaded.now);
    loaded.visit(1);
    assert_eq!(loaded.box_issue(reader), Some(loaded.paper.number));
    assert_eq!(loaded.box_plea(reader), Some(plea));
    loaded.run(Command::Grant).unwrap();
    assert_eq!(loaded.box_plea(reader), None);
    loaded.plea = Some(Plea { until: plea.until + 10_000, ..plea });
    assert_eq!(loaded.box_plea(reader), None, "an old ad cannot point at the next request");
}
