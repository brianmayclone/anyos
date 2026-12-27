//! The fifth chapter: the map with both ways to the north, a stake at a mark,
//! and the rails that follow one of the ways.

use super::{lastrail, Demo, Scene};
use crate::block;
use crate::campaign::survey;
use crate::math::*;
use crate::state::GameState;
use crate::story::choices::NORTH;

const OLD_MAP: usize = 43;
const TEN_STAKES: u8 = 44;

pub fn fifth_chapter(s: &mut GameState) -> Demo {
    let mut demo = lastrail::first_chapter(s);
    demo.scene = Scene::Northway;
    if let Some(c) = &mut s.campaign {
        let mut told = c.story.pack();
        for n in (0..=OLD_MAP).filter(|n| ![6, 10, 11, 16, 17, 24, 25, 32, 33, 37].contains(n)) {
            told[n / 8] |= 1 << (n % 8);
        }
        told[16..20].copy_from_slice(&[1, 1, 1, 1]);
        c.story = crate::story::Story::unpack(&told).unwrap_or_default();
        c.tale = None;
    }
    demo
}

/// Every picture; `new` once a second.
pub(super) fn work(s: &mut GameState, second: u32, new: bool) {
    let Some(c) = &s.campaign else { return };
    let done = c.story.is_done(TEN_STAKES);
    let marks: alloc::vec::Vec<[i32; 2]> = c.survey.routes.iter().flat_map(|r| r.marks.clone()).collect();
    if new {
        let open = c.story.open().next().map_or("", |t| t.name);
        anyos_std::println!("forger: north {}s task {} stakes {:b} {:b} way {:?}", second, open, c.story.surveyed(0), c.story.surveyed(1), c.story.way(NORTH));
    }
    if marks.is_empty() || !new {
        return;
    }
    match second {
        4 => {
            s.player.pitch = 0.0;
            s.sheet = Some(crate::ui::chart::Sheet::open(s));
        }
        16 => s.sheet = None,
        // At one mark after the other, slowly at the first.
        17.. if !done => {
            let turn = (second - 17) / 4;
            let Some(&[x, z]) = marks.get(turn as usize) else { return };
            s.sim.world.ensure_chunks_around(x, z, 4);
            let y = s.sim.world.height(x, z) + 1;
            s.player.set_flying(true);
            s.player.move_to(x as f32 - 1.3, y as f32 + 0.6, z as f32 + 3.2);
            (s.player.yaw, s.player.pitch) = (0.25, 0.12);
            if (second - 17) % 4 == 1 {
                let to = [x, y, z];
                let by = sub(crate::sim::middle(to), [0.0, 0.0, 3.0]);
                let put = s.sim.put(to, block::STAKE, by);
                anyos_std::println!("forger: stake {} at {:?} {}", turn, to, put);
            }
        }
        _ => {
            if s.campaign.as_ref().is_some_and(|c| c.tale.is_none()) {
                // Somebody asks which way it shall be.
                lastrail::tell(s, second);
            } else if second % 12 == 11 {
                crate::campaign::choose(s, 1);
            }
            if s.sheet.is_none() && s.campaign.as_ref().is_some_and(|c| c.story.way(NORTH).is_some()) && !crate::campaign::ways(s).is_empty() {
                s.sheet = Some(crate::ui::chart::Sheet::open(s));
            }
        }
    }
}
