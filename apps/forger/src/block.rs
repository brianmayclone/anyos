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

/// Helps to break stone, from the supplies.
pub const PICKAXE: u8 = 40;
pub const LADDER: u8 = 41;
pub const DOOR: u8 = 42;
pub const BED: u8 = 43;
pub const TABLE: u8 = 44;
pub const CHAIR: u8 = 45;
pub const SHELF: u8 = 46;
/// Burns coal and feeds long lines.
pub const GENERATOR: u8 = 47;
/// The head of a mast. Masts in reach of each other hold a line.
pub const POLE: u8 = 48;
/// Keeps animals in, they do not jump over it.
pub const FENCE: u8 = 49;
/// The gate of a pasture.
pub const PADDOCK: u8 = 50;
/// A bale of hay, animals eat from it.
pub const HAY: u8 = 51;
pub const WOOL: u8 = 52;
/// Only in the supplies.
pub const ROPE: u8 = 53;
pub const EGG: u8 = 54;
pub const MILK: u8 = 55;
pub const ROD: u8 = 56;
pub const FISH: u8 = 57;
pub const GRILLED: u8 = 58;
/// Logs in a ring of stones.
pub const CAMPFIRE: u8 = 59;
/// A table with a flask over a burner.
pub const LAB: u8 = 60;

/// Small trees to plant, see `plants.rs`.
pub const SAPLING: u8 = 61;
pub const PINE_SAPLING: u8 = 62;
/// Soil turned over to sow in, dry and wet. In a bag it is earth.
pub const FIELD: u8 = 63;
pub const WET_FIELD: u8 = 82;
/// The same small trees after some time.
pub const YOUNG_OAK: u8 = 69;
pub const YOUNG_PINE: u8 = 70;
/// Wheat on a field, from the first blades to ripe ears.
const WHEATS: u8 = 83;
pub const RIPE: u8 = 6;

/// How far wheat has grown, 0 to `RIPE`.
pub fn wheat(id: u8) -> Option<u8> {
    id.checked_sub(WHEATS).filter(|n| *n <= RIPE)
}

pub fn wheat_cell(stage: u8) -> u8 {
    WHEATS + stage.min(RIPE)
}

pub fn is_field(id: u8) -> bool {
    matches!(id, FIELD | WET_FIELD)
}

pub fn is_sapling(id: u8) -> bool {
    matches!(id, SAPLING | PINE_SAPLING | YOUNG_OAK | YOUNG_PINE)
}

/// Something that grows on the ground and that nobody bumps into.
pub fn is_plant(id: u8) -> bool {
    is_sapling(id) || wheat(id).is_some()
}

/// Concrete as it is poured, and hard. See `lab/concrete.rs`.
pub const CONCRETE_WET: u8 = 90;
pub const CONCRETE: u8 = 91;
/// Glass coloured with gold, iron and sulphur.
pub const RED_GLASS: u8 = 92;
pub const GREEN_GLASS: u8 = 93;
pub const AMBER_GLASS: u8 = 94;
/// These stand in the world like the first ones, only their numbers do not
/// follow them.
const LATER: core::ops::RangeInclusive<u8> = CONCRETE_WET..=AMBER_GLASS;
const LATER_NAMES: [&str; 5] = ["Wet concrete", "Concrete", "Red glass", "Green glass", "Amber glass"];

pub fn is_glass(id: u8) -> bool {
    matches!(id, GLASS | RED_GLASS..=AMBER_GLASS)
}

/// Machines, see `machines.rs`. Belts look north, east, south or west.
pub const WATER_WHEEL: u8 = 71;
pub const LIFT: u8 = 95;
pub const BELT: u8 = 199;
const BELTS: [u8; 4] = [BELT, 200, 214, 215];

pub fn is_machine(id: u8) -> bool {
    matches!(id, WATER_WHEEL | LIFT) || BELTS.contains(&id)
}

