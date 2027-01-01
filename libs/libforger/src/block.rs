//! All blocks and things by number, and what is true for each of them: name,
//! material, whether it is solid, gives light or can be carried. Rules only. The
//! tool that paints the textures uses this file as well.

/// The number of a block or a thing. Numbers below 256 were all there was
/// until every one of them had a meaning; saves keep them as they are.
pub type Id = u16;

pub const AIR: Id = 0;
pub const STONE: Id = 1;
pub const DIRT: Id = 2;
pub const GRASS: Id = 3;
pub const COBBLESTONE: Id = 4;
pub const WOOD_PLANKS: Id = 5;
pub const BEDROCK: Id = 6;
pub const SAND: Id = 7;
pub const GRAVEL: Id = 8;
pub const WOOD_LOG: Id = 9;
pub const LEAVES: Id = 10;
pub const GLASS: Id = 11;
pub const IRON_ORE: Id = 12;
pub const COAL_ORE: Id = 13;
pub const GOLD_ORE: Id = 14;
pub const DIAMOND_ORE: Id = 15;
pub const BRICK: Id = 16;
pub const SNOW: Id = 17;
pub const WATER: Id = 18;
pub const CLAY: Id = 19;
pub const TORCH: Id = 20;

/// Explosive.
pub const CHARGE: Id = 21;
pub const CABLE: Id = 22;
pub const BATTERY: Id = 23;
pub const SWITCH: Id = 24;
pub const LAMP: Id = 25;
pub const GATE_AND: Id = 26;
pub const GATE_OR: Id = 27;
pub const GATE_XOR: Id = 28;
pub const GATE_NOT: Id = 29;

/// Leaves of pines, green the whole year.
pub const NEEDLES: Id = 30;
pub const SANDSTONE: Id = 31;
pub const CACTUS: Id = 32;
/// Many things can only be made beside one.
pub const WORKBENCH: Id = 33;
/// Turns what is built around it into a craft.
pub const HELM: Id = 34;
pub const WHEEL: Id = 35;
pub const RAIL: Id = 36;
/// Vehicles run on rails and never fill a cell.
pub const LOCO: Id = 37;
pub const COACH: Id = 38;
pub const HOPPER: Id = 39;

/// Helps to break stone, from the supplies.
pub const PICKAXE: Id = 40;
pub const LADDER: Id = 41;
pub const DOOR: Id = 42;
pub const BED: Id = 43;
pub const TABLE: Id = 44;
pub const CHAIR: Id = 45;
pub const SHELF: Id = 46;
/// Burns coal and feeds long lines.
pub const GENERATOR: Id = 47;
/// The head of a mast. Masts in reach of each other hold a line.
pub const POLE: Id = 48;
/// Keeps animals in, they do not jump over it.
pub const FENCE: Id = 49;
/// The gate of a pasture.
pub const PADDOCK: Id = 50;
/// A bale of hay, animals eat from it.
pub const HAY: Id = 51;
pub const WOOL: Id = 52;
/// Only in the supplies.
pub const ROPE: Id = 53;
pub const EGG: Id = 54;
pub const MILK: Id = 55;
pub const ROD: Id = 56;
pub const FISH: Id = 57;
pub const GRILLED: Id = 58;
/// Logs in a ring of stones.
pub const CAMPFIRE: Id = 59;
/// A table with a flask over a burner.
pub const LAB: Id = 60;

/// Small trees to plant, see `plants.rs`.
pub const SAPLING: Id = 61;
pub const PINE_SAPLING: Id = 62;
/// Soil turned over to sow in, dry and wet. In a bag it is earth.
pub const FIELD: Id = 63;
pub const WET_FIELD: Id = 82;
/// The same small trees after some time.
pub const YOUNG_OAK: Id = 69;
pub const YOUNG_PINE: Id = 70;
/// Wheat on a field, from the first blades to ripe ears.
const WHEATS: Id = 83;
pub const RIPE: u8 = 6;

/// How far a number is behind the first of its row.
#[inline]
fn past(id: Id, first: Id) -> Option<u8> {
    id.checked_sub(first).and_then(|n| u8::try_from(n).ok())
}

/// How far wheat has grown, 0 to `RIPE`.
#[inline]
pub fn wheat(id: Id) -> Option<u8> {
    past(id, WHEATS).filter(|n| *n <= RIPE)
}

#[inline]
pub fn wheat_cell(stage: u8) -> Id {
    WHEATS + stage.min(RIPE) as Id
}

#[inline]
pub fn is_field(id: Id) -> bool {
    matches!(id, FIELD | WET_FIELD)
}

#[inline]
pub fn is_sapling(id: Id) -> bool {
    matches!(id, SAPLING | PINE_SAPLING | YOUNG_OAK | YOUNG_PINE)
}

/// Something that grows on the ground and that nobody bumps into.
#[inline]
pub fn is_plant(id: Id) -> bool {
    is_sapling(id) || is_flower(id) || id == SPROUT || wheat(id).is_some()
}

/// Concrete as it is poured, and hard. See `lab/concrete.rs`.
pub const CONCRETE_WET: Id = 90;
pub const CONCRETE: Id = 91;
/// Glass coloured with gold, iron and sulphur.
pub const RED_GLASS: Id = 92;
pub const GREEN_GLASS: Id = 93;
pub const AMBER_GLASS: Id = 94;
/// These stand in the world like the first ones, only their numbers do not
/// follow them.
const LATER: core::ops::RangeInclusive<Id> = CONCRETE_WET..=AMBER_GLASS;
const LATER_NAMES: [&str; 5] = ["Wet concrete", "Concrete", "Red glass", "Green glass", "Amber glass"];

#[inline]
pub fn is_glass(id: Id) -> bool {
    matches!(id, GLASS | RED_GLASS..=AMBER_GLASS)
}

