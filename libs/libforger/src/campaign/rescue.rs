//! People in a mine that came down. They wait at its end, and walk out by
//! themselves as soon as somebody has dug through to them.

use super::Campaign;
use super::stage::{line, place, nearby, Stage};
use alloc::vec::Vec;

use crate::land::Lines;
use crate::land::mine::{self, Mine};
use crate::life::errand::Errand;
use crate::life::Species;
use crate::math::*;
use crate::story::tasks::Need;

/// Names of the three.
const NAMES: [u8; 3] = [15, 19, 21];
/// From here on they are in the land.
const AWAKE: f32 = 90.0;
const HEARD: f32 = 12.0;

#[derive(Default)]
pub struct Rescue {
    /// Looked for once, `Some(None)` if there is no place for it.
    pub mine: Option<Option<Mine>>,
    /// Came out since the story looked.
    pub saved: u16,
    knocked: bool,
    /// Who is ahead, how far from the light, and how long without a step on.
    slow: (f32, f32),
}

/// So long nobody gets on before the player hears of it.
const STUCK: f32 = 20.0;

/// Where players are looked for.
pub fn places(c: &Campaign, _: &Lines) -> Vec<[i32; 2]> {
    c.rescue.mine.flatten().map(|m| m.waits()[0]).map(|p| [p[0], p[2]]).into_iter().collect()
}

pub fn tick(s: &mut Stage, dt: f32) {
    let at = place(s);
    let Some(c) = &mut s.campaign else { return };
    let Some(need) = c.story.open().flat_map(|t| t.needs).find(|n| matches!(n, Need::Rescue(_))).copied() else { return };
    let Need::Rescue(all) = need else { return };
    let world = &mut s.sim.world;
    let mine = *c.rescue.mine.get_or_insert_with(|| {
        let found = mine::mine(&world.lines);
        if let Some(m) = &found {
            let [x, y, z] = m.waits()[0];
            // Only the first time, later it is as somebody has left it.
            if !world.modifications.contains_key(&(x, y, z)) {
                world.lay(&m.cells());
            }
            crate::outside::note(format_args!("forger: mine at {:?}, they wait at {:?}", m.mouth(), m.waits()[0]));
        }
        found
    });
    let Some(mine) = mine else { return };
    let left = (all - c.story.counted(need).min(all)) as usize;
    let mouth = mine.mouth();
    let life = &mut s.sim.life;
    // Who has reached the light is saved.
    let mut out = 0;
    for m in life.creatures.iter_mut().filter(|m| m.mind.errand == Some(Errand::Climbs(mouth))) {
        if length(sub(m.pos, crate::sim::middle(mouth))) < 4.5 {
            // From here on they go where they like, and clear the way.
            m.mind.errand = None;
            out += 1;
        }
    }
    c.rescue.saved += out;
    // One takes the others along.
    let goes: Vec<V3> = life.creatures.iter().filter(|m| m.mind.errand == Some(Errand::Climbs(mouth))).map(|m| m.pos).collect();
    for m in life.creatures.iter_mut().filter(|m| m.mind.errand == Some(Errand::Waits(mouth))) {
        if goes.iter().any(|p| length(sub(*p, m.pos)) < HEARD) {
            m.mind.errand = Some(Errand::Climbs(mouth));
        }
    }
    let ahead = goes.iter().map(|p| length(sub(*p, crate::sim::middle(mouth)))).fold(f32::MAX, f32::min);
    let slow = &mut c.rescue.slow;
    *slow = if goes.is_empty() || ahead < slow.0 - 0.5 || ahead > slow.0 + 3.0 { (ahead, 0.0) } else { (slow.0, slow.1 + dt) };
    let stuck = slow.1 > STUCK;
    if stuck {
        // Not again before they had some time.
        slow.1 = -STUCK * 2.0;
    }
    let below: Vec<u32> = life.creatures.iter().filter(|m| !m.is_down() && matches!(m.mind.errand, Some(Errand::Waits(_) | Errand::Climbs(_)))).map(|m| m.master).collect();
    let waits = mine.waits();
    if length(sub(crate::sim::middle(waits[0]), at)) < AWAKE && s.sim.world.is_loaded(waits[0][0], waits[0][2]) {
        let missing = left.saturating_sub(out as usize + below.len());
        for (cell, name) in waits.iter().zip(NAMES).filter(|(_, n)| !below.contains(&(*n as u32))).take(missing) {
            let new = life.add(Species::Villager, [cell[0] as f32 + 0.5, cell[1] as f32, cell[2] as f32 + 0.5]);
            new.master = name as u32;
            new.mind.errand = Some(Errand::Waits(mouth));
        }
    }
    let knocks = !c.rescue.knocked && !below.is_empty() && length(sub(crate::sim::middle(waits[0]), at)) < HEARD;
    c.rescue.knocked |= knocks;
    if stuck {
        nearby(s, line("The people from the mine cannot get past the rubble."));
    }
    if knocks {
        nearby(s, line("Somebody knocks behind the rubble."));
    }
    if out > 0 {
        nearby(s, line("Somebody is out of the mine."));
    }
}
