use crate::block;

pub const HOTBAR_SLOTS: usize = 9;
pub const MATERIALS: [u8; 30] = [
    block::GRASS,
    block::DIRT,
    block::STONE,
    block::SAND,
    block::SANDSTONE,
    block::GRAVEL,
    block::CLAY,
    block::WOOD_LOG,
    block::LEAVES,
    block::NEEDLES,
    block::CACTUS,
    block::WOOD_PLANKS,
    block::BRICK,
    block::COBBLESTONE,
    block::GLASS,
    block::COAL_ORE,
    block::IRON_ORE,
    block::GOLD_ORE,
    block::DIAMOND_ORE,
    block::SNOW,
    block::TORCH,
    block::LAMP,
    block::BATTERY,
    block::CABLE,
    block::SWITCH,
    block::GATE_AND,
    block::GATE_OR,
    block::GATE_XOR,
    block::GATE_NOT,
    block::CHARGE,
];

pub struct Recipe {
    pub ingredient: u8,
    pub cost: u16,
    pub product: u8,
    pub yield_count: u16,
}

pub const RECIPES: [Recipe; 13] = [
    Recipe {
        ingredient: block::WOOD_LOG,
        cost: 1,
        product: block::WOOD_PLANKS,
        yield_count: 4,
    },
    Recipe {
        ingredient: block::STONE,
        cost: 2,
        product: block::BRICK,
        yield_count: 2,
    },
    Recipe {
        ingredient: block::SAND,
        cost: 3,
        product: block::GLASS,
        yield_count: 1,
    },
    Recipe {
        ingredient: block::WOOD_PLANKS,
        cost: 2,
        product: block::TORCH,
        yield_count: 1,
    },
    Recipe { ingredient: block::SAND, cost: 2, product: block::LAMP, yield_count: 1 },
    Recipe { ingredient: block::IRON_ORE, cost: 1, product: block::CABLE, yield_count: 6 },
    Recipe { ingredient: block::GOLD_ORE, cost: 1, product: block::BATTERY, yield_count: 1 },
    Recipe { ingredient: block::IRON_ORE, cost: 1, product: block::SWITCH, yield_count: 2 },
    Recipe { ingredient: block::CLAY, cost: 1, product: block::GATE_AND, yield_count: 1 },
    Recipe { ingredient: block::CLAY, cost: 1, product: block::GATE_OR, yield_count: 1 },
    Recipe { ingredient: block::CLAY, cost: 1, product: block::GATE_XOR, yield_count: 1 },
    Recipe { ingredient: block::CLAY, cost: 1, product: block::GATE_NOT, yield_count: 1 },
    Recipe { ingredient: block::COAL_ORE, cost: 3, product: block::CHARGE, yield_count: 1 },
];

pub struct Inventory {
    counts: [u16; block::BLOCK_COUNT],
    hotbar: [u8; HOTBAR_SLOTS],
    selected_slot: usize,
}

impl Inventory {
    pub fn new() -> Self {
        Self {
            counts: [0; block::BLOCK_COUNT],
            hotbar: [block::AIR; HOTBAR_SLOTS],
            selected_slot: 0,
        }
    }

    pub fn count(&self, id: u8) -> u16 {
        self.counts.get(id as usize).copied().unwrap_or(0)
    }

    pub fn add_block(&mut self, id: u8) -> bool {
        if !block::is_collectible(id) || self.count(id) == u16::MAX {
            return false;
        }
        self.counts[id as usize] += 1;
        if !self.hotbar.contains(&id) {
            if self.selected_block().is_none() {
                self.hotbar[self.selected_slot] = id;
            } else if let Some(slot) = self.hotbar.iter_mut().find(|slot| **slot == block::AIR) {
                *slot = id;
            }
        }
        true
    }

    /// The hotbar stores references to stacks. Rebinding swaps a previous
    /// reference and never destroys or duplicates the underlying items.
    pub fn bind(&mut self, id: u8) -> bool {
        if self.count(id) == 0 || !block::is_collectible(id) {
            return false;
        }
        if let Some(index) = self.hotbar.iter().position(|&slot| slot == id) {
            self.hotbar.swap(self.selected_slot, index);
        } else {
            self.hotbar[self.selected_slot] = id;
        }
        true
    }