/// Machines, see `machines.rs`. Belts look north, east, south or west.
pub const WATER_WHEEL: Id = 71;
pub const LIFT: Id = 95;
pub const BELT: Id = 199;
const BELTS: [Id; 4] = [BELT, 200, 214, 215];

#[inline]
pub fn is_machine(id: Id) -> bool {
    matches!(id, WATER_WHEEL | LIFT | RAM | TAP) || BELTS.contains(&id)
}

/// Cloth for ships, see `physics/rig.rs`. It has a direction.
pub const SAIL: Id = 256;
const SAILS_END: Id = SAIL + 4;

/// Here people find things out, see `research.rs`.
pub const DESK: Id = SAILS_END;
/// Glows deep in the rock, see `sim/science.rs`.
pub const PITCH: Id = DESK + 1;
/// Parts of a nuclear plant, see `sim/plant.rs`: the core at rest, at work,
/// and what is left of it after the worst.
pub const CORE: Id = DESK + 2;
pub const CORE_ON: Id = DESK + 3;
pub const MELT: Id = DESK + 4;
pub const PUMP: Id = DESK + 5;
pub const TURBINE: Id = DESK + 6;
pub const PANEL: Id = DESK + 7;
/// Lets the rods fall by itself.
pub const GUARD: Id = DESK + 8;
/// Hands power to a village, without and with enough of it.
pub const STATION: Id = DESK + 9;
pub const STATION_ON: Id = DESK + 10;
/// Clicks where something radiates. Only carried, like the rods of fuel.
pub const COUNTER: Id = DESK + 11;
pub const FUEL_ROD: Id = DESK + 12;
/// Parts of a Tokamak, see `sim/ring.rs`: its middle at rest and while the
/// gas shines, one part of the ring, and a coil that stands on it.
pub const HEART: Id = FUEL_ROD + 1;
pub const HEART_ON: Id = HEART + 1;
pub const VESSEL: Id = HEART + 2;
pub const COIL: Id = HEART + 3;
pub const COOLER: Id = HEART + 4;
pub const HEATER: Id = HEART + 5;
/// Takes heavy water out of a river, drop by drop.
pub const STILL: Id = HEART + 6;
pub const CONSOLE: Id = HEART + 7;
/// A flask of heavy water. Only carried.
pub const DROPS: Id = HEART + 8;
/// Lays rails, see `physics::layer`.
pub const LAYER: Id = DROPS + 1;
/// Lifts river water, leads it and gives it out, see `machines/pipes.rs`.
pub const RAM: Id = LAYER + 1;
pub const PIPE: Id = LAYER + 2;
pub const TAP: Id = LAYER + 3;
/// A torch that rain or a wave has put out. Fire steel lights it again, see
/// `sim/torches.rs`.
pub const TORCH_OUT: Id = LAYER + 4;
/// A surveyor's stake with a small flag.
pub const STAKE: Id = LAYER + 5;
/// Keeps radiation away while it is worn. Only carried.
pub const SUIT: Id = LAYER + 6;
/// A diary on a crate. It stays where it is.
pub const JOURNAL: Id = LAYER + 7;
/// Glowing slag of a molten core. It falls to dust when it is dug.
pub const SLAG: Id = LAYER + 8;
/// Filled with sand, for dams. See `world/dam.rs`.
pub const SANDBAG: Id = LAYER + 9;
/// See `fire/bucket.rs`.
pub const BUCKET: Id = LAYER + 10;
pub const BUCKET_FULL: Id = LAYER + 11;
/// Makes steam from coal, see `sim/steam.rs`. Without and with a fire.
pub const BOILER: Id = LAYER + 12;
pub const BOILER_ON: Id = LAYER + 13;
/// Mast of an overhead line, and its head: the arm goes north, east, south
/// or west to the rails. See `physics/overhead.rs`.
pub const GANTRY: Id = LAYER + 14;
pub const GANTRY_HEAD: Id = LAYER + 15;
/// Gives power to the wire over the rails. Without and with power.
pub const SUBSTATION: Id = LAYER + 19;
pub const SUBSTATION_ON: Id = LAYER + 20;
/// Head and middle of an electric train.
pub const EXPRESS: Id = LAYER + 21;
pub const SALOON: Id = LAYER + 22;
/// The empty skin of a spider in three sizes. Others of its kind go for it.
pub const SHED: Id = LAYER + 23;
pub const SHED_LARGE: Id = SHED + 1;
pub const SHED_HUGE: Id = SHED + 2;
/// What the laboratory makes of it, and what comes of that.
pub const CHITIN: Id = SHED + 3;
pub const GEL: Id = SHED + 4;
pub const BANDAGE: Id = SHED + 5;
pub const ARMOUR: Id = SHED + 6;
/// Caves, see `land/karst.rs`. The first ones can be owned.
pub const LIMESTONE: Id = 384;
/// Stone that water has laid down in smooth layers.
pub const FLOWSTONE: Id = LIMESTONE + 1;
pub const MOSS: Id = LIMESTONE + 2;
/// What bats leave behind. It feeds plants.
pub const GUANO: Id = LIMESTONE + 3;
/// A mushroom that glows.
pub const GLOWCAP: Id = LIMESTONE + 4;
/// Dripstone from the floor to the ceiling, hanging and standing.
pub const DRIPSTONE: Id = LIMESTONE + 5;
pub const STALACTITE: Id = LIMESTONE + 6;
pub const STALAGMITE: Id = LIMESTONE + 7;
pub const ICICLE: Id = LIMESTONE + 8;
pub const CAVE_ICE: Id = LIMESTONE + 9;
/// Gypsum, for cement.
pub const CRYSTAL: Id = LIMESTONE + 10;
pub const BONES: Id = LIMESTONE + 11;
pub const FERN: Id = LIMESTONE + 12;
/// Water that falls from a ceiling.
pub const CASCADE: Id = LIMESTONE + 13;
/// Old pictures on limestone.
pub const PAINTING: Id = LIMESTONE + 14;
pub const MOTIFS: Id = 4;
const CAVES_END: Id = PAINTING + MOTIFS;

