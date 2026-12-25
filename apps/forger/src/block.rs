pub const AIR: u8 = 0;
pub const STONE: u8 = 1;
pub const DIRT: u8 = 2;
pub const GRASS: u8 = 3;
pub const COBBLESTONE: u8 = 4;
pub const WOOD_PLANKS: u8 = 5;
pub const BEDROCK: u8 = 6;
pub const SAND: u8 = 7;
pub const GRAVEL: u8 = 8;
pub const WOOD_LOG: u8 = 9;
pub const LEAVES: u8 = 10;
pub const GLASS: u8 = 11;
pub const IRON_ORE: u8 = 12;
pub const COAL_ORE: u8 = 13;
pub const GOLD_ORE: u8 = 14;
pub const DIAMOND_ORE: u8 = 15;
pub const BRICK: u8 = 16;
pub const SNOW: u8 = 17;
pub const WATER: u8 = 18;
pub const CLAY: u8 = 19;
pub const TORCH: u8 = 20;

/// Explosive.
pub const CHARGE: u8 = 21;
pub const CABLE: u8 = 22;
pub const BATTERY: u8 = 23;
pub const SWITCH: u8 = 24;
pub const LAMP: u8 = 25;
pub const GATE_AND: u8 = 26;
pub const GATE_OR: u8 = 27;
pub const GATE_XOR: u8 = 28;
pub const GATE_NOT: u8 = 29;

/// Leaves of pines, green the whole year.
pub const NEEDLES: u8 = 30;
pub const SANDSTONE: u8 = 31;
pub const CACTUS: u8 = 32;
/// Many things can only be made beside one.
pub const WORKBENCH: u8 = 33;
/// Turns what is built around it into a craft.
pub const HELM: u8 = 34;
pub const WHEEL: u8 = 35;
pub const RAIL: u8 = 36;
/// Vehicles run on rails and never fill a cell.
pub const LOCO: u8 = 37;
pub const COACH: u8 = 38;
pub const HOPPER: u8 = 39;

/// Materials to own. Cells know more blocks, the states of parts below.
pub const BLOCK_COUNT: usize = 40;

pub const CABLE_ON: u8 = 64;
pub const SWITCH_ON: u8 = 65;
/// Closed and under power.
pub const SWITCH_LIVE: u8 = 66;
pub const LAMP_ON: u8 = 67;
pub const CHARGE_LIT: u8 = 68;
/// Rails lie in ten shapes, see `physics::rail`.
const RAILS: u8 = 72;
pub const RAIL_SHAPES: u8 = 10;
/// Gates: kind, direction and output, see `gate_cell`.
const GATES: u8 = 128;
const GATES_END: u8 = GATES + 32;

/// A gate in the world: which one, where it looks and whether it is on.
pub fn gate_cell(kind: u8, direction: u8, on: bool) -> u8 {
    GATES + (kind - GATE_AND) * 8 + (direction & 3) * 2 + on as u8
}

pub fn gate(id: u8) -> Option<(u8, u8, bool)> {
    let n = id.checked_sub(GATES).filter(|n| *n < 32)?;
    Some((GATE_AND + n / 8, n / 2 % 4, n % 2 == 1))
}

/// A cell after a turn to the right by quarters. Only gates have a direction.
pub fn turned(id: u8, quarters: u8) -> u8 {
    gate(id).map_or(id, |(kind, direction, on)| gate_cell(kind, direction + quarters, on))
}

/// Shape of the rail in a cell.
pub fn rail(id: u8) -> Option<u8> {
    id.checked_sub(RAILS).filter(|n| *n < RAIL_SHAPES)
}

pub fn rail_cell(shape: u8) -> u8 {
    RAILS + shape % RAIL_SHAPES
}

pub fn is_vehicle(id: u8) -> bool {
    matches!(id, LOCO | COACH | HOPPER)
}

/// The material a cell is made of.
pub fn item(id: u8) -> u8 {
    match id {
        CABLE_ON => CABLE,
        SWITCH_ON | SWITCH_LIVE => SWITCH,
        LAMP_ON => LAMP,
        CHARGE_LIT => CHARGE,
        id if rail(id).is_some() => RAIL,
        _ => gate(id).map_or(id, |(kind, ..)| kind),
    }
}

/// Whether a cell can hold this.
pub fn known(id: u8) -> bool {
    (id as usize) < BLOCK_COUNT || rail(id).is_some() || matches!(id, CABLE_ON..=CHARGE_LIT | GATES..GATES_END)
}

/// Small things on the ground that nobody bumps into.
pub fn is_slim(id: u8) -> bool {
    matches!(item(id), TORCH | CABLE | SWITCH | RAIL | GATE_AND..=GATE_NOT)
}

pub fn is_leaves(id: u8) -> bool {
    matches!(id, LEAVES | NEEDLES)
}

