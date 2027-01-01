//! Earthworks, links and water works: the ground becomes what was drawn, a
//! machine never takes the floor from below anything, carts use the new ways,
//! and all of it is the same after saving and after a night away.

use libanysky::rules::earth::Shaping;
use libanysky::rules::island::{index, Ground, Top, SIDE};
use libanysky::rules::land::{Lie, BASE};
use libanysky::rules::links::Span;
use libanysky::rules::research::TOPICS;
use libanysky::rules::save;
use libanysky::rules::{goods, Command, Good, Kind, Refused, World};

const M: i32 = SIDE / 2;
const ROW: i32 = SIDE + 1;

/// Forty by thirty fields of rock whose height the test chooses, and riches.
fn world(height: impl Fn(i32, i32) -> u8) -> World {
    let mut w = World::plain(3);
    for y in M - 15..M + 15 {
        for x in M - 20..M + 20 {
            w.fields[index(x, y)].ground = Ground::Rock;
        }
    }
    for y in 0..ROW {
        for x in 0..ROW {
            w.land[(y * ROW + x) as usize] = height(x - M, y - M);
        }
    }
    (w.known, w.anywhere) = ((1 << TOPICS.len()) - 1, true);
    rich(&mut w);
    w
}
fn rich(w: &mut World) {
    w.crowns = 1_000_000;
    w.stock = [150; goods::COUNT];
    w.stock[Good::Spoil as usize] = 0;
}
fn build(w: &mut World, kind: Kind, x: i32, y: i32) -> u16 {
    rich(w);
    w.run(Command::Build { kind, x: M + x, y: M + y, turn: 0 }).unwrap_or_else(|e| panic!("{kind:?}: {e:?}"));
    w.field(M + x, M + y).building - 1
}
fn road(w: &mut World, from: [i32; 2], to: [i32; 2]) {
    for y in from[1]..=to[1] {
        for x in from[0]..=to[0] {
            if !w.field(M + x, M + y).top.road() {
                w.run(Command::Road { x: M + x, y: M + y }).unwrap_or_else(|e| panic!("road at {x} {y}: {e:?}"));
            }
        }
    }
}
fn at([x, y]: [i32; 2]) -> [i32; 2] {
    [M + x, M + y]
}
/// A yard at a road to the depot, with plenty to burn and people to work.
fn yard(w: &mut World, kind: Kind) -> u16 {
    let n = build(w, kind, -5, 0);
    w.hands = [1000; 4];
    n
}
/// Go on until nothing is left to do.
fn work(w: &mut World, minutes: u32) {
    for _ in 0..minutes * 6 {
        if w.digs.is_empty() {
            return;
        }
        w.stock[Good::Briquette as usize] = 100;
        w.stock[Good::Water as usize] = 100;
        w.stock[Good::Food as usize] = 100;
        w.advance(10_000);
    }
    panic!("still {} jobs after {minutes} minutes: {:?}", w.digs.len(), w.digs[0].whole);
}
fn copy(w: &mut World) -> World {
    let mut c = save::read(&save::write(w)).expect("it can be read");
    c.anywhere = w.anywhere;
    c
}

/// Six fields of slope, one step each, to the right of the heart.
fn slope(x: i32, _: i32) -> u8 {
    BASE + (x - 6).clamp(0, 6) as u8
}

#[test]
fn a_slope_becomes_building_land() {
    let mut w = world(slope);
    yard(&mut w, Kind::Digger);
    let site = at([8, -3]);
    assert!(w.can_build(Kind::Sorter, site[0], site[1], 0).is_err());
    w.run(Command::Shape { how: Shaping::Level, from: site, to: at([11, 0]) }).unwrap();
    work(&mut w, 20);
    let level = w.corners(site[0], site[1])[0];
    for y in site[1]..site[1] + 4 {
        for x in site[0]..site[0] + 4 {
            assert_eq!(w.corners(x, y), [level; 4], "at {x} {y}");
        }
    }
    build(&mut w, Kind::Sorter, 8, -3);
    assert!(w.made[Good::Spoil as usize] > 0);
}