/// What stands at the still lake, see `land/cove.rs`. Nobody can take it.
/// The first cell of a thing draws all of it.
pub const BENCH: Id = CAVES_END;
pub const OLD_TREE: Id = CAVES_END + 2;
/// Two rods in their forks.
pub const RODS: Id = CAVES_END + 4;
pub const REEDS: Id = CAVES_END + 5;
const COVE_END: Id = CAVES_END + 6;
/// A sunflower that grows, and the seeds of one.
pub const SPROUT: Id = CAVES_END + 6;
pub const SEEDS: Id = CAVES_END + 7;
/// What stands in the castle above it and is no block of its own, see `land/castle.rs`.
pub const CASTLE: Id = CAVES_END + 8;
const CASTLE_END: Id = CASTLE + 1;

/// What hangs from a ceiling and comes down with it.
#[inline]
pub fn hangs(id: Id) -> bool {
    matches!(id, STALACTITE | ICICLE)
}

/// Things of caves with a shape of their own.
#[inline]
pub fn is_grown(id: Id) -> bool {
    matches!(id, GLOWCAP..=ICICLE | CRYSTAL..=CASCADE)
}

/// Wild flowers, see `plants/flowers.rs`. Every one gives a dye.
pub const FLOWERS: Id = 320;
pub const POPPY: Id = FLOWERS;
pub const CORNFLOWER: Id = FLOWERS + 1;
pub const DANDELION: Id = FLOWERS + 2;
pub const DAISY: Id = FLOWERS + 3;
pub const LAVENDER: Id = FLOWERS + 4;
pub const MARIGOLD: Id = FLOWERS + 5;
pub const FOXGLOVE: Id = FLOWERS + 6;
pub const SUNFLOWER: Id = FLOWERS + 7;
pub const IRIS: Id = FLOWERS + 8;
pub const HEATHER: Id = FLOWERS + 9;
pub const EDELWEISS: Id = FLOWERS + 10;
pub const BELLFLOWER: Id = FLOWERS + 11;
pub const TULIP: Id = FLOWERS + 12;
pub const TANSY: Id = FLOWERS + 13;
pub const FLOWER_KINDS: Id = 14;
const FLOWERS_END: Id = FLOWERS + FLOWER_KINDS;
/// Powder of flowers in eight colours, and wool dyed with it, in the same
/// order: red, orange, yellow, green, blue, violet, pink, white.
pub const DYES: Id = FLOWERS_END;
pub const DYE_KINDS: Id = 8;
const DYES_END: Id = DYES + DYE_KINDS;
pub const WOOLS: Id = DYES_END;
const WOOLS_END: Id = WOOLS + DYE_KINDS;
pub const RED: Id = 0;
pub const ORANGE: Id = 1;
pub const YELLOW: Id = 2;
pub const GREEN: Id = 3;
pub const BLUE: Id = 4;
pub const VIOLET: Id = 5;
pub const PINK: Id = 6;
pub const WHITE: Id = 7;
/// A box for bees, see `life/bees.rs`: empty, and with a colony that has
/// filled none to three of its combs. The same for a wild nest at a tree.
pub const HIVE: Id = WOOLS_END;
pub const HIVES: Id = HIVE + 1;
pub const NEST: Id = HIVES + 4;
const NESTS_END: Id = NEST + 4;
/// Full combs of a colony at most.
pub const COMBS: u8 = 3;
pub const HONEY: Id = NESTS_END;
pub const WAX: Id = HONEY + 1;
pub const CANDLE: Id = HONEY + 2;
/// To catch insects, and what is in it then.
pub const NET: Id = HONEY + 3;
pub const SWARM: Id = HONEY + 4;
pub const GLOWWORM: Id = HONEY + 5;
/// Glowworms in a glass. Rain does not put it out.
pub const LANTERN: Id = HONEY + 6;

#[inline]
pub fn is_flower(id: Id) -> bool {
    (FLOWERS..FLOWERS_END).contains(&id)
}

/// The colour of a dye.
#[inline]
pub fn dye(id: Id) -> Option<Id> {
    (DYES..DYES_END).contains(&id).then(|| id - DYES)
}

/// The colour of dyed wool.
#[inline]
pub fn dyed(id: Id) -> Option<Id> {
    (WOOLS..WOOLS_END).contains(&id).then(|| id - WOOLS)
}

/// Full combs where bees live.
#[inline]
pub fn combs(id: Id) -> Option<u8> {
    match id {
        HIVES..NEST => Some((id - HIVES) as u8),
        NEST..NESTS_END => Some((id - NEST) as u8),
        _ => None,
    }
}

/// The same home of bees with so many full combs.
#[inline]
pub fn with_combs(id: Id, combs: u8) -> Id {
    (if item(id) == NEST { NEST } else { HIVES }) + combs.min(COMBS) as Id
}

/// Molten rock. It stands in deep caves and in volcanoes, see
/// `physics/lava.rs`, and becomes one of the two stones below.
pub const LAVA: Id = ARMOUR + 1;
pub const BASALT: Id = LAVA + 1;
/// Lava of a lake that met water. No blast and no lava gets through it soon.
pub const OBSIDIAN: Id = LAVA + 2;
const TECH: core::ops::RangeInclusive<Id> = DESK..=DROPS;
const TECH_NAMES: [&str; 22] = ["Research desk", "Glowing stone", "Reactor core", "Reactor core", "Molten core", "Water pump", "Turbine", "Control panel", "Falling rods", "Village power", "Village power", "Radiation counter", "Fuel rod", "Heart of the ring", "Heart of the ring", "Ring vessel", "Magnet coil", "Cooler", "Plasma heater", "Heavy water still", "Ring control", "Heavy water"];

