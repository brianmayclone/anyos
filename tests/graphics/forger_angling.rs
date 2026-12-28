//! Fishing: shoals in the water, a float that flies, bites, and a line that
//! tears for the greedy.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libforger/src/angling.rs"]
mod angling;
#[path = "../../libs/libforger/src/fire.rs"]
mod fire;
#[path = "../../libs/libforger/src/hearth.rs"]
mod hearth;
#[path = "../../libs/libforger/src/block.rs"]
mod block;
#[path = "../../libs/libforger/src/land.rs"]
mod land;
#[path = "../../libs/libforger/src/life.rs"]
mod life;
#[path = "../../libs/libforger/src/math.rs"]
mod math;
#[path = "../../libs/libforger/src/noise.rs"]
mod noise;
#[path = "../../libs/libforger/src/plants.rs"]
mod plants;
#[path = "../../libs/libforger/src/physics.rs"]
mod physics;
#[path = "../../libs/libforger/src/relief.rs"]
mod relief;
#[path = "../../libs/libforger/src/world.rs"]
mod world;

use angling::fish::{portions, wet, Kind};
use angling::{Angling, News, State};
use life::Person;
use math::*;
use world::World;

const DT: f32 = 1.0 / 60.0;
const ME: u32 = 1;

/// A lake, five deep, north of a shore at z = 0. Its surface is at 150.
fn lake() -> World {
    let mut w = World::new(164);
    w.ensure_chunks_around(0, -16, 4);
    for (x, z) in (-32..=32).flat_map(|x| (-40..=12).map(move |z| (x, z))) {
        for y in 144..=165 {
            let water = z < 0 && z > -38 && x > -30 && x < 30;
            let id = if y == 144 || y <= 150 && !water { block::STONE } else if y <= 150 { block::WATER } else { block::AIR };
            w.set_block(x, y, z, id);
        }
    }
    w
}

fn angler() -> Person {
    Person { id: ME, pos: [0.5, 151.0, 0.8], ahead: [0.0, 0.0, -1.0], hand: block::ROD, mortal: true }
}

const LOOK: V3 = [0.0, 0.0, -1.0];

/// Play until something of interest happens.
fn until(w: &World, a: &mut Angling, who: &Person, seconds: f32, mut act: impl FnMut(&mut Angling), stop: impl Fn(&News) -> bool) -> Option<News> {
    for _ in 0..(seconds / DT) as usize {
        act(a);
        for (person, news, _) in a.step(w, &[*who], DT) {
            assert_eq!(person, ME);
            if stop(&news) {
                return Some(news);
            }
        }
    }
    None
}

fn hooked(w: &World, seed: u32, kind: Kind, weight: f32) -> Angling {
    let mut a = Angling::new(seed);
    assert!(a.cast(w, ME, angler().pos, LOOK));
    assert_eq!(until(w, &mut a, &angler(), 5.0, |_| {}, |n| *n == News::Splash), Some(News::Splash));
    let float = a.line(ME).unwrap().float;
    a.shoal.fish.clear();
    a.shoal.add(kind, weight, add(float, [2.0, -1.5, 0.0]));
    assert_eq!(until(w, &mut a, &angler(), 90.0, |_| {}, |n| *n == News::Bites), Some(News::Bites));
    assert_eq!(a.reel(ME, true), Some(News::Hooked));
    a
}

fn over(n: &News) -> bool {
    matches!(n, News::Caught(..) | News::Snapped | News::Escaped)
}

/// Reels while the line is loose and lets go when it gets tight.
fn calm(a: &mut Angling) {
    let Some(l) = a.line(ME) else { return };
    let on = if l.reels { l.strain < 0.7 && !(l.runs && l.strain > 0.5) } else { l.strain < 0.35 && !l.runs };
    a.reel(ME, on);
}

#[test]
fn fish_live_in_the_water_and_only_there() {
    let w = lake();
    let mut a = Angling::new(7);
    let mut most = 0;
    let mut way = 0.0;
    for _ in 0..60 * 60 {
        a.step(&w, &[angler()], DT);
        most = most.max(a.shoal.fish.len());
        for f in &a.shoal.fish {
            assert!(wet(&w, f.pos), "{:?} on dry land at {:?}", f.kind, f.pos);
            way += length(f.vel) * DT;
        }
    }
    assert!((8..=18).contains(&most), "{} fish", most);
    assert!(way / most as f32 > 10.0, "they hardly swim: {}", way / most as f32);
    // Nobody near: they are forgotten.
    let far = Person { pos: [500.0, 151.0, 500.0], ..angler() };
    for _ in 0..120 {
        a.step(&w, &[far], DT);
    }
    assert!(a.shoal.fish.is_empty());
}

