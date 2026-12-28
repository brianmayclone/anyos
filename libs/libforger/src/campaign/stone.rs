//! The glowing stone in the story: the old core that is shut in, slag that
//! leaks from the plant, a reactor that runs well, and the fog that lifts.

use super::Campaign;
use super::stage::{line, place, tell, Stage};
use alloc::vec::Vec;

use crate::land::Lines;
use crate::block;
use crate::land::leak::{self, POCKETS};
use crate::math::*;
use crate::physics::Cell;
use crate::reactor::Alarm;
use crate::sim::shell;
use crate::story::tasks::{Need, SEALED};

/// Looks at the tasks between two looks at the shell.
const REST: u8 = 6;
/// So close to the core the shell is looked at.
const NEAR_CORE: f32 = 60.0;
/// A reactor counts with a hull this good.
const TIGHT: f32 = 0.9;
/// Seconds the fog needs to go, and what comes at a time.
const LIFTS: f32 = 60.0;

#[derive(Default)]
pub struct Stone {
    /// Percent of the old core that is shut in.
    pub sealed: u16,
    /// Pockets of slag that are closed with concrete, a bit for each.
    pub closed: u16,
    /// Kilowatts of a reactor that runs well.
    pub chain: f32,
    pub pockets: Vec<Cell>,
    /// How much of the fog is gone, nothing until it was looked at.
    lifted: Option<f32>,
    wait: u8,
}

impl Stone {
    /// What is left of the fog.
    pub fn fog(&self) -> f32 {
        1.0 - self.lifted.unwrap_or(0.0)
    }

    /// The fog goes, once the core is shut in.
    pub fn lift(&mut self, clear: bool, dt: f32) {
        let lifted = self.lifted.unwrap_or(clear as u8 as f32);
        self.lifted = Some(if clear { (lifted + dt / LIFTS).min(1.0) } else { 0.0 });
    }
}

/// Where players are looked for.
pub fn places(c: &Campaign, _: &Lines) -> Vec<[i32; 2]> {
    c.site.ruin.map(|r| r.core()).map(|p| [p[0], p[2]]).into_iter().collect()
}

pub fn tick(s: &mut Stage, dt: f32) {
    let at = place(s);
    let Some(c) = &mut s.campaign else { return };
    let Some(ruin) = c.site.ruin else { return };
    c.stone.lift(c.story.is_done(SEALED), dt);
    let wants = |n: fn(&Need) -> bool| c.story.open().any(|t| t.needs.iter().any(n));
    let (seal, leaks, chain) = (wants(|n| matches!(n, Need::Seal(_))), wants(|n| matches!(n, Need::Leaks)), wants(|n| matches!(n, Need::Chain(_))));
    let world = &mut s.sim.world;
    if chain {
        let well = s.sim.reactors.units.values().filter(|u| u.core.alarm() == Alarm::Quiet && u.plant.hull >= TIGHT);
        c.stone.chain = well.map(|u| u.out.power).fold(0.0, f32::max);
    }
    if leaks && c.stone.pockets.is_empty() {
        c.stone.pockets = leak::pockets(&world.lines, &ruin);
        let first = c.stone.pockets.first().is_some_and(|p| !world.modifications.contains_key(&(p[0], p[1], p[2])));
        if first {
            world.lay(&leak::slag(&c.stone.pockets));
            crate::outside::note(format_args!("forger: slag at {:?}", c.stone.pockets));
        }
    }
    c.stone.wait = c.stone.wait.wrapping_add(1);
    if c.stone.wait % REST != 0 {
        return;
    }
    let mut news = None;
    if leaks {
        let block = |c: Cell| crate::circuit::at(world, c);
        s.sim.reactors.slag = c.stone.pockets.iter().copied().filter(|p| leak::cells(*p).any(|c| block(c) == block::SLAG)).collect();
        let bits = c.stone.pockets.iter().enumerate().filter(|(_, p)| leak::closed(&block, **p)).fold(0u16, |b, (i, _)| b | 1 << i);
        let before = c.story.counted(Need::Leaks);
        c.stone.closed = bits;
        if bits & !before != 0 {
            news = Some(line("Leak {} of {} is closed.").number((before | bits).count_ones()).number(POCKETS as u32));
        }
    }
    let core = ruin.core();
    if seal && length(sub(at, core.map(|v| v as f32))) < NEAR_CORE && world.is_loaded(core[0] - 16, core[2] - 16) && world.is_loaded(core[0] + 16, core[2] + 16) {
        c.stone.sealed = (shell::closed(world, core) * 100.0) as u16;
    }
    if let Some(news) = news {
        tell(s, news);
    }
}

/// Whether a finished task lets the fog lift.
pub fn after(s: &mut Stage, task: u8) {
    if task == SEALED {
        tell(s, line("The counter falls silent. Slowly the fog begins to lift."));
    }
}
