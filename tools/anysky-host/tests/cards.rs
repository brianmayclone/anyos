//! Punched cards: what they switch, what they need, and LOTSE's old stacks.

use libanysky::rules::cards::{Card, Sign, What, LARGE, MOST, SMALL, STOPPED};
use libanysky::rules::goods::COUNT;
use libanysky::rules::island::{Ground, SIDE};
use libanysky::rules::lotse::Rule;
use libanysky::rules::memory::{self, MEMORIES};
use libanysky::rules::research::{Topic, TOPICS};
use libanysky::rules::sites::Site;
use libanysky::rules::{save, Command, Good, Kind, Refused, World};
use libanysky::view::punch::{rows, six, spell};

const M: i32 = SIDE / 2;

/// An isle with steam, people of all levels, the three machines and a gear shop.
fn town() -> World {
    let mut w = World::plain(1);
    w.fields.iter_mut().for_each(|f| if f.ground == Ground::Sky { f.ground = Ground::Rock });
    w.known = (1 << TOPICS.len()) - 1;
    w.anywhere = true;
    let mut x = M - 14;
    for kind in [Kind::Puncher, Kind::Reader, Kind::SmallReader, Kind::GearShop, Kind::Kitchen, Kind::Boiler, Kind::Boiler] {
        rich(&mut w);
        w.run(Command::Build { kind, x, y: M + 8, turn: 0 }).unwrap();
        x += kind.spec().size[0];
    }
    for level in [1u8, 2, 3, 4, 1, 2, 3, 4] {
        w.run(Command::Build { kind: Kind::House, x, y: M + 8, turn: 0 }).unwrap();
        let b = w.buildings.iter_mut().flatten().last().unwrap();
        (b.level, b.people) = (level, libanysky::rules::people::beds(level));
        x += 2;
    }
    for x in M - 14..M + 18 {
        let _ = w.run(Command::Pipe { x, y: M + 10 });
        let _ = w.run(Command::Road { x, y: M + 11 });
    }
    pass(&mut w, 20);
    w
}
fn rich(w: &mut World) {
    w.crowns = 1_000_000;
    w.stock = [150; COUNT];
    for b in w.buildings.iter_mut().flatten().filter(|b| b.kind == Kind::Boiler) {
        b.has = [900, 900, 0];
    }
}
/// Seconds in which nothing runs out.
fn pass(w: &mut World, seconds: u32) {
    for _ in 0..seconds {
        rich(w);
        w.advance(1000);
    }
}
fn good(good: Good, above: bool, level: u16) -> Sign {
    Sign { what: What::Good(good), above, level }
}
fn card(when: Sign, kind: Kind, on: bool) -> Card {
    Card { when, and: None, kind, on }
}
fn punch(w: &mut World, deck: usize, card: Card) -> Result<(), Refused> {
    w.run(Command::Punch { deck: deck as u8, n: u8::MAX, card })
}
fn the(w: &World, kind: Kind) -> (u16, bool, u8) {
    w.all().find(|(_, b)| b.kind == kind).map(|(n, b)| (n, b.on, b.paused)).unwrap()
}

#[test]
fn a_card_switches_without_any_computing_power() {
    let mut w = town();
    assert!(!w.awake());
    assert!(w.reading(LARGE) > 0 && w.reading(SMALL) > 0, "the readers have steam and people");
    punch(&mut w, LARGE, card(good(Good::Brass, true, 100), Kind::GearShop, false)).unwrap();
    pass(&mut w, 15);
    let (_, on, paused) = the(&w, Kind::GearShop);
    assert!(!on && paused == STOPPED);
    // Not true any more: the opposite.
    w.run(Command::Punch { deck: 0, n: 0, card: card(good(Good::Brass, true, 200), Kind::GearShop, false) }).unwrap();
    pass(&mut w, 15);
    assert_eq!((the(&w, Kind::GearShop).1, the(&w, Kind::GearShop).2), (true, 0));
}

