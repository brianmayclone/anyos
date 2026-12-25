//! Writing a rectangle of one texture level. Rows of blocks for compressed
//! formats, rows of texels for all others.

/// 524(write, size of write, data, data bytes). 0 on success.
pub const SYS_GPU_3D_SURFACE_WRITE: u32 = 524;

/// The unit a format is stored in. Plain formats have blocks of one texel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    pub side: u32,
    pub bytes: u32,
}

/// `None` for formats that cannot be written this way.
pub fn block(target: u32, format: u32) -> Option<Block> {
    let bytes = match format {
        _ if target == 0 => return Some(Block { side: 1, bytes: 1 }),
        // BC1 with and without alpha, linear and sRGB, and BC4.
        105 | 106 | 109 | 110 | 113 | 114 => 8,
        // BC2, BC3, BC5 and BC7 (with BC6H).
        107 | 108 | 111 | 112 | 115 | 116 | 255..=258 => 16,
        _ => return super::virgl_texel_bytes(target, format).map(|bytes| Block { side: 1, bytes }),
    };
    Some(Block { side: 4, bytes })
}

/// Formats of textures that only the graphics card holds, as bits of a set.
pub const BC1_RGB: u32 = 1 << 0;
pub const BC1: u32 = 1 << 1;
pub const BC3: u32 = 1 << 2;
pub const BC5: u32 = 1 << 3;
pub const BC7: u32 = 1 << 4;
/// Four bytes for each texel. In a set it stands for texture arrays.
pub const RGBA8: u32 = 1 << 5;

/// How such a texture is stored, `None` if this is not one format.
pub fn stored_block(kind: u32) -> Option<Block> {
    match kind {
        BC1_RGB | BC1 => Some(Block { side: 4, bytes: 8 }),
        BC3 | BC5 | BC7 => Some(Block { side: 4, bytes: 16 }),
        RGBA8 => Some(Block { side: 1, bytes: 4 }),
        _ => None,
    }
}

impl Block {
    /// Bytes of one layer of this size.
    pub fn layer_bytes(&self, w: u32, h: u32) -> u64 {
        w.div_ceil(self.side) as u64 * h.div_ceil(self.side) as u64 * self.bytes as u64
    }
}

/// What a resource was created with.
#[derive(Clone, Copy, Debug)]
pub struct Shape {
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub layers: u32,
    pub last_level: u32,
    pub block: Block,
    pub volume: bool,
}

/// Position and size are texels of `level`, `z` is a layer, a face or a
/// slice of a volume. `stride` counts the bytes from one row to the next.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SurfaceWrite {
    pub resource: u32,
    pub level: u32,
    pub x: u32,
    pub y: u32,
    pub z: u32,
    pub w: u32,
    pub h: u32,
    pub stride: u32,
}

impl SurfaceWrite {
    pub fn from_words([resource, level, x, y, z, w, h, stride]: [u32; 8]) -> Self {
        Self { resource, level, x, y, z, w, h, stride }
    }

    pub fn words(&self) -> [u32; 8] {
        [self.resource, self.level, self.x, self.y, self.z, self.w, self.h, self.stride]
    }

    /// Bytes of one row without padding, and the number of rows.
    pub fn rows(&self, block: Block) -> (usize, usize) {
        let row = self.w.div_ceil(block.side) as usize * block.bytes as usize;
        (row, self.h.div_ceil(block.side) as usize)
    }

    /// Bytes the caller has to provide. `None` if the rectangle leaves the
    /// level, cuts a block or the rows overlap.
    pub fn bytes(&self, shape: &Shape) -> Option<usize> {
        if self.level > shape.last_level || self.w == 0 || self.h == 0 {
            return None;
        }
        let side = |full: u32| (full >> self.level).max(1);
        let slices = if shape.volume { side(shape.depth) } else { shape.layers };
        let inside = |at: u32, size: u32, full: u32| {
            // Only the last block of a level may be incomplete.
            at.checked_add(size).is_some_and(|end| {
                end <= full && at % shape.block.side == 0 && (end % shape.block.side == 0 || end == full)
            })
        };
        if self.z >= slices
            || !inside(self.x, self.w, side(shape.width))
            || !inside(self.y, self.h, side(shape.height))
        {
            return None;
        }
        let (row, rows) = self.rows(shape.block);
        if (self.stride as usize) < row {
            return None;
        }
        (rows - 1).checked_mul(self.stride as usize)?.checked_add(row)
    }

