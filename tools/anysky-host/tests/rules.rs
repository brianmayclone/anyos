//! The rules of anySky without a picture.
//!
//!   cargo +stable test --release --manifest-path tools/anysky-host/Cargo.toml

use libanysky::rules::carts::Trip;
use libanysky::rules::goods::{self, Good};
use libanysky::rules::island::{index, Ground, Top, SIDE};
use libanysky::rules::kinds::{self, Kind};
use libanysky::rules::research::{topic, Topic, TOPICS};
use libanysky::rules::trade::{Deal, Order};
use libanysky::rules::{save, space, weather, Command, Refused, World};

const SECOND: u64 = 1000;
const MINUTE: u64 = 60 * SECOND;
const HOUR: u64 = 60 * MINUTE;

/// An island of rock from edge to edge, everything known and paid.
fn rich() -> World {
    let mut w = World::plain(1);
    w.fields.iter_mut().enumerate().for_each(|(i, f)| {
        let (x, y) = (i as i32 % SIDE, i as i32 / SIDE);
        if (1..SIDE - 1).contains(&x) && (1..SIDE - 1).contains(&y) {
            f.ground = Ground::Rock;
        }
    });
    w.crowns = 1_000_000;
    w.stock = [400; goods::COUNT];
    w.known = (1 << TOPICS.len()) - 1;
    w
}

fn build(w: &mut World, kind: Kind, x: i32, y: i32) -> u16 {
    w.run(Command::Build { kind, x, y, turn: 0 }).unwrap_or_else(|e| panic!("{kind:?} at {x},{y}: {e:?}"));
    w.field(x, y).building - 1
}

fn belt(w: &mut World, x: i32, y: i32, to: u8) {
    w.run(Command::Belt { x, y, to }).unwrap();
}

/// Enough hands for every machine.
fn settle(w: &mut World) {
    for n in 0..w.buildings.len() {
        if let Some(b) = w.buildings[n].as_mut().filter(|b| b.kind == Kind::House) {
            b.people = libanysky::rules::people::beds(b.level);
        }
    }
    // Any change makes the world count again.
    w.run(Command::Road { x: 2, y: 2 }).unwrap();
}

#[test]
fn every_good_has_a_source_and_a_use() {
    let recipes = || kinds::KINDS.iter().filter_map(|k| k.recipe.as_ref())
        .chain(kinds::ALL.iter().flat_map(|&kind| libanysky::rules::crops::alternatives(kind)));
    for good in goods::ALL {
        // New land is made of these.
        if matches!(good, Good::Spoil | Good::Stone | Good::Soil) {
            assert!(!good.traded() && recipes().any(|r| r.gives.iter().any(|t| t.0 == good)));
            continue;
        }
        // Iridium only comes from the asteroids.
        assert!(good == Good::Iridium || recipes().any(|r| r.gives.iter().any(|t| t.0 == good)), "nobody makes {good:?}");
        // Protection is applied by the tractor to the field between harvests.
        let used = good == Good::Spray || recipes().any(|r| r.takes.iter().any(|t| t.0 == good))
            || kinds::KINDS.iter().any(|k| k.goods.iter().any(|t| t.0 == good))
            || space::ALL.iter().any(|m| m.plan().goods.iter().any(|t| t.0 == good))
            || libanysky::rules::people::NEEDS.iter().any(|t| t.0 == good);
        assert!(used, "nobody needs {good:?}");
    }
}

#[test]
fn research_can_be_finished_in_order() {
    // Everything a topic costs must be possible before it is known.
    let mut known = 0u64;
    for _ in 0..TOPICS.len() {
        for (n, t) in TOPICS.iter().enumerate() {
            let open = |k: &kinds::Spec| k.needs.is_none_or(|t| known & 1 << t as u32 != 0);
            let fuel = known & 1 << Topic::Orbitals as u32 != 0;
            let made = |g: Good| (g == Good::Iridium && fuel) || kinds::KINDS.iter().any(|k| open(k) && k.recipe.as_ref().is_some_and(|r| r.gives.iter().any(|t| t.0 == g)));
            if t.after.is_none_or(|a| known & 1 << a as u32 != 0) && t.goods.iter().all(|g| made(g.0)) {
                known |= 1 << n;
            }
        }
    }
    assert_eq!(known, (1 << TOPICS.len()) - 1);
}

