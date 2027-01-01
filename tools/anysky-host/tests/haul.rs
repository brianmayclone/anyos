//! The trucks of the construction company: every load leaves the stock once and
//! arrives once, or comes back, whatever happens on the way.

use libanysky::rules::earth::Task;
use libanysky::rules::goals::trouble;
use libanysky::rules::haul::{spec, MATERIAL, UNLOAD};
use libanysky::rules::island::{index, Ground, Top, SIDE};
use libanysky::rules::reclaim::Fill;
use libanysky::rules::research::{Topic, TOPICS};
use libanysky::rules::{goods, save, Command, Good, Kind, Refused, World};

/// A plate of rock with a depot in the middle. The sky begins at x = 52.
fn world() -> World {
    let mut w = World::plain(3);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let rock = (12..52).contains(&x) && (24..40).contains(&y);
            w.fields[index(x, y)].ground = if rock { Ground::Rock } else { Ground::Sky };
        }
    }
    (w.crowns, w.stock, w.known) = (1_000_000, [500; goods::COUNT], (1 << TOPICS.len()) - 1);
    w.anywhere = true;
    w
}
fn yard(w: &mut World, x: i32, y: i32, level: u8) -> u16 {
    w.run(Command::Build { kind: Kind::Digger, x, y, turn: 0 }).unwrap();
    let n = w.field(x, y).building - 1;
    (1..level).for_each(|_| w.run(Command::UpgradeDigger(n)).unwrap());
    n
}
fn pass(w: &mut World, ms: u64) {
    w.hands = [1000; 4];
    w.buildings.iter_mut().flatten().filter(|b| b.kind == Kind::Digger).for_each(|b| b.has[0] = 4);
    w.advance(ms);
}
fn fill(w: &World) -> Option<&Fill> {
    w.digs.iter().find_map(|d| if let Task::Fill(f) = &d.task { Some(f) } else { None })
}
fn stock(w: &World) -> [i32; 3] {
    MATERIAL.map(|g| w.stock[g as usize])
}
/// What the order still takes, in the order of `MATERIAL`.
fn needs(w: &World) -> [i32; 3] {
    fill(w).map_or([0; 3], |f| f.needs().map(|n| n.1 as i32))
}
/// Stock, site and trucks together.
fn owned(w: &World) -> [i32; 3] {
    let mut all = stock(w);
    for f in fill(w) {
        for k in 0..3 {
            all[k] += i32::from(f.delivered[k]) + f.trucks.iter().map(|t| i32::from(t.load[k])).sum::<i32>();
        }
    }
    all
}

/// Every half second of a whole order, with every model: nothing appears or
/// vanishes, a saved game is the same, and calling off returns all that is
/// not in a finished field.
#[test]
fn no_load_is_lost_or_counted_twice_at_any_moment() {
    for level in 1..=4 {
        let mut w = world();
        yard(&mut w, 40, 35, level);
        w.run(Command::Reclaim { from: [52, 26], to: [56, 30], rise: 2 }).unwrap();
        let (start, whole) = (stock(&w), needs(&w));
        let bills: Vec<(u16, [i32; 3])> = fill(&w).map(|f| f.plots.iter().map(|p| (p.0, f.bill(p).map(|b| i32::from(b.1)))).collect()).unwrap();
        assert!(whole[1] > 0);
        // Out, tipping, back.
        let mut seen = [false; 3];
        let mut ticks = 0;
        while !w.digs.is_empty() {
            pass(&mut w, 500);
            ticks += 1;
            assert!(ticks < 2400, "level {level}: never finished");
            let (left, mine) = (needs(&w), owned(&w));
            assert_eq!([0, 1, 2].map(|k| start[k] - mine[k]), [0, 1, 2].map(|k| whole[k] - left[k]), "level {level}, tick {ticks}");
            for t in w.trucks() {
                assert!(t.load.iter().map(|n| u16::from(*n)).sum::<u16>() <= u16::from(spec(level).capacity));
                seen[if w.now >= t.until { 2 } else if t.until - w.now <= UNLOAD { 1 } else { 0 }] = true;
            }
            assert!(w.trucks().count() <= usize::from(spec(level).trucks));

            let bytes = save::write(&mut w);
            let mut again = save::read(&bytes).unwrap_or_else(|| panic!("level {level}, tick {ticks}: unreadable"));
            assert_eq!((&again.digs, again.stock), (&w.digs, w.stock));
            if again.digs.is_empty() { continue; }
            again.run(Command::DropDig(0)).unwrap();
            let mut back = start;
            for (i, bill) in &bills {
                if w.fields[usize::from(*i)].made {
                    (0..3).for_each(|k| back[k] -= bill[k]);
                }
            }
            assert_eq!(stock(&again), back, "level {level}, tick {ticks}: called off");
            // No arrival is left behind that could pay out again.
            pass(&mut again, 60_000);
            assert_eq!(stock(&again), back);
        }
        assert_eq!(seen, [true; 3], "level {level}");
        assert_eq!([0, 1, 2].map(|k| start[k] - stock(&w)[k]), whole);
    }
}

