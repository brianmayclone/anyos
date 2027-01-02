//! Veins below the ground, the pump that lifts them and who drinks from it.

use libanysky::rules::goods::{self, Good};
use libanysky::rules::island::{index, place, Ground};
use libanysky::rules::research::TOPICS;
use libanysky::rules::sites::{Site, ALL};
use libanysky::rules::springs::{area_of, Pull, Vein, FEE, WALK};
use libanysky::rules::{save, Command, Kind, Refused, World};

const MINUTE: u64 = 60_000;

/// An empty isle of rock, 40 fields wide, where everything is known.
fn island() -> World {
    let mut w = World::plain(7);
    w.known = (1 << TOPICS.len()) - 1;
    w.crowns = 1_000_000;
    w.stock = [500; goods::COUNT];
    w.anywhere = true;
    for y in 1..30 {
        for x in 1..40 {
            w.fields[index(x, y)].ground = Ground::Rock;
        }
    }
    w.springs.veins = vec![Vein { at: index(20, 15) as u16, gives: 60, found: true }];
    w
}
fn build(w: &mut World, kind: Kind, x: i32, y: i32) -> u16 {
    w.run(Command::Build { kind, x, y, turn: 0 }).unwrap_or_else(|e| panic!("{kind:?}: {e:?}"));
    w.field(x, y).building - 1
}
/// The machines and a pump over the vein whose bed runs east to the rim.
fn bored() -> (World, u16) {
    let mut w = island();
    build(&mut w, Kind::Digger, 2, 2);
    build(&mut w, Kind::Dredger, 8, 2);
    w.run(Command::Bore { x: 19, y: 14, to: [39, 15] }).unwrap();
    let pump = w.field(19, 14).building - 1;
    (w, pump)
}
/// The same with steam, after the work is done.
fn running() -> (World, u16, u16) {
    let (mut w, pump) = bored();
    let boiler = build(&mut w, Kind::Boiler, 17, 11);
    for x in 0..6 {
        build(&mut w, Kind::House, 2 + 3 * x, 25);
    }
    pipes(&mut w, true);
    feed(&mut w, boiler);
    for _ in 0..120 {
        feed(&mut w, boiler);
        w.advance(MINUTE / 4);
    }
    (w, pump, boiler)
}
/// The steam from the boiler to the pump, on or off.
fn pipes(w: &mut World, lay: bool) {
    for x in 17..23 {
        w.run(if lay { Command::Pipe { x, y: 13 } } else { Command::Clear { x, y: 13 } }).unwrap();
    }
}
fn feed(w: &mut World, boiler: u16) {
    w.buildings[boiler as usize].as_mut().unwrap().has = [30, 30, 0];
    for b in w.buildings.iter_mut().flatten().filter(|b| b.kind == Kind::House) {
        b.people = 8;
    }
    for b in w.buildings.iter_mut().flatten().filter(|b| matches!(b.kind, Kind::Digger | Kind::Dredger)) {
        b.has = [20, 20, 0];
    }
}
fn remove(w: &mut World, n: u16) {
    let (x, y) = w.building(n).map(|b| (b.x, b.y)).unwrap();
    w.run(Command::Clear { x, y }).unwrap();
}
fn stream(w: &World) -> Vec<usize> {
    (0..w.fields.len()).filter(|i| w.pumped(*i) && w.fields[*i].ground == Ground::Water).collect()
}

