//! The rules of the campaign without a window: every way can be played to
//! its end, answers change what comes, and saves keep all of it.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libforger/src/block.rs"]
mod block;
#[path = "../../libs/libforger/src/math.rs"]
mod math;
#[path = "../../libs/libforger/src/story.rs"]
mod story;

use std::collections::BTreeSet;
use story::choices::*;
use story::tasks::{all, by_number, Need};
use story::{Facts, Refused, Story, Taker, Who};

const PLENTY: Facts = Facts { carries: &|_| u16::MAX, stands: &|_| u16::MAX, joined: 99, stop: None, depth: 99.0, rides: true, homes: 99, water: None, blown: true, works: &|_| 99, power: 999.0, lit: 99, caught: true, places: 9, staked: [31; 2], line: 63, built: [7; 2], read: 15, known: u32::MAX, chain: 9999.0, sealed: 100, closed: 255, spring: true, dry: 7, flooded: true, lower: 99, ring: [99; 7], burns: 9999.0, cities: 2, pages: 1, temples: 1, sailed: 400, under: 99, above: 255, herd: 9, kinds: 6, quenched: 60, fed: 40, icefish: 1, frozen: 400, beacon: true, voyage: 900, home: true, rescued: 1, smuggled: 1, trail: 1, culled: 1, raids: 1, led: 1, shed: true, second: true, record: true, copied: 1, street: 1, skill: 5, branch: true, cargo: 999, posted: 1, glass: 99, swift: 200, dash: true };
const NOTHING: Facts = Facts { carries: &|_| 0, stands: &|_| 0, joined: 0, stop: None, depth: 0.0, rides: false, homes: 0, water: None, blown: false, works: &|_| 0, power: 0.0, lit: 0, caught: false, places: 0, staked: [0; 2], line: 0, built: [0; 2], read: 0, known: 0, chain: 0.0, sealed: 0, closed: 0, spring: false, dry: 0, flooded: false, lower: 0, ring: [0; 7], burns: 0.0, cities: 0, pages: 0, temples: 0, sailed: 0, under: 0, above: 0, herd: 0, kinds: 0, quenched: 0, fed: 0, icefish: 0, frozen: 0, beacon: false, voyage: 0, home: false, rescued: 0, smuggled: 0, trail: 0, culled: 0, raids: 0, led: 0, shed: false, second: false, record: false, copied: 0, street: 0, skill: 0, branch: false, cargo: 0, posted: 0, glass: 0, swift: 0, dash: false };

/// The next village whose fountain is still dry.
fn dry(s: &Story) -> Option<i32> {
    s.open().flat_map(|t| t.needs.iter().enumerate().map(move |(i, n)| (t.number, i, n))).find_map(|(t, i, n)| if let Need::Water(k) = n { (s.handed(t, i) == 0).then_some(*k) } else { None })
}

/// Do everything that is open until nothing is left. `answer` decides.
fn play(answer: &dyn Fn(u8) -> u8) -> (Story, Vec<u8>) {
    let mut s = Story::default();
    let mut order = Vec::new();
    for _ in 0..400 {
        if let Some((c, _)) = s.question() {
            assert!(s.decide(c, answer(c)));
        }
        for who in Who::ALL {
            while s.hand(who, |_| 7).is_ok() {}
        }
        for stop in 0..9 {
            while s.hand(Taker::Stop(stop), |_| 7).is_ok() {}
        }
        let stop = s.open().flat_map(|t| t.needs).find_map(|n| if let Need::Reach(k) = n { Some(*k) } else { None });
        // Whoever has news drives from stop to stop.
        let news = s.open().flat_map(|t| t.needs.iter().enumerate().map(move |(i, n)| (t.number, i, n))).find_map(|(t, i, n)| if let Need::Tell(k) = n { (s.handed(t, i) == 0).then_some(*k) } else { None });
        let stop = stop.or(news);
        let water = dry(&s);
        order.extend(s.check(&Facts { stop, water, ..PLENTY }).iter().map(|t| t.number));
        if s.open().next().is_none() {
            break;
        }
    }
    (s, order)
}

#[test]
fn numbers_are_unique_and_lead_somewhere() {
    let numbers: BTreeSet<u8> = all().map(|t| t.number).collect();
    assert_eq!(numbers.len(), all().count());
    for t in all() {
        assert!(t.number < 128 && !t.needs.is_empty(), "{}", t.name);
        assert!(t.after.iter().all(|n| numbers.contains(n) && *n != t.number), "{}", t.name);
        if let Some((c, w)) = t.only {
            assert!((w as usize) < CHOICES[c as usize].ways.len(), "{}", t.name);
        }
        for n in t.needs {
            if let Need::Bring(_, id, n) | Need::Supply(_, id, n) | Need::Carry(id, n) | Need::Stand(id, n) = n {
                assert!(*n > 0 && !block::name(*id).is_empty(), "{}", t.name);
            }
        }
    }
}

#[test]
fn every_way_can_be_played_to_the_end() {
    let mut met = BTreeSet::new();
    for (owner, power, north, truth, core, dam, light) in [(0, 0, 0, 0, 0, 0, 0), (1, 1, 1, 1, 1, 1, 1), (2, 0, 1, 2, 2, 0, 2)] {
        for (coal, rails) in (0..2).flat_map(|c| (0..3).map(move |r| (c, r))) {
            let (s, order) = play(&|c| [coal, rails, owner, power, north, truth, core, dam, light, coal, (coal + rails) % 3, coal][c as usize]);
            assert_eq!(s.way(OWNER), Some(owner));
            assert!(s.open().next().is_none(), "stuck at {:?}", s.open().map(|t| t.name).collect::<Vec<_>>());
            assert_eq!((s.way(COAL), s.way(RAILS)), (Some(coal), Some(rails)));
            for t in all() {
                let mine = t.only.is_none_or(|(c, w)| s.way(c) == Some(w));
                assert_eq!(s.is_done(t.number), mine, "{}", t.name);
            }
            met.extend(order);
        }
    }
    assert_eq!(met.len(), all().count(), "some task belongs to no way");
}