#[test]
fn a_ramp_carries_a_road() {
    // A wall two steps high right across the isle.
    let mut w = world(|x, _| BASE + if x >= 9 { 2 } else { 0 });
    yard(&mut w, Kind::Digger);
    let refused = w.run(Command::Shape { how: Shaping::Ramp, from: at([8, 2]), to: at([8, 2]) });
    assert_eq!(refused, Err(Refused::Sheer));
    w.run(Command::Shape { how: Shaping::Ramp, from: at([6, 2]), to: at([10, 2]) }).unwrap();
    // It must fill as well as dig, what is missing comes from elsewhere.
    w.run(Command::Shape { how: Shaping::Lower, from: at([12, -6]), to: at([14, -4]) }).unwrap();
    work(&mut w, 20);
    road(&mut w, [6, 2], [12, 2]);
    let lies: Vec<Lie> = (6..12).map(|x| w.lie(M + x, M + 2)).collect();
    assert!(lies.contains(&Lie::Ramp(0)) && !lies.contains(&Lie::Cliff), "{lies:?}");
    let house = build(&mut w, Kind::House, 12, 3);
    assert!(w.way_to_depot(house).is_some(), "carts get up");
}

#[test]
fn a_ramp_is_the_same_in_every_direction() {
    for (from, to) in [([0, 8], [7, 8]), ([7, 8], [0, 8]), ([3, 5], [3, 12]), ([3, 12], [3, 5])] {
        let w = world(|x, y| BASE + 1 + ((x + y).rem_euclid(3) / 2) as u8 + if x + y > 11 { 1 } else { 0 });
        let mut goal = w;
        let s = goal.survey(Shaping::Ramp, at(from), at(to)).unwrap();
        for ([x, y], h, _) in s.corners {
            goal.land[(y * ROW + x) as usize] = h;
        }
        let side = |d: i32| d.signum();
        let step = [side(to[0] - from[0]), side(to[1] - from[1])];
        for i in 0..8 {
            let [x, y] = at([from[0] + step[0] * i, from[1] + step[1] * i]);
            assert!(matches!(goal.lie(x, y), Lie::Flat | Lie::Ramp(_)), "{from:?} to {to:?}, field {i}: {:?}", goal.corners(x, y));
        }
    }
}

#[test]
fn nothing_loses_its_floor() {
    let mut w = world(slope);
    yard(&mut w, Kind::Digger);
    road(&mut w, [6, 2], [12, 2]);
    let house = build(&mut w, Kind::House, 12, 3);
    let before: Vec<[u8; 4]> = (0..(SIDE * SIDE)).map(|i| w.corners(i % SIDE, i / SIDE)).collect();
    w.run(Command::Shape { how: Shaping::Lower, from: at([5, -4]), to: at([14, 6]) }).unwrap();
    let s = w.survey(Shaping::Lower, at([5, -4]), at([14, 6])).unwrap();
    assert!(!s.blocked.is_empty() && !s.corners.is_empty());
    // Somebody builds where it is still to be dug.
    let late = build(&mut w, Kind::BrassLamp, 13, -3);
    let lamp = w.corners(M + 13, M - 3);
    work(&mut w, 40);
    for (i, old) in before.iter().enumerate() {
        let f = w.fields[i];
        if f.top == Top::Road || (f.building > 0 && f.building - 1 != late) {
            assert_eq!(w.corners(i as i32 % SIDE, i as i32 / SIDE), *old);
        }
    }
    assert_eq!(w.corners(M + 13, M - 3), lamp);
    assert!(w.way_to_depot(house).is_some());
}

#[test]
fn filling_waits_for_earth() {
    let mut w = world(|_, _| BASE);
    let n = yard(&mut w, Kind::Digger);
    w.run(Command::Shape { how: Shaping::Raise, from: at([8, -5]), to: at([9, -4]) }).unwrap();
    w.advance(120_000);
    assert_eq!(w.digs.len(), 1);
    assert_eq!(libanysky::rules::goals::trouble(&w, n), Some(("Zum Aufschütten fehlt", Some(Good::Spoil))));
    w.stock[Good::Spoil as usize] = 40;
    work(&mut w, 10);
    assert_eq!(w.corners(M + 8, M - 5), [BASE + 1; 4]);
    assert_eq!(w.stock[Good::Spoil as usize], 40 - 9);
}

