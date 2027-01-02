//! The shape of the ground. Grown land has slopes instead of steps: where
//! four columns meet, their heights run together. Whatever people dug or
//! built keeps its edges, only sand and gravel lie in soft heaps. Picture, players and animals share these heights.

use crate::block;
use crate::math::*;
use crate::world::World;

/// What feet climb in one step, and how steep ground may be to walk up.
const STEP: f32 = 0.62;
const STEEP: f32 = 1.75;

/// What makes soft heaps wherever it comes to lie.
#[inline]
pub fn pours(id: block::Id) -> bool {
    matches!(id, block::SAND | block::GRAVEL)
}

/// Ground that rounds off in wind and rain.
#[inline]
pub fn grown(id: block::Id) -> bool {
    matches!(
        id,
        block::GRASS | block::DIRT | block::SAND | block::SNOW | block::GRAVEL | block::CLAY | block::SANDSTONE | block::STONE | block::IRON_ORE | block::COAL_ORE | block::GOLD_ORE | block::DIAMOND_ORE | block::BASALT | block::LIMESTONE | block::MOSS
    )
}

/// The highest cell of grown ground in a column that nobody has touched yet,
/// or zero below buildings.
#[inline]
pub fn surface(cells: impl Iterator<Item = (usize, block::Id)>) -> u8 {
    // Nests hang at trees above it.
    let bare = |id: block::Id| block::item(id) == block::NEST || matches!(id, block::AIR | block::WATER | block::WOOD_LOG | block::CACTUS | block::FERN | block::RODS | block::REEDS) || block::is_leaves(id) || block::is_plant(id) || block::rail(id).is_some();
    cells.into_iter().find(|(_, id)| !bare(*id)).filter(|(_, id)| grown(*id)).map_or(0, |(y, _)| y as u8)
}

/// What a column gives to the corners around it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Column {
    /// Dug, built, or not there yet.
    Cut,
    /// Open ground, and its highest cell.
    Open(i32),
    /// A heap of sand, open above.
    Heap(i32),
    /// Open ground under water.
    Wet(i32),
    /// Something stands on it, so it stays level.
    Held(i32),
    /// The same below rails, which climb slowly from one height to the next.
    Railed(i32),
    /// A tree or a cactus grows there, its roots reach down any slope.
    Rooted(i32),
}

impl Column {
    #[inline]
    pub fn of(world: &World, x: i32, z: i32) -> Self {
        let y = world.natural(x, z);
        if y == 0 || !grown(world.get_block(x, y, z)) {
            return Self::Cut;
        }
        match world.get_block(x, y + 1, z) {
            block::AIR if world.is_poured(x, z) => Self::Heap(y),
            // Pipes follow the ground, it does not make steps for them.
            block::AIR | block::PIPE => Self::Open(y),
            // Flowers stand on the slope as it is.
            // A crown that touches a cliff leaves it as it is too.
            block::BENCH | block::RODS | block::REEDS | block::SPROUT => Self::Open(y),
            block::OLD_TREE => Self::Rooted(y),
            id if block::is_flower(id) || block::is_leaves(id) || id == block::FERN => Self::Open(y),
            block::WATER => Self::Wet(y),
            block::WOOD_LOG | block::CACTUS => Self::Rooted(y),
            id if block::rail(id).is_some() => Self::Railed(y),
            id if block::is_slim(id) => Self::Held(y),
            // The post of a street lamp.
            block::FENCE if matches!(world.get_block(x, y + 4, z), block::LAMP_ON | block::LAMP) => Self::Held(y),
            _ => Self::Cut,
        }
    }

    #[inline]
    pub fn cell(self) -> Option<i32> {
        match self {
            Self::Cut => None,
            Self::Open(y) | Self::Heap(y) | Self::Wet(y) | Self::Held(y) | Self::Railed(y) | Self::Rooted(y) => Some(y),
        }
    }
}

/// The highest cell of the columns that stay level. `None` where they do not
/// agree, but ground follows rails from step to step.
#[inline]
fn held(columns: &[Column; 4]) -> Option<Option<i32>> {
    let levels = || columns.iter().filter_map(|c| if let Column::Held(y) | Column::Railed(y) = c { Some(*y) } else { None });
    let (Some(low), Some(high)) = (levels().min(), levels().max()) else { return Some(None) };
    let rails = !columns.iter().any(|c| matches!(c, Column::Held(_)));
    (low == high || rails && high - low == 1).then_some(Some(high))
}