/// Materials to own. Cells know more blocks, the states of parts below.
pub const BLOCK_COUNT: usize = 63;
/// More things that are only carried. They have numbers beyond the states.
const GOODS: u8 = 107;
/// Steel and flint.
pub const LIGHTER: u8 = GOODS;
pub const BOW: u8 = GOODS + 1;
pub const ARROW: u8 = GOODS + 2;
pub const MEAT: u8 = GOODS + 3;
pub const ROAST: u8 = GOODS + 4;
pub const HIDE: u8 = GOODS + 5;
pub const FEATHER: u8 = GOODS + 6;
pub const ASH: u8 = GOODS + 7;
pub const SALT: u8 = GOODS + 8;
pub const SULFUR: u8 = GOODS + 9;
pub const LIME: u8 = GOODS + 10;
pub const ACID: u8 = GOODS + 11;
pub const LYE: u8 = GOODS + 12;
pub const IRON: u8 = GOODS + 13;
pub const GOLD: u8 = GOODS + 14;
pub const FERTILIZER: u8 = GOODS + 15;
pub const SOAP: u8 = GOODS + 16;
/// Worn on the back, with a bottle of air. See `diving.rs`.
pub const GEAR: u8 = GOODS + 17;
/// A handful of ears: to sow, or to bake.
pub const WHEAT: u8 = GOODS + 18;
pub const BREAD: u8 = GOODS + 19;
/// Burnt lime and clay, for concrete.
pub const CEMENT: u8 = GOODS + 20;
const GOODS_END: u8 = CEMENT + 1;
/// Length of a list with a place for every material.
pub const KINDS: usize = BELT as usize + 1;
/// The first ones have a tile of their own in the atlas.
pub const PAINTED: u8 = 40;

pub const CABLE_ON: u8 = 64;
pub const SWITCH_ON: u8 = 65;
/// Closed and under power.
pub const SWITCH_LIVE: u8 = 66;
pub const LAMP_ON: u8 = 67;
pub const CHARGE_LIT: u8 = 68;
/// Rails lie in many shapes, see `physics::rail`. The first ten, then the
/// pieces of long ramps.
const RAILS: u8 = 72;
const FIRST_RAILS: u8 = 10;
const RAMPS: u8 = 216;
pub const RAIL_SHAPES: u8 = FIRST_RAILS + 32;
/// Gates of pastures: direction and whether they are open.
const PADDOCKS: u8 = 96;
const PADDOCKS_END: u8 = PADDOCKS + 8;
/// Bales with three, two and one of four portions left.
const BALES: u8 = 104;
const BALES_END: u8 = BALES + 3;
/// Gates: kind, direction and output, see `gate_cell`.
const GATES: u8 = 128;
const GATES_END: u8 = GATES + 32;

/// Doors: half, direction and whether they are open.
const DOORS: u8 = 160;
/// Beds: half and direction. Then others that only have a direction.
const BEDS: u8 = 176;
const LADDERS: u8 = 184;
const CHAIRS: u8 = 188;
const SHELVES: u8 = 192;
/// Under power: the head of a mast, and its shaft without and with it.
pub const POLE_ON: u8 = 196;
pub const SHAFT: u8 = 197;
pub const SHAFT_ON: u8 = 198;
/// A generator with one to eight pieces of coal.
const FUEL: u8 = 200;
pub const TANK: u8 = 8;
/// Old chests, only found: direction, closed and open.
pub const CHEST: u8 = 248;
const CHESTS_OPEN: u8 = CHEST + 4;
/// A campfire with one to four logs in flames, and what is left of it.
const CAMPS: u8 = 209;
pub const LOGS: u8 = 4;
pub const ASHES: u8 = CAMPS + LOGS;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Logs {
    Fresh,
    Burning(u8),
    Ashes,
}

pub fn logs(id: u8) -> Option<Logs> {
    match id {
        CAMPFIRE => Some(Logs::Fresh),
        CAMPS..ASHES => Some(Logs::Burning(id - CAMPS + 1)),
        ASHES => Some(Logs::Ashes),
        _ => None,
    }
}

pub fn burning(logs: u8) -> u8 {
    CAMPS + logs.clamp(1, LOGS) - 1
}

/// The name of a material.
pub fn name(id: u8) -> &'static str {
    const NAMES: [&str; (GOODS_END - GOODS) as usize] = ["Fire steel", "Bow", "Arrow", "Raw meat", "Roast meat", "Animal hide", "Feather", "Wood ash", "Salt", "Sulphur", "Quicklime", "Acid", "Lye", "Pure iron", "Pure gold", "Fertilizer", "Soap", "Diving gear", "Wheat", "Bread", "Cement"];
    let goods = || NAMES.get(id.checked_sub(GOODS)? as usize);
    let later = || LATER_NAMES.get(id.checked_sub(CONCRETE_WET)? as usize);
    match item(id) {
        CHEST => return "Old chest",
        WATER_WHEEL => return "Water wheel",
        LIFT => return "Lift",
        BELT => return "Conveyor belt",
        _ => {}
    }
    BLOCK_NAMES.get(id as usize).or_else(later).or_else(goods).copied().unwrap_or("")
}

