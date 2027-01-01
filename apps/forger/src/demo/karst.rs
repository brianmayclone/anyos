//! A walk through the caves of limestone: every kind of find, each for some
//! seconds, and those who live there. `--karst=lake` stays with one of them.

use super::{Demo, Scene};
use crate::block::*;
use crate::land::karst::{Kind, WIDE};
use crate::life::Species;
use crate::math::*;
use crate::state::GameState;

const STAYS: u32 = 24000;
const STOPS: [(&str, Kind); 7] = [("lake", Kind::Lake), ("siphon", Kind::Siphon), ("crystals", Kind::Crystals), ("hearth", Kind::Hearth), ("grave", Kind::Grave), ("den", Kind::Den), ("gas", Kind::Gas)];

pub fn karst(_: &mut GameState, only: &str) -> Demo {
    let only = STOPS.iter().position(|stop| stop.0 == only);
    let mut last = usize::MAX;
    Demo::of(Scene::always(move |_, s, beat| {
        let stop = only.unwrap_or(beat.ms as usize / STAYS as usize % STOPS.len());
        if stop != last {
            last = stop;
            visit(s, STOPS[stop].1);
        }
    }))
}

/// Go from one crystal to the next, and wait for what happens then.
pub fn chimes(_: &mut GameState) -> Demo {
    let mut stops = alloc::vec::Vec::new();
    Demo::of(Scene::always(move |_, s, beat| {
        if stops.is_empty() {
            visit(s, Kind::Crystals);
            let (x, y, z) = s.player.position();
            let mut all = crate::tinkle::around(s, [x, y + 1.0, z], crate::chimes::ANSWERS);
            all.sort_by_key(|c| (crate::chimes::note(*c), *c));
            all.dedup_by_key(|c| crate::chimes::note(*c));
            stops = all.into_iter().map(crate::chimes::middle).collect();
            stops.insert(0, [x, y + 1.0, z]);
        }
        // One in a second, then back to where all of it is seen.
        let n = beat.ms as usize / 1000 % 16;
        let at = if (1..7).contains(&n) && !s.chimes.answers() { stops[n.min(stops.len() - 1)] } else { stops[0] };
        s.player.set_flying(true);
        s.player.move_to(at[0], at[1] - 1.0, at[2]);
    }))
}

