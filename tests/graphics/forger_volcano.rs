//! Lakes of lava and volcanoes as the land has them.
//! Run: sh tests/graphics/forger_host.sh
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libforger/src/block.rs"]
mod block;
#[path = "../../libs/libforger/src/land.rs"]
mod land;
#[path = "../../libs/libforger/src/math.rs"]
mod math;
#[path = "../../libs/libforger/src/noise.rs"]
mod noise;
#[path = "../../libs/libforger/src/physics.rs"]
mod physics;
#[path = "../../libs/libforger/src/relief.rs"]
mod relief;
#[path = "../../libs/libforger/src/world.rs"]
mod world;

use block::{AIR, BASALT, LAVA, WATER};
use land::volcano::{self, Volcano, WIDE};
use land::Origin;
use world::{World, SEA_LEVEL};

const SEEDS: [u32; 6] = [1, 42, 164, 2024, 77_777, 0xDEAD_BEEF];

fn all(o: Origin, r: i32) -> Vec<Volcano> {
    (-r..r).flat_map(|z| (-r..r).filter_map(move |x| volcano::near(o, x * WIDE, z * WIDE))).collect()
}

#[test]
fn there_are_volcanoes_in_reach_but_not_at_the_start() {
    for seed in SEEDS {
        let o = Origin::from(seed);
        let w = World::with_land(seed, o.land);
        let all = all(o, 6);
        let near = all.iter().map(|v| v.far(w.start.0, w.start.1) as i32).min().unwrap_or(i32::MAX);
        println!("{seed}: {} of 144 squares, the nearest {near} blocks from the start", all.len());
        assert!(all.len() > 25 && (200..3000).contains(&near));
    }
}

#[test]
fn older_lands_and_the_campaign_have_none() {
    for land in 0..volcano::SINCE {
        assert!(all(Origin { seed: 42, land }, 4).is_empty());
        let mut w = World::with_land(42, land);
        let (x, z) = w.start;
        w.ensure_chunks_around(x, z, 4);
        for i in 0..96 * 96 * 20 {
            assert_ne!(w.get_block(x - 48 + i % 96, i / 9216, z - 48 + i / 96 % 96), LAVA);
        }
    }
}

#[test]
fn neither_rails_nor_houses_meet_a_volcano() {
    for seed in SEEDS {
        let o = Origin::from(seed);
        let w = World::with_land(seed, o.land);
        for v in all(o, 4) {
            for i in 0..41 * 41 {
                let (x, z) = (v.pos[0] + (i % 41 - 20) * 5, v.pos[2] + (i / 41 - 20) * 5);
                assert!(w.lines.bed(x, z).is_none());
                assert!(w.site(x, z).is_none_or(|s| s.reach(x, z) <= 0.0 || v.far(x, z) > volcano::FOOT as f32), "{seed} {v:?}");
            }
        }
    }
}

