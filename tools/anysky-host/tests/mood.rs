//! What makes the people of the isles content, and what comes of it.

use libanysky::rules::goods::{self, Good};
use libanysky::rules::ideas::{self, IDEAS};
use libanysky::rules::island::{Ground, SIDE};
use libanysky::rules::mood::{comforts, zeal, COMFORTS};
use libanysky::rules::pleas::{Plea, FEAST, WISHES};
use libanysky::rules::research::TOPICS;
use libanysky::rules::{kinds, save, Command, Kind, Refused, World};

const MINUTE: u64 = 60_000;

/// Rock from edge to edge with one road, everything known and paid.
fn town() -> World {
    let mut w = World::plain(1);
    w.fields.iter_mut().enumerate().for_each(|(i, f)| {
        let (x, y) = (i as i32 % SIDE, i as i32 / SIDE);
        if (1..SIDE - 1).contains(&x) && (1..SIDE - 1).contains(&y) {
            f.ground = Ground::Rock;
        }
    });
    w.known = (1 << TOPICS.len()) - 1;
    w.anywhere = true;
    rich(&mut w);
    for x in 2..SIDE - 2 {
        let _ = w.run(Command::Road { x, y: SIDE / 2 + 2 });
    }
    w
}
fn rich(w: &mut World) {
    w.crowns = 1_000_000;
    w.stock = [400; goods::COUNT];
}
/// `along` fields from the middle, above the road.
fn build(w: &mut World, kind: Kind, along: i32) -> u16 {
    let (x, y) = (SIDE / 2 + along, SIDE / 2 + 2 - kind.size(0)[1]);
    w.run(Command::Build { kind, x, y, turn: 0 }).unwrap_or_else(|e| panic!("{kind:?}: {e:?}"));
    w.field(x, y).building - 1
}
fn pass(w: &mut World, minutes: u64) {
    for _ in 0..minutes {
        rich(w);
        w.advance(MINUTE);
    }
}
fn mood(w: &World, n: u16) -> u8 {
    w.building(n).unwrap().mood
}

#[test]
fn goods_and_quiet_are_enough_for_the_first_houses() {
    let mut w = town();
    let house = build(&mut w, Kind::House, 6);
    pass(&mut w, 5);
    assert_eq!(mood(&w, house), 80);
    assert_eq!(w.can_upgrade(house), Ok(()));
    // A loud neighbour is heard at once, a switched off one is not.
    let smith = build(&mut w, Kind::Smith, 11);
    assert_eq!((mood(&w, house), w.noise(house)), (60, Some(smith)));
    assert_eq!(w.can_upgrade(house), Err(Refused::Gloomy));
    w.run(Command::Switch { building: smith }).unwrap();
    assert_eq!(mood(&w, house), 80);
    // Four fields away nobody hears it.
    w.run(Command::Clear { x: w.building(smith).unwrap().x, y: w.building(smith).unwrap().y }).unwrap();
    build(&mut w, Kind::Smith, 12);
    assert_eq!(mood(&w, house), 80);
}

#[test]
fn a_tavern_helps_while_it_is_open_and_near() {
    let mut w = town();
    let house = build(&mut w, Kind::House, 6);
    let far = build(&mut w, Kind::House, 21);
    let tavern = build(&mut w, Kind::Tavern, 10);
    pass(&mut w, 6);
    assert_eq!((mood(&w, house), mood(&w, far)), (100, 80));
    assert_eq!(w.guests(tavern).count(), 1);
    w.run(Command::Switch { building: tavern }).unwrap();
    assert_eq!(mood(&w, house), 80);
}

#[test]
fn decorations_and_their_guest_counts_share_the_same_range() {
    for (kind, reach) in [
        (Kind::BrassLamp, 8), (Kind::SteamFountain, 8), (Kind::ClockColumn, 8),
        (Kind::AviatorStatue, 12), (Kind::AutomatonStatue, 12),
    ] {
        let mut w = town();
        if matches!(kind, Kind::AviatorStatue | Kind::AutomatonStatue) {
            assert_eq!(kind.size(0), [2, 2]);
        }
        // Measure from the edge of each footprint, one field farther on the right.
        let near = build(&mut w, Kind::House, 5 - 2 - reach);
        let far = build(&mut w, Kind::House, 5 + kind.size(0)[0] + reach + 1);
        let place = build(&mut w, kind, 5);
        assert_eq!((w.decoration_bonus(near), w.decoration_bonus(far)), (4, 0), "{kind:?}");
        assert_eq!(w.guests(place).count(), 1, "{kind:?}");
    }
}