#[test]
fn the_last_card_that_applies_decides() {
    let mut w = town();
    punch(&mut w, LARGE, card(good(Good::Brass, true, 100), Kind::GearShop, false)).unwrap();
    punch(&mut w, LARGE, card(good(Good::Steel, true, 100), Kind::GearShop, true)).unwrap();
    assert_eq!(w.verdict(LARGE), [(Kind::GearShop, true)]);
    w.run(Command::RaiseCard { deck: 0, n: 1 }).unwrap();
    assert_eq!(w.verdict(LARGE), [(Kind::GearShop, false)]);
    // A later card that does not apply changes nothing.
    punch(&mut w, LARGE, card(good(Good::Steel, false, 5), Kind::GearShop, true)).unwrap();
    assert_eq!(w.verdict(LARGE), [(Kind::GearShop, false)]);
}

#[test]
fn small_cards_know_two_conditions_and_come_first() {
    let mut w = town();
    let two = Card { and: Some(good(Good::Steel, false, 5)), ..card(good(Good::Brass, true, 100), Kind::GearShop, false) };
    assert_eq!(punch(&mut w, LARGE, two), Err(Refused::Nothing));
    punch(&mut w, SMALL, two).unwrap();
    assert_eq!(w.verdict(SMALL), [(Kind::GearShop, true)]);
    punch(&mut w, LARGE, card(good(Good::Brass, true, 100), Kind::GearShop, false)).unwrap();
    for _ in 0..30 {
        pass(&mut w, 1);
        assert!(the(&w, Kind::GearShop).1);
    }
}

#[test]
fn a_thick_stack_takes_longer() {
    let mut w = town();
    let k = w.reading(LARGE);
    let slow = |n: u32| (n * 5000 * 1000 / k).div_ceil(5000) * 5;
    for _ in 0..MOST[LARGE] {
        punch(&mut w, LARGE, card(good(Good::Brass, true, 100), Kind::GearShop, false)).unwrap();
    }
    assert_eq!(punch(&mut w, LARGE, Card::default()), Err(Refused::DeckFull));
    pass(&mut w, slow(MOST[LARGE] as u32) - 6);
    assert!(the(&w, Kind::GearShop).1);
    pass(&mut w, 12);
    assert!(!the(&w, Kind::GearShop).1);
}

#[test]
fn it_goes_on_in_the_heaviest_storm() {
    let mut w = town();
    while w.storm < 3 {
        rich(&mut w);
        w.advance(1000);
    }
    assert!(w.reading(LARGE) > 0 && w.reading(SMALL) > 0);
    punch(&mut w, LARGE, card(Sign { what: What::Storm, above: true, level: 0 }, Kind::Kitchen, false)).unwrap();
    pass(&mut w, 10);
    assert!(!the(&w, Kind::Kitchen).1);
    while w.storm > 0 || w.next_storm().is_some_and(|s| s.0 < w.now + 200_000) {
        rich(&mut w);
        w.advance(1000);
    }
    pass(&mut w, 15);
    assert!(the(&w, Kind::Kitchen).1);
}

#[test]
fn a_reader_cannot_be_stopped_by_its_own_cards() {
    let mut w = town();
    for kind in [Kind::Reader, Kind::SmallReader, Kind::Puncher, Kind::Boiler, Kind::House] {
        assert_eq!(punch(&mut w, LARGE, card(good(Good::Brass, true, 1), kind, false)), Err(Refused::Nothing), "{kind:?}");
    }
}

#[test]
fn punching_needs_a_punch_and_the_right_research() {
    let mut w = town();
    let c = Card::default();
    w.known &= !(1 << Topic::SmallCards as u32);
    assert_eq!(punch(&mut w, SMALL, c), Err(Refused::Unknown));
    let building = the(&w, Kind::Puncher).0;
    w.run(Command::Switch { building }).unwrap();
    assert_eq!(punch(&mut w, LARGE, c), Err(Refused::NoPuncher));
}

#[test]
fn cards_come_before_the_rules_of_lotse() {
    let mut w = town();
    w.thinks = [0; 2];
    w.rules.push(Rule { good: Good::Brass, above: true, level: 1, kind: Kind::GearShop, on: false });
    punch(&mut w, LARGE, card(good(Good::Brass, true, 1), Kind::GearShop, true)).unwrap();
    assert!(w.carded(Kind::GearShop) && !w.carded(Kind::Kitchen));
    let building = the(&w, Kind::Reader).0;
    w.run(Command::Switch { building }).unwrap();
    assert!(!w.carded(Kind::GearShop), "a stack that nobody reads says nothing");
}

