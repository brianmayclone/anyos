//! Paints the tiles of all blocks and things. A tool does this while anyOS is
//! built, `materials` loads the result; the game itself paints only what is
//! missing. No OpenGL.

extern crate alloc;

use crate::block;
use alloc::vec::Vec;

#[path = "textures/blocks.rs"]
pub mod blocks;
#[path = "textures/leaves.rs"]
pub mod leaves;
#[path = "textures/sprays.rs"]
pub mod sprays;
#[path = "textures/fine.rs"]
mod fine;
#[path = "textures/stuff.rs"]
mod stuff;
#[path = "textures/caverns.rs"]
mod caverns;
#[path = "textures/store.rs"]
pub mod store;

// The shaders of land and reflections know this grid too.
pub const TEX_SIZE: usize = 64;
pub const ATLAS_COLS: usize = 16;
pub const ATLAS_ROWS: usize = 8;
pub const ATLAS_W: usize = ATLAS_COLS * TEX_SIZE;
pub const ATLAS_H: usize = ATLAS_ROWS * TEX_SIZE;

#[derive(Clone, Copy, PartialEq)]
pub enum Face {
    Top,
    Bottom,
    North,
    South,
    East,
    West,
}

fn simple_hash(px: usize, py: usize, id: block::Id) -> i8 {
    let mut h = (px as u32)
        .wrapping_mul(374761393)
        .wrapping_add((py as u32).wrapping_mul(668265263))
        .wrapping_add((id as u32).wrapping_mul(2654435761));
    h ^= h >> 13;
    h = h.wrapping_mul(1274126177);
    h ^= h >> 16;
    ((h & 31) as i8) - 16
}

// Alternate faces are atlas tiles only, never persisted as world block IDs.
// They count from here and follow the painted materials in the atlas.
const EXTRA: block::Id = 1000;
pub const GRASS_BANK: block::Id = EXTRA;
const CUT_LOG: block::Id = GRASS_BANK + 1;
const CANOPY: block::Id = CUT_LOG + 1;
const NEEDLE_TOP: block::Id = CANOPY + 1;
pub const FLAME: block::Id = NEEDLE_TOP + 1;
/// Clothes, skin and fur of figures.
pub const WOOL: block::Id = FLAME + 1;
pub const SKIN: block::Id = WOOL + 1;
pub const HAIR: block::Id = SKIN + 1;
pub const FUR: block::Id = HAIR + 1;
pub const TROUSERS: block::Id = FUR + 1;
pub const METAL: block::Id = TROUSERS + 1;
pub const DARK: block::Id = METAL + 1;
pub const GLOW: block::Id = DARK + 1;
pub const HUSK: block::Id = GLOW + 1;
pub const RED: block::Id = HUSK + 1;
/// The first of five shirts.
pub const SHIRT: block::Id = RED + 1;
const SHIRT_END: block::Id = SHIRT + 4;
pub const COPPER_LIVE: block::Id = SHIRT + 5;
/// Warm light behind glass.
pub const LAMP_LIT: block::Id = COPPER_LIVE + 1;
const BENCH_TOP: block::Id = LAMP_LIT + 1;
/// Dry stalks, for hay and ropes.
pub const STRAW: block::Id = BENCH_TOP + 1;
/// Materials with numbers beyond the first ones follow the faces.
const LATER: [block::Id; 32] = [block::CONCRETE, block::CONCRETE_WET, block::RED_GLASS, block::GREEN_GLASS, block::AMBER_GLASS, block::CEMENT, block::SLAG, block::SANDBAG, block::EXPRESS, block::LIMESTONE, block::FLOWSTONE, block::MOSS, block::GUANO, block::CAVE_ICE, block::CRYSTAL, block::PAINTING, block::PAINTING + 1, block::PAINTING + 2, block::PAINTING + 3, block::WOOLS, block::WOOLS + 1, block::WOOLS + 2, block::WOOLS + 3, block::WOOLS + 4, block::WOOLS + 5, block::WOOLS + 6, block::WOOLS + 7, block::LAVA, block::BASALT, block::OBSIDIAN, PETAL, PINE_BARK];
/// Gas that is hotter than the sun, seen through a window.
pub const PLASMA: block::Id = STRAW + 1;
/// Petals of sunflowers, a yellow that stays one in full sun.
pub const PETAL: block::Id = PLASMA + 1;
/// The player's own hands, seen from closer than any other skin. Nothing is
/// drawn with a picture of air, so they have its place in the atlas.
pub const HAND: block::Id = PETAL + 1;
/// Scales on the stem of a spruce. Only cards with a layer for each material
/// have them, the others have no place left and show `WOOD_LOG`.
pub const PINE_BARK: block::Id = HAND + 1;
const LATER_FROM: usize = (PLASMA - EXTRA + block::PAINTED) as usize + 1;
pub const TILE_COUNT: usize = LATER_FROM + LATER.len();
/// Those that the larger picture of all materials has.
const FLAT_COUNT: usize = TILE_COUNT - 1;