#[test]
fn nothing_opens_or_ends_by_itself() {
    let mut s = Story::default();
    assert!(s.check(&NOTHING).is_empty());
    assert_eq!(s.open().map(|t| t.number).collect::<Vec<_>>(), [0]);
    assert!(!s.decide(COAL, 0), "not asked yet");
    assert_eq!(s.hand(Who::Jorin, |_| 99), Err(Refused::NotNow));
    assert_eq!(s.chapter(), 1);
}

#[test]
fn goods_come_in_loads_and_never_too_many() {
    let mut s = Story::default();
    s.check(&PLENTY);
    assert_eq!(s.hand(Who::Jorin, |_| 0), Err(Refused::Lacks(block::IRON_ORE, 12)));
    assert_eq!(s.hand(Who::Jorin, |id| if id == block::IRON_ORE { 8 } else { 0 }), Ok((block::IRON_ORE, 8)));
    assert_eq!(s.hand(Who::Jorin, |id| if id == block::IRON_ORE { 8 } else { 0 }), Ok((block::IRON_ORE, 4)));
    assert_eq!(s.hand(Who::Jorin, |id| if id == block::IRON_ORE { 8 } else { 0 }), Err(Refused::Lacks(block::COAL_ORE, 16)));
    assert!(!s.is_done(1));
    assert_eq!(s.hand(Who::Jorin, |_| 500), Ok((block::COAL_ORE, 16)));
    s.check(&NOTHING);
    assert!(s.is_done(1) && s.trust(Who::Jorin) == 1);
}

#[test]
fn first_winter_and_both_coal_choices() {
    for way in [0, 1] {
        let mut s = Story::default();
        s.check(&PLENTY);
        for (who, item, amount) in [
            (Who::Jorin, block::IRON_ORE, 12), (Who::Jorin, block::COAL_ORE, 16),
            (Who::Mara, block::WOOD_LOG, 64), (Who::Mara, block::BREAD, 12),
        ] {
            assert_eq!(s.hand(who, |_| 500), Ok((item, amount)));
        }
        s.check(&NOTHING);
        s.check(&Facts { depth: 24.0, ..PLENTY });
        assert!(!s.is_done(3));
        s.check(&Facts { depth: 25.0, ..PLENTY });
        assert!(s.is_done(3));
        assert_eq!(s.hand(Who::Mara, |_| 500), Ok((block::COAL_ORE, 40)));
        assert!(s.decide(COAL, way));
        s.check(&NOTHING);
        if way == 0 {
            assert_eq!(s.hand(Who::Jorin, |_| 500), Ok((block::IRON, 8)));
        } else {
            assert_eq!(s.hand(Who::Mara, |_| 500), Ok((block::BRICK, 48)));
            assert_eq!(s.hand(Who::Mara, |_| 500), Ok((block::GLASS, 12)));
        }
        s.check(&NOTHING);
        assert_eq!(s.chapter(), 2);
    }
}

#[test]
fn old_deliveries_count_towards_the_lower_targets() {
    let mut start = Story::default();
    start.check(&PLENTY);
    // Old save records: task, requirement index, little-endian quantity.
    let mut bytes = start.pack();
    bytes.extend([1, 0, 30, 0, 1, 1, 20, 0, 2, 0, 50, 0, 2, 1, 14, 0]);
    let mut s = Story::unpack(&bytes).unwrap();
    assert_eq!(s.pack(), bytes);
    // Jorin also accepts fish for an unrelated errand. Offer only the boiler supplies.
    assert!(s.hand(Who::Jorin, |id| if matches!(id, block::IRON_ORE | block::COAL_ORE) { 500 } else { 0 }).is_err());
    assert_eq!((s.handed(1, 0), s.handed(1, 1)), (30, 20));
    s.check(&NOTHING);
    assert!(s.is_done(0) && s.is_done(1) && !s.is_done(2));
    assert_eq!(s.hand(Who::Mara, |_| 500), Ok((block::WOOD_LOG, 14)));
    s.check(&NOTHING);
    let mut restored = Story::unpack(&s.pack()).unwrap();
    restored.check(&NOTHING);
    assert!((0..=2).all(|n| restored.is_done(n)));
    assert_eq!((restored.trust(Who::Jorin), restored.trust(Who::Mara)), (1, 2));
}

#[test]
fn an_answer_stays_and_moves_trust() {
    let mut s = Story::default();
    while s.question().is_none() {
        Who::ALL.into_iter().for_each(|w| while s.hand(w, |_| 500).is_ok() {});
        s.check(&PLENTY);
    }
    let before = s.trust(Who::Jorin);
    assert!(!s.decide(COAL, 2) && !s.decide(RAILS, 0));
    assert!(s.decide(COAL, 1) && !s.decide(COAL, 0));
    assert_eq!((s.way(COAL), s.trust(Who::Jorin) - before), (Some(1), 3));
}

#[test]
fn saves_keep_the_story_and_refuse_nonsense() {
    let mut s = Story::default();
    s.check(&PLENTY);
    s.hand(Who::Mara, |_| 200).unwrap();
    let b = s.pack();
    assert_eq!(Story::unpack(&b), Some(s));
    assert_eq!(Story::unpack(&b[..b.len() - 1]), None);
    assert_eq!(Story::unpack(&[]), None);
    let mut wrong = Story::default().pack();
    wrong[16] = 9;
    assert_eq!(Story::unpack(&wrong), None);
}