#[test]
fn different_decorations_count_once_each() {
    let mut w = town();
    let house = build(&mut w, Kind::House, 6);
    pass(&mut w, 5);
    assert_eq!(mood(&w, house), 80);
    let lamp = build(&mut w, Kind::BrassLamp, 16);
    assert_eq!(mood(&w, house), 84);
    build(&mut w, Kind::BrassLamp, 8);
    assert_eq!(mood(&w, house), 84);
    let b = w.building(lamp).unwrap();
    w.run(Command::Clear { x: b.x, y: b.y }).unwrap();
    assert_eq!((w.decoration_bonus(house), mood(&w, house)), (4, 84));
    let fountain = build(&mut w, Kind::SteamFountain, 9);
    assert_eq!(mood(&w, house), 88);
    build(&mut w, Kind::ClockColumn, 11);
    assert_eq!((w.decoration_bonus(house), mood(&w, house)), (12, 92));
    build(&mut w, Kind::AviatorStatue, 13);
    assert_eq!(mood(&w, house), 96);
    build(&mut w, Kind::AviatorStatue, 15);
    assert_eq!(mood(&w, house), 96);
    let automaton = build(&mut w, Kind::AutomatonStatue, 20);
    assert_eq!((w.decoration_bonus(house), mood(&w, house)), (20, 100));

    let mut restored = save::read(&save::write(&mut w)).unwrap();
    assert_eq!((restored.decoration_bonus(house), mood(&restored, house)), (20, 100));
    let b = restored.building(automaton).unwrap();
    restored.run(Command::Clear { x: b.x, y: b.y }).unwrap();
    assert_eq!((restored.decoration_bonus(house), mood(&restored, house)), (16, 96));
    let b = restored.building(fountain).unwrap();
    restored.run(Command::Clear { x: b.x, y: b.y }).unwrap();
    assert_eq!((restored.decoration_bonus(house), mood(&restored, house)), (12, 92));

    build(&mut w, Kind::Tavern, 3);
    pass(&mut w, 6);
    assert_eq!(mood(&w, house), 100);
}

#[test]
fn a_strong_storm_closes_the_cinema_but_not_the_bath() {
    let mut w = town();
    for x in 2..SIDE - 2 {
        let _ = w.run(Command::Pipe { x, y: SIDE / 2 + 2 });
        let _ = w.run(Command::Cable { x, y: SIDE / 2 + 2 });
    }
    for along in [-20, -17] {
        build(&mut w, Kind::Boiler, along);
    }
    let turbine = build(&mut w, Kind::Turbine, -14);
    let (cinema, bath) = (build(&mut w, Kind::Cinema, 10), build(&mut w, Kind::Bath, 14));
    for along in [4, 6, 20, 22] {
        let n = build(&mut w, Kind::House, along);
        w.buildings[n as usize].as_mut().unwrap().level = if along < 10 { 2 } else { 1 };
    }
    // Shielded cables would hold.
    w.known &= !(1 << libanysky::rules::research::Topic::Shield as u32);
    pass(&mut w, 6);
    assert!(w.opened(cinema) && w.opened(bath) && w.building(turbine).unwrap().rate > 0);
    for _ in 0..100_000 {
        if w.storm == 3 {
            break;
        }
        rich(&mut w);
        w.advance(5000);
    }
    assert_eq!(w.storm, 3);
    assert!(!w.opened(cinema) && w.opened(bath));
}

#[test]
fn happy_people_pay_and_do_more() {
    let earned = |tavern: bool| {
        let mut w = town();
        build(&mut w, Kind::House, 6);
        if tavern {
            build(&mut w, Kind::Tavern, 10);
        }
        pass(&mut w, 6);
        let before = w.earned;
        pass(&mut w, 10);
        w.earned - before
    };
    let (less, more) = (earned(false), earned(true));
    assert!(more > less, "{less} and {more}");
    assert!((zeal(20), zeal(60), zeal(80)) == (900, 1000, 1100));
}

#[test]
fn a_wish_is_granted_and_celebrated() {
    let mut w = town();
    let houses: Vec<u16> = [6, 8, 10, 12].into_iter().map(|a| build(&mut w, Kind::House, a)).collect();
    pass(&mut w, 6);
    for _ in 0..600 {
        if w.plea.is_some() {
            break;
        }
        pass(&mut w, 1);
    }
    let plea = w.plea.expect("ten hours without a wish");
    assert!(houses.contains(&plea.house) && plea.what < 2);
    // Without the goods nothing happens.
    let wish = plea.wish();
    w.stock[wish.good as usize] = 0;
    assert_eq!(w.run(Command::Grant), Err(Refused::Missing(wish.good)));
    assert_eq!(w.plea, Some(plea));
    rich(&mut w);
    // What waste in the streets costs is not what this is about.
    let mood = |w: &World, n: u16| mood(w, n) + w.tidiness(n).1;
    let before = mood(&w, plea.house);
    w.run(Command::Grant).unwrap();
    assert_eq!(w.stock[wish.good as usize], 400 - i32::from(wish.count));
    assert_eq!(mood(&w, plea.house), before + 15);
    assert_eq!(w.run(Command::Grant), Err(Refused::Nothing));
    pass(&mut w, FEAST / MINUTE + 1);
    assert_eq!((mood(&w, plea.house), w.feast), (before, None));
    // Whoever waits long enough loses nothing.
    w.plea = Some(Plea { until: w.now + 1, ..plea });
    w.advance(MINUTE);
    assert!(w.plea.is_none_or(|p| p.until > w.now + 1));
    assert_eq!(mood(&w, plea.house), before);
}