/// Place of a tile in the atlas. Furniture borrows the look of others.
pub fn slot(id: block::Id) -> usize {
    if let Some(n) = LATER.iter().position(|l| *l == id) {
        return LATER_FROM + n;
    }
    match id {
        HAND => block::AIR as usize,
        block::AIR => slot(DARK),
        EXTRA.. => (id - EXTRA + block::PAINTED) as usize,
        ..block::PAINTED => id as usize,
        _ => slot(match block::item(id) {
            block::CHEST | block::HIVE => block::WOOD_PLANKS,
            id if block::is_flower(id) => block::WOOLS + block::flower_dye(id),
            id if block::dye(id).is_some() => block::WOOLS + block::dye(id).unwrap_or(0),
            block::NEST | block::WAX => STRAW,
            block::CANDLE | block::NET => WOOL,
            block::HONEY | block::SWARM | block::GLOWWORM => SHIRT + 2,
            block::LANTERN => METAL,
            block::PICKAXE | block::MILK | block::FISH | block::LIGHTER => METAL,
            block::ROD | block::BOW | block::ARROW | block::BUCKET | block::BUCKET_FULL => block::WOOD_PLANKS,
            block::MEAT => RED,
            block::ROAST | block::HIDE => HAIR,
            block::FEATHER | block::SALT | block::LIME | block::SOAP | block::SHED..=block::SHED_HUGE | block::BANDAGE => WOOL,
            block::CHITIN | block::ARMOUR => block::COACH,
            block::GEL => SHIRT + 1,
            block::ASH => block::STONE,
            block::SULFUR | block::GOLD | block::GEAR | block::SUIT => SHIRT + 2,
            block::ACID | block::LYE | block::IRON => METAL,
            block::FERTILIZER => block::DIRT,
            block::LAB | block::DESK => block::WOOD_PLANKS,
            block::PITCH => block::STONE,
            block::CORE | block::PUMP..=block::STATION | block::COUNTER | block::FUEL_ROD | block::HEART..=block::DROPS => METAL,
            block::GRILLED => HAIR,
            block::HAY | block::ROPE | block::WHEAT => STRAW,
            block::SAPLING => block::LEAVES,
            block::SEEDS => DARK,
            block::PINE_SAPLING => block::NEEDLES,
            block::BREAD => HAIR,
            block::WOOL | block::EGG | block::SAIL => WOOL,
            block::FENCE | block::CAMPFIRE => block::WOOD_LOG,
            block::PADDOCK => block::WOOD_PLANKS,
            block::BED | block::STAKE | block::JOURNAL => RED,
            // The yellow of machines.
            block::LAYER => SHIRT + 2,
            block::RAM | block::GANTRY => METAL,
            block::SUBSTATION => block::HOPPER,
            block::SALOON => block::EXPRESS,
            block::PIPE => block::CABLE,
            block::TAP => block::COBBLESTONE,
            block::GENERATOR | block::BOILER => block::HOPPER,
            block::POLE => block::WOOD_LOG,
            block::DRIPSTONE..=block::STALAGMITE => block::FLOWSTONE,
            block::ICICLE => block::CAVE_ICE,
            block::GLOWCAP => GLOW,
            block::FERN => block::LEAVES,
            block::BONES | block::CASCADE => WOOL,
            block::LADDER..=block::SHELF => block::WOOD_PLANKS,
            known if known < block::PAINTED => known,
            _ => DARK,
        }),
    }
}

fn tile_at(slot: usize) -> block::Id {
    if let Some(id) = slot.checked_sub(LATER_FROM) {
        return LATER[id];
    }
    let n = slot as block::Id;
    if n == block::AIR {
        return HAND;
    }
    if n < block::PAINTED { n } else { n - block::PAINTED + EXTRA }
}

/// Signs on the gates, five by seven dots a letter.
const SIGNS: [&[[u8; 7]]; 4] = [
    &[[0b01100, 0b10010, 0b10100, 0b01000, 0b10101, 0b10010, 0b01101]],
    &[[0b01000, 0b00100, 0b00010, 0b00100, 0b01000, 0b00000, 0b01110], ONE],
    &[[0b00000, 0b00000, 0b01110, 0b00000, 0b01110, 0b00000, 0b00000], ONE],
    &[ONE],
];
const ONE: [u8; 7] = [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110];

fn sign(gate: usize, x: usize, y: usize) -> bool {
    let letters = SIGNS[gate];
    let left = 32 - letters.len() * 9;
    let Some(x) = x.checked_sub(left).map(|x| x / 3) else { return false };
    let Some(y) = y.checked_sub(20).map(|y| y / 3) else { return false };
    letters.get(x / 6).is_some_and(|rows| y < 7 && x % 6 < 5 && rows[y] >> (4 - x % 6) & 1 == 1)
}
const _: () = assert!(TILE_COUNT <= ATLAS_COLS * ATLAS_ROWS && FLAT_COUNT <= ATLAS_COLS * FINE_ROWS);

fn shade(rgb: [i16; 3], light: i16) -> (u8, u8, u8, u8) {
    let [r, g, b] = rgb.map(|c| (c + light).clamp(0, 255) as u8);
    (r, g, b, 255)
}

