//! A town with everything in it, to judge how the game looks.

use libanysky::rules::goods::COUNT;
use libanysky::rules::island::{Ground, SIDE};
use libanysky::rules::research::TOPICS;
use libanysky::rules::{Command, Kind, World};

pub fn town() -> World {
    let mut w = World::plain(1);
    let mid = SIDE as f32 / 2.0;
    for (i, f) in w.fields.iter_mut().enumerate() {
        let (x, y) = ((i as i32 % SIDE) as f32 + 0.5 - mid, (i as i32 / SIDE) as f32 + 0.5 - mid);
        let a = y.atan2(x);
        if (x * x + y * y).sqrt() < 18.0 + 1.6 * (a * 3.0).sin() + 1.1 * (a * 7.0 + 1.0).cos() {
            f.ground = Ground::Rock;
        }
    }
    w.crowns = 1_000_000;
    w.stock = [180; COUNT];
    w.known = (1 << TOPICS.len()) - 1;
    w.anywhere = true;
    let m = SIDE / 2;
    let rows = [m - 10, m - 4, m + 2, m + 8];
    for y in rows {
        for x in m - 17..m + 17 {
            let _ = w.run(Command::Road { x, y });
        }
    }
    for y in m - 10..m + 9 {
        for x in [m - 9, m + 9] {
            let _ = w.run(Command::Road { x, y });
        }
    }
    use Kind::*;
    let list = [
        Depot, Condenser, Tank, Tank, Kitchen, House, House, House, Weaver, Smith, Lab, Boiler, Boiler, Press, Sorter, Foundry, GearShop, Turbine, Wind, Solar, DustTrap, GlassWorks,
        TubeShop, CoreShop, Lifter, House, House, Dock, Catcher, Depot, BusYard, Tank, Condenser, Press, House, House, Wind, Boiler, Catcher, House, House, Solar, Wind, Kitchen,
    ];
    for kind in list {
        let [_, h] = kind.spec().size;
        'place: for row in rows {
            for x in m - 17..m + 17 {
                for y in [row - h, row + 1] {
                    if w.run(Command::Build { kind, x, y, turn: if y > row { 2 } else { 0 } }).is_ok() {
                        break 'place;
                    }
                }
            }
        }
    }
    for n in 0..w.buildings.len() {
        if let Some(b) = w.buildings[n].as_mut().filter(|b| b.kind == House) {
            b.level = 1 + (n % 3 == 0) as u8;
            b.people = 10;
        }
    }
    // Lines behind the houses.
    for row in rows {
        for x in m - 16..m + 16 {
            let _ = w.run(Command::Pipe { x, y: row });
            let _ = w.run(Command::Cable { x, y: row });
        }
    }
    for y in m - 10..m + 9 {
        let _ = w.run(Command::Pipe { x: m + 9, y });
        let _ = w.run(Command::Cable { x: m + 9, y });
    }
    railway(&mut w, m);
    w.advance(200_000);
    w.notes.clear();
    w
}

/// The town with places to go to after work, each where most houses are near.
pub fn evening() -> World {
    use Kind::*;
    let mut w = town();
    let m = SIDE / 2;
    let homes: Vec<[i32; 2]> = w.all().filter(|(_, b)| b.kind == House).map(|(_, b)| [b.x, b.y]).collect();
    for kind in [Tavern, Bath, Makerspace, Cinema, Observatory, Boiler, Turbine, Wind] {
        let [_, h] = kind.spec().size;
        let mut spots: Vec<(usize, i32, i32, u8)> = [m - 10, m - 4, m + 2, m + 8].into_iter().flat_map(|row| (m - 19..m + 19).flat_map(move |x| [(x, row - h, 0), (x, row + 1, 2)])).map(|(x, y, turn)| {
            (homes.iter().filter(|a| (a[0] - x).abs().max((a[1] - y).abs()) > 8).count(), x, y, turn)
        }).collect();
        spots.sort();
        w.crowns = 1_000_000;
        w.stock = [500; COUNT];
        if !spots.iter().any(|&(_, x, y, turn)| w.run(Command::Build { kind, x, y, turn }).is_ok()) {
            println!("no room for {kind:?}");
        }
    }
    for y in [m - 10, m - 4, m + 2, m + 8] {
        for x in m - 19..m + 19 {
            for command in [Command::Road { x, y }, Command::Pipe { x, y }, Command::Cable { x, y }] {
                let _ = w.run(command);
            }
        }
    }
    for (n, b) in w.buildings.iter_mut().enumerate().filter_map(|(n, b)| Some((n, b.as_mut()?))) {
        if b.kind == House {
            b.level = 1 + (n % 4) as u8;
            b.people = libanysky::rules::people::beds(b.level);
        }
    }
    for _ in 0..12 {
        w.crowns = 1_000_000;
        w.stock = [500; COUNT];
        w.advance(10_000);
    }
    w.notes.clear();
    w
}

