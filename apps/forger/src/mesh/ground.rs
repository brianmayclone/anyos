//! Sloping ground, see `relief`.

use super::{block, push_vertex, textures, MaskCell, Vec, World, FACE_DIRS, FACE_LIGHT, FACE_NORMALS};
use crate::math::{cross, length, normalize, scale, sub};
use crate::relief::{meet, Column, Corner, Slope};

/// Tells the shader to lay the tile over the land, not over the face. The
/// number of the tile next to it and its share follow in steps of `TILE`, all
/// of it stays below 0.085.
const MARK: f32 = 0.01;
const TILE: f32 = 0.0007;

/// What the shader reads: share of the tile that begins beside this one.
/// A steep face takes its tile from the side, or the pattern would be drawn
/// out into streaks. The length of the normals tells the shader from which:
/// the shape of the face counts, not the direction its light comes from.
const FROM_X: f32 = 4.0;
const FROM_Z: f32 = 8.0;
/// How much shorter a normal is without any sun, and at the tip of a bough, see
/// `foliage::sway`. The lengths above have to stay apart.
pub(super) const SHORT: f32 = 0.2;

pub(super) fn leaning(corners: [[f32; 3]; 3], normal: [f32; 3]) -> [f32; 3] {
    let [a, b, c] = corners;
    let across = cross(sub(b, a), sub(c, a));
    if across[1].abs() >= 0.5 * length(across) { normal } else { scale(normal, if across[0].abs() > across[2].abs() { FROM_X } else { FROM_Z }) }
}

/// The same for an upright side of a cell.
fn upright(face: usize) -> [f32; 3] {
    scale(FACE_NORMALS[face], if face < 4 { FROM_X } else { FROM_Z })
}

/// What a corner of a face says that shows its own tile wherever it looks. The
/// shader makes rock of all that is steep, which is right for a cliff and
/// wrong for the wall of a pit. Its tile lies as on any other block.
fn plain(out: &mut Vec<f32>, at: [f32; 3], tile: block::Id, light: f32, face: usize) {
    let (u0, v0, u1, v1) = textures::block_uv(tile);
    push_vertex(out, at, ((u0 + u1) * 0.5, (v0 + v1) * 0.5), light, FACE_NORMALS[face], 0.0);
}

/// How far grass hangs over the edge of a pit.
const FRINGE: f32 = 0.34;

/// Grass along the upper edge of a wall, which may slope. The points are its
/// ends from left to right, and no part of it hangs below `floor`.
fn fringe(out: &mut Vec<f32>, ends: [[f32; 3]; 2], floor: f32, light: f32, face: usize) {
    let (u0, v0, u1, v1) = textures::block_uv(textures::GRASS_BANK);
    for (k, up) in [(0, false), (1, true), (0, true), (0, false), (1, false), (1, true)] {
        let deep = if up { 0.0 } else { FRINGE.min(ends[k][1] - floor).max(0.0) };
        // It starts right at the edge and hangs down in front of the soil.
        let [x, y, z] = [0, 1, 2].map(|i| ends[k][i] + FACE_NORMALS[face][i] * deep * 0.035);
        push_vertex(out, [x, y - deep, z], (-[u0, u1][k], v0 + (v1 - v0) * deep), light, FACE_NORMALS[face], 0.0);
    }
}

/// The soil below the grass of a wall, and whether some hangs over it.
fn soil(tile: block::Id) -> (block::Id, bool) {
    if tile == textures::GRASS_BANK { (block::DIRT, true) } else { (tile, false) }
}

/// A corner of a face from above, with its place on the tile and its share of
/// the other material.
#[derive(Clone, Copy)]
struct Point {
    at: [f32; 3],
    spot: [f32; 2],
    light: f32,
    normal: [f32; 3],
    share: f32,
}

impl Point {
    fn between(a: &Self, b: &Self, k: f32) -> Self {
        let mix = |a: f32, b: f32| a + (b - a) * k;
        Self {
            at: [0, 1, 2].map(|i| mix(a.at[i], b.at[i])),
            spot: [0, 1].map(|i| mix(a.spot[i], b.spot[i])),
            light: mix(a.light, b.light),
            normal: [0, 1, 2].map(|i| mix(a.normal[i], b.normal[i])),
            share: mix(a.share, b.share),
        }
    }