// Keep the familiar 16-pixel motifs of worked blocks and ores.
fn base_color(id: block::Id, x: usize, y: usize) -> (u8, u8, u8, u8) {
    let noise = |u, v| simple_hash(u, v, id) as i16;
    let grain = noise(x, y);
    let blotch = noise(x / 2, y / 2);
    match id {
        block::STONE => shade(
            [143, 142, 145],
            grain / 3 + noise((x + y / 3) / 4, y / 2) / 2,
        ),
        block::GRAVEL => shade([140, 130, 126], blotch + grain),
        block::WATER => {
            let shine = noise((x + 3 * y) / 5, y);
            (31, (144 + shine / 2) as u8, (168 + shine / 2) as u8, 160)
        }
        block::BEDROCK => shade([45, 50, 64], blotch + grain / 2),
        block::COAL_ORE | block::IRON_ORE | block::GOLD_ORE | block::DIAMOND_ORE => {
            let color = match id {
                block::COAL_ORE => [34, 41, 54],
                block::IRON_ORE => [211, 139, 103],
                block::GOLD_ORE => [242, 178, 57],
                _ => [37, 204, 209],
            };
            for (cx, cy) in [(3i16, 5i16), (9, 3), (12, 9), (6, 12)] {
                let dx = x as i16 - cx;
                let dy = y as i16 - cy;
                if dx.abs() + dy.abs() <= 2 {
                    return shade(color, -dy * 16 - dx * 7 + grain / 3);
                }
            }
            base_color(block::STONE, x, y)
        }
        block::WOOD_PLANKS => {
            let seam = (x + 7 * (y / 4)) % 16;
            let edge = if y % 4 == 0 || seam == 0 {
                -36
            } else if y % 4 == 1 {
                12
            } else {
                0
            };
            shade([194, 139, 76], edge + noise(x / 5, y) / 2 + grain / 3)
        }
        block::BRICK | block::COBBLESTONE => {
            let u = (x + 4 * (y / 4)) % 16;
            if u % 8 == 0 || y % 4 == 0 {
                let mortar = if id == block::BRICK {
                    [195, 176, 152]
                } else {
                    [86, 87, 92]
                };
                shade(mortar, grain / 3)
            } else {
                let stone = if id == block::BRICK {
                    [177, 80, 57]
                } else {
                    [137, 136, 138]
                };
                shade(
                    stone,
                    noise(u / 8, y / 4) + grain / 3 + 15 - (y % 4) as i16 * 9,
                )
            }
        }
        block::SNOW => shade([205, 217, 230], blotch / 3 + grain / 4),
        block::CLAY => shade([179, 132, 117], grain / 3 + noise(x / 8, y / 2) / 2),
        FLAME => shade([255, 228, 107], grain / 2),
        block::TORCH => match y {
            0..=5 => shade([255, 222, 121], grain / 2),
            6..=7 => shade([254, 121, 21], grain / 2),
            8 => shade([76, 47, 33], grain / 2),
            _ => shade([124, 76, 39], grain),
        },
        _ => (255, 0, 255, 255),
    }
}

pub fn face_block_id(id: block::Id, face: Face) -> block::Id {
    match (id, face) {
        (EXTRA.., _) => id,
        (block::GRASS, Face::Bottom) => block::DIRT,
        (block::GRASS, Face::Top) => block::GRASS,
        (block::GRASS, _) => GRASS_BANK,
        (block::WOOD_LOG, Face::Top | Face::Bottom) => CUT_LOG,
        (block::LEAVES, Face::Top) => CANOPY,
        (block::NEEDLES, Face::Top) => NEEDLE_TOP,
        (block::TORCH, Face::Top) => FLAME,
        (block::WORKBENCH, Face::Top) => BENCH_TOP,
        (block::WHEEL, Face::Top | Face::Bottom) => DARK,
        (block::HELM, Face::Top | Face::Bottom) | (block::WORKBENCH, Face::Bottom) => block::WOOD_PLANKS,
        (block::LAMP_ON, _) => LAMP_LIT,
        (block::CABLE_ON, _) => COPPER_LIVE,
        _ => block::item(id),
    }
}

pub fn block_uv(id: block::Id) -> (f32, f32, f32, f32) {
    let col = slot(id) % ATLAS_COLS;
    let row = slot(id) / ATLAS_COLS;
    let u0 = col as f32 / ATLAS_COLS as f32;
    let v0 = row as f32 / ATLAS_ROWS as f32;
    let u1 = (col + 1) as f32 / ATLAS_COLS as f32;
    let v1 = (row + 1) as f32 / ATLAS_ROWS as f32;
    // Protect tile selection from small interpolation errors along the edges.
    let du = 0.5 / ATLAS_W as f32;
    let dv = 0.5 / ATLAS_H as f32;
    (u0 + du, v0 + dv, u1 - du, v1 - dv)
}

pub struct Atlas {
    pub sprays: Vec<u8>,
    pub color: Vec<u8>,
    pub normals: Vec<u8>,
}

// Wrap each noise octave inside its tile. Different horizontal and vertical
// periods let us follow the grain of bark without a seam between logs.
fn field(x: usize, y: usize, w: usize, h: usize, seed: block::Id) -> i16 {
    let sample = |u, v| {
        simple_hash(
            (x / w + u) % (TEX_SIZE / w),
            (y / h + v) % (TEX_SIZE / h),
            seed,
        ) as i32
    };
    let dx = (x % w) as i32;
    let dy = (y % h) as i32;
    let row = |v| sample(0, v) * (w as i32 - dx) + sample(1, v) * dx;
    ((row(0) * (h as i32 - dy) + row(1) * dy) / (w * h) as i32) as i16
}

