//! What is stolen at night, who prevents it, and that no piece is ever there twice.

use libanysky::rules::annals::Line;
use libanysky::rules::goods::{self, Good};
use libanysky::rules::island::{index, Ground};
use libanysky::rules::people::beds;
use libanysky::rules::projects::Project;
use libanysky::rules::research::TOPICS;
use libanysky::rules::security::{Beat, End, Phase, Trail, RISK, STAND};
use libanysky::rules::weather::DAY;
use libanysky::rules::{save, Command, Kind, Refused, World};

const SECOND: u64 = 1000;

/// A street from depot to depot that ends at the sky. All steel lies there for the taking.
fn town() -> (World, [u16; 2]) {
    let mut w = World::plain(7);
    w.known = (1 << TOPICS.len()) - 1;
    (w.crowns, w.anywhere) = (100_000, true);
    for y in 1..50 {
        for x in 1..51 { w.fields[index(x, y)].ground = if x < 50 { Ground::Rock } else { Ground::Sky }; }
    }
    let founding: Vec<u16> = w.all().filter(|(_, b)| b.kind == Kind::Depot).map(|(n, _)| n).collect();
    full(&mut w);
    (3..50).for_each(|x| w.run(Command::Road { x, y: 8 }).unwrap());
    let depots = [build(&mut w, Kind::Depot, 4, 9), build(&mut w, Kind::Depot, 34, 9)];
    founding.iter().for_each(|n| { let b = w.building(*n).unwrap(); let (x, y) = (b.x, b.y); w.run(Command::Clear { x, y }).unwrap(); });
    for k in 0..8 {
        let n = build(&mut w, Kind::House, 10 + 2 * k, 6);
        let b = w.buildings[usize::from(n)].as_mut().unwrap();
        (b.level, b.people) = (1, beds(1));
    }
    settle(&mut w);
    assert!(w.tempting());
    (w, depots)
}
fn full(w: &mut World) { w.stock = [190; goods::COUNT]; }
/// Nothing is free but steel.
fn settle(w: &mut World) {
    w.stock = [40; goods::COUNT];
    w.stock[Good::Steel as usize] = 100;
}
fn build(w: &mut World, kind: Kind, x: i32, y: i32) -> u16 {
    full(w);
    w.run(Command::Build { kind, x, y, turn: 0 }).unwrap_or_else(|e| panic!("{kind:?}: {e:?}"));
    settle(w);
    w.field(x, y).building - 1
}
/// A seed whose dice say this in the second night.
fn dice(w: &mut World, roll: u32) {
    w.seed = (1..100_000).find(|s| { w.seed = *s; w.roll(2) == roll }).unwrap();
}
fn steel(w: &World) -> i32 {
    w.stock[Good::Steel as usize]
}
fn count(w: &World, line: Line) -> i64 {
    w.annals.now.of(line) + w.annals.past.iter().map(|s| s.of(line)).sum::<i64>()
}
fn to(w: &mut World, time: u64) {
    assert!(time >= w.now);
    w.advance(time - w.now);
}
/// Saving and loading changes nothing.
fn check(w: &mut World) -> World {
    let bytes = save::write(w);
    let mut again = save::read(&bytes).expect("readable");
    assert_eq!(again.security, w.security);
    assert_eq!(save::write(&mut again), bytes);
    again
}
/// Until a thief is in this phase.
fn until(w: &mut World, phase: Phase) {
    for _ in 0..2 * DAY / SECOND {
        if w.security.crime.as_ref().is_some_and(|c| c.phase == phase) { return; }
        w.advance(SECOND);
    }
    panic!("nobody came to {phase:?}");
}
fn last(w: &World) -> End {
    w.security.files.front().expect("a case").end
}

