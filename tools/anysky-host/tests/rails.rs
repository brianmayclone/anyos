//! The railway of anySky without a picture.

use libanysky::rules::goods::{self, Good};
use libanysky::rules::island::{index, place, Ground, Top, SIDE};
use libanysky::rules::kinds::Kind;
use libanysky::rules::rails::Train;
use libanysky::rules::research::TOPICS;
use libanysky::rules::{save, Command, Refused, World};

const MINUTE: u64 = 60_000;

fn rich() -> World {
    let mut w = World::new(1);
    for (i, f) in w.fields.iter_mut().enumerate() {
        let [x, y] = place(i);
        if (1..SIDE - 1).contains(&x) && (1..SIDE - 1).contains(&y) {
            f.ground = Ground::Rock;
        }
    }
    w.anywhere = true;
    refill(&mut w);
    w.known = (1 << TOPICS.len()) - 1;
    w
}
fn refill(w: &mut World) {
    w.crowns = 1_000_000;
    w.stock = [190; goods::COUNT];
}
fn build(w: &mut World, kind: Kind, x: i32, y: i32) -> u16 {
    w.run(Command::Build { kind, x, y, turn: 0 }).unwrap_or_else(|e| panic!("{kind:?} at {x},{y}: {e:?}"));
    w.field(x, y).building - 1
}
fn rails(w: &mut World, from: [i32; 2], to: [i32; 2]) {
    let [mut x, mut y] = from;
    loop {
        if !w.field(x, y).top.rail() {
            w.run(Command::Rail { x, y }).unwrap_or_else(|e| panic!("track at {x},{y}: {e:?}"));
        }
        if [x, y] == to {
            break;
        }
        x += (to[0] - x).signum();
        y += if x == to[0] && y != to[1] && from[1] != to[1] && from[0] == to[0] { (to[1] - y).signum() } else { 0 };
    }
}

/// A depot with a station and, far away without any road, a tank and a press
/// at another one. Returns the stations.
fn branch(large: bool) -> (World, [u16; 2]) {
    let mut w = rich();
    let home = build(&mut w, Kind::Station, 30, 40);
    let away = build(&mut w, Kind::Station, 4, 40);
    build(&mut w, Kind::Tank, 3, 37);
    build(&mut w, Kind::Press, 6, 37);
    rails(&mut w, [3, 42], [36, 42]);
    refill(&mut w);
    w.run(Command::Train { station: home, large }).unwrap();
    (w, [home, away])
}

/// Every train lies on track, all in one piece.
fn sound(w: &World) {
    for t in w.trains.iter().flatten() {
        assert!(t.way.len() >= Train::length(t.large));
        assert!(t.way.iter().all(|i| w.fields[*i as usize].top.rail()));
        for p in t.way.windows(2) {
            let ([a, b], [c, d]) = (place(p[0] as usize), place(p[1] as usize));
            assert_eq!((a - c).abs() + (b - d).abs(), 1);
        }
        assert!(t.count() <= Train::space(t.large));
    }
}

#[test]
fn a_train_feeds_machines_far_from_any_road() {
    for large in [false, true] {
        let (mut w, [home, away]) = branch(large);
        assert!(w.building(home).unwrap().near.iter().any(|n| w.building(*n).unwrap().kind == Kind::Depot));
        let house = build(&mut w, Kind::House, 9, 37);
        for _ in 0..200 {
            w.advance(3_000);
            sound(&w);
        }
        assert!(w.made[Good::Algae as usize] > 10, "{:?}", w.made);
        assert!(w.made[Good::Briquette as usize] > 5, "{:?}", w.made);
        assert!(w.building(house).unwrap().people >= 6, "nobody lives at the station");
        let t = w.trains[0].as_ref().unwrap();
        assert!(t.trips > 20, "{} trips", t.trips);
        assert!(w.line_of(away).unwrap().depot);
    }
}

#[test]
fn trains_find_out_of_junctions_and_circles() {
    // Three arms that meet right beside a station.
    let mut w = rich();
    let a = build(&mut w, Kind::Station, 30, 40);
    build(&mut w, Kind::Station, 10, 40);
    build(&mut w, Kind::Station, 27, 52);
    rails(&mut w, [8, 42], [36, 42]);
    rails(&mut w, [29, 42], [29, 51]);
    rails(&mut w, [26, 51], [31, 51]);
    refill(&mut w);
    w.run(Command::Train { station: a, large: true }).unwrap();
    let mut seen = [false; 3];
    for _ in 0..600 {
        w.advance(1000);
        sound(&w);
        let t = w.trains[0].as_ref().unwrap();
        if t.stands && t.shunts == 0 {
            let line = w.line_of(a).unwrap();
            seen[line.stations.iter().position(|s| *s == t.to).unwrap()] = true;
        }
    }
    assert_eq!(seen, [true; 3]);

    let mut w = rich();
    let a = build(&mut w, Kind::Station, 10, 43);
    build(&mut w, Kind::Station, 10, 56);
    for (from, to) in [([9, 45], [15, 45]), ([15, 45], [15, 55]), ([9, 55], [15, 55]), ([9, 45], [9, 55])] {
        rails(&mut w, from, to);
    }
    refill(&mut w);
    w.run(Command::Train { station: a, large: false }).unwrap();
    for _ in 0..100 {
        w.advance(2000);
        sound(&w);
    }
    assert!(w.trains[0].as_ref().unwrap().trips > 10);
}