#[test]
fn voltage_research_survives_a_save_during_and_after_the_last_study() {
    let mut w = rich();
    build(&mut w, Kind::Lab, 4, 4);
    w.known = 1 << Topic::Mechanics as u8;
    assert_eq!(w.run(Command::Study(Topic::MediumVoltage)), Err(Refused::Unknown));
    for t in [Topic::LowVoltage, Topic::MediumVoltage, Topic::HighVoltage] {
        w.run(Command::Study(t)).unwrap();
        let (_, _, until) = w.studying.unwrap();
        w = save::read(&save::write(&mut w)).unwrap();
        assert!(!w.knows(t));
        w.advance(until - w.now);
        assert!(w.knows(t));
    }
    let again = save::read(&save::write(&mut w)).unwrap();
    assert!(again.knows(Topic::HighVoltage));
    assert_eq!(again.known, w.known);
}

#[test]
fn belts_feed_a_chain_at_full_speed() {
    let mut w = rich();
    // Condenser -> tank -> kitchen, and a second condenser for the kitchen.
    build(&mut w, Kind::Condenser, 4, 4);
    belt(&mut w, 6, 4, 0);
    build(&mut w, Kind::Tank, 7, 4);
    belt(&mut w, 9, 4, 0);
    build(&mut w, Kind::Kitchen, 10, 4);
    belt(&mut w, 12, 5, 2);
    let c = build(&mut w, Kind::Condenser, 12, 6);
    // It gives upwards onto the belt that leads into the kitchen.
    assert!(w.building(c).is_some());
    for i in 0..4 {
        build(&mut w, Kind::House, 4 + 3 * i, 20);
    }
    settle(&mut w);
    w.advance(2 * MINUTE);
    let kitchen = w.field(10, 4).building - 1;
    w.buildings[kitchen as usize].as_mut().unwrap().done[0] = 0;
    let mut eaten = 0;
    // Take the food away by hand, as a cart would.
    for _ in 0..60 {
        w.advance(10 * SECOND);
        let b = w.buildings[kitchen as usize].as_mut().unwrap();
        eaten += b.done[0];
        b.done[0] = 0;
        // The kitchen may have waited for room.
        w.run(Command::Switch { building: kitchen }).unwrap();
        w.run(Command::Switch { building: kitchen }).unwrap();
    }
    assert!((95..=101).contains(&eaten), "10 a minute expected, 100 in ten minutes, not {eaten}");
}

#[test]
fn carts_supply_what_lies_at_the_road() {
    let mut w = World::plain(3);
    w.crowns = 5000;
    let y = SIDE / 2 + 2;
    build(&mut w, Kind::Condenser, SIDE / 2 - 5, y + 1);
    build(&mut w, Kind::Tank, SIDE / 2 + 3, y + 1);
    build(&mut w, Kind::Kitchen, SIDE / 2 + 3, y - 2);
    build(&mut w, Kind::House, SIDE / 2 - 5, y - 2);
    w.advance(10 * MINUTE);
    assert!(w.made[Good::Food as usize] > 20, "{:?}", w.made);
    assert!(w.people(1) >= 6);
    assert!(w.earned > 0);
}

/// All goods that are anywhere.
fn total(w: &World, good: Good) -> i64 {
    let mut n = i64::from(w.stock[good as usize]);
    for (_, b) in w.all() {
        if let Some(r) = &b.kind.spec().recipe {
            n += r.takes.iter().zip(b.has).filter(|t| t.0 .0 == good).map(|t| i64::from(t.1)).sum::<i64>();
            n += r.gives.iter().zip(b.done).filter(|t| t.0 .0 == good).map(|t| i64::from(t.1)).sum::<i64>();
        }
        n += b.carts.iter().filter_map(|c| c.load).filter(|l| l.0 == good).map(|l| i64::from(l.1)).sum::<i64>();
    }
    n += w.trains.iter().flatten().map(|t| i64::from(t.load[good as usize])).sum::<i64>();
    n + w.fields.iter().filter(|f| f.item.is_some_and(|t| t.good == good)).count() as i64
}

#[test]
fn nothing_is_lost_on_the_way() {
    let mut w = factory(40);
    let before = total(&w, Good::Scrap) - w.made[Good::Scrap as usize] as i64;
    w.advance(HOUR);
    // Two pieces of scrap became one of steel in every finished or begun round.
    let begun = w.all().filter(|(_, b)| b.kind == Kind::Sorter && b.work.is_some()).count() as i64;
    let used = 2 * (w.made[Good::Steel as usize] as i64 + begun);
    assert!(used > 100, "the sorters stood still");
    assert_eq!(total(&w, Good::Scrap) - w.made[Good::Scrap as usize] as i64 + used, before + 2 * begun_at_start(40));
}
fn begun_at_start(size: usize) -> i64 {
    factory(size).all().filter(|(_, b)| b.kind == Kind::Sorter && b.work.is_some()).count() as i64
}