type Color = (u8, u8, u8, u8);

/// Return albedo and a separate relief value. The darkest parts of bark
/// and soil often sit in recesses, whereas pigment and flecks add no height.
fn material(id: block::Id, x: usize, y: usize) -> (Color, i16) {
    let own = slot(id) as block::Id;
    let grain = simple_hash(x, y, own) as i16;
    let patch = field(x, y, 16, 16, own);
    let clump = field(x, y, 4, 4, own + 31);
    match id {
        block::GRASS | GRASS_BANK => {
            let fray = 14 + field(x, 0, 8, 1, 23) / 3 + field(x, 0, 2, 1, 33) / 4;
            if id == GRASS_BANK && y as i16 >= fray {
                let (soil, height) = material(block::DIRT, x, y);
                let shade = (4 + fray - y as i16).max(0) as u8 * 8;
                return (
                    (
                        soil.0.saturating_sub(shade),
                        soil.1.saturating_sub(shade),
                        soil.2.saturating_sub(shade),
                        255,
                    ),
                    height,
                );
            }
            let blade = field(x + y / 2, y, 1, 4, 11);
            let edge = if id == GRASS_BANK { y as i16 * 2 } else { 0 };
            (
                shade(
                    [94 + patch, 152, 59 - patch / 2],
                    patch / 2 + clump + blade / 2 + grain / 4 - edge,
                ),
                clump + blade / 2 + 8,
            )
        }
        block::DIRT | block::SAND => {
            let sand = id == block::SAND;
            let base = if sand { [222, 197, 143] } else { [136, 97, 65] };
            let pebble = (clump + field(x, y, 2, 2, 71) / 2 - 9).max(0);
            let value = patch + clump / 2 + grain / 2 + pebble * 3;
            let softness = if sand { 2 } else { 1 };
            (
                shade(base, value / softness),
                (clump + pebble * 2 + grain / 4) / softness,
            )
        }
        block::LEAVES | CANOPY => {
            let rgb = if id == CANOPY {
                [76, 129, 50]
            } else {
                [38, 85, 42]
            };
            (shade(rgb, patch + clump + grain / 3), clump)
        }
        block::NEEDLES | NEEDLE_TOP => {
            let rgb = if id == NEEDLE_TOP { [50, 94, 74] } else { [26, 58, 50] };
            (shade(rgb, patch + clump + grain / 3), clump)
        }
        block::SANDSTONE => {
            // Layers of sand, pressed and washed out.
            let wave = field(x, 0, 16, 1, 41) / 5;
            let row = (y as i16 + 64 + wave) as usize;
            let layer = field(0, row, 1, 6, 43);
            let gap = (row % 21 < 2) as i16;
            (shade([208, 178, 122], layer + patch / 3 + grain / 3 - gap * 34), layer / 2 - gap * 12)
        }
        block::HELM => {
            // A wheel with eight spokes on a panel.
            let (dx, dy) = (x as i32 * 2 - 63, y as i32 * 2 - 63);
            let r = dx * dx + dy * dy;
            let spoke = dx.abs() < 5 || dy.abs() < 5 || (dx - dy).abs() < 7 || (dx + dy).abs() < 7;
            let (rim, hub) = ((1300..2000).contains(&r), r < 130);
            let handle = spoke && (2000..3100).contains(&r);
            let edge = x < 4 || y < 4 || x > 59 || y > 59;
            let (base, high) = if hub { ([206, 166, 84], 40) } else if rim { ([150, 98, 52], 30) } else if handle || spoke && r < 1300 { ([172, 118, 66], 22) } else if edge { ([116, 78, 46], 14) } else { ([84, 58, 38], -12) };
            (shade(base, field(x, y, 14, 3, 53) / 2 + grain / 4), high)
        }
        block::WHEEL => {
            // An iron tyre around wood, dark beside it.
            let (dx, dy) = (x as i32 * 2 - 63, y as i32 * 2 - 63);
            let r = dx * dx + dy * dy;
            let spoke = dx.abs() < 6 || dy.abs() < 6 || (dx - dy).abs() < 8 || (dx + dy).abs() < 8;
            let (base, high) = if r > 3900 { ([44, 36, 31], -30) } else if r > 3100 { ([120, 126, 132], 34) } else if r > 2200 { ([140, 94, 54], 24) } else if r < 240 { ([134, 140, 146], 38) } else if spoke { ([166, 116, 68], 16) } else { ([38, 31, 27], -26) };
            (shade(base, field(x, y, 5, 5, 54) / 3 + grain / 4), high)
        }
        BENCH_TOP => {
            // Thick boards in a frame, with a rule along one side.
            let rim = x.min(y).min(63 - x).min(63 - y);
            let gap = rim >= 6 && y % 13 == 6;
            let mark = (50..56).contains(&y) && (8..56).contains(&x);
            if mark {
                let line = x % 8 == 0 || x % 4 == 0 && y < 53;
                (shade(if line { [70, 58, 44] } else { [214, 190, 130] }, grain / 4), 14)
            } else {
                let base = if rim < 6 { [112, 72, 42] } else { [188, 138, 84] };
                (shade(base, field(x, y, 24, 2, 51) / 2 + grain / 4 - gap as i16 * 60), if gap { -24 } else if rim == 6 { -10 } else { 6 })
            }
        }
        block::WORKBENCH => {
            // Two legs, a drawer with a knob and a saw on the wall behind.
            let leg = x < 9 || x >= 55 || y < 11;
            let drawer = (15..49).contains(&x) && (17..33).contains(&y);
            let edge = drawer && (x == 15 || x == 48 || y == 17 || y == 32);
            let knob = (30..34).contains(&x) && (23..27).contains(&y);
            let blade = (14..50).contains(&x) && (42..50).contains(&y) && y - 42 < 9 - (x - 14) / 7;
            let base = if knob || blade { [176, 184, 190] } else if leg { [122, 80, 46] } else if drawer { [186, 134, 80] } else { [96, 62, 38] };
            let high = if knob { 40 } else if edge { -20 } else if leg { 24 } else if drawer || blade { 10 } else { -14 };
            (shade(base, field(x, y, 3, 18, 52) / 2 + grain / 4 - edge as i16 * 45), high)
        }
        block::CACTUS => {
            // Ribs with pale thorns.
            let rib = [0, 5, 9, 11, 11, 9, 5, 0][x % 8] as i16;
            let thorn = x % 8 == 3 && (y + x * 3) % 11 < 2;
            if thorn {
                (shade([228, 222, 176], grain / 3), 16)
            } else {
                (shade([72, 124, 62], rib * 3 - 18 + patch / 3 + grain / 4), rib)
            }
        }
        block::WOOD_LOG => {
            let bend = field(x, y, 8, 16, 6) / 4;
            let u = (x as i16 + 64 + bend) as usize;
            let ridge = field(u, y, 4, 16, 13);
            let groove = field(u, y, 1, 8, 52);
            let fissure = (groove - ridge / 2 - 6).max(0);
            let value = ridge + patch / 2 + groove / 2 + grain / 3 - fissure * 4;
            (
                shade([131, 90, 57], value),
                ridge + groove / 3 - fissure * 2,
            )
        }
        PINE_BARK => {
            let ridge = field(x, y, 8, 8, 13);
            let groove = (field(x, y, 4, 4, 52) - 5).max(0);
            (shade([126, 88, 68], ridge + patch / 2 + grain / 3 - groove * 2), ridge / 2 - groove)
        }
        CUT_LOG => {
            let dx = x as f32 - 30.0;
            let dy = y as f32 - 32.0;
            let r2 = dx * dx + dy * dy;
            let mut radius = 30.0;
            for _ in 0..5 {
                radius = (radius + r2 / radius) * 0.5;
            }
            let band = (radius * 4.0) as i16 + patch / 2;
            if band > 119 || x < 2 || x >= 62 || y < 2 || y >= 62 {
                (shade([108, 72, 48], clump + grain / 3), clump)
            } else {
                let ring = if band % 15 <= 3 { 1 } else { 0 };
                (
                    shade([201, 151, 93], patch + grain / 3 - ring * 29),
                    -ring * 5,
                )
            }
        }
        STRAW => {
            // Stalks across each other, dark between them.
            let lean = (x as i16 + 64 + field(x, y, 16, 16, 84) / 4) as usize % 64;
            let stalk = field(lean, y, 1, 16, 85);
            let over = field(x, (y + lean / 3) % 64, 8, 1, 86);
            let gap = (3 - stalk).max(0) + (-over - 7).max(0);
            (shade([204, 168, 84], stalk + over / 2 + clump / 3 - gap * 4), stalk + over / 2 - gap)
        }
        WOOL => {
            let curl = field(x + field(x, y, 8, 8, 5) as usize % 64, y, 4, 4, 81);
            (shade([232, 224, 208], curl + clump / 2), curl)
        }
        // The same in the colours of flowers.
        id if block::dyed(id).is_some() => {
            let (r, g, b) = block::TONES[block::dyed(id).unwrap_or(0) as usize];
            let ((light, ..), curl) = material(WOOL, x, y);
            (shade([r, g, b].map(|c| (c * 255.0) as i16), (light as i16 - 232) * 3 / 4), curl)
        }
        FUR | HAIR => {
            let strand = field(x, y, 1, 8, 83);
            let base = if id == FUR { [176, 132, 88] } else { [92, 62, 40] };
            (shade(base, strand / 2 + clump / 2), strand / 2)
        }
        SKIN => (shade([232, 160, 112], clump / 5 + grain / 10), 0),
        block::GLASS | block::RED_GLASS | block::GREEN_GLASS | block::AMBER_GLASS => {
            let sheen = if (x + y) % 64 / 8 == 3 { 18 } else { 0 };
            let tone = match id {
                block::RED_GLASS => [196, 40, 48],
                block::GREEN_GLASS => [58, 152, 84],
                block::AMBER_GLASS => [222, 150, 44],
                _ => [178, 214, 216],
            };
            (shade(tone, sheen + patch / 6), 0)
        }
        // A crate with a warning.
        block::CHARGE => {
            let edge = x < 4 || x >= 60 || y < 4 || y >= 60;
            if edge {
                (shade([74, 66, 44], grain / 4 + clump / 2), 4)
            } else if (22..42).contains(&y) {
                let stripe = (x + y) / 9 % 2 == 0;
                (shade(if stripe { [232, 184, 44] } else { [34, 32, 32] }, clump / 4), 2)
            } else {
                let plank = y % 9 == 0;
                (shade([128, 112, 66], patch / 2 + grain / 4 - plank as i16 * 34), -(plank as i16) * 4)
            }
        }
        block::RAIL => {
            // Steel, worn bright along the middle.
            let worn = 10 - (y as i16 - 32).abs() / 2;
            (shade([134, 136, 142], worn + field(x, y, 16, 1, 91) / 3 + grain / 6), 0)
        }
        block::LOCO => {
            // Green enamel, almost even.
            (shade([30, 88, 62], patch / 9 + grain / 12), 0)
        }
        block::EXPRESS => {
            // White lacquer, almost without a trace.
            (shade([226, 230, 233], patch / 12 + grain / 16), 0)
        }
        block::COACH => {
            // Narrow boards under red varnish.
            let gap = x % 8 == 0;
            (shade([150, 34, 30], field(x, y, 2, 24, 92) / 6 + grain / 9 - gap as i16 * 40), -(gap as i16) * 6)
        }
        block::HOPPER => {
            // Plates with rivets along the seams, a little rust.
            let (u, v) = (x % 32, y % 32);
            let seam = u < 2 || v < 2;
            let rivet = (4..7).contains(&u) && v % 8 < 3 || (4..7).contains(&v) && u % 8 < 3;
            let rust = (patch - 5).max(0);
            let light = rivet as i16 * 22 - seam as i16 * 30 + grain / 6 + clump / 4;
            (shade([88 + rust * 5, 94 + rust, 104 - rust * 2], light), rivet as i16 * 12 - seam as i16 * 8)
        }
        block::CABLE => (shade([190, 106, 58], clump / 2 + grain / 6), clump / 3),
        COPPER_LIVE => (shade([255, 176, 84], clump / 4), 0),
        block::SWITCH => {
            let rim = x < 4 || x >= 60 || y < 4 || y >= 60;
            (shade([168, 176, 184], patch / 4 + grain / 8 - rim as i16 * 40), -(rim as i16) * 5)
        }
        block::BATTERY => {
            let rim = x < 4 || x >= 60 || y < 4 || y >= 60;
            // A bolt in the middle.
            let (u, v) = (x as i16 - 32, y as i16 - 32);
            let bolt = v.abs() < 20 && if v < 0 { (u + v / 2 + 2).abs() < 5 } else { (u + v / 2 - 8).abs() < 5 } || v.abs() < 3 && u.abs() < 9;
            if bolt {
                (shade([250, 206, 74], 0), 3)
            } else if rim {
                (shade([150, 158, 164], clump / 2), 4)
            } else {
                (shade([44, 74, 62], patch / 3 + grain / 6), 0)
            }
        }
        block::LAMP | LAMP_LIT => {
            let frame = x < 5 || x >= 59 || y < 5 || y >= 59 || (30..34).contains(&x) || (30..34).contains(&y);
            if frame {
                (shade([92, 88, 84], clump / 2), 6)
            } else if id == LAMP_LIT {
                ((255, 236, 178, 255), 0)
            } else {
                (shade([206, 198, 178], patch / 3), 0)
            }
        }
        block::GATE_AND..=block::GATE_NOT => {
            let rim = x < 3 || x >= 61 || y < 3 || y >= 61;
            if sign((id - block::GATE_AND) as usize, x, y) {
                ((238, 244, 236, 255), 1)
            } else if (28..36).contains(&x) && y < 12 {
                // Points to the output.
                (shade([236, 160, 76], 0), 2)
            } else {
                (shade([32, 92, 74], patch / 4 + grain / 8 - rim as i16 * 24), 0)
            }
        }
        // Woven threads.
        TROUSERS | RED | SHIRT..=SHIRT_END => {
            let base = match id {
                TROUSERS => [62, 74, 108],
                RED => [208, 62, 50],
                _ => [[70, 126, 190], [84, 150, 86], [222, 170, 66], [186, 80, 70], [140, 98, 170]][(id - SHIRT) as usize % 5],
            };
            let weave = if (x / 2 + y / 2) % 2 == 0 { 4 } else { -4 };
            (shade(base, weave + clump / 3 + grain / 8), weave / 2)
        }
        PETAL => {
            // Fine veins.
            let vein = if x % 9 < 2 { -9 } else { 0 };
            (shade([224, 164, 2], patch / 4 + clump / 3 + vein), vein / 3)
        }
        METAL => {
            let seam = x % 32 < 2 || y % 32 < 2;
            (shade([178, 188, 196], patch / 3 + grain / 8 - seam as i16 * 34), -(seam as i16) * 6)
        }
        DARK => (shade([26, 26, 32], grain / 8), 0),
        GLOW => ((110, 226, 255, 255), 0),
        // Threads along the ring.
        PLASMA => {
            let thread = field(x, y, 16, 2, 93) * 5;
            (((236 + thread / 4).clamp(0, 255) as u8, (120 + thread).clamp(0, 255) as u8, (226 + thread / 3).clamp(0, 255) as u8, 255), 0)
        }
        HUSK => {
            let crack = (field(x, y, 2, 8, 91) + field(x, y, 8, 2, 92) - 11).max(0);
            (shade([82, 78, 84], patch / 2 + clump - crack * 4), clump / 2 - crack * 2)
        }
        _ => (base_color(id, x / 4, y / 4), 0),
    }
}