/// Core of a reactor in any state.
#[inline]
pub fn is_core(id: Id) -> bool {
    matches!(id, CORE | CORE_ON | MELT)
}

/// Materials to own. Cells know more blocks, the states of parts below.
pub const BLOCK_COUNT: usize = 63;
/// More things that are only carried. They have numbers beyond the states.
const GOODS: Id = 107;
/// Steel and flint.
pub const LIGHTER: Id = GOODS;
pub const BOW: Id = GOODS + 1;
pub const ARROW: Id = GOODS + 2;
pub const MEAT: Id = GOODS + 3;
pub const ROAST: Id = GOODS + 4;
pub const HIDE: Id = GOODS + 5;
pub const FEATHER: Id = GOODS + 6;
pub const ASH: Id = GOODS + 7;
pub const SALT: Id = GOODS + 8;
pub const SULFUR: Id = GOODS + 9;
pub const LIME: Id = GOODS + 10;
pub const ACID: Id = GOODS + 11;
pub const LYE: Id = GOODS + 12;
pub const IRON: Id = GOODS + 13;
pub const GOLD: Id = GOODS + 14;
pub const FERTILIZER: Id = GOODS + 15;
pub const SOAP: Id = GOODS + 16;
/// Worn on the back, with a bottle of air. See `diving.rs`.
pub const GEAR: Id = GOODS + 17;
/// A handful of ears: to sow, or to bake.
pub const WHEAT: Id = GOODS + 18;
pub const BREAD: Id = GOODS + 19;
/// Burnt lime and clay, for concrete.
pub const CEMENT: Id = GOODS + 20;
const GOODS_END: Id = CEMENT + 1;
/// Length of a list with a place for every material.
pub const KINDS: usize = CASTLE_END as usize;
/// The first ones have a tile of their own in the atlas.
pub const PAINTED: Id = 40;

pub const CABLE_ON: Id = 64;
pub const SWITCH_ON: Id = 65;
/// Closed and under power.
pub const SWITCH_LIVE: Id = 66;
pub const LAMP_ON: Id = 67;
pub const CHARGE_LIT: Id = 68;
/// Rails lie in many shapes, see `physics::rail`. The first ten, then the
/// pieces of long ramps.
const RAILS: Id = 72;
const FIRST_RAILS: u8 = 10;
const RAMPS: Id = 216;
pub const RAIL_SHAPES: u8 = FIRST_RAILS + 32;
/// Gates of pastures: direction and whether they are open.
const PADDOCKS: Id = 96;
const PADDOCKS_END: Id = PADDOCKS + 8;
/// Bales with three, two and one of four portions left.
const BALES: Id = 104;
const BALES_END: Id = BALES + 3;
/// Gates: kind, direction and output, see `gate_cell`.
const GATES: Id = 128;
const GATES_END: Id = GATES + 32;

/// Doors: half, direction and whether they are open.
const DOORS: Id = 160;
/// Beds: half and direction. Then others that only have a direction.
const BEDS: Id = 176;
const LADDERS: Id = 184;
const CHAIRS: Id = 188;
const SHELVES: Id = 192;
/// Under power: the head of a mast, and its shaft without and with it.
pub const POLE_ON: Id = 196;
pub const SHAFT: Id = 197;
pub const SHAFT_ON: Id = 198;
/// A generator with one to eight pieces of coal.
const FUEL: Id = 200;
pub const TANK: u8 = 8;
/// Old chests, only found: direction, closed and open.
pub const CHEST: Id = 248;
const CHESTS_OPEN: Id = CHEST + 4;
const CHESTS_END: Id = CHEST + 8;
/// A campfire with one to four logs in flames, and what is left of it.
const CAMPS: Id = 209;
pub const LOGS: u8 = 4;
pub const ASHES: Id = CAMPS + LOGS as Id;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Logs {
    Fresh,
    Burning(u8),
    Ashes,
}

#[inline]
pub fn logs(id: Id) -> Option<Logs> {
    match id {
        CAMPFIRE => Some(Logs::Fresh),
        CAMPS..ASHES => Some(Logs::Burning((id - CAMPS) as u8 + 1)),
        ASHES => Some(Logs::Ashes),
        _ => None,
    }
}

pub fn burning(logs: u8) -> Id {
    CAMPS + logs.clamp(1, LOGS) as Id - 1
}

const FLOWER_NAMES: [&str; FLOWER_KINDS as usize] = ["Poppy", "Cornflower", "Dandelion", "Daisy", "Lavender", "Marigold", "Foxglove", "Sunflower", "Water iris", "Heather", "Edelweiss", "Bellflower", "Tulip", "Tansy"];
const DYE_NAMES: [&str; DYE_KINDS as usize] = ["Red dye", "Orange dye", "Yellow dye", "Green dye", "Blue dye", "Violet dye", "Pink dye", "White dye"];
const WOOL_NAMES: [&str; DYE_KINDS as usize] = ["Red wool", "Orange wool", "Yellow wool", "Green wool", "Blue wool", "Violet wool", "Pink wool", "White wool"];