#[test]
fn a_game_loaded_on_the_way_goes_on_as_if_nothing_had_happened() {
    let mut w = world();
    yard(&mut w, 40, 35, 2);
    w.run(Command::Reclaim { from: [52, 26], to: [59, 33], rise: 1 }).unwrap();
    while !w.trucks().any(|t| t.load != [0; 3] && w.now < t.until) {
        pass(&mut w, 500);
    }
    let mut again = save::read(&save::write(&mut w)).unwrap();
    for _ in 0..600 {
        pass(&mut w, 1000);
        pass(&mut again, 1000);
        assert_eq!((&again.digs, stock(&again)), (&w.digs, stock(&w)));
    }
    assert!(w.digs.is_empty());
}

#[test]
fn a_file_with_a_load_too_many_is_refused() {
    let mut w = world();
    yard(&mut w, 40, 35, 1);
    w.run(Command::Reclaim { from: [52, 26], to: [53, 27], rise: 0 }).unwrap();
    while w.trucks().next().is_none() {
        pass(&mut w, 500);
    }
    let mut tamper = |change: fn(&mut Fill)| {
        let mut w = save::read(&save::write(&mut w)).unwrap();
        let Task::Fill(f) = &mut w.digs[0].task else { panic!() };
        change(f);
        save::read(&save::write(&mut w)).is_none()
    };
    assert!(!tamper(|_| {}));
    assert!(tamper(|f| f.trucks.push(f.trucks[0].clone())), "the same truck twice");
    assert!(tamper(|f| f.trucks.clear()), "an arrival without a truck");
    assert!(tamper(|f| f.trucks[0].slot = 1), "a truck that level I does not have");
    assert!(tamper(|f| f.trucks[0].load = [9, 0, 0]), "more than it can carry");
    assert!(tamper(|f| f.delivered = [8, 0, 4]), "more than the order takes");
}

#[test]
fn a_yard_that_goes_leaves_its_loads_in_the_stock() {
    let mut w = world();
    yard(&mut w, 40, 35, 1);
    let second = yard(&mut w, 44, 35, 2);
    w.run(Command::Reclaim { from: [52, 26], to: [59, 33], rise: 0 }).unwrap();
    while w.trucks().filter(|t| t.yard == second && t.load != [0; 3]).count() < 2 {
        pass(&mut w, 500);
    }
    let before = owned(&w);
    w.run(Command::Clear { x: 44, y: 35 }).unwrap();
    assert!(w.trucks().all(|t| t.yard != second) && w.trucks().next().is_some());
    assert_eq!(owned(&w), before);
    // A new yard in the same place does not inherit an old arrival.
    assert_eq!(yard(&mut w, 44, 35, 1), second);
    let whole = needs(&w);
    let before = owned(&w);
    for _ in 0..120 {
        pass(&mut w, 1000);
        let (left, mine) = (needs(&w), owned(&w));
        assert_eq!([0, 1, 2].map(|k| before[k] - mine[k]), [0, 1, 2].map(|k| whole[k] - left[k]));
    }
    save::read(&save::write(&mut w)).expect("readable");
}

/// The table in the plan: 20 fields of road let level I bring some 40 goods a
/// minute, 40 fields only 22. A depot at the shore brings more than it digs.
#[test]
fn a_depot_near_the_shore_pays() {
    let goods_a_minute = |depot: i32| {
        let mut w = world();
        let old: Vec<u16> = w.all().filter(|(_, b)| b.kind == Kind::Depot).map(|b| b.0).collect();
        w.run(Command::Build { kind: Kind::Depot, x: depot, y: 25, turn: 0 }).unwrap();
        for n in old {
            let b = w.building(n).unwrap();
            let (x, y) = (b.x, b.y);
            w.run(Command::Clear { x, y }).unwrap();
        }
        for f in (12..52).map(|x| index(x, 28)) {
            if w.fields[f].building == 0 {
                w.fields[f].top = Top::Road;
            }
        }
        yard(&mut w, 40, 35, 1);
        w.stock = [500; goods::COUNT];
        w.run(Command::Reclaim { from: [52, 28], to: [59, 28], rise: 0 }).unwrap();
        pass(&mut w, 5000);
        let t = w.trucks().next().unwrap();
        let trip = 2 * u64::from(*t.times.last().unwrap()) + UNLOAD;
        let n: u64 = t.load.iter().map(|n| u64::from(*n)).sum();
        for _ in 0..40 {
            pass(&mut w, 1000);
        }
        (n * 60_000 / trip, w.fields.iter().filter(|f| f.made).count())
    };
    let (near, middle, far) = (goods_a_minute(47), goods_a_minute(30), goods_a_minute(13));
    assert!((36..=46).contains(&middle.0) && (20..=26).contains(&far.0), "{near:?} {middle:?} {far:?}");
    assert!(near.0 > 60 && near.1 > far.1, "{near:?} {middle:?} {far:?}");
}