/// The town with machines for punched cards and some rules in them.
pub fn cards() -> World {
    use libanysky::rules::cards::{Card, Sign, What};
    use libanysky::rules::Good;
    let mut w = evening();
    let m = SIDE / 2;
    for kind in [Kind::Puncher, Kind::Reader, Kind::SmallReader] {
        w.crowns = 1_000_000;
        w.stock = [500; COUNT];
        let [_, h] = kind.spec().size;
        let done = [m + 2, m - 4, m + 8, m - 10].into_iter().any(|row| (m - 14..m + 19).any(|x| [(row - h, 0), (row + 1, 2)].into_iter().any(|(y, turn)| w.run(Command::Build { kind, x, y, turn }).is_ok())));
        if !done {
            println!("no room for {kind:?}");
        }
    }
    w.advance(10_000);
    let good = |good, above, level| Sign { what: What::Good(good), above, level };
    let sign = |what, above| Sign { what, above, level: 0 };
    for (deck, when, and, kind, on) in [
        (0, good(Good::Brass, false, 50), None, Kind::GearShop, false),
        (0, good(Good::Food, true, 180), None, Kind::Kitchen, false),
        (0, sign(What::Storm, true), None, Kind::TubeShop, false),
        (1, good(Good::Tube, true, 120), Some(sign(What::Storm, false)), Kind::CoreShop, true),
        (1, sign(What::Night, true), Some(good(Good::Glass, true, 100)), Kind::DustTrap, false),
    ] {
        if let Err(e) = w.run(Command::Punch { deck, n: u8::MAX, card: Card { when, and, kind, on } }) {
            println!("card for {kind:?}: {e:?}");
        }
    }
    w.advance(20_000);
    // Only bare ground, so that there is an old stack to sort.
    let mut isle = libanysky::rules::sites::Isle::default();
    isle.site = libanysky::rules::sites::Site::Spring;
    isle.fields = isle.site.ground(w.seed);
    isle.land = libanysky::rules::land::flat();
    w.isles.push(isle);
    w.notes.clear();
    w
}

/// A round of track in front of the large depot with three stations, a branch
/// and a train.
fn railway(w: &mut World, m: i32) {
    let mut lay = |x: i32, y: i32| {
        w.stock = [180; COUNT];
        let _ = w.run(Command::Rail { x, y });
    };
    for x in m - 15..m + 15 {
        lay(x, m + 6);
        lay(x, m + 11);
    }
    for y in m + 6..m + 12 {
        lay(m - 15, y);
        lay(m + 14, y);
    }
    for x in m + 14..m + 18 {
        lay(x, m + 6);
    }
    use Kind::*;
    let list = [(Station, m - 6, m + 4), (Station, m + 3, m + 9), (Station, m - 12, m + 9), (Tank, m + 4, m + 12), (Condenser, m + 6, m + 12), (Tank, m - 11, m + 12), (Press, m - 9, m + 12), (House, m - 13, m + 12), (House, m + 1, m + 12)];
    for (kind, x, y) in list {
        w.stock = [180; COUNT];
        if let Err(e) = w.run(Command::Build { kind, x, y, turn: 0 }) {
            println!("{kind:?} at {x},{y}: {e:?}");
        }
    }
    w.stock = [180; COUNT];
    let station = w.field(m - 6, m + 4).building - 1;
    if let Err(e) = w.run(Command::Train { station, large: true }) {
        println!("no train: {e:?}");
    }
    w.stock = [180; COUNT];
}

