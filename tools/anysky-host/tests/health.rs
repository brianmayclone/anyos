//! Who falls sick, who gets a bed, and that everybody is well again in time.

use std::collections::BTreeSet;

use libanysky::rules::annals::Line;
use libanysky::rules::goods::{self, Good};
use libanysky::rules::health::{Care, Errand, Health, NATURE, QUICK, SAFE, TREAT};
use libanysky::rules::island::{index, Ground, Top};
use libanysky::rules::people::beds;
use libanysky::rules::projects::Project;
use libanysky::rules::research::TOPICS;
use libanysky::rules::{save, Command, Kind, World};

const MINUTE: u64 = 60_000;

/// One street with a depot and houses on both sides.
fn town(houses: i32) -> (World, Vec<u16>) {
    let mut w = World::plain(7);
    w.known = (1 << TOPICS.len()) - 1;
    (w.crowns, w.stock, w.anywhere) = (100_000, [190; goods::COUNT], true);
    for y in 1..50 {
        for x in 1..50 { w.fields[index(x, y)].ground = Ground::Rock; }
    }
    (3..47).for_each(|x| w.run(Command::Road { x, y: 8 }).unwrap());
    build(&mut w, Kind::Depot, 4, 9);
    let homes = (0..houses).map(|k| {
        let n = build(&mut w, Kind::House, 8 + 2 * k, 6);
        let b = w.buildings[usize::from(n)].as_mut().unwrap();
        (b.level, b.people) = (2, beds(2));
        n
    }).collect();
    w.advance(MINUTE);
    (w, homes)
}
fn build(w: &mut World, kind: Kind, x: i32, y: i32) -> u16 {
    w.run(Command::Build { kind, x, y, turn: 0 }).unwrap_or_else(|e| panic!("{kind:?}: {e:?}"));
    w.field(x, y).building - 1
}
/// These houses fall sick with the next minute, and nobody else.
fn sicken(w: &mut World, homes: &[u16]) {
    let water = std::mem::replace(&mut w.stock[Good::Water as usize], 0);
    w.advance(MINUTE - w.now % MINUTE - 20_000);
    homes.iter().for_each(|n| { w.health.strain.insert(*n, 5); });
    w.advance(20_000);
    w.stock[Good::Water as usize] = water;
    assert_eq!(w.health.cases.keys().copied().collect::<Vec<_>>(), homes);
}
/// No bed is given away twice, and what is saved goes on in the same way.
fn check(w: &mut World) {
    for p in w.surgeries() {
        let (used, kept) = w.beds_taken(p);
        assert!(used + kept <= w.beds_of(p), "{used} and {kept} beds at {p}");
    }
    let mut again = save::read(&save::write(w)).expect("readable");
    assert_eq!(again.health, w.health);
    assert_eq!(save::write(&mut again), save::write(w));
}
/// Until all are well. Returns after how long each house was.
fn recover(w: &mut World) -> Vec<(u16, u64)> {
    let mut done = Vec::new();
    let mut ill: BTreeSet<u16> = w.health.cases.keys().copied().collect();
    let begin = w.now;
    while !ill.is_empty() {
        check(w);
        w.advance(1000);
        for n in ill.clone() {
            if !w.health.cases.contains_key(&n) {
                ill.remove(&n);
                done.push((n, w.now - begin));
            }
        }
        assert!(w.now - begin <= NATURE, "still sick: {ill:?}");
    }
    done
}
fn count(w: &World, line: Line) -> i64 {
    w.annals.now.of(line) + w.annals.past.iter().map(|s| s.of(line)).sum::<i64>()
}

#[test]
fn three_cases_and_two_places() {
    let (mut w, homes) = town(3);
    let practice = build(&mut w, Kind::Practice, 12, 9);
    let moods: Vec<u8> = homes.iter().map(|n| w.building(*n).unwrap().mood).collect();
    sicken(&mut w, &homes);
    assert_eq!(count(&w, Line::Sick), 3);
    // Who got no water is less content anyway, the sickness costs five more.
    assert!(homes.iter().zip(&moods).all(|(n, m)| w.building(*n).unwrap().mood + 5 <= *m));
    let waits: Vec<u16> = w.health.cases.iter().filter(|(_, c)| c.care == Care::Waits).map(|c| *c.0).collect();
    assert_eq!((waits.len(), w.beds_taken(practice)), (1, (0, 2)));
    assert_eq!(w.longest_wait(), Some(0));
    let done = recover(&mut w);
    // Two of them after the way on foot and the treatment, the third one in the bed that became free.
    assert!(done[1].1 <= TREAT + 6000 && done[1].0 != waits[0] && done[2].0 == waits[0] && done[2].1 <= 2 * TREAT + 10_000, "{done:?}");
    assert_eq!(count(&w, Line::Treated), 3);
    // For a while nobody falls sick there again, whatever is missing.
    w.stock[Good::Water as usize] = 0;
    w.advance(SAFE - 10_000);
    assert!(w.health.cases.is_empty());
    w.advance(4 * MINUTE);
    assert!(!w.health.cases.is_empty());
}