/// Stand where most of it is seen, with some light.
fn visit(s: &mut GameState, kind: Kind) {
    let (x, _, z) = s.sim.world.spawn();
    let (gx, gz) = ((x as i32).div_euclid(WIDE), (z as i32).div_euclid(WIDE));
    let ways = |r: i32| (-r..=r).flat_map(move |a| (-r..=r).map(move |b| (a, b))).filter(move |(a, b)| a.abs().max(b.abs()) == r);
    let Some(find) = (0..14).flat_map(ways).filter_map(|(a, b)| s.sim.world.lines.find((gx + a) * WIDE, (gz + b) * WIDE)).find(|f| f.kind == kind) else { return };
    let [x, y, z] = find.at;
    s.sim.world.ensure_chunks_around(x, z, 3);
    let world = &s.sim.world;
    let free = |at: V3| {
        let [x, y, z] = cell(at);
        !world.is_solid(x, y, z)
    };
    // The place on dry ground around it that sees it from furthest away.
    let mut best = (0.0, [x as f32 + 0.5, y as f32, z as f32 + 0.5], 0.0);
    for i in 0..48 {
        let (sin, cos) = sin_cos(i as f32 * core::f32::consts::TAU / 48.0);
        for far in 3..13 {
            let at = |k: f32| [x as f32 + 0.5 + cos * k, y as f32 + 1.6, z as f32 + 0.5 + sin * k];
            if !(1..=far * 2).all(|k| free(at(k as f32 * 0.5))) {
                break;
            }
            let [px, _, pz] = cell(at(far as f32));
            let Some(ground) = (y - 1..y + 3).find(|h| world.is_solid(px, h - 1, pz) && !world.is_solid(px, *h, pz) && !world.is_solid(px, h + 1, pz) && world.get_block(px, *h, pz) != WATER) else { continue };
            if far as f32 > best.0 && far < 10 {
                best = (far as f32, [px as f32 + 0.5, ground as f32, pz as f32 + 0.5], atan2(-cos, sin));
            }
        }
    }
    if best.0 == 0.0 {
        // Nothing sees it from its own height: stand on the nearest dry ground.
        let near = |c: &[i32; 3]| (c[0] - x).pow(2) + (c[1] - y).pow(2) * 2 + (c[2] - z).pow(2);
        let dry = (-14..=14).flat_map(|a| (-14..=14).flat_map(move |b| (-6..=8).map(move |h| [x + a, y + h, z + b])));
        let open = |&[a, h, b]: &[i32; 3]| world.is_solid(a, h - 1, b) && (0..3).all(|k| world.get_block(a, h + k, b) == AIR);
        if let Some(c) = dry.filter(open).min_by_key(near) {
            best = (1.0, [c[0] as f32 + 0.5, c[1] as f32, c[2] as f32 + 0.5], atan2((c[0] - x) as f32 * -1.0, (c[2] - z) as f32));
        }
    }
    let (_, [px, mut py, pz], yaw) = best;
    // From above a lake shows more than its rim.
    let wet = matches!(kind, Kind::Lake | Kind::Siphon);
    if wet {
        py = (1..4).map(|k| py + k as f32).take_while(|h| free([px, h + 1.8, pz])).last().unwrap_or(py);
    }
    s.player.move_to(px, py, pz);
    (s.player.yaw, s.player.pitch) = (yaw, if wet { 0.55 } else { 0.16 });
    s.player.set_flying(wet);
    let floor = |s: &GameState, x: i32, z: i32| (y - 4..y + 8).find(|h| s.sim.world.is_solid(x, h - 1, z) && s.sim.world.get_block(x, *h, z) == AIR);
    // One in front of the feet, the others around.
    let ahead = |k: f32| ((px + (x as f32 + 0.5 - px) * k) as i32 - x, (pz + (z as f32 + 0.5 - pz) * k) as i32 - z);
    for (dx, dz) in [ahead(0.35), ahead(0.8), (-6, 2), (5, -5), (3, 6), (-4, -6), (8, 1)] {
        if let Some(h) = floor(s, x + dx, z + dz) {
            s.sim.world.set_block(x + dx, h, z + dz, TORCH);
        }
    }
    // And some where the player stands, who may be in another hall.
    let (sin, cos) = sin_cos(yaw);
    let mut lit = 0;
    for (k, side) in [(2.0, 1.0), (4.0, -1.0), (3.0, 2.0), (6.0, 1.0), (1.0, -2.0), (8.0, 0.0), (-1.0, 1.0)] {
        let [a, h, b] = cell([px + sin * k + cos * side, py + 0.5, pz - cos * k + sin * side]);
        let spot = (h - 7..h + 3).rev().find(|h| s.sim.world.is_solid(a, h - 1, b) && s.sim.world.get_block(a, *h, b) == AIR);
        if let Some(h) = spot.filter(|_| lit < 3) {
            s.sim.world.set_block(a, h, b, TORCH);
            lit += 1;
        }
    }
    s.sim.life.creatures.clear();
    let middle = |up: f32| [(px + x as f32 + 0.5) * 0.5, py + up, (pz + z as f32 + 0.5) * 0.5];
    if kind == Kind::Crystals || kind == Kind::Lake {
        for i in 0..4 {
            let bat = s.sim.life.add(Species::Bat, add(middle(2.0), [i as f32 * 0.6 - 1.0, i as f32 * 0.2, 0.0]));
            (bat.vel, bat.still) = ([0.5, 0.0, 0.5], 0.0);
        }
    }
    if matches!(kind, Kind::Lake | Kind::Siphon) {
        for (i, species) in [Species::Olm, Species::Blindfish, Species::Blindfish].into_iter().enumerate() {
            s.sim.life.add(species, [x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5 + i as f32 * 0.7]);
        }
    }
}
