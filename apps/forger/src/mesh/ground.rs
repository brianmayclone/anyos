//! Sloping ground, see `relief`.

use super::{block, push_vertex, textures, MaskCell, Vec, World, FACE_DIRS, FACE_LIGHT, FACE_NORMALS};
use crate::math::normalize;
use crate::relief::{meet, Column, Corner, Slope};

/// Tells the shader to lay the tile over the land, not over the face. The
/// number of the tile next to it and its share follow in steps of `TILE`, all
/// of it stays below 0.085.
const MARK: f32 = 0.01;
const TILE: f32 = 0.0007;

/// What the shader reads: share of the tile that begins beside this one.
pub(super) fn mark(tile: block::Id, share: f32) -> f32 {
    MARK + (textures::slot(tile) as f32 + share * 0.9) * TILE
}
/// Columns of a chunk with a margin of one on every side.
const WIDE: usize = 18;

pub(super) struct Ground {
    from: [i32; 2],
    columns: Vec<Column>,
    /// Points between the columns, 17 in a row.
    corners: Vec<(Option<Corner>, [f32; 3])>,
    /// Slopes, and level columns where one material runs into another.
    slopes: Vec<Option<Slope>>,
    /// Tiles of the columns from above, zero if somebody changed them.
    tiles: Vec<block::Id>,
}

/// The other material that a column of the chunk touches most.
fn beside(tiles: &[block::Id], x: usize, z: usize) -> Option<block::Id> {
    let own = tiles[(z + 1) * WIDE + x + 1];
    let around = [0, 1, 2, WIDE, WIDE + 2, 2 * WIDE, 2 * WIDE + 1, 2 * WIDE + 2].map(|k| tiles[z * WIDE + x + k]);
    let times = |t: block::Id| around.iter().filter(|&&other| other == t).count();
    around.into_iter().filter(|&t| own != 0 && t != 0 && t != own).max_by_key(|&t| (times(t), t))
}

/// Ends of the edge of a side, from left to right as seen from outside.
fn ends(face: usize) -> (usize, usize) {
    match face {
        2 => (3, 1),
        3 => (0, 2),
        4 => (2, 3),
        _ => (1, 0),
    }
}

impl Ground {
    pub fn new(world: &World, cx: i32, cz: i32) -> Self {
        let from = [cx * 16, cz * 16];
        let columns: Vec<Column> = (0..WIDE * WIDE).map(|i| Column::of(world, from[0] + (i % WIDE) as i32 - 1, from[1] + (i / WIDE) as i32 - 1)).collect();
        let corners: Vec<_> = (0..17 * 17)
            .map(|i| {
                let (x, z) = (i % 17, i / 17);
                let four = [0, 1, WIDE, WIDE + 1].map(|k| columns[z * WIDE + x + k]);
                let height = meet(world, four, [from[0] + x as i32, from[1] + z as i32]);
                // A floor below a heap counts as far down as the heap touches it.
                // Where the land ends it goes on as high as its rim.
                let normal = match (height, four.map(|c| match height {
                    Some(h) if c == Column::Cut && h.low == i32::MIN => h.height - 1.0,
                    _ => c.cell().unwrap_or(0).max(height.map_or(0, |h: Corner| h.low.max(0) - 1)) as f32,
                })) {
                    (Some(_), [a, b, c, d]) => normalize([(a + c - b - d) * 0.5, 1.0, (a + b - c - d) * 0.5]),
                    _ => [0.0, 1.0, 0.0],
                };
                (height, normal)
            })
            .collect();
        let tiles: Vec<block::Id> = (0..WIDE * WIDE)
            .map(|i| {
                let (x, z) = (from[0] + (i % WIDE) as i32 - 1, from[1] + (i / WIDE) as i32 - 1);
                columns[i].cell().map_or(0, |y| textures::face_block_id(world.get_block(x, y, z), textures::Face::Top))
            })
            .collect();
        let slopes = (0..256)
            .map(|i| {
                let (x, z) = (i % 16, i / 16);
                let own = columns[(z + 1) * WIDE + x + 1].cell()?;
                let ends = [0, 1, 17, 18].map(|k| corners[z * 17 + x + k].0);
                let level = || Slope { cell: own, corners: [own as f32 + 1.0; 4], shared: ends.map(|c| c.is_some_and(|c| c.low <= own)) };
                Slope::new(own, ends).or_else(|| beside(&tiles, x, z).map(|_| level()))
            })
            .collect();
        Self { from, columns, corners, slopes, tiles }
    }