/// Rows of machines on both sides of roads with pipes above, a depot for
/// every dozen of them.
fn factory(size: usize) -> World {
    let mut w = rich();
    w.anywhere = true;
    let kinds = [
        Kind::Depot, Kind::Condenser, Kind::Tank, Kind::Catcher, Kind::Sorter, Kind::Boiler, Kind::Press, Kind::Kitchen,
        Kind::Foundry, Kind::GearShop, Kind::House, Kind::Tank, Kind::Condenser, Kind::House, Kind::Smith, Kind::Press,
    ];
    let mut made = 0;
    for row in 0..8 {
        let y = 2 + row * 7;
        for x in 2..SIDE - 2 {
            let _ = w.run(Command::Road { x, y: y + 3 });
            let _ = w.run(Command::Pipe { x, y: y + 3 });
        }
        for upper in [true, false] {
            let mut x = 3;
            while x < SIDE - 5 && made < size {
                let kind = kinds[made % kinds.len()];
                let [wide, high] = kind.spec().size;
                w.crowns = 1_000_000;
                w.stock = [400; goods::COUNT];
                let at = if upper { y + 3 - high } else { y + 4 };
                if w.run(Command::Build { kind, x, y: at, turn: 0 }).is_ok() {
                    made += 1;
                    x += wide;
                } else {
                    x += 1;
                }
            }
        }
    }
    w.stock = [150; goods::COUNT];
    w.anywhere = false;
    w.advance(1);
    w
}

#[test]
fn time_in_pieces_is_the_same_as_at_once() {
    let mut a = factory(60);
    let mut b = factory(60);
    a.advance(8 * HOUR);
    let mut rest = 8 * HOUR;
    let mut step = 1;
    while rest > 0 {
        let t = step.min(rest);
        b.advance(t);
        rest -= t;
        step = step * 7 % 100_003 + 1;
    }
    assert_eq!(save::write(&mut a), save::write(&mut b));
}

#[test]
fn a_saved_world_goes_on_as_if_nothing_happened() {
    let mut a = factory(60);
    a.advance(37 * MINUTE + 123);
    let bytes = save::write(&mut a);
    let mut b = save::read(&bytes).expect("readable");
    assert_eq!(bytes, save::write(&mut b));
    a.advance(3 * HOUR);
    b.advance(3 * HOUR);
    assert_eq!(a.stock, b.stock);
    assert_eq!(a.made, b.made);
    assert_eq!(a.crowns, b.crowns);
}

#[test]
fn damaged_files_are_refused_and_never_crash() {
    let mut w = factory(30);
    w.advance(5 * MINUTE);
    let good = save::write(&mut w);
    for cut in 0..good.len().min(400) {
        assert!(save::read(&good[..cut]).is_none());
    }
    let sum = |b: &mut Vec<u8>| {
        let n = b.len() - 4;
        let s = b[..n].iter().fold(0x811C_9DC5u32, |h, b| (h ^ u32::from(*b)).wrapping_mul(0x0100_0193));
        b[n..].copy_from_slice(&s.to_le_bytes());
    };
    // Also with a fitting checksum, as somebody could make one.
    let mut h = 1u32;
    for _ in 0..3000 {
        h = libanysky::math::hash(h);
        let mut bad = good.clone();
        let at = 8 + h as usize % (bad.len() - 12);
        bad[at] ^= 1 << (h >> 29);
        sum(&mut bad);
        if let Some(mut w) = save::read(&bad) {
            w.advance(MINUTE);
        }
    }
}

#[test]
fn eight_hours_of_a_large_factory_take_less_than_5_seconds() {
    let mut w = factory(600);
    let count = w.all().count();
    let start = std::time::Instant::now();
    let events = w.catch_up(20 * HOUR);
    let took = start.elapsed();
    println!("{count} buildings, 20 h: {took:?}, {events} ms passed");
    let mut w = factory(600);
    w.known &= !(1 << Topic::LongShift as u32);
    let start = std::time::Instant::now();
    assert_eq!(w.catch_up(20 * HOUR), 8 * HOUR);
    let took = start.elapsed();
    println!("{count} buildings, 8 h: {took:?}, made {:?}", w.made);
    if !cfg!(debug_assertions) {
        assert!(took.as_secs_f32() < 5.0, "{took:?}");
    }
}