/// All isles with what is special about each, ships between them and rockets.
pub fn sky() -> World {
    use libanysky::rules::lotse::Mode;
    use libanysky::rules::ships::Class;
    use libanysky::rules::sites::Site;
    use libanysky::rules::space::Mission;
    use Kind::*;
    let mut w = town();
    let m = SIDE / 2;
    let rich = |w: &mut World| {
        w.crowns = 1_000_000;
        w.stock = [500; COUNT];
    };
    let place = |w: &mut World, list: &[Kind], rows: &[i32]| {
        for &kind in list {
            rich(w);
            let [_, h] = kind.spec().size;
            let found = rows.iter().any(|row| (m - 20..m + 20).any(|x| [row - h, row + 1].into_iter().any(|y| w.run(Command::Build { kind, x, y, turn: if y > *row { 2 } else { 0 } }).is_ok())));
            if !found {
                println!("no room for {kind:?}");
            }
        }
    };
    let lines = |w: &mut World, rows: &[i32]| {
        for &y in rows {
            for x in m - 20..m + 20 {
                w.crowns = 1_000_000;
                let _ = w.run(Command::Road { x, y });
                let _ = w.run(Command::Pipe { x, y });
                let _ = w.run(Command::Cable { x, y });
            }
        }
        for y in rows[0]..=rows[rows.len() - 1] {
            let _ = w.run(Command::Road { x: m - 5, y });
            let _ = w.run(Command::Pipe { x: m - 5, y });
            let _ = w.run(Command::Cable { x: m - 5, y });
        }
    };
    place(&mut w, &[Yard, Computer, Dock, Drones, Bakery, RadioShop, Paver], &[m - 10, m - 4, m + 2, m + 8]);
    if w.count(Yard) == 0 {
        for y in m - 16..m - 10 {
            for x in m - 8..m + 8 {
                w.fields[libanysky::rules::island::index(x, y)].ground = Ground::Deck;
            }
        }
        place(&mut w, &[Yard, Computer, Drones, Paver], &[m - 10]);
    }
    w.advance(20_000);
    for (site, list) in [
        (Site::Spring, &[WaterWheel, WaterWheel, Pump, TractorYard, Acre, Acre, Acre, Bakery, House, House, Paver][..]),
        (Site::Glass, &[DustTrap, DustTrap, GlassWorks, House, House, Boiler, Turbine]),
        (Site::Storm, &[Wind, Wind, Catcher, Battery, SteamTank, House, Drones]),
        (Site::Growth, &[Greenhouse, Pharmacy, House, Boiler, Turbine, Tank, House]),
        (Site::Archive, &[Salvage, Computer, House, Boiler, Turbine, House]),
        (Site::Launch, &[Pad, HullShop, FuelShop, SuitShop, House, House, House, Boiler, Boiler, Turbine, Turbine, Fusion]),
    ] {
        rich(&mut w);
        if let Err(e) = w.run(Command::Found(site)) {
            println!("{site:?}: {e:?}");
        }
        w.advance(500_000);
        let Some(k) = w.isle_at(site) else { continue };
        w.visit(k);
        let rows = [m - 6, m + 2, m + 8];
        lines(&mut w, &rows);
        place(&mut w, list, &rows);
        w.visit(0);
    }
    rich(&mut w);
    let launch = w.isle_at(Site::Launch).unwrap_or(0);
    for (class, to) in [(Class::Courier, 1), (Class::Freighter, 2), (Class::Liner, launch), (Class::Crane, 1), (Class::Scout, 3)] {
        rich(&mut w);
        if let Err(e) = w.run(Command::Ship { class, to }) {
            println!("{class:?}: {e:?}");
        }
    }
    for (ship, paint, crest) in [(0, 5, 3), (1, 4, 1), (3, 6, 4), (4, 7, 7)] {
        let _ = w.run(Command::Dress { ship, paint, crest });
    }
    w.christen(1, "Eiserne Berta");
    let homes = |w: &mut World| {
        for (n, b) in w.buildings.iter_mut().enumerate().filter_map(|(n, b)| Some((n, b.as_mut()?))) {
            if b.kind == House {
                b.level = 1 + (n % 4) as u8;
                b.people = libanysky::rules::people::beds(b.level);
            }
            if matches!(b.kind, Boiler | TractorYard | Acre) {
                b.has = [900, 900];
            }
        }
    };
    for k in 0..w.isles.len() as u8 {
        w.visit(k);
        homes(&mut w);
        rich(&mut w);
        let _ = w.run(Command::Road { x: 1, y: 1 });
    }
    w.visit(launch);
    w.advance(20_000);
    rich(&mut w);
    if let Err(e) = w.run(Command::Launch(Mission::Station)) {
        println!("station: {e:?}");
    }
    w.advance(310_000);
    if let Some(k) = w.isle_at(Site::Orbit) {
        w.visit(k);
        let rows = [m - 6, m + 2];
        lines(&mut w, &rows);
        place(&mut w, &[Solar, Solar, Radiator, Radiator, SynthHall, CrystalOven, Computer, Battery], &rows);
    }
    w.visit(0);
    for task in 0..3 {
        let _ = w.run(Command::Allow { task, mode: Mode::Ask });
    }
    rich(&mut w);
    w.advance(60_000);
    w.notes.clear();
    w
}