#[test]
fn every_end_can_be_reached() {
    // The answers and Levin's trust, as a save has them.
    let with = |truth: u8, light: u8, levin: i8| {
        let mut b = Story::default().pack();
        b[16 + TRUTH as usize] = truth + 1;
        b[16 + LIGHT as usize] = light + 1;
        b[16 + KEPT + Who::Levin as usize] = levin as u8;
        Story::unpack(&b).unwrap().end()
    };
    assert_eq!(Story::default().end(), None);
    assert_eq!(with(0, 0, 4), Some(End::OpenLand));
    assert_eq!(with(2, 0, 3), Some(End::OpenLand), "the north can still be won");
    assert_eq!(with(2, 0, -2), Some(End::Divided));
    assert_eq!(with(0, 1, 4), Some(End::Company));
    assert_eq!(with(0, 2, 4), Some(End::Tower));
}

/// Whatever side tasks lie around, somebody always tells of the main one.
#[test]
fn somebody_always_tells_how_it_goes_on() {
    let mut s = Story::default();
    let mut seen = 0;
    loop {
        let Some(main) = s.open().find(|t| !t.side) else { break };
        let who = Who::ALL.into_iter().find(|w| s.business(*w, |_| 0).is_some_and(|t| t.number == main.number));
        assert!(who.is_some(), "nobody tells of {}", main.name);
        if s.open().any(|t| t.number == 16) {
            // With a fish in the bag Jorin speaks of his lunch, unless he
            // waits for something himself.
            let waits = main.needs.iter().any(|n| matches!(n, Need::Bring(Who::Jorin, ..)));
            let now = s.business(Who::Jorin, |id| (id == block::FISH) as u16).unwrap().number;
            assert_eq!(now, if waits { main.number } else { 16 });
        }
        for n in main.needs {
            if let Some((who, only, _)) = n.goods() {
                while s.hand(who, |id| if id == only { 999 } else { 0 }).is_ok() {}
            }
        }
        if let Some((c, _)) = s.question() {
            assert!(s.decide(c, 0));
        }
        let stop = main.needs.iter().find_map(|n| if let Need::Reach(k) = n { Some(*k) } else { None });
        // One village after the other.
        while let Some(k) = dry(&s).filter(|_| main.needs.iter().filter(|n| matches!(n, Need::Water(_))).count() > 1) {
            s.check(&Facts { water: Some(k), ..NOTHING });
        }
        for n in main.needs {
            if let Need::Tell(k) = n {
                s.check(&Facts { stop: Some(*k), ..NOTHING });
            }
        }
        s.check(&Facts { stop, ..PLENTY });
        assert!(s.is_done(main.number), "{}", main.name);
        seen += 1;
    }
    // The mine comes to life on the way.
    assert!(seen == 57 && !s.is_done(16), "{seen}");
}

/// People at a stop take what is for them and nothing else, load by load.
#[test]
fn villages_along_the_line_are_supplied() {
    let mut b = Story::default().pack();
    // Everything of the first two chapters and the fifth village.
    (b[0], b[1], b[2]) = (0xFF, 0xFF, 0b1111);
    (b[16], b[17]) = (1, 1);
    let mut s = Story::unpack(&b).unwrap();
    assert_eq!(s.chapter(), 3);
    assert_eq!(s.business(Taker::Stop(1), |_| 0).map(|t| t.number), Some(20));
    assert_eq!(s.business(Taker::Stop(5), |_| 0).map(|t| t.number), Some(97), "nothing but the errand");
    assert_eq!(s.business(Taker::Stop(9), |_| 0).map(|t| t.number), None);
    assert_eq!(s.business(Who::Kasper, |_| 0).map(|t| t.number), Some(20));
    assert_eq!(s.hand(Taker::Stop(1), |id| if id == block::COAL_ORE { 500 } else { 0 }), Ok((block::COAL_ORE, 60)));
    assert_eq!(s.hand(Taker::Stop(1), |id| if id == block::COAL_ORE { 500 } else { 0 }), Err(Refused::Lacks(block::GLASS, 12)));
    assert_eq!(s.hand(Taker::Stop(4), |id| if id == block::COAL_ORE { 50 } else { 0 }), Ok((block::COAL_ORE, 50)));
    let kept = Story::unpack(&s.pack()).unwrap();
    assert_eq!((kept.handed(20, 0), kept.handed(20, 6)), (60, 50));
}

/// Water and a storm are over once they were seen, also after a save.
#[test]
fn what_was_seen_once_stays_true() {
    let mut b = Story::default().pack();
    (b[0], b[1], b[2]) = (0xFF, 0xFF, 0b1_1111);
    (b[16], b[17]) = (1, 1);
    let mut s = Story::unpack(&b).unwrap();
    assert!(s.check(&Facts { water: Some(2), ..NOTHING }).is_empty());
    assert!(s.check(&Facts { water: Some(1), ..NOTHING }).is_empty());
    let mut s = Story::unpack(&s.pack()).unwrap();
    assert_eq!(s.check(&Facts { water: Some(3), ..NOTHING }).iter().map(|t| t.number).collect::<Vec<_>>(), [21]);
    assert_eq!(s.question().map(|q| q.0), Some(OWNER));
}