/// Lava in the crater is held on all sides, and the vent is no open shaft.
#[test]
fn a_volcano_is_tight() {
    for seed in SEEDS {
        let o = Origin::from(seed);
        for v in all(o, 3).into_iter().take(3) {
            let mut w = World::with_land(seed, o.land);
            let [x0, y0, z0] = v.pos;
            w.ensure_chunks_around(x0, z0, 8);
            let (mut lava, mut top, mut steps) = (0, 0, 0);
            for (x, z) in (-100..100).flat_map(|x| (-100..100).map(move |z| (x0 + x, z0 + z))) {
                let far = v.far(x, z);
                if far < volcano::FOOT as f32 - 2.0 {
                    top = top.max(w.height(x, z));
                    let up = (w.height(x, z) - w.height(x + 1, z)).abs();
                    steps += (up > 2 && far > 18.0) as i32;
                }
                for y in 1..=v.edge() + 4 {
                    if w.get_block(x, y, z) != LAVA {
                        continue;
                    }
                    lava += (far < 20.0) as i32;
                    for [dx, dy, dz] in [[1, 0, 0], [-1, 0, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]] {
                        let id = w.get_block(x + dx, y + dy, z + dz);
                        assert!(id != AIR && id != WATER, "{seed} {v:?} leaks at {x} {y} {z}: {id}");
                    }
                }
            }
            println!("{seed}: {v:?} lava {lava}, highest {top}, cliffs {steps}, brim {} edge {}", v.brim(), v.edge());
            assert!(lava > 2000 && (v.edge() - 2..=v.edge() + 3).contains(&top) && steps < 400);
            assert_eq!(w.get_block(x0, v.rests(), z0), LAVA);
            assert_eq!(w.get_block(x0, v.rests() + 1, z0), AIR);
            assert!(w.get_block(x0, y0 - 20, z0) == LAVA);
            // The edge is higher than the brim but for the gap.
            for i in 0..720 {
                let (s, c) = (i as f32 * 0.00873).sin_cos();
                let (x, z) = ((x0 as f32 + s * 10.5).round() as i32, (z0 as f32 + c * 10.5).round() as i32);
                assert_eq!(w.height(x, z) < v.brim(), v.gully(x, z, 16).is_some(), "{seed} {x} {z}: {} {}", w.height(x, z), v.brim());
            }
            if let Ok(dir) = std::env::var("FORGER_SIGHT") {
                section(&w, v, &format!("{dir}/volcano_{seed}_{x0}.ppm"));
            }
        }
    }
}

fn section(w: &World, v: Volcano, path: &str) {
    let mut out = b"P6 200 180 255\n".to_vec();
    for (y, i) in (0..180).rev().flat_map(|y| (0..200).map(move |i| (y, i - 100))) {
        let id = w.get_block(v.pos[0] + i, y, v.pos[2]);
        let (r, g, b) = if id == AIR { (0.7, 0.8, 0.95) } else { block::block_color(id, false, false) };
        out.extend([r, g, b].map(|c| (c * 255.0) as u8));
    }
    std::fs::write(path, out).unwrap();
}

#[test]
fn deep_caves_have_lakes_of_lava() {
    for seed in SEEDS {
        let mut w = World::with_land(seed, land::NEWEST);
        let (x, z) = w.start;
        w.ensure_chunks_around(x, z, 12);
        let (mut open, mut chunks, mut high) = (0, std::collections::BTreeSet::new(), 0);
        for (x, z) in (-190..190).flat_map(|i| (-190..190).map(move |j| (x + i, z + j))) {
            high += (w.get_block(x, volcano::LAKE + 1, z) == LAVA && w.lines.volcano(x, z).is_none_or(|v| v.far(x, z) > 20.0)) as i32;
            if w.get_block(x, volcano::LAKE, z) == LAVA && w.get_block(x, volcano::LAKE + 1, z) == AIR {
                open += 1;
                chunks.insert((x >> 4, z >> 4));
            }
        }
        println!("{seed}: {open} open cells of lava in {} of 576 chunks", chunks.len());
        assert!(open > 300 && high == 0);
    }
}

#[test]
fn chunks_of_a_volcano_agree_with_the_height() {
    let o = Origin::from(42);
    let v = all(o, 4)[0];
    let mut w = World::with_land(42, o.land);
    w.ensure_chunks_around(v.pos[0], v.pos[2], 7);
    let paper = World::with_land(42, o.land);
    for (x, z) in (-100..100).flat_map(|x| (-100..100).map(move |z| (v.pos[0] + x, v.pos[2] + z))) {
        assert_eq!(w.height(x, z), paper.height(x, z));
    }
    let basalt = (-60..60).filter(|i| w.get_block(v.pos[0] + i, w.height(v.pos[0] + i, v.pos[2] + 20), v.pos[2] + 20) == BASALT).count();
    assert!(basalt > 50, "{basalt}");
    assert!(v.pos[1] > SEA_LEVEL);
}

#[test]
fn a_square_is_searched_fast() {
    let o = Origin::from(9001);
    let begin = std::time::Instant::now();
    let n = all(o, 8).len();
    println!("{n} volcanoes in 256 squares, a square takes {:?}", begin.elapsed() / 256);
    assert!(begin.elapsed().as_millis() < 256 * 20);
}
