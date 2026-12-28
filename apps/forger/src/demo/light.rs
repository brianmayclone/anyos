//! The fourth chapter: five villages have light, somebody takes it, comes
//! back at night and is caught.

use super::{lastrail, Demo, Scene};
use crate::block;
use crate::life::errand::Errand;
use crate::life::village::LEVIN;
use crate::math::*;
use crate::physics::Cell;
use crate::state::GameState;
use crate::story::tasks::{DARK, WATCH};

/// Blocks between two masts, and villages on the line.
pub(super) const SPAN: usize = 19;
pub(super) const TOWNS: i32 = 5;

pub fn fourth_chapter(s: &mut GameState) -> Demo {
    let mut demo = lastrail::first_chapter(s);
    demo.scene = Scene::each(work);
    if let Some(c) = &mut s.campaign {
        let mut told = c.story.pack();
        // Water wheels, the first of all ways.
        for n in (0..38usize).filter(|n| ![6, 10, 11, 24, 25, 32, 33, 37].contains(n)) {
            told[n / 8] |= 1 << (n % 8);
        }
        told[16..20].copy_from_slice(&[1, 1, 1, 1]);
        c.story = crate::story::Story::unpack(&told).unwrap_or_default();
        c.tale = None;
    }
    demo
}

fn mast(s: &mut GameState, [x, y, z]: Cell) -> Cell {
    (0..4).for_each(|up| s.sim.world.set_block(x, y + up, z, if up == 3 { block::POLE } else { block::SHAFT }));
    [x, y, z]
}

/// Masts beside the rails and from every stop to its well.
pub(super) fn line(s: &mut GameState) -> usize {
    let bed = lastrail::bed(&s.sim.world, TOWNS - 1);
    let mut n = 0;
    for c in bed.iter().step_by(SPAN) {
        mast(s, [c[0], c[1], c[2] + 3]);
        n += 1;
    }
    for stop in 0..TOWNS {
        let Some([x, h, z]) = s.sim.world.lines.village(stop) else { continue };
        let Some(from) = bed.iter().copied().min_by_key(|c| (c[0] - x).pow(2) + (c[2] - z).pow(2)) else { continue };
        let steps = ((x + 6 - from[0]).abs().max((z + 6 - from[2] - 3).abs()) / 16 + 1).max(1);
        for i in 1..=steps {
            let at = |a: i32, b: i32| a + (b - a) * i / steps;
            let (px, pz) = (at(from[0], x + 6), at(from[2] + 3, z + 6));
            let y = (s.sim.world.height(px, pz) + 1).max(if i == steps { h + 1 } else { 0 });
            mast(s, [px, y, pz]);
            n += 1;
            if i == steps {
                s.sim.world.set_block(px + 1, y, pz, block::STATION);
            }
        }
    }
    // A row of generators at the first mast.
    if let Some(&[x, y, z]) = bed.first() {
        for i in 1..=8 {
            s.sim.world.set_block(x - i, y, z + 3, block::CABLE);
            s.sim.world.set_block(x - i, y, z + 4, block::fueled(8));
        }
    }
    n
}

fn sees(s: &mut GameState, to: V3) {
    let from = s.player.position();
    let way = sub(to, [from.0, from.1 + crate::player::EYE_HEIGHT, from.2]);
    s.player.yaw = atan2(way[0], -way[2]);
    s.player.pitch = -atan2(way[1], length([way[0], 0.0, way[2]]));
}

/// Every picture; `new` once a second.
pub(super) fn work(s: &mut GameState, second: u32, new: bool) {
    let Some(c) = &s.campaign else { return };
    let (cut, caught) = (c.story.is_done(DARK), c.story.is_done(WATCH));
    let levin = s.sim.life.creatures.iter().find(|c| c.master == LEVIN as u32).map(|c| (c.pos, c.mind.errand));
    let lit = crate::campaign::night::lit(&s.sim.world);
    let Some([x, y, z]) = s.sim.world.lines.village(0) else { return };
    if new && second % 3 == 0 {
        let open = s.campaign.as_ref().and_then(|c| c.story.open().next()).map_or("", |t| t.name);
        anyos_std::println!("forger: light {}s towns {} task {} levin {:?}", second, lit, open, levin.map(|l| (l.0.map(|v| v as i32), l.1)));
    }
    if new && second == 5 {
        let n = line(s);
        anyos_std::println!("forger: {} masts", n);
    }
    if !cut || second < 30 {
        // Above the first village.
        s.player.set_flying(true);
        s.player.move_to(x as f32 - 15.0, y as f32 + 9.0, z as f32 + 21.0);
        sees(s, [x as f32, y as f32 + 1.0, z as f32]);
    }
    if !cut || second < 22 {
        return;
    }
    if new && second == 22 {
        // Close the gap again.
        line(s);
    }
    if second < 30 || caught {
        if let Some((p, _)) = levin.filter(|_| caught) {
            s.player.forward = false;
            sees(s, add(p, [0.0, 1.3, 0.0]));
        }
        return;
    }
    s.player.set_flying(false);
    match levin {
        None => {
            s.player.forward = false;
            if !new || second % 40 != 30 {
                return;
            }
            // Beside the line on open and level land.
            let bed = lastrail::bed(&s.sim.world, 1);
            let rough = |c: &&Cell| (-24..=24).step_by(12).flat_map(|dx| (-18..=36).step_by(9).map(move |dz| (dx, dz))).map(|(dx, dz)| {
                let h = s.sim.world.height(c[0] + dx, c[2] + dz);
                (h - c[1]).abs() + if h <= crate::world::SEA_LEVEL { 30 } else { 0 }
            }).sum::<i32>();
            let away = |c: &&Cell| (c[0] - x).abs() > 120;
            let Some(&at) = bed.iter().step_by(SPAN * 5).filter(away).min_by_key(rough) else { return };
            s.sim.world.ensure_chunks_around(at[0], at[2] + 27, 4);
            let y = crate::life::ground(&s.sim.world, at[0], at[2] + 27).unwrap_or(at[1] + 1);
            s.player.move_to(at[0] as f32 + 0.5, y as f32 + 0.1, at[2] as f32 + 27.5);
            sees(s, [at[0] as f32, at[1] as f32 + 2.0, at[2] as f32]);
            anyos_std::println!("forger: waits at {:?}", at);
        }
        Some((p, errand)) => {
            sees(s, add(p, [0.0, 1.2, 0.0]));
            s.player.forward = errand == Some(Errand::Flees);
        }
    }
}