/// Machines have to run once, all of them, but not at the same time. The
/// light has to come back after it went out.
#[test]
fn the_first_light_comes_goes_and_comes_back() {
    let mut b = Story::default().pack();
    // Everything of the first three chapters.
    b[..4].copy_from_slice(&u32::MAX.to_le_bytes());
    b[4] = 0b11;
    b[16..19].copy_from_slice(&[1, 1, 1]);
    let mut s = Story::unpack(&b).unwrap();
    assert_eq!((s.chapter(), s.open().next().map(|t| t.number)), (4, Some(34)));
    let only = |s: &mut Story, id: block::Id, n: u16| s.check(&Facts { works: &|what| if what == id { n } else { 0 }, ..NOTHING }).len();
    assert_eq!(only(&mut s, block::WATER_WHEEL, 1) + only(&mut s, block::WATER_WHEEL, 2) + only(&mut s, block::LAMP, 4), 0);
    s = Story::unpack(&s.pack()).unwrap();
    assert_eq!(only(&mut s, block::SWITCH, 1), 1);
    assert!(s.decide(POWER, 1));
    assert_eq!(s.check(&NOTHING)[0].number, 35);
    assert_eq!(s.hand(Who::Jorin, |_| 500), Ok((block::COAL_ORE, 96)));
    assert_eq!(s.check(&Facts { works: &|_| 9, power: 199.0, ..NOTHING }).len(), 0);
    assert_eq!(s.check(&Facts { power: 240.0, ..NOTHING })[0].number, 37);
    let light = |s: &mut Story, lit: u16| s.check(&Facts { lit, ..NOTHING }).iter().map(|t| t.number).collect::<Vec<_>>();
    assert!(light(&mut s, 4).is_empty());
    assert_eq!((light(&mut s, 5), light(&mut s, 0), light(&mut s, 5)), (vec![38], vec![], vec![39]));
    assert_eq!(s.business(Who::Levin, |_| 9).map(|t| t.number), None);
    assert_eq!(s.check(&Facts { caught: true, ..NOTHING })[0].number, 40);
    assert_eq!(s.business(Who::Levin, |_| 0).map(|t| t.number), Some(41));
}

/// Stakes count one by one, in any order, and a save keeps them.
#[test]
fn the_way_to_the_north_is_surveyed_and_built() {
    let mut b = Story::default().pack();
    // Everything of the first four chapters.
    b[..5].copy_from_slice(&[0xFF; 5]);
    b[5] = 0b111;
    b[16..20].copy_from_slice(&[1; 4]);
    let mut s = Story::unpack(&b).unwrap();
    let number = |v: Vec<&'static story::tasks::Task>| v.iter().map(|t| t.number).collect::<Vec<_>>();
    assert_eq!((s.chapter(), s.open().next().map(|t| t.number)), (5, Some(43)));
    assert!(s.check(&Facts { places: 4, ..NOTHING }).is_empty());
    assert_eq!(number(s.check(&Facts { places: 5, ..NOTHING })), [43]);
    for (staked, now) in [([0b100, 0], [0b100, 0]), ([0b100, 0], [0b100, 0]), ([0, 0b1], [0b100, 1]), ([0b11011, 0], [31, 1]), ([0, 0b1110], [31, 15])] {
        assert!(s.check(&Facts { staked, ..NOTHING }).is_empty());
        s = Story::unpack(&s.pack()).unwrap();
        assert_eq!([s.surveyed(0), s.surveyed(1)], now);
    }
    assert_eq!(s.progress(&all().find(|t| t.number == 44).unwrap(), 1, &NOTHING), (4, 5));
    assert_eq!(number(s.check(&Facts { staked: [0, 0b10000], ..NOTHING })), [44]);
    assert!(s.decide(NORTH, 1));
    s.check(&NOTHING);
    assert_eq!(s.open().next().map(|t| t.number), Some(47));
    assert!(s.check(&Facts { line: 0b11111, ..NOTHING }).is_empty(), "not there yet");
    assert_eq!(number(s.check(&Facts { line: 0b111111, ..NOTHING })), [47]);
}

#[test]
fn stations_and_diaries_count_part_by_part() {
    let mut b = Story::default().pack();
    b[..5].copy_from_slice(&[0xFF; 5]);
    b[5] = 0b1011_1111 | 1 << 6;
    b[16..21].copy_from_slice(&[1; 5]);
    let mut s = Story::unpack(&b).unwrap();
    assert_eq!(s.open().next().map(|t| t.number), Some(48));
    s.check(&Facts { built: [0b101, 0], ..NOTHING });
    s = Story::unpack(&s.pack()).unwrap();
    // The north is out of sight now, and what stood there stays counted.
    assert!(s.check(&Facts { built: [0, 0b111], ..NOTHING }).is_empty());
    assert_eq!((s.counted(Need::Station(0)), s.counted(Need::Station(1))), (0b101, 0b111));
    assert_eq!(s.check(&Facts { built: [0b010, 0], ..NOTHING })[0].number, 48);
    let packed = |id| (id == block::SUIT || id == block::COUNTER) as u16;
    assert!(s.check(&Facts { read: 0b0111, carries: &packed, ..NOTHING }).is_empty());
    assert!(s.check(&Facts { read: 0b1000, ..NOTHING }).is_empty(), "without a suit");
    assert_eq!(s.check(&Facts { carries: &packed, ..NOTHING })[0].number, 49);
    assert!(s.question().is_some_and(|(c, _)| c == TRUTH));
    for (way, next) in [(0, 51), (1, 52), (2, 53)] {
        let mut s = s.clone();
        assert!(s.decide(TRUTH, way));
        s.check(&NOTHING);
        assert_eq!(s.open().next().map(|t| t.number), Some(next));
    }
}

