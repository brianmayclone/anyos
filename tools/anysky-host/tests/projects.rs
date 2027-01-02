//! What the town office takes care of for one season: who gets something from
//! it, and that it is paid once and only once.

use libanysky::rules::goods::{self, Good};
use libanysky::rules::island::{index, Ground};
use libanysky::rules::mood::Lack;
use libanysky::rules::people::{beds, NEEDS};
use libanysky::rules::projects::{Project, SEATS};
use libanysky::rules::research::TOPICS;
use libanysky::rules::world::Note;
use libanysky::rules::{save, Command, Kind, Refused, World};

const MINUTE: u64 = 60_000;
const SEASON: u64 = 10 * MINUTE;

/// Two streets that do not meet, each with its own depot and its own houses.
fn two_depots(level: u8) -> (World, [u16; 2]) {
    let mut w = World::plain(7);
    w.known = (1 << TOPICS.len()) - 1;
    (w.crowns, w.stock, w.anywhere) = (100_000, [400; goods::COUNT], true);
    for y in 1..50 {
        for x in 1..50 { w.fields[index(x, y)].ground = Ground::Rock; }
    }
    let depots = [8, 40].map(|y| {
        (3..40).for_each(|x| w.run(Command::Road { x, y }).unwrap());
        let d = build(&mut w, Kind::Depot, 4, y + 1);
        for k in 0..4 {
            let n = build(&mut w, Kind::House, 12 + 3 * k, y - 2);
            let b = w.buildings[usize::from(n)].as_mut().unwrap();
            (b.level, b.people) = (level, beds(level));
            w.birth(n);
        }
        d
    });
    build(&mut w, Kind::Council, 30, 9);
    (w, depots)
}
fn build(w: &mut World, kind: Kind, x: i32, y: i32) -> u16 {
    w.run(Command::Build { kind, x, y, turn: 0 }).unwrap_or_else(|e| panic!("{kind:?}: {e:?}"));
    w.field(x, y).building - 1
}
fn to_season(w: &mut World, n: u64) {
    w.advance(n * SEASON - w.now);
}
/// What the buildings cost in the minute that begins together with a season.
fn upkeep(w: &World) -> i64 {
    w.all().filter(|(_, b)| b.on).map(|(_, b)| b.kind.spec().upkeep).sum()
}
fn hall(w: &mut World) {
    let n = w.council_here().unwrap().0;
    w.run(Command::UpgradeCouncil(n)).unwrap();
}

#[test]
fn a_warming_parlour_saves_around_one_of_two_depots() {
    let (mut w, [a, b]) = two_depots(2);
    assert!(w.area_of(a).len() == 4 && w.area_of(b).len() == 4);
    assert_eq!(w.run(Command::Plan(Project::Warmth(a))), Err(Refused::NotWinter));
    to_season(&mut w, 2);
    let before = w.crowns;
    // A double click changes nothing, and nothing is paid yet.
    w.run(Command::Plan(Project::Warmth(a))).unwrap();
    w.run(Command::Plan(Project::Warmth(a))).unwrap();
    assert!(w.crowns == before && w.projects.planned == [Some(Project::Warmth(a)), None]);
    // The forecast knows about it.
    let index = w.season_index();
    let plain = 8 * 2 * (16 * 50 * 5 / 4);
    assert_eq!(w.forecast(Good::Briquette, index + 1).1, plain - 4 * 2 * (16 * 50 / 8));
    assert_eq!(w.warmth_saves(a), 8);
    to_season(&mut w, 3);
    w.stock[Good::Briquette as usize] = 400;
    let bill = |w: &World, d: u16| -> Vec<i32> { w.area_of(d).iter().map(|n| w.building(*n).unwrap().hunger[2] as i32).collect() };
    let fuel = NEEDS[2].1;
    for (d, want) in [(a, 16 * fuel * 9 / 8), (b, 16 * fuel * 5 / 4)] {
        for n in w.area_of(d) { assert_eq!(w.uses(n, Good::Briquette, fuel, w.season_index()), want); }
    }
    let (stock, had) = (w.stock[Good::Briquette as usize], bill(&w, a).iter().chain(&bill(&w, b)).sum::<i32>());
    w.advance(5 * MINUTE);
    let used = (stock - w.stock[Good::Briquette as usize]) * 1000 + bill(&w, a).iter().chain(&bill(&w, b)).sum::<i32>() - had;
    assert_eq!(used as u32, 10 * 4 * 16 * fuel * (9 + 10) / 8);
    // In spring it is over, and nobody begins it again.
    to_season(&mut w, 4);
    assert!(w.projects.active == [None; 2] && w.projects.planned == [None; 2]);
}

#[test]
fn it_is_paid_once_when_the_season_begins() {
    let (mut w, [a, _]) = two_depots(2);
    to_season(&mut w, 2);
    w.run(Command::Plan(Project::Warmth(a))).unwrap();
    w.advance(SEASON - 1);
    let twin = |w: &mut World| save::read(&save::write(w)).expect("readable");
    let mut again = twin(&mut w);
    let (crowns, goods) = Project::Warmth(a).price();
    for w in [&mut w, &mut again] {
        let (money, steel) = (w.crowns, w.stock[Good::Steel as usize]);
        w.advance(1);
        assert_eq!((money - w.crowns - upkeep(w), steel - w.stock[Good::Steel as usize]), (crowns, i32::from(goods[0].1)));
        assert_eq!(w.projects.active[0], Some(Project::Warmth(a)));
        // Loading again right after it does not pay again.
        let mut third = twin(w);
        let money = third.crowns;
        third.advance(1);
        assert!(third.crowns == money && third.projects == w.projects);
    }
    assert_eq!(save::write(&mut w), save::write(&mut again));
}