#[test]
fn walls_need_the_mill() {
    let mut w = world(|x, _| BASE + if x >= 9 { 6 } else { 0 });
    yard(&mut w, Kind::Digger);
    let job = Command::Shape { how: Shaping::Level, from: at([8, -4]), to: at([8, -2]) };
    assert_eq!(w.run(job), Err(Refused::NoMiller));
    build(&mut w, Kind::Miller, -5, 3);
    // Without steam it stands still, so the work of the digger alone is checked.
    w.run(job).unwrap();
    assert!(w.digs.iter().any(|d| d.task.machine() == Kind::Miller));
}

#[test]
fn a_night_away_is_like_an_evening_here() {
    let begin = || {
        let mut w = world(slope);
        yard(&mut w, Kind::Digger);
        for (how, a, b) in [(Shaping::Level, [8, -5], [13, 0]), (Shaping::Ramp, [5, 5], [13, 5]), (Shaping::Raise, [-3, -9], [3, -6])] {
            w.run(Command::Shape { how, from: at(a), to: at(b) }).unwrap();
        }
        w
    };
    let (mut a, mut b) = (begin(), begin());
    a.advance(8 * 3_600_000);
    for k in 0..480 {
        b.advance(60_000);
        if k % 97 == 5 {
            b = copy(&mut b);
        }
    }
    b.anywhere = a.anywhere;
    assert_eq!(a.land, b.land);
    assert!(save::write(&mut a) == save::write(&mut b));
}

/// A plateau six steps up without any ramp.
fn plateau(x: i32, _: i32) -> u8 {
    BASE + if x >= 9 { 6 } else { 0 }
}

/// Houses up there live from what carts bring.
fn thrives(w: &mut World, house: u16) {
    assert!(w.way_to_depot(house).is_some(), "carts know the way");
    for _ in 0..40 {
        rich(w);
        w.advance(10_000);
    }
    assert!(w.building(house).unwrap().people > 4, "nobody moves in");
}

#[test]
fn a_lift_opens_a_plateau() {
    let mut w = world(plateau);
    let kitchen = build(&mut w, Kind::Kitchen, 13, 3);
    road(&mut w, [5, 2], [6, 2]);
    assert!(w.way_to_depot(kitchen).is_none());
    let (crowns, steel) = (w.crowns, w.stock[Good::Steel as usize]);
    w.run(Command::Span { span: Span::Lift, from: at([7, 2]), to: at([11, 2]) }).unwrap();
    road(&mut w, [12, 2], [14, 2]);
    let house = build(&mut w, Kind::House, 11, 3);
    thrives(&mut w, house);
    // Carts reach the machine too, and nothing can be built on the rails.
    assert!(w.building(kitchen).unwrap().has.iter().any(|n| *n > 0) || w.building(kitchen).unwrap().work.is_some());
    assert!(w.can_build(Kind::BrassLamp, M + 9, M + 2, 0).is_err());
    assert_eq!(w.links.len(), 1);
    // Taken away again it gives everything back.
    (w.crowns, w.stock[Good::Steel as usize]) = (crowns, steel);
    let (c, s) = (w.crowns, w.stock[Good::Steel as usize]);
    w.run(Command::Clear { x: M + 9, y: M + 2 }).unwrap();
    assert!(w.crowns > c && w.stock[Good::Steel as usize] > s && w.links.is_empty());
    assert!(w.way_to_depot(house).is_none());
}

