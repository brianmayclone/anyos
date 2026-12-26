//! The company's plant in the story: it comes into the land while nobody is
//! near, fog lies around it, and its diaries can be read.

use anyos_std::i18n::t;

use super::{tale, Speaker};
use crate::land::ruin::{Ruin, WIDE};
use crate::math::*;
use crate::physics::Cell;
use crate::session::say;
use crate::state::GameState;
use crate::story::tasks::STAKES;
use crate::world::World;

/// The fog is thick up to here, and ends there.
const THICK: f32 = 70.0;
const ENDS: f32 = 210.0;

#[derive(Default)]
pub struct Site {
    pub ruin: Option<Ruin>,
    /// The land as it was, while the plan is laid over it, and how much of it
    /// is known already.
    paper: Option<(World, i32)>,
    /// Diaries that were read, a bit for each.
    pub read: u16,
}

/// The plant is somewhere from the moment both ways to the north are marked.
fn exists(s: &GameState) -> bool {
    s.campaign.as_ref().is_some_and(|c| c.story.is_done(STAKES))
}

pub fn tick(s: &mut GameState) {
    if !exists(s) {
        return;
    }
    let Some(c) = &mut s.campaign else { return };
    let world = &mut s.sim.world;
    if c.site.ruin.is_none() {
        c.site.ruin = Ruin::of(&world.lines);
    }
    let Some(ruin) = c.site.ruin else { return };
    let core = ruin.core();
    if world.modifications.contains_key(&(core[0], core[1], core[2])) {
        c.site.paper = None;
        return;
    }
    // A ring of the old land every time, so that no picture has to wait.
    let (paper, ring) = c.site.paper.get_or_insert_with(|| (World::with_land(world.seed, world.land), 0));
    paper.ensure_chunks_around(core[0], core[2], *ring);
    if *ring * 16 < WIDE + 16 {
        *ring += 1;
        return;
    }
    let cells = ruin.cells(&|x, z| paper.height(x, z), &|[x, y, z]| paper.get_block(x, y, z));
    anyos_std::println!("forger: the plant stands at {:?}, {} cells", ruin.middle, cells.len());
    world.lay(&cells);
    c.site.paper = None;
}

/// How thick the fog of the plant is at a place, 0 to 1.
pub fn mist(s: &GameState, at: V3) -> f32 {
    let Some((ruin, left)) = s.campaign.as_ref().and_then(|c| Some((c.site.ruin?, c.stone.fog()))) else { return 0.0 };
    let [x, y, z] = ruin.middle.map(|v| v as f32);
    let far = length(sub(at, [x, y, z]));
    let k = ((ENDS - far) / (ENDS - THICK)).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k) * left
}

/// Open the diary in a cell.
pub fn read(s: &mut GameState, at: Cell) {
    let page = s.campaign.as_ref().and_then(|c| c.site.ruin).and_then(|r| r.journals().iter().position(|j| *j == at));
    let Some(page) = page else { return say(s, "", t("The ink has run. Nothing can be read any more.")) };
    if let Some(c) = &mut s.campaign {
        c.site.read |= 1 << page;
    }
    super::look(s);
    tale(s, Speaker::Page(page as u8), None);
    if let Some(sound) = &mut s.sound {
        sound.near(crate::audio::sounds::PICK_UP, 0.6);
    }
}