#[test]
fn every_isle_has_veins_and_a_bed_leads_away_from_them() {
    let sites = ALL.into_iter().filter(|s| *s != Site::Orbit);
    let thin: Vec<String> = std::thread::scope(|scope| {
        let parts: Vec<_> = sites.map(|site| scope.spawn(move || (1..=100).filter_map(|seed| check(site, seed)).collect::<Vec<_>>())).collect();
        parts.into_iter().flat_map(|p| p.join().unwrap()).collect()
    });
    assert!(thin.is_empty(), "{}: {thin:#?}", thin.len());
}
#[test]
fn the_first_vein_is_found_after_five_searches_at_most_on_average() {
    let mut needed: Vec<usize> = Vec::new();
    for site in ALL.into_iter().filter(|s| *s != Site::Orbit) {
        for seed in 1..=100 {
            let mut w = World::wild(site, seed);
            w.known = (1 << TOPICS.len()) - 1;
            w.crowns = 1_000_000;
            needed.push(search(&mut w));
        }
    }
    needed.sort_unstable();
    let mean = needed.iter().sum::<usize>() as f32 / needed.len() as f32;
    println!("mean {mean:.1}, median {}, 99 of 100 within {}, worst {}", needed[needed.len() / 2], needed[needed.len() * 99 / 100], needed[needed.len() - 1]);
    assert!(mean <= 5.0, "{mean}");
}
/// Searches until the rod strikes, by somebody who starts in the middle and
/// goes wherever it points.
fn search(w: &mut World) -> usize {
    let mut last: Option<([i32; 2], [i32; 2])> = None;
    for n in 1..=64 {
        let free = (0..64).map(|a| [a % 8, a / 8]).filter(|[x, y]| (0..64).any(|i| w.can_dowse(x * 8 + i % 8, y * 8 + i / 8).is_ok()));
        let rank = |[x, y]: [i32; 2]| match last {
            Some(([a, b], [p, q])) => (x - a - p).abs() + (y - b - q).abs(),
            None => (2 * x - 7).abs() + (2 * y - 7).abs(),
        };
        let [x, y] = free.min_by_key(|a| rank(*a)).expect("nothing left to search");
        w.run(Command::Dowse { x: x * 8, y: y * 8 }).unwrap();
        w.advance(WALK);
        match area_of(x * 8, y * 8).map(|a| w.springs.searched[&a]) {
            Some(Pull::Strong) => return n,
            Some(Pull::Weak(way)) => last = Some(([x, y], way.map(i32::from))),
            _ => {}
        }
    }
    panic!("no vein at all");
}

/// Whether an isle lacks veins that a stream could come from.
fn check(site: Site, seed: u32) -> Option<String> {
    let w = World::wild(site, seed);
    let ends: Vec<[i32; 2]> = (0..w.fields.len()).map(place).filter(|[x, y]| w.field(*x, *y).ground == Ground::Rock && (0..4).any(|s| { let [a, b] = World::neighbour(*x, *y, s); w.field(a, b).ground == Ground::Sky })).collect();
    let led = w.springs.veins.iter().filter(|v| { let [x, y] = place(usize::from(v.at)); ends.iter().any(|to| w.bed_from_pump(x - 1, y - 1, *to).is_ok()) }).count();
    (led < 3).then(|| format!("{site:?} {seed}: {} veins, {led} with a bed", w.springs.veins.len()))
}

#[test]
fn the_rod_finds_a_vein_or_shows_the_way() {
    let mut w = island();
    w.springs.veins[0].found = false;
    // Two areas to the west there is nothing, one area beside it the rod twitches.
    let before = w.crowns;
    w.run(Command::Dowse { x: 2, y: 12 }).unwrap();
    assert_eq!(before - w.crowns, FEE);
    assert_eq!(w.run(Command::Dowse { x: 10, y: 12 }), Err(Refused::Dowser));
    w.advance(WALK + 1);
    assert_eq!(w.springs.searched[&area_of(2, 12).unwrap()], Pull::Still);
    w.run(Command::Dowse { x: 10, y: 12 }).unwrap();
    // It goes on after loading.
    let mut w = save::read(&save::write(&mut w)).unwrap();
    w.advance(WALK + 1);
    assert_eq!(w.springs.searched[&area_of(10, 12).unwrap()], Pull::Weak([1, 0]));
    assert!(!w.springs.veins[0].found);
    w.run(Command::Dowse { x: 17, y: 9 }).unwrap();
    w.advance(WALK + 1);
    assert_eq!(w.springs.searched[&area_of(20, 15).unwrap()], Pull::Strong);
    assert!(w.springs.veins[0].found);
    assert_eq!(w.run(Command::Dowse { x: 20, y: 15 }), Err(Refused::Searched));
}

#[test]
fn a_pump_stands_only_on_a_vein_that_was_found() {
    let mut w = island();
    w.anywhere = false;
    for y in 10..20 { for x in 15..25 { w.run(Command::Road { x, y }).ok(); w.run(Command::Clear { x, y }).ok(); } }
    w.springs.veins[0].found = false;
    assert_eq!(w.can_build(Kind::BeamPump, 19, 14, 0), Err(Refused::NoVein));
    w.springs.veins[0].found = true;
    assert_ne!(w.can_build(Kind::BeamPump, 19, 14, 0), Err(Refused::NoVein));
    assert_eq!(w.can_build(Kind::BeamPump, 18, 14, 0), Err(Refused::NoVein));
}

#[test]
fn drilling_and_digging_take_their_time_and_then_the_water_runs() {
    let (w, pump, _) = running();
    assert!(w.digs.is_empty(), "{:?}", w.digs);
    let b = w.building(pump).unwrap();
    assert!(w.drilled(b));
    assert_eq!(w.streams(b), 60);
    let bed = stream(&w);
    assert!(bed.len() >= 17, "{}", bed.len());
    assert!(bed.iter().all(|i| !w.runs_dry(*i)));
}