/// The name of a material.
pub fn name(id: Id) -> &'static str {
    static NAMES: [&str; (GOODS_END - GOODS) as usize] = ["Fire steel", "Bow", "Arrow", "Raw meat", "Roast meat", "Animal hide", "Feather", "Wood ash", "Salt", "Sulphur", "Quicklime", "Acid", "Lye", "Pure iron", "Pure gold", "Fertilizer", "Soap", "Diving gear", "Wheat", "Bread", "Cement"];
    let goods = || NAMES.get(id.checked_sub(GOODS)? as usize);
    if TECH.contains(&id) {
        return TECH_NAMES[(id - DESK) as usize];
    }
    if id == TORCH_OUT {
        return name(TORCH);
    }
    let later = || LATER_NAMES.get(id.checked_sub(CONCRETE_WET)? as usize);
    match item(id) {
        CHEST => return "Old chest",
        WATER_WHEEL => return "Water wheel",
        LIFT => return "Lift",
        BELT => return "Conveyor belt",
        SAIL => return "Sail",
        LAYER => return "Track wagon",
        RAM => return "Water ram",
        PIPE => return "Water pipe",
        TAP => return "Fountain",
        STAKE => return "Survey stake",
        SUIT => return "Protective suit",
        JOURNAL => return "Diary",
        SLAG => return "Radioactive slag",
        SANDBAG => return "Sandbags",
        BUCKET => return "Bucket",
        BUCKET_FULL => return "Bucket of water",
        BOILER => return "Steam boiler",
        GANTRY => return "Overhead mast",
        SUBSTATION => return "Substation",
        EXPRESS => return "Power car",
        SALOON => return "Express coach",
        SHED => return "Spider skin",
        SHED_LARGE => return "Large spider skin",
        SHED_HUGE => return "Huge spider skin",
        CHITIN => return "Chitin",
        GEL => return "Wound gel",
        BANDAGE => return "Bandage",
        ARMOUR => return "Chitin armour",
        LIMESTONE => return "Limestone",
        FLOWSTONE => return "Flowstone",
        MOSS => return "Moss",
        GUANO => return "Bat guano",
        GLOWCAP => return "Glowcap",
        DRIPSTONE => return "Dripstone",
        STALACTITE => return "Stalactite",
        STALAGMITE => return "Stalagmite",
        ICICLE => return "Icicle",
        CAVE_ICE => return "Cave ice",
        CRYSTAL => return "Gypsum crystal",
        BONES => return "Old bones",
        FERN => return "Fern",
        CASCADE => return "Waterfall",
        PAINTING..CAVES_END => return "Cave painting",
        BENCH..OLD_TREE => return "Bench",
        OLD_TREE..RODS => return "Old tree",
        RODS => return "Fishing rod",
        REEDS => return "Reeds",
        SPROUT => return "Young sunflower",
        SEEDS => return "Sunflower seeds",
        CASTLE..CASTLE_END => return "Old castle",
        id if is_flower(id) => return FLOWER_NAMES[(id - FLOWERS) as usize],
        id if dye(id).is_some() => return DYE_NAMES[(id - DYES) as usize],
        id if dyed(id).is_some() => return WOOL_NAMES[(id - WOOLS) as usize],
        HIVE => return "Beehive",
        NEST => return "Wild bees' nest",
        HONEY => return "Honey",
        WAX => return "Beeswax",
        CANDLE => return "Candle",
        NET => return "Insect net",
        SWARM => return "Bee swarm",
        GLOWWORM => return "Firefly",
        LANTERN => return "Firefly lantern",
        LAVA => return "Lava",
        BASALT => return "Basalt",
        OBSIDIAN => return "Obsidian",
        _ => {}
    }
    BLOCK_NAMES.get(id as usize).or_else(later).or_else(goods).copied().unwrap_or("")
}

/// A piece of furniture as a cell knows it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Set {
    pub item: Id,
    pub direction: u8,
    /// The upper half of a door, the head of a bed.
    pub second: bool,
    pub open: bool,
}

#[inline]
pub fn set(id: Id) -> Option<Set> {
    let of = |item, n: Id, second, open| Some(Set { item, direction: (n & 3) as u8, second, open });
    match id {
        CHEST..CHESTS_END => of(CHEST, id - CHEST, false, id >= CHESTS_OPEN),
        SAIL..SAILS_END => of(SAIL, id - SAIL, false, false),
        PADDOCKS..PADDOCKS_END => of(PADDOCK, (id - PADDOCKS) >> 1, false, id & 1 == 1),
        DOORS..BEDS => of(DOOR, (id - DOORS) >> 1, id - DOORS >= 8, id & 1 == 1),
        BEDS..LADDERS => of(BED, id - BEDS, id - BEDS >= 4, false),
        LADDERS..CHAIRS => of(LADDER, id - LADDERS, false, false),
        CHAIRS..SHELVES => of(CHAIR, id - CHAIRS, false, false),
        SHELVES..POLE_ON => of(SHELF, id - SHELVES, false, false),
        id if BELTS.contains(&id) => of(BELT, BELTS.iter().position(|b| *b == id)? as Id, false, false),
        _ => None,
    }
}

#[inline]
pub fn set_cell(set: Set) -> Id {
    let (d, second) = ((set.direction & 3) as Id, set.second as Id);
    match set.item {
        PADDOCK => PADDOCKS + d * 2 + set.open as Id,
        CHEST => CHEST + d + set.open as Id * 4,
        DOOR => DOORS + second * 8 + d * 2 + set.open as Id,
        BED => BEDS + second * 4 + d,
        LADDER => LADDERS + d,
        CHAIR => CHAIRS + d,
        SHELF => SHELVES + d,
        SAIL => SAIL + d,
        BELT => BELTS[d as usize],
        item => item,
    }
}

/// Pieces of coal in a generator.
#[inline]
pub fn fuel(id: Id) -> Option<u8> {
    if id == GENERATOR { Some(0) } else { past(id, FUEL).filter(|n| (1..=TANK).contains(n)) }
}

#[inline]
pub fn fueled(pieces: u8) -> Id {
    if pieces == 0 { GENERATOR } else { FUEL + pieces.min(TANK) as Id }
}

#[inline]
pub fn is_pole(id: Id) -> bool {
    matches!(id, POLE | POLE_ON)
}