#[test]
fn the_old_core_is_shut_in_and_the_leaks_are_closed() {
    let mut b = Story::default().pack();
    b[..6].copy_from_slice(&[0xFF; 6]);
    b[6] = 0b0011_1111;
    b[16..22].copy_from_slice(&[1; 6]);
    let mut s = Story::unpack(&b).unwrap();
    assert_eq!((s.chapter(), s.open().filter(|t| !t.side).map(|t| t.number).collect::<Vec<_>>()), (6, vec![54, 55]));
    // The mine and the store may be done in any order.
    assert_eq!(s.hand(Who::Runa, |_| 99), Ok((block::PITCH, 12)));
    assert_eq!(s.check(&Facts { depth: 61.0, ..NOTHING })[0].number, 54);
    assert!(s.check(&Facts { carries: &|_| 99, stands: &|_| 200, ..NOTHING }).is_empty(), "nobody knows how to mix it");
    assert_eq!(s.check(&Facts { carries: &|_| 99, stands: &|_| 200, known: 1 << 4, ..NOTHING })[0].number, 55);
    assert!(s.decide(CORE, 1));
    s.check(&NOTHING);
    assert_eq!(s.open().filter(|t| !t.side).map(|t| t.number).collect::<Vec<_>>(), [58, 60]);
    assert!(s.check(&Facts { sealed: 94, closed: 0b0000_1111, ..NOTHING }).is_empty());
    assert_eq!(s.check(&Facts { sealed: 95, ..NOTHING })[0].number, 58);
    s = Story::unpack(&s.pack()).unwrap();
    assert!(s.check(&Facts { closed: 0b1111_0000, ..NOTHING }).is_empty(), "no water yet");
    assert_eq!(s.check(&Facts { spring: true, ..NOTHING })[0].number, 60);
    assert!(s.check(&Facts { lit: 9, ..NOTHING }).is_empty());
    assert_eq!(s.check(&Facts { lit: 10, ..NOTHING })[0].number, 61);
}

#[test]
fn the_flood_asks_and_leaves_work_behind() {
    let ready = |dam: u8| {
        let mut b = Story::default().pack();
        b[..7].copy_from_slice(&[0xFF; 7]);
        b[7] = 0b0011_1111;
        b[16..23].copy_from_slice(&[1; 7]);
        let mut s = Story::unpack(&b).unwrap();
        assert_eq!((s.chapter(), s.open().filter(|t| !t.side).map(|t| t.number).collect::<Vec<_>>()), (7, vec![62]));
        // One dam after the other, and each one stays counted.
        for bit in 0..3 {
            assert!(!s.is_done(62) && s.question().is_none());
            while s.hand(Taker::Stop(bit + 1), |_| 50).is_ok() {}
            s.check(&Facts { dry: 1 << bit, ..NOTHING });
        }
        assert!(s.is_done(62) && s.decide(DAM, dam));
        s.check(&NOTHING);
        assert!(s.check(&NOTHING).is_empty());
        assert_eq!(s.check(&Facts { flooded: true, ..NOTHING })[0].number, 64);
        s
    };
    let mut plant = ready(0);
    assert_eq!(plant.open().filter(|t| !t.side).map(|t| t.number).collect::<Vec<_>>(), [65, 67]);
    assert_eq!(plant.check(&Facts { lower: 6, ..NOTHING })[0].number, 65);
    assert_eq!(plant.check(&Facts { joined: 4, ..NOTHING })[0].number, 67);
    assert_eq!(plant.hand(Taker::Stop(1), |_| 250), Ok((block::BRICK, 250)));
    let town = ready(1);
    assert_eq!(town.open().filter(|t| !t.side).map(|t| t.number).collect::<Vec<_>>(), [66, 67]);
}

#[test]
fn the_last_chapter_leads_to_the_feast() {
    use story::epilogue;
    use story::tasks::{FEAST, TOWN};
    for (truth, light) in (0..3).flat_map(|t| (0..3).map(move |l| (t, l))) {
        let (s, order) = play(&|c| match c { TRUTH => truth, LIGHT => light, _ => 0 });
        let place = |n: u8| order.iter().position(|t| *t == n);
        assert_eq!(order.iter().rfind(|n| !by_number(**n).unwrap().side), Some(&FEAST));
        assert_eq!(place(69).is_some(), truth == 2, "only a secret comes out");
        assert!(place(TOWN) < place(70) && place(74) < place(75) && place(75).unwrap() < place(76 + light).unwrap());
        let end = s.end().unwrap();
        let lines = epilogue::lines(&s, end);
        assert!(lines.len() >= 10 && lines.iter().all(|l| !l.is_empty()) && !epilogue::title(end).is_empty());
        assert_eq!(lines.iter().collect::<BTreeSet<_>>().len(), lines.len());
    }
}

#[test]
fn a_ring_is_asked_for_part_by_part() {
    let mut b = Story::default().pack();
    (0..73).filter(|n| !(16..=17).contains(n)).for_each(|n: usize| b[n / 8] |= 1 << (n % 8));
    b[16..24].copy_from_slice(&[1; 8]);
    let mut s = Story::unpack(&b).unwrap();
    let t = s.open().find(|t| !t.side).unwrap();
    assert_eq!((t.number, s.chapter()), (73, 8));
    let some = Facts { ring: [16, 8, 4, 3, 8, 13, 100], ..NOTHING };
    assert_eq!([0, 1, 2].map(|i| s.progress(t, i, &some)), [(3, 4), (7, 7), (50, 50)]);
    assert!(s.check(&some).is_empty());
    assert_eq!(s.check(&Facts { ring: [16, 8, 4, 4, 8, 7, 50], ..NOTHING })[0].number, 73);
    // Burning once is enough, it may be put out again.
    assert!(s.check(&Facts { burns: 2000.0, ..NOTHING }).is_empty());
    assert_eq!(s.check(&Facts { burns: 3100.0, ..NOTHING })[0].number, 74);
    assert_eq!(s.question().map(|q| q.0), Some(LIGHT));
}