/// Height of the point between four columns, `None` if each keeps its own.
/// `water` is the level of the water, asked for at a shore.
#[inline]
pub fn corner(around: [Column; 4], water: impl FnOnce() -> f32) -> Option<f32> {
    let mut sum = 0;
    for c in around {
        sum += c.cell()?;
    }
    if let Some(y) = held(&around)? {
        return Some(y as f32 + 1.0);
    }
    let wet = around.iter().filter(|c| matches!(c, Column::Wet(_))).count();
    if wet > 0 && wet < 4 {
        // The land meets the water in one line.
        return Some(water() + 0.02);
    }
    Some(sum as f32 * 0.25 + 1.0)
}

/// Top of the water in a column.
#[inline]
fn level(world: &World, x: i32, y: i32, z: i32) -> f32 {
    (y + 1..y + 40).find(|&y| world.get_block(x, y, z) != block::WATER).unwrap_or(y + 1) as f32
}

/// The upper end of one column.
#[derive(Clone, Copy, Debug)]
pub struct Slope {
    /// Highest cell.
    pub cell: i32,
    /// Heights at x + 2 z, and whether the neighbours have the same there.
    pub corners: [f32; 4],
    pub shared: [bool; 4],
}

impl Slope {
    /// `None` for ground that is an ordinary block.
    #[inline]
    pub fn new(cell: i32, corners: [Option<Corner>; 4]) -> Option<Self> {
        let own = cell as f32 + 1.0;
        let heights = corners.map(|c| c.and_then(|c| c.of(cell)));
        heights.iter().any(|c| c.is_some_and(|h| (h - own).abs() > 0.001)).then(|| Self { cell, corners: heights.map(|c| c.unwrap_or(own)), shared: corners.map(|c| c.is_some_and(|c| c.joins(cell))) })
    }

    #[inline]
    pub fn of(world: &World, x: i32, z: i32) -> Option<Self> {
        let own = Column::of(world, x, z).cell()?;
        let mut columns = [Column::Cut; 9];
        for (i, c) in columns.iter_mut().enumerate() {
            *c = Column::of(world, x + i as i32 % 3 - 1, z + i as i32 / 3 - 1);
        }
        Self::new(own, core::array::from_fn(|i| {
            let first = i % 2 + i / 2 * 3;
            meet(world, [0, 1, 3, 4].map(|k| columns[first + k]), [x + i as i32 % 2, z + i as i32 / 2])
        }))
    }

    /// Whether the quad is split from the first to the last corner.
    #[inline]
    pub fn split(&self) -> bool {
        (self.corners[0] - self.corners[3]).abs() <= (self.corners[1] - self.corners[2]).abs()
    }

    /// Height at a place inside of the column, from 0 to 1.
    #[inline]
    pub fn at(&self, u: f32, v: f32) -> f32 {
        let [a, b, c, d] = self.corners;
        if self.split() {
            if u >= v { a + (b - a) * u + (d - b) * v } else { a + (d - c) * u + (c - a) * v }
        } else if u + v <= 1.0 {
            a + (b - a) * u + (c - a) * v
        } else {
            d + (c - d) * (1.0 - u) + (b - d) * (1.0 - v)
        }
    }

    #[inline]
    pub fn lowest(&self) -> f32 {
        self.corners.into_iter().fold(f32::MAX, f32::min)
    }
}

/// Where the heights of four columns run together.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Corner {
    pub height: f32,
    /// Columns that end below this cell have no part in it: a heap may lie on
    /// a bridge high above the land.
    pub low: i32,
    /// A wall holds the land above those columns.
    pub wall: bool,
    /// Their own height in front of it.
    under: Option<f32>,
}

impl Corner {
    #[inline]
    fn new(height: f32, low: i32) -> Self {
        Self { height, low, wall: false, under: None }
    }