#[test]
fn a_viaduct_crosses_a_valley() {
    // A gorge with a road at its bottom.
    let mut w = world(|x, _| if (9..=13).contains(&x) { BASE - 3 } else { BASE });
    for y in -3..6 {
        w.run(Command::Road { x: M + 10, y: M + y }).unwrap();
    }
    road(&mut w, [5, 2], [6, 2]);
    w.run(Command::Span { span: Span::Viaduct, from: at([7, 2]), to: at([15, 2]) }).unwrap();
    let house = build(&mut w, Kind::House, 15, 3);
    thrives(&mut w, house);
    assert_eq!(w.run(Command::Build { kind: Kind::BrassLamp, x: M + 11, y: M + 2, turn: 0 }), Err(Refused::Taken));
    // The ground below its feet stays.
    let s = w.survey(Shaping::Lower, at([9, 0]), at([13, 4])).unwrap();
    assert!(s.corners.iter().all(|([_, y], ..)| *y < M + 2 || *y > M + 3), "{:?}", s.corners);
    w = copy(&mut w);
    assert!(w.way_to_depot(house).is_some());
}

#[test]
fn a_tunnel_leads_through_a_hill() {
    let mut w = world(|x, _| BASE + (x - 7).min(16 - x).clamp(0, 4) as u8);
    let n = yard(&mut w, Kind::Miller);
    build(&mut w, Kind::Boiler, -8, 0);
    for x in -9..0 {
        let _ = w.run(Command::Pipe { x: M + x, y: M + 2 });
    }
    road(&mut w, [-9, 2], [5, 2]);
    let tunnel = Command::Span { span: Span::Tunnel, from: at([6, 2]), to: at([17, 2]) };
    let before = w.crowns;
    w.run(tunnel).unwrap();
    assert!(w.links.is_empty() && w.crowns < before);
    // Called off, everything is given back.
    let steel = w.stock[Good::Steel as usize];
    w.run(Command::DropDig(0)).unwrap();
    assert!(w.stock[Good::Steel as usize] > steel);
    w.run(tunnel).unwrap();
    for _ in 0..180 {
        w.stock = [150; goods::COUNT];
        w.advance(5000);
    }
    assert_eq!(w.links.len(), 1, "{:?}, rate {}", libanysky::rules::goals::trouble(&w, n), w.building(n).unwrap().rate);
    let house = build(&mut w, Kind::House, 17, 3);
    thrives(&mut w, house);
    // On top of the hill there is still room.
    build(&mut w, Kind::BrassLamp, 11, 2);
    assert!(w.can_build(Kind::BrassLamp, M + 7, M + 2, 0).is_err());
}

/// A stream along x = 9 that falls by one step in the middle.
fn stream(w: &mut World) {
    for y in M - 15..M + 15 {
        let f = &mut w.fields[index(M + 9, y)];
        (f.ground, f.level) = (Ground::Water, if y < M { BASE + 1 } else { BASE });
    }
}
fn stepped() -> World {
    let mut w = world(|_, y| BASE + u8::from(y <= 0));
    // The heart stands on level ground.
    for b in w.buildings.iter().flatten().map(|b| (b.x, b.y, b.size())).collect::<Vec<_>>() {
        for y in b.1..b.1 + b.2[1] {
            for x in b.0..b.0 + b.2[0] {
                w.fields[index(x, y)].level = BASE;
            }
        }
    }
    stream(&mut w);
    w
}

#[test]
fn a_canal_runs_downhill() {
    let mut w = stepped();
    build(&mut w, Kind::Dredger, -5, 0);
    let (from, to) = (at([10, -5]), at([20, -5]));
    let bed = w.bed(from, to).unwrap();
    assert!(bed.windows(2).all(|p| p[0].1 >= p[1].1));
    assert_eq!(w.bed(at([0, 12]), at([0, 14])), Err(Refused::Source));
    w.run(Command::Canal { from, to }).unwrap();
    w.advance(30_000);
    w = copy(&mut w);
    work(&mut w, 30);
    for (i, level) in &bed {
        let f = w.fields[usize::from(*i)];
        assert!(f.ground == Ground::Water && f.level == *level && f.dug);
    }
    assert!(w.drains().iter().all(|d| d.1.is_some()), "all of it runs off");
    // From its upper end on it can be filled in again.
    for (i, _) in &bed {
        let i = i32::from(*i);
        w.run(Command::Clear { x: i % SIDE, y: i / SIDE }).unwrap();
    }
    assert_eq!(w.run(Command::Clear { x: M + 9, y: M - 5 }), Err(Refused::Nothing), "the old stream stays");
}

