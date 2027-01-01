//! New land of stone and earth: as high as it was ordered, paid load by load,
//! with streams that run on across it, and all of it can be taken back.

use libanysky::rules::earth::Task;
use libanysky::rules::island::{index, Ground, SIDE};
use libanysky::rules::land::BASE;
use libanysky::rules::research::TOPICS;
use libanysky::rules::sites::Site;
use libanysky::rules::{goods, save, Command, Good, Kind, Refused, World};

const MATERIAL: [Good; 3] = [Good::Stone, Good::Soil, Good::Spoil];

fn rich(w: &mut World) {
    (w.crowns, w.stock, w.known) = (1_000_000, [500; goods::COUNT], (1 << TOPICS.len()) - 1);
}
/// A plate of rock, 24 by 16 fields, with an excavator and hands to run it.
fn world() -> World {
    let mut w = World::plain(3);
    for y in 24..40 {
        for x in 20..44 {
            w.fields[index(x, y)].ground = Ground::Rock;
        }
    }
    for y in 0..SIDE {
        for x in 0..SIDE {
            if !((20..44).contains(&x) && (24..40).contains(&y)) {
                w.fields[index(x, y)].ground = Ground::Sky;
            }
        }
    }
    rich(&mut w);
    w.anywhere = true;
    w.run(Command::Build { kind: Kind::Digger, x: 26, y: 35, turn: 0 }).unwrap();
    w
}
fn work(w: &mut World, seconds: u64) {
    for _ in 0..seconds.div_ceil(20) {
        w.hands = [1000; 4];
        for good in [Good::Briquette, Good::Water, Good::Food] {
            w.stock[good as usize] = 200;
        }
        let digger = w.buildings.iter_mut().flatten().find(|b| b.kind == Kind::Digger).unwrap();
        digger.has[0] = 4;
        w.advance(20_000);
    }
}
fn reclaim(w: &mut World, from: [i32; 2], to: [i32; 2], rise: i8) -> Result<(), Refused> {
    w.run(Command::Reclaim { from, to, rise })
}
fn material(w: &World) -> i32 {
    MATERIAL.iter().map(|g| w.stock[*g as usize]).sum()
}

#[test]
fn a_field_and_a_house_stand_two_steps_above_the_shore() {
    let mut w = world();
    reclaim(&mut w, [44, 26], [55, 35], 2).unwrap();
    let Task::Fill(fill) = w.digs[0].task.clone() else { panic!() };
    let needs = fill.needs();
    assert_eq!((needs[0], needs[2]), ((Good::Stone, 240), (Good::Soil, 120)));
    assert!(needs[1].1 > 200 && needs[1].1 <= 240, "{needs:?}");
    let (before, tons) = (w.stock, w.weight().0);
    work(&mut w, 1500);
    assert!(w.digs.is_empty(), "{} steps left", w.steps_left(&w.digs[0]));
    // Exactly what was announced, a ton for every field.
    for (good, n) in needs {
        assert_eq!(before[good as usize] - w.stock[good as usize], n as i32, "{good:?}");
    }
    assert_eq!(w.weight().0 - tons, 120);
    // Up in steps of one, then level.
    assert_eq!((0..5).map(|k| w.level(44 + k, 30)).collect::<Vec<_>>(), [BASE, BASE + 1, BASE + 2, BASE + 2, BASE + 2]);
    w.anywhere = false;
    w.run(Command::Build { kind: Kind::Acre, x: 47, y: 27, turn: 0 }).unwrap();
    w.run(Command::Build { kind: Kind::House, x: 52, y: 27, turn: 0 }).unwrap();
    w.run(Command::Road { x: 45, y: 30 }).unwrap();
    assert_eq!(w.floor(w.building(w.field(52, 27).building - 1).unwrap()), BASE + 2);
}

#[test]
fn every_height_is_kept_within_its_limits() {
    for rise in -9..=9 {
        let w = world();
        let plan = w.reclaiming([44, 26], [55, 35], rise).unwrap();
        assert_eq!(plan.level, (i32::from(BASE) + i32::from(rise).clamp(-2, 2)) as u8);
    }
    // A high shore may go on at its own height, and a cliff does not break anything.
    let mut w = world();
    for y in 24..32 {
        (43..46).for_each(|x| w.land[(y * (SIDE + 1) + x) as usize] = BASE + 9);
    }
    assert_eq!(w.reclaiming([44, 24], [50, 30], 0).unwrap().level, BASE + 9);
    reclaim(&mut w, [44, 24], [50, 38], -4).unwrap();
    work(&mut w, 2500);
    assert!(w.digs.is_empty() && w.field(50, 38).ground == Ground::Rock);
}