#[test]
fn stacks_are_saved_and_time_can_pass_in_parts() {
    let mut w = town();
    punch(&mut w, LARGE, card(Sign { what: What::Night, above: true, level: 0 }, Kind::Kitchen, false)).unwrap();
    punch(&mut w, SMALL, Card { and: Some(good(Good::Tube, true, 20)), ..Card::default() }).unwrap();
    w.memories = 5;
    let bytes = save::write(&mut w);
    let mut again = save::read(&bytes).unwrap();
    assert_eq!((again.decks == w.decks, again.memories), (true, 5));
    assert_eq!(bytes, save::write(&mut again));
    w.advance(1_800_000);
    for _ in 0..600 {
        again.advance(3000);
    }
    assert_eq!(save::write(&mut w), save::write(&mut again));
}

#[test]
fn an_old_stack_is_read_only_in_its_order() {
    for seed in 0..200 {
        for stack in 0..memory::COUNT {
            let mut order = memory::found(seed, stack);
            assert!(!order.is_sorted());
            order.sort();
            assert_eq!(order, [0, 1, 2, 3, 4]);
            assert!((0..5).all(|c| { let (number, line) = memory::legible(seed, stack, c); number || line }));
        }
    }
    let mut w = town();
    let order = [0, 1, 2, 3, 4];
    let at = |site| MEMORIES.iter().position(|m| m.site == site).unwrap() as u8;
    let stack = at(Site::Glass);
    assert_eq!(w.run(Command::Recall { stack, order }), Err(Refused::Nothing), "nobody lives there");
    let mut isle = libanysky::rules::sites::Isle::default();
    isle.site = Site::Glass;
    w.isles.push(isle);
    assert_eq!(w.run(Command::Recall { stack, order: [1, 0, 2, 3, 4] }), Err(Refused::Jumbled));
    let before = w.lotse.rounds;
    w.run(Command::Recall { stack, order }).unwrap();
    assert!(w.remembers(stack.into()) && w.lotse.rounds.iter().zip(before).all(|(a, b)| *a > b));
    assert_eq!(w.run(Command::Recall { stack, order }), Err(Refused::Nothing), "only once");
}

#[test]
fn the_holes_are_the_real_code() {
    // 12-1, 11-1, 0-2 and a single hole for numbers.
    assert_eq!([rows('A'), rows('J'), rows('S'), rows('0'), rows('9')], [0b1001, 0b1010, 0b10100, 0b100, 1 << 11]);
    assert_eq!([six('A'), six('R'), six('Z'), six('7'), six(' ')], [0b110001, 0b101001, 0b011001, 0b000111, 0]);
    assert_eq!(spell("Röhre über Straße"), "ROEHRE UEBER STRASSE");
    let mut seen = Vec::new();
    for c in ('A'..='Z').chain('0'..='9') {
        assert!(!seen.contains(&rows(c)) && rows(c).count_ones() <= 2, "{c}");
        seen.push(rows(c));
    }
}

#[test]
fn observatory_shutter_and_power_have_independent_verdicts() {
    let mut w = town();
    let n = (SIDE / 2 + 6, SIDE / 2 - 9);
    rich(&mut w);
    w.run(Command::Build { kind: Kind::Observatory, x: n.0, y: n.1, turn: 0 }).unwrap();
    let power = card(good(Good::Brass, true, 10),Kind::Observatory,true);
    let shutter = card(good(Good::Brass, true, 10),Kind::Observatory,false).target(Kind::Observatory,true);
    punch(&mut w,LARGE,power).unwrap();
    punch(&mut w,SMALL,shutter).unwrap();
    pass(&mut w,20);
    assert_eq!(w.observation_card(),Some(false));
    assert!(w.all().find(|(_, b)| b.kind == Kind::Observatory).unwrap().1.on);
    let bytes = save::write(&mut w);
    let mut w = save::read(&bytes).unwrap();
    assert!(w.decks[SMALL].cards[0].shutter());
    assert_eq!(w.verdict(LARGE),vec![(Kind::Observatory,true)]);
    assert_eq!(w.observation_card(),Some(false));
    w.run(Command::DropCard { deck: SMALL as u8, n: 0 }).unwrap();
    assert_eq!(w.observation_card(),None);
}
