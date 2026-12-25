//! An angler at a natural lake in the evening: the line flies, a fish bites
//! and is reeled in. The scene plays with the same calls as a player.

use super::{Demo, Scene};
use crate::angling::fish::Kind;
use crate::angling::State;
use crate::block;
use crate::math::*;
use crate::state::GameState;

/// A bank with wide, deep water ahead: place to stand and direction.
fn bank(s: &mut GameState) -> Option<(V3, V3)> {
    let (x0, z0) = s.sim.world.start;
    let sea = crate::world::SEA_LEVEL;
    let height = |s: &GameState, x: i32, z: i32| s.sim.world.height(x, z);
    for i in 0..6000i32 {
        let (sin, cos) = sin_cos(i as f32 * 2.4 % core::f32::consts::TAU);
        let far = 6.0 + i as f32 * 0.03;
        let (x, z) = (x0 + (sin * far) as i32, z0 + (cos * far) as i32);
        if !(sea..=sea + 1).contains(&height(s, x, z)) {
            continue;
        }
        for [dx, dz] in [[0, -1], [1, 0], [0, 1], [-1, 0]] {
            let deep = (3..16).step_by(3).all(|k| height(s, x + dx * k, z + dz * k) < sea - 1 && [-3, 3].iter().all(|w| height(s, x + dx * k + dz * w, z + dz * k + dx * w) < sea));
            if deep {
                s.sim.world.ensure_chunks_around(x, z, 3);
                let y = s.sim.world.top(x, z);
                if s.sim.world.get_block(x, y + 1, z) == block::AIR && s.sim.world.get_block(x, y, z) != block::WATER {
                    return Some(([x as f32 + 0.5, y as f32 + 1.0, z as f32 + 0.5], [dx as f32, 0.0, dz as f32]));
                }
            }
        }
    }
    None
}

pub fn fishing(s: &mut GameState, dive: bool) -> Demo {
    let Some((pos, ahead)) = bank(s) else {
        anyos_std::println!("[forger/fishing] no lake found");
        return Demo::of(Scene::Angler);
    };
    anyos_std::println!("[forger/fishing] at {:?} to {:?}", pos.map(|v| v as i32), ahead.map(|v| v as i32));
    s.player.move_to(pos[0], pos[1], pos[2]);
    s.player.yaw = atan2(ahead[0], -ahead[2]);
    s.player.pitch = 0.12;
    s.inventory.add_block(block::ROD);
    s.inventory.bind(block::ROD);
    // Some that are there already.
    let right = [-ahead[2], 0.0, ahead[0]];
    let sea = crate::world::SEA_LEVEL as f32;
    for i in 0..12 {
        let (row, side) = ((i / 4) as f32, (i % 4) as f32 - 1.5);
        let at = add(pos, add(scale(ahead, 5.0 + row * 1.6), scale(right, side * 1.1)));
        let kind = [Kind::Trout, Kind::Perch, Kind::Trout][i / 4];
        let at = [at[0], sea - 0.6 - (i % 3) as f32 * 0.3, at[2]];
        if crate::angling::fish::wet(&s.sim.world, at) {
            s.sim.angling.shoal.add(kind, 0.7 + (i % 4) as f32 * 0.4, at);
        }
    }
    if dive {
        // Among them, only to look.
        let at = add(pos, scale(ahead, 3.0));
        s.player.set_flying(true);
        s.player.move_to(at[0], sea - 0.9, at[2]);
        s.player.pitch = 0.22;
        return Demo { by_hand: true, ..Demo::of(Scene::Angler) };
    }
    Demo::of(Scene::Angler)
}

/// What a calm angler does.
pub fn angle(s: &mut GameState) {
    let me = crate::session::own(s);
    let line = s.sim.angling.line(me).map(|l| (l.state, l.strain, l.reels, l.runs, l.float));
    let Some((state, strain, reels, runs, float)) = line else {
        crate::session::cast(s);
        return;
    };
    match state {
        State::Bite(left) if left < 0.7 => {
            crate::session::reel(s, true);
        }
        State::Fight => {
            let on = if reels { strain < 0.7 && !(runs && strain > 0.5) } else { strain < 0.35 && !runs };
            crate::session::reel(s, on);
        }
        _ => {
            crate::session::reel(s, false);
        }
    }
    // The eyes follow the float.
    let (x, y, z) = s.player.eye_position();
    let way = sub(float, [x, y, z]);
    if state != State::Flying {
        let level = length([way[0], 0.0, way[2]]);
        s.player.yaw = atan2(way[0], -way[2]);
        s.player.pitch = (atan2(-way[1], level) - 0.08).max(0.05);
    }
}