    /// `rows` packed rows of this rectangle from row `first` on.
    pub fn piece(&self, block: Block, first: usize, rows: usize) -> Self {
        let top = first as u32 * block.side;
        Self {
            y: self.y + top,
            h: (rows as u32 * block.side).min(self.h - top),
            stride: self.rows(block).0 as u32,
            ..*self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(width: u32, height: u32, last_level: u32, format: u32) -> Shape {
        Shape { width, height, depth: 1, layers: 1, last_level, block: block(2, format).unwrap(), volume: false }
    }

    fn write(level: u32, x: u32, y: u32, w: u32, h: u32, stride: u32) -> SurfaceWrite {
        SurfaceWrite { resource: 1, level, x, y, z: 0, w, h, stride }
    }

    #[test]
    fn rectangles_stay_inside_their_level() {
        let s = shape(5120, 1600, 12, 1);
        assert_eq!(write(0, 256, 256, 256, 256, 5120 * 4).bytes(&s), Some(255 * 20480 + 1024));
        assert_eq!(write(1, 2560 - 8, 0, 8, 1, 32).bytes(&s), Some(32));
        assert_eq!(write(12, 0, 0, 1, 1, 4).bytes(&s), Some(4));
        for bad in [
            write(13, 0, 0, 1, 1, 4), write(1, 2560 - 7, 0, 8, 1, 32), write(0, u32::MAX, 0, 2, 1, 8),
            write(0, 0, 0, 0, 1, 4), write(0, 0, 0, 1, 0, 4), write(0, 0, 0, 2, 2, 7),
            write(0, 0, 1599, 1, 2, 4), SurfaceWrite { z: 1, ..write(0, 0, 0, 1, 1, 4) },
        ] {
            assert_eq!(bad.bytes(&s), None, "{bad:?}");
        }
    }

    #[test]
    fn blocks_are_never_cut() {
        for (format, bytes) in [(105, 8), (108, 16), (116, 16), (255, 16)] {
            let s = shape(10, 6, 3, format);
            assert_eq!(s.block, Block { side: 4, bytes });
            assert_eq!(write(0, 0, 0, 10, 6, 3 * bytes).bytes(&s), Some(6 * bytes as usize));
            assert_eq!(write(0, 8, 4, 2, 2, bytes).bytes(&s), Some(bytes as usize));
            assert_eq!(write(3, 0, 0, 1, 1, bytes).bytes(&s), Some(bytes as usize));
            assert_eq!(write(0, 2, 0, 4, 4, bytes).bytes(&s), None);
            assert_eq!(write(0, 0, 0, 6, 4, 2 * bytes).bytes(&s), None);
        }
    }

    #[test]
    fn pieces_cover_everything_once() {
        for (format, h) in [(1, 1600), (255, 1598)] {
            let s = shape(512, h, 0, format);
            let all = write(0, 0, 0, 512, h, 512 * 4);
            let (row, rows) = all.rows(s.block);
            let mut next = 0;
            for first in (0..rows).step_by(37) {
                let part = all.piece(s.block, first, 37.min(rows - first));
                assert_eq!(part.y, next);
                assert_eq!(part.bytes(&s), Some(37.min(rows - first) * row));
                next += part.h;
            }
            assert_eq!(next, h);
        }
        let v = Shape { depth: 8, volume: true, ..shape(16, 16, 4, 1) };
        assert!(SurfaceWrite { z: 3, ..write(1, 0, 0, 8, 8, 32) }.bytes(&v).is_some());
        assert!(SurfaceWrite { z: 4, ..write(1, 0, 0, 8, 8, 32) }.bytes(&v).is_none());
    }
}