/// Portions left in a bale of hay.
#[inline]
pub fn portions(id: Id) -> Option<u8> {
    match id {
        HAY => Some(4),
        BALES..BALES_END => Some(3 - (id - BALES) as u8),
        _ => None,
    }
}

/// A bale after a meal.
#[inline]
pub fn nibbled(id: Id) -> Id {
    match portions(id) {
        Some(4) => BALES,
        Some(n @ 2..) => BALES + 4 - n as Id,
        Some(_) => AIR,
        None => id,
    }
}

/// Things to carry that never stand in the world.
pub fn is_carried(id: Id) -> bool {
    matches!(id, SEEDS | PICKAXE | ROPE | EGG | MILK | ROD | FISH | GRILLED | COUNTER | FUEL_ROD | DROPS | SUIT | BUCKET | BUCKET_FULL | GOODS..GOODS_END | CHITIN..=ARMOUR | DYES..DYES_END | HONEY | WAX | NET..=GLOWWORM)
}

/// Size of an empty skin.
#[inline]
pub fn shed(id: Id) -> Option<u8> {
    past(id, SHED).filter(|n| *n < 3)
}

/// What keeps animals from going on, though it is only one block high.
#[inline]
pub fn is_barrier(id: Id) -> bool {
    match item(id) {
        FENCE => true,
        PADDOCK => !set(id).is_some_and(|s| s.open),
        _ => false,
    }
}

/// Whether something is left of a cell that is broken. Things of several
/// cells count once.
pub fn yields(id: Id) -> bool {
    !matches!(id, BENCH..COVE_END | CASTLE..CASTLE_END | DRIPSTONE..CAVES_END | CHEST..CHESTS_END | MELT | JOURNAL | SLAG | GANTRY | SHAFT | SHAFT_ON | NEST..NESTS_END | BALES..BALES_END | CAMPS..=ASHES) && !set(id).is_some_and(|s| s.second)
}

/// Things with a shape of their own when they lie around, no small blocks.
#[inline]
pub fn is_thing(id: Id) -> bool {
    id >= PICKAXE && !(CONCRETE_WET..=AMBER_GLASS).contains(&id) && dyed(id).is_none() && !matches!(id, LAVA..=OBSIDIAN | LIMESTONE..=GUANO)
}

/// Things with a shape of their own that stand in a room.
#[inline]
pub fn is_furniture(id: Id) -> bool {
    matches!(item(id), CASTLE | LADDER..=HAY | CAMPFIRE | LAB | CHEST | WATER_WHEEL | LIFT | BELT | SAIL | DESK..=STATION_ON | HEART..=CONSOLE | RAM..=TAP | STAKE | JOURNAL | BOILER | GANTRY | SUBSTATION | SHED..=SHED_HUGE | DRIPSTONE | CRYSTAL | HIVE | NEST | CANDLE | LANTERN | BENCH..RODS)
}

/// Not a full cube.
#[inline]
pub fn is_shaped(id: Id) -> bool {
    is_slim(id) || is_furniture(id) || is_field(id)
}

/// A gate in the world: which one, where it looks and whether it is on.
#[inline]
pub fn gate_cell(kind: Id, direction: u8, on: bool) -> Id {
    GATES + (kind - GATE_AND) * 8 + (direction & 3) as Id * 2 + on as Id
}

#[inline]
pub fn gate(id: Id) -> Option<(Id, u8, bool)> {
    let n = id.checked_sub(GATES).filter(|n| *n < 32)?;
    Some((GATE_AND + n / 8, (n / 2 % 4) as u8, n % 2 == 1))
}