/// A piece of furniture as a cell knows it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Set {
    pub item: u8,
    pub direction: u8,
    /// The upper half of a door, the head of a bed.
    pub second: bool,
    pub open: bool,
}

pub fn set(id: u8) -> Option<Set> {
    let of = |item, n: u8, second, open| Some(Set { item, direction: n & 3, second, open });
    match id {
        CHEST.. => of(CHEST, id - CHEST, false, id >= CHESTS_OPEN),
        PADDOCKS..PADDOCKS_END => of(PADDOCK, (id - PADDOCKS) >> 1, false, id & 1 == 1),
        DOORS..BEDS => of(DOOR, (id - DOORS) >> 1, id - DOORS >= 8, id & 1 == 1),
        BEDS..LADDERS => of(BED, id - BEDS, id - BEDS >= 4, false),
        LADDERS..CHAIRS => of(LADDER, id - LADDERS, false, false),
        CHAIRS..SHELVES => of(CHAIR, id - CHAIRS, false, false),
        SHELVES..POLE_ON => of(SHELF, id - SHELVES, false, false),
        id if BELTS.contains(&id) => of(BELT, BELTS.iter().position(|b| *b == id)? as u8, false, false),
        _ => None,
    }
}

pub fn set_cell(set: Set) -> u8 {
    let (d, second) = (set.direction & 3, set.second as u8);
    match set.item {
        PADDOCK => PADDOCKS + d * 2 + set.open as u8,
        CHEST => CHEST + d + set.open as u8 * 4,
        DOOR => DOORS + second * 8 + d * 2 + set.open as u8,
        BED => BEDS + second * 4 + d,
        LADDER => LADDERS + d,
        CHAIR => CHAIRS + d,
        SHELF => SHELVES + d,
        BELT => BELTS[d as usize],
        item => item,
    }
}

/// Pieces of coal in a generator.
pub fn fuel(id: u8) -> Option<u8> {
    if id == GENERATOR { Some(0) } else { id.checked_sub(FUEL).filter(|n| (1..=TANK).contains(n)) }
}

pub fn fueled(pieces: u8) -> u8 {
    if pieces == 0 { GENERATOR } else { FUEL + pieces.min(TANK) }
}

pub fn is_pole(id: u8) -> bool {
    matches!(id, POLE | POLE_ON)
}

/// Portions left in a bale of hay.
pub fn portions(id: u8) -> Option<u8> {
    match id {
        HAY => Some(4),
        BALES..BALES_END => Some(3 - (id - BALES)),
        _ => None,
    }
}

/// A bale after a meal.
pub fn nibbled(id: u8) -> u8 {
    match portions(id) {
        Some(4) => BALES,
        Some(n @ 2..) => BALES + 4 - n,
        Some(_) => AIR,
        None => id,
    }
}

/// Things to carry that never stand in the world.
pub fn is_carried(id: u8) -> bool {
    matches!(id, PICKAXE | ROPE | EGG | MILK | ROD | FISH | GRILLED | GOODS..GOODS_END)
}

/// What keeps animals from going on, though it is only one block high.
pub fn is_barrier(id: u8) -> bool {
    match item(id) {
        FENCE => true,
        PADDOCK => !set(id).is_some_and(|s| s.open),
        _ => false,
    }
}

/// Whether something is left of a cell that is broken. Things of several
/// cells count once.
pub fn yields(id: u8) -> bool {
    !matches!(id, CHEST.. | SHAFT | SHAFT_ON | BALES..BALES_END | CAMPS..=ASHES) && !set(id).is_some_and(|s| s.second)
}

/// Things with a shape of their own that stand in a room.
pub fn is_furniture(id: u8) -> bool {
    matches!(item(id), LADDER..=HAY | CAMPFIRE | LAB | CHEST | WATER_WHEEL | LIFT | BELT)
}

