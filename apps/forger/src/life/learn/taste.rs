//! What the master digs for is what the helper brings.

use alloc::vec::Vec;

use crate::block;

/// Most a helper carries, and when it brings that home.
pub const CARRIES: u16 = 16;
pub const FULL: u16 = 8;
/// How much older sights count with every new one.
const FADES: f32 = 0.94;

/// Things that lie around in nature.
pub fn is_raw(id: block::Id) -> bool {
    matches!(
        id,
        block::WOOD_LOG | block::STONE | block::DIRT | block::GRASS | block::SAND | block::GRAVEL | block::CLAY | block::SNOW | block::SANDSTONE | block::CACTUS | block::COAL_ORE | block::IRON_ORE | block::GOLD_ORE | block::DIAMOND_ORE
    )
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Taste {
    pub list: Vec<(block::Id, f32)>,
}

impl Taste {
    pub fn saw(&mut self, id: block::Id) {
        if !is_raw(id) {
            return;
        }
        self.list.iter_mut().for_each(|t| t.1 *= FADES);
        self.list.retain(|t| t.1 > 0.02);
        match self.list.iter_mut().find(|t| t.0 == id) {
            Some(t) => t.1 += 1.0,
            None => self.list.push((id, 1.0)),
        }
    }

    /// How much something is wanted, up to one. Wood is always useful.
    pub fn of(&self, id: block::Id) -> f32 {
        let most = self.list.iter().fold(0.0f32, |m, t| m.max(t.1));
        if most < 2.5 {
            return (id == block::WOOD_LOG) as u8 as f32;
        }
        let share = self.list.iter().find(|t| t.0 == id).map_or(0.0, |t| t.1 / most);
        if share < 0.25 { 0.0 } else { share }
    }
}