/// Layer small leaves and long folded blades. Draw across tile boundaries
/// using modular coordinates, then derive normals from the resulting relief.
fn foliage(tile: &mut [(Color, i16)], id: block::Id) {
    let grass = id == block::GRASS;
    let n = if grass { 490 } else { 115 };
    for i in 0..n {
        let hash = |k| simple_hash(i, k, id) as i16 + 16;
        let x = hash(0) * 2 + hash(1) % 2;
        let y = hash(2) * 2 + hash(3) % 2;
        let lean = hash(4) - 16;
        let len = if grass {
            2 + hash(5) % 4
        } else {
            4 + hash(5) % 4
        };
        let turn = hash(6) % 2 == 0;
        let green = hash(7) - 15;
        let surface = hash(8) - 13;
        for v in -len..=len {
            let span = if grass {
                0
            } else {
                (len * len - v * v) / (len * 2)
            };
            for u in -span..=span {
                let width = u + (v * lean) / 24;
                let (dx, dy) = if turn { (v, width) } else { (width, v) };
                let idx = ((y + dy + 64) % 64 * 64 + (x + dx + 64) % 64) as usize;
                let (rgb, light, height) = if grass {
                    ([110 + green, 164, 58], surface + v * 3, 10 + v)
                } else {
                    let rgb = if id == NEEDLE_TOP {
                        [62 + green, 112, 84]
                    } else if id == block::NEEDLES {
                        [36 + green / 2, 76, 62]
                    } else if id == CANOPY {
                        [104 + green, 161, 57]
                    } else {
                        [61 + green, 125, 54]
                    };
                    let ridge = if u == 0 { 14 } else { -u * 5 };
                    (rgb, surface + ridge + v * 2, 15 + span * 2 - u.abs() * 3)
                };
                tile[idx] = (shade(rgb, light), height);
            }
        }
    }
}

