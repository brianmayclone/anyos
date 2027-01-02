//! A cohort stays with its house across school closures, waiting lists and saves.
use libanysky::rules::education::SHIFT;
use libanysky::rules::goods::{self, Good};
use libanysky::rules::island::{Ground, SIDE};
use libanysky::rules::research::TOPICS;
use libanysky::rules::seasons::LENGTH;
use libanysky::rules::{save, Command, Kind, Refused, World};

/// Two rows sharing the starting depot's road. Positions are relative to the heart.
fn town() -> World {
    let mut w = World::plain(1);
    for f in &mut w.fields {
        f.ground = Ground::Rock;
    }
    w.known = (1 << TOPICS.len()) - 1;
    w.crowns = 100_000;
    w.stock = [400; goods::COUNT];
    w.anywhere = true;
    for x in SIDE / 2 - 12..SIDE / 2 + 16 {
        if !w.field(x, SIDE / 2 + 2).top.road() {
            w.run(Command::Road { x, y: SIDE / 2 + 2 }).unwrap();
        }
    }
    w
}

fn build(w: &mut World, kind: Kind, along: i32) -> u16 {
    let x = SIDE / 2 + along;
    let y = SIDE / 2 + if kind == Kind::House { 0 } else { 3 };
    w.run(Command::Build { kind, x, y, turn: 0 }).unwrap();
    w.field(x, y).building - 1
}

fn resume(w: &mut World) -> World {
    save::read(&save::write(w)).unwrap()
}

#[test]
fn playgrounds_use_the_eight_field_boundary_and_fulfil_one_need() {
    let mut w = town();
    let near = build(&mut w, Kind::House, -8);
    let far = build(&mut w, Kind::House, 14);
    assert_eq!(w.children(), 0);
    w.advance(5 * 60_000);
    assert_eq!(w.children(), 4);
    assert_eq!(w.people(1), 20);
    let homes = |w: &World| [near, far].map(|h| w.building(h).unwrap().mood);
    assert_eq!(homes(&w), [80, 80]);

    // A three-field playground leaves eight empty fields on the left, nine on the right.
    let park = build(&mut w, Kind::Playground, 2);
    assert_eq!(w.near_child_place(near, Kind::Playground), Some(park));
    assert_eq!(w.near_child_place(far, Kind::Playground), None);
    assert_eq!(homes(&w), [100, 80]);
    let first = w.building(near).unwrap().quarter;
    build(&mut w, Kind::Playground, -4);
    assert_eq!(w.building(near).unwrap().quarter, first);
    assert_eq!(w.people(1), 20);
}

#[test]
fn a_paid_second_shift_covers_all_sixteen_children_and_survives_loading() {
    let mut w = town();
    let school = build(&mut w, Kind::School, 2);
    let homes = [-8, -6, -4, 2, 4, 6, 8, 10].map(|x| build(&mut w, Kind::House, x));
    w.advance(LENGTH);
    assert_eq!(w.children(), 16);
    assert_eq!(w.school_capacity(school), 12);
    assert_eq!(w.class_size(school), 12);
    let waiting = |w: &World| homes.iter().filter(|&&n| w.building(n).unwrap().education.school.is_none()).count();
    assert_eq!(waiting(&w), 2);

    let shift = Command::SecondShift { school };
    let before = w.crowns;
    w.crowns = SHIFT - 1;
    assert_eq!(w.run(shift), Err(Refused::Crowns));
    assert_eq!(w.school_capacity(school), 12);
    w.crowns = before;
    w.run(shift).unwrap();
    assert_eq!(w.crowns, before - SHIFT);
    assert_eq!(w.class_size(school), 16);
    assert_eq!(waiting(&w), 0);
    assert!(w.run(shift).is_err());
    assert_eq!(w.crowns, before - SHIFT);

    let mut again = resume(&mut w);
    assert_eq!(again.school_capacity(school), 16);
    assert_eq!(again.class_size(school), 16);
    again.advance(LENGTH);
    assert!(homes.iter().all(|&n| again.building(n).unwrap().education.lessons >= 1));
}

#[test]
fn losing_the_school_preserves_credit_and_frees_places_even_if_the_slot_is_reused() {
    let mut w = town();
    let school = build(&mut w, Kind::School, 2);
    let home = build(&mut w, Kind::House, 2);
    w.advance(LENGTH);
    assert_eq!(w.building(home).unwrap().education.lessons, 1);
    let b = w.building(school).unwrap();
    w.run(Command::Clear { x: b.x, y: b.y }).unwrap();
    assert_eq!(w.building(home).unwrap().education.school, None);
    build(&mut w, Kind::Condenser, 2);
    let mut w = resume(&mut w);
    w.advance(LENGTH);
    assert_eq!(w.building(home).unwrap().education.lessons, 1);
    let new_school = build(&mut w, Kind::School, 5);
    w.advance(LENGTH);
    assert_eq!(w.building(home).unwrap().education.lessons, 2);
    assert_eq!(w.class_size(new_school), 0);
}

