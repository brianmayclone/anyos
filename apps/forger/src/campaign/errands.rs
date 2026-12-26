//! What tasks beside the story look at: old places somebody finds, ways on
//! the water, the depth of a dive, animals of a yard and halls of machines.

use anyos_std::i18n::t;

use super::{floor3, signs, tale, Speaker};
use crate::block;
use crate::land::Kind;
use crate::math::*;
use crate::session::say;
use crate::state::GameState;
use crate::story::sheets::SHEETS;
use crate::story::tasks::Need;

/// Blocks around the player that belong to a yard.
const YARD: f32 = 32.0;
/// More than this in half a second is no sailing.
const LEAP: f32 = 40.0;
const MACHINES: [block::Id; 6] = [block::WATER_WHEEL, block::GENERATOR, block::LIFT, block::BELT, block::LAMP, block::SWITCH];

#[derive(Default)]
pub struct Errands {
    /// Since the last look of the story: metres, pages and temples.
    pub sailed: f32,
    pub pages: u16,
    pub temples: u16,
    pub herd: u16,
    pub under: u16,
    pub kinds: u16,
    /// Ripe wheat under glass, looked at now and then.
    pub glass: u16,
    wait: u8,
    /// Where somebody sailed half a second ago.
    last: Option<V3>,
}

impl Errands {
    /// The story has counted it; a part of a metre stays.
    pub fn counted(&mut self) {
        self.sailed -= self.sailed as u16 as f32;
        (self.pages, self.temples) = (0, 0);
    }
}

fn wants(s: &GameState, f: impl Fn(&Need) -> bool) -> bool {
    s.campaign.as_ref().is_some_and(|c| c.story.open().any(|t| t.needs.iter().any(&f)))
}

/// Metres of water above the eyes.
fn dive(s: &GameState, at: V3) -> u16 {
    let [x, y, z] = floor3([at[0], at[1] + crate::player::EYE_HEIGHT, at[2]]);
    (0..60).take_while(|up| s.sim.world.get_block(x, y + up, z) == block::WATER).count() as u16
}

pub fn tick(s: &mut GameState) {
    let at = crate::session::place(s);
    let sails = wants(s, |n| matches!(n, Need::Sail(_))) && s.sim.bodies.riding(crate::session::own(s)).is_some_and(|(b, _)| b.craft.as_ref().is_some_and(|c| c.is_ship()));
    let herd = if wants(s, |n| matches!(n, Need::Herd(_))) {
        s.sim.life.creatures.iter().filter(|c| c.is_animal() && c.farm.kept && !c.is_down() && length(sub(c.pos, at)) < YARD).count() as u16
    } else {
        0
    };
    let under = if wants(s, |n| matches!(n, Need::Under(_))) { dive(s, at) } else { 0 };
    let harvest = wants(s, |n| matches!(n, Need::Glass(_)));
    let kinds = if wants(s, |n| matches!(n, Need::Kinds(_))) { MACHINES.iter().filter(|id| signs::works(s, **id, floor3(at)) > 0).count() as u16 } else { 0 };
    let Some(c) = &mut s.campaign else { return };
    let e = &mut c.errands;
    (e.herd, e.under, e.kinds) = (herd, under, kinds);
    e.wait = e.wait.wrapping_add(1);
    if harvest && e.wait % 6 == 0 {
        e.glass = crate::plants::glass::harvest(&s.sim.world, floor3(at), YARD as i32);
    }
    let before = core::mem::replace(&mut e.last, sails.then_some(at));
    if let Some(before) = before.filter(|_| sails) {
        let way = length([at[0] - before[0], 0.0, at[2] - before[2]]);
        e.sailed += if way < LEAP { way } else { 0.0 };
    }
}

/// Somebody has come to an old place.
pub fn arrived(s: &mut GameState, kind: Kind) {
    let page = wants(s, |n| matches!(n, Need::Pages(_)));
    let Some(c) = &mut s.campaign else { return };
    c.errands.temples += (kind == Kind::Temple) as u16;
    if !page {
        return;
    }
    let n = c.story.counted(Need::Pages(SHEETS.len() as u16));
    c.errands.pages += 1;
    say(s, "", t("A page lies here, under a stone."));
    tale(s, Speaker::Sheet(n as u8), None);
}