/// Points of a tile on graphics cards without layers. A border of an eighth goes around it,
/// so smaller levels and smooth edges never mix in a neighbour.
pub const FINE: usize = 256;
pub const WIDE: usize = ATLAS_COLS * (FINE + FINE / 4);
/// Large tiles need much memory, so there are only as many rows as needed.
/// The shader of the land counts with the same number.
pub const FINE_ROWS: usize = 6;
pub const HIGH: usize = FINE_ROWS * (FINE + FINE / 4);

/// All tiles in the large size, one after the other: place, colours, slopes.
pub fn fine_tiles() -> impl Iterator<Item = ([usize; 2], [Vec<u8>; 2])> {
    let step = FINE + FINE / 4;
    (0..FLAT_COUNT).map(move |id| ([id % ATLAS_COLS * step, id / ATLAS_COLS * step], fine::framed(tile_at(id), FINE, softness(tile_at(id)))))
}

/// Heights of a material, see `stuff::DEEP`.
pub fn heights(id: block::Id, size: usize) -> Vec<f32> {
    fine::heights(tile_at(id as usize), size)
}

/// Height, roughness, open air and metal of a layer.
pub fn stuff(id: usize, size: usize) -> Vec<u8> {
    stuff::picture(tile_at(id), size)
}

/// A material in any size: colours and slopes.
pub fn layer(id: usize, size: usize) -> [Vec<u8>; 2] {
    fine::layer(tile_at(id), size, softness(tile_at(id)))
}

