//! Nobody on the roads runs over anybody else.

#[path = "../src/demo.rs"]
mod demo;

use libanysky::rules::World;
use libanysky::view::rail;
use libanysky::view::street::{Mover, Street, Who};

/// Middle, direction, half length and half width of what one sees.
type Box2 = ([f32; 2], [f32; 2], [f32; 2]);

fn seen(m: &Mover) -> Box2 {
    let (ahead, back, side) = match m.who {
        Who::Cart(_, 1) | Who::Farm(_) => (0.52, 0.60, 0.176),
        Who::Cart(..) => (0.32, 0.32, 0.158),
        Who::Bus(_) => (0.62, 0.68, 0.18),
        Who::Walker(..) => (0.05, 0.05, 0.05),
    };
    let d = [m.turn.cos(), -m.turn.sin()];
    let k = (ahead - back) / 2.0;
    ([m.at[0] + d[0] * k, m.at[2] + d[1] * k], d, [(ahead + back) / 2.0, side])
}

fn touch(a: &Box2, b: &Box2) -> bool {
    let axes = [a.1, [-a.1[1], a.1[0]], b.1, [-b.1[1], b.1[0]]];
    let dot = |p: [f32; 2], q: [f32; 2]| p[0] * q[0] + p[1] * q[1];
    let reach = |x: &Box2, n: [f32; 2]| dot(x.1, n).abs() * x.2[0] + dot([-x.1[1], x.1[0]], n).abs() * x.2[1];
    axes.iter().all(|n| dot([b.0[0] - a.0[0], b.0[1] - a.0[1]], *n).abs() < reach(a, *n) + reach(b, *n))
}

fn cart(m: &Mover) -> bool {
    !matches!(m.who, Who::Walker(..))
}

struct Seen {
    hits: [usize; 5],
    /// Carts that got stuck, and how many of them may.
    lost: u32,
    limit: u32,
    /// Walkers on the road at the end.
    out: usize,
}

/// Watch the town for so many seconds. Gives how often a cart hit a cart, a
/// walker and a train, the longest jump, and trips that came to an end.
fn watch(w: &mut World, seconds: u32, ms: u64, roller: Option<[f32; 2]>, night: f32) -> Seen {
    let mut street = Street::default();
    let mut hits = [0; 5];
    let mut old: Vec<(Who, [f32; 3], bool)> = Vec::new();
    let mut moved = 0.0;
    for _ in 0..u64::from(seconds) * 1000 / ms {
        w.advance(ms);
        if let Some([x, y]) = roller {
            street.roller(w, [x, 0.024, y], 0.0);
        }
        street.step(w, 3, night);
        let out: Vec<(&Mover, Box2)> = street.movers.iter().filter(|m| m.out).map(|m| (m, seen(m))).collect();
        let trains: Vec<Box2> = w.trains.iter().flatten().flat_map(|t| rail::parts(w, t, w.now)).map(|p| ([p.at[0], p.at[2]], [p.turn.cos(), -p.turn.sin()], [0.35, 0.15])).collect();
        for (i, (m, a)) in out.iter().enumerate() {
            for (n, b) in &out[i + 1..] {
                if (cart(m) || cart(n)) && touch(a, b) {
                    let walks = usize::from(!cart(m) || !cart(n));
                    if hits[walks] < 4 {
                        println!("{} {:?} {:?} {} / {:?} {:?} {}", w.now, m.who, m.at, m.turn, n.who, n.at, n.turn);
                    }
                    hits[walks] += 1;
                }
            }
            for t in trains.iter().filter(|t| touch(a, t)) {
                if hits[2] < 4 {
                    println!("{} {:?} {:?} {} / train {t:?}", w.now, m.who, m.at, m.turn);
                }
                hits[2] += 1;
            }
        }
        if let Some(at) = roller {
            hits[2] += out.iter().filter(|(m, b)| cart(m) && touch(b, &(at, [1.0, 0.0], [0.45, 0.17]))).count();
        }
        for m in &street.movers {
            if let Some(o) = old.iter().find(|o| o.0 == m.who) {
                let far = ((m.at[0] - o.1[0]).powi(2) + (m.at[2] - o.1[2]).powi(2)).sqrt();
                if m.out && o.2 {
                    // Nobody jumps: 12 fields in a second is more than any cart does.
                    hits[3] += usize::from(far > 0.012 * ms as f32 + 0.05);
                    moved += if cart(m) { far } else { 0.0 };
                }
                hits[4] += usize::from(cart(m) && o.2 && !m.out);
            }
        }
        old = street.movers.iter().map(|m| (m.who, m.at, m.out)).collect();
    }
    println!("{} movers, carts drove {moved:.0} fields, {} trips, hits {hits:?}, {} lost", street.movers.len(), hits[4], street.lost);
    assert!(street.movers.iter().any(|m| m.out && m.roll > 20.0 && matches!(m.who, Who::Bus(_))), "the omnibus does not drive");
    let cars = street.movers.iter().filter(|m| cart(m)).count();
    Seen { hits, lost: street.lost, limit: seconds * cars as u32 / 300, out: street.movers.iter().filter(|m| !cart(m) && m.out).count() }
}