#[test]
fn steam_ignores_storms_and_current_does_not() {
    let mut w = rich();
    build(&mut w, Kind::Boiler, 4, 4);
    build(&mut w, Kind::Foundry, 8, 4);
    build(&mut w, Kind::Wind, 4, 10);
    build(&mut w, Kind::DustTrap, 8, 10);
    for x in 6..8 {
        w.run(Command::Pipe { x, y: 4 }).unwrap();
        w.run(Command::Cable { x, y: 10 }).unwrap();
    }
    w.known &= !(1 << Topic::Shield as u32);
    // The first strong storm of this world.
    let slot = (1..).find(|n| weather::storm_in(1, *n).is_some_and(|s| s.2 == 3)).unwrap();
    let (begin, end, _) = weather::storm_in(1, slot).unwrap();
    let at = |w: &World, x, y| w.building(w.field(x, y).building - 1).unwrap().rate;
    let feed = |w: &mut World| {
        for (x, y) in [(4, 4), (8, 4)] {
            let n = w.field(x, y).building as usize - 1;
            w.buildings[n].as_mut().unwrap().has = [500, 500, 0];
        }
        w.run(Command::Road { x: 20, y: 20 }).unwrap();
        w.run(Command::Clear { x: 20, y: 20 }).unwrap();
    };
    w.advance(begin - 30 * SECOND);
    feed(&mut w);
    w.advance(20 * SECOND);
    assert!(at(&w, 8, 4) > 0 && at(&w, 8, 10) > 0);
    w.advance(30 * SECOND);
    assert_eq!(w.storm, 3);
    assert!(at(&w, 8, 4) > 0, "steam goes on");
    assert_eq!(at(&w, 8, 10), 0, "current is gone");
    w.advance(end + 10 * SECOND - w.now);
    assert!(at(&w, 8, 10) > 0, "it starts again by itself");
}

#[test]
fn what_is_taken_down_is_given_back() {
    let mut w = World::plain(5);
    let (crowns, stock) = (w.crowns, w.stock);
    let (x, y) = (SIDE / 2 + 3, SIDE / 2 + 3);
    for kind in [Kind::Tank, Kind::Kitchen, Kind::Boiler, Kind::Sorter, Kind::Lab] {
        w.run(Command::Build { kind, x, y, turn: 0 }).unwrap();
        w.run(Command::Clear { x, y }).unwrap();
        assert_eq!((w.crowns, w.stock), (crowns, stock), "{kind:?}");
    }
    assert_eq!(w.run(Command::Clear { x: SIDE / 2 - 1, y: SIDE / 2 + 3 }), Err(Refused::Busy), "the last depot stays");
}

#[test]
fn an_empty_island_can_always_begin_again() {
    let mut w = World::plain(6);
    w.crowns = 5;
    w.stock = [0; goods::COUNT];
    let y = SIDE / 2 + 2;
    build(&mut w, Kind::Condenser, SIDE / 2 - 5, y + 1);
    build(&mut w, Kind::Tank, SIDE / 2 + 3, y + 1);
    build(&mut w, Kind::Press, SIDE / 2 + 3, y - 2);
    w.advance(30 * MINUTE);
    assert!(w.stock[Good::Briquette as usize] > 0, "{:?}", w.stock);
}

#[test]
fn traders_follow_the_orders() {
    let mut w = rich();
    let y = SIDE / 2 + 2;
    w.fields[index(SIDE / 2 + 9, y + 1)].ground = Ground::Sky;
    build(&mut w, Kind::Dock, SIDE / 2 + 6, y);
    w.run(Command::Trade { good: Good::Gear, order: Order { deal: Deal::Sell, level: 380 } }).unwrap();
    w.run(Command::Trade { good: Good::Glass, order: Order { deal: Deal::Buy, level: 430 } }).unwrap();
    let crowns = w.earned;
    w.advance(MINUTE);
    assert!(w.stock[Good::Gear as usize] < 400 && w.stock[Good::Glass as usize] > 400, "{:?}", w.stock);
    assert!(w.earned >= crowns);
}

