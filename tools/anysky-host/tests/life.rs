//! Everyday life: people stop to talk, look at monuments and work, and nobody
//! jumps, stands in a wall or below the plough.

#[path = "../src/demo.rs"]
mod demo;

use std::collections::BTreeMap;
use std::sync::OnceLock;

use libanysky::rules::{save, weather::DAY, Kind, World};
use libanysky::view::life::{self, Somebody};
use libanysky::view::motion::{joints, Age, Deed, Pose};
use libanysky::view::street::{Busy, State, Street, Who, HIRED};

/// The town with fields and monuments, at this part of the day in thousandths.
fn town(part: u64) -> World {
    static TOWN: OnceLock<Vec<u8>> = OnceLock::new();
    until(save::read(TOWN.get_or_init(|| save::write(&mut demo::life()))).expect("just written"), part)
}
fn until(mut w: World, part: u64) -> World {
    while w.storm > 0 || w.now % DAY * 1000 / DAY != part {
        feed(&mut w);
        w.advance(200);
    }
    w
}
fn feed(w: &mut World) {
    w.stock = [500; libanysky::rules::goods::COUNT];
}

fn far(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// Who walks meets others, and steps aside to monuments but not into them.
fn stops(part: u64, night: f32) {
    let mut w = town(part);
    let mut street = Street::default();
    let (mut met, mut looked, mut aside) = (0, 0, 0);
    let mut old: BTreeMap<(u16, u32), ([f32; 3], bool)> = BTreeMap::new();
    for _ in 0..60 * 30 {
        feed(&mut w);
        w.advance(33);
        street.step(&w, 3, night);
        for m in &street.movers {
            let Who::Walker(n, k) = m.who else { continue };
            if k >= HIRED {
                continue;
            }
            if let Some((at, true)) = old.insert((n, k), (m.at, m.out)) {
                assert!(!m.out || far(at, m.at) < 0.05, "{:?} jumps from {at:?} to {:?}", m.who, m.at);
            }
            match m.busy {
                Some(Busy::Talk { first, topic }) => {
                    met += 1;
                    let mates: Vec<_> = street.movers.iter().filter(|o| o.who != m.who && far(o.at, m.at) < 0.45 && matches!(o.busy, Some(Busy::Talk { .. }))).collect();
                    for o in mates {
                        if let Some(Busy::Talk { first: f, topic: p }) = o.busy {
                            assert!(p != topic || f != first, "both speak");
                        }
                    }
                }
                Some(Busy::Look) => looked += 1,
                None => {}
            }
            let field = w.field(m.at[0] as i32, m.at[2] as i32);
            if m.out && !field.top.road() {
                let b = w.building(field.building.wrapping_sub(1)).expect("beside the road and not at a monument");
                assert!(b.kind.decoration(), "in a {:?}", b.kind);
                let [x, y] = b.size().map(|v| v as f32 / 2.0);
                let c = [b.x as f32 + x, 0.0, b.y as f32 + y];
                let foot = match b.kind { Kind::SteamFountain | Kind::AviatorStatue | Kind::AutomatonStatue => 0.99, _ => 0.24 };
                assert!(far(c, m.at) > foot + 0.04, "{:?} stands in the {:?}", m.at, b.kind);
                aside += 1;
            }
        }
    }
    println!("{part}: talked {met}, looked {looked}, aside {aside}");
    assert!(met > 200 && looked > 100 && aside > 300, "nobody stops");
}

#[test]
fn people_meet_by_day() {
    stops(150, 0.0);
}
#[test]
fn people_meet_at_night() {
    stops(560, 0.8);
}

/// A whole day of everybody off the roads, in four parts.
fn quarter(begin: u64) -> BTreeMap<String, usize> {
    let mut w = town(begin);
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut old: BTreeMap<(u16, u32), Somebody> = BTreeMap::new();
    let mut street = Street::default();
    for _ in 0..DAY / 4 / 50 {
        feed(&mut w);
        w.advance(50);
        street.step(&w, 3, 0.0);
        if w.storm > 0 {
            old.clear();
            continue;
        }
        let t = (w.now % 3_600_000) as f32 / 1000.0;
        let mut new = BTreeMap::new();
        for (n, b) in w.all() {
            let ploughs = street.tractors.iter().any(|t| (t.place == Some(n) || t.drives) && (t.at[0] - b.x as f32 - 2.0).abs() < 1.9 && (t.at[2] - b.y as f32 - 2.0).abs() < 1.9);
            for one in life::at(&w, &street.hands, n, b) {
                let name = format!("{:?}", one.pose.deed);
                *seen.entry(name.split('(').next().unwrap().into()).or_default() += 1;
                assert!(one.at.iter().all(|v| v.is_finite()) && one.turn.is_finite());
                let [dx, dz] = b.size().map(|v| v as f32 / 2.0);
                assert!((one.at[0] - b.x as f32 - dx).abs() <= dx && (one.at[2] - b.y as f32 - dz).abs() <= dz, "{:?} leaves the plot", b.kind);
                if b.kind == Kind::Acre && ploughs {
                    assert!((one.at[2] - b.y as f32 - dz).abs() > 1.75, "below the plough at {t}");
                }
                if let Some(o) = old.get(&(n, one.n)) {
                    assert!(far(o.at, one.at) < 0.08, "{:?} jumps {} at {t}", b.kind, far(o.at, one.at));
                }
                new.insert((n, one.n), one);
            }
        }
        old = new;
    }
    println!("{begin}: {seen:?}");
    seen
}

#[test]
fn a_morning() {
    let seen = quarter(5);
    for deed in ["Hoe", "Sow", "Mow", "Sweep", "Shoulder", "Talk", "Drink", "Tinker"] {
        assert!(seen.contains_key(deed), "nobody does {deed}");
    }
}
#[test]
fn an_afternoon() {
    assert!(quarter(250).contains_key("Sit"), "nobody rests after work");
}
#[test]
fn an_evening() {
    let seen = quarter(500);
    assert!(seen.contains_key("Look"), "nobody looks at the stars");
}
#[test]
fn a_night() {
    let seen = quarter(750);
    assert!(!seen.contains_key("Hoe"), "they work at night");
}

/// Who works on a field comes out of a door, or off the omnibus, and goes back
/// the same way. In between nobody vanishes or jumps.
#[test]
fn from_door_to_field_and_back() {
    let rode = two_days(town(900));
    assert!(rode > 0, "nobody takes the omnibus");
}

/// Not every field needs a road: people cross the others, but not in front of
/// the tractor.
#[test]
fn across_other_fields() {
    let w = until(demo::farm(), 900);
    let acres: Vec<_> = w.all().filter(|(_, b)| b.kind == Kind::Acre).collect();
    let inner = acres.iter().filter(|(_, b)| !b.around().any(|f| w.field(f.0[0], f.0[1]).top.road())).count();
    println!("{} fields, {inner} without a road", acres.len());
    assert!(inner >= 2, "all fields have a road");
    let all = acres.len();
    let mut street = Street::default();
    street.step(&w, 3, 0.0);
    assert_eq!(street.hands.len(), all * 3, "fields without people");
    // Carts bring water there as well.
    for (n, b) in acres.iter().filter(|(_, b)| !b.around().any(|f| w.field(f.0[0], f.0[1]).top.road())) {
        assert!(w.way_to_depot(*n).is_some() && (b.has[0] > 0 || b.work.is_some()), "no water at {},{}", b.x, b.y);
    }
    drop(acres);
    two_days(w);
}

/// Gives how often somebody took the omnibus.
fn two_days(mut w: World) -> usize {
    let mut street = Street::default();
    let (mut worked, mut rode, mut slept, mut late, mut hits) = (0, 0, 0, 0, 0);
    let mut old: BTreeMap<(u16, u32), (State, Option<[f32; 3]>)> = BTreeMap::new();
    let (mut tractors, mut roads, mut ploughed) = (BTreeMap::new(), BTreeMap::<u16, usize>::new(), std::collections::BTreeSet::new());
    for _ in 0..2 * DAY / 40 {
        feed(&mut w);
        w.advance(40);
        street.step(&w, 3, 0.0);
        let part = w.now % DAY * 1000 / DAY;
        for t in &street.tractors {
            let on = w.field(t.at[0] as i32, t.at[2] as i32);
            let below = w.building(on.building.wrapping_sub(1)).map(|b| b.kind);
            assert!(on.top.road() || matches!(below, Some(Kind::Acre | Kind::TractorYard)), "{} the tractor is at {:?} in {below:?}", w.now, t.at);
            if let Some(old) = tractors.insert(t.yard, t.at) {
                assert!(far(old, t.at) < 0.09, "{} the tractor jumps from {old:?} to {:?}", w.now, t.at);
            }
            if on.top.road() {
                *roads.entry(t.yard).or_default() += 1;
            }
            ploughed.extend(t.place.filter(|_| !t.drives));
            assert!(!(700..950).contains(&part) || t.place.is_none() && !t.drives, "the tractor is out at night");
        }
        for h in &street.hands {
            let (acre, home) = (w.building(h.acre).unwrap(), w.building(h.house).unwrap());
            let there = life::at(&w, &street.hands, h.acre, acre).into_iter().find(|o| o.n == h.look).map(|o| o.at);
            let road = street.movers.iter().find(|m| m.who == h.who()).map(|m| m.at);
            if let Some(p) = road {
                for (at, turn) in street.tractors.iter().map(|t| (t.at, t.turn)) {
                    let d = [p[0] - at[0], p[2] - at[2]];
                    let (along, side) = (d[0] * turn.cos() - d[1] * turn.sin(), d[0] * turn.sin() + d[1] * turn.cos());
                    hits += usize::from(along.abs() < 0.66 && side.abs() < 0.24);
                }
            }
            assert!(there.is_none() || road.is_none(), "twice: {:?}", h.state);
            let at = there.or(road);
            match h.state {
                State::Home | State::Ride { .. } => assert!(at.is_none(), "{:?} but seen at {at:?}", h.state),
                _ => assert!(at.is_some(), "{:?} but nowhere", h.state),
            }
            let bus = |p: [f32; 3]| street.movers.iter().any(|m| matches!(m.who, Who::Bus(_)) && far(m.at, p) < 0.5 && m.speed < 0.01);
            let door = |p: [f32; 3]| far(p, [home.x as f32 + 1.0, 0.0, home.y as f32 + 1.0]) < 0.95;
            if let Some((state, was)) = old.insert((h.acre, h.n), (h.state, at)) {
                let case = || format!("{} {state:?} -> {:?}, {was:?} -> {at:?}", w.now, h.state);
                match (was, at) {
                    (Some(a), Some(b)) => assert!(far(a, b) < 0.09, "jumps: {}", case()),
                    (Some(p), None) | (None, Some(p)) => assert!(door(p) || bus(p), "vanishes or appears: {}", case()),
                    _ => {}
                }
                rode += usize::from(matches!(h.state, State::Ride { .. }) && !matches!(state, State::Ride { .. }));
                worked += usize::from(matches!(h.state, State::Field { .. }) && state != h.state);
                slept += usize::from(h.state == State::Home && state != h.state);
            }
            late += usize::from(h.state != State::Home && part == 800);
        }
    }
    println!("{} hands, {worked} came to work, {rode} by omnibus, {slept} went home, {late} out at night, {} lost, {hits} below the tractor", street.hands.len(), street.lost);
    println!("steps of tractors on roads {roads:?}, {ploughed:?} ploughed");
    assert_eq!(ploughed.len(), w.all().filter(|(_, b)| b.kind == Kind::Acre).count(), "fields nobody ploughs");
    assert!(street.tractors.iter().all(|t| roads.contains_key(&t.yard)), "a tractor does not use the roads");
    assert_eq!(hits, 0, "somebody is below the tractor");
    assert!(street.hands.len() >= 6, "fields without people");
    assert!(worked >= street.hands.len() && slept >= street.hands.len(), "they do not come or go");
    assert_eq!(late, 0, "somebody does not get home");
    rode
}

/// Arms and legs are as long as they are, and no hand or foot is in the ground.
#[test]
fn bodies_hold_together() {
    use Deed::*;
    let long = |a: [f32; 3], b: [f32; 3]| (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt();
    for deed in [Free, Talk, Listen, Look, Hoe, Sow, Mow, Sweep, Sit(0.0), Sit(0.5), Sit(1.0), Drink, Tinker, Rest(true), Shoulder(false)] {
        for i in 0..4000u32 {
            let age = [Age::Child, Age::Grown, Age::Old][i as usize % 3];
            let pose = Pose { deed, step: if i % 2 == 0 { 0.0 } else { i as f32 * 0.07 }, time: i as f32 * 0.113, age, lantern: i % 5 == 0 && !deed.busy() };
            let j = joints(&pose, 1.0, i / 50, i % 7 == 0 && !deed.busy());
            for k in 0..2 {
                let (leg, arm) = (long(j.hips[k], j.feet[k]), long(j.shoulders[k], j.hands[k]));
                assert!(leg < 0.212, "{deed:?}: leg {leg} at {i}");
                assert!(arm < 0.186, "{deed:?}: arm {arm} at {i}");
                assert!(j.feet[k][1] > 0.015 && j.hands[k][1] > 0.05 && j.knees[k][1] > 0.02, "{deed:?} in the ground at {i}");
            }
        }
    }
}