#[test]
fn trucks_ford_a_stream_and_cross_a_shore_that_is_built_up() {
    let mut w = world();
    let n = yard(&mut w, 40, 35, 1);
    for y in 24..40 {
        w.fields[index(50, y)].ground = Ground::Water;
        w.fields[index(50, y)].level = w.level(50, y);
    }
    w.run(Command::Reclaim { from: [52, 26], to: [53, 27], rise: 0 }).unwrap();
    pass(&mut w, 5000);
    let t = w.trucks().next().expect("a way through the stream");
    assert!(t.route.iter().any(|i| i32::from(*i) % SIDE == 50));
    (0..180).for_each(|_| pass(&mut w, 1000));
    assert!(w.digs.is_empty());

    // A wall of houses along the whole shore.
    let mut w = world();
    yard(&mut w, 40, 35, 1);
    for y in (24..40).step_by(2) {
        w.run(Command::Build { kind: Kind::House, x: 50, y, turn: 0 }).unwrap();
    }
    w.run(Command::Reclaim { from: [52, 26], to: [53, 27], rise: 0 }).unwrap();
    (0..180).for_each(|_| pass(&mut w, 1000));
    assert!(w.digs.is_empty());

    // Only the sky is too wide, and the yard says so.
    let mut w = world();
    yard(&mut w, 40, 35, 1);
    for y in 24..40 {
        w.fields[index(48, y)].ground = Ground::Sky;
    }
    w.run(Command::Reclaim { from: [52, 26], to: [53, 27], rise: 0 }).unwrap();
    pass(&mut w, 20_000);
    assert!(w.cut_off() && w.trucks().next().is_none());
    assert_eq!(trouble(&w, n), Some(("Kein Weg vom Lager zur Baustelle", None)));
    assert_eq!(stock(&w), [500; 3]);
}

#[test]
fn every_yard_is_refitted_on_its_own_and_only_after_research() {
    let mut w = world();
    let (a, b) = (yard(&mut w, 40, 35, 1), yard(&mut w, 44, 35, 1));
    let known = w.known;
    for (level, topic) in [(2, Topic::Bucket), (3, Topic::Wheel), (4, Topic::Walking)] {
        w.known = known & !(1 << topic as u32);
        assert_eq!(w.run(Command::UpgradeDigger(a)), Err(Refused::Unknown));
        w.known = known;
        let m = spec(level);
        let missing = m.goods[0].0;
        let had = core::mem::take(&mut w.stock[missing as usize]);
        assert_eq!(w.run(Command::UpgradeDigger(a)), Err(Refused::Missing(missing)));
        w.stock[missing as usize] = had;
        let before = (w.crowns, w.stock);
        w.run(Command::UpgradeDigger(a)).unwrap();
        assert_eq!(before.0 - w.crowns, m.crowns);
        for g in goods::ALL {
            let price = m.goods.iter().find(|p| p.0 == g).map_or(0, |p| i32::from(p.1));
            assert_eq!(before.1[g as usize] - w.stock[g as usize], price, "{g:?}");
        }
        assert_eq!((w.building(a).unwrap().level, w.building(b).unwrap().level), (level, 1));
    }
    assert_eq!(w.run(Command::UpgradeDigger(a)), Err(Refused::Nothing));
    let depot = w.all().find(|(_, b)| b.kind == Kind::Depot).unwrap().0;
    assert_eq!(w.run(Command::UpgradeDigger(depot)), Err(Refused::Nothing));

    // An order beyond level I waits once the large yard is gone.
    w.run(Command::Reclaim { from: [52, 26], to: [59, 33], rise: 6 }).unwrap();
    w.run(Command::Clear { x: 40, y: 35 }).unwrap();
    (0..60).for_each(|_| pass(&mut w, 1000));
    assert!(w.fields.iter().all(|f| !f.made));
    assert_eq!(trouble(&w, b), Some(("Der Auftrag braucht eine höhere Ausbaustufe", None)));
    w.run(Command::UpgradeDigger(b)).unwrap();
    assert!(w.too_small(2));
    w.run(Command::UpgradeDigger(b)).unwrap();
    (0..400).for_each(|_| pass(&mut w, 1000));
    assert!(w.digs.is_empty());
    assert!(w.stock[Good::Spoil as usize] < 500);
}
