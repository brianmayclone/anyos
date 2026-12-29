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
    w.advance(200_000);
    w.notes.clear();
    w
}
