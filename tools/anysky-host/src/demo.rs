//! A town with everything in it, to judge how the game looks.

use libanysky::rules::goods::COUNT;
use libanysky::rules::island::{Ground, SIDE};
use libanysky::rules::research::TOPICS;
use libanysky::rules::{Command, Kind, World};

pub fn town() -> World {
    let mut w = World::new(1);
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
        TubeShop, CoreShop, Lifter, House, House, Dock, Catcher, Depot, Tank, Condenser, Press, House, House, Wind, Boiler, Catcher, House, House, Solar, Wind, Kitchen,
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
