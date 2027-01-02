//! Heaps in the streets, the town office, the town hall and the sweepers.

use libanysky::rules::council::{FIRST, HALL, HEAPS, PIECE, QUARTER, SEEN};
use libanysky::rules::goods::{self, Good};
use libanysky::rules::island::{index, place, Ground, Top};
use libanysky::rules::paper::Story;
use libanysky::rules::people::beds;
use libanysky::rules::research::TOPICS;
use libanysky::rules::world::Note;
use libanysky::rules::{save, Command, Kind, Refused, World};

const MINUTE: u64 = 60_000;

/// Houses along two streets, all full, and a depot. Not all are built at the
/// same moment, or the people of all of them would throw something away at once.
fn town(houses: usize) -> World {
    let mut w = World::plain(7);
    w.known = (1 << TOPICS.len()) - 1;
    (w.crowns, w.stock, w.anywhere) = (1_000_000, [400; goods::COUNT], true);
    (w.stock[Good::Organic as usize], w.stock[Good::Residue as usize]) = (0, 0);
    for y in 1..50 {
        for x in 1..50 { w.fields[index(x, y)].ground = Ground::Rock; }
    }
    for y in [20, 28] {
        for x in 3..46 { road(&mut w, x, y); }
    }
    for y in 21..28 { road(&mut w, 3, y); road(&mut w, 45, y); }
    build(&mut w, Kind::Depot, 4, 21);
    let [a, b] = Kind::House.spec().size;
    for [x, y] in (0..14).flat_map(|k| [20 - b, 21, 28 - b, 29].map(|y| [12 + k * a, y])).take(houses) {
        build(&mut w, Kind::House, x, y);
        w.advance(1_700);
    }
    full(&mut w);
    w
}
fn build(w: &mut World, kind: Kind, x: i32, y: i32) -> u16 {
    w.run(Command::Build { kind, x, y, turn: 0 }).unwrap_or_else(|e| panic!("{kind:?}: {e:?}"));
    w.field(x, y).building - 1
}
fn road(w: &mut World, x: i32, y: i32) {
    w.run(Command::Road { x, y }).unwrap_or_else(|e| panic!("road {x} {y}: {e:?}"));
}
fn full(w: &mut World) {
    for b in w.buildings.iter_mut().flatten().filter(|b| b.kind == Kind::House) { b.people = beds(b.level); }
    for g in [Good::Water, Good::Food, Good::Briquette, Good::Cloth, Good::Tool] { w.stock[g as usize] = 400; }
}
/// Everything that was thrown away is somewhere.
fn balance(w: &World) {
    let s = &w.waste;
    let there: u64 = s.bins.values().chain(s.raw.values()).map(|n| u64::from(*n)).sum::<u64>() + s.vans.values().map(|v| u64::from(v.load)).sum::<u64>();
    let streets = u64::from(w.council.loose) + w.council.heaps.len() as u64 * u64::from(PIECE);
    assert_eq!(s.made, there + streets + s.lost + s.over + s.sorted);
    assert!(w.council.heaps.len() <= HEAPS && w.council.heaps.iter().all(|i| w.fields[usize::from(*i)].top == Top::Road));
}
fn run(w: &mut World, minutes: u64) {
    for _ in 0..minutes {
        full(w);
        w.advance(MINUTE);
        balance(w);
    }
}
fn houses(w: &World) -> Vec<u16> {
    w.all().filter(|(_, b)| b.kind == Kind::House).map(|(n, _)| n).collect()
}

#[test]
fn an_office_needs_thirty_people_and_there_is_one_on_each_isle() {
    let mut w = town(2);
    w.anywhere = false;
    let ask = |w: &World| w.can_build(Kind::Council, 8, 29, 0);
    assert_eq!(ask(&w), Err(Refused::Few));
    assert_eq!(w.run(Command::Sweep { x: 20, y: 20 }), Err(Refused::NoOffice));
    let mut w = { let mut w = town(3); w.anywhere = false; w };
    let (tons, crowns) = (w.weight().0, w.crowns);
    assert_eq!(ask(&w), Ok(()));
    w.stock[Good::Steel as usize] = 400;
    let n = build(&mut w, Kind::Council, 8, 29);
    assert!(w.weight().0 == tons + 18 && w.crowns == crowns - 150 && w.stock[Good::Steel as usize] == 394);
    assert_eq!(w.can_build(Kind::Council, 8, 17, 0), Err(Refused::Second));
    // The price of the town hall comes back with the rest.
    let office = w.demolition_value(n).unwrap();
    w.crowns = HALL.0 - 1;
    assert_eq!(w.run(Command::UpgradeCouncil(n)), Err(Refused::Crowns));
    w.crowns = HALL.0;
    w.stock[Good::Brass as usize] = 11;
    assert_eq!(w.run(Command::UpgradeCouncil(n)), Err(Refused::Missing(Good::Brass)));
    w.stock[Good::Brass as usize] = 12;
    w.run(Command::UpgradeCouncil(n)).unwrap();
    assert!(w.crowns == 0 && w.stock[Good::Brass as usize] == 0 && w.stock[Good::Steel as usize] == 374);
    let hall = w.demolition_value(n).unwrap();
    assert!(hall.0 > office.0 && hall.1.iter().any(|g| g.0 == Good::Brass));
    assert_eq!(w.run(Command::UpgradeCouncil(n)), Err(Refused::Nothing));
    w.run(Command::Clear { x: 8, y: 29 }).unwrap();
    assert_eq!(ask(&w), Ok(()).and(w.can_build(Kind::Council, 8, 29, 0)));
}

