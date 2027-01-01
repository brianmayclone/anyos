//! What somebody carries, what there is to make and what it takes. Rules only;
//! `ui` draws the bag.

use crate::block;
use crate::research::Topic;

pub const HOTBAR_SLOTS: usize = 9;
pub static MATERIALS: [block::Id; 175] = [
    block::GRASS,
    block::DIRT,
    block::STONE,
    block::SAND,
    block::SANDSTONE,
    block::BASALT,
    block::OBSIDIAN,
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
    block::WORKBENCH,
    block::HELM,
    block::WHEEL,
    block::RAIL,
    block::LOCO,
    block::COACH,
    block::HOPPER,
    block::LAYER,
    block::PICKAXE,
    block::LADDER,
    block::DOOR,
    block::BED,
    block::TABLE,
    block::CHAIR,
    block::SHELF,
    block::GENERATOR,
    block::BOILER,
    block::GANTRY,
    block::SUBSTATION,
    block::EXPRESS,
    block::SALOON,
    block::POLE,
    block::FENCE,
    block::STAKE,
    block::SANDBAG,
    block::PADDOCK,
    block::HAY,
    block::WOOL,
    block::WOOLS + block::RED,
    block::WOOLS + block::ORANGE,
    block::WOOLS + block::YELLOW,
    block::WOOLS + block::GREEN,
    block::WOOLS + block::BLUE,
    block::WOOLS + block::VIOLET,
    block::WOOLS + block::PINK,
    block::WOOLS + block::WHITE,
    block::DYES + block::RED,
    block::DYES + block::ORANGE,
    block::DYES + block::YELLOW,
    block::DYES + block::GREEN,
    block::DYES + block::BLUE,
    block::DYES + block::VIOLET,
    block::DYES + block::PINK,
    block::DYES + block::WHITE,
    block::ROPE,
    block::EGG,
    block::MILK,
    block::ROD,
    block::FISH,
    block::GRILLED,
    block::CAMPFIRE,
    block::LIGHTER,
    block::BUCKET,
    block::BUCKET_FULL,
    block::BOW,
    block::ARROW,
    block::MEAT,
    block::ROAST,
    block::HIDE,
    block::FEATHER,
    block::SHED,
    block::SHED_LARGE,
    block::SHED_HUGE,
    block::CHITIN,
    block::GEL,
    block::BANDAGE,
    block::ARMOUR,
    block::LAB,
    block::ASH,
    block::SALT,
    block::SULFUR,
    block::LIME,
    block::ACID,
    block::LYE,
    block::IRON,
    block::GOLD,
    block::FERTILIZER,
    block::GUANO,
    block::LIMESTONE,
    block::FLOWSTONE,
    block::MOSS,
    block::GLOWCAP,
    block::SOAP,
    block::GEAR,
    block::SAPLING,
    block::PINE_SAPLING,
    block::POPPY,
    block::CORNFLOWER,
    block::DANDELION,
    block::DAISY,
    block::LAVENDER,
    block::MARIGOLD,
    block::FOXGLOVE,
    block::SUNFLOWER,
    block::IRIS,
    block::HEATHER,
    block::EDELWEISS,
    block::BELLFLOWER,
    block::TULIP,
    block::TANSY,
    block::SEEDS,
    block::WHEAT,
    block::BREAD,
    block::HIVE,
    block::NET,
    block::SWARM,
    block::HONEY,
    block::WAX,
    block::CANDLE,
    block::GLOWWORM,
    block::LANTERN,
    block::CEMENT,
    block::CONCRETE_WET,
    block::CONCRETE,
    block::RED_GLASS,
    block::GREEN_GLASS,
    block::AMBER_GLASS,
    block::WATER_WHEEL,
    block::BELT,
    block::RAM,
    block::PIPE,
    block::TAP,
    block::LIFT,
    block::SAIL,
    block::DESK,
    block::COUNTER,
    block::SUIT,
    block::PITCH,
    block::FUEL_ROD,
    block::CORE,
    block::PANEL,
    block::PUMP,
    block::TURBINE,
    block::GUARD,
    block::STATION,
    block::STILL,
    block::DROPS,
    block::COIL,
    block::COOLER,
    block::HEATER,
    block::VESSEL,
    block::HEART,
    block::CONSOLE,
];