/// How much broad patches of light and dark show on a material.
fn softness(id: block::Id) -> u8 {
    match id {
        block::GRASS | GRASS_BANK | block::LEAVES | CANOPY | block::NEEDLES | NEEDLE_TOP => 255,
        block::DIRT | block::SAND | block::WOOD_LOG | PINE_BARK => 84,
        _ => 0,
    }
}

pub fn generate_atlas() -> Atlas {
    let bytes = ATLAS_W * ATLAS_H * 4;
    let mut atlas = Atlas {
        sprays: sprays::image(),
        color: alloc::vec![0;bytes],
        normals: alloc::vec![0;bytes],
    };
    let mut tile = alloc::vec![((0,0,0,0),0); TEX_SIZE*TEX_SIZE];
    for id in 0..TILE_COUNT {
        let base = id / ATLAS_COLS * TEX_SIZE * ATLAS_W + id % ATLAS_COLS * TEX_SIZE;
        let id = tile_at(id);
        match fine::reduced(id) {
            Some(picture) => tile = picture,
            None => {
                tile.iter_mut().enumerate().for_each(|(i, pixel)| *pixel = material(id, i % TEX_SIZE, i / TEX_SIZE));
                if matches!(id, block::GRASS | block::LEAVES | CANOPY | block::NEEDLES | NEEDLE_TOP) {
                    foliage(&mut tile, id);
                }
            }
        }
        let tint = softness(id);
        for y in 0..TEX_SIZE {
            for x in 0..TEX_SIZE {
                let i = (base + y * ATLAS_W + x) * 4;
                let ((r, g, b, a), _) = tile[y * TEX_SIZE + x];
                // Store the difference to a low-pass green channel in
                // otherwise unused alpha. Fade fine leaf/grass contrast at
                // distance without a second albedo lookup or atlas bleed.
                let a = if tint > 0 {
                    let green = |u: usize, v: usize| {
                        tile[(v % TEX_SIZE) * TEX_SIZE + u % TEX_SIZE].0 .1 as i16
                    };
                    let mut sum = 0;
                    for dy in 0..5 {
                        for dx in 0..5 {
                            sum += green(x + TEX_SIZE + dx - 2, y + TEX_SIZE + dy - 2);
                        }
                    }
                    (128 + sum / 25 - g as i16).clamp(1, 255) as u8
                } else {
                    a
                };
                atlas.color[i..i + 4].copy_from_slice(&[r, g, b, a]);
                let height =
                    |u: usize, v: usize| tile[(v % TEX_SIZE) * TEX_SIZE + u % TEX_SIZE].1 as f32;
                let dx = (height(x + TEX_SIZE - 1, y) - height(x + 1, y)) * 0.023;
                let dy = (height(x, y + TEX_SIZE - 1) - height(x, y + 1)) * 0.023;
                let squared = dx * dx + dy * dy + 1.0;
                let mut len = 1.0;
                for _ in 0..3 {
                    len = 0.5 * (len + squared / len);
                }
                let encode = |v: f32| (128.0 + 127.0 * v / len) as u8;
                atlas.normals[i..i + 4].copy_from_slice(&[
                    encode(dx),
                    encode(dy),
                    encode(1.0),
                    tint,
                ]);
            }
        }
    }
    atlas
}