#[test]
fn a_roll_of_fifteen_succeeds_in_the_dark_and_fails_at_a_lamp() {
    for lit in [false, true] {
        let (mut w, [first, _]) = town();
        if lit { for x in [3, 33] { build(&mut w, Kind::BrassLamp, x + 1, 12); } }
        dice(&mut w, 15);
        assert_eq!(w.target(), Some(first), "the lowest number of equals");
        assert_eq!(w.lit(first), lit);
        // The first night only warns.
        to(&mut w, DAY);
        assert_eq!((w.security.nights, count(&w, Line::Attempts)), (1, 0));
        assert_eq!(steel(&w), 100);
        to(&mut w, 2 * DAY);
        let gone = i64::from(!lit);
        assert_eq!((count(&w, Line::Attempts), count(&w, Line::Lost), count(&w, Line::Prevented)), (gone, gone, 0));
        assert_eq!(i64::from(steel(&w)), 100 - gone);
        assert_eq!(w.security.thefts.get(&first).copied(), (!lit).then_some(1));
        assert!(w.stock.iter().enumerate().all(|(g, n)| g == Good::Steel as usize || *n <= 40));
        check(&mut w);
    }
}

#[test]
fn only_what_lies_above_the_order_tempts_and_only_in_towns() {
    let (mut w, [first, _]) = town();
    assert_eq!(w.risk(first), RISK);
    w.stock[Good::Steel as usize] = 49;
    assert_eq!((w.target(), w.risk(first)), (None, 0));
    w.stock[Good::Food as usize] = 190;
    w.stock[Good::Medicine as usize] = 190;
    assert_eq!(w.target(), None);
    w.stock[Good::Gear as usize] = 50;
    assert_eq!(w.prey(), Some((Good::Gear, 10)));
    w.buildings.iter_mut().flatten().for_each(|b| b.people = 0);
    assert!(!w.tempting());
    // Nobody comes without a way out.
    let (mut w, _) = town();
    dice(&mut w, 0);
    w.run(Command::Clear { x: 49, y: 8 }).unwrap();
    to(&mut w, 2 * DAY);
    assert_eq!(count(&w, Line::Attempts), 0);
}

#[test]
fn a_patrol_or_a_guard_at_the_gate_prevents_it() {
    for guard in [false, true] {
        let (mut w, [first, _]) = town();
        dice(&mut w, 15);
        if guard {
            to(&mut w, DAY + DAY / 2 - 1);
            w.projects.active[0] = Some(Project::Watch(first));
        } else {
            let post = build(&mut w, Kind::GuardPost, 8, 9);
            assert_eq!(w.beat_of(post), [first]);
        }
        to(&mut w, DAY + DAY / 2);
        w.advance(60 * SECOND);
        assert!(w.guarded(first));
        to(&mut w, 2 * DAY);
        assert_eq!((count(&w, Line::Attempts), count(&w, Line::Prevented), count(&w, Line::Lost)), (1, 1, 0));
        assert_eq!((steel(&w), last(&w)), (100, End::Prevented));
        // In the morning everybody goes home.
        w.advance(100 * SECOND);
        assert!(w.security.patrols.is_empty());
    }
}

#[test]
fn a_tour_leads_to_three_depots_at_most_and_back() {
    let (mut w, [first, second]) = town();
    let post = build(&mut w, Kind::GuardPost, 20, 9);
    let more: Vec<u16> = [24, 28].into_iter().map(|x| build(&mut w, Kind::Depot, x, 9)).collect();
    for d in [second, first, more[0]] { w.run(Command::Tour { station: post, depot: d }).unwrap(); }
    assert_eq!(w.run(Command::Tour { station: post, depot: more[1] }), Err(Refused::Tour));
    assert_eq!(w.beat_of(post), [second, first, more[0]]);
    to(&mut w, DAY / 2);
    let mut seen = Vec::new();
    while w.now < DAY {
        w.advance(SECOND);
        check(&mut w);
        let p = &w.security.patrols[&post];
        if let (Beat::Depot(d), true) = (p.beat, p.ride.stuck) { if seen.last() != Some(&d) { seen.push(d); } }
    }
    assert!(seen.len() >= 3, "{seen:?}");
    assert!(seen.iter().zip([second, first, more[0]].iter().cycle()).all(|(a, b)| a == b), "{seen:?}");
    // A depot that is taken off or torn down is left out.
    w.run(Command::Tour { station: post, depot: second }).unwrap();
    w.run(Command::Clear { x: 5, y: 9 }).unwrap();
    assert_eq!(w.beat_of(post), [more[0]]);
    check(&mut w);
}

