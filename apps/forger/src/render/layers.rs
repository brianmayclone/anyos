//! The finished materials on the graphics card: a layer for each, colours and
//! slopes apart. They arrive in parts, so no picture has to wait for them.

use alloc::vec::Vec;
use libgl_client as gl;

use crate::textures::{blocks, store, TILE_COUNT};

const FORMATS: [u32; store::KINDS] = [gl::GL_COMPRESSED_RGBA_BPTC_UNORM_EXT, gl::GL_COMPRESSED_RED_GREEN_RGTC2_EXT, gl::GL_COMPRESSED_RGBA_BPTC_UNORM_EXT];
/// Bytes that go to the card per picture.
const PART: usize = 3 << 20;

fn begin() -> u32 {
    let mut ids = [0];
    gl::gen_textures(1, &mut ids);
    gl::bind_texture(gl::GL_TEXTURE_2D_ARRAY, ids[0]);
    gl::tex_parameteri(gl::GL_TEXTURE_2D_ARRAY, gl::GL_TEXTURE_MIN_FILTER, gl::GL_LINEAR_MIPMAP_LINEAR as i32);
    gl::tex_parameteri(gl::GL_TEXTURE_2D_ARRAY, gl::GL_TEXTURE_MAG_FILTER, gl::GL_LINEAR as i32);
    ids[0]
}

fn size(level: usize) -> [i32; 3] {
    [store::side(level) as i32, store::side(level) as i32, TILE_COUNT as i32]
}

/// Tries a tiny texture of each format. A driver may offer more than the
/// system below it carries out.
pub fn work() -> bool {
    while gl::get_error() != gl::GL_NO_ERROR {}
    FORMATS.iter().all(|&format| {
        let id = begin();
        gl::tex_array_image(0, format, [4, 4, 2], Some(&[0; 2 * blocks::BYTES]));
        let fine = gl::get_error() == gl::GL_NO_ERROR;
        gl::bind_texture(gl::GL_TEXTURE_2D_ARRAY, 0);
        gl::delete_textures(&[id]);
        fine
    })
}

/// One kind of picture in its small levels only.
pub fn coarse(kind: usize, mut data: &[u8]) -> u32 {
    let id = begin();
    for level in store::COARSE_LEVEL..store::LEVELS {
        let (now, rest) = data.split_at(store::level_bytes(level));
        gl::tex_array_image((level - store::COARSE_LEVEL) as i32, FORMATS[kind], size(level), Some(now));
        data = rest;
    }
    gl::bind_texture(gl::GL_TEXTURE_2D_ARRAY, 0);
    id
}

/// All levels of a file on their way to the card.
pub struct Upload {
    pub kind: usize,
    pub id: u32,
    file: Vec<u8>,
    at: usize,
    /// The largest level this card takes.
    first: usize,
    level: usize,
    layer: usize,
}

impl Upload {
    pub fn new(kind: usize, file: Vec<u8>) -> Self {
        Self { kind, id: begin(), file, at: store::HEAD, first: 0, level: 0, layer: 0 }
    }

    /// Points along an edge of a layer.
    pub fn side(&self) -> usize {
        store::side(self.first)
    }

    /// The next part. True once everything is there.
    pub fn step(&mut self) -> bool {
        gl::bind_texture(gl::GL_TEXTURE_2D_ARRAY, self.id);
        let mut room = PART;
        while self.level < store::LEVELS && room > 0 {
            let format = FORMATS[self.kind];
            let one = blocks::along(store::side(self.level)).pow(2) * blocks::BYTES;
            let [side, _, all] = size(self.level);
            let level = (self.level - self.first) as i32;
            if self.layer == 0 {
                gl::tex_array_image(level, format, [side, side, all], None);
                if level == 0 && self.first + 1 < store::COARSE_LEVEL && gl::get_error() != gl::GL_NO_ERROR {
                    // Too large for this card, half the size may fit.
                    self.at += store::level_bytes(self.level);
                    self.first += 1;
                    self.level += 1;
                    continue;
                }
            }
            let count = (room / one).clamp(1, TILE_COUNT - self.layer);
            let part = &self.file[self.at..self.at + count * one];
            gl::tex_array_sub_image(level, [0, 0, self.layer as i32], [side, side, count as i32], format, part);
            self.at += part.len();
            room = room.saturating_sub(part.len());
            self.layer += count;
            if self.layer == TILE_COUNT {
                (self.level, self.layer) = (self.level + 1, 0);
            }
        }
        gl::bind_texture(gl::GL_TEXTURE_2D_ARRAY, 0);
        self.level == store::LEVELS
    }
}