#[test]
fn orders_that_cannot_be_done_say_why() {
    let mut w = world();
    assert_eq!(reclaim(&mut w, [50, 26], [55, 30], 0), Err(Refused::Apart));
    assert_eq!(reclaim(&mut w, [30, 30], [35, 32], 0), Err(Refused::Taken));
    assert_eq!(w.run(Command::Strip { from: [20, 24], to: [30, 30] }), Err(Refused::Native));
    w.known = 0;
    assert_eq!(reclaim(&mut w, [44, 26], [45, 30], 0), Err(Refused::Unknown));
    rich(&mut w);
    // Weight counts what is ordered already.
    w.anywhere = false;
    for x in [20, 36] {
        reclaim(&mut w, [x, 8], [x + 15, 23], 0).unwrap();
    }
    let plan = w.reclaiming([20, 40], [35, 55], 0).unwrap();
    assert_eq!(plan.tons, [w.weight().0 + 3 * 256, 700]);
    assert_eq!(reclaim(&mut w, [20, 40], [35, 55], 0), Err(Refused::Weight));
    let n = w.all().find(|(_, b)| b.kind == Kind::Digger).unwrap().0;
    w.buildings[usize::from(n)] = None;
    for f in w.fields.iter_mut().filter(|f| f.building == n + 1) {
        f.building = 0;
    }
    assert_eq!(reclaim(&mut w, [44, 26], [45, 27], 0), Err(Refused::NoDigger));
}

#[test]
fn what_is_missing_is_waited_for_and_what_is_called_off_comes_back() {
    let mut w = world();
    w.stock[Good::Soil as usize] = 0;
    let before = material(&w);
    reclaim(&mut w, [44, 26], [47, 29], 0).unwrap();
    work(&mut w, 100);
    let n = w.all().find(|(_, b)| b.kind == Kind::Digger).unwrap().0;
    assert_eq!(w.dig_lacks(Kind::Digger), Some(Good::Soil));
    assert_eq!(libanysky::rules::goals::trouble(&w, n), Some(("Zum Aufschütten fehlt", Some(Good::Soil))));
    assert_eq!(before - material(&w), 2, "two stones lie in the first field");
    // A file in the middle of a field, and then the end of the job.
    let mut again = save::read(&save::write(&mut w)).expect("readable");
    assert_eq!(again.digs, w.digs);
    for w in [&mut w, &mut again] {
        w.run(Command::DropDig(0)).unwrap();
        assert_eq!(material(w), before);
        assert_eq!(w.field(44, 26).ground, Ground::Sky);
    }
}

#[test]
fn platforms_docks_and_links_may_come_first() {
    let mut w = world();
    let before = material(&w);
    reclaim(&mut w, [44, 24], [51, 31], 0).unwrap();
    work(&mut w, 10);
    // A platform takes a part of it away.
    w.run(Command::Platform { x: 44, y: 24 }).unwrap();
    // A dock that looks to this side only.
    for (x, y) in [(41, 28), (42, 28), (43, 28)] {
        assert_eq!(w.field(x, y).ground, Ground::Rock);
    }
    w.run(Command::Build { kind: Kind::Dock, x: 41, y: 28, turn: 0 }).unwrap();
    work(&mut w, 900);
    assert!(w.digs.is_empty());
    let dock = w.all().find(|(_, b)| b.kind == Kind::Dock).unwrap().1;
    assert!(dock.around().any(|([x, y], _)| w.field(x, y).ground == Ground::Sky));
    let made = w.fields.iter().filter(|f| f.made).count() as i32;
    assert_eq!(before - material(&w), made * 3, "nothing is lost or given away");
    assert_eq!(w.field(45, 25).ground, Ground::Deck);
}