#[test]
fn the_end_is_told_from_the_first_word_to_the_last_name() {
    use story::curtain::{dark, part, Part};
    let mut seen = Vec::new();
    let mut now = 0;
    let times: Vec<u32> = (0..11).map(|i| if i == 4 { 12_000 } else { story::curtain::LINE }).collect();
    while let Some((p, clear)) = part(now, &times) {
        assert!((0.0..=1.0).contains(&clear) && (0.0..=1.0).contains(&dark(now)));
        let kind = match p { Part::Title => 0, Part::Line(i) => i + 1, Part::Names(_) => 99 };
        if seen.last() != Some(&kind) {
            seen.push(kind);
        }
        now += 50;
    }
    assert_eq!(seen, (0..=11).chain([99]).collect::<Vec<_>>());
    assert!((60_000..180_000).contains(&now), "{now}");
    assert_eq!((dark(1500), dark(9000)), (1.0, 0.0));
}

fn facts<'a>(carries: &'a dyn Fn(block::Id) -> u16, stands: &'a dyn Fn(block::Id) -> u16) -> Facts<'a> {
    Facts { carries, stands, ..NOTHING }
}

fn stuck(watch: &mut story::advice::Watch, s: &Story, f: &Facts) -> u32 {
    (0..5000).find(|_| watch.wait(s, f, 0.5)).expect("nobody helps") / 2
}

#[test]
fn whoever_gets_stuck_is_helped() {
    use story::advice::{Watch, PATIENCE};
    let mut s = Story::default();
    let mut watch = Watch::default();
    let nothing = facts(&|_| 0, &|_| 0);
    // First in general, four minutes later more exactly, never the same twice.
    let mut said = Vec::new();
    for _ in 0..4 {
        assert_eq!(stuck(&mut watch, &s, &nothing), PATIENCE as u32 - 1);
        let hint = watch.next(&s, &nothing, |_| false).unwrap();
        assert_eq!(hint.task, 0);
        said.push(hint.words);
    }
    assert_eq!(said.iter().collect::<BTreeSet<_>>().len(), 4);
    // From then on they come more seldom.
    stuck(&mut watch, &s, &nothing);
    assert_eq!(watch.next(&s, &nothing, |_| false).unwrap().words, said[0]);
    assert!(stuck(&mut watch, &s, &nothing) > PATIENCE as u32 + 100);
    // With a workbench only the torch is missing.
    let bench = facts(&|_| 0, &|id| (id == block::WORKBENCH) as u16);
    assert!(!watch.wait(&s, &bench, 0.5));
    let mut fresh = Watch::default();
    let words: Vec<_> = (0..3).map(|_| fresh.next(&s, &bench, |_| false).unwrap().words).collect();
    assert!(words.iter().any(|w| w.contains("torch")) && !words.iter().any(|w| w.contains("workbench")), "{words:?}");
    s.check(&facts(&|_| 0, &|_| 2));
    // Coal that was dug counts before Jorin has it, and leads are only given
    // where there is something.
    let bag = |n: u16| move |id: block::Id| if id == block::COAL_ORE { n } else { 0 };
    let (one, two) = (bag(1), bag(2));
    let mut watch = Watch::default();
    watch.wait(&s, &facts(&one, &|_| 0), PATIENCE - 1.0);
    assert!(!watch.wait(&s, &facts(&two, &|_| 0), 2.0));
    assert!(!watch.wait(&s, &facts(&one, &|_| 0), 2.0));
    let none = watch.clone().next(&s, &nothing, |_| false).unwrap().seek;
    assert_eq!(none, block::AIR);
    let mut leads = watch.clone();
    assert!((0..3).any(|_| leads.next(&s, &nothing, |id| id == block::COAL_ORE).unwrap().seek == block::COAL_ORE));
}

#[test]
fn every_early_task_has_hints_and_later_ones_have_none() {
    use story::advice::HINTS;
    for task in all().filter(|t| !t.side) {
        let hints: Vec<_> = HINTS.iter().filter(|h| h.task == task.number).collect();
        assert_eq!(!hints.is_empty(), task.chapter <= 2, "{}", task.name);
        assert!(hints.is_empty() || hints.len() >= 4, "{}", task.name);
        assert!(hints.iter().all(|h| Some(h.who) == task.told.map(|t| t.0)), "{}", task.name);
        // Something is said even when nothing is found close by.
        assert!(hints.is_empty() || hints[0].seek == block::AIR);
    }
}

#[test]
fn the_closest_ore_that_can_be_reached_is_found() {
    use story::advice::{direction, Search};
    let ore = |cells: &'static [([i32; 3], bool)]| move |x: i32, y: i32, z: i32| {
        if cells.iter().any(|(c, _)| *c == [x, y, z]) { return block::COAL_ORE }
        if cells.iter().any(|(c, open)| *open && [c[0], c[1] + 1, c[2]] == [x, y, z]) { block::AIR } else { block::STONE }
    };
    let find = |cells| {
        let mut search = Search::new(block::COAL_ORE, [0, 50, 0]);
        while !search.step(ore(cells)) {}
        search.found()
    };
    assert_eq!(find(&[([3, 50, 0], false), ([20, 45, 9], true), ([0, 40, -30], true)]), Some([20, 45, 9]));
    assert_eq!(find(&[([3, 50, 0], false)]), Some([3, 50, 0]));
    assert_eq!(find(&[([90, 50, 0], true)]), None);
    let ways = [(9, 0), (9, 9), (0, 9), (-9, 9), (-9, 0), (-9, -9), (0, -9), (9, -9)].map(|(x, z)| direction(x, z));
    assert_eq!(ways, ["to the east", "to the south-east", "to the south", "to the south-west", "to the west", "to the north-west", "to the north", "to the north-east"]);
}