    /// Its height for a column that ends with this cell.
    #[inline]
    pub fn of(&self, cell: i32) -> Option<f32> {
        if self.low <= cell { Some(self.height) } else { self.under }
    }

    /// Whether all columns around it meet there.
    #[inline]
    pub fn joins(&self, cell: i32) -> bool {
        self.low <= cell && !self.wall
    }
}

/// A heap can climb one cell per side, two across the diagonal.
const REACH: i32 = 2;

/// Lets a heap run out into what lies around it. A floor counts for the height
/// of the corner, but the heap never sinks below it. `None` at walls and where
/// it goes down steeply.
fn spread(world: &World, columns: [Column; 4], [x, z]: [i32; 2]) -> Option<Corner> {
    let foot = columns.iter().filter_map(|c| if let Column::Heap(y) = c { Some(*y) } else { None }).min()?;
    let (mut floor, mut low, mut sum) = (i32::MIN, foot, 0);
    let mut held = None;
    for (i, c) in columns.iter().enumerate() {
        let (x, z) = (x - 1 + i as i32 % 2, z - 1 + i as i32 / 2);
        let own = match c.cell().filter(|&y| y >= foot - REACH) {
            Some(y) => {
                low = low.min(y);
                if let Column::Held(y) | Column::Railed(y) = c {
                    if held.is_some_and(|other| other != *y) {
                        return None;
                    }
                    held = Some(*y);
                }
                y
            }
            None => {
                let y = (foot - 1..=foot).rev().find(|&y| world.is_solid(x, y, z))?;
                if world.is_solid(x, y + 1, z) {
                    return None;
                }
                floor = floor.max(y);
                y
            }
        };
        sum += own;
    }
    let height = held.map_or(sum as f32 * 0.25, |y| y as f32);
    (height >= floor as f32).then_some(Corner::new(height + 1.0, low))
}

/// The rim of a pit: what is left of the land there still runs together.
/// `None` where dug or built blocks would look out of the lowered rim.
#[inline]
fn rim(world: &World, columns: [Column; 4], [x, z]: [i32; 2]) -> Option<f32> {
    let cells = || columns.iter().filter_map(|c| c.cell());
    let count = cells().count();
    if count < 2 {
        return None;
    }
    let height = match held(&columns)? {
        Some(y) => y as f32,
        None => cells().sum::<i32>() as f32 / count as f32,
    } + 1.0;
    clear(world, columns, [x, z], height).then_some(height)
}

/// Whether no dug or built block looks out of a corner of this height. It is
/// in the way if it ends above the corner and begins below the land. A wall
/// that stands higher than the land is not: the land runs along it, and
/// `mesh/ground.rs` draws its foot.
#[inline]
fn clear(world: &World, columns: [Column; 4], [x, z]: [i32; 2], height: f32) -> bool {
    let cells = || columns.iter().filter_map(|c| c.cell());
    let (Some(from), Some(to)) = (cells().min(), cells().max()) else { return false };
    let free = |i: usize| (from..=to + 1).all(|y| (y + 1) as f32 <= height + 0.001 || !world.is_solid(x - 1 + i as i32 % 2, y, z - 1 + i as i32 / 2));
    let wall = |i: usize| (from..=to + 1).all(|y| !block::is_transparent(world.get_block(x - 1 + i as i32 % 2, y, z - 1 + i as i32 / 2)));
    (0..4).filter(|&i| columns[i] == Column::Cut).all(|i| free(i) || wall(i))
}

/// Where the shore of a pond meets something built. The land ends there with
/// the water, or it would fall down to the bed in a jagged corner.
#[inline]
fn bank(world: &World, columns: [Column; 4], at: [i32; 2], level: f32) -> Option<f32> {
    let dry = columns.iter().any(|c| !matches!(c, Column::Cut | Column::Wet(_)));
    let height = level + 0.02;
    (dry && held(&columns)?.is_none() && clear(world, columns, at, height)).then_some(height)
}