    fn push(&self, out: &mut Vec<f32>, tile: block::Id, mark: f32) {
        let (u0, v0, u1, v1) = textures::block_uv(tile);
        // Negative values carry their own place on the tile.
        push_vertex(out, self.at, (-(u0 + (u1 - u0) * self.spot[0]), v0 + (v1 - v0) * self.spot[1]), self.light, self.normal, mark);
    }
}

/// A triangle cut where one material has as much of it as the other. Each part
/// shows only its own, so their border does not follow the cells.
fn halves(out: &mut Vec<f32>, corners: &[Point; 3], tiles: [block::Id; 2]) {
    for (tile, side) in tiles.into_iter().zip([-1.0f32, 1.0]) {
        // How far inside a corner lies. The border itself belongs to nobody.
        let inside = |p: &Point| (p.share - 0.5) * side;
        if corners.iter().all(|p| inside(p) <= 0.0001) && !(side < 0.0 && corners.iter().all(|p| inside(p) >= -0.0001)) {
            continue;
        }
        let mut part = [corners[0]; 4];
        let mut n = 0;
        for i in 0..3 {
            let (a, b) = (&corners[i], &corners[(i + 1) % 3]);
            let (from, to) = (inside(a), inside(b));
            if from >= 0.0 {
                part[n] = *a;
                n += 1;
            }
            if from * to < 0.0 {
                part[n] = Point::between(a, b, from / (from - to));
                n += 1;
            }
        }
        for i in 1..n.max(1) - 1 {
            [0, i, i + 1].into_iter().for_each(|k| part[k].push(out, tile, mark(tile, 0.0)));
        }
    }
}

pub(super) fn mark(tile: block::Id, share: f32) -> f32 {
    MARK + (textures::slot(tile) as f32 + share * 0.9) * TILE
}
/// Columns of a chunk with a margin of one on every side.
const WIDE: usize = 18;

pub struct Ground {
    pub(super) from: [i32; 2],
    columns: Vec<Column>,
    /// Points between the columns, 17 in a row.
    corners: Vec<(Option<Corner>, [f32; 3])>,
    /// Slopes, and level columns where one material runs into another.
    slopes: Vec<Option<Slope>>,
    /// Tiles of the columns from above, zero if somebody changed them.
    tiles: Vec<block::Id>,
    /// Gravel that a volcano threw onto its own basalt.
    ashes: Vec<bool>,
    /// Nobody blends two materials, which needs a card for 3D.
    bare: bool,
    /// Lost sun of each point, see `sunny`. Empty where nobody asked for it.
    shade: Vec<f32>,
    /// Cells of old paving level with the land, see `paving`.
    paved: Vec<Option<i32>>,
}

/// The cell of old paving in a column that lies as high as all land around it.
/// Snow, grass and earth creep over its rim. What players lay keeps its edges.
fn paving(world: &World, [x, z]: [i32; 2]) -> Option<i32> {
    let lands = || (0..9).filter(|&i| i != 4).map(|i| [x + i % 3 - 1, z + i / 3 - 1]);
    let laid = |y: i32| {
        let open = matches!(world.get_block(x, y + 1, z), block::AIR | block::TORCH | block::FLOWERS..=block::TANSY);
        open && world.get_block(x, y, z) == block::COBBLESTONE && !world.modifications.contains_key(&(x, y, z))
    };
    let near = world.height(x, z);
    let y = (near - 2..=near + 2).find(|&y| laid(y))?;
    let mut touches = false;
    for [x, z] in lands() {
        match Column::of(world, x, z).cell() {
            Some(cell) if cell != y => return None,
            Some(_) => touches = true,
            None => {}
        }
    }
    touches.then_some(y)
}

/// Whether a vertex with these values was marked so.
pub(super) fn marked(u: f32, mark: f32) -> bool {
    u < 0.0 && mark > MARK * 0.99 && mark < 0.085
}

/// How much of a column is black: cinders on a volcano are half of basalt, so
/// they lie on its slopes as ragged fields and not as pale sand.
pub(super) fn black(tile: block::Id, ashes: bool) -> f32 {
    if tile == block::BASALT { 1.0 } else if ashes { 0.55 } else { 0.0 }
}