/// Bit of what is known, beside the topics: the plan of the track wagon. Only
/// a campaign withholds it.
pub const PLAN: u32 = 1 << 31;

pub struct Recipe {
    pub needs: &'static [(block::Id, u16)],
    pub product: block::Id,
    pub yield_count: u16,
    /// Only beside a workbench.
    pub bench: bool,
    /// What must have been found out for it.
    pub topic: Option<Topic>,
}

impl Recipe {
    /// Whether somebody who knows these topics can make it at all.
    pub fn is_known(&self, known: u32) -> bool {
        self.topic.is_none_or(|t| known >> t as u32 & 1 == 1) && (self.product != block::LAYER || known & PLAN != 0)
    }
}

const fn by_hand(needs: &'static [(block::Id, u16)], product: block::Id, yield_count: u16) -> Recipe {
    Recipe { needs, product, yield_count, bench: false, topic: None }
}

const fn at_bench(needs: &'static [(block::Id, u16)], product: block::Id, yield_count: u16) -> Recipe {
    Recipe { needs, product, yield_count, bench: true, topic: None }
}

const fn after(topic: Topic, needs: &'static [(block::Id, u16)], product: block::Id, yield_count: u16) -> Recipe {
    Recipe { needs, product, yield_count, bench: true, topic: Some(topic) }
}