/// Not a full cube.
pub fn is_shaped(id: u8) -> bool {
    is_slim(id) || is_furniture(id) || is_field(id)
}

/// A gate in the world: which one, where it looks and whether it is on.
pub fn gate_cell(kind: u8, direction: u8, on: bool) -> u8 {
    GATES + (kind - GATE_AND) * 8 + (direction & 3) * 2 + on as u8
}

pub fn gate(id: u8) -> Option<(u8, u8, bool)> {
    let n = id.checked_sub(GATES).filter(|n| *n < 32)?;
    Some((GATE_AND + n / 8, n / 2 % 4, n % 2 == 1))
}

/// A cell after a turn to the right by quarters.
pub fn turned(id: u8, quarters: u8) -> u8 {
    if let Some(s) = set(id) {
        return set_cell(Set { direction: s.direction + quarters, ..s });
    }
    gate(id).map_or(id, |(kind, direction, on)| gate_cell(kind, direction + quarters, on))
}

/// The first piece of the long ramps: four directions of eight pieces, each
/// an eighth higher than the one before.
pub const RAMP: u8 = 10;
pub const PIECES: u8 = 8;

/// The piece of a ramp that goes up to side `to`.
pub fn rail_ramp(to: usize, piece: u8) -> u8 {
    RAMP + to as u8 * PIECES + piece
}

/// Shape of the rail in a cell.
pub fn rail(id: u8) -> Option<u8> {
    let first = id.checked_sub(RAILS).filter(|n| *n < FIRST_RAILS);
    first.or_else(|| id.checked_sub(RAMPS).filter(|n| *n < 32).map(|n| n + FIRST_RAILS))
}

pub fn rail_cell(shape: u8) -> u8 {
    let shape = shape % RAIL_SHAPES;
    if shape < FIRST_RAILS { RAILS + shape } else { RAMPS + (shape - FIRST_RAILS) }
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
        POLE_ON | SHAFT | SHAFT_ON => POLE,
        FIELD | WET_FIELD => DIRT,
        YOUNG_OAK => SAPLING,
        YOUNG_PINE => PINE_SAPLING,
        id if wheat(id).is_some() => WHEAT,
        id if set(id).is_some() => set(id).map_or(id, |s| s.item),
        id if fuel(id).is_some() => GENERATOR,
        BALES..BALES_END => HAY,
        CAMPS..=ASHES => CAMPFIRE,
        id if rail(id).is_some() => RAIL,
        _ => gate(id).map_or(id, |(kind, ..)| kind),
    }
}

/// Whether a cell can hold this.
pub fn known(id: u8) -> bool {
    (id as usize) < BLOCK_COUNT && !is_carried(id)
        || rail(id).is_some()
        || fuel(id).is_some()
        || is_field(id)
        || is_plant(id)
        || LATER.contains(&id)
        || is_machine(id)
        || matches!(id, CABLE_ON..=CHARGE_LIT | PADDOCKS..BALES_END | GATES..GATES_END | DOORS..=SHAFT_ON | CAMPS..=ASHES | CHEST..)
}

/// Small things on the ground that nobody bumps into.
pub fn is_slim(id: u8) -> bool {
    matches!(item(id), TORCH | CABLE | SWITCH | RAIL | GATE_AND..=GATE_NOT | SAPLING | PINE_SAPLING | WHEAT)
}

pub fn is_leaves(id: u8) -> bool {
    matches!(id, LEAVES | NEEDLES)
}