/// A cell after a turn to the right by quarters.
#[inline]
pub fn turned(id: Id, quarters: u8) -> Id {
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
#[inline]
pub fn rail_ramp(to: usize, piece: u8) -> u8 {
    RAMP + to as u8 * PIECES + piece
}

/// Shape of the rail in a cell.
#[inline]
pub fn rail(id: Id) -> Option<u8> {
    let first = past(id, RAILS).filter(|n| *n < FIRST_RAILS);
    first.or_else(|| past(id, RAMPS).filter(|n| *n < 32).map(|n| n + FIRST_RAILS))
}

#[inline]
pub fn rail_cell(shape: u8) -> Id {
    let shape = shape % RAIL_SHAPES;
    if shape < FIRST_RAILS { RAILS + shape as Id } else { RAMPS + (shape - FIRST_RAILS) as Id }
}

#[inline]
pub fn is_vehicle(id: Id) -> bool {
    matches!(id, LOCO | COACH | HOPPER | LAYER | EXPRESS | SALOON)
}

/// Vehicles with a place for a driver.
#[inline]
pub fn is_engine(id: Id) -> bool {
    matches!(id, LOCO | EXPRESS)
}

/// Blocks a wire reaches at most from one overhead mast to the next.
pub const WIRE_SPAN: i32 = 24;

/// The head of an overhead mast: the side its arm goes to.
#[inline]
pub fn gantry(id: Id) -> Option<u8> {
    past(id, GANTRY_HEAD).filter(|d| *d < 4)
}

/// The material a cell is made of.
#[inline]
pub fn item(id: Id) -> Id {
    match id {
        CABLE_ON => CABLE,
        TORCH_OUT => TORCH,
        SWITCH_ON | SWITCH_LIVE => SWITCH,
        LAMP_ON => LAMP,
        CHARGE_LIT => CHARGE,
        CORE_ON => CORE,
        STATION_ON => STATION,
        BOILER_ON => BOILER,
        GANTRY_HEAD..SUBSTATION => GANTRY,
        SUBSTATION_ON => SUBSTATION,
        HEART_ON => HEART,
        POLE_ON | SHAFT | SHAFT_ON => POLE,
        FIELD | WET_FIELD => DIRT,
        SPROUT => SEEDS,
        YOUNG_OAK => SAPLING,
        YOUNG_PINE => PINE_SAPLING,
        id if wheat(id).is_some() => WHEAT,
        HIVES..NEST => HIVE,
        NEST..NESTS_END => NEST,
        id if set(id).is_some() => set(id).map_or(id, |s| s.item),
        id if fuel(id).is_some() => GENERATOR,
        BALES..BALES_END => HAY,
        CAMPS..=ASHES => CAMPFIRE,
        id if rail(id).is_some() => RAIL,
        _ => gate(id).map_or(id, |(kind, ..)| kind),
    }
}

/// Whether a cell can hold this.
#[inline]
pub fn known(id: Id) -> bool {
    (id as usize) < BLOCK_COUNT && !is_carried(id)
        || rail(id).is_some()
        || fuel(id).is_some()
        || is_field(id)
        || is_plant(id)
        || LATER.contains(&id)
        || is_machine(id)
        || matches!(id, PIPE | TORCH_OUT | STAKE | JOURNAL | SANDBAG | BOILER | BOILER_ON | GANTRY..=SUBSTATION_ON | SHED..=SHED_HUGE | LIMESTONE..=SPROUT | CASTLE..CASTLE_END | WOOLS..NESTS_END | CANDLE | LANTERN | LAVA..=OBSIDIAN)
        || matches!(id, CABLE_ON..=CHARGE_LIT | PADDOCKS..BALES_END | GATES..GATES_END | DOORS..=SHAFT_ON | CAMPS..=ASHES | CHEST..CHESTS_END | SAIL..SAILS_END | DESK..=STATION_ON | HEART..=CONSOLE)
}

/// Small things on the ground that nobody bumps into.
#[inline]
pub fn is_slim(id: Id) -> bool {
    matches!(item(id), TORCH | CABLE | SWITCH | RAIL | GATE_AND..=GATE_NOT | SAPLING | PINE_SAPLING | WHEAT | STAKE | SHED..=SHED_HUGE | GLOWCAP | STALACTITE..=ICICLE | BONES..=CASCADE | FLOWERS..FLOWERS_END | CANDLE | LANTERN | RODS | REEDS | SEEDS)
}

#[inline]
pub fn is_leaves(id: Id) -> bool {
    matches!(id, LEAVES | NEEDLES)
}

/// Parts of a circuit.
#[inline]
pub fn is_electric(id: Id) -> bool {
    matches!(item(id), CHARGE..=GATE_NOT | GENERATOR | POLE | WATER_WHEEL | LIFT | BELT | CORE | MELT | PUMP | TURBINE | STATION | HEART | COOLER | HEATER | STILL | SUBSTATION)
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

pub static BLOCK_NAMES: [&str; BLOCK_COUNT] = [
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

#[inline]
pub fn is_solid(id: Id) -> bool {
    match item(id) {
        AIR | WATER | LAVA | LADDER | BED | CHAIR | CAMPFIRE | WATER_WHEEL => false,
        DOOR | PADDOCK => !set(id).is_some_and(|s| s.open),
        _ => !is_slim(id),
    }
}

#[inline]
pub fn is_transparent(id: Id) -> bool {
    matches!(id, AIR | WATER | LEAVES | NEEDLES) || is_glass(id) || is_shaped(id)
}

/// Cells that the light of a fire gets across in pictures without a card for 3D.
pub const FIRELIGHT: i32 = 9;

#[inline]
pub fn is_light_source(id: Id) -> bool {
    matches!(id, TORCH | LAMP_ON | MELT | GLOWCAP | CANDLE | LANTERN | LAVA | BOILER_ON | CAMPS..ASHES)
}

#[inline]
pub fn translucency(id: Id) -> f32 {
    match id {
        WATER => 1.0,
        LEAVES => 0.65,
        NEEDLES => 0.45,
        _ => 0.0,
    }
}

pub fn is_collectible(id: Id) -> bool {
    (id == SEEDS || (id as usize) < BLOCK_COUNT || (GOODS..GOODS_END).contains(&id) || LATER.contains(&id) || matches!(id, WATER_WHEEL | LIFT | BELT | SAIL | LAYER..=TAP | STAKE | SUIT | SANDBAG | BUCKET | BUCKET_FULL | BOILER | GANTRY | SUBSTATION | EXPRESS..=ARMOUR | LIMESTONE..=GLOWCAP | FLOWERS..=HIVE | HONEY..=LANTERN | BASALT | OBSIDIAN) || TECH.contains(&id) && !matches!(id, CORE_ON | MELT | STATION_ON | HEART_ON)) && !matches!(id, AIR | WATER | BEDROCK)
}

#[inline]
pub fn is_breakable(id: Id) -> bool {
    // A closed chest is opened first.
    known(id) && !matches!(id, AIR | WATER | LAVA | BEDROCK | MELT | JOURNAL | CASCADE | CHEST..CHESTS_OPEN | BENCH..COVE_END | CASTLE..CASTLE_END)
}

#[inline]
pub fn material_kind(id: Id) -> MaterialKind {
    match item(id) {
        AIR => MaterialKind::Utility,
        CABLE | SWITCH | LAMP | GATE_AND..=GATE_NOT => MaterialKind::Fragile,
        BATTERY => MaterialKind::Stone,
        CHARGE => MaterialKind::Dirt,
        BEDROCK => MaterialKind::Unbreakable,
        WATER | LAVA => MaterialKind::Liquid,
        LEAVES | NEEDLES | CACTUS | SNOW | HAY | WOOL | SAIL | ROPE | SAPLING | PINE_SAPLING | WHEAT | SHED..=SHED_HUGE | MOSS | GLOWCAP | FERN | SPROUT | SEEDS | FLOWERS..WOOLS_END => MaterialKind::Plant,
        DIRT | GRASS | SAND | GRAVEL | CLAY | CONCRETE_WET | SANDBAG | GUANO => MaterialKind::Dirt,
        WOOD_PLANKS | WOOD_LOG | WORKBENCH | HELM | WHEEL | RAIL | LADDER..=SHELF | CHEST | CAMPFIRE | LAB | POLE | FENCE | PADDOCK | WATER_WHEEL | DESK | STAKE | JOURNAL | HIVE | NEST | BENCH..RODS => MaterialKind::Wood,
        LOCO | COACH | HOPPER | LAYER..=PIPE | EXPRESS | SALOON | GANTRY | SUBSTATION | GENERATOR | BOILER | LIFT | BELT | PICKAXE | CORE | PUMP..=STATION | HEART..=CONSOLE | IRON_ORE | GOLD_ORE | DIAMOND_ORE | COAL_ORE => MaterialKind::Metal,
        TORCH | CANDLE | LANTERN | GLASS | RED_GLASS..=AMBER_GLASS | STALACTITE..=ICICLE | CRYSTAL | BONES => MaterialKind::Fragile,
        STONE | COBBLESTONE | BRICK => MaterialKind::Stone,
        _ => MaterialKind::Stone,
    }
}

pub fn break_time_seconds(id: Id, tool: ToolKind) -> Option<f32> {
    if !is_breakable(id) {
        return None;
    }
    let time = match (material_kind(id), tool) {
        // Hard as glass.
        (_, ToolKind::Pick) if id == OBSIDIAN => 2.6,
        (_, ToolKind::Hand) if id == OBSIDIAN => 9.0,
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

/// The colours of dyes and of everything dyed.
pub const TONES: [(f32, f32, f32); DYE_KINDS as usize] = [(0.78, 0.13, 0.12), (0.92, 0.46, 0.10), (0.95, 0.80, 0.16), (0.24, 0.55, 0.20), (0.18, 0.32, 0.78), (0.50, 0.24, 0.70), (0.92, 0.50, 0.66), (0.94, 0.94, 0.92)];

/// The colour a flower gives.
pub const fn flower_dye(id: Id) -> Id {
    match id {
        POPPY | TULIP => RED,
        MARIGOLD => ORANGE,
        DANDELION | SUNFLOWER | TANSY => YELLOW,
        CORNFLOWER | IRIS => BLUE,
        LAVENDER | BELLFLOWER => VIOLET,
        FOXGLOVE | HEATHER => PINK,
        _ => WHITE,
    }
}

/// Block face color (R, G, B) for HW rendering without textures.
pub fn block_color(id: Id, is_top: bool, is_bottom: bool) -> (f32, f32, f32) {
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
        SAIL => (0.90, 0.87, 0.78),
        WHEEL => (0.30, 0.24, 0.20),
        RAIL => (0.42, 0.38, 0.35),
        LOCO => (0.12, 0.27, 0.20),
        COACH => (0.46, 0.13, 0.12),
        LAYER => (0.80, 0.52, 0.12),
        EXPRESS | SALOON => (0.88, 0.90, 0.92),
        RAM => (0.22, 0.36, 0.30),
        PIPE => (0.62, 0.40, 0.26),
        TAP => (0.52, 0.52, 0.50),
        STAKE => (0.85, 0.30, 0.22),
        SHED..=SHED_HUGE => (0.70, 0.62, 0.50),
        CHITIN | ARMOUR => (0.36, 0.20, 0.12),
        GEL => (0.42, 0.78, 0.62),
        BANDAGE => (0.92, 0.88, 0.80),
        id if is_flower(id) => TONES[flower_dye(id) as usize],
        id if dye(id).or(dyed(id)).is_some() => TONES[dye(id).or(dyed(id)).unwrap_or(0) as usize],
        HIVE => (0.78, 0.60, 0.34),
        NEST => (0.66, 0.50, 0.28),
        HONEY | GLOWWORM => (0.92, 0.62, 0.12),
        WAX | CANDLE => (0.94, 0.84, 0.56),
        NET => (0.88, 0.88, 0.84),
        SWARM => (0.42, 0.30, 0.12),
        SEEDS => (0.24, 0.22, 0.20),
        SPROUT => (0.30, 0.52, 0.16),
        LANTERN => (0.70, 0.92, 0.36),
        SUIT => (0.86, 0.70, 0.24),
        JOURNAL => (0.52, 0.38, 0.24),
        SLAG => (0.80, 0.34, 0.12),
        SANDBAG => (0.62, 0.53, 0.37),
        LIMESTONE | PAINTING..CAVES_END => (0.66, 0.62, 0.54),
        FLOWSTONE | DRIPSTONE..=STALAGMITE => (0.78, 0.68, 0.52),
        MOSS | FERN => (0.24, 0.42, 0.14),
        GUANO => (0.26, 0.20, 0.15),
        GLOWCAP => (0.90, 0.74, 0.30),
        ICICLE | CAVE_ICE | CASCADE => (0.70, 0.84, 0.92),
        CRYSTAL => (0.88, 0.90, 0.92),
        BONES => (0.80, 0.76, 0.66),
        LAVA => (0.95, 0.38, 0.08),
        BASALT => (0.20, 0.19, 0.20),
        OBSIDIAN => (0.10, 0.08, 0.14),
        BUCKET => (0.55, 0.40, 0.25),
        BUCKET_FULL => (0.25, 0.50, 0.70),
        HOPPER | GENERATOR | BOILER | GANTRY | SUBSTATION | PICKAXE | LIFT | BELT => (0.30, 0.32, 0.35),
        CORE | PUMP..=STATION | COUNTER | FUEL_ROD | HEART..=DROPS => (0.46, 0.50, 0.54),
        PITCH => (0.34, 0.52, 0.36),
        MELT => (0.90, 0.36, 0.10),
        DESK | LADDER | DOOR | TABLE | CHAIR | SHELF | WATER_WHEEL => (0.72, 0.56, 0.35),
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
