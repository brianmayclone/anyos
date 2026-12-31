//! A pit with a tunnel, looked at from ever deeper inside, first by day
//! alone and then with a torch, and at last the shore of a lake.

use super::{Demo, Scene};
use crate::block::*;
use crate::math::{add, atan2, length, scale, sub};
use crate::state::GameState;

const LONG: i32 = 22;
const DEEP: i32 = 6;

pub fn burrow(s: &mut GameState) -> Demo {
    let (x, _, z) = s.sim.world.spawn();
    let (x, z) = (x as i32, z as i32);
    s.sim.world.ensure_chunks_around(x, z - 12, 3);
    let y = s.sim.world.top(x, z);
    let w = &mut s.sim.world;
    // Solid ground, whatever the land is like here.
    for (i, k) in (-4..=4).flat_map(|i| (-LONG - 4..=1).map(move |k| (i, k))) {
        for h in 0..=DEEP + 2 {
            if !w.is_solid(x + i, y - h, z + k) {
                w.set_block(x + i, y - h, z + k, if h == 0 { GRASS } else { STONE });
            }
        }
    }
    for (i, k) in (-1..=1).flat_map(|i| (-2..=0).map(move |k| (i, k))) {
        (0..DEEP).for_each(|h| w.set_block(x + i, y - h, z + k, AIR));
    }
    for (i, k) in (0..=1).flat_map(|i| (-LONG..-2).map(move |k| (i, k))) {
        (DEEP - 3..DEEP).for_each(|h| w.set_block(x + i, y - h, z + k, AIR));
    }
    let at = [x, y - DEEP + 1, z];
    Demo::of(Scene::steps(move |s, second| each(s, at, second)))
}

pub(super) fn each(s: &mut GameState, [x, y, z]: [i32; 3], second: u32) {
    let mut stand = |k: i32, yaw: f32, pitch: f32| {
        s.player.move_to(x as f32 + 1.0, y as f32, (z - k) as f32 + 0.5);
        (s.player.yaw, s.player.pitch) = (yaw, pitch);
    };
    match second {
        // At the bottom of the pit, then deeper, looking in and back.
        0..=11 => stand(1, 0.0, 0.0),
        12..=19 => stand(8, 0.0, 0.0),
        20..=27 => stand(14, core::f32::consts::PI, 0.0),
        28 => s.sim.world.set_block(x, y, z - 11, TORCH),
        29..=37 => stand(6, 0.0, 0.0),
        38 => {
            let Some((pos, ahead)) = super::fishing::bank(s) else { return };
            let back = add(pos, scale(ahead, -3.0));
            let ground = s.sim.world.top(back[0] as i32, back[2] as i32);
            s.player.move_to(back[0], ground as f32 + 1.0, back[2]);
            (s.player.yaw, s.player.pitch) = (atan2(ahead[0], -ahead[2]) + 0.9, 0.3);
        }
        48 => s.player.yaw -= 1.8,
        _ => {}
    }
}

/// Dig into hillsides and press against a wall that the slope cuts through,
/// looking along it: nothing but rock may be seen there.
pub fn hillside(s: &mut GameState) -> Demo {
    let (x, _, z) = s.sim.world.spawn();
    let (x, z) = (x as i32, z as i32);
    s.sim.world.ensure_chunks_around(x, z, 4);
    let w = &mut s.sim.world;
    let mut holes: alloc::vec::Vec<([i32; 3], [i32; 2])> = alloc::vec::Vec::new();
    for [x, z] in (0..80 * 80).map(|i| [x + i % 80 - 40, z + i / 80 - 40]) {
        let y = w.natural(x, z);
        let near = holes.iter().any(|(h, _)| (h[0] - x).abs() + (h[2] - z).abs() < 9);
        let sides = [[0, -1], [1, 0], [0, 1], [-1, 0]];
        if near || y <= crate::world::SEA_LEVEL || w.get_block(x, y + 1, z) != AIR {
            continue;
        }
        let was = [y - 1, y].map(|y| (y, w.get_block(x, y, z)));
        was.iter().for_each(|(y, _)| w.set_block(x, *y, z, AIR));
        let eye = |d: [i32; 2]| [x as f32 + 0.5 + d[0] as f32 * 0.4, y as f32 - 1.0 + crate::player::EYE_HEIGHT, z as f32 + 0.5 + d[1] as f32 * 0.4];
        // Whole blocks keep the body away already.
        let whole = |d: [i32; 2]| [y - 1, y].iter().any(|&y| crate::relief::blocks(w, x + d[0], y, z + d[1]));
        let cut = sides.into_iter().find(|&d| !whole(d) && length(sub(crate::relief::aside(w, eye(d)), eye(d))) > 0.05);
        match cut {
            Some(way) => holes.push(([x, y, z], way)),
            None => was.iter().for_each(|(y, id)| w.set_block(x, *y, z, *id)),
        }
        if holes.len() == 6 {
            break;
        }
    }
    Demo::of(Scene::steps(move |s, second| {
        let Some(([x, y, z], way)) = holes.get(second as usize / 6) else { return };
        match second % 6 {
            0 => {
                s.player.move_to(*x as f32 + 0.5, *y as f32 - 1.0, *z as f32 + 0.5);
                (s.player.yaw, s.player.pitch, s.player.forward) = (atan2(way[0] as f32, -way[1] as f32), 0.0, true);
            }
            2 => s.player.forward = false,
            3 => s.player.yaw += 0.7,
            4 => s.player.yaw -= 1.4,
            _ => {}
        }
        let (ex, ey, ez) = s.player.eye_position();
        let free = crate::relief::aside(&s.sim.world, [ex, ey, ez]);
        anyos_std::println!("forger: hillside {}s hole {:?} eye {:.2} {:.2} {:.2} too close {:.2}", second, [x, y, z], ex, ey, ez, length(sub(free, [ex, ey, ez])));
    }))
}