/// No hits and no jumps, enough trips and few carts that got stuck.
fn fine(seen: &Seen) {
    assert_eq!(seen.hits[..4], [0; 4], "carts, walkers, trains and roller, jumps");
    assert!(seen.hits[4] > 30, "the carts hardly drive");
}

#[test]
fn nobody_is_run_over() {
    let mut w = demo::town();
    let seen = watch(&mut w, 240, 33, None, 0.0);
    fine(&seen);
    assert!(seen.lost <= seen.limit, "{} carts got stuck", seen.lost);
    assert!(w.all().any(|(_, b)| b.kind == libanysky::rules::Kind::BusYard && b.runs()), "no omnibus");
}

#[test]
fn also_at_triple_speed() {
    let seen = watch(&mut demo::town(), 240, 100, None, 0.0);
    fine(&seen);
    assert!(seen.lost <= seen.limit, "{} carts got stuck", seen.lost);
}

/// Carts drive around the steam roller on the other side of the road. How many
/// get stuck there depends much on when one begins to watch, by 2 either way.
/// So it is the mean of several beginnings that counts.
#[test]
fn past_the_roller() {
    let all: Vec<_> = (0..8).map(|k| std::thread::spawn(move || {
        let mut w = demo::town();
        w.advance(k * 7000);
        watch(&mut w, 240, 33, Some([28.5, 28.7]), 0.0)
    })).collect();
    let all: Vec<Seen> = all.into_iter().map(|t| t.join().expect("a hit")).collect();
    all.iter().for_each(fine);
    let (lost, limit) = all.iter().fold((0, 0), |sum, s| (sum.0 + s.lost, sum.1 + s.limit));
    println!("{lost} of at most {limit} carts got stuck");
    assert!(lost <= limit, "{lost} carts got stuck, {limit} may");
}

/// After work people go to the tavern and the like, and nobody runs them over.
#[test]
fn a_walk_in_the_evening() {
    let mut w = demo::evening();
    let open = w.all().filter(|(n, b)| b.kind.leisure() && w.opened(*n)).count();
    assert_eq!(open, 5, "all places are open");
    let gone = |w: &World| {
        let mut street = Street::default();
        for _ in 0..60 {
            street.step(w, 3, 0.8);
        }
        street.movers.iter().filter(|m| !cart(m)).count()
    };
    let with = gone(&w);
    let mut shut = demo::evening();
    let places: Vec<u16> = shut.all().filter(|(_, b)| b.kind.leisure()).map(|(n, _)| n).collect();
    places.iter().for_each(|n| shut.buildings[*n as usize].as_mut().unwrap().on = false);
    assert!(with > gone(&shut), "nobody goes out");
    let seen = watch(&mut w, 240, 33, None, 0.8);
    fine(&seen);
    assert!(seen.out > 0, "nobody is on the road");
    assert!(seen.lost <= seen.limit, "{} carts got stuck", seen.lost);
}