#[test]
fn ideas_ripen_wait_and_work() {
    let mut w = town();
    build(&mut w, Kind::House, 6);
    build(&mut w, Kind::House, 8);
    let shop = build(&mut w, Kind::Makerspace, 14);
    assert_eq!(w.run(Command::Invent(3)), Err(Refused::Busy));
    pass(&mut w, 60);
    // Ripe long ago, and it is still only one.
    assert_eq!((w.sparks, w.riddle()), (600, Some(600)));
    assert!(w.spirit(shop) >= 80);
    let choices = w.choices();
    assert_eq!(choices.len(), 3);
    w.run(Command::Invent(choices[0])).unwrap();
    assert_eq!((w.sparks, w.riddle(), w.choices().len()), (0, Some(900), 0));
    while let Some(most) = w.riddle() {
        w.sparks = most;
        let list = w.choices();
        assert!(!list.is_empty() && list.iter().all(|n| !w.invented(*n)));
        w.run(Command::Invent(list[list.len() - 1])).unwrap();
    }
    assert_eq!(w.ideas.count_ones() as usize, ideas::COUNT);
    assert_eq!((w.refined(Kind::Kitchen), w.refined(Kind::Boiler), w.refined(Kind::House)), (1050, 950, 1000));
    assert!(IDEAS.iter().all(|i| !i.text.is_empty()));
}

#[test]
fn hours_at_once_or_in_pieces_and_through_files_are_the_same() {
    let make = || {
        let mut w = town();
        for along in [6, 8, 10, 24, 26, -12, -14] {
            build(&mut w, Kind::House, along);
        }
        for (kind, along) in [(Kind::Tavern, 14), (Kind::Makerspace, 18), (Kind::Condenser, -8), (Kind::Tank, -6), (Kind::Kitchen, -4), (Kind::Smith, 29)] {
            build(&mut w, kind, along);
        }
        w.advance(MINUTE);
        w
    };
    let (mut a, mut b) = (make(), make());
    a.advance(480 * MINUTE);
    for n in 0..480 {
        b.advance(MINUTE);
        if n % 7 == 0 {
            b = save::read(&save::write(&mut b)).expect("readable");
            b.anywhere = true;
        }
    }
    assert!(a.sparks > 0);
    assert!(save::write(&mut a) == save::write(&mut b));
    // A wish and a feast are kept too.
    a.plea = Some(Plea { house: 2, what: 7, until: a.now + 9 });
    let c = save::read(&save::write(&mut a)).unwrap();
    assert_eq!((c.plea, c.feast, c.ideas, c.sparks), (a.plea, a.feast, a.ideas, a.sparks));
}

#[test]
fn the_tables_belong_together() {
    for kind in kinds::ALL {
        assert_eq!(kind.leisure(), COMFORTS.iter().any(|c| c.place == Some(kind)));
    }
    assert_eq!([1, 2, 3, 4].map(|l| comforts(l).len()), [2, 4, 5, 6]);
    assert!(WISHES.iter().all(|w| w.count > 0 && w.good != Good::Iridium));
}

#[test]
fn a_better_house_takes_its_time() {
    let mut w = town();
    let house = build(&mut w, Kind::House, 6);
    pass(&mut w, 5);
    rich(&mut w);
    let (crowns, steel) = (w.crowns, w.stock[Good::Steel as usize]);
    w.run(Command::Upgrade { building: house }).unwrap();
    assert_eq!((w.crowns, w.stock[Good::Steel as usize]), (crowns - 100, steel - 4), "paid at once");
    assert_eq!(w.run(Command::Upgrade { building: house }), Err(Refused::Rebuilding), "not twice");
    w.advance(MINUTE / 2);
    let b = w.building(house).unwrap();
    assert_eq!((b.level, b.people, b.raising(w.now)), (1, 10, Some(0.5)), "they live there as before");
    // The work goes on after loading the game.
    let mut again = save::read(&save::write(&mut w)).unwrap();
    for w in [&mut w, &mut again] {
        w.advance(MINUTE / 2 - 1);
        assert_eq!(w.building(house).unwrap().level, 1);
        w.advance(1);
        assert_eq!((w.building(house).unwrap().level, w.building(house).unwrap().raise), (2, None));
    }
}

#[test]
fn tearing_down_a_scaffold_gives_everything_back() {
    let mut w = town();
    let house = build(&mut w, Kind::House, 6);
    pass(&mut w, 5);
    rich(&mut w);
    let (x, y) = (w.building(house).unwrap().x, w.building(house).unwrap().y);
    w.run(Command::Upgrade { building: house }).unwrap();
    w.run(Command::Clear { x, y }).unwrap();
    let spec = Kind::House.spec();
    assert_eq!(w.crowns, 1_000_000 + spec.crowns);
    assert_eq!(w.stock[Good::Brass as usize], 400 + spec.goods.iter().filter(|g| g.0 == Good::Brass).map(|g| i32::from(g.1)).sum::<i32>());
    // A new house in its place does not inherit the work.
    let new = build(&mut w, Kind::House, 6);
    assert_eq!(new, house);
    w.advance(2 * MINUTE);
    assert_eq!(w.building(new).unwrap().level, 1);
}