/// The recordings are named by a tool that must agree with the game.
#[test]
fn recordings_have_the_name_the_tool_gives_them() {
    use story::voices::{key, lasts, villager};
    assert_eq!(key("Mara", "Größe"), 0xdba15a822e0b2ded);
    let page = |samples: u64| [&b"OggS\0\0"[..], &samples.to_le_bytes(), &[0; 40]].concat();
    assert_eq!(lasts(&[page(0), page(48_000 * 7)].concat()), Some(7000));
    assert_eq!((lasts(b""), lasts(b"OggS"), lasts(&[7; 90])), (None, None, None));
    let voices: BTreeSet<_> = ["Elske", "Tomas", "Veit", "Alma", "Ida", "Bjarne"].map(villager).into();
    assert_eq!(voices.len(), 4);
}

#[test]
fn ways_and_finds_add_up() {
    let mut b = Story::default().pack();
    (0..=30).for_each(|n: usize| b[n / 8] |= 1 << (n % 8));
    b[16..19].copy_from_slice(&[1; 3]);
    let mut s = Story::unpack(&b).unwrap();
    let of = |n: u8| by_number(n).unwrap();
    s.check(&Facts { sailed: 1200, pages: 1, ..NOTHING });
    s.check(&Facts { sailed: 1700, ..NOTHING });
    assert_eq!((s.progress(of(93), 0, &NOTHING), s.progress(of(90), 0, &NOTHING)), ((2900, 3000), (1, 12)));
    let mut again = Story::unpack(&s.pack()).unwrap();
    assert_eq!(again.check(&Facts { sailed: 9000, ..NOTHING }).iter().map(|t| t.number).collect::<Vec<_>>(), [93]);
    (0..10).for_each(|_| assert!(again.check(&Facts { pages: 1, ..NOTHING }).is_empty()));
    assert_eq!(again.check(&Facts { pages: 1, ..NOTHING })[0].number, 90);
    assert_eq!(story::sheets::SHEETS.len(), 12);
    // Side tasks never hold the story up, and open with it.
    assert!(all().filter(|t| t.side).all(|t| t.after.iter().any(|n| !by_number(*n).unwrap().side || matches!(*n, 81 | 84 | 86 | 89 | 91 | 103 | 106 | 109 | 110 | 114 | 115 | 116 | 118 | 119 | 120 | 122 | 125))));
    assert!(all().filter(|t| !t.side).all(|t| t.after.iter().all(|n| !by_number(*n).unwrap().side)));
}

#[test]
fn the_diary_keeps_what_was_found_and_who_was_met() {
    use story::diary::{entries, Entry};
    let kinds = |s: &Story| {
        let all = entries(s);
        assert!(all.windows(2).all(|w| w[0].part() <= w[1].part()), "in order");
        let n = |f: &dyn Fn(&Entry) -> bool| all.iter().filter(|e| f(e)).count();
        (n(&|e| matches!(e, Entry::Page(_))), n(&|e| matches!(e, Entry::Sheet(_))), n(&|e| matches!(e, Entry::Person(_))), n(&|e| matches!(e, Entry::Decisions)))
    };
    let new = Story::default();
    assert_eq!((kinds(&new).0, kinds(&new).1, kinds(&new).3), (0, 0, 0));
    let mut b = new.pack();
    (0..=30).for_each(|n: usize| b[n / 8] |= 1 << (n % 8));
    b[16..19].copy_from_slice(&[1; 3]);
    let mut s = Story::unpack(&b).unwrap();
    (0..3).for_each(|_| drop(s.check(&Facts { pages: 1, ..NOTHING })));
    assert_eq!((kinds(&s).1, kinds(&s).3), (3, 1));
    let (s, _) = play(&|_| 0);
    assert_eq!(kinds(&s), (story::pages::PAGES.len(), 12, 5, 1));
}

/// Saves from before a question was asked still open, and its answer is kept.
#[test]
fn an_answer_to_a_later_question_is_kept() {
    let (s, order) = play(&|_| 0);
    assert!(s.way(DEBT) == Some(0) && order.contains(&107) && !order.contains(&108));
    let b = s.pack();
    assert_eq!(Story::unpack(&b), Some(s));
    let old = Story::unpack(&b[..16 + KEPT + Who::ALL.len()]).unwrap();
    assert_eq!((old.way(DEBT), old.way(LIGHT)), (None, Some(0)));
    let mut wrong = b.clone();
    let at = wrong.len() - 12;
    assert_eq!(wrong[at..at + 2], [255, DEBT]);
    assert_eq!(wrong[at + 4..at + 6], [255, WOLVES]);
    wrong[at + 1] = 200;
    assert_eq!(Story::unpack(&wrong), None);
}

#[test]
fn friends_keep_something_and_word_goes_around() {
    use story::bonds::{fame, gift, FRIEND};
    use story::{Story, Who, TRUST};
    for who in Who::ALL {
        assert!(gift(who, FRIEND - 1).is_none() && gift(who, -TRUST).is_none());
        let (small, large) = (gift(who, FRIEND).unwrap(), gift(who, TRUST).unwrap());
        assert!(small.1 > 0 && large.1 > 0 && small != large);
        assert!(block::is_collectible(small.0) && block::is_collectible(large.0));
    }
    let mut packed = Story::default().pack();
    assert_eq!(fame(&Story::default()), 0);
    let trust = packed.len().min(16 + 9);
    packed[trust..trust + 5].fill(-TRUST as i8 as u8);
    assert_eq!(fame(&Story::unpack(&packed).unwrap()), -TRUST);
}