/// Whether two materials are the rock and the cinders of a volcano.
pub(super) fn volcanic(a: block::Id, b: block::Id) -> bool {
    matches!((a, b), (block::BASALT, block::GRAVEL) | (block::GRAVEL, block::BASALT))
}

/// A column that lies level, drawn as a slope is.
fn level(cell: i32, ends: [Option<Corner>; 4]) -> Slope {
    Slope { cell, corners: [cell as f32 + 1.0; 4], shared: ends.map(|c| c.is_some_and(|c| c.joins(cell))) }
}

/// Whether a column of gravel meets cinders, or is some itself. Basalt takes
/// part in its borders then, even if none lies open there.
fn cinders(tiles: &[block::Id], ashes: &[bool], x: usize, z: usize) -> bool {
    tiles[(z + 1) * WIDE + x + 1] == block::GRAVEL && (0..9).any(|i| ashes[(z + i / 3) * WIDE + x + i % 3])
}

/// The other material that a column of the chunk touches most.
fn beside(tiles: &[block::Id], x: usize, z: usize) -> Option<block::Id> {
    let own = tiles[(z + 1) * WIDE + x + 1];
    let around = [0, 1, 2, WIDE, WIDE + 2, 2 * WIDE, 2 * WIDE + 1, 2 * WIDE + 2].map(|k| tiles[z * WIDE + x + k]);
    let times = |t: block::Id| around.iter().filter(|&&other| other == t).count();
    around.into_iter().filter(|&t| own != 0 && t != 0 && t != own).max_by_key(|&t| (times(t), t))
}

/// Whether more than one other material lies around a column, so that no
/// single one can take part in all of its borders.
fn crowded(tiles: &[block::Id], ashes: &[bool], x: usize, z: usize) -> bool {
    let own = tiles[(z + 1) * WIDE + x + 1];
    let around = (0..9).map(|i| tiles[(z + i / 3) * WIDE + x + i % 3]);
    let mut others = around.chain(cinders(tiles, ashes, x, z).then_some(block::BASALT)).filter(|&t| t != 0 && t != own);
    others.next().is_some_and(|first| others.any(|t| t != first))
}

/// Share of `other` at a corner of a column. Everybody who meets there and
/// shows these two materials comes to the same border.
fn share(tiles: &[block::Id], ashes: &[bool], x: usize, z: usize, corner: usize, other: block::Id) -> f32 {
    let own = tiles[(z + 1) * WIDE + x + 1];
    if other == own {
        return 0.0;
    }
    let four = [0, 1, WIDE, WIDE + 1].map(|d| (z + corner / 2) * WIDE + x + corner % 2 + d);
    let count = |id| four.iter().filter(|&&i| tiles[i] == id).count() as f32;
    let both = count(own) + count(other);
    if volcanic(own, other) {
        let dark = four.iter().map(|&i| black(tiles[i], ashes[i])).sum::<f32>() / both;
        return if other == block::BASALT { dark } else { 1.0 - dark };
    }
    count(other) / both
}

/// The border of a column towards the one beside it: the material it runs
/// into, and its share at both ends. The column over there comes to the same
/// answer. The edge goes from one corner to another.
fn border(tiles: &[block::Id], ashes: &[bool], x: usize, z: usize, [a, b]: [usize; 2]) -> (block::Id, [f32; 2]) {
    let own = tiles[(z + 1) * WIDE + x + 1];
    // The four columns that meet at a corner of this one.
    let four = |k: usize| [0, 1, WIDE, WIDE + 1].map(|d| tiles[(z + k / 2) * WIDE + x + k % 2 + d]);
    // The column across the edge is the other one that lies at both ends.
    let across = match (a.min(b), a.max(b)) {
        (0, 1) => 1,
        (0, 2) => WIDE,
        (1, 3) => WIDE + 2,
        _ => 2 * WIDE + 1,
    };
    let near = tiles[z * WIDE + x + across];
    let other = if near != 0 && near != own {
        near
    } else {
        let six = || four(a).into_iter().chain(four(b)).filter(|&t| t != 0 && t != own);
        let rest = if cinders(tiles, ashes, x, z) { block::BASALT } else { own };
        six().max_by_key(|&t| (six().filter(|&o| o == t).count(), t)).unwrap_or(rest)
    };
    (other, [a, b].map(|k| share(tiles, ashes, x, z, k, other)))
}