/// A long slope with all that can climb it: roads, belts, a train and pipes.
pub fn slope() -> World {
    use libanysky::rules::land::BASE;
    let mut w = World::plain(1);
    (w.crowns, w.stock, w.known, w.anywhere) = (1_000_000, [180; COUNT], (1 << TOPICS.len()) - 1, true);
    let m = SIDE / 2;
    let row = SIDE + 1;
    for i in 0..(SIDE * SIDE) as usize {
        let (x, y) = (i as i32 % SIDE, i as i32 / SIDE);
        if (m - 14..m + 18).contains(&x) && (m - 9..m + 12).contains(&y) {
            w.fields[i].ground = Ground::Rock;
        }
    }
    // A step in every fourth column, and a wall behind the last one.
    for y in 0..row {
        for x in 0..row {
            let up = [m + 5, m + 8, m + 11].iter().filter(|s| x >= **s).count() as u8;
            w.land[(y * row + x) as usize] = BASE + up + if y < m - 5 && x >= m + 11 { 3 } else { 0 };
        }
    }
    for x in m - 12..m + 16 {
        w.run(Command::Rail { x, y: m + 7 }).unwrap();
        let _ = w.run(Command::Road { x, y: m + 2 });
        let _ = w.run(Command::Belt { x, y: m + 5, to: 0 });
        let _ = w.run(Command::Pipe { x, y: m + 2 });
        let _ = w.run(Command::Cable { x, y: m + 2 });
    }
    use Kind::*;
    for (kind, x, y) in [(Station, m - 9, m + 8), (Station, m + 11, m + 8), (Depot, m - 7, m + 10), (House, m + 4, m), (House, m + 7, m), (Wind, m + 12, m), (Boiler, m + 6, m + 3), (Tank, m + 9, m + 3), (Condenser, m + 11, m + 10), (Press, m + 9, m)] {
        w.stock = [180; COUNT];
        if let Err(e) = w.run(Command::Build { kind, x, y, turn: 0 }) {
            println!("{kind:?} at {x},{y}: {e:?}");
        }
    }
    w.stock = [180; COUNT];
    let station = w.field(m - 9, m + 8).building - 1;
    if let Err(e) = w.run(Command::Train { station, large: true }) {
        println!("no train: {e:?}");
    }
    w.advance(100_000);
    w.notes.clear();
    w
}