#[test]
fn without_help_everybody_is_well_after_six_minutes() {
    let (mut w, homes) = town(5);
    sicken(&mut w, &homes);
    let people: Vec<u16> = homes.iter().map(|n| w.building(*n).unwrap().people).collect();
    assert!(recover(&mut w).iter().all(|d| d.1 == NATURE));
    assert!(homes.iter().zip(&people).all(|(n, p)| w.building(*n).unwrap().people >= *p));
    assert_eq!((count(&w, Line::Sick), count(&w, Line::Treated)), (5, 0));
}

#[test]
fn a_bath_slows_it_down_and_schraubers_are_hardy() {
    let (mut w, homes) = town(2);
    w.stock[Good::Water as usize] = 0;
    w.advance(2 * MINUTE);
    assert!(w.health.strain.len() == 2 && w.ails(homes[0]) == Some(Good::Water) && w.strains(homes[0]) == 2);
    w.advance(MINUTE);
    assert_eq!(w.health.cases.len(), 2);
    // Good supply takes the strain away again.
    let (mut w, homes) = town(2);
    w.stock[Good::Food as usize] = 0;
    w.advance(2 * MINUTE);
    w.stock[Good::Food as usize] = 150;
    w.advance(3 * MINUTE);
    assert!(w.health.strain.is_empty() && w.health.cases.is_empty() && w.ails(homes[0]).is_none());
    // Without anybody of the second level nobody notices.
    let (mut w, homes) = town(2);
    for n in &homes { w.buildings[usize::from(*n)].as_mut().unwrap().level = 1; }
    w.stock[Good::Water as usize] = 0;
    w.advance(8 * MINUTE);
    assert!(!w.delicate() && w.health == Health::default());
    // Houses without mechanics need no warmth, the others only in winter.
    let (mut w, homes) = town(2);
    w.stock[Good::Briquette as usize] = 0;
    w.advance(MINUTE);
    assert_eq!(w.ails(homes[0]), None);
    w.advance(30 * MINUTE - w.now);
    (w.stock, w.stock[Good::Briquette as usize]) = ([190; goods::COUNT], 0);
    w.advance(MINUTE);
    assert_eq!(w.ails(homes[0]), Some(Good::Briquette));
}

/// A house far from the only hospital: the ambulance drives.
fn far(medicine: i32) -> (World, Vec<u16>, u16, u16) {
    let (mut w, homes) = town(2);
    let hospital = build(&mut w, Kind::Hospital, 40, 9);
    let station = build(&mut w, Kind::Ambulance, 30, 9);
    w.stock[Good::Medicine as usize] = medicine;
    (w, homes, hospital, station)
}

#[test]
fn an_ambulance_brings_one_after_the_other_and_keeps_a_bed() {
    let (mut w, homes, hospital, station) = far(12);
    sicken(&mut w, &homes);
    assert_eq!(w.health.cars[&station].errand, Errand::Fetch(homes[0]));
    assert_eq!((w.beds_taken(hospital), w.health.cases[&homes[1]].care), ((0, 1), Care::Waits));
    let done = recover(&mut w);
    assert!(done[0].1 < done[1].1 && done[1].1 < NATURE, "{done:?}");
    // Two pieces more than the houses keep were there.
    assert_eq!((w.stock[Good::Medicine as usize], count(&w, Line::Treated)), (10, 2));
    w.advance(MINUTE);
    assert!(w.health.cars.is_empty(), "the ambulance is at home again");
}