pub static RECIPES: [Recipe; 119] = [
    by_hand(&[(block::WOOD_LOG, 1)], block::WOOD_PLANKS, 4),
    by_hand(&[(block::WOOD_PLANKS, 4)], block::WORKBENCH, 1),
    by_hand(&[(block::WOOD_PLANKS, 2)], block::TORCH, 1),
    by_hand(&[(block::WOOD_PLANKS, 1), (block::COAL_ORE, 1)], block::TORCH, 4),
    at_bench(&[(block::STONE, 2)], block::BRICK, 2),
    at_bench(&[(block::SAND, 3)], block::GLASS, 1),
    at_bench(&[(block::SAND, 4)], block::SANDSTONE, 2),
    at_bench(&[(block::IRON_ORE, 1)], block::CABLE, 6),
    at_bench(&[(block::GLASS, 1), (block::CABLE, 1)], block::LAMP, 1),
    at_bench(&[(block::IRON_ORE, 1), (block::COAL_ORE, 2)], block::BATTERY, 1),
    at_bench(&[(block::IRON_ORE, 1), (block::WOOD_PLANKS, 1)], block::SWITCH, 2),
    at_bench(&[(block::COAL_ORE, 3), (block::SAND, 1)], block::CHARGE, 1),
    at_bench(&[(block::CLAY, 1), (block::CABLE, 1)], block::GATE_AND, 1),
    at_bench(&[(block::CLAY, 1), (block::CABLE, 1)], block::GATE_OR, 1),
    at_bench(&[(block::CLAY, 1), (block::CABLE, 1)], block::GATE_XOR, 1),
    at_bench(&[(block::CLAY, 1), (block::CABLE, 1)], block::GATE_NOT, 1),
    at_bench(&[(block::WOOD_PLANKS, 3), (block::IRON_ORE, 1)], block::HELM, 1),
    at_bench(&[(block::WOOD_PLANKS, 2), (block::IRON_ORE, 1)], block::WHEEL, 2),
    at_bench(&[(block::IRON_ORE, 1), (block::WOOD_PLANKS, 2)], block::RAIL, 8),
    at_bench(&[(block::IRON_ORE, 8), (block::WHEEL, 6), (block::GLASS, 1)], block::LOCO, 1),
    at_bench(&[(block::WOOD_PLANKS, 8), (block::WHEEL, 4), (block::GLASS, 2)], block::COACH, 1),
    at_bench(&[(block::IRON_ORE, 3), (block::WHEEL, 4)], block::HOPPER, 1),
    at_bench(&[(block::IRON, 60), (block::CABLE, 40), (block::WHEEL, 8)], block::LAYER, 1),
    at_bench(&[(block::IRON_ORE, 3), (block::WOOD_PLANKS, 2)], block::PICKAXE, 1),
    by_hand(&[(block::WOOD_PLANKS, 2)], block::LADDER, 4),
    at_bench(&[(block::WOOD_PLANKS, 5)], block::DOOR, 1),
    at_bench(&[(block::WOOD_PLANKS, 4), (block::LEAVES, 6)], block::BED, 1),
    by_hand(&[(block::WOOD_PLANKS, 3)], block::TABLE, 1),
    by_hand(&[(block::WOOD_PLANKS, 2)], block::CHAIR, 1),
    by_hand(&[(block::WOOD_PLANKS, 4)], block::SHELF, 1),
    at_bench(&[(block::IRON_ORE, 6), (block::CABLE, 4), (block::WHEEL, 1)], block::GENERATOR, 1),
    at_bench(&[(block::WOOD_LOG, 2), (block::CABLE, 6)], block::POLE, 2),
    at_bench(&[(block::WOOD_PLANKS, 10), (block::WOOD_LOG, 2), (block::IRON_ORE, 2)], block::WATER_WHEEL, 1),
    at_bench(&[(block::IRON_ORE, 2), (block::WHEEL, 1), (block::HIDE, 1)], block::BELT, 6),
    at_bench(&[(block::IRON_ORE, 6), (block::HIDE, 1), (block::CABLE, 2)], block::RAM, 1),
    at_bench(&[(block::IRON_ORE, 1), (block::CLAY, 1)], block::PIPE, 6),
    at_bench(&[(block::COBBLESTONE, 8), (block::CABLE, 2)], block::TAP, 1),
    at_bench(&[(block::IRON_ORE, 4), (block::CABLE, 2), (block::WOOD_PLANKS, 2)], block::LIFT, 1),
    by_hand(&[(block::WOOD_LOG, 1), (block::WOOD_PLANKS, 1)], block::FENCE, 4),
    by_hand(&[(block::WOOD_PLANKS, 3)], block::PADDOCK, 1),
    by_hand(&[(block::WOOD_PLANKS, 2)], block::STAKE, 4),
    by_hand(&[(block::SAND, 3), (block::HAY, 1)], block::SANDBAG, 4),
    by_hand(&[(block::GRASS, 2)], block::HAY, 1),
    by_hand(&[(block::WOOL, 1)], block::ROPE, 1),
    by_hand(&[(block::HAY, 2)], block::ROPE, 1),
    at_bench(&[(block::WOOD_PLANKS, 4), (block::WOOL, 3)], block::BED, 1),
    by_hand(&[(block::WOOD_PLANKS, 2), (block::ROPE, 1)], block::ROD, 1),
    by_hand(&[(block::FISH, 2), (block::COAL_ORE, 1)], block::GRILLED, 2),
    by_hand(&[(block::WOOD_LOG, 2), (block::COBBLESTONE, 3)], block::CAMPFIRE, 1),
    by_hand(&[(block::IRON_ORE, 1), (block::STONE, 1)], block::LIGHTER, 1),
    by_hand(&[(block::WOOD_PLANKS, 4), (block::ROPE, 1)], block::BUCKET, 1),
    by_hand(&[(block::WOOD_PLANKS, 3), (block::ROPE, 1)], block::BOW, 1),
    by_hand(&[(block::WOOD_PLANKS, 1), (block::STONE, 1), (block::FEATHER, 1)], block::ARROW, 4),
    at_bench(&[(block::WOOD_PLANKS, 4), (block::HIDE, 2)], block::BED, 1),
    at_bench(&[(block::WOOD_PLANKS, 4), (block::GLASS, 3), (block::IRON_ORE, 1)], block::LAB, 1),
    at_bench(&[(block::IRON, 3), (block::HIDE, 3), (block::GLASS, 1)], block::GEAR, 1),
    at_bench(&[(block::HIDE, 6), (block::IRON, 4), (block::GOLD, 2), (block::GLASS, 2)], block::SUIT, 1),
    // Better ways with what a laboratory makes.
    at_bench(&[(block::IRON, 1), (block::ACID, 2)], block::BATTERY, 4),
    at_bench(&[(block::GOLD, 1), (block::CLAY, 2)], block::GATE_AND, 4),
    at_bench(&[(block::GOLD, 1), (block::CLAY, 2)], block::GATE_NOT, 4),
    at_bench(&[(block::IRON, 1), (block::WOOD_PLANKS, 2)], block::RAIL, 16),
    at_bench(&[(block::IRON, 2), (block::WOOD_PLANKS, 2)], block::PICKAXE, 1),
    at_bench(&[(block::WOOD_PLANKS, 2), (block::HIDE, 1), (block::SALT, 1)], block::BED, 1),
    by_hand(&[(block::CEMENT, 1), (block::SAND, 2), (block::GRAVEL, 1)], block::CONCRETE_WET, 4),
    at_bench(&[(block::WOOL, 2), (block::ROPE, 1)], block::SAIL, 3),
    at_bench(&[(block::WOOD_PLANKS, 6), (block::GLASS, 1), (block::IRON_ORE, 1)], block::DESK, 1),
    after(Topic::Acids, &[(block::GLASS, 2), (block::GOLD, 1), (block::BATTERY, 1)], block::COUNTER, 1),
    after(Topic::Grid, &[(block::IRON, 10), (block::CABLE, 20), (block::GOLD, 2)], block::STATION, 1),
    after(Topic::Turbines, &[(block::IRON, 8), (block::WHEEL, 2), (block::CABLE, 4)], block::PUMP, 1),
    after(Topic::Turbines, &[(block::IRON, 24), (block::BRICK, 16), (block::CABLE, 4), (block::GLASS, 1)], block::BOILER, 1),
    after(Topic::Grid, &[(block::IRON, 4), (block::CABLE, 8), (block::GLASS, 1)], block::GANTRY, 4),
    after(Topic::Grid, &[(block::IRON, 20), (block::CABLE, 40), (block::GOLD, 4), (block::GLASS, 2)], block::SUBSTATION, 1),
    after(Topic::Grid, &[(block::IRON, 40), (block::WHEEL, 8), (block::CABLE, 60), (block::GLASS, 6), (block::GOLD, 4)], block::EXPRESS, 1),
    after(Topic::Grid, &[(block::IRON, 20), (block::WHEEL, 4), (block::GLASS, 8), (block::WOOL, 6)], block::SALOON, 1),
    after(Topic::Turbines, &[(block::IRON, 16), (block::WHEEL, 4), (block::CABLE, 12)], block::TURBINE, 1),
    after(Topic::Fuel, &[(block::PITCH, 4), (block::ACID, 2), (block::IRON, 1)], block::FUEL_ROD, 1),
    after(Topic::Fission, &[(block::IRON, 40), (block::GOLD, 8), (block::CEMENT, 24), (block::BATTERY, 4)], block::CORE, 1),
    after(Topic::Fission, &[(block::IRON, 4), (block::GOLD, 2), (block::GLASS, 2), (block::LAMP, 2)], block::PANEL, 1),
    after(Topic::Safety, &[(block::IRON, 12), (block::GOLD, 4), (block::GATE_AND, 2)], block::GUARD, 1),
    after(Topic::Magnets, &[(block::CABLE, 80), (block::GOLD, 6), (block::IRON, 12)], block::COIL, 1),
    after(Topic::Cold, &[(block::IRON, 20), (block::GLASS, 8), (block::GOLD, 4), (block::BATTERY, 4)], block::COOLER, 1),
    after(Topic::Plasma, &[(block::IRON, 16), (block::GOLD, 10), (block::CABLE, 40), (block::DIAMOND_ORE, 2)], block::HEATER, 1),
    after(Topic::HeavyWater, &[(block::GLASS, 12), (block::IRON, 8), (block::PUMP, 1)], block::STILL, 1),
    after(Topic::Plasma, &[(block::IRON, 14), (block::GLASS, 2), (block::DIAMOND_ORE, 1)], block::VESSEL, 1),
    after(Topic::Fusion, &[(block::IRON, 60), (block::CABLE, 200), (block::GOLD, 24), (block::DIAMOND_ORE, 8)], block::HEART, 1),
    after(Topic::Fusion, &[(block::PANEL, 1), (block::GOLD, 6), (block::GATE_AND, 4)], block::CONSOLE, 1),
    // Of what spiders leave behind.
    by_hand(&[(block::GEL, 1), (block::ROPE, 1)], block::BANDAGE, 2),
    at_bench(&[(block::CHITIN, 5), (block::HIDE, 2), (block::ROPE, 2)], block::ARMOUR, 1),
    at_bench(&[(block::LIMESTONE, 2)], block::BRICK, 2),
    // Colours out of flowers, and what is dyed with them.
    by_hand(&[(block::POPPY, 2)], block::DYES + block::RED, 1),
    by_hand(&[(block::CORNFLOWER, 2)], block::DYES + block::BLUE, 1),
    by_hand(&[(block::DANDELION, 2)], block::DYES + block::YELLOW, 1),
    by_hand(&[(block::DAISY, 2)], block::DYES + block::WHITE, 1),
    by_hand(&[(block::LAVENDER, 2)], block::DYES + block::VIOLET, 1),
    by_hand(&[(block::MARIGOLD, 2)], block::DYES + block::ORANGE, 1),
    by_hand(&[(block::FOXGLOVE, 2)], block::DYES + block::PINK, 1),
    by_hand(&[(block::SUNFLOWER, 2)], block::DYES + block::YELLOW, 2),
    by_hand(&[(block::IRIS, 2)], block::DYES + block::BLUE, 1),
    by_hand(&[(block::HEATHER, 2)], block::DYES + block::PINK, 1),
    by_hand(&[(block::EDELWEISS, 2)], block::DYES + block::WHITE, 1),
    by_hand(&[(block::BELLFLOWER, 2)], block::DYES + block::VIOLET, 1),
    by_hand(&[(block::TULIP, 2)], block::DYES + block::RED, 1),
    by_hand(&[(block::TANSY, 2)], block::DYES + block::YELLOW, 1),
    by_hand(&[(block::DYES + block::RED, 1), (block::DYES + block::YELLOW, 1)], block::DYES + block::ORANGE, 2),
    by_hand(&[(block::DYES + block::BLUE, 1), (block::DYES + block::YELLOW, 1)], block::DYES + block::GREEN, 2),
    by_hand(&[(block::DYES + block::RED, 1), (block::DYES + block::BLUE, 1)], block::DYES + block::VIOLET, 2),
    by_hand(&[(block::DYES + block::RED, 1), (block::DYES + block::WHITE, 1)], block::DYES + block::PINK, 2),
    by_hand(&[(block::WOOL, 4), (block::DYES + block::RED, 1)], block::WOOLS + block::RED, 4),
    by_hand(&[(block::WOOL, 4), (block::DYES + block::ORANGE, 1)], block::WOOLS + block::ORANGE, 4),
    by_hand(&[(block::WOOL, 4), (block::DYES + block::YELLOW, 1)], block::WOOLS + block::YELLOW, 4),
    by_hand(&[(block::WOOL, 4), (block::DYES + block::GREEN, 1)], block::WOOLS + block::GREEN, 4),
    by_hand(&[(block::WOOL, 4), (block::DYES + block::BLUE, 1)], block::WOOLS + block::BLUE, 4),
    by_hand(&[(block::WOOL, 4), (block::DYES + block::VIOLET, 1)], block::WOOLS + block::VIOLET, 4),
    by_hand(&[(block::WOOL, 4), (block::DYES + block::PINK, 1)], block::WOOLS + block::PINK, 4),
    by_hand(&[(block::WOOL, 4), (block::DYES + block::WHITE, 1)], block::WOOLS + block::WHITE, 4),
    // Bees and other insects.
    at_bench(&[(block::WOOD_PLANKS, 6), (block::HAY, 1)], block::HIVE, 1),
    by_hand(&[(block::WOOD_PLANKS, 2), (block::WOOL, 1)], block::NET, 1),
    by_hand(&[(block::WAX, 1), (block::ROPE, 1)], block::CANDLE, 4),
    by_hand(&[(block::GLOWWORM, 3), (block::GLASS, 1)], block::LANTERN, 1),
];