/// Parts of a circuit.
pub fn is_electric(id: u8) -> bool {
    matches!(item(id), CHARGE..=GATE_NOT | GENERATOR | POLE | WATER_WHEEL | LIFT | BELT)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToolKind {
    Hand,
    Pick,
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
    "Pickaxe",
    "Ladder",
    "Door",
    "Bed",
    "Table",
    "Chair",
    "Shelf",
    "Generator",
    "Power pole",
    "Fence",
    "Pasture gate",
    "Hay",
    "Wool",
    "Rope",
    "Egg",
    "Milk",
    "Fishing rod",
    "Fish",
    "Grilled fish",
    "Campfire",
    "Laboratory",
    "Oak sapling",
    "Pine sapling",
];

pub fn is_solid(id: u8) -> bool {
    match item(id) {
        AIR | WATER | LADDER | BED | CHAIR | CAMPFIRE | WATER_WHEEL => false,
        DOOR | PADDOCK => !set(id).is_some_and(|s| s.open),
        _ => !is_slim(id),
    }
}

pub fn is_transparent(id: u8) -> bool {
    matches!(id, AIR | WATER | LEAVES | NEEDLES) || is_glass(id) || is_shaped(id)
}

pub fn is_light_source(id: u8) -> bool {
    matches!(id, TORCH | LAMP_ON | CAMPS..ASHES)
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
    ((id as usize) < BLOCK_COUNT || (GOODS..GOODS_END).contains(&id) || LATER.contains(&id) || matches!(id, WATER_WHEEL | LIFT | BELT)) && !matches!(id, AIR | WATER | BEDROCK)
}

pub fn is_breakable(id: u8) -> bool {
    // A closed chest is opened first.
    known(id) && !matches!(id, AIR | WATER | BEDROCK | CHEST..CHESTS_OPEN)
}

pub fn material_kind(id: u8) -> MaterialKind {
    match item(id) {
        AIR => MaterialKind::Utility,
        CABLE | SWITCH | LAMP | GATE_AND..=GATE_NOT => MaterialKind::Fragile,
        BATTERY => MaterialKind::Stone,
        CHARGE => MaterialKind::Dirt,
        BEDROCK => MaterialKind::Unbreakable,
        WATER => MaterialKind::Liquid,
        LEAVES | NEEDLES | CACTUS | SNOW | HAY | WOOL | ROPE | SAPLING | PINE_SAPLING | WHEAT => MaterialKind::Plant,
        DIRT | GRASS | SAND | GRAVEL | CLAY | CONCRETE_WET => MaterialKind::Dirt,
        WOOD_PLANKS | WOOD_LOG | WORKBENCH | HELM | WHEEL | RAIL | LADDER..=SHELF | CHEST | CAMPFIRE | LAB | POLE | FENCE | PADDOCK | WATER_WHEEL => MaterialKind::Wood,
        LOCO | COACH | HOPPER | GENERATOR | LIFT | BELT | PICKAXE | IRON_ORE | GOLD_ORE | DIAMOND_ORE | COAL_ORE => MaterialKind::Metal,
        TORCH | GLASS | RED_GLASS..=AMBER_GLASS => MaterialKind::Fragile,
        STONE | COBBLESTONE | BRICK => MaterialKind::Stone,
        _ => MaterialKind::Stone,
    }
}

pub fn break_time_seconds(id: u8, tool: ToolKind) -> Option<f32> {
    if !is_breakable(id) {
        return None;
    }
    let time = match (material_kind(id), tool) {
        (MaterialKind::Stone | MaterialKind::Metal, ToolKind::Pick) => 0.5,
        (MaterialKind::Dirt, ToolKind::Pick) => 0.4,
        (MaterialKind::Fragile, _) => 0.18,
        (MaterialKind::Plant, _) => 0.25,
        (MaterialKind::Dirt, ToolKind::Hand) => 0.55,
        (MaterialKind::Wood, _) => 0.95,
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
        HOPPER | GENERATOR | PICKAXE | LIFT | BELT => (0.30, 0.32, 0.35),
        LADDER | DOOR | TABLE | CHAIR | SHELF | WATER_WHEEL => (0.72, 0.56, 0.35),
        BED => (0.72, 0.24, 0.22),
        POLE | FENCE | PADDOCK => (0.40, 0.28, 0.15),
        HAY | ROPE => (0.80, 0.66, 0.32),
        WOOL | EGG | MILK => (0.92, 0.90, 0.84),
        ROD => (0.62, 0.44, 0.26),
        FISH => (0.55, 0.62, 0.66),
        GRILLED => (0.50, 0.32, 0.18),
        SAPLING => (0.24, 0.56, 0.16),
        PINE_SAPLING => (0.14, 0.34, 0.26),
        WHEAT => (0.84, 0.68, 0.30),
        BREAD => (0.62, 0.40, 0.20),
        GLASS => (0.75, 0.85, 0.90),
        CONCRETE_WET => (0.40, 0.40, 0.38),
        CONCRETE => (0.66, 0.65, 0.62),
        RED_GLASS => (0.80, 0.16, 0.18),
        GREEN_GLASS => (0.22, 0.62, 0.34),
        AMBER_GLASS => (0.88, 0.58, 0.16),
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
