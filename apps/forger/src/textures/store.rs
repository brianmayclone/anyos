//! Finished pictures of the materials as files. The build paints them once
//! (tools/forger-textures), the game only loads them.

// The sources are hashed while compiling, which takes a moment.
#![allow(long_running_const_eval)]

use alloc::vec::Vec;

use super::{blocks, fine_tiles, generate_atlas, layer, stuff, Atlas, ATLAS_COLS, ATLAS_H, ATLAS_W, FINE, HIGH, TILE_COUNT, WIDE};

/// Small atlas, normals and the separate RGBA picture of tree branches.
pub const SMALL: &str = "materials.tex";
const PLANE: usize = ATLAS_W * ATLAS_H * 4;
pub const SMALL_BYTES: usize = 2 * PLANE + 4 * super::sprays::SIDE * super::sprays::HIGH;
/// Bytes of one picture with all tiles for cards without layers.
pub const LARGE_BYTES: usize = WIDE * HIGH * 4;
pub const COARSE_SIZE: [usize; 2] = [WIDE / 4, HIGH / 4];
pub const COARSE_BYTES: usize = LARGE_BYTES / 8;

/// Points of a layer. Every material has its own, in blocks that graphics
/// cards read as they are, down to a single point.
pub const LAYER: usize = 512;
pub const LEVELS: usize = LAYER.ilog2() as usize + 1;
/// Kinds of pictures that the layers have: colours, slopes, and what the stuff
/// is like, see `stuff.rs`.
pub const KINDS: usize = 3;
pub const LAYERS: [&str; KINDS] = ["colors.tex", "slopes.tex", "stuff.tex"];
/// Levels from here on are in a file of their own, for all kinds. The game begins
/// with them while the large ones are still being read.
pub const COARSE: &str = "coarse.tex";
pub const COARSE_LEVEL: usize = 3;

pub const fn side(level: usize) -> usize {
    LAYER >> level
}

/// Bytes of a level with all materials.
pub const fn level_bytes(level: usize) -> usize {
    blocks::along(side(level)) * blocks::along(side(level)) * blocks::BYTES * TILE_COUNT
}

/// Bytes of all levels from one on.
pub const fn layers_bytes(from: usize) -> usize {
    let (mut sum, mut level) = (0, from);
    while level < LEVELS {
        sum += level_bytes(level);
        level += 1;
    }
    sum
}

/// The pictures start here in a file.
pub const HEAD: usize = 16;
const MAGIC: [u8; 8] = *b"FORGTEX3";

/// Stands for the sources that paint: files of other sources are not used.
const KEY: u64 = {
    let sources: [&[u8]; 10] = [
        include_bytes!("../textures.rs"),
        include_bytes!("fine.rs"),
        include_bytes!("stuff.rs"),
        include_bytes!("leaves.rs"),
        include_bytes!("sprays.rs"),
        include_bytes!("caverns.rs"),
        include_bytes!("blocks.rs"),
        include_bytes!("../../../../libs/libforger/src/block.rs"),
        include_bytes!("../../../../libs/libforger/src/math.rs"),
        include_bytes!("../logo.rs"),
    ];
    let mut sum = 0xcbf2_9ce4_8422_2325_u64;
    let mut file = 0;
    while file < sources.len() {
        let mut i = 0;
        while i < sources[file].len() {
            sum = (sum ^ sources[file][i] as u64).wrapping_mul(0x100_0000_01b3);
            i += 1;
        }
        file += 1;
    }
    sum
};

pub fn pack(pictures: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEAD + pictures.iter().map(|p| p.len()).sum::<usize>());
    out.extend(MAGIC);
    out.extend(KEY.to_le_bytes());
    pictures.iter().for_each(|p| out.extend_from_slice(p));
    out
}

/// The pictures of a file, if it is whole and belongs to this game.
pub fn open(file: &[u8], bytes: usize) -> Option<&[u8]> {
    let (head, pictures) = file.split_at_checked(HEAD)?;
    (head[..8] == MAGIC && head[8..] == KEY.to_le_bytes() && pictures.len() == bytes).then_some(pictures)
}

pub fn small(file: &[u8]) -> Option<Atlas> {
    let (color, rest) = open(file, SMALL_BYTES)?.split_at(PLANE);
    let (normals, sprays) = rest.split_at(PLANE);
    Some(Atlas { sprays: sprays.to_vec(), color: color.to_vec(), normals: normals.to_vec() })
}

pub fn pack_small() -> Vec<u8> {
    let atlas = generate_atlas();
    pack(&[&atlas.color, &atlas.normals, &atlas.sprays])
}

/// Whether a file begins as one of this game.
pub fn fits(head: &[u8]) -> bool {
    head.len() >= HEAD && head[..8] == MAGIC && head[8..HEAD] == KEY.to_le_bytes()
}

/// Paints the large pictures for cards without layers.
pub fn paint_large() -> [Vec<u8>; 2] {
    let mut all = [(); 2].map(|_| alloc::vec![0; LARGE_BYTES]);
    let side = (FINE + FINE / 4) * 4;
    debug_assert_eq!(side * ATLAS_COLS, WIDE * 4);
    for ([x, y], parts) in fine_tiles() {
        for (whole, part) in all.iter_mut().zip(&parts) {
            for (row, line) in part.chunks_exact(side).enumerate() {
                let at = ((y + row) * WIDE + x) * 4;
                whole[at..at + side].copy_from_slice(line);
            }
        }
    }
    all
}

/// A picture of half the size, every point the mean of four.
fn half(picture: &[u8], wide: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(picture.len() / 4);
    for rows in picture.chunks_exact(wide * 8) {
        let (upper, lower) = rows.split_at(wide * 4);
        for (a, b) in upper.chunks_exact(8).zip(lower.chunks_exact(8)) {
            out.extend((0..4).map(|k| ((a[k] as u32 + a[k + 4] as u32 + b[k] as u32 + b[k + 4] as u32 + 2) / 4) as u8));
        }
    }
    out
}

/// The first pictures for cards without layers.
pub fn coarse(large: &[Vec<u8>; 2]) -> Vec<u8> {
    large.iter().flat_map(|picture| half(&half(picture, WIDE), WIDE / 2)).collect()
}

/// All levels of a material in blocks, one picture of each kind.
pub fn squeezed(id: usize) -> [Vec<Vec<u8>>; KINDS] {
    let mut kind = 0;
    let [colors, slopes] = layer(id, LAYER);
    [colors, slopes, stuff(id, LAYER)].map(|mut picture| {
        let block = [blocks::bc7, blocks::bc5, blocks::bc7][kind];
        kind += 1;
        (0..LEVELS)
            .map(|level| {
                if level > 0 {
                    picture = half(&picture, side(level - 1));
                }
                blocks::squeeze(&picture, side(level), block)
            })
            .collect()
    })
}

/// The files of the layers and the coarse one, from all materials in order.
pub fn pack_layers(materials: &[[Vec<Vec<u8>>; KINDS]]) -> [Vec<u8>; KINDS + 1] {
    let levels = |kind: usize, from: usize| (from..LEVELS).flat_map(move |level| materials.iter().map(move |m| &m[kind][level][..]));
    let [colors, slopes, stuff] = [0, 1, 2].map(|kind| pack(&levels(kind, 0).collect::<Vec<_>>()));
    let coarse = pack(&(0..KINDS).flat_map(|kind| levels(kind, COARSE_LEVEL)).collect::<Vec<_>>());
    [colors, slopes, stuff, coarse]
}