#[test]
fn new_land_goes_as_it_came() {
    let mut w = world();
    let before = (material(&w), w.weight().0);
    reclaim(&mut w, [44, 26], [51, 33], 0).unwrap();
    work(&mut w, 700);
    assert!(w.digs.is_empty());
    w.run(Command::Road { x: 51, y: 29 }).unwrap();
    // The road stays and what holds it: no piece of land is cut off.
    w.run(Command::Strip { from: [44, 26], to: [51, 33] }).unwrap();
    assert!(w.field(51, 29).ground == Ground::Rock);
    let mut seen = vec![[43, 29]];
    let mut at = 0;
    while let Some([x, y]) = seen.get(at).copied() {
        at += 1;
        for s in 0..4 {
            let p = World::neighbour(x, y, s);
            if w.field(p[0], p[1]).ground != Ground::Sky && !seen.contains(&p) {
                seen.push(p);
            }
        }
    }
    assert!(seen.contains(&[51, 29]));
    let left = w.fields.iter().filter(|f| f.made).count();
    assert!((8..=20).contains(&left), "{left} fields are left");
    w.run(Command::Clear { x: 51, y: 29 }).unwrap();
    w.run(Command::Strip { from: [44, 26], to: [51, 33] }).unwrap();
    assert!(w.fields.iter().all(|f| !f.made));
    assert_eq!((material(&w), w.weight().0), before);
    // Grown rock is never touched.
    assert_eq!(w.fields.iter().filter(|f| f.ground == Ground::Rock).count(), 24 * 16);
}

/// Around every mouth of a hundred isles, at three heights.
#[test]
fn streams_run_on_to_the_new_rim() {
    let (mut mouths, mut beds) = (0, 0);
    for site in [Site::Home, Site::Spring, Site::Growth] {
        for seed in 1..=34 {
            let mut w = World::wild(site, seed);
            rich(&mut w);
            w.anywhere = true;
            let Some(spot) = (0..SIDE * SIDE).find(|i| w.run(Command::Build { kind: Kind::Digger, x: i % SIDE, y: i / SIDE, turn: 0 }).is_ok()) else { panic!("{site:?} {seed}: no place") };
            let _ = spot;
            let falls: Vec<(usize, u8)> = w.drains().into_iter().filter_map(|(i, s)| Some((i, s?))).filter(|(i, s)| { let [x, y] = World::neighbour(*i as i32 % SIDE, *i as i32 / SIDE, *s); w.field(x, y).ground == Ground::Sky }).collect();
            for (k, (i, _)) in falls.into_iter().enumerate() {
                let [x, y] = [i as i32 % SIDE, i as i32 / SIDE];
                mouths += 1;
                if reclaim(&mut w, [x - 5, y - 5], [x + 5, y + 5], [-2, 0, 2][(seed as usize + k) % 3]).is_err() {
                    continue;
                }
                beds += w.digs.iter().map(|d| if let Task::Fill(f) = &d.task { f.plots.iter().filter(|p| p.1.is_some()).count() } else { 0 }).sum::<usize>();
                for _ in 0..200 {
                    w.stock = [500; goods::COUNT];
                    work(&mut w, 20);
                    assert!(w.drains().iter().all(|d| d.1.is_some()), "{site:?} {seed}: the stream is stuck");
                    if w.digs.is_empty() {
                        break;
                    }
                }
                assert!(w.digs.is_empty(), "{site:?} {seed}: never finished");
            }
        }
    }
    assert!(mouths > 30 && beds > 60, "{mouths} mouths, {beds} fields of bed");
}

#[test]
fn a_night_away_is_the_same_in_one_piece_and_in_parts() {
    let mut w = world();
    for (kind, x, y) in [(Kind::Composter, 30, 25), (Kind::Tank, 34, 25), (Kind::Condenser, 37, 25)] {
        w.run(Command::Build { kind, x, y, turn: 0 }).unwrap();
    }
    reclaim(&mut w, [44, 26], [59, 39], 1).unwrap();
    reclaim(&mut w, [30, 40], [43, 52], -1).unwrap();
    w.advance(60_000);
    let mut parts = save::read(&save::write(&mut w)).expect("readable");
    let mut whole = save::read(&save::write(&mut w)).expect("readable");
    whole.advance(8 * 3_600_000);
    for k in 0..480 {
        parts.advance(60_000);
        if k % 60 == 7 {
            parts = save::read(&save::write(&mut parts)).expect("readable");
        }
    }
    assert!(whole.fields.iter().filter(|f| f.made).count() > 20);
    assert!(save::write(&mut whole) == save::write(&mut parts));
}
