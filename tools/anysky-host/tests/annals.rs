//! The books of a town and a whole year with it: every crown is accounted
//! for, both decisions of autumn can be lived with, and nobody needs an office.

use libanysky::rules::annals::Line;
use libanysky::rules::goods::{self, Good};
use libanysky::rules::island::{index, Ground};
use libanysky::rules::people::beds;
use libanysky::rules::projects::Project;
use libanysky::rules::research::TOPICS;
use libanysky::rules::sites::Site;
use libanysky::rules::time::Event;
use libanysky::rules::trade::{Deal, Order};
use libanysky::rules::world::Note;
use libanysky::rules::{save, Command, Kind, World};

const MINUTE: u64 = 60_000;
const SEASON: u64 = 10 * MINUTE;

/// A street with a depot, an office, a school and so many houses of this level.
fn street(w: &mut World, level: u8, houses: i32) -> Vec<u16> {
    (w.known, w.crowns, w.stock, w.anywhere) = ((1 << TOPICS.len()) - 1, 100_000, [190; goods::COUNT], true);
    for y in 1..30 {
        for x in 1..60 { w.fields[index(x, y)].ground = Ground::Rock; }
    }
    (3..40).for_each(|x| w.run(Command::Road { x, y: 8 }).unwrap());
    for (kind, x) in [(Kind::Depot, 4), (Kind::Council, 30), (Kind::School, 20)] { build(w, kind, x, 9); }
    (0..houses).map(|k| {
        let n = if k < 10 { build(w, Kind::House, 10 + 2 * k, 6) } else { build(w, Kind::House, [12, 14, 24, 26][k as usize - 10], 9) };
        let b = w.buildings[usize::from(n)].as_mut().unwrap();
        (b.level, b.people) = (level, beds(level));
        w.birth(n);
        n
    }).collect()
}
fn build(w: &mut World, kind: Kind, x: i32, y: i32) -> u16 {
    w.run(Command::Build { kind, x, y, turn: 0 }).unwrap_or_else(|e| panic!("{kind:?}: {e:?}"));
    w.field(x, y).building - 1
}

#[test]
fn every_crown_is_in_the_books() {
    let mut w = World::plain(7);
    street(&mut w, 2, 10);
    w.orders[Good::Steel as usize] = Order { deal: Deal::Sell, level: 20 };
    w.orders[Good::Cloth as usize] = Order { deal: Deal::Buy, level: 195 };
    build(&mut w, Kind::Dock, 7, 9);
    let depot = w.all().find(|(_, b)| b.kind == Kind::Depot).unwrap().0;
    w.run(Command::Plan(Project::Watch(depot))).unwrap();
    let begin = w.crowns;
    for n in 1..=5 {
        w.advance(n * SEASON + 1234 - w.now);
        let kept: i64 = w.annals.past.iter().take(n as usize).map(|s| s.balance()).sum::<i64>() + w.annals.now.balance();
        if n <= 4 { assert_eq!(w.crowns - begin, kept, "after season {n}"); }
    }
    let first = w.annals.past[3];
    assert!(first.of(Line::Projects) == Project::Watch(0).price().0 && first.of(Line::Trade) != 0, "{first:?}");
    assert!(w.annals.closed == 5 && save::read(&save::write(&mut w)).unwrap().annals == w.annals);
}

#[test]
fn spring_brings_the_report_of_the_year() {
    let mut w = World::plain(7);
    let homes = street(&mut w, 2, 10);
    w.advance(4 * SEASON - 1);
    assert!(w.annals.year.is_none() && !w.notes.contains(&Note::Annual(Site::Home)));
    w.notes.clear();
    w.advance(1);
    assert_eq!(w.notes.iter().filter(|n| **n == Note::Annual(Site::Home)).count(), 1);
    let year = w.annals.year.unwrap();
    // 190 briquettes do not last until the winter.
    assert!(year.of(Line::Winter) == 10 && year.of(Line::Warm) < 10, "{year:?}");
    assert_eq!(year.of(Line::Taxes), w.annals.past.iter().map(|s| s.of(Line::Taxes)).sum::<i64>());
    // Children who found no apprenticeship still finish at some time.
    w.advance(4 * SEASON);
    let done = w.annals.year.unwrap().of(Line::Graduates);
    assert!(done > 0 && done <= homes.len() as i64, "{done}");
}