/// Everything that shapes and opens up the ground, side by side: a plateau
/// with a lift, a gorge with a viaduct, a hill with a tunnel, a stream with a
/// weir and a screw, and the three machines at work.
pub fn works() -> World {
    use libanysky::rules::earth::Shaping;
    use libanysky::rules::land::BASE;
    use libanysky::rules::links::Span;
    let mut w = World::plain(1);
    (w.crowns, w.known, w.anywhere) = (1_000_000, (1 << TOPICS.len()) - 1, true);
    let m = SIDE / 2;
    let row = SIDE + 1;
    for y in m - 17..m + 14 {
        for x in m - 20..m + 20 {
            w.fields[(y * SIDE + x) as usize].ground = Ground::Rock;
        }
    }
    let height = |x: i32, y: i32| -> i32 {
        if y <= -6 {
            // Plateau on the right, a hill in the middle, a gorge on the left.
            if x >= 9 { return 6; }
            if (-3..=7).contains(&x) { return (x + 3).min(7 - x).min(4); }
            return if (-15..=-9).contains(&x) { -3 } else { 0 };
        }
        if x >= 9 && y <= -3 { return (6 + (-6 - y) * 2).max(0); }
        if y >= 8 { return 0; }
        if x >= 8 && y < 4 { 1 } else { 0 }
    };
    for y in 0..row {
        for x in 0..row {
            w.land[(y * row + x) as usize] = (i32::from(BASE) + height(x - m, y - m)) as u8;
        }
    }
    for y in m - 2..m + 14 {
        let f = &mut w.fields[(y * SIDE + m + 13) as usize];
        (f.ground, f.level) = (Ground::Water, BASE + u8::from(y < m + 4));
    }
    let mut run = |c: Command| {
        w.stock = [190; COUNT];
        if let Err(e) = w.run(c) {
            println!("{c:?}: {e:?}");
        }
    };
    // One road along all of it, joined by the links.
    for x in (m - 19..=m - 17).chain(m - 8..=m - 4).chain([m + 7]).chain(m + 14..m + 19) {
        run(Command::Road { x, y: m - 9 });
    }
    for y in m - 8..m + 2 {
        run(Command::Road { x: m - 5, y });
    }
    for x in m - 12..m - 5 {
        run(Command::Road { x, y: m + 2 });
    }
    let line = |a: i32, b: i32| ([m + a, m - 9], [m + b, m - 9]);
    for (span, (from, to)) in [(Span::Viaduct, line(-17, -8)), (Span::Lift, line(7, 14))] {
        run(Command::Span { span, from, to });
    }
    use Kind::*;
    for (kind, x, y) in [(Miller, -7, 3), (Digger, -10, 0), (Dredger, 3, 3), (Boiler, -10, 3), (House, -19, -8), (House, -19, -11), (House, 15, -8), (House, 15, -11), (Kitchen, 17, -8), (House, -8, -8), (Screw, 11, 3), (Weir, 11, -1), (Battery, 6, 0)] {
        run(Command::Build { kind, x: m + x, y: m + y, turn: 0 });
    }
    for x in m - 12..m {
        run(Command::Pipe { x, y: m + 5 });
    }
    for x in m + 1..m + 11 {
        run(Command::Cable { x, y: m + 2 });
    }
    let homes = |w: &mut World| {
        for (i, b) in w.buildings.iter_mut().flatten().filter(|b| b.kind == House).enumerate() {
            (b.level, b.people) = (1 + (i % 2) as u8, 14);
        }
        w.stock = [190; COUNT];
    };
    let (from, to) = line(-4, 7);
    run(Command::Span { span: Span::Tunnel, from, to });
    for _ in 0..400 {
        homes(&mut w);
        w.advance(3000);
        if w.links.len() == 3 && w.storm == 0 && libanysky::view::light::Light::now(&w, false).night < 0.05 {
            break;
        }
    }
    let mut run = |c: Command| {
        w.stock = [190; COUNT];
        if let Err(e) = w.run(c) {
            println!("{c:?}: {e:?}");
        }
    };
    run(Command::Shape { how: Shaping::Raise, from: [m - 18, m + 3], to: [m - 14, m + 7] });
    run(Command::Shape { how: Shaping::Lower, from: [m - 18, m - 4], to: [m - 13, m] });
    run(Command::Canal { from: [m + 13, m + 9], to: [m + 5, m + 13] });
    run(Command::Shape { how: Shaping::Level, from: [m + 7, m - 5], to: [m + 11, m - 3] });
    for _ in 0..10 {
        homes(&mut w);
        w.advance(2000);
    }
    w.notes.clear();
    w
}
