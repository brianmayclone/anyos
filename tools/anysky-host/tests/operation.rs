//! All public services together: one free place for two of them, and the same
//! town whether somebody looks on for two nights or comes back later.

use libanysky::rules::annals::Line;
use libanysky::rules::goods::{self, Good};
use libanysky::rules::island::{index, Ground};
use libanysky::rules::people::beds;
use libanysky::rules::projects::Project;
use libanysky::rules::research::TOPICS;
use libanysky::rules::weather::DAY;
use libanysky::rules::world::Note;
use libanysky::rules::{save, Command, Kind, Refused, World};

const MINUTE: u64 = 60_000;
const SEASON: u64 = 10 * MINUTE;

fn build(w: &mut World, kind: Kind, x: i32, y: i32) -> u16 {
    w.stock = [190; goods::COUNT];
    w.run(Command::Build { kind, x, y, turn: 0 }).unwrap_or_else(|e| panic!("{kind:?}: {e:?}"));
    w.field(x, y).building - 1
}
/// A street with everything that looks after people, and the two depots at its ends.
fn town() -> (World, [u16; 2]) {
    let mut w = World::plain(7);
    w.known = (1 << TOPICS.len()) - 1;
    (w.crowns, w.stock, w.anywhere) = (100_000, [190; goods::COUNT], true);
    for y in 1..50 {
        for x in 1..51 { w.fields[index(x, y)].ground = if x < 50 { Ground::Rock } else { Ground::Sky }; }
    }
    // The depot of the founders has no road, nobody could run from there.
    let old = w.all().find(|(_, b)| b.kind == Kind::Depot).map(|(_, b)| (b.x, b.y)).unwrap();
    (3..50).for_each(|x| w.run(Command::Road { x, y: 8 }).unwrap());
    let depots = [build(&mut w, Kind::Depot, 4, 9), build(&mut w, Kind::Depot, 44, 9)];
    w.run(Command::Clear { x: old.0, y: old.1 }).unwrap();
    for (kind, x) in [(Kind::Council, 8), (Kind::Practice, 12), (Kind::Ambulance, 15), (Kind::Hospital, 19), (Kind::GuardPost, 24), (Kind::Precinct, 27), (Kind::WasteYard, 31), (Kind::School, 36)] { build(&mut w, kind, x, 9); }
    for k in 0..16 {
        let n = build(&mut w, Kind::House, 8 + 2 * k, 6);
        let b = w.buildings[usize::from(n)].as_mut().unwrap();
        (b.level, b.people) = (2, beds(2));
        w.birth(n);
    }
    w.stock = [190; goods::COUNT];
    (w, depots)
}

#[test]
fn one_free_place_is_for_the_doctor_or_for_the_guard() {
    let (mut w, [first, _]) = town();
    let office = w.council_here().unwrap().0;
    let (doctor, guard) = (Project::Surgery(first), Project::Watch(first));
    w.run(Command::Plan(doctor)).unwrap();
    assert_eq!(w.run(Command::Plan(guard)), Err(Refused::Slots));
    // A town hall has two places. One is taken already, so the choice stays the same.
    w.run(Command::UpgradeCouncil(office)).unwrap();
    w.run(Command::DropPlan(doctor.what())).unwrap();
    let school = w.all().find(|(_, b)| b.kind == Kind::School).unwrap().0;
    w.run(Command::Plan(Project::Shift(school))).unwrap();
    w.run(Command::Plan(guard)).unwrap();
    assert_eq!(w.run(Command::Plan(doctor)), Err(Refused::Slots));
    // Two places, and money for one of them only: the other one stays free.
    w.run(Command::DropPlan(Project::Shift(school).what())).unwrap();
    w.run(Command::Plan(doctor)).unwrap();
    w.advance(SEASON - 1);
    w.stock = [190; goods::COUNT];
    w.notes.clear();
    w.crowns = doctor.price().0.max(guard.price().0) + 5;
    w.advance(1);
    let active: Vec<Project> = w.projects.active.iter().flatten().copied().collect();
    assert_eq!(active.len(), 1, "{active:?}");
    assert_eq!(w.projects.short.iter().flatten().count(), 1);
    assert_eq!(w.annals.now.of(Line::Projects), active[0].price().0);
    assert!(w.crowns >= 0);
}

/// Somebody is sick, and steel lies there without being needed.
fn troubled() -> World {
    let (mut w, [first, second]) = town();
    w.run(Command::Plan(Project::Surgery(first))).unwrap();
    let stations: Vec<u16> = w.all().filter(|(_, b)| matches!(b.kind, Kind::GuardPost | Kind::Precinct)).map(|(n, _)| n).collect();
    // They look after the other depot, so that thieves get somewhere.
    for station in stations { w.run(Command::Tour { station, depot: second }).unwrap(); }
    w.advance(DAY - 30_000);
    w.seed = (1..100_000).find(|s| { w.seed = *s; w.roll(2) < 20 && w.roll(3) < 20 }).unwrap();
    for good in [Good::Water, Good::Food] { w.stock[good as usize] = 60; }
    w
}
fn stolen(w: &World) -> i64 {
    w.annals.now.of(Line::Lost) + w.annals.past.iter().map(|s| s.of(Line::Lost)).sum::<i64>()
}

#[test]
fn two_nights_are_the_same_for_those_who_look_on_and_those_who_come_back() {
    let mut live = troubled();
    let mut away = save::read(&save::write(&mut live)).expect("readable");
    let mut loaded = save::read(&save::write(&mut live)).expect("readable");
    let end = live.now + 2 * DAY;
    let (mut ill, mut kept, mut thieves) = (0, 0, 0);
    let mut reports = Vec::new();
    while live.now < end {
        live.advance(1000);
        reports.extend(live.notes.drain(..).filter(|n| matches!(n, Note::Morning(..))));
        ill = ill.max(live.health.cases.len());
        for p in live.surgeries() {
            let (used, k) = live.beds_taken(p);
            assert!(used + k <= live.beds_of(p));
            kept = kept.max(k);
        }
        thieves = thieves.max(live.security.crime.iter().filter(|c| c.loot.is_some()).count());
        if live.now % (37 * 1000) == 0 { loaded = save::read(&save::write(&mut loaded)).expect("readable"); }
        loaded.advance(1000);
    }
    assert!(ill > 2 && kept > 0 && thieves > 0, "{ill} sick, {kept} beds kept, {thieves} thieves");
    away.advance(end - away.now);
    for (name, other) in [("caught up", &mut away), ("loaded", &mut loaded)] {
        assert_eq!(other.health, live.health, "{name}: cases");
        assert_eq!(other.security, live.security, "{name}: thieves");
        assert_eq!((other.stock, other.crowns), (live.stock, live.crowns), "{name}: goods and crowns");
        assert_eq!(other.annals, live.annals, "{name}: books");
        assert!(save::write(other) == save::write(&mut live), "{name}: something else");
    }
    // Every morning there was one report, and together they say what the books say.
    assert_eq!(reports.len(), 2, "{reports:?}");
    let lost: u32 = reports.iter().map(|n| if let Note::Morning(_, d) = n { d[4] } else { 0 }).sum();
    assert_eq!(i64::from(lost + live.annals.today[4]), stolen(&live));
}
