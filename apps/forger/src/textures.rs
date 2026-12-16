use crate::block;

pub const TEX_SIZE: usize = 16;
pub const ATLAS_COLS: usize = 5;
pub const ATLAS_ROWS: usize = 5;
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

fn simple_hash(px: usize, py: usize, id: u8) -> i8 {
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
const GRASS_BANK: u8 = block::BLOCK_COUNT as u8;
const CUT_LOG: u8 = GRASS_BANK + 1;
const CANOPY: u8 = CUT_LOG + 1;
const FLAME: u8 = CANOPY + 1;
const TILE_COUNT: usize = FLAME as usize + 1;
const _: () = assert!(TILE_COUNT <= ATLAS_COLS * ATLAS_ROWS);

fn shade(rgb: [i16; 3], light: i16) -> (u8, u8, u8, u8) {
    let [r, g, b] = rgb.map(|c| (c + light).clamp(0, 255) as u8);
    (r, g, b, 255)
}

/// Procedural pixel art shared by inventory icons and the world. The coarse
/// patterns give the materials structure at a distance, the fine grain is
/// kept low-contrast to avoid flicker when nearest filtering is used.
pub fn gen_pixel(id: u8, px: usize, py: usize) -> (u8, u8, u8, u8) {
    let x = px % TEX_SIZE;
    let y = py % TEX_SIZE;
    let noise = |u, v| simple_hash(u, v, id) as i16;
    let grain = noise(x, y);
    let blotch = noise(x / 2, y / 2);
    match id {
        block::AIR => (0, 0, 0, 0),
        block::GRASS => {
            let tuft = noise((x + y / 2) / 2, y / 3);
            let blade = if tuft > 9 && y % 3 == 0 { 13 } else { 0 };
            shade(
                [113 + tuft, 169, 74 - tuft / 2],
                blotch / 2 + grain / 3 + blade,
            )
        }
        GRASS_BANK => {
            // v=0 is the upper edge of a vertical face.
            let fringe = (4 + noise(x / 2, 0) / 6 + noise(x, 1) / 12) as usize;
            if y < fringe {
                shade([103, 163, 63], grain / 3 + blotch / 2 - y as i16 * 5)
            } else if y == fringe {
                shade([79, 78, 40], grain / 2)
            } else {
                gen_pixel(block::DIRT, x, y)
            }
        }
        block::DIRT => {
            let fleck = if grain > 13 && blotch < 2 { 17 } else { 0 };
            shade([148, 101, 69], blotch + grain / 2 + fleck)
        }
        block::STONE => shade(
            [134, 140, 153],
            grain / 3 + noise((x + y / 3) / 4, y / 2) / 2,
        ),
        block::SAND => {
            let dune = noise((x + y) / 5, y);
            shade(
                [234, 208, 155],
                dune / 3 + grain / 3 + if grain == -16 { -15 } else { 0 },
            )
        }
        block::GRAVEL => shade([140, 130, 126], blotch + grain),
        block::WOOD_LOG => {
            let bark = noise(x / 2, 0);
            let cut = if x % 2 == 0 { -10 } else { 8 };
            shade([132, 83, 49], bark + cut + grain / 3 + noise(x, y / 5) / 2)
        }
        CUT_LOG => {
            let dx = x as i16 - 7;
            let dy = y as i16 - 8;
            let ring = dx * dx + dy * dy;
            if x == 0 || y == 0 || x == 15 || y == 15 || ring > 77 {
                shade([106, 67, 42], blotch)
            } else {
                let knot = matches!(ring, 0..=2 | 9..=14 | 25..=32 | 49..=55);
                shade([204, 148, 86], grain / 3 - if knot { 31 } else { 0 })
            }
        }
        block::LEAVES | CANOPY => {
            // Clusters of staggered two-tone leaves with a brighter crown.
            let u = (x + 2 * (y / 4)) % 16;
            let vein = if (u % 4) + (y % 4) <= 2 { 13 } else { -5 };
            let tint = if id == CANOPY {
                [87, 155, 65]
            } else {
                [49, 122, 62]
            };
            let (r, g, b, _) = shade(tint, vein + noise(u / 4, y / 4) + grain / 3);
            (r, g, b, 214)
        }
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
            gen_pixel(block::STONE, x, y)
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
                    [81, 87, 100]
                };
                shade(mortar, grain / 3)
            } else {
                let stone = if id == block::BRICK {
                    [177, 80, 57]
                } else {
                    [131, 135, 141]
                };
                shade(
                    stone,
                    noise(u / 8, y / 4) + grain / 3 + 15 - (y % 4) as i16 * 9,
                )
            }
        }
        block::SNOW => shade([225, 238, 249], blotch / 3 + grain / 4),
        block::GLASS => {
            if x == 0 || y == 0 || x == 15 || y == 15 {
                (127, 182, 191, 170)
            } else if matches!(x + y, 7 | 8 | 12 | 22) {
                (232, 249, 253, 130)
            } else {
                (166, 215, 227, 52)
            }
        }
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

pub fn face_block_id(id: u8, face: Face) -> u8 {
    match (id, face) {
        (block::GRASS, Face::Bottom) => block::DIRT,
        (block::GRASS, Face::Top) => block::GRASS,
        (block::GRASS, _) => GRASS_BANK,
        (block::WOOD_LOG, Face::Top | Face::Bottom) => CUT_LOG,
        (block::LEAVES, Face::Top) => CANOPY,
        (block::TORCH, Face::Top) => FLAME,
        _ => id,
    }
}

pub fn block_uv(id: u8) -> (f32, f32, f32, f32) {
    let col = (id as usize) % ATLAS_COLS;
    let row = (id as usize) / ATLAS_COLS;
    let u0 = col as f32 / ATLAS_COLS as f32;
    let v0 = row as f32 / ATLAS_ROWS as f32;
    let u1 = (col + 1) as f32 / ATLAS_COLS as f32;
    let v1 = (row + 1) as f32 / ATLAS_ROWS as f32;
    // Protect tile selection from small interpolation errors along the edges.
    let du = 0.5 / ATLAS_W as f32;
    let dv = 0.5 / ATLAS_H as f32;
    (u0 + du, v0 + dv, u1 - du, v1 - dv)
}

pub fn generate_atlas() -> [u8; ATLAS_W * ATLAS_H * 4] {
    let mut atlas = [0u8; ATLAS_W * ATLAS_H * 4];

    for id in 0..TILE_COUNT {
        let col = id % ATLAS_COLS;
        let row = id / ATLAS_COLS;
        let base_x = col * TEX_SIZE;
        let base_y = row * TEX_SIZE;

        for py in 0..TEX_SIZE {
            for px in 0..TEX_SIZE {
                let (r, g, b, a) = gen_pixel(id as u8, px, py);
                let idx = ((base_y + py) * ATLAS_W + (base_x + px)) * 4;
                atlas[idx] = r;
                atlas[idx + 1] = g;
                atlas[idx + 2] = b;
                atlas[idx + 3] = a;
            }
        }
    }

    atlas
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