#[test]
fn carts_come_home_when_their_goal_is_gone() {
    let mut w = World::plain(3);
    let y = SIDE / 2 + 2;
    let n = build(&mut w, Kind::Tank, SIDE / 2 + 3, y + 1);
    let water = total(&w, Good::Water);
    while !w.all().any(|(_, b)| b.carts.iter().any(|c| c.trip == Trip::Out && c.other == n)) {
        w.advance(100);
    }
    w.run(Command::Clear { x: SIDE / 2 + 3, y: y + 1 }).unwrap();
    w.advance(MINUTE);
    assert_eq!(total(&w, Good::Water), water);
}

#[test]
fn a_splitter_gives_in_turn() {
    let mut w = rich();
    build(&mut w, Kind::Condenser, 4, 4);
    belt(&mut w, 6, 4, 0);
    w.run(Command::Splitter { x: 7, y: 4, to: 0 }).unwrap();
    // Three tanks on three sides, each over one belt.
    for (x, y, to, tx, ty) in [(8, 4, 0, 9, 4), (7, 3, 3, 7, 1), (7, 5, 1, 7, 6)] {
        belt(&mut w, x, y, to);
        build(&mut w, Kind::Tank, tx, ty);
    }
    for n in 0..5 {
        build(&mut w, Kind::House, 10 + 3 * n, 20);
    }
    settle(&mut w);
    w.advance(3 * MINUTE);
    let got: Vec<u16> = w.all().filter(|(_, b)| b.kind == Kind::Tank).map(|(_, b)| b.done[0] + b.has[0]).collect();
    assert!(got.iter().all(|n| *n >= 5), "{got:?}");
}

#[test]
fn platforms_grow_from_the_island_only() {
    let mut w = World::plain(1);
    assert_eq!(w.run(Command::Platform { x: 5, y: 5 }), Err(Refused::Apart));
    let x = (SIDE / 2..SIDE).find(|x| w.field(*x, SIDE / 2).ground == Ground::Sky).unwrap();
    w.run(Command::Platform { x, y: SIDE / 2 }).unwrap();
    assert_eq!(w.field(x, SIDE / 2).ground, Ground::Deck);
    assert_eq!(w.field(x, SIDE / 2).top, Top::Free);
}

#[test]
fn topics_have_their_numbers() {
    for n in 0..TOPICS.len() as u8 {
        assert_eq!(topic(n).map(|t| t as u8), Some(n));
    }
    for (n, k) in kinds::ALL.iter().enumerate() {
        assert_eq!(*k as usize, n);
    }
    for (n, g) in goods::ALL.iter().enumerate() {
        assert_eq!(*g as usize, n);
    }
}

#[test]
fn machines_leave_water_to_the_residents() {
    let mut w = World::plain(1);
    let m = SIDE / 2;
    for x in m - 14..m + 12 {
        let _ = w.run(Command::Road { x, y: m + 2 });
    }
    build(&mut w, Kind::Condenser, m - 4, m);
    for x in [m - 6, m - 8, m - 10] {
        build(&mut w, Kind::Tank, x, m);
    }
    for x in [m + 2, m + 4, m + 6] {
        build(&mut w, Kind::House, x, m);
    }
    w.stock[Good::Food as usize] = 180;
    w.advance(20 * MINUTE);
    // One condenser is far too little for three tanks, and yet nobody is thirsty.
    assert_eq!(w.people(1), 30);
    assert!(w.all().filter(|(_, b)| b.kind == Kind::House).all(|(_, b)| b.content & 1 == 1));
}

/// What the list of buildings tells must be what really happens.
#[test]
fn figures_are_true() {
    let mut w = World::plain(1);
    w.anywhere = true;
    let m = SIDE / 2;
    w.run(Command::Build { kind: Kind::Condenser, x: m, y: m + 6, turn: 0 }).unwrap();
    let n = w.all().find(|(_, b)| b.kind == Kind::Condenser).unwrap().0;
    let b = w.building(n).unwrap();
    // One drop in 3 seconds, as fast as there are hands.
    assert_eq!((b.a_minute(Good::Water), w.busy(n)), (200 * u32::from(b.rate) / 1000, Some(b.rate)));
    let (made, told) = (w.made[Good::Water as usize], b.a_minute(Good::Water));
    w.advance(MINUTE);
    let made = (w.made[Good::Water as usize] - made) as u32 * 10;
    assert!(told > 0 && made.abs_diff(told) <= 10, "{made} made, {told} told");
    w.run(Command::Switch { building: n }).unwrap();
    assert_eq!((w.building(n).unwrap().a_minute(Good::Water), w.busy(n)), (0, Some(0)));
}