/// Parts of a circuit.
pub fn is_electric(id: u8) -> bool {
    matches!(item(id), CHARGE..=GATE_NOT)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToolKind {
    Hand,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MaterialKind {
    Fragile,
    Dirt,
    Wood,
    Stone,
    Metal,
    Plant,
    Utility,
    Liquid,
    Unbreakable,
}

pub const BLOCK_NAMES: [&str; BLOCK_COUNT] = [
    "Air",
    "Stone",
    "Dirt",
    "Grass",
    "Cobblestone",
    "Wood Planks",
    "Bedrock",
    "Sand",
    "Gravel",
    "Wood Log",
    "Leaves",
    "Glass",
    "Iron Ore",
    "Coal Ore",
    "Gold Ore",
    "Diamond Ore",
    "Brick",
    "Snow",
    "Water",
    "Clay",
    "Torch",
    "Explosive",
    "Cable",
    "Power cell",
    "Flip switch",
    "Lamp",
    "AND gate",
    "OR gate",
    "XOR gate",
    "NOT gate",
    "Pine needles",
    "Sandstone",
    "Cactus",
    "Crafting bench",
    "Helm",
    "Wheel",
    "Rail",
    "Steam engine",
    "Carriage",
    "Goods wagon",
];

pub fn is_solid(id: u8) -> bool {
    !matches!(id, AIR | WATER) && !is_slim(id)
}

pub fn is_transparent(id: u8) -> bool {
    matches!(id, AIR | WATER | GLASS | LEAVES | NEEDLES) || is_slim(id)
}

pub fn is_light_source(id: u8) -> bool {
    matches!(id, TORCH | LAMP_ON)
}

pub fn translucency(id: u8) -> f32 {
    match id {
        WATER => 1.0,
        LEAVES => 0.65,
        NEEDLES => 0.45,
        _ => 0.0,
    }
}

pub fn is_collectible(id: u8) -> bool {
    (id as usize) < BLOCK_COUNT && !matches!(id, AIR | WATER | BEDROCK)
}

pub fn is_breakable(id: u8) -> bool {
    known(id) && !matches!(id, AIR | WATER | BEDROCK)
}

pub fn material_kind(id: u8) -> MaterialKind {
    match item(id) {
        AIR => MaterialKind::Utility,
        CABLE | SWITCH | LAMP | GATE_AND..=GATE_NOT => MaterialKind::Fragile,
        BATTERY => MaterialKind::Stone,
        CHARGE => MaterialKind::Dirt,
        BEDROCK => MaterialKind::Unbreakable,
        WATER => MaterialKind::Liquid,
        LEAVES | NEEDLES | CACTUS | SNOW => MaterialKind::Plant,
        DIRT | GRASS | SAND | GRAVEL | CLAY => MaterialKind::Dirt,
        WOOD_PLANKS | WOOD_LOG | WORKBENCH | HELM | WHEEL | RAIL => MaterialKind::Wood,
        LOCO | COACH | HOPPER | IRON_ORE | GOLD_ORE | DIAMOND_ORE | COAL_ORE => MaterialKind::Metal,
        TORCH | GLASS => MaterialKind::Fragile,
        STONE | COBBLESTONE | BRICK => MaterialKind::Stone,
        _ => MaterialKind::Stone,
    }
}

pub fn break_time_seconds(id: u8, tool: ToolKind) -> Option<f32> {
    if !is_breakable(id) {
        return None;
    }
    let time = match (material_kind(id), tool) {
        (MaterialKind::Fragile, ToolKind::Hand) => 0.18,
        (MaterialKind::Plant, ToolKind::Hand) => 0.25,
        (MaterialKind::Dirt, ToolKind::Hand) => 0.55,
        (MaterialKind::Wood, ToolKind::Hand) => 0.95,
        (MaterialKind::Stone, ToolKind::Hand) => 1.55,
        (MaterialKind::Metal, ToolKind::Hand) => 1.95,
        (MaterialKind::Utility, _) | (MaterialKind::Liquid, _) | (MaterialKind::Unbreakable, _) => {
            return None
        }
    };
    Some(time)
}

/// Block face color (R, G, B) for HW rendering without textures.
pub fn block_color(id: u8, is_top: bool, is_bottom: bool) -> (f32, f32, f32) {
    match item(id) {
        CHARGE => (0.62, 0.52, 0.20),
        CABLE => (0.80, 0.46, 0.26),
        BATTERY => (0.28, 0.42, 0.34),
        SWITCH => (0.66, 0.70, 0.74),
        LAMP => (0.96, 0.92, 0.78),
        GATE_AND..=GATE_NOT => (0.16, 0.36, 0.30),
        STONE => (0.50, 0.50, 0.50),
        DIRT => (0.55, 0.36, 0.24),
        GRASS if is_top => (0.30, 0.65, 0.18),
        GRASS if is_bottom => (0.55, 0.36, 0.24),
        GRASS => (0.40, 0.50, 0.22), // side: brown-green
        COBBLESTONE => (0.45, 0.45, 0.45),
        WOOD_PLANKS => (0.72, 0.56, 0.35),
        BEDROCK => (0.20, 0.20, 0.20),
        SAND => (0.85, 0.80, 0.55),
        GRAVEL => (0.55, 0.52, 0.48),
        WOOD_LOG if is_top || is_bottom => (0.60, 0.48, 0.28),
        WOOD_LOG => (0.40, 0.28, 0.15),
        LEAVES => (0.20, 0.55, 0.12),
        NEEDLES => (0.14, 0.34, 0.26),
        SANDSTONE => (0.80, 0.70, 0.48),
        CACTUS => (0.27, 0.50, 0.24),
        WORKBENCH => (0.62, 0.44, 0.26),
        HELM => (0.55, 0.38, 0.22),
        WHEEL => (0.30, 0.24, 0.20),
        RAIL => (0.42, 0.38, 0.35),
        LOCO => (0.12, 0.27, 0.20),
        COACH => (0.46, 0.13, 0.12),
        HOPPER => (0.30, 0.32, 0.35),
        GLASS => (0.75, 0.85, 0.90),
        IRON_ORE => (0.58, 0.55, 0.50),
        COAL_ORE => (0.30, 0.30, 0.30),
        GOLD_ORE => (0.70, 0.65, 0.25),
        DIAMOND_ORE => (0.35, 0.70, 0.75),
        BRICK => (0.65, 0.32, 0.25),
        SNOW => (0.92, 0.95, 0.98),
        WATER => (0.20, 0.40, 0.75),
        CLAY => (0.65, 0.60, 0.58),
        TORCH => (0.95, 0.85, 0.40),
        _ => (0.80, 0.20, 0.80), // magenta = unknown
    }
}