#[test]
fn heaps_lie_near_their_houses_and_cost_at_most_twelve_points() {
    let mut w = town(52);
    // Where the streets in front of the houses are full, they lie around the tavern.
    build(&mut w, Kind::Tavern, 4, 29);
    run(&mut w, 5);
    let before: Vec<u8> = houses(&w).iter().map(|n| w.building(*n).unwrap().mood).collect();
    assert!(w.council.heaps.is_empty());
    run(&mut w, 3);
    assert!(!w.council.heaps.is_empty());
    for i in &w.council.heaps {
        let [x, y] = place(usize::from(*i));
        assert!(w.all().any(|(_, b)| matches!(b.kind, Kind::House | Kind::Tavern) && x >= b.x - SEEN && x < b.x + b.size()[0] + SEEN && y >= b.y - SEEN && y < b.y + b.size()[1] + SEEN));
    }
    run(&mut w, 60);
    assert!(w.council.heaps.len() == HEAPS && w.waste.lost > 0, "{} heaps, {} lost", w.council.heaps.len(), w.waste.lost);
    let people = w.living();
    for (n, old) in houses(&w).into_iter().zip(before) {
        let now = w.building(n).unwrap().mood;
        assert!(old - now <= 12 && old - now >= 4, "{old} {now}");
        assert!(w.tidiness(n).1 <= 12 && w.tidiness(n).0 == 0);
    }
    for _ in 0..120 { w.advance(MINUTE); }
    assert!(w.living() >= people);
}

#[test]
fn one_sweeper_keeps_sixty_people_clean_and_a_town_hall_hundred_and_eighty() {
    for (count, hall) in [(6, false), (18, true)] {
        let mut w = town(count);
        let n = build(&mut w, Kind::Council, 8, 29);
        if hall { w.run(Command::UpgradeCouncil(n)).unwrap(); }
        run(&mut w, 60);
        let mut most = 0;
        for _ in 0..40 {
            most = most.max(w.council.heaps.len());
            w.advance(15_000);
            balance(&w);
        }
        println!("{} people: at most {most} heaps, {} swept", w.living(), w.council.swept);
        assert!(most <= 3, "{most} heaps with {} people", w.living());
        assert!(w.council.swept >= 50 * w.living() as u64 / 20 && w.waste.lost == 0);
    }
}

#[test]
fn what_was_swept_goes_to_the_yard_and_an_emptied_bin_pleases() {
    let mut w = town(12);
    build(&mut w, Kind::Council, 8, 29);
    run(&mut w, 20);
    assert!(w.waste.over == w.council.swept * 1000 && w.council.swept > 20);
    let yard = build(&mut w, Kind::WasteYard, 4, 29);
    assert_eq!(w.sweep_yard(), Some(yard));
    let over = w.waste.over;
    run(&mut w, 30);
    assert!(w.waste.over == over && w.waste.sorted > 0 && w.council.heaps.is_empty());
    assert!(houses(&w).iter().filter(|n| w.tidiness(**n) == (4, 0)).count() >= 10);
    // Not a point above a hundred.
    assert!(houses(&w).iter().all(|n| w.building(*n).unwrap().mood <= 100));
}

#[test]
fn the_quarter_that_was_asked_for_goes_first() {
    let mut w = town(20);
    run(&mut w, 40);
    let left = |w: &World, at: [i32; 2]| w.council.heaps.iter().filter(|i| { let [x, y] = place(usize::from(**i)); (x - at[0]).abs().max((y - at[1]).abs()) <= QUARTER }).count();
    let n = build(&mut w, Kind::Council, 8, 29);
    w.run(Command::UpgradeCouncil(n)).unwrap();
    for at in [[40, 20], [14, 28]] {
        if left(&w, at) == 0 { continue; }
        w.advance(21_000);
        w.run(Command::Sweep { x: at[0], y: at[1] }).unwrap();
        w.advance(20_000);
        for s in w.council.sweeps.iter().flatten() {
            let [x, y] = place(usize::from(s.field));
            assert!(left(&w, at) < 3 || (x - at[0]).abs().max((y - at[1]).abs()) <= QUARTER, "{x} {y}");
        }
        let mut seen: Vec<u16> = w.council.sweeps.iter().flatten().map(|s| s.field).collect();
        seen.dedup();
        assert_eq!(seen.len(), 3);
    }
    assert!(w.preferred().is_some());
    w.advance(FIRST);
    assert!(w.preferred().is_none());
}