#[test]
fn missing_medicine_only_makes_it_slower() {
    let times = [12, 10].map(|medicine| {
        let (mut w, homes, ..) = far(medicine);
        sicken(&mut w, &homes[..1]);
        let done = recover(&mut w);
        assert_eq!(w.stock[Good::Medicine as usize], if medicine > 10 { medicine - 1 } else { medicine });
        done[0].1
    });
    assert_eq!(times[1] - times[0], TREAT - QUICK);
    // The player decides how much is left for the houses.
    let (mut w, homes, ..) = far(10);
    w.run(Command::KeepMedicine(0)).unwrap();
    sicken(&mut w, &homes[..1]);
    assert_eq!(recover(&mut w)[0].1, times[0]);
}

#[test]
fn a_road_that_is_gone_holds_nobody_up() {
    for at in [0, 9_000, 20_000] {
        let (mut w, homes, hospital, station) = far(0);
        sicken(&mut w, &homes);
        w.advance(at);
        w.run(Command::Clear { x: 26, y: 8 }).unwrap();
        check(&mut w);
        recover(&mut w);
        check(&mut w);
        // A car that cannot get home waits and goes on when the road is there again.
        w.run(Command::Road { x: 26, y: 8 }).unwrap();
        w.advance(MINUTE);
        assert!(w.health.cars.is_empty() && w.beds_taken(hospital) == (0, 0), "{at}: {:?}", w.health.cars.get(&station));
    }
}

#[test]
fn whatever_is_taken_away_leaves_nothing_behind() {
    for which in 0..3 {
        for at in [1000, 15_000, 40_000] {
            let (mut w, homes, hospital, station) = far(0);
            sicken(&mut w, &homes);
            w.advance(at);
            let n = [homes[0], hospital, station][which];
            let (x, y) = { let b = w.building(n).unwrap(); (b.x, b.y) };
            w.run(Command::Clear { x, y }).unwrap();
            check(&mut w);
            if which == 1 { assert!(w.health.cases.values().all(|c| c.care == Care::Waits)); }
            recover(&mut w);
            w.advance(2 * MINUTE);
            check(&mut w);
            assert!(w.health.cars.is_empty(), "{which} {at}: {:?}", w.health.cars);
        }
    }
}

#[test]
fn a_doctor_on_the_road_has_two_places_for_one_season() {
    let (mut w, homes) = town(3);
    build(&mut w, Kind::Council, 30, 9);
    let depot = w.depot_of(homes[0]).unwrap();
    w.run(Command::Plan(Project::Surgery(depot))).unwrap();
    assert_eq!(w.beds_of(depot), 0);
    w.advance(10 * MINUTE - w.now);
    assert_eq!(w.beds_of(depot), 2);
    sicken(&mut w, &homes);
    assert_eq!(w.beds_taken(depot), (0, 2));
    recover(&mut w);
    assert_eq!(count(&w, Line::Treated), 3);
    // It ends in the middle of a treatment: then they get well by themselves.
    w.advance(20 * MINUTE - w.now - 30_000);
    let homes = [homes[0]];
    w.health.safe.clear();
    w.stock[Good::Water as usize] = 0;
    w.advance(MINUTE);
    homes.iter().for_each(|n| { w.health.strain.insert(*n, 5); });
    w.advance(MINUTE);
    assert!(w.beds_of(depot) == 0 && w.health.cases.values().all(|c| c.care == Care::Waits));
    check(&mut w);
}

#[test]
fn hours_at_once_are_the_same_as_step_by_step() {
    let begin = || {
        let (mut w, _) = town(6);
        build(&mut w, Kind::Practice, 12, 9);
        build(&mut w, Kind::Hospital, 40, 9);
        build(&mut w, Kind::Ambulance, 30, 9);
        // Nothing comes in, so everything runs out sooner or later.
        w.stock = [60; goods::COUNT];
        w
    };
    let (mut a, mut b) = (begin(), begin());
    a.catch_up(90 * MINUTE);
    for k in 0..90 * 60 {
        b.advance(1000);
        if k % 97 == 0 {
            check(&mut b);
            b = save::read(&save::write(&mut b)).unwrap();
        }
    }
    b.notes.clear();
    assert!(count(&a, Line::Sick) > 10 && count(&a, Line::Treated) > 3, "{} {}", count(&a, Line::Sick), count(&a, Line::Treated));
    assert_eq!(save::write(&mut a), save::write(&mut b));
    assert!(a.fields.iter().any(|f| f.top == Top::Road));
}