#[test]
fn a_shoal_keeps_together_and_flees() {
    let w = lake();
    let mut a = Angling::new(3);
    for i in 0..5 {
        a.shoal.add(Kind::Trout, 1.0, [-2.0 + i as f32, 148.0, -18.0]);
    }
    for _ in 0..60 * 15 {
        a.shoal.step(&w, &[], &[], DT);
        a.shoal.fish.truncate(5);
        if a.shoal.fish.is_empty() {
            break;
        }
    }
    // Without people they are forgotten, so stand far enough away.
    let mut a = Angling::new(3);
    let ids: Vec<u32> = (0..5).map(|i| a.shoal.add(Kind::Trout, 1.0, [-2.0 + i as f32, 148.0, -18.0])).collect();
    let watcher = [0.5, 160.0, 0.8];
    for _ in 0..60 * 15 {
        a.shoal.step(&w, &[watcher], &[], DT);
    }
    let own: Vec<V3> = a.shoal.fish.iter().filter(|f| ids.contains(&f.id)).map(|f| f.pos).collect();
    let nearest = |p: &V3| own.iter().map(|q| length(sub(*p, *q))).filter(|d| *d > 0.001).fold(99.0, f32::min);
    assert!(own.iter().filter(|p| nearest(p) < 5.0).count() >= 3, "{:?}", own);
    // A swimmer beside one of them.
    let id = ids[0];
    let pos = a.shoal.get(id).unwrap().pos;
    let swimmer = add(pos, [1.0, -0.8, 0.0]);
    for _ in 0..90 {
        a.shoal.step(&w, &[swimmer], &[], DT);
    }
    let away = length(sub(a.shoal.get(id).unwrap().pos, pos));
    assert!(away > 1.2, "only {} away", away);
}

#[test]
fn the_float_flies_and_floats() {
    let w = lake();
    let mut a = Angling::new(1);
    assert!(a.cast(&w, ME, angler().pos, LOOK));
    assert!(!a.cast(&w, ME, angler().pos, LOOK), "one line only");
    until(&w, &mut a, &angler(), 5.0, |_| {}, |n| *n == News::Splash).expect("no splash");
    let l = a.line(ME).unwrap();
    assert!((-24.0..-5.0).contains(&l.float[2]) && (l.float[1] - 151.0).abs() < 0.05, "{:?}", l.float);
    // Onto the land: it lies there and comes back.
    let mut a = Angling::new(1);
    a.cast(&w, ME, angler().pos, [0.0, 0.0, 1.0]);
    let back = Person { ahead: [0.0, 0.0, 1.0], ..angler() };
    let mut ashore = false;
    for _ in 0..60 * 8 {
        a.step(&w, &[back], DT);
        ashore |= a.line(ME).is_some_and(|l| l.state == State::Ashore);
    }
    assert!(ashore && a.lines.is_empty());
    // Another thing in the hand ends it.
    let mut a = Angling::new(1);
    a.cast(&w, ME, angler().pos, LOOK);
    a.step(&w, &[Person { hand: block::AIR, ..angler() }], DT);
    assert!(a.lines.is_empty());
}

#[test]
fn who_sleeps_loses_the_fish() {
    let w = lake();
    let mut a = Angling::new(9);
    a.cast(&w, ME, angler().pos, LOOK);
    until(&w, &mut a, &angler(), 5.0, |_| {}, |n| *n == News::Splash).unwrap();
    a.shoal.fish.clear();
    let float = a.line(ME).unwrap().float;
    a.shoal.add(Kind::Perch, 0.5, add(float, [2.0, -1.5, 0.0]));
    until(&w, &mut a, &angler(), 90.0, |_| {}, |n| *n == News::Bites).expect("no bite");
    assert_eq!(until(&w, &mut a, &angler(), 3.0, |_| {}, over), Some(News::Escaped));
    assert_eq!(a.line(ME).unwrap().state, State::Waiting);
}

