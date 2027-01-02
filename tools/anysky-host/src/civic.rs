//! A small town with everything that looks after its people, to judge how
//! doctors, ambulances, patrols and thieves look.

use libanysky::rules::goods::{Good, COUNT};
use libanysky::rules::island::{index, Ground, SIDE};
use libanysky::rules::people::beds;
use libanysky::rules::research::TOPICS;
use libanysky::rules::{Command, Kind, World};

const M: i32 = SIDE / 2;

pub fn town() -> World {
    let mut w = World::plain(1);
    w.known = (1 << TOPICS.len()) - 1;
    (w.anywhere, w.crowns, w.stock) = (true, 1_000_000, [300; COUNT]);
    for y in M - 16..M + 17 {
        for x in M - 20..M + 21 {
            if (x - M).pow(2) + (y - M).pow(2) * 3 / 2 < 400 { w.fields[index(x, y)].ground = Ground::Rock; }
        }
    }
    for y in [M - 8, M + 2, M + 10] { for x in M - 14..M + 15 { let _ = w.run(Command::Road { x, y }); } }
    for x in [M - 14, M + 6, M + 14] { for y in M - 8..M + 11 { let _ = w.run(Command::Road { x, y }); } }
    use Kind::*;
    let mut put = |list: &[Kind], row: i32, from: i32| {
        let mut x = from;
        for kind in list {
            let [wide, _] = kind.spec().size;
            (w.crowns, w.stock) = (1_000_000, [300; COUNT]);
            while x < M + 18 {
                x += 1;
                if w.run(Command::Build { kind: *kind, x: x - 1, y: row, turn: 0 }).is_ok() { break; }
            }
            x += wide - 1;
        }
    };
    put(&[House, House, House, Practice, House, House, Bath], M - 10, M - 13);
    put(&[Hospital, House, House, House], M - 1, M - 13);
    put(&[House, House, Ambulance, House, Council], M + 8, M - 13);
    put(&[House], M - 10, M + 7);
    put(&[Depot], M - 11, M + 10);
    for n in 0..w.buildings.len() {
        if let Some(b) = w.buildings[n].as_mut().filter(|b| b.kind == House) {
            b.level = 2 + (n % 4 == 0) as u8 + (n % 7 == 0) as u8;
            b.people = beds(b.level);
        }
    }
    for _ in 0..8 {
        w.stock = [300; COUNT];
        w.advance(30_000);
    }
    w.notes.clear();
    w
}

/// So many houses fall sick with the next minute, those with the lowest numbers last.
pub fn sicken(w: &mut World, count: usize) {
    let water = core::mem::replace(&mut w.stock[Good::Water as usize], 0);
    w.advance(60_000 - w.now % 60_000);
    w.health.strain.clear();
    let homes: Vec<u16> = w.all().filter(|(_, b)| b.kind == Kind::House && b.people > 0).map(|(n, _)| n).collect();
    homes.iter().rev().take(count).for_each(|n| { w.health.strain.insert(*n, 5); });
    w.advance(60_000);
    w.stock[Good::Water as usize] = water;
}