/// The first autumn of the plan: briquettes for a part of the winter, and more
/// children than places. Returns warm minutes and lessons taken until spring.
fn autumn(choice: impl Fn(&World, u16) -> Project) -> (i64, u32, World) {
    let mut w = World::plain(7);
    let homes = street(&mut w, 2, 14);
    w.advance(2 * SEASON + MINUTE);
    w.run(Command::Plan(choice(&w, homes[0]))).unwrap();
    let keep = |w: &mut World, n: i32| {
        w.stock = [190; goods::COUNT];
        w.stock[Good::Briquette as usize] = n;
    };
    while w.now < 3 * SEASON {
        keep(&mut w, 190);
        w.advance(MINUTE);
    }
    // Fourteen houses use 28 pieces a minute in winter, a good 25 with a
    // warming parlour. This lasts for seven of ten minutes.
    let mut left = 196;
    while w.now < 4 * SEASON {
        keep(&mut w, left);
        w.advance(MINUTE);
        left = w.stock[Good::Briquette as usize];
    }
    let lessons = homes.iter().map(|n| { let e = w.building(*n).unwrap().education; u32::from(e.lessons) }).sum();
    (w.annals.past[0].of(Line::Warm), lessons, w)
}

#[test]
fn both_decisions_of_autumn_can_be_lived_with() {
    let (warm, few, mut a) = autumn(|w, home| Project::Warmth(w.depot_of(home).unwrap()));
    let (cold, many, mut b) = autumn(|w, _| Project::Shift(w.all().find(|(_, b)| b.kind == Kind::School).unwrap().0));
    assert!(warm > cold && many > few, "warm {warm} or {cold} minutes, {few} or {many} lessons");
    // Two more years: nobody left, and the town earns more than it costs.
    for w in [&mut a, &mut b] {
        for _ in 0..80 {
            w.stock = [190; goods::COUNT];
            w.advance(MINUTE);
        }
        assert_eq!(w.people(2), 14 * 16);
        assert!(w.annals.year.unwrap().balance() > 0);
    }
}

/// Home and a second isle, each with its street.
fn two_isles() -> World {
    let mut w = World::plain(7);
    street(&mut w, 2, 10);
    w.calendar.push(w.now, 0, Event::Settle(Site::Growth as u8));
    w.advance(1);
    w.visit(1);
    street(&mut w, 1, 10);
    w.visit(0);
    w
}

#[test]
fn two_isles_live_through_three_years_in_one_go_or_in_steps() {
    let (mut once, mut steps) = (two_isles(), two_isles());
    for year in 0..3 {
        for w in [&mut once, &mut steps] {
            for isle in 0..2 {
                w.visit(isle);
                w.stock = [190; goods::COUNT];
                let depot = w.all().find(|(_, b)| b.kind == Kind::Depot).unwrap().0;
                w.run(Command::Plan(Project::Watch(depot))).unwrap();
            }
            w.visit(0);
        }
        once.advance(4 * SEASON);
        for k in 0..40 {
            steps.visit((k % 2) as u8);
            steps.advance(MINUTE - 7);
            steps.advance(7);
            if k % 13 == 5 {
                let here = steps.here;
                steps = save::read(&save::write(&mut steps)).unwrap();
                steps.anywhere = true;
                steps.visit(here);
            }
        }
        steps.visit(0);
        once.notes.clear();
        steps.notes.clear();
        assert!(save::write(&mut once) == save::write(&mut steps), "year {year}");
        for isle in 0..2 {
            once.visit(isle);
            assert!(once.annals.closed == 4 * (year + 1) && once.annals.year.unwrap().of(Line::Projects) > 0);
        }
        once.visit(0);
    }
}