#[test]
fn letters_have_to_be_in_time() {
    use story::post::{step, News, ENDS, LEG};
    // From one end to the other and back, with some time at each stop.
    let drive = |from: i32, on: i32, leg: f32| {
        let (mut round, mut news) = (None, Vec::new());
        let mut go = |at: Option<i32>, seconds: f32| (0..(seconds * 2.0) as i32).for_each(|_| news.extend(step(&mut round, true, at, 0.5)));
        go(Some(from), 60.0);
        for k in 1..=4 {
            go(None, leg - 5.0);
            go(Some(from + on * k), 5.0);
        }
        news
    };
    for (from, on) in [(ENDS[0], 1), (ENDS[1], -1)] {
        let news = drive(from, on, 330.0);
        assert_eq!(news[0], News::Loaded);
        assert!((1..=3).all(|k| matches!(news[k], News::Handed(stop, left) if stop == from + on * k as i32 && left > 60)), "{news:?}");
        // The way back begins where the last one ended.
        assert_eq!(news[4..], [News::Done, News::Loaded]);
    }
    let late = drive(0, 1, LEG + 20.0);
    assert!(late.contains(&News::Late) && !late.contains(&News::Done));
    // Nobody gets letters while the train goes past, and it does not begin
    // on the way.
    let mut round = None;
    assert_eq!(step(&mut round, true, Some(2), 0.5), None);
    assert_eq!(step(&mut round, false, Some(0), 0.5), None);
    step(&mut round, true, Some(0), 0.5);
    assert!((0..200).all(|_| step(&mut round, true, None, 0.5).is_none()));
    assert!((0..200).filter_map(|_| step(&mut round, false, None, 0.5)).eq([News::GivenUp]));
}

#[test]
fn a_voyage_ends_at_the_light_in_the_dark() {
    use story::voyage::{step, Moment, News, Trip};
    let light = [100.0, 50.0];
    let sail = |trip: &mut Option<Trip>, x: f32, dark: bool, ship: bool| {
        let near = (x - light[0]).abs() < 70.0;
        step(trip, &Moment { at: [x, 50.0], ship, light: near.then_some(light), dark }, 800.0, 0.5)
    };
    let mut trip = None;
    assert_eq!(sail(&mut trip, 100.0, true, false), None, "nobody begins on foot");
    assert_eq!(sail(&mut trip, 400.0, true, true), None, "nor away from a light");
    assert_eq!(sail(&mut trip, 120.0, false, true), Some(News::Begun));
    assert_eq!(sail(&mut trip, 500.0, false, true), None);
    assert_eq!(sail(&mut trip, 110.0, true, true), None, "that was not far enough");
    assert_eq!(sail(&mut trip, 910.0, false, true), Some(News::Out));
    assert_eq!(sail(&mut trip, 120.0, false, true), Some(News::Early));
    assert_eq!(sail(&mut trip, 120.0, false, true), None);
    assert_eq!(sail(&mut trip, 120.0, true, true), Some(News::Home));
    assert_eq!(trip, None);
    sail(&mut trip, 120.0, false, true);
    assert!((0..130).filter_map(|_| sail(&mut trip, 300.0, false, false)).eq([News::GivenUp]));
}

/// The clock of the fast train runs from the end of one station to the next.
#[test]
fn a_ride_against_the_clock_has_one_start_and_one_end() {
    use story::dash::{Dash, Moment, News, FROM, TO};
    let at = |stop, aboard, speed| Moment { stop, aboard, speed };
    let mut d = Dash::default();
    assert_eq!(d.step(&at(None, true, 90.0), 240, 0.5), None, "not from anywhere");
    assert_eq!(d.step(&at(Some(TO), true, 90.0), 240, 0.5), None);
    assert_eq!(d.step(&at(Some(FROM), false, 0.0), 240, 0.5), None, "without a coach");
    assert_eq!(d.step(&at(Some(FROM), true, 0.0), 240, 0.5), Some(News::Ready));
    assert_eq!(d.step(&at(Some(FROM), true, 9.0), 240, 0.5), None);
    assert_eq!(d.step(&at(None, true, 40.0), 240, 0.5), Some(News::Off));
    (0..200).for_each(|_| assert_eq!(d.step(&at(None, true, 140.0), 240, 0.5), None));
    assert_eq!(d.step(&at(Some(TO), true, 60.0), 240, 0.5), Some(News::Won(100)));
    assert!(d.time.is_none());
    // Too slow, back at the start, and out of the cab.
    let begin = |d: &mut Dash| {
        d.step(&at(Some(FROM), true, 0.0), 240, 0.5);
        assert_eq!(d.step(&at(None, true, 40.0), 240, 0.5), Some(News::Off));
    };
    begin(&mut d);
    assert_eq!(d.step(&at(Some(TO), true, 40.0), 240, 250.0), Some(News::Late(250)));
    begin(&mut d);
    assert_eq!(d.step(&at(Some(FROM), true, 5.0), 240, 1.0), Some(News::Ready));
    begin(&mut d);
    assert_eq!(d.step(&at(None, false, 0.0), 240, 29.0), None);
    assert_eq!(d.step(&at(None, false, 0.0), 240, 2.0), Some(News::GivenUp));
}

/// The speed is kept once it was reached, far away from the substation.
#[test]
fn a_speed_is_reached_once() {
    let mut b = Story::default().pack();
    b[..16].fill(0xFF);
    [89usize, 127].iter().for_each(|n| b[n / 8] &= !(1 << (n % 8)));
    let mut s = Story::unpack(&b).unwrap();
    assert_eq!(s.open().map(|t| t.number).collect::<Vec<_>>(), [89]);
    let running = |id| (id == block::SUBSTATION) as u16;
    assert!(s.check(&Facts { works: &running, ..NOTHING }).is_empty());
    assert!(s.check(&Facts { swift: 119, ..NOTHING }).is_empty());
    assert_eq!(s.check(&Facts { swift: 121, ..NOTHING })[0].number, 89);
    assert!(s.check(&Facts { swift: 0, ..NOTHING }).is_empty());
    assert_eq!(s.check(&Facts { dash: true, ..NOTHING })[0].number, 127);
}