#[test]
fn without_steam_the_bed_runs_dry_and_stays_dry_after_loading() {
    let (mut w, pump, boiler) = running();
    pipes(&mut w, false);
    w.advance(MINUTE);
    assert!(stream(&w).iter().all(|i| w.runs_dry(*i)));
    let again = save::read(&save::write(&mut w)).unwrap();
    assert!(stream(&again).iter().all(|i| again.runs_dry(*i)) && !stream(&again).is_empty());
    // Back with the steam, gone for good with the pump.
    pipes(&mut w, true);
    feed(&mut w, boiler);
    w.advance(MINUTE);
    feed(&mut w, boiler);
    assert!(stream(&w).iter().all(|i| !w.runs_dry(*i)));
    remove(&mut w, pump);
    let again = save::read(&save::write(&mut w)).unwrap();
    for w in [&w, &again] {
        assert!(!stream(w).is_empty() && stream(w).iter().all(|i| w.runs_dry(*i)));
    }
}

#[test]
fn calling_off_the_drill_gives_the_pump_back() {
    let (mut w, pump) = bored();
    let n = w.digs.iter().position(|d| d.task.name() == "Quelle bohren").unwrap();
    w.run(Command::DropDig(n as u8)).unwrap();
    assert!(w.building(pump).is_none());
    assert_eq!(w.stock, { let (mut o, p) = bored(); remove(&mut o, p); o.stock });
}

#[test]
fn fields_by_the_water_need_no_carts_as_long_as_it_lasts() {
    let (mut w, pump, _) = running();
    let i = stream(&w)[4];
    let [_, y] = place(i);
    let mut acres = Vec::new();
    for k in 0..3 {
        acres.push(build(&mut w, Kind::Acre, 23 + k * 4, y + 1));
    }
    w.advance(1000);
    for n in &acres {
        assert!(w.irrigated(*n), "{n}");
        assert_eq!(w.asks(*n, Good::Water), 0);
    }
    let (drinkers, rest) = w.drinkers(pump);
    assert_eq!((drinkers.len(), rest), (3, 30));
    // A pumping station takes 30 a minute, a second one finds nothing left.
    let first = build(&mut w, Kind::Pump, 24, y - w_size(Kind::Pump));
    let second = build(&mut w, Kind::Pump, 30, y - w_size(Kind::Pump));
    w.advance(1000);
    assert_eq!(w.granted(first), 1000);
    assert!(w.granted(second) < 1000);
    let sum: u32 = [(&acres[..], 10u32), (&[first, second][..], 30)].iter().map(|(l, n)| l.iter().map(|b| n * u32::from(w.granted(*b)) / 1000).sum::<u32>()).sum();
    assert!((59..=60).contains(&sum), "{sum}");
    pipes(&mut w, false);
    w.advance(MINUTE);
    assert!(acres.iter().all(|n| !w.irrigated(*n) && w.asks(*n, Good::Water) > 0));
}
fn w_size(kind: Kind) -> i32 {
    kind.size(0)[1]
}

#[test]
fn a_pump_never_drives_more_than_it_eats() {
    // Pump, water wheels, an electric boiler and nothing else: no such thing as a free ride.
    let (mut w, pump, boiler) = running();
    let [_, y] = place(stream(&w)[4]);
    let wheels: Vec<u16> = (0..4).map(|k| build(&mut w, Kind::WaterWheel, 23 + 4 * k, y + 1)).collect();
    for x in 22..40 {
        let _ = w.run(Command::Cable { x, y: y + 1 + w_size(Kind::WaterWheel) });
    }
    w.advance(MINUTE);
    let sum: i32 = w.net_of(wheels[0], true).unwrap().supply;
    assert!(sum <= 10, "{sum} kW out of 30 kW of steam");
    remove(&mut w, boiler);
    w.advance(10 * MINUTE);
    assert_eq!(w.streams(w.building(pump).unwrap()), 0);
    assert_eq!(w.net_of(wheels[0], true).unwrap().supply, 0);
}

#[test]
fn eight_hours_are_the_same_at_once_in_parts_and_with_loading() {
    let (mut w, _, _) = running();
    let start = save::write(&mut w);
    let run = |parts: u64, load: bool| {
        let mut w = save::read(&start).unwrap();
        for _ in 0..parts {
            w.advance(480 * MINUTE / parts);
            if load {
                w = save::read(&save::write(&mut w)).unwrap();
            }
        }
        save::write(&mut w)
    };
    let whole = run(1, false);
    assert!(whole == run(96, false), "in parts");
    assert!(whole == run(24, true), "with loading");
}