#[test]
fn nothing_is_lost_between_stations() {
    let (mut w, _) = branch(false);
    let water = |w: &World| {
        let g = Good::Water as usize;
        let tanks: i64 = w.all().filter(|(_, b)| b.kind == Kind::Tank).map(|(_, b)| i64::from(b.has[0]) + i64::from(b.work.is_some())).sum();
        i64::from(w.stock[g]) + tanks + w.trains.iter().flatten().map(|t| i64::from(t.load[g])).sum::<i64>()
    };
    let before = water(&w);
    w.advance(20 * MINUTE);
    assert_eq!(water(&w) + w.made[Good::Algae as usize] as i64, before);
    assert!(w.made[Good::Algae as usize] > 30);
}

#[test]
fn trains_live_on_in_a_file() {
    let (mut a, _) = branch(true);
    for part in [777, 41_234, 100_001] {
        a.advance(part);
        let bytes = save::write(&a);
        let mut b = save::read(&bytes).expect("readable");
        assert_eq!(bytes, save::write(&b));
        a.advance(10 * MINUTE);
        b.advance(10 * MINUTE);
        assert_eq!(save::write(&a), save::write(&b));
    }
    // In pieces it is the same as at once.
    let (mut a, mut b) = (branch(false).0, branch(false).0);
    a.advance(30 * MINUTE);
    (0..1800).for_each(|_| { b.advance(1000); });
    assert_eq!(save::write(&a), save::write(&b));
}

#[test]
fn damaged_trains_are_refused_and_never_crash() {
    let (mut w, _) = branch(true);
    w.advance(100_000);
    let good = save::write(&w);
    let sum = |b: &mut Vec<u8>| {
        let n = b.len() - 4;
        let s = b[..n].iter().fold(0x811C_9DC5u32, |h, b| (h ^ u32::from(*b)).wrapping_mul(0x0100_0193));
        b[n..].copy_from_slice(&s.to_le_bytes());
    };
    // Everything about the train is at the end.
    for at in good.len() - 90..good.len() - 4 {
        for change in [1u8, 7, 64, 128, 255] {
            let mut bad = good.clone();
            bad[at] ^= change;
            sum(&mut bad);
            if let Some(mut w) = save::read(&bad) {
                w.advance(5 * MINUTE);
            }
        }
    }
}

#[test]
fn worlds_from_before_the_railway_still_open() {
    let mut w = World::new(5);
    w.advance(3 * MINUTE);
    let mut old = save::write(&w);
    // Without the number of trains at the end, and with the version of then.
    let n = old.len();
    old.remove(n - 5);
    old[6] = 1;
    let n = old.len() - 4;
    let s = old[..n].iter().fold(0x811C_9DC5u32, |h, b| (h ^ u32::from(*b)).wrapping_mul(0x0100_0193));
    old[n..].copy_from_slice(&s.to_le_bytes());
    let back = save::read(&old).expect("an old world");
    assert_eq!(save::write(&back), save::write(&w));
}

#[test]
fn track_is_guarded() {
    let (mut w, [home, away]) = branch(false);
    assert_eq!(w.run(Command::Train { station: away, large: false }), Err(Refused::Trains));
    let under = place(w.trains[0].as_ref().unwrap().way[0] as usize);
    assert_eq!(w.run(Command::Clear { x: under[0], y: under[1] }), Err(Refused::Rolling));
    // A second line with a train may not be joined to the first one.
    let third = build(&mut w, Kind::Station, 30, 52);
    rails(&mut w, [28, 51], [36, 51]);
    refill(&mut w);
    w.run(Command::Train { station: third, large: false }).unwrap();
    rails(&mut w, [36, 43], [36, 49]);
    assert_eq!(w.run(Command::Rail { x: 36, y: 50 }), Err(Refused::Trains));
    // Roads may cross, and both can be taken away again.
    assert!(w.run(Command::Road { x: 20, y: 42 }).is_ok());
    assert_eq!(w.field(20, 42).top, Top::Crossing);
    let before = (w.crowns, w.stock);
    w.run(Command::SellTrain { station: home }).unwrap();
    assert!(w.crowns > before.0 && w.trains[0].is_none());
    w.run(Command::Clear { x: 20, y: 42 }).unwrap();
    assert_eq!(w.fields[index(20, 42)].top, Top::Road);
    // Where nothing leads anywhere, nothing breaks.
    w.run(Command::Clear { x: 30, y: 52 }).unwrap();
    w.advance(5 * MINUTE);
    sound(&w);
}