#[test]
fn roads_and_offices_may_go_in_the_middle_of_sweeping() {
    for step in 0..12 {
        let mut w = town(20);
        run(&mut w, 20);
        let n = build(&mut w, Kind::Council, 8, 29);
        w.run(Command::UpgradeCouncil(n)).unwrap();
        w.advance(step * 3_700);
        let s = w.council.sweeps.iter().flatten().next().copied().unwrap();
        let [x, y] = place(usize::from(s.field));
        w.run(Command::Clear { x, y }).unwrap();
        balance(&w);
        assert!(!w.council.heaps.contains(&s.field));
        let mut copy = save::read(&save::write(&mut w)).expect("readable");
        assert_eq!(copy.council, w.council);
        run(&mut w, 2);
        run(&mut copy, 2);
        assert_eq!(copy.council, w.council);
        // Switched off they finish what they began, and begin nothing more.
        w.run(Command::Switch { building: n }).unwrap();
        run(&mut w, 1);
        assert!(w.council.sweeps.iter().all(Option::is_none));
        w.run(Command::Switch { building: n }).unwrap();
        assert!(w.council.sweeps.iter().all(Option::is_some));
        w.run(Command::Clear { x: 8, y: 29 }).unwrap();
        assert!(w.council.sweeps.iter().all(Option::is_none) && save::read(&save::write(&mut w)).is_some());
        run(&mut w, 2);
    }
}

#[test]
fn eight_hours_at_once_are_the_same_as_in_parts_and_with_loading_between() {
    let make = || {
        let mut w = town(20);
        let n = build(&mut w, Kind::Council, 8, 29);
        w.run(Command::UpgradeCouncil(n)).unwrap();
        w
    };
    let (mut a, mut b, mut c) = (make(), make(), make());
    a.advance(8 * 60 * MINUTE);
    for k in 0..96 {
        b.advance(5 * MINUTE);
        c.advance(if k % 2 == 0 { 5 * MINUTE - 7_300 } else { 5 * MINUTE + 7_300 });
        c = save::read(&save::write(&mut c)).expect("readable");
    }
    balance(&a);
    assert!(a.council.swept > 500 && save::write(&mut a) == save::write(&mut b));
    assert!(a.council == c.council && a.waste == c.waste && a.stock == c.stock);
}

/// `v22.save` is a town with bins and vans from before the office.
#[test]
fn a_town_from_before_the_office_goes_on() {
    let mut w = save::read(include_bytes!("saves/v22.save")).expect("version 22");
    assert!(w.council == Default::default() && !w.waste.bins.is_empty() && w.notes.is_empty());
    let mut again = save::read(&save::write(&mut w)).expect("readable");
    w.advance(3_600_000);
    again.advance(3_600_000);
    assert!(save::write(&mut w) == save::write(&mut again));
    balance(&w);
    // Who knew no bins yet is told.
    assert_eq!(save::read(include_bytes!("saves/v21.save")).unwrap().notes, [Note::Litter]);
}

/// Whatever is changed in a file, it is refused or stays sound.
#[test]
fn a_damaged_sweep_is_refused() {
    let mut w = town(20);
    build(&mut w, Kind::Council, 8, 29);
    run(&mut w, 10);
    assert!(save::read(&save::write(&mut w)).is_some());
    let good = w.council.clone();
    let field = good.sweeps[0].unwrap().field;
    for spoil in 0..7 {
        let c = &mut w.council;
        match spoil {
            0 => c.sweeps[0] = None,
            1 => c.sweeps[1] = c.sweeps[0],
            2 => { c.heaps.remove(&field); }
            3 => c.sweeps[0].as_mut().unwrap().until += 1,
            4 => { c.heaps.insert(index(1, 1) as u16); }
            5 => c.loose = PIECE,
            _ => c.at[2] = Some(u16::MAX),
        }
        assert!(save::read(&save::write(&mut w)).is_none(), "{spoil}");
        w.council = good.clone();
    }
}

#[test]
fn the_newspaper_prints_one_letter_about_heaps() {
    let mut w = town(20);
    w.advance(50 * MINUTE);
    let letters = |w: &World| w.paper.latest.iter().filter(|i| [i.lead, i.second].iter().flatten().any(|r| matches!(r.story, Story::Litter(n) if n >= 6))).count();
    assert!(letters(&w) > 0);
    assert!(w.paper.latest.iter().all(|i| [i.lead, i.second].iter().flatten().filter(|r| matches!(r.story, Story::Litter(_))).count() <= 1));
    let again = save::read(&save::write(&mut w)).expect("readable");
    assert_eq!(letters(&again), letters(&w));
}
