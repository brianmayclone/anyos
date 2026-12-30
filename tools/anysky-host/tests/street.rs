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
        Who::Cart(_, 1) => (0.52, 0.60, 0.176),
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

/// Watch the town for so many seconds. Gives how often a cart hit a cart, a
/// walker and a train, the longest jump, and trips that came to an end.
fn watch(w: &mut World, seconds: u32, ms: u64, roller: Option<[f32; 2]>) -> [usize; 5] {
    let mut street = Street::default();
    let mut hits = [0; 5];
    let mut old: Vec<(Who, [f32; 3], bool)> = Vec::new();
    let mut moved = 0.0;
    for _ in 0..u64::from(seconds) * 1000 / ms {
        w.advance(ms);
        if let Some([x, y]) = roller {
            street.roller(w, [x, 0.024, y], 0.0);
        }
        street.step(w, 3, 0.0);
        let out: Vec<(&Mover, Box2)> = street.movers.iter().filter(|m| m.out).map(|m| (m, seen(m))).collect();
        let trains: Vec<Box2> = w.trains.iter().flatten().flat_map(|t| rail::parts(t, w.now)).map(|p| ([p.at[0], p.at[2]], [p.turn.cos(), -p.turn.sin()], [0.35, 0.15])).collect();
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
            hits[2] += trains.iter().filter(|t| touch(a, t)).count();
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
    assert!(street.lost <= seconds * cars as u32 / 300, "{} carts got stuck", street.lost);
    hits
}

#[test]
fn nobody_is_run_over() {
    let mut w = demo::town();
    let hits = watch(&mut w, 240, 33, None);
    assert_eq!(hits[..4], [0; 4], "carts, walkers, trains, jumps");
    assert!(hits[4] > 30, "the carts hardly drive");
    assert!(w.all().any(|(_, b)| b.kind == libanysky::rules::Kind::BusYard && b.runs()), "no omnibus");
}

#[test]
fn also_at_triple_speed() {
    let mut w = demo::town();
    let hits = watch(&mut w, 240, 100, None);
    assert_eq!(hits[..4], [0; 4], "carts, walkers, trains, jumps");
}

/// Carts drive around the steam roller on the other side of the road.
#[test]
fn past_the_roller() {
    let mut w = demo::town();
    let hits = watch(&mut w, 240, 33, Some([28.5, 28.7]));
    assert_eq!(hits[..4], [0; 4], "carts, walkers, trains and roller, jumps");
    assert!(hits[4] > 30, "the carts hardly drive");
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