/// Roads and houses that disappear take nobody by surprise.
#[test]
fn roads_come_and_go() {
    use libanysky::rules::Command;
    let mut w = demo::town();
    let mut street = Street::default();
    for k in 0..40 {
        for _ in 0..30 {
            w.advance(33);
            street.step(&w, 3, 0.0);
        }
        let (x, y) = (16 + k % 32, [22, 28, 34, 40][k as usize % 4]);
        let _ = w.run(if k % 3 == 2 { Command::Road { x, y } } else { Command::Clear { x, y } });
        street.step(&w, 3, 0.0);
        for m in street.movers.iter().filter(|m| m.out && m.at[1] < 0.03) {
            assert!(m.at.iter().all(|v| v.is_finite()) && w.field(m.at[0] as i32, m.at[2] as i32).top.road(), "{:?} is beside the road", m.who);
        }
    }
}


/// A bus has already passed its last turn when the steam main fails. It
/// queues for longer than the normal timeout and takes the side road as
/// soon as it opens. The next lap must take the same bypass.
#[test]
fn bus_waits_and_turns_back_to_a_new_detour() {
    use libanysky::rules::island::{index, Top, BURIED, PIPE, SIDE};
    use libanysky::rules::{maintenance, Kind};

    let mut w = demo::town();
    // One straight line with a single bus and no other traffic.
    for f in &mut w.fields {
        if f.top.road() {
            f.top = Top::Free;
        }
    }
    for x in 17..=43 {
        w.fields[index(x, 28)].top = Top::Road;
    }
    for b in w.buildings.iter_mut().flatten() {
        b.people = 0;
        if b.kind == Kind::Depot {
            b.carts.clear();
            b.reach = vec![(0, 27, (17..=43).map(|x| [x, 28]).collect())];
        }
    }
    let mut street = Street::default();
    let bus = |s: &Street| {
        let m = s.movers.iter().find(|m| matches!(m.who, Who::Bus(_)) && m.out).expect("bus still present");
        [m.at[0], m.at[2]]
    };
    let step = |w: &mut World, s: &mut Street| {
        w.now += 50;
        s.step(w, 3, 0.0);
        bus(s)
    };
    let mut old = step(&mut w, &mut street);
    for _ in 0..2000 {
        let at = step(&mut w, &mut street);
        if (25.0..25.5).contains(&at[0]) && at[0] > old[0] {
            break;
        }
        old = at;
    }
    assert!((25.0..25.5).contains(&bus(&street)[0]));
    let site = index(29, 28);
    w.fields[site].above = BURIED | PIPE;
    let mut wear = vec![0; 9];
    wear.extend(1u16.to_le_bytes());
    wear.extend(((SIDE * SIDE) as u16 + site as u16).to_le_bytes());
    wear.push(20);
    wear.extend(0u32.to_le_bytes());
    wear.extend(u64::MAX.to_le_bytes());
    wear.extend(w.now.to_le_bytes());
    wear.extend([0u8; 4]);
    w.maintenance = maintenance::decode(&wear).unwrap();
    assert!(w.road_closed(29, 28));
    w.changed += 1;
    for _ in 0..1200 {
        let at = step(&mut w, &mut street);
        assert!(at[0] < 29.0);
    }
    let at = bus(&street);
    assert!((27.0..28.5).contains(&at[0]));
    assert_eq!(step(&mut w, &mut street), at);
    assert_eq!(street.lost, 0);

    // The driver must turn round to reach the branch at x=24.
    for x in 24..=33 {
        w.fields[index(x, 29)].top = Top::Road;
    }
    w.changed += 1;
    let mut previous = at;
    let mut turned = false;
    let mut across = false;
    let mut home = false;
    for _ in 0..2200 {
        let at = step(&mut w, &mut street);
        assert!((at[0] - previous[0]).abs() + (at[1] - previous[1]).abs() < 0.2, "bus jumped");
        previous = at;
        assert_ne!([at[0] as i32, at[1] as i32], [29, 28]);
        turned |= at[0] < 25.0;
        across |= at[0] > 34.0;
        home |= across && at[0] < 23.0;
    }
    assert!(turned && across && home, "the bus has to turn, bypass the barrier and return: {turned}, {across}, {home}, {previous:?}");
    assert_eq!(street.lost, 0);
}
