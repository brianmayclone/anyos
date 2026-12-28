//! Chambers below old towers, chests and charts, without a window.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libforger/src/tokamak.rs"]
mod tokamak;
#[path = "../../libs/libforger/src/reactor.rs"]
mod reactor;
#[path = "../../libs/libforger/src/research.rs"]
mod research;
#[path = "../../libs/libforger/src/diving.rs"]
mod diving;
#[path = "../../libs/libforger/src/survival.rs"]
mod survival;
#[path = "../../libs/libforger/src/lab.rs"]
mod lab;
#[path = "../../libs/libforger/src/archery.rs"]
mod archery;
#[path = "../../libs/libforger/src/angling.rs"]
mod angling;
#[path = "../../libs/libforger/src/fire.rs"]
mod fire;
#[path = "../../libs/libforger/src/hearth.rs"]
mod hearth;
#[path = "../../libs/libforger/src/block.rs"]
mod block;
#[path = "../../libs/libforger/src/circuit.rs"]
mod circuit;
#[path = "../../libs/libforger/src/inventory.rs"]
mod inventory;
#[path = "../../libs/libforger/src/life.rs"]
mod life;
#[path = "../../libs/libforger/src/land.rs"]
mod land;
#[path = "../../libs/libforger/src/math.rs"]
mod math;
#[path = "../../libs/libforger/src/noise.rs"]
mod noise;
#[path = "../../libs/libforger/src/plants.rs"]
mod plants;
#[path = "../../libs/libforger/src/physics.rs"]
mod physics;
#[path = "../../libs/libforger/src/machines.rs"]
mod machines;
#[path = "../../libs/libforger/src/sim.rs"]
mod sim;
#[path = "../../libs/libforger/src/weather.rs"]
mod weather;
#[path = "../../libs/libforger/src/relief.rs"]
mod relief;
#[path = "../../libs/libforger/src/world.rs"]
mod world;

use land::{hoard, Kind, Site};
use physics::Cell;
use sim::Sim;
use world::World;

/// Old places around the start of a world.
fn places(w: &World, kind: Kind) -> Vec<Site> {
    let all = (-14..=14).flat_map(|z| (-14..=14).map(move |x| (x * 192, z * 192)));
    all.filter_map(|(x, z)| w.site(x, z)).filter(|s| s.kind == kind).collect()
}

fn chests(w: &World, [x, h, z]: Cell) -> Vec<Cell> {
    let all = (-20..=20).flat_map(|dx| (-24..=20).flat_map(move |dz| (-14..=14).map(move |dy| [x + dx, h + dy, z + dz])));
    all.filter(|c| block::item(w.get_block(c[0], c[1], c[2])) == block::CHEST).collect()
}

/// Cells somebody reaches on foot: a step up or down, two blocks of room.
fn walk(w: &World, from: Cell, far: i32) -> std::collections::BTreeSet<Cell> {
    let free = |[x, y, z]: Cell| !w.is_solid(x, y, z) && !w.is_solid(x, y + 1, z) && w.is_solid(x, y - 1, z);
    let (mut seen, mut next) = (std::collections::BTreeSet::from([from]), vec![from]);
    while let Some([x, y, z]) = next.pop() {
        for (dx, dy, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)].into_iter().flat_map(|(a, b)| [-1, 0, 1].map(|d| (a, d, b))) {
            let to = [x + dx, y + dy, z + dz];
            // Room for the head on the way up and down.
            let head = if dy > 0 { [x, y + 2, z] } else { [to[0], y + 1, to[2]] };
            let near = (to[0] - from[0]).abs() < far && (to[2] - from[2]).abs() < far;
            if near && free(to) && !w.is_solid(head[0], head[1], head[2]) && seen.insert(to) {
                next.push(to);
            }
        }
    }
    seen
}

