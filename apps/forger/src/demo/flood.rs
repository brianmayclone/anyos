//! The seventh chapter: a dam before the lower houses, the night in which
//! the river comes, and a village that grows.

use super::{Demo, Scene};
use crate::block;
use crate::campaign::flood::{CALM, HIGHEST};
use crate::land::shore::{DEEP, LONG};
use crate::state::GameState;
use crate::story::choices::DAM;
use crate::story::tasks::{Need, TOWN};
use crate::weather::Kind;
use crate::world::SEA_LEVEL;

/// `held` is the answer of the story: 0 the power line, 1 the houses.
pub fn seventh_chapter(s: &mut GameState, held: u8) -> Demo {
    let mut demo = super::fog::plant(s);
    demo.scene = Scene::each(move |s, second, new| work(s, held, second, new));
    if let Some(c) = &mut s.campaign {
        let mut told = c.story.pack();
        for n in (0..=61).filter(|n| !(16..=17).contains(n)) {
            told[n / 8] |= 1 << (n % 8);
        }
        told[16..23].fill(1);
        told.truncate(16 + 9 + 5);
        c.story = crate::story::Story::unpack(&told).unwrap_or_default();
    }
    demo
}

fn stand(s: &mut GameState, at: [i32; 3], up: f32, to: [i32; 3]) {
    let (a, b) = (at.map(|v| v as f32 + 0.5), to.map(|v| v as f32 + 0.5));
    let level = crate::math::length([b[0] - a[0], 0.0, b[2] - a[2]]);
    let pitch = crate::math::atan2(a[1] + up + 1.6 - b[1], level);
    super::camera::stand(s, [a[0], at[1] as f32 + up, a[2]], crate::math::atan2(b[0] - a[0], a[2] - b[2]), pitch);
}

fn mark(s: &mut GameState, tasks: &[u8]) {
    let Some(c) = &mut s.campaign else { return };
    let mut told = c.story.pack();
    tasks.iter().for_each(|n| told[*n as usize / 8] |= 1 << (n % 8));
    c.story = crate::story::Story::unpack(&told[..16 + 9 + 5]).unwrap_or_default();
}

pub(super) fn work(s: &mut GameState, held: u8, second: u32, new: bool) {
    if !new {
        return;
    }
    let Some(yard) = s.campaign.as_ref().and_then(|c| c.flood.yards.first().copied()) else { return };
    let y = SEA_LEVEL + 1;
    let see = yard.at(LONG / 2, 3, y + 1);
    match second {
        4 => stand(s, yard.at(LONG + 6, -9, y), 7.0, see),
        // Sacks, row by row.
        14..=17 => {
            let n = second as i32 - 14;
            for (a, b) in (-1..=LONG).flat_map(|a| (0..=DEEP + 1).map(move |b| (a, b))) {
                let rim = a <= 0 || a >= LONG - 1 || b <= 1 || b >= DEEP;
                let row = (a <= -1 || a >= LONG || b == 0 || b == DEEP + 1) as i32;
                let c = yard.at(a, b, y + n / 2);
                // One gap stays open for a while.
                if rim && row == n % 2 && a != 18 && s.sim.world.get_block(c[0], c[1], c[2]) != block::COBBLESTONE {
                    s.sim.world.set_block(c[0], c[1], c[2], block::SANDBAG);
                }
            }
        }
        20 => stand(s, yard.at(18, 7, y), 0.1, yard.at(18, -2, y)),
        26 => {
            for (b, up) in (0..=1).flat_map(|b| (0..=1).map(move |up| (b, up))) {
                let c = yard.at(18, b, y + up);
                s.sim.world.set_block(c[0], c[1], c[2], block::SANDBAG);
            }
        }
        32 => {
            mark(s, &[62]);
            stand(s, yard.at(LONG + 6, -9, y), 7.0, see);
        }
        34 => {
            if let Some(c) = &mut s.campaign {
                c.story.decide(DAM, held);
            }
        }
        36 => {
            if let Some(c) = &mut s.campaign {
                // The front has been watched before; it comes sooner here.
                c.flood.since = CALM - 14.0;
            }
        }
        44 => s.sim.weather.brew(Kind::Storm, 220.0),
        62 => stand(s, yard.at(-6, -3, y), 1.4, yard.at(12, 2, y + 1)),
        90 => stand(s, yard.at(LONG + 6, -9, y), 7.0, see),
        _ => {}
    }
    let since = s.campaign.as_ref().map_or(0.0, |c| c.flood.since);
    if since > CALM + HIGHEST + 24.0 && s.campaign.as_ref().is_some_and(|c| !c.story.is_done(64)) {
        if let Some(c) = &mut s.campaign {
            c.flood.since = c.flood.since.max(CALM + crate::campaign::flood::LASTS - 1.0);
        }
    }
    // The town, once the night is over.
    if s.campaign.as_ref().is_some_and(|c| c.story.is_done(64) && !c.story.is_done(65)) {
        mark(s, &[64, 65, 66, 67]);
        if let Some([x, h, z]) = s.sim.world.lines.village(1) {
            stand(s, [x + 34, h + 22, z + 44], 0.0, [x, h, z]);
        }
    } else if s.campaign.as_ref().is_some_and(|c| c.story.open().any(|t| t.number == TOWN)) {
        if let Some(c) = &mut s.campaign {
            while c.story.hand(crate::story::Taker::Stop(1), |id| if id == block::GLASS { 6 } else { 75 }).is_ok_and(|g| g.0 != block::GLASS) {}
        }
    }
    let Some(c) = &s.campaign else { return };
    let dams = c.story.counted(Need::Dams);
    let open = c.story.open().next().map_or("", |t| t.name);
    anyos_std::println!("forger: flood {}s task {} since {} stage {} dams {} weak {:?} homes {}", second, open, c.flood.since as i32, (s.sim.world.rise * 100.0) as i32, dams, c.flood.weak, s.sim.life.village.newcomers.len());
}
