//! The sixth chapter: the old core is shut in and the fog lifts, then a leak
//! is found, dug out and closed.

use super::{fog, Demo, Scene};
use crate::block;
use crate::land::leak;
use crate::state::GameState;
use crate::story::choices::CORE;

/// The task that shuts the core in is the first one open.
pub fn sixth_chapter(s: &mut GameState) -> Demo {
    let mut demo = fog::plant(s);
    demo.scene = Scene::each(work);
    if let Some(c) = &mut s.campaign {
        let mut told = c.story.pack();
        for n in (43..=54).chain([55, 56]) {
            told[n / 8] |= 1 << (n % 8);
        }
        told[21] = 1;
        told[16 + CORE as usize] = 2;
        c.story = crate::story::Story::unpack(&told).unwrap_or_default();
    }
    demo
}

fn stand(s: &mut GameState, at: [f32; 3], yaw: f32, pitch: f32) {
    super::camera::stand(s, at, yaw, pitch);
}

pub(super) fn work(s: &mut GameState, second: u32, new: bool) {
    let Some(ruin) = s.campaign.as_ref().and_then(|c| c.site.ruin).filter(|_| new) else { return };
    let [x, y, z] = ruin.middle;
    let at = |dx: f32, dy: f32, dz: f32| [x as f32 + 0.5 + dx, y as f32 + 0.5 + dy, z as f32 + 0.5 + dz];
    let pocket = s.campaign.as_ref().and_then(|c| c.stone.pockets.first().copied());
    match second {
        8 => {
            s.vitals.wear(crate::survival::Outfit::Suit);
            stand(s, at(0.0, 6.5, 8.0), 0.0, 0.62);
        }
        // Ring by ring, from the ground up.
        12..=19 => {
            let h = second as i32 - 11;
            for (dx, dz) in (-7..=7i32).flat_map(|a| (-7..=7i32).map(move |b| (a, b))) {
                let out = dx.abs().max(dz.abs());
                if (4..=7).contains(&out) && h <= 5 || h > 5 && out <= 7 {
                    s.sim.world.set_block(x + dx, y + h, z + dz, block::CONCRETE);
                }
            }
            s.player.move_to(x as f32 + 0.5, y as f32 + 7.0 + (h as f32 - 5.0).max(0.0), z as f32 + 9.0);
        }
        24 => stand(s, at(7.0, 14.0, 44.0), 0.0, 0.18),
        76 => {
            if let Some([px, py, pz]) = pocket {
                stand(s, [px as f32 + 0.5, py as f32 + 4.6, pz as f32 + 4.5], 0.0, 0.5);
            }
        }
        80 => {
            if let Some([px, py, pz]) = pocket {
                for (dx, dz) in (-1..=1).flat_map(|a| (-1..=1).map(move |b| (a, b))) {
                    (1..=6).for_each(|h| s.sim.world.set_block(px + dx, py + h, pz + dz, block::AIR));
                }
                (1..=6).for_each(|h| s.sim.world.set_block(px, py + h, pz + 2, block::AIR));
                stand(s, [px as f32 + 0.5, py as f32 + 4.6, pz as f32 + 3.4], 0.0, 0.95);
            }
        }
        88 => pocket.into_iter().flat_map(leak::cells).for_each(|[x, y, z]| s.sim.world.set_block(x, y, z, block::CONCRETE)),
        _ => {}
    }
    let Some(c) = &s.campaign else { return };
    let open = c.story.open().next().map_or("", |t| t.name);
    anyos_std::println!("forger: stone {}s task {} sealed {} closed {} fog {} rays {} health {}", second, open, c.stone.sealed, c.stone.closed.count_ones(), (c.stone.fog() * 100.0) as i32, (s.sound.as_ref().map_or(0.0, |a| a.rays) * 100.0) as i32, s.vitals.health as i32);
}