    pub fn craft(&mut self, index: usize) -> bool {
        let Some(recipe) = RECIPES.get(index) else {
            return false;
        };
        if self.count(recipe.ingredient) < recipe.cost
            || self
                .count(recipe.product)
                .checked_add(recipe.yield_count)
                .is_none()
        {
            return false;
        }
        self.remove(recipe.ingredient, recipe.cost);
        for _ in 0..recipe.yield_count {
            self.add_block(recipe.product);
        }
        true
    }

    pub fn selected_slot(&self) -> usize {
        self.selected_slot
    }

    pub fn set_selected_slot(&mut self, slot: usize) {
        self.selected_slot = slot.min(HOTBAR_SLOTS - 1);
    }

    pub fn select_next_filled(&mut self, delta: i32) {
        let dir = delta.signum();
        for step in 1..=HOTBAR_SLOTS {
            let idx = ((self.selected_slot as i32 + dir * step as i32)
                .rem_euclid(HOTBAR_SLOTS as i32)) as usize;
            if self.slot_count(idx) > 0 {
                self.selected_slot = idx;
                return;
            }
        }
    }

    pub fn selected_block(&self) -> Option<u8> {
        self.slot_block(self.selected_slot)
    }

    pub fn slot_block(&self, slot: usize) -> Option<u8> {
        let id = *self.hotbar.get(slot)?;
        (self.count(id) != 0).then_some(id)
    }

    pub fn slot_count(&self, slot: usize) -> u16 {
        self.slot_block(slot).map_or(0, |id| self.count(id))
    }

    pub fn consume_selected(&mut self) -> bool {
        let Some(id) = self.selected_block() else {
            return false;
        };
        self.remove(id, 1);
        true
    }

    /// Take one block of a kind, whatever is in hand.
    pub fn spend(&mut self, id: u8) -> bool {
        let has = self.count(id) > 0;
        if has {
            self.remove(id, 1);
        }
        has
    }

    /// Swap goods, all or nothing.
    pub fn trade(&mut self, (want, much): (u8, u16), (give, more): (u8, u16)) -> bool {
        let fits = self.count(give).checked_add(more).is_some();
        if self.count(want) < much || !fits {
            return false;
        }
        self.remove(want, much);
        for _ in 0..more {
            self.add_block(give);
        }
        true
    }

    /// Take over counts from outside and keep the order of the hotbar.
    pub fn receive(&mut self, counts: &[u16; block::BLOCK_COUNT]) {
        for id in MATERIALS {
            let (have, want) = (self.count(id), counts[id as usize]);
            if want == 0 && have > 0 {
                self.remove(id, have);
            } else if want > 0 {
                self.counts[id as usize] = want - 1;
                self.add_block(id);
            }
        }
    }

    fn remove(&mut self, id: u8, qty: u16) {
        self.counts[id as usize] -= qty;
        if self.count(id) == 0 {
            if let Some(slot) = self.hotbar.iter_mut().find(|slot| **slot == id) {
                *slot = block::AIR;
            }
        }
    }

    pub fn counts_snapshot(&self) -> [u16; block::BLOCK_COUNT] {
        self.counts
    }
    pub fn hotbar_snapshot(&self) -> [u8; HOTBAR_SLOTS] {
        self.hotbar
    }

    pub fn restore_snapshot(
        &mut self,
        counts: [u16; block::BLOCK_COUNT],
        hotbar: [u8; HOTBAR_SLOTS],
        selected_slot: usize,
    ) {
        *self = Self::new();
        for id in MATERIALS {
            self.counts[id as usize] = counts[id as usize];
        }
        for (i, id) in hotbar.into_iter().enumerate() {
            if self.count(id) > 0 && !self.hotbar.contains(&id) {
                self.hotbar[i] = id;
            }
        }
        self.set_selected_slot(selected_slot);
    }
}