/// Sand, and what it turns into where it is steep.
fn sandy(id: block::Id) -> bool {
    matches!(id, block::SAND | block::SANDSTONE)
}

/// A side of a cell in the upright wall of a slope. It shows sandstone or
/// rock, and both run into each other as they do on the land above.
struct Wall {
    /// What the shader makes sandstone or rock of.
    tile: block::Id,
    other: block::Id,
    /// Share of the other kind at the corners: left and right at the lower
    /// end, then at the upper end.
    shares: [f32; 4],
}

impl Wall {
    fn new(world: &World, [x, y, z]: [i32; 3], cell: MaskCell) -> Self {
        let tile = if sandy(cell.tex_id) { block::SAND } else { cell.tex_id };
        let (left, right) = ends(cell.face);
        let along = [right as i32 % 2 - left as i32 % 2, right as i32 / 2 - left as i32 / 2];
        let around: [block::Id; 9] = core::array::from_fn(|i| {
            let (side, up) = (i as i32 % 3 - 1, i as i32 / 3 - 1);
            let at = [x + along[0] * side, y + up, z + along[1] * side];
            if world.is_solid(at[0], at[1], at[2]) { world.get_block(at[0], at[1], at[2]) } else { block::AIR }
        });
        let differs = |id: block::Id| id != block::AIR && sandy(id) != sandy(tile);
        let times = |id: block::Id| around.iter().filter(|&&o| o == id).count();
        let other = around.iter().copied().filter(|&id| differs(id)).max_by_key(|&id| (times(id), id));
        let shares = core::array::from_fn(|k| {
            let first = k % 2 + k / 2 * 3;
            let four = [0, 1, 3, 4].map(|d| around[first + d]);
            let solid = four.iter().filter(|&&id| id != block::AIR).count();
            four.iter().filter(|&&id| differs(id)).count() as f32 / solid.max(1) as f32
        });
        let other = other.map_or(tile, |id| if sandy(id) { block::SAND } else { textures::face_block_id(id, textures::Face::North) });
        Self { tile, other, shares }
    }

