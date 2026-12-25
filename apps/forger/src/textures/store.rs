//! Finished pictures of the materials as files. The build paints them once
//! (tools/forger-textures), the game only loads them.

// The sources are hashed while compiling, which takes a moment.
#![allow(long_running_const_eval)]

use alloc::vec::Vec;

use super::{generate_atlas, fine_tiles, Atlas, ATLAS_COLS, ATLAS_H, ATLAS_W, FINE, HIGH, WIDE};

/// Colours and slopes of the small atlas, one after the other.
pub const SMALL: &str = "materials.tex";
/// Colours and slopes of the large tiles.
pub const LARGE: [&str; 2] = ["colors.tex", "slopes.tex"];
pub const SMALL_BYTES: usize = 2 * ATLAS_W * ATLAS_H * 4;
pub const LARGE_BYTES: usize = WIDE * HIGH * 4;
/// The large tiles at a quarter of their size, colours and slopes. The game
/// begins with them while the large ones are still being read.
pub const COARSE: &str = "coarse.tex";
pub const COARSE_SIZE: [usize; 2] = [WIDE / 4, HIGH / 4];
pub const COARSE_BYTES: usize = LARGE_BYTES / 8;

/// The pictures start here in a file.
pub const HEAD: usize = 16;
const MAGIC: [u8; 8] = *b"FORGTEX1";

/// Stands for the sources that paint: files of other sources are not used.
const KEY: u64 = {
    let sources: [&[u8]; 5] = [
        include_bytes!("../textures.rs"),
        include_bytes!("fine.rs"),
        include_bytes!("../block.rs"),
        include_bytes!("../math.rs"),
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
    let (color, normals) = open(file, SMALL_BYTES)?.split_at(SMALL_BYTES / 2);
    Some(Atlas { color: color.to_vec(), normals: normals.to_vec() })
}

pub fn pack_small() -> Vec<u8> {
    let atlas = generate_atlas();
    pack(&[&atlas.color, &atlas.normals])
}

/// Paints the large pictures. Only the build does this, or a game whose
/// files are missing.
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

pub fn pack_coarse(large: &[Vec<u8>; 2]) -> Vec<u8> {
    let [colors, slopes] = large.each_ref().map(|picture| half(&half(picture, WIDE), WIDE / 2));
    pack(&[&colors, &slopes])
}