#[test]
fn patience_lands_fish_and_greed_tears_the_line() {
    let w = lake();
    for (kind, weight, least) in [(Kind::Perch, 0.4, 10), (Kind::Trout, 1.6, 9), (Kind::Pike, 7.0, 7)] {
        let (mut landed, mut torn, mut longest) = (0, 0, 0.0f32);
        for seed in 1..=12 {
            let mut a = hooked(&w, seed * 31, kind, weight);
            let mut time = 0.0;
            let end = until(&w, &mut a, &angler(), 120.0, |a| { time += DT; calm(a) }, over);
            longest = longest.max(time);
            landed += (end == Some(News::Caught(kind, weight))) as i32;
            let mut a = hooked(&w, seed * 31, kind, weight);
            torn += (until(&w, &mut a, &angler(), 120.0, |a| { a.reel(ME, true); }, over) == Some(News::Snapped)) as i32;
        }
        println!("{:?} {} kg: {} of 12 landed calmly, {} of 12 torn by pulling, longest {:.0} s", kind, weight, landed, torn, longest);
        assert!(landed >= least, "{:?}: only {} landed", kind, landed);
        assert!(longest < 75.0, "{:?} takes {} s", kind, longest);
        if kind == Kind::Pike {
            assert!(torn >= 10, "a pike has to tear it: {}", torn);
        }
    }
    assert_eq!([0.4, 2.0, 7.0].map(portions), [1, 2, 3]);
}

#[test]
fn nobody_fishes_under_water() {
    let w = lake();
    let wading = Person { pos: [0.5, 149.6, -3.0], ..angler() };
    let diving = Person { pos: [0.5, 147.0, -3.0], ..angler() };
    let mut a = Angling::new(1);
    assert!(!a.cast(&w, ME, diving.pos, LOOK) && a.line(ME).is_none());
    // Up to the chest in the water it works, a dive takes the line in.
    assert!(a.cast(&w, ME, wading.pos, LOOK));
    a.step(&w, core::slice::from_ref(&wading), DT);
    assert!(a.line(ME).is_some());
    a.step(&w, core::slice::from_ref(&diving), DT);
    assert!(a.line(ME).is_none());
}

/// Ice carries the float away, a hole lets it in, and the fish comes up
/// through it to somebody who stands on the ice.
#[test]
fn a_hole_in_the_ice_is_enough() {
    let y = world::SEA_LEVEL;
    let mut w = World::new(164);
    w.ensure_chunks_around(0, 0, 4);
    for (x, z) in (-30..=30).flat_map(|x| (-30..=30).map(move |z| (x, z))) {
        for h in y - 7..=y + 12 {
            w.set_block(x, h, z, if h <= y - 6 { block::STONE } else if h <= y { block::WATER } else { block::AIR });
        }
    }
    w.ice.follow(world::ice::BEHIND + 20.0, 1.0, 0.0);
    let who = Person { pos: [0.5, w.level(), 6.5], ..angler() };
    let mut a = Angling::new(5);
    assert!(a.cast(&w, ME, who.pos, LOOK));
    assert_eq!(until(&w, &mut a, &who, 4.0, |_| {}, |n| *n == News::Splash), None, "it slides on the ice");
    // Where it came down there is a hole now.
    let mut a = Angling::new(5);
    a.cast(&w, ME, who.pos, LOOK);
    while a.line(ME).unwrap().state == State::Flying {
        a.step(&w, &[who], DT);
    }
    let f = a.line(ME).unwrap().float;
    w.ice.open([f[0], f[2]], 1.4);
    let mut landed = 0;
    for seed in 1..=8 {
        let mut a = Angling::new(seed * 7);
        a.cast(&w, ME, who.pos, LOOK);
        assert_eq!(until(&w, &mut a, &who, 5.0, |_| {}, |n| *n == News::Splash), Some(News::Splash));
        a.shoal.fish.clear();
        a.shoal.add(Kind::Trout, 0.8, add(f, [2.0, -1.5, 0.0]));
        assert_eq!(until(&w, &mut a, &who, 90.0, |_| {}, |n| *n == News::Bites), Some(News::Bites));
        a.reel(ME, true);
        landed += matches!(until(&w, &mut a, &who, 120.0, calm, over), Some(News::Caught(..))) as i32;
    }
    assert!(landed >= 6, "{landed} of 8");
}