    fn share(&self, right: bool, tall: f32) -> f32 {
        let [low, high] = [0, 2].map(|k| self.shares[k + right as usize]);
        low + (high - low) * tall
    }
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

/// A cactus that somebody built into something is a block. Its sides go on down
/// to where the slope begins.
fn socket(world: &World, out: &mut Vec<f32>, [x, y, z]: [i32; 3], slope: &Slope) {
    if world.get_block(x, y, z) != block::CACTUS || super::cactus::column(world, super::cactus::top(world, [x, y, z])).is_some() {
        return;
    }
    let tile = textures::face_block_id(block::CACTUS, textures::Face::North);
    for face in 2..6 {
        let (left, right) = ends(face);
        let foot = |k: usize| slope.corners[k].min(y as f32);
        if foot(left).min(foot(right)) > y as f32 - 0.001 {
            continue;
        }
        for (k, up) in [(left, false), (right, true), (left, true), (left, false), (right, false), (right, true)] {
            let high = if up { y as f32 } else { foot(k) };
            plain(out, [(x + k as i32 % 2) as f32, high, (z + k as i32 / 2) as f32], tile, FACE_LIGHT[face], face);
        }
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
                    (Some(h), [a, b, c, d]) if !h.wall => normalize([(a + c - b - d) * 0.5, 1.0, (a + b - c - d) * 0.5]),
                    _ => [0.0, 1.0, 0.0],
                };
                (height, normal)
            })
            .collect();
        let paved: Vec<_> = (0..WIDE * WIDE)
            .map(|i| if columns[i] == Column::Cut { paving(world, [from[0] + (i % WIDE) as i32 - 1, from[1] + (i / WIDE) as i32 - 1]) } else { None })
            .collect();
        let tiles: Vec<block::Id> = (0..WIDE * WIDE)
            .map(|i| {
                let (x, z) = (from[0] + (i % WIDE) as i32 - 1, from[1] + (i / WIDE) as i32 - 1);
                columns[i].cell().or(paved[i]).map_or(0, |y| textures::face_block_id(world.get_block(x, y, z), textures::Face::Top))
            })
            .collect();
        let ashes: Vec<bool> = (0..WIDE * WIDE)
            .map(|i| {
                let (x, z) = (from[0] + (i % WIDE) as i32 - 1, from[1] + (i / WIDE) as i32 - 1);
                tiles[i] == block::GRAVEL && columns[i].cell().is_some_and(|y| world.get_block(x, y - 1, z) == block::BASALT)
            })
            .collect();
        let slopes = (0..256)
            .map(|i| {
                let (x, z) = (i % 16, i / 16);
                let own = columns[(z + 1) * WIDE + x + 1].cell()?;
                let ends = [0, 1, 17, 18].map(|k| corners[z * 17 + x + k].0);
                Slope::new(own, ends).or_else(|| (cinders(&tiles, &ashes, x, z) || beside(&tiles, x, z).is_some()).then(|| level(own, ends)))
            })
            .collect();
        Self { from, columns, corners, slopes, tiles, ashes, bare: false, shade: Vec::new(), paved }
    }

    /// Without a card for 3D cinders are basalt too. It is darker where none
    /// lie, with soft borders, and level rock like its slopes.
    pub fn unblended(mut self, bare: bool) -> Self {
        self.bare = bare;
        for i in (0..256).filter(|_| bare) {
            let at = (i / 16 + 1) * WIDE + i % 16 + 1;
            if let (None, block::BASALT, Some(cell)) = (&self.slopes[i], self.tiles[at], self.columns[at].cell()) {
                self.slopes[i] = Some(level(cell, [0, 1, 17, 18].map(|k| self.corners[i / 16 * 17 + i % 16 + k].0)));
            }
        }
        self
    }

    /// Tell the shader where snow stays longer. Level ground in the shade shows
    /// its corners like a slope. Without a card for 3D nothing reads it.
    pub fn shaded(mut self, world: &World) -> Self {
        if self.bare {
            return self;
        }
        self.shade = super::sunny::shade(world, self.from[0] >> 4, self.from[1] >> 4);
        (0..17 * 17).filter(|&i| self.shade[i] > 0.0 && self.patched(world, i)).collect::<Vec<_>>().into_iter().for_each(|i| self.shade[i] = 0.0);
        for i in 0..256 {
            let ends = [0, 1, 17, 18].map(|k| i / 16 * 17 + i % 16 + k);
            if self.slopes[i].is_none() && ends.iter().any(|&k| self.shade[k] > 0.0) {
                self.slopes[i] = self.cell(i % 16, i / 16).map(|cell| level(cell, ends.map(|k| self.corners[k].0)));
            }
        }
        self
    }

    /// Whether land meets the same material level with it that somebody laid.
    /// That shows no shade, which would end there like a tile.
    fn patched(&self, world: &World, point: usize) -> bool {
        let four = [0, 1, WIDE, WIDE + 1].map(|k| point / 17 * WIDE + point % 17 + k);
        four.iter().filter(|&&k| self.columns[k] == Column::Cut).any(|&k| {
            let (x, z) = (self.from[0] + (k % WIDE) as i32 - 1, self.from[1] + (k / WIDE) as i32 - 1);
            four.iter().any(|&own| {
                self.columns[own].cell().is_some_and(|y| {
                    self.tiles[own] == textures::face_block_id(world.get_block(x, y, z), textures::Face::Top) && !block::is_solid(world.get_block(x, y + 1, z))
                })
            })
        })
    }

    /// Normal of a point, shorter the more it lies in the shade.
    fn dim(&self, point: usize) -> [f32; 3] {
        let normal = self.corners[point].1;
        self.shade.get(point).map_or(normal, |s| scale(normal, 1.0 - SHORT * s))
    }

    /// The tile of a face from above, and how light it is at each corner.
    fn shade(&self, cell: MaskCell, x: usize, z: usize) -> (block::Id, [f32; 4]) {
        let light = FACE_LIGHT[0] * cell.sky();
        if !self.bare || cell.tex_id != block::BASALT && !self.ashes(x, z) {
            return (cell.tex_id, [light; 4]);
        }
        let ashes = |k: usize| [0, 1, WIDE, WIDE + 1].iter().filter(|&d| self.ashes[(z + k / 2) * WIDE + x + k % 2 + d]).count();
        (block::BASALT, [0, 1, 2, 3].map(|k| light * (0.6 + ashes(k) as f32 * 0.1)))
    }

    /// From afar paving is a block like any other.
    pub fn plain(mut self) -> Self {
        for (tile, paved) in self.tiles.iter_mut().zip(&mut self.paved) {
            if paved.take().is_some() {
                *tile = 0;
            }
        }
        self
    }

    /// The ground below trunks and cacti, whose foot does not cover it.
    pub fn below_trees(&self, world: &World, out: &mut Vec<f32>) {
        for (i, slope) in self.slopes.iter().enumerate() {
            let Some(slope) = slope else { continue };
            let (x, z) = (self.from[0] + i as i32 % 16, self.from[1] + i as i32 / 16);
            if matches!(world.get_block(x, slope.cell + 1, z), block::WOOD_LOG | block::CACTUS) {
                let id = world.get_block(x, slope.cell, z);
                let cell = MaskCell { block_id: id, tex_id: textures::face_block_id(id, textures::Face::Top), face: 0, water_depth: [0; 4], single: false, shore: 0, bank: 0, shelter: super::shelter::Shelter::Open, exact: true };
                self.top(out, x, z, slope, cell);
                socket(world, out, [x, slope.cell + 1, z], slope);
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
                let (tile, green) = soil(textures::face_block_id(world.get_block(x, y, z), textures::Face::North));
                if green {
                    fringe(out, [left, right].map(|k| [(x + k as i32 % 2) as f32, slope.corners[k].max(floor), (z + k as i32 / 2) as f32]), floor, FACE_LIGHT[face], face);
                }
                for (k, up) in [(left, false), (right, true), (left, true), (left, false), (right, false), (right, true)] {
                    let high = if up { slope.corners[k].max(floor) } else { floor };
                    plain(out, [(x + k as i32 % 2) as f32, high, (z + k as i32 / 2) as f32], tile, FACE_LIGHT[face], face);
                }
            }
        }
    }

    /// The foot of a wall, where the land beside it sinks below the cells that
    /// hide it.
    pub fn feet(&self, world: &World, out: &mut Vec<f32>) {
        for i in 0..256usize {
            let (cx, cz) = (i % 16, i / 16);
            if self.columns[(cz + 1) * WIDE + cx + 1] != Column::Cut {
                continue;
            }
            let (x, z) = (self.from[0] + cx as i32, self.from[1] + cz as i32);
            for face in 2..6 {
                let (dx, _, dz) = FACE_DIRS[face];
                let Some(cell) = self.columns[(cz as i32 + dz + 1) as usize * WIDE + (cx as i32 + dx + 1) as usize].cell() else { continue };
                let (left, right) = ends(face);
                let heights = [left, right].map(|k| self.corners[(cz + k / 2) * 17 + cx + k % 2].0.and_then(|c| c.of(cell)).unwrap_or(cell as f32 + 1.0));
                let mut y = cell;
                while y > 0 && y as f32 + 1.0 > heights[0].min(heights[1]) + 0.001 {
                    let id = world.get_block(x, y, z);
                    if !block::is_transparent(id) && !block::is_transparent(world.get_block(x + dx, y, z + dz)) {
                        let tile = textures::face_block_id(id, textures::Face::North);
                        for (k, up) in [(left, 0), (right, 1), (left, 1), (left, 0), (right, 0), (right, 1)] {
                            plain(out, [(x + k as i32 % 2) as f32, (y + up) as f32, (z + k as i32 / 2) as f32], tile, FACE_LIGHT[face], face);
                        }
                    }
                    y -= 1;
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

    /// Whether it is cinders, see `black`.
    pub fn ashes(&self, x: usize, z: usize) -> bool {
        self.ashes[(z + 1) * WIDE + x + 1]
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

    /// Height of the sloping ground in a column, at a point from 0 to 1 in it.
    /// `None` where it ends in a step.
    pub fn sloping(&self, x: i32, z: i32, [u, v]: [f32; 2]) -> Option<f32> {
        self.slope(x, z).map(|s| s.at(u, v))
    }

    /// Height of the ground above a cell.
    pub fn height(&self, x: f32, y: i32, z: f32) -> f32 {
        let (cx, cz) = (crate::math::floor(x), crate::math::floor(z));
        self.slope(cx, cz).filter(|s| s.cell == y).map_or(y as f32 + 1.0, |s| s.at(x - cx as f32, z - cz as f32))
    }

    /// Take over a face if it belongs to a slope.
    pub(super) fn take(&self, world: &World, out: &mut Vec<f32>, [x, y, z]: [i32; 3], cell: MaskCell) -> bool {
        let Some(slope) = self.slope(x, z) else {
            let rim = cell.face == 0 && self.paved[((z - self.from[1] + 1) as usize) * WIDE + (x - self.from[0] + 1) as usize] == Some(y);
            if rim {
                self.top(out, x, z, &Slope { cell: y, corners: [y as f32 + 1.0; 4], shared: [false; 4] }, cell);
            }
            return rim;
        };
        match cell.face {
            0 if y == slope.cell => self.top(out, x, z, slope, cell),
            // Floor or ceiling of a cave that would look out of the slope.
            0 if y < slope.cell && y as f32 + 1.0 > slope.lowest() => self.cut(out, [x, y + 1, z], slope, cell),
            1 if y <= slope.cell && y as f32 > slope.lowest() => self.cut(out, [x, y, z], slope, cell),
            2.. if y <= slope.cell => return self.side(world, out, [x, y, z], slope, cell),
            _ => return false,
        }
        true
    }

    fn top(&self, out: &mut Vec<f32>, x: i32, z: i32, slope: &Slope, cell: MaskCell) {
        let first = ((z - self.from[1]) * 17 + x - self.from[0]) as usize;
        let (column, row) = ((x - self.from[0]) as usize, (z - self.from[1]) as usize);
        if crowded(&self.tiles, &self.ashes, column, row) {
            return self.fan(out, [x, z], slope, cell);
        }
        let (tile, lights) = self.shade(cell, column, row);
        let other = beside(&self.tiles, column, row).unwrap_or(if cinders(&self.tiles, &self.ashes, column, row) { block::BASALT } else { cell.tex_id });
        let shares = [0, 1, 2, 3].map(|k| if other == cell.tex_id { 0.0 } else { share(&self.tiles, &self.ashes, column, row, k, other) });
        // A single one among others would be lost, it keeps its middle.
        if self.cuts(tile, other) && shares.iter().all(|s| *s > 0.5) {
            return self.fan(out, [x, z], slope, cell);
        }
        let order = if slope.split() { [0, 3, 1, 0, 2, 3] } else { [0, 2, 1, 1, 2, 3] };
        let place = |k: usize| [(x + k as i32 % 2) as f32, slope.corners[k], (z + k as i32 / 2) as f32];
        for three in order.chunks_exact(3) {
            let three = [three[0], three[1], three[2]];
            let face = three.map(place);
            self.face(out, three.map(|k| Point {
                at: place(k),
                spot: [k % 2, k / 2].map(|v| v as f32),
                light: lights[k],
                normal: leaning(face, self.dim(first + k % 2 + k / 2 * 17)),
                share: shares[k],
            }), tile, other);
        }
    }

    /// Whether two materials meet in a cut: without a card for 3D the shader
    /// does not blend them. Volcanoes do it with light, see `shade`.
    fn cuts(&self, tile: block::Id, other: block::Id) -> bool {
        self.bare && other != tile && tile != block::BASALT && other != block::BASALT
    }

    /// One face from above that runs into another material.
    fn face(&self, out: &mut Vec<f32>, corners: [Point; 3], tile: block::Id, other: block::Id) {
        if self.cuts(tile, other) && corners.iter().any(|p| p.share > 0.5) {
            return halves(out, &corners, [tile, other]);
        }
        corners.iter().for_each(|p| p.push(out, tile, mark(other, p.share)));
    }

    /// The top of a column that touches several materials: a triangle to
    /// every side, each runs into what lies there. They keep to the two
    /// planes of the slope, the middle lies on its fold.
    fn fan(&self, out: &mut Vec<f32>, [x, z]: [i32; 2], slope: &Slope, cell: MaskCell) {
        let (column, row) = ((x - self.from[0]) as usize, (z - self.from[1]) as usize);
        let (tile, lights) = self.shade(cell, column, row);
        let light = lights.iter().sum::<f32>() * 0.25;
        let normal = |k: usize| self.dim((row + k / 2) * 17 + column + k % 2);
        let place = |k: usize| [(x + k as i32 % 2) as f32, slope.corners[k], (z + k as i32 / 2) as f32];
        let fold = if slope.split() { [0, 3] } else { [1, 2] };
        let half = |a: [f32; 3], b: [f32; 3]| [0, 1, 2].map(|i| (a[i] + b[i]) * 0.5);
        let (middle, up) = (half(place(fold[0]), place(fold[1])), {
            // The mean of two directions is shorter, and that would be shade.
            let [a, b] = fold.map(normal);
            scale(normalize(half(normalize(a), normalize(b))), (length(a) + length(b)) * 0.5)
        });
        for [a, b] in [[3, 1], [1, 0], [0, 2], [2, 3]] {
            let (other, shares) = border(&self.tiles, &self.ashes, column, row, [a, b]);
            let face = [middle, place(a), place(b)];
            let corner = |k: usize, share: f32| Point { at: place(k), spot: [k % 2, k / 2].map(|v| v as f32), light: lights[k], normal: leaning(face, normal(k)), share };
            let middle = Point { at: middle, spot: [0.5; 2], light, normal: leaning(face, up), share: 0.0 };
            self.face(out, [middle, corner(a, shares[0]), corner(b, shares[1])], tile, other);
        }
    }

    /// A level face of a cave, held below the slope above it.
    fn cut(&self, out: &mut Vec<f32>, [x, y, z]: [i32; 3], slope: &Slope, cell: MaskCell) {
        let light = FACE_LIGHT[cell.face] * 0.5;
        let place = |k: usize| [(x + k as i32 % 2) as f32, (y as f32).min(slope.corners[k] - 0.03), (z + k as i32 / 2) as f32];
        let order = if cell.face == 0 { [0, 2, 1, 1, 2, 3] } else { [0, 1, 2, 1, 3, 2] };
        for k in order {
            plain(out, place(k), cell.tex_id, light, cell.face);
        }
    }

    /// Sides end where the slope begins.
    fn side(&self, world: &World, out: &mut Vec<f32>, [x, y, z]: [i32; 3], slope: &Slope, cell: MaskCell) -> bool {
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
        let (low, light) = (y as f32, FACE_LIGHT[cell.face] * cell.sky());
        let point = |k: usize, up: bool| {
            // The uppermost cell has its whole slope, others are cut off by it.
            let high = if y == slope.cell && !cave { slope.corners[k] } else { slope.corners[k].min(low + 1.0) };
            let tall = if up { high } else { low.min(high) };
            ([(x + k as i32 % 2) as f32, tall, (z + k as i32 / 2) as f32], (tall - low).clamp(0.0, 1.0))
        };
        let order = [(left, false), (right, true), (left, true), (left, false), (right, false), (right, true)];
        // Only where the land falls by itself its soil has slipped off.
        if cave || matches!(self.columns[beside], Column::Cut | Column::Heap(_)) {
            let (tile, green) = soil(cell.tex_id);
            for (k, up) in order {
                plain(out, point(k, up).0, tile, light, cell.face);
            }
            if green && y == slope.cell && !cave {
                fringe(out, [left, right].map(|k| [(x + k as i32 % 2) as f32, slope.corners[k], (z + k as i32 / 2) as f32]), f32::MIN, light, cell.face);
            }
            return true;
        }
        let wall = Wall::new(world, [x, y, z], cell);
        let (u0, v0, u1, v1) = textures::block_uv(wall.tile);
        for (k, up) in order {
            let (at, tall) = point(k, up);
            let u = if k == right { u1 } else { u0 };
            push_vertex(out, at, (-u, v1 + (v0 - v1) * tall), light, upright(cell.face), mark(wall.other, wall.share(k == right, tall)));
        }
        true
    }
}
