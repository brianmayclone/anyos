//! The rules of the campaign without a window: every way can be played to
//! its end, answers change what comes, and saves keep all of it.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../apps/forger/src/block.rs"]
mod block;
#[path = "../../apps/forger/src/story.rs"]
mod story;

use std::collections::BTreeSet;
use story::choices::*;
use story::tasks::{Need, TASKS};
use story::{Facts, Refused, Story, Who};

const PLENTY: Facts = Facts { carries: &|_| u16::MAX, stands: &|_| u16::MAX, joined: 99, stop: None, depth: 99.0, rides: true };
const NOTHING: Facts = Facts { carries: &|_| 0, stands: &|_| 0, joined: 0, stop: None, depth: 0.0, rides: false };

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
        let stop = s.open().flat_map(|t| t.needs).find_map(|n| if let Need::Reach(k) = n { Some(*k) } else { None });
        order.extend(s.check(&Facts { stop, ..PLENTY }).iter().map(|t| t.number));
        if s.open().next().is_none() {
            break;
        }
    }
    (s, order)
}

#[test]
fn numbers_are_unique_and_lead_somewhere() {
    let all: BTreeSet<u8> = TASKS.iter().map(|t| t.number).collect();
    assert_eq!(all.len(), TASKS.len());
    for t in &TASKS {
        assert!(t.number < 128 && !t.needs.is_empty(), "{}", t.name);
        assert!(t.after.iter().all(|n| all.contains(n) && *n != t.number), "{}", t.name);
        if let Some((c, w)) = t.only {
            assert!((w as usize) < CHOICES[c as usize].ways.len(), "{}", t.name);
        }
        for n in t.needs {
            if let Need::Bring(_, id, n) | Need::Carry(id, n) | Need::Stand(id, n) = n {
                assert!(*n > 0 && !block::name(*id).is_empty(), "{}", t.name);
            }
        }
    }
}

#[test]
fn every_way_can_be_played_to_the_end() {
    let mut met = BTreeSet::new();
    for coal in 0..2 {
        for rails in 0..3 {
            let (s, order) = play(&|c| if c == COAL { coal } else { rails });
            assert!(s.open().next().is_none(), "stuck at {:?}", s.open().map(|t| t.name).collect::<Vec<_>>());
            assert_eq!((s.way(COAL), s.way(RAILS)), (Some(coal), Some(rails)));
            for t in &TASKS {
                let mine = t.only.is_none_or(|(c, w)| s.way(c) == Some(w));
                assert_eq!(s.is_done(t.number), mine, "{}", t.name);
            }
            met.extend(order);
        }
    }
    assert_eq!(met.len(), TASKS.len(), "some task belongs to no way");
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
    assert_eq!(s.hand(Who::Jorin, |_| 0), Err(Refused::Lacks(block::IRON_ORE, 40)));
    assert_eq!(s.hand(Who::Jorin, |id| if id == block::IRON_ORE { 30 } else { 0 }), Ok((block::IRON_ORE, 30)));
    assert_eq!(s.hand(Who::Jorin, |id| if id == block::IRON_ORE { 30 } else { 0 }), Ok((block::IRON_ORE, 10)));
    assert_eq!(s.hand(Who::Jorin, |id| if id == block::IRON_ORE { 30 } else { 0 }), Err(Refused::Lacks(block::COAL_ORE, 60)));
    assert!(!s.is_done(1));
    assert_eq!(s.hand(Who::Jorin, |_| 500), Ok((block::COAL_ORE, 60)));
    s.check(&NOTHING);
    assert!(s.is_done(1) && s.trust(Who::Jorin) == 1);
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
        b[16 + CHOICES.len() + Who::Levin as usize] = levin as u8;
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
            if let Need::Bring(who, only, _) = *n {
                while s.hand(who, |id| if id == only { 999 } else { 0 }).is_ok() {}
            }
        }
        if let Some((c, _)) = s.question() {
            assert!(s.decide(c, 0));
        }
        let stop = main.needs.iter().find_map(|n| if let Need::Reach(k) = n { Some(*k) } else { None });
        assert!(s.check(&Facts { stop, ..PLENTY }).iter().any(|t| t.number == main.number), "{}", main.name);
        seen += 1;
    }
    assert!(seen == 13 && !s.is_done(16), "{seen}");
}