#[test]
fn whoever_meets_a_patrol_on_the_way_out_is_caught() {
    let (mut w, [first, second]) = town();
    dice(&mut w, 15);
    let station = build(&mut w, Kind::Precinct, 28, 9);
    w.run(Command::Tour { station, depot: second }).unwrap();
    to(&mut w, DAY + DAY / 2);
    until(&mut w, Phase::Flee);
    assert_eq!(w.security.crime.as_ref().unwrap().depot, first);
    assert_eq!(steel(&w), 99);
    assert_eq!(w.security.patrols[&station].beat, Beat::Chase);
    check(&mut w);
    to(&mut w, 2 * DAY);
    assert_eq!((last(&w), steel(&w)), (End::Caught, 100));
    assert_eq!((count(&w, Line::Prevented), count(&w, Line::Lost)), (1, 0));
    assert!(w.security.thefts.is_empty());
}

#[test]
fn full_depots_leave_the_loot_in_the_vault() {
    let (mut w, [_, second]) = town();
    dice(&mut w, 15);
    let station = build(&mut w, Kind::Precinct, 28, 9);
    w.run(Command::Tour { station, depot: second }).unwrap();
    w.stock[Good::Steel as usize] = w.room();
    until(&mut w, Phase::Flee);
    w.stock[Good::Steel as usize] = w.room();
    while w.security.crime.is_some() { w.advance(SECOND); }
    assert_eq!((steel(&w), w.security.vault), (w.room(), [1, 0, 0]));
    check(&mut w);
    w.stock[Good::Steel as usize] -= 30;
    w.advance(60 * SECOND);
    assert_eq!((steel(&w), w.security.vault), (w.room() - 29, [0; 3]));
}

#[test]
fn saving_during_the_flight_doubles_nothing() {
    for station in [None, Some(Kind::Precinct), Some(Kind::GuardPost)] {
        for gang in [false, true] {
            let (mut w, [first, second]) = town();
            dice(&mut w, 15);
            if let Some(kind) = station {
                let station = build(&mut w, kind, 28, 9);
                w.run(Command::Tour { station, depot: second }).unwrap();
            }
            to(&mut w, DAY + 1);
            if gang { w.security.scouted = Some((first, 1)); }
            until(&mut w, Phase::Lurk);
            let mut others = Vec::new();
            while w.security.crime.is_some() {
                w.advance(SECOND);
                others.push(check(&mut w));
                let bag = w.security.crime.as_ref().and_then(|c| c.loot).map_or(0, |l| l.1);
                let hidden = w.security.hide.map_or(0, |h| h.loot.1);
                assert_eq!(steel(&w) + i32::from(bag + hidden) + count(&w, Line::Lost) as i32, 100);
            }
            w.advance(DAY);
            let bytes = save::write(&mut w);
            for mut o in others.into_iter().step_by(3) {
                o.advance(w.now - o.now);
                assert!(save::write(&mut o) == bytes, "{station:?}, gang {gang}: another game after loading");
            }
        }
    }
}

/// A game in which the gang hid its loot in the last night. Returns how the first morning looked.
fn burgled(station: bool) -> (World, u16, u16) {
    let (mut w, [first, _]) = town();
    dice(&mut w, 99);
    let n = if station { build(&mut w, Kind::Precinct, 28, 9) } else { 0 };
    to(&mut w, DAY + 1);
    w.security.thefts.insert(first, 2);
    until(&mut w, Phase::Scout);
    assert_eq!(w.security.scouted, Some((first, 2)));
    (w, first, n)
}