/// Recipes of one page: things of a house, or technology.
pub fn on_page(technology: bool) -> impl Iterator<Item = usize> {
    let of = |id: block::Id| matches!(block::item(id), block::CABLE..=block::GATE_NOT | block::CHARGE | block::HELM..=block::PICKAXE | block::GENERATOR | block::BOILER | block::POLE | block::LAB | block::GEAR | block::SUIT | block::ARMOUR | block::WATER_WHEEL | block::BELT | block::LIFT | block::SAIL | block::DESK..=block::TAP | block::GANTRY..=block::SALOON);
    (0..RECIPES.len()).filter(move |&i| of(RECIPES[i].product) == technology)
}

/// Whether a workbench stands in reach of somebody at `pos`.
pub fn bench_near(world: &crate::world::World, pos: crate::math::V3) -> bool {
    let [x, y, z] = crate::math::cell(pos);
    (-4..=4).any(|dx| (-4..=4).any(|dz| (-2..=3).any(|dy| world.get_block(x + dx, y + dy, z + dz) == block::WORKBENCH)))
}

pub struct Inventory {
    counts: [u16; block::KINDS],
    hotbar: [block::Id; HOTBAR_SLOTS],
    selected_slot: usize,
}

impl Inventory {
    pub fn new() -> Self {
        Self {
            counts: [0; block::KINDS],
            hotbar: [block::AIR; HOTBAR_SLOTS],
            selected_slot: 0,
        }
    }