#[test]
fn one_makerspace_takes_one_group_and_tool_shortage_delays_the_bonus() {
    let mut w = town();
    build(&mut w, Kind::School, 2);
    let home = build(&mut w, Kind::House, 2);
    let neighbor = build(&mut w, Kind::House, 4);
    let maker = build(&mut w, Kind::Makerspace, -4);
    let business = build(&mut w, Kind::Condenser, 5);
    let other = build(&mut w, Kind::Condenser, 7);

    let sign = Command::Apprentice { home, business };
    w.advance(LENGTH);
    assert!(w.run(sign).is_err());
    w.advance(LENGTH);
    w.run(sign).unwrap();
    assert!(w
        .run(Command::Apprentice {
            home: neighbor,
            business: other
        })
        .is_err());
    let assigned = w.building(home).unwrap().education;
    assert_eq!((assigned.business, assigned.mentor), (Some(business), Some(maker)));
    w.stock[Good::Tool as usize] = 0;
    w.advance(LENGTH);
    assert!(!w.trained(business));
    assert_eq!(w.building(home).unwrap().education.business, Some(business));
    assert_eq!(w.building(home).unwrap().education.lessons, 2);
    let mut w = resume(&mut w);
    // Supply the piece just before the seasonal check, so the Makerspace's
    // normal production carts cannot pick it up for an invention first.
    w.advance(LENGTH - 1);
    assert!(!w.trained(business));
    w.stock[Good::Tool as usize] = 1;
    w.advance(1);
    assert_eq!(w.stock[Good::Tool as usize], 0);
    assert!(w.trained(business));
    assert!(!w.trained(other));
    let normal = u32::from(w.building(other).unwrap().rate);
    assert!(normal > 0);
    assert_eq!(u32::from(w.building(business).unwrap().rate), (normal * 10 + 8) / 9);
    let mut w = resume(&mut w);
    w.advance(4 * LENGTH - 1);
    assert!(w.trained(business));
    w.advance(1);
    assert!(!w.trained(business));
    assert_eq!(w.building(business).unwrap().rate, w.building(other).unwrap().rate);
}

#[test]
fn a_regular_graduation_and_the_next_spring_match_offline_progress() {
    let mut w = town();
    build(&mut w, Kind::School, 2);
    let home = build(&mut w, Kind::House, 2);
    w.advance(2 * LENGTH);
    assert_eq!(w.building(home).unwrap().education.lessons, 2);
    let people = w.people(1);
    let mut away = resume(&mut w);
    w.advance(4 * LENGTH - 1);
    assert_eq!(w.children(), 2);
    w.advance(1);
    assert_eq!(w.children(), 0);
    assert_eq!(w.people(1), people);
    w.advance(2 * LENGTH);
    assert_eq!(w.children(), 2);
    assert_eq!(w.building(home).unwrap().education.lessons, 0);
    assert_eq!(away.catch_up(6 * LENGTH), 6 * LENGTH);
    assert_eq!(away.building(home).unwrap().education, w.building(home).unwrap().education);
    assert_eq!(away.people(1), people);
}

#[test]
fn a_waiting_group_precedes_a_nearer_newcomer_with_a_kindergarten() {
    let mut w = town();
    let homes = [-8, -6, -4, 2, 4, 6].map(|x| build(&mut w, Kind::House, x));
    w.advance(LENGTH);
    let school = build(&mut w, Kind::School, 2);
    let care = build(&mut w, Kind::Kindergarten, 10);
    let newcomer = build(&mut w, Kind::House, 8);
    w.advance(30_000);
    assert_eq!(w.near_child_place(newcomer, Kind::Kindergarten), Some(care));
    assert_eq!(w.class_size(school), 12);
    for home in homes {
        assert_eq!(w.building(home).unwrap().education.school, Some(school));
    }
    assert_eq!(w.building(newcomer).unwrap().education.school, None);
    w.advance(LENGTH);
    assert_eq!(w.building(newcomer).unwrap().education.school, Some(school));
    assert_eq!(w.building(newcomer).unwrap().education.lessons, 0);
}

#[test]
fn childcare_breaks_equal_waits_and_another_school_can_take_the_overflow() {
    let mut w = town();
    let school = build(&mut w, Kind::School, 2);
    for x in [-6, -4, 2, 4, 6, 8] {
        build(&mut w, Kind::House, x);
    }
    let far = build(&mut w, Kind::House, -8);
    w.advance(30_000);
    w.assign_classes();
    assert_eq!(w.building(far).unwrap().education.school, None);
    build(&mut w, Kind::Kindergarten, -10);
    w.assign_classes();
    assert_eq!(w.building(far).unwrap().education.school, Some(school));
    let other = build(&mut w, Kind::School, -5);
    w.assign_classes();
    assert_eq!(w.class_size(school) + w.class_size(other), 14);
    assert!(w
        .all()
        .filter(|(_, b)| b.kind == Kind::House)
        .all(|(_, h)| h.education.school.is_some()));
}

#[test]
fn losing_the_mentor_releases_both_reservations_before_rebuilding() {
    let mut w = town();
    build(&mut w, Kind::School, 2);
    let home = build(&mut w, Kind::House, 2);
    let maker = build(&mut w, Kind::Makerspace, -4);
    let business = build(&mut w, Kind::Condenser, 5);
    w.advance(2 * LENGTH);
    let sign = Command::Apprentice { home, business };
    w.run(sign).unwrap();
    let b = w.building(maker).unwrap();
    w.run(Command::Clear { x: b.x, y: b.y }).unwrap();
    let cohort = w.building(home).unwrap().education;
    assert_eq!((cohort.lessons, cohort.mentor, cohort.business), (2, None, None));
    build(&mut w, Kind::Makerspace, -4);
    let mut w = resume(&mut w);
    w.advance(LENGTH - 1);
    let tools = w.stock[Good::Tool as usize];
    assert!(tools > 0);
    w.advance(1);
    assert!(!w.trained(business));
    assert_eq!(w.stock[Good::Tool as usize], tools);
    w.run(sign).unwrap();
    w.advance(LENGTH);
    assert!(w.trained(business));
}

#[test]
fn an_invalid_school_reference_does_not_survive_load() {
    let mut w = town();
    let home = build(&mut w, Kind::House, 2);
    w.advance(30_000);
    w.buildings[home as usize].as_mut().unwrap().education.school = Some(home);
    assert!(save::read(&save::write(&mut w)).is_none());
}