/// How far the land stands above the water at a corner between both. Where the
/// water has more room around it, the land runs out below it, so the edge of
/// the water is a round line and no staircase.
#[inline]
fn shore(world: &World, x: i32, z: i32) -> f32 {
    // Near columns count more, so the line has no corners either.
    const NEAR: [i32; 6] = [1, 2, 3, 3, 2, 1];
    let wet: i32 = (0..36).filter(|i| matches!(Column::of(world, x - 3 + i % 6, z - 3 + i / 6), Column::Wet(_))).map(|i| NEAR[i as usize % 6] * NEAR[i as usize / 6]).sum();
    let land = 0.5 - wet as f32 / 144.0;
    land * if land < 0.0 { 2.4 } else { 0.8 }
}

/// The hill ends at the wall around the mouth of a tunnel, and the cutting in
/// front of it begins below. Both sides keep heights of their own.
#[inline]
fn walled(world: &World, columns: [Column; 4], [x, z]: [i32; 2]) -> Option<Corner> {
    let inside = world.lines.face(x, z)?;
    let side = |within: bool| {
        let own = || (0..4).filter(|&i| inside[i] == within).filter_map(|i| columns[i].cell());
        // Rails lie on one of them.
        let count = own().count();
        (count > 0).then(|| (own().sum::<i32>() as f32 / count as f32 + 1.0, own().min().unwrap_or(0), own().max().unwrap_or(0)))
    };
    let ((height, low, _), front) = (side(true)?, side(false));
    front.is_none_or(|f| low > f.2).then_some(Corner { height, low, wall: true, under: front.map(|f| f.0) })
}

/// The corner at the low end of cell `x`, `z`, between the four columns there.
pub fn meet(world: &World, columns: [Column; 4], [x, z]: [i32; 2]) -> Option<Corner> {
    let cells = || columns.iter().filter_map(|c| c.cell());
    let high = cells().max()?;
    if high - cells().min()? > REACH {
        if let Some(corner) = walled(world, columns, [x, z]) {
            return Some(corner);
        }
        // Sand at the bottom of a shaft stays separate from its rim even
        // when water or a torch covers it and the column changes kind.
        for (i, c) in columns.into_iter().enumerate() {
            let (x, z) = (x - 1 + i as i32 % 2, z - 1 + i as i32 / 2);
            if c.cell().is_some_and(|y| high - y > REACH) && (matches!(c, Column::Heap(_)) || world.is_poured(x, z)) {
                return None;
            }
        }
    }
    let wet = columns.iter().any(|c| matches!(c, Column::Wet(_)));
    if !wet && columns.iter().any(|c| matches!(c, Column::Heap(_))) {
        return spread(world, columns, [x, z]);
    }
    if !wet && columns.contains(&Column::Cut) {
        return rim(world, columns, [x, z]).map(|height| Corner::new(height, i32::MIN));
    }
    let surface = || {
        let i = columns.iter().position(|c| matches!(c, Column::Wet(_))).unwrap_or(0) as i32;
        level(world, x - 1 + i % 2, columns[i as usize].cell().unwrap_or(0), z - 1 + i / 2)
    };
    if wet && columns.contains(&Column::Cut) {
        return bank(world, columns, [x, z], surface()).map(|height| Corner::new(height, i32::MIN));
    }
    let edge = || surface() + shore(world, x, z);
    let mut height = corner(columns, edge)?;
    // The bed of a lake goes down slowly from its shore.
    if columns.iter().all(|c| matches!(c, Column::Wet(_))) && (0..4).any(|i| world.get_block(x - 1 + i % 2, columns[i as usize].cell().unwrap_or(0) + 3, z - 1 + i / 2) != block::WATER) {
        height = height.max(edge());
    }
    Some(Corner::new(height, i32::MIN))
}

/// The slope of the ground at a cell: the bed of a bridge, or the land.
#[inline]
pub fn slope(world: &World, [x, y, z]: [i32; 3]) -> Option<Slope> {
    let Some(deck) = world.deck([x, y, z]) else { return Slope::of(world, x, z) };
    let corners = world.lines.ramp(x, z)?.map(|up| (deck + 1) as f32 + up);
    Some(Slope { cell: deck, corners, shared: [true; 4] })
}

/// The highest cell of the ground at a cell.
#[inline]
pub fn floor_of(world: &World, [x, y, z]: [i32; 3]) -> Option<i32> {
    world.deck([x, y, z]).or_else(|| Column::of(world, x, z).cell())
}