#[test]
fn without_money_or_goods_the_place_stays_free() {
    let (mut w, [a, _]) = two_depots(1);
    let school = build(&mut w, Kind::School, 20, 9);
    hall(&mut w);
    w.run(Command::Plan(Project::Play(w.lanes(1)[0]))).unwrap();
    w.run(Command::Plan(Project::Shift(school))).unwrap();
    assert_eq!(w.can_plan(Project::Watch(a)), Err(Refused::Slots));
    w.advance(SEASON - 1);
    // Enough for one of them, and no tools for the other.
    (w.crowns, w.stock[Good::Tool as usize]) = (100, 1);
    w.notes.clear();
    w.advance(1);
    assert_eq!(w.projects.active.iter().flatten().collect::<Vec<_>>(), [&Project::Shift(school)]);
    let short = w.projects.short.iter().flatten().next().unwrap();
    assert!(short.project.what() == 2 && short.crowns == 0 && short.good == Some((Good::Tool, 1)));
    assert!(w.notes.contains(&Note::Service(w.site, 2, false)) && w.notes.contains(&Note::Service(w.site, 1, true)));
    assert_eq!(w.crowns, 100 - upkeep(&w) - Project::Shift(school).price().0);
    assert!(save::read(&save::write(&mut w)).is_some());
}

#[test]
fn one_season_of_second_shift_teaches_four_more_children() {
    let (mut w, _) = two_depots(1);
    let school = build(&mut w, Kind::School, 20, 9);
    // Eight houses around one school.
    for k in 0..4 {
        let n = build(&mut w, Kind::House, 12 + 3 * k, 9 + 3 * i32::from(k > 1));
        w.buildings[usize::from(n)].as_mut().unwrap().people = 10;
        w.birth(n);
    }
    w.assign_classes();
    let (at_school, near) = (w.class_size(school), w.served_by(Project::Shift(school)).len());
    assert!(at_school == 12 && near == 2, "{at_school} {near}");
    w.run(Command::Plan(Project::Shift(school))).unwrap();
    w.advance(SEASON);
    assert_eq!((w.school_capacity(school), w.class_size(school)), (12 + SEATS, 16));
    w.advance(SEASON);
    assert_eq!(w.school_capacity(school), 12);
    assert!(w.class_size(school) <= 12);
    assert!(save::read(&save::write(&mut w)).is_some());
}

#[test]
fn a_playground_on_wheels_helps_its_lane_and_goes_with_the_road() {
    let (mut w, _) = two_depots(1);
    let lane = w.lanes(4)[0];
    let homes = w.served_by(Project::Play(lane));
    assert!(!homes.is_empty());
    w.run(Command::Plan(Project::Play(lane))).unwrap();
    let lonely = |w: &World| w.lacking(Lack::Comfort(1));
    assert!(homes.iter().all(|n| lonely(&w).contains(n)));
    w.advance(SEASON + MINUTE);
    w.stock = [400; goods::COUNT];
    w.advance(MINUTE);
    let now = lonely(&w);
    assert!(homes.iter().all(|n| !now.contains(n)) && !now.is_empty());
    let [x, y] = libanysky::rules::island::place(usize::from(lane));
    w.run(Command::Clear { x, y }).unwrap();
    assert!(w.projects.active == [None; 2] && save::read(&save::write(&mut w)).is_some());
}

#[test]
fn a_town_hall_has_two_different_projects_and_an_office_one() {
    let (mut w, [a, b]) = two_depots(2);
    w.run(Command::Plan(Project::Watch(a))).unwrap();
    assert_eq!(w.run(Command::Plan(Project::Surgery(a))), Err(Refused::Slots));
    // The same project somewhere else only moves.
    w.run(Command::Plan(Project::Watch(b))).unwrap();
    assert_eq!(w.projects.planned, [Some(Project::Watch(b)), None]);
    hall(&mut w);
    w.run(Command::Plan(Project::Surgery(a))).unwrap();
    w.run(Command::DropPlan(4)).unwrap();
    assert_eq!(w.run(Command::DropPlan(4)), Err(Refused::Nothing));
    w.run(Command::Plan(Project::Watch(a))).unwrap();
    assert!(save::read(&save::write(&mut w)).is_some());
    // Without the office nobody looks after anything.
    let (x, y) = w.council_here().map(|(_, b)| (b.x, b.y)).unwrap();
    w.advance(SEASON);
    assert_eq!(w.projects.active.iter().flatten().count(), 2);
    w.run(Command::Clear { x, y }).unwrap();
    assert!(w.projects.active == [None; 2] && w.can_plan(Project::Watch(a)) == Err(Refused::NoOffice));
}

#[test]
fn thirty_people_ask_for_an_office_once() {
    let (mut w, _) = two_depots(1);
    let asks = |w: &World| w.notes.iter().filter(|n| matches!(n, Note::Office(_))).count();
    let (x, y) = w.council_here().map(|(_, b)| (b.x, b.y)).unwrap();
    w.run(Command::Clear { x, y }).unwrap();
    w.advance(3 * MINUTE);
    assert!(asks(&w) == 1 && w.wants_office());
    build(&mut w, Kind::Council, 30, 9);
    assert!(!w.wants_office());
}