#[test]
fn a_gang_looks_first_and_hides_what_it_takes_until_the_next_night_is_over() {
    let (mut w, first, _) = burgled(false);
    to(&mut w, 2 * DAY + 1);
    assert!(w.trail(Trail::Traces).is_some());
    check(&mut w);
    until(&mut w, Phase::Flee);
    assert_eq!(steel(&w), 97);
    to(&mut w, 3 * DAY);
    let h = w.security.hide.expect("loot in a shed");
    assert_eq!((h.depot, h.loot, h.until), (first, (Good::Steel, 3), 4 * DAY));
    assert_eq!(count(&w, Line::Lost), 0);
    assert!(w.security.thefts.is_empty(), "the count begins anew");
    check(&mut w);
    to(&mut w, 4 * DAY - 1);
    assert!(w.security.hide.is_some());
    w.advance(60 * SECOND);
    assert!(w.security.hide.is_none());
    assert_eq!((count(&w, Line::Lost), last(&w), steel(&w)), (3, End::Gone, 97));
}

#[test]
fn an_investigator_scares_a_gang_away_or_finds_its_shed_one_after_the_other() {
    let (mut w, first, station) = burgled(true);
    w.advance(DAY / 2);
    assert!(w.now > 2 * DAY);
    // They begin on their own in the morning.
    assert_eq!(w.security.sleuths[&station].trail, Trail::Traces);
    assert_eq!(w.run(Command::Investigate { station, trail: Trail::Traces }), Err(Refused::Case));
    check(&mut w);
    to(&mut w, 2 * DAY + DAY / 2 - SECOND);
    assert_eq!((w.security.scouted, last(&w)), (None, End::Foiled));
    to(&mut w, 3 * DAY);
    assert_eq!((steel(&w), count(&w, Line::Lost)), (100, 0));
    // This time there is no investigator until the loot is in the shed.
    let (mut w, _, station) = burgled(true);
    w.advance(DAY / 2);
    w.security.scouted = Some((first, 2));
    let b = w.building(station).unwrap();
    let at = (b.x, b.y);
    w.run(Command::Clear { x: at.0, y: at.1 }).unwrap();
    check(&mut w);
    to(&mut w, 3 * DAY + 100 * SECOND);
    assert!(w.security.hide.is_some());
    let station = build(&mut w, Kind::Precinct, 28, 9);
    w.stock[Good::Steel as usize] = 97;
    w.run(Command::Investigate { station, trail: Trail::Hide }).unwrap();
    assert_eq!(w.can_investigate(station, Trail::Hide), Err(Refused::Case));
    while w.security.hide.is_some() { w.advance(SECOND); check(&mut w); }
    assert_eq!((steel(&w), last(&w), count(&w, Line::Lost)), (100, End::Found, 0));
    w.advance(DAY / 4);
    assert!(w.security.sleuths.is_empty());
}

#[test]
fn tearing_down_anything_at_any_moment_keeps_the_game_sound() {
    for what in 0..4 {
        for phase in [Phase::Lurk, Phase::Sneak, Phase::Grab, Phase::Flee] {
            let (mut w, [first, second]) = town();
            dice(&mut w, 15);
            let post = build(&mut w, Kind::GuardPost, 20, 9);
            let car = build(&mut w, Kind::Precinct, 28, 9);
            for station in [post, car] { w.run(Command::Tour { station, depot: second }).unwrap(); }
            until(&mut w, phase);
            let n = [first, second, post, car][what];
            let b = w.building(n).unwrap();
            let (x, y) = (b.x, b.y);
            w.run(Command::Clear { x, y }).unwrap();
            if what == 3 { for x in 20..24 { w.run(Command::Clear { x, y: 8 }).unwrap(); } }
            for _ in 0..60 {
                let mut o = check(&mut w);
                w.advance(20 * SECOND);
                o.advance(20 * SECOND);
                assert!(save::write(&mut o) == save::write(&mut w), "{what} {phase:?}");
            }
            assert!(w.security.patrols.values().all(|p| p.ride.until - p.ride.since <= STAND.max(200_000)));
        }
    }
}