/// Height of sloping ground above or below a place, `None` where blocks are
/// blocks.
#[inline]
pub fn height(world: &World, [x, y, z]: V3) -> Option<f32> {
    let [cx, cy, cz] = cell([x, y, z]);
    slope(world, [cx, cy, cz]).map(|s| s.at(x - cx as f32, z - cz as f32))
}

/// Material around a buried eye. Slopes can raise the surface into the air
/// or lower it into the rock. Below the surface cell, caves stay open.
pub fn buried(world: &World, eye: V3) -> Option<block::Id> {
    let [x, y, z] = cell(eye);
    let id = world.get_block(x, y, z);
    let top = world.natural(x, z);
    if y > top && matches!(id, block::AIR | block::WATER) {
        return (top > 0 && eye[1] < height(world, eye)?).then(|| world.get_block(x, top, z));
    }
    if !grown(id) && !matches!(id, block::BEDROCK | block::LIMESTONE | block::FLOWSTONE | block::OBSIDIAN) {
        return None;
    }
    if y <= top && height(world, eye).is_some_and(|h| eye[1] >= h) {
        return None;
    }
    Some(id)
}

/// Whether a cell is in the way as a whole block. Cells a slope cuts through
/// are not, `tread` takes care of them.
#[inline]
pub fn blocks(world: &World, x: i32, y: i32, z: i32) -> bool {
    if !world.is_solid(x, y, z) {
        return false;
    }
    if y > world.deck([x, y, z]).unwrap_or_else(|| world.natural(x, z)) {
        return true;
    }
    slope(world, [x, y, z]).is_none_or(|s| y as f32 + 1.0 <= s.lowest() + 0.001)
}

/// What feet meet at a place.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tread {
    /// Nothing but what `blocks` tells.
    Free,
    /// Ground at this height.
    Ground(f32),
    /// Too steep to get up there.
    Wall,
}

/// How far a place lies below sloping ground, negative above it. `None`
/// where there is no slope, and in caves below it.
#[inline]
pub fn depth(world: &World, p: V3) -> Option<f32> {
    let [x, y, z] = cell(p);
    let slope = slope(world, [x, y, z])?;
    let deep = slope.at(p[0] - x as f32, p[2] - z as f32) - p[1];
    // Above its uppermost block, or inside of that rock.
    (deep < 1.0 || y > slope.cell || world.is_solid(x, y, z)).then_some(deep)
}

/// Which way sloping ground looks at a place.
#[inline]
pub fn normal(world: &World, at: V3) -> Option<V3> {
    let [a, b, c, d] = slope(world, cell(at))?.corners;
    Some(normalize([(a + c - b - d) * 0.5, 1.0, (a + b - c - d) * 0.5]))
}

/// Feet go from one place to another.
#[inline]
pub fn tread(world: &World, from: V3, to: V3) -> Tread {
    let Some(up) = depth(world, to) else { return Tread::Free };
    let ground = to[1] + up;
    let way = sqrt((to[0] - from[0]) * (to[0] - from[0]) + (to[2] - from[2]) * (to[2] - from[2]));
    let steep = way > 0.0001 && height(world, from).is_some_and(|before| before - from[1] > -0.05 && ground - before > way * STEEP);
    if up > STEP || up > 0.0 && steep {
        return Tread::Wall;
    }
    Tread::Ground(ground)
}

/// How close a head comes to land that a slope cuts through. A picture begins
/// a little in front of the eye, and closer than this it would begin behind
/// the face of the rock and show what lies beyond.
const HEAD: f32 = 0.24;