#[test]
fn a_weir_makes_a_lake_and_gives_it_back() {
    let mut w = stepped();
    let before = w.fields.iter().filter(|f| f.ground == Ground::Water).count();
    let weir = build(&mut w, Kind::Weir, 10, -2);
    let lake = w.fields.iter().filter(|f| f.pond).count();
    assert!(lake >= 12, "{lake} fields");
    assert!(w.drains().iter().all(|d| d.1.is_some()));
    let mut c = copy(&mut w);
    assert_eq!(c.fields.iter().filter(|f| f.pond).count(), lake);
    c.run(Command::Clear { x: M + 10, y: M - 2 }).unwrap();
    assert!(c.building(weir).is_none());
    assert_eq!(c.fields.iter().filter(|f| f.ground == Ground::Water).count(), before);
}

/// The lake stores power, with and without a transformer in the net.
fn lake(station: bool) {
    let mut w = stepped();
    build(&mut w, Kind::Weir, 10, -5);
    // It touches the water above and below the step.
    let screw = build(&mut w, Kind::Screw, 7, -1);
    let pool = w.building(screw).unwrap().pool;
    assert!(pool >= 12, "{pool} fields");
    let solar = build(&mut w, Kind::Solar, 3, -5);
    let lamp = build(&mut w, Kind::DustTrap, 0, -5);
    for x in 0..9 {
        let _ = w.run(Command::Cable { x: M + x, y: M - 3 });
    }
    for y in -3..0 {
        let _ = w.run(Command::Cable { x: M + 6, y: M + y });
    }
    if station {
        // Any station counts its losses on the way to every store.
        let house = build(&mut w, Kind::House, -12, -12);
        let home = w.buildings[usize::from(house)].as_mut().unwrap();
        (home.level, home.people) = (3, 16);
        w.run(Command::Substation { x: M + 5, y: M - 2, voltage: libanysky::rules::island::MEDIUM }).unwrap();
    }
    let (mut most, mut dark) = (0, 0);
    for _ in 0..720 {
        w.stock[Good::Quartz as usize] = 0;
        w.hands = [1000; 4];
        w.advance(5000);
        most = most.max(w.building(screw).unwrap().charge);
        if w.sun() == 0 && w.building(solar).is_some() {
            dark += 1;
            assert!(w.building(lamp).unwrap().rate > 0 || w.building(screw).unwrap().charge == 0, "it draws from the lake");
        }
    }
    assert!(most > 2000, "{most} kJ");
    assert!(dark > 0);
    let c = copy(&mut w);
    assert_eq!(c.building(screw).unwrap().charge, w.building(screw).unwrap().charge);
}
#[test]
fn a_pumped_lake_bridges_a_calm() {
    lake(false);
}
#[test]
fn a_lake_also_feeds_a_net_with_a_station() {
    lake(true);
}

#[test]
fn the_rack_climbs_without_a_rest() {
    let mut w = world(slope);
    let lay = |w: &mut World| (5..14).map(|x| w.run(Command::Rail { x: M + x, y: M + 8 })).collect::<Result<Vec<_>, _>>();
    w.known &= !(1 << libanysky::rules::research::Topic::Rack as u32);
    assert_eq!(lay(&mut w), Err(Refused::Level));
    let mut w = world(slope);
    lay(&mut w).unwrap();
}

#[test]
fn damaged_works_are_refused() {
    let mut w = world(plateau);
    yard(&mut w, Kind::Digger);
    w.run(Command::Shape { how: Shaping::Lower, from: at([3, -6]), to: at([5, -5]) }).unwrap();
    road(&mut w, [5, 2], [6, 2]);
    w.run(Command::Span { span: Span::Lift, from: at([7, 2]), to: at([11, 2]) }).unwrap();
    let c = copy(&mut w);
    assert_eq!((c.links.clone(), c.digs.clone(), &c.land), (w.links.clone(), w.digs.clone(), &w.land));
    // A lift whose end lost its road cannot be from an honest game.
    let end = usize::from(w.links[0].from);
    w.fields[end].top = Top::Free;
    assert!(save::read(&save::write(&mut w)).is_none());
}