    /// A pickaxe in the supplies is always at hand.
    pub fn tool(&self) -> block::ToolKind {
        if self.count(block::PICKAXE) > 0 { block::ToolKind::Pick } else { block::ToolKind::Hand }
    }

    pub fn count(&self, id: block::Id) -> u16 {
        self.counts.get(id as usize).copied().unwrap_or(0)
    }

    pub fn add_block(&mut self, id: block::Id) -> bool {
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
    pub fn bind(&mut self, id: block::Id) -> bool {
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

    pub fn gain(&mut self, id: block::Id, count: u16) {
        (0..count).for_each(|_| {
            self.add_block(id);
        });
    }

    /// Whether everything for it is there.
    pub fn can_craft(&self, recipe: &Recipe, bench: bool, known: u32) -> bool {
        (bench || !recipe.bench)
            && recipe.is_known(known)
            && recipe.needs.iter().all(|&(id, count)| self.count(id) >= count)
            && self.count(recipe.product).checked_add(recipe.yield_count).is_some()
    }

    /// `bench` tells whether a workbench is near, `known` what has been
    /// found out.
    pub fn craft(&mut self, index: usize, bench: bool, known: u32) -> bool {
        let Some(recipe) = RECIPES.get(index).filter(|r| self.can_craft(r, bench, known)) else {
            return false;
        };
        for &(id, count) in recipe.needs {
            self.remove(id, count);
        }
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

    /// The slot beside, whether something is in it or not.
    pub fn step_slot(&mut self, delta: i32) {
        self.selected_slot = (self.selected_slot as i32 + delta).rem_euclid(HOTBAR_SLOTS as i32) as usize;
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

    pub fn selected_block(&self) -> Option<block::Id> {
        self.slot_block(self.selected_slot)
    }

    pub fn slot_block(&self, slot: usize) -> Option<block::Id> {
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
    pub fn spend(&mut self, id: block::Id) -> bool {
        let has = self.count(id) > 0;
        if has {
            self.remove(id, 1);
        }
        has
    }

    /// Hand out up to `most` of a kind. Returns how many it were.
    pub fn hand_out(&mut self, id: block::Id, most: u16) -> u16 {
        let count = self.count(id).min(most);
        if count > 0 {
            self.remove(id, count);
        }
        count
    }

    /// Swap goods, all or nothing.
    pub fn trade(&mut self, (want, much): (block::Id, u16), (give, more): (block::Id, u16)) -> bool {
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
    pub fn receive(&mut self, counts: &[u16; block::KINDS]) {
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

    fn remove(&mut self, id: block::Id, qty: u16) {
        self.counts[id as usize] -= qty;
        if self.count(id) == 0 {
            if let Some(slot) = self.hotbar.iter_mut().find(|slot| **slot == id) {
                *slot = block::AIR;
            }
        }
    }

    pub fn counts_snapshot(&self) -> [u16; block::KINDS] {
        self.counts
    }
    pub fn hotbar_snapshot(&self) -> [block::Id; HOTBAR_SLOTS] {
        self.hotbar
    }

    pub fn restore_snapshot(
        &mut self,
        counts: [u16; block::KINDS],
        hotbar: [block::Id; HOTBAR_SLOTS],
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
