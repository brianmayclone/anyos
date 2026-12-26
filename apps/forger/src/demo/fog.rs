//! The fifth chapter goes on: the plant in the fog, its diaries, and the
//! question who hears of it.

use super::{northway, Demo, Scene};
use crate::block;
use crate::session;
use crate::state::GameState;
use crate::story::choices::TRUTH;

const STATIONS: usize = 48;

pub fn plant(s: &mut GameState) -> Demo {
    let mut demo = northway::fifth_chapter(s);
    demo.scene = Scene::Fog;
    if let Some(c) = &mut s.campaign {
        let mut told = c.story.pack();
        for n in [43, 44, 45, 46, STATIONS] {
            told[n / 8] |= 1 << (n % 8);
        }
        told[20] = 1;
        c.story = crate::story::Story::unpack(&told).unwrap_or_default();
    }
    s.inventory.add_block(block::SUIT);
    s.inventory.add_block(block::COUNTER);
    demo
}

pub(super) fn stand(s: &mut GameState, [x, y, z]: [f32; 3], yaw: f32, pitch: f32) {
    s.sim.world.ensure_chunks_around(x as i32, z as i32, 4);
    s.player.set_flying(true);
    s.player.move_to(x, y, z);
    (s.player.yaw, s.player.pitch) = (yaw, pitch);
}

/// Every picture; `new` once a second.
pub(super) fn work(s: &mut GameState, second: u32, new: bool) {
    let Some(ruin) = s.campaign.as_ref().and_then(|c| c.site.ruin).filter(|_| new) else { return };
    let [x, y, z] = ruin.middle.map(|v| v as f32 + 0.5);
    let at = |dx: f32, dy: f32, dz: f32| [x + dx, y + dy + 0.5, z + dz];
    let journals = ruin.journals();
    let read = |s: &mut GameState, n: usize| {
        crate::campaign::close(s);
        session::touch(s, journals[n]);
    };
    match second {
        4 => s.sheet = Some(crate::ui::chart::Sheet::open(s)),
        9 => s.sheet = None,
        10 => stand(s, at(24.0, 16.0, 150.0), -0.16, 0.08),
        15 => stand(s, at(7.0, 1.2, 29.0), 0.0, -0.05),
        20 => {
            s.vitals.wear(crate::survival::Outfit::Suit);
            s.outside = true;
            stand(s, at(7.0, 0.1, 21.0), 0.0, 0.0);
        }
        25 => {
            s.outside = false;
            stand(s, at(20.0, 0.1, -12.0), 0.9, -0.12);
        }
        30 => stand(s, at(0.0, 0.1, 7.0), 0.0, 0.0),
        35 => stand(s, at(-13.5, 0.1, -0.8), 0.0, 0.55),
        38 => read(s, 3),
        43 => read(s, 0),
        44 => read(s, 1),
        45 => read(s, 2),
        48 => _ = crate::campaign::close(s),
        _ => {}
    }
    if second > 49 {
        if s.campaign.as_ref().is_some_and(|c| c.tale.is_none() && c.story.way(TRUTH).is_none()) {
            super::lastrail::tell(s, second);
        } else if second == 62 {
            crate::campaign::choose(s, 0);
        }
    }
    let open = s.campaign.as_ref().and_then(|c| c.story.open().next()).map_or("", |t| t.name);
    anyos_std::println!("forger: fog {}s task {} health {} rays {} mist {}", second, open, s.vitals.health as i32, (s.sound.as_ref().map_or(0.0, |a| a.rays) * 100.0) as i32, (crate::campaign::ruin::mist(s, session::place(s)) * 100.0) as i32);
}