    /// The ground below trunks, whose foot does not cover it.
    pub fn below_trees(&self, world: &World, out: &mut Vec<f32>) {
        for (i, slope) in self.slopes.iter().enumerate() {
            let Some(slope) = slope else { continue };
            let (x, z) = (self.from[0] + i as i32 % 16, self.from[1] + i as i32 / 16);
            if world.get_block(x, slope.cell + 1, z) == block::WOOD_LOG {
                let id = world.get_block(x, slope.cell, z);
                let cell = MaskCell { block_id: id, tex_id: textures::face_block_id(id, textures::Face::Top), face: 0, water_depth: [0; 4], single: false, shore: 0, roofed: false };
                self.top(out, x, z, slope, cell);
            }
        }
    }

    /// Where land rises above a level floor right beside it, its cells hide
    /// each other and only this narrow end is left to be seen.
    pub fn ends(&self, world: &World, out: &mut Vec<f32>) {
        for (i, slope) in self.slopes.iter().enumerate() {
            let Some(slope) = slope else { continue };
            let (x, y, z) = (self.from[0] + i as i32 % 16, slope.cell, self.from[1] + i as i32 / 16);
            for face in 2..6 {
                let (left, right) = ends(face);
                let own = [slope.corners[left], slope.corners[right]];
                let floor = y as f32 + 1.0;
                if own[0].max(own[1]) <= floor + 0.001 {
                    continue;
                }
                let (dx, _, dz) = FACE_DIRS[face];
                let (nx, nz) = (x + dx, z + dz);
                // Land beside it runs up to the same edge.
                let beside = self.columns[(nz - self.from[1] + 1) as usize * WIDE + (nx - self.from[0] + 1) as usize];
                if beside != Column::Cut || !world.is_solid(nx, y, nz) || world.is_solid(nx, y + 1, nz) {
                    continue;
                }
                let tile = textures::face_block_id(world.get_block(x, y, z), textures::Face::North);
                let (u0, v0, u1, v1) = textures::block_uv(tile);
                let point = |k: usize, up: bool| {
                    let high = if up { slope.corners[k].max(floor) } else { floor };
                    ([(x + k as i32 % 2) as f32, high, (z + k as i32 / 2) as f32], v1 + (v0 - v1) * (high - floor).min(1.0))
                };
                for (k, u, up) in [(left, u0, false), (right, u1, true), (left, u0, true), (left, u0, false), (right, u1, false), (right, u1, true)] {
                    let (at, v) = point(k, up);
                    push_vertex(out, at, (-u, v), FACE_LIGHT[face], FACE_NORMALS[face], mark(tile, 0.0));
                }
            }
        }
    }

    /// The highest cell of a column of the chunk, if it belongs to the ground.
    pub fn cell(&self, x: usize, z: usize) -> Option<i32> {
        self.columns[(z + 1) * WIDE + x + 1].cell()
    }

    /// Its material from above.
    pub fn tile(&self, x: usize, z: usize) -> block::Id {
        self.tiles[(z + 1) * WIDE + x + 1]
    }

    /// Height of the point at the low end of a column. `None` where the
    /// columns around it do not run together.
    pub fn point(&self, x: usize, z: usize) -> Option<Corner> {
        self.corners[z * 17 + x].0
    }

    /// Whether a column slopes at this cell.
    pub fn slopes(&self, [x, y, z]: [i32; 3]) -> bool {
        self.slope(x, z).is_some_and(|s| s.cell == y)
    }

    fn slope(&self, x: i32, z: i32) -> Option<&Slope> {
        self.slopes[((z - self.from[1]) * 16 + x - self.from[0]) as usize].as_ref()
    }

    /// Height of the ground above a cell.
    pub fn height(&self, x: f32, y: i32, z: f32) -> f32 {
        let (cx, cz) = (crate::math::floor(x), crate::math::floor(z));
        self.slope(cx, cz).filter(|s| s.cell == y).map_or(y as f32 + 1.0, |s| s.at(x - cx as f32, z - cz as f32))
    }

    /// Take over a face if it belongs to a slope.
    pub fn take(&self, out: &mut Vec<f32>, [x, y, z]: [i32; 3], cell: MaskCell) -> bool {
        let Some(slope) = self.slope(x, z) else { return false };
        match cell.face {
            0 if y == slope.cell => self.top(out, x, z, slope, cell),
            // Floor or ceiling of a cave that would look out of the slope.
            0 if y < slope.cell && y as f32 + 1.0 > slope.lowest() => self.cut(out, [x, y + 1, z], slope, cell),
            1 if y <= slope.cell && y as f32 > slope.lowest() => self.cut(out, [x, y, z], slope, cell),
            2.. if y <= slope.cell => return self.side(out, [x, y, z], slope, cell),
            _ => return false,
        }
        true
    }