/// The painted colours in the tone of a season and under snow. `tones` are
/// those of `Weather::tones`, for ground and leaves.
pub fn seasonal(color: &[u8], tones: &[[f32; 4]; 2], snow: f32) -> Vec<u8> {
    let mut out = color.to_vec();
    for (id, tone, covered) in [
        (block::GRASS, &tones[0], true),
        (GRASS_BANK, &tones[0], false),
        (block::LEAVES, &tones[1], false),
        (CANOPY, &tones[1], true),
        (NEEDLE_TOP, &[0.0; 4], true),
    ] {
        let base = slot(id) / ATLAS_COLS * TEX_SIZE * ATLAS_W + slot(id) % ATLAS_COLS * TEX_SIZE;
        for y in 0..TEX_SIZE {
            for x in 0..TEX_SIZE {
                let i = (base + y * ATLAS_W + x) * 4;
                let c = [0, 1, 2].map(|k| color[i + k] as f32 / 255.0);
                let green = ((c[1] - c[0].max(c[2])) * 7.0).clamp(0.0, 1.0) * tone[3];
                let grey = c[0] * c[0] * 0.3 + c[1] * c[1] * 0.6 + c[2] * c[2] * 0.1;
                // Dark gaps between the blades stay free the longest.
                let white = if covered { (snow * 2.4 - 0.7 + c[1]).clamp(0.0, 1.0) * (snow * 4.0).min(1.0) } else { 0.0 };
                for (k, frost) in [0.80, 0.84, 0.90].into_iter().enumerate() {
                    let dyed = crate::math::sqrt((grey * tone[k]).max(0.0001));
                    let v = c[k] + (dyed - c[k]) * green;
                    out[i + k] = ((v + (frost - v) * white).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                }
                let relief = color[i + 3] as f32;
                out[i + 3] = (relief + (128.0 - relief) * white) as u8;
            }
        }
    }
    out
}

pub const CLOUD_SIZE: usize = 64;

/// Periodic value noise. Both the sky and its reflection sample this same
/// density field so movements of the camera or the cloud layer stay in sync.
pub fn cloud_density() -> [u8; CLOUD_SIZE * CLOUD_SIZE * 4] {
    fn octave(x: usize, y: usize, cell: usize) -> i32 {
        let scale = cell as i32;
        let fx = (x % cell) as i32;
        let fy = (y % cell) as i32;
        let lattice = |dx, dy| {
            let period = CLOUD_SIZE / cell;
            simple_hash((x / cell + dx) % period, (y / cell + dy) % period, 61) as i32
        };
        let row = |dy| lattice(0, dy) * (scale - fx) + lattice(1, dy) * fx;
        (row(0) * (scale - fy) + row(1) * fy) / (scale * scale)
    }
    let mut pixels = [0; CLOUD_SIZE * CLOUD_SIZE * 4];
    for y in 0..CLOUD_SIZE {
        for x in 0..CLOUD_SIZE {
            let density = 8 * octave(x, y, 16)
                + 6 * octave(x, y, 8)
                + 4 * octave(x, y, 4)
                + 2 * octave(x, y, 2);
            let d = (110 + density).clamp(0, 255) as u8;
            let i = (y * CLOUD_SIZE + x) * 4;
            pixels[i..i + 4].copy_from_slice(&[d, d, d, 255]);
        }
    }
    pixels
}