#[test]
fn stairs_lead_from_the_gate_to_the_chest() {
    let mut looked = 0;
    for seed in [3, 42, 164] {
        let mut w = World::with_land(seed, 3);
        for site in places(&w, Kind::Tower).into_iter().take(5) {
            let [x, h, z] = site.pos;
            w.ensure_chunks_around(x, z, 3);
            let way = walk(&w, [x, h + 1, z + 3], 30);
            let all = chests(&w, site.pos);
            assert_eq!(all.len(), 2, "chests of the tower at {:?}", site.pos);
            let near = |c: &Cell| way.iter().any(|p| (p[0] - c[0]).abs() + (p[2] - c[2]).abs() == 1 && (p[1] - c[1]).abs() <= 1);
            let open: Vec<bool> = all.iter().map(near).collect();
            assert_eq!(open.iter().filter(|o| **o).count(), 1, "one is hidden: {open:?} at {:?}", site.pos);
            // Behind the wall of bricks there is the other one.
            for y in 1..=2 {
                w.set_block(x - 5, h - 10 + y, z - 15, block::AIR);
            }
            let way = walk(&w, [x, h + 1, z + 3], 30);
            assert!(all.iter().all(|c| way.iter().any(|p| (p[0] - c[0]).abs() + (p[2] - c[2]).abs() == 1)), "{:?}", site.pos);
            // Ponds outside do not count.
            assert!(!way.iter().filter(|p| (h - 9..h - 4).contains(&p[1]) && (p[0] - x).abs() <= 4 && (p[2] - z + 15).abs() <= 4).any(|p| w.get_block(p[0], p[1], p[2]) == block::WATER));
            looked += 1;
        }
    }
    assert!(looked >= 9, "{looked}");
}

#[test]
fn temples_have_one_and_older_land_has_none() {
    let mut seen = 0;
    for seed in [3, 42, 164, 77_777] {
        let mut w = World::with_land(seed, 3);
        for site in places(&w, Kind::Temple).into_iter().take(2) {
            w.ensure_chunks_around(site.pos[0], site.pos[2], 2);
            assert_eq!(chests(&w, site.pos).len(), 1);
            seen += 1;
        }
        let mut old = World::with_land(seed, 2);
        for site in places(&old, Kind::Tower).into_iter().take(2) {
            old.ensure_chunks_around(site.pos[0], site.pos[2], 3);
            assert!(chests(&old, site.pos).is_empty());
        }
    }
    assert!(seen > 0, "no temple");
}

#[test]
fn a_chest_gives_once_and_cannot_be_broken_before() {
    let mut w = World::with_land(42, 3);
    let site = places(&w, Kind::Tower)[0];
    w.ensure_chunks_around(site.pos[0], site.pos[2], 3);
    let at = chests(&w, site.pos)[0];
    let mut sim = Sim::new(w);
    let id = sim.world.get_block(at[0], at[1], at[2]);
    assert!(block::known(id) && !block::is_breakable(id));
    sim.dig(at, [0.0; 3]);
    let found = sim.open_chest(1, at).expect("closed");
    assert!(!found.goods.is_empty() && found.goods.len() <= 5);
    assert!(found.goods.iter().all(|g| block::is_collectible(g.0) && g.1 > 0));
    assert_eq!(sim.open_chest(2, at), None);
    let open = sim.world.get_block(at[0], at[1], at[2]);
    assert!(block::set(open).unwrap().open && block::is_breakable(open) && !block::yields(open));
    assert_eq!(sim.world.modifications.get(&(at[0], at[1], at[2])), Some(&open), "kept with the world");
}

#[test]
fn charts_lead_to_new_places_and_count_once() {
    let w = World::with_land(42, 3);
    let from = [w.start.0, 70, w.start.1];
    let mut sim = Sim::new(w);
    let all: Vec<_> = (0..8).filter_map(|n| sim.show_way(1, from, n * 13)).collect();
    assert!(all.len() >= 6, "{}", all.len());
    for (i, c) in all.iter().enumerate() {
        assert!(!all[..i].iter().any(|o| o.at == c.at), "twice");
        assert!(sim.world.site(c.at[0], c.at[2]).is_some_and(|s| s.pos == c.at && s.kind == c.kind && s.kind != Kind::Village));
    }
    let first = all[0].at;
    assert_eq!(sim.arrive(1, [first[0] + 60, 80, first[2]]), None);
    assert_eq!(sim.arrive(2, first), None, "charts of somebody else");
    assert!(sim.arrive(1, [first[0] + 5, 80, first[2] - 5]).is_some_and(|c| c.at == first));
    assert_eq!(sim.arrive(1, first), None);
    (0..200).for_each(|n| {
        sim.show_way(1, from, n);
    });
    assert!(sim.charts[&1].len() <= hoard::MOST);
}