    fn top(&self, out: &mut Vec<f32>, x: i32, z: i32, slope: &Slope, cell: MaskCell) {
        let (u0, v0, u1, v1) = textures::block_uv(cell.tex_id);
        let first = ((z - self.from[1]) * 17 + x - self.from[0]) as usize;
        let light = FACE_LIGHT[0] * if cell.roofed { 0.5 } else { 1.0 };
        let (column, row) = ((x - self.from[0]) as usize, (z - self.from[1]) as usize);
        let other = beside(&self.tiles, column, row).unwrap_or(cell.tex_id);
        let shares = [0, 1, 2, 3].map(|k| {
            let at = (row + k / 2) * WIDE + column + k % 2;
            [0, 1, WIDE, WIDE + 1].iter().filter(|&&d| other != cell.tex_id && self.tiles[at + d] == other).count() as f32 * 0.25
        });
        let order = if slope.split() { [0, 3, 1, 0, 2, 3] } else { [0, 2, 1, 1, 2, 3] };
        for k in order {
            let (dx, dz) = (k % 2, k / 2);
            let at = [(x + dx as i32) as f32, slope.corners[k], (z + dz as i32) as f32];
            // Negative values carry their own place on the tile.
            let uv = (-[u0, u1][dx], [v0, v1][dz]);
            push_vertex(out, at, uv, light, self.corners[first + dx + dz * 17].1, mark(other, shares[k]));
        }
    }

    /// A level face of a cave, held below the slope above it.
    fn cut(&self, out: &mut Vec<f32>, [x, y, z]: [i32; 3], slope: &Slope, cell: MaskCell) {
        let (u0, v0, u1, v1) = textures::block_uv(cell.tex_id);
        let light = FACE_LIGHT[cell.face] * 0.5;
        for k in if cell.face == 0 { [0, 2, 1, 1, 2, 3] } else { [0, 1, 2, 1, 3, 2] } {
            let (dx, dz) = (k % 2, k / 2);
            let at = [(x + dx as i32) as f32, (y as f32).min(slope.corners[k] - 0.03), (z + dz as i32) as f32];
            push_vertex(out, at, (-[u0, u1][dx], [v0, v1][dz]), light, FACE_NORMALS[cell.face], mark(cell.tex_id, 0.0));
        }
    }

    /// Sides end where the slope begins.
    fn side(&self, out: &mut Vec<f32>, [x, y, z]: [i32; 3], slope: &Slope, cell: MaskCell) -> bool {
        let (dx, _, dz) = FACE_DIRS[cell.face];
        let beside = (z + dz - self.from[1] + 1) as usize * WIDE + (x + dx - self.from[0] + 1) as usize;
        let cave = self.columns[beside].cell().is_some_and(|other| y <= other);
        let (left, right) = ends(cell.face);
        if cave && y as f32 + 1.0 <= slope.corners[left].min(slope.corners[right]) {
            return false;
        }
        // Beside a floor the foot of a heap has a low edge.
        let floor = self.columns[beside].cell().is_none_or(|other| other < y - 2);
        if !cave && !floor && slope.shared[left] && slope.shared[right] {
            return true;
        }
        let (low, light) = (y as f32, FACE_LIGHT[cell.face] * if cell.roofed { 0.5 } else { 1.0 });
        let (u0, v0, u1, v1) = textures::block_uv(cell.tex_id);
        let point = |k: usize, up: bool| {
            // The uppermost cell has its whole slope, others are cut off by it.
            let high = if y == slope.cell && !cave { slope.corners[k] } else { slope.corners[k].min(low + 1.0) };
            let tall = if up { high } else { low.min(high) };
            ([(x + k as i32 % 2) as f32, tall, (z + k as i32 / 2) as f32], (tall - low).clamp(0.0, 1.0))
        };
        for (k, u, up) in [(left, u0, false), (right, u1, true), (left, u0, true), (left, u0, false), (right, u1, false), (right, u1, true)] {
            let (at, tall) = point(k, up);
            push_vertex(out, at, (-u, v1 + (v0 - v1) * tall), light, FACE_NORMALS[cell.face], mark(cell.tex_id, 0.0));
        }
        true
    }
}