/// Where an eye goes that is too close to such land: straight away from it.
/// Whole blocks keep the body away by themselves, see `blocks`.
pub fn aside(world: &World, eye: V3) -> V3 {
    let rock = |x: f32, z: f32| [-0.17, 0.0, 0.15].into_iter().any(|up| buried(world, [x, eye[1] + up, z]).is_some());
    let [mut x, y, mut z] = eye;
    if rock(x, z) {
        return eye;
    }
    let [cx, _, cz] = cell(eye).map(|v| v as f32);
    // The faces of cells stand upright between them.
    let clear = |low: f32, v: f32, side: f32| if side < 0.0 { v.max(low + HEAD) } else { v.min(low + 1.0 - HEAD) };
    // Land may rise or fall behind such a face, so its near end counts too.
    let edge = |low: f32, v: f32, side: f32| (v + side * HEAD).clamp(low - 0.01, low + 1.01);
    for (sx, sz) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0), (-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        if !rock(x + sx * HEAD, z + sz * HEAD) && !rock(edge(cx, x, sx), edge(cz, z, sz)) {
            continue;
        }
        let to_x = if sx == 0.0 { x } else { clear(cx, x, sx) };
        let to_z = if sz == 0.0 { z } else { clear(cz, z, sz) };
        // At a corner the shorter way, but one of them may lead along the
        // rock instead of away from it.
        let (by_x, by_z) = ((to_x - x).abs(), (to_z - z).abs());
        if by_x > 0.0 && (by_x < by_z || by_z == 0.0) { x = to_x } else { z = to_z }
    }
    [x, y, z]
}

/// Whether somebody with half this width and this height has room there.
pub fn room(world: &World, feet: V3, [half, height]: [f32; 2]) -> bool {
    let low = cell([feet[0] - half, feet[1] + 0.001, feet[2] - half]);
    let high = cell([feet[0] + half, feet[1] + height, feet[2] + half]);
    !(low[1]..=high[1]).any(|y| (low[2]..=high[2]).any(|z| (low[0]..=high[0]).any(|x| blocks(world, x, y, z))))
}

/// The way out for feet that stand deeper in the ground than a step, because
/// it was lower when their world was saved: the closest place that `fits`, at
/// best right above. `None` where they are fine, and in caves.
pub fn way_out(world: &World, at: V3, fits: impl Fn(V3) -> bool) -> Option<V3> {
    let deep = depth(world, at).filter(|deep| *deep > STEP)?;
    let [x, y, z] = cell(at);
    if y <= world.natural(x, z) && !world.is_solid(x, y, z) {
        return None;
    }
    let mut best: Option<(f32, V3)> = None;
    // Half a block apart, up to two blocks away.
    for i in 0..81 {
        let (dx, dz) = ((i % 9 - 4) as f32 * 0.5, (i / 9 - 4) as f32 * 0.5);
        let (px, pz) = (at[0] + dx, at[2] + dz);
        let [cx, _, cz] = cell([px, 0.0, pz]);
        let ground = height(world, [px, at[1], pz]).unwrap_or(world.natural(cx, cz) as f32 + 1.0);
        let feet = [px, ground, pz];
        let far = dx * dx + dz * dz + (ground - at[1]) * (ground - at[1]);
        if (ground - at[1]).abs() < deep.max(2.0) + 0.5 && best.is_none_or(|(b, _)| far < b) && fits(feet) {
            best = Some((far, feet));
        }
    }
    best.map(|(_, feet)| feet)
}

/// Feet are wide: their edge meets the next column before their middle has
/// come up the slope. Height they have to be at for that, a small step at
/// most, and only for ground, not for what somebody built.
#[inline]
pub fn sill(world: &World, at: V3, half: f32) -> Option<f32> {
    let mut top = None;
    for (sx, sz) in [(-half, -half), (half, -half), (-half, half), (half, half)] {
        let [x, y, z] = cell([at[0] + sx, at[1], at[2] + sz]);
        let end = (y + 1) as f32;
        let ground = y <= world.deck([x, y, z]).unwrap_or_else(|| world.natural(x, z)) && blocks(world, x, y, z) && !blocks(world, x, y + 1, z);
        if ground && end - at[1] <= STEP && top.is_none_or(|t| end > t) {
            top = Some(end);
        }
    }
    top
}

/// The cell somebody stands in, on a slope the one above its block.
#[inline]
pub fn standing(world: &World, pos: V3) -> [i32; 3] {
    let [x, y, z] = cell(add(pos, [0.0, 0.2, 0.0]));
    match slope(world, [x, y, z]) {
        Some(s) if (s.at(pos[0] - x as f32, pos[2] - z as f32) - pos[1]).abs() < 0.8 => [x, s.cell + 1, z],
        _ => [x, y, z],
    }
}
