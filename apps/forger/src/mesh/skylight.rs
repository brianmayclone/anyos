//! How much of the sky reaches a place. It gets in from above, the deeper a
//! pit the less, and loses itself on its way into a tunnel. Far inside a hill
//! only lamps and fire give light.

use alloc::vec;
use alloc::vec::Vec;

use crate::block;
use crate::math::V3;
use crate::world::{Chunk, World};

/// Blocks around a chunk whose openings still count inside of it.
const REACH: i32 = 12;
const WIDE: usize = 16 + 2 * REACH as usize;
/// A chunk and one block around it, what is kept in the end.
const KEPT: usize = 18;
/// Light is counted in small losses. After so many of them it is dark.
const DARK: u8 = 64;
const LOSS: f32 = 0.9306;
/// Losses from one block to the next, a quarter of the light.
const STEP: u8 = 4;
/// What is kept of a cell under the open sky.
const FULL: u8 = 254;
/// Marks a cell no light gets into.
const SHUT: u8 = 255;
/// Distances at which walls around an open place are looked for.
const LOOKS: [i32; 5] = [1, 2, 3, 5, 8];
const WAYS: [(i32, i32); 8] = [(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1)];
/// Walls on one side of a place take nothing away yet.
const GENEROUS: f32 = 2.2;

fn shuts(id: block::Id) -> bool {
    id != block::AIR && !block::is_transparent(id) && block::is_solid(id) || block::set(id).is_some_and(|s| s.item == block::DOOR && !s.open)
}

/// Shares of the light in parts of `FULL`, by losses.
fn shares() -> [u8; DARK as usize + 1] {
    let mut left = 1.0;
    core::array::from_fn(|n| {
        let now = left;
        left *= LOSS;
        if n >= DARK as usize { 0 } else { (now * FULL as f32 + 0.5) as u8 }
    })
}

/// The other way round.
fn losses(share: f32) -> u8 {
    let (mut n, mut left) = (0, 1.0);
    while n < DARK && left * 0.965 > share {
        left *= LOSS;
        n += 1;
    }
    n
}

/// Shares of a chunk with a margin of one, layer by layer.
pub struct Sky {
    from: [i32; 2],
    cells: Vec<u8>,
}

/// The highest cells that keep light off, for a field around a chunk.
struct Field<'a> {
    from: [i32; 2],
    chunks: [Option<&'a Chunk>; 9],
    tops: Vec<i32>,
    /// What `shuts` says about each kind of block, asked for every cell.
    walls: Vec<bool>,
}

impl<'a> Field<'a> {
    fn new(world: &'a World, cx: i32, cz: i32) -> Self {
        let mut field = Self {
            from: [cx * 16 - REACH, cz * 16 - REACH],
            chunks: core::array::from_fn(|i| world.chunks.get(&(cx + i as i32 % 3 - 1, cz + i as i32 / 3 - 1))),
            tops: Vec::new(),
            walls: (0..block::KINDS as block::Id).map(shuts).collect(),
        };
        field.tops = (0..WIDE * WIDE)
            .map(|i| {
                let (x, z) = (i % WIDE, i / WIDE);
                let highest = field.chunk(x, z).map_or(0, |c| c.max_y);
                (0..=highest).rev().find(|&y| field.shut(x, y, z)).unwrap_or(0) as i32
            })
            .collect();
        field
    }

    fn chunk(&self, x: usize, z: usize) -> Option<&'a Chunk> {
        let part = |v: usize| (v + 16 - REACH as usize) / 16;
        self.chunks[part(z) * 3 + part(x)]
    }

    fn get(&self, x: usize, y: usize, z: usize) -> block::Id {
        let part = |v: usize| (v + 16 - REACH as usize) % 16;
        self.chunk(x, z).map_or(block::AIR, |c| c.get(part(x), y, part(z)))
    }

    fn shut(&self, x: usize, y: usize, z: usize) -> bool {
        self.walls.get(self.get(x, y, z) as usize).copied().unwrap_or(false)
    }

    /// Losses of a place with nothing above it: walls around hide the sky.
    fn open(&self, x: usize, y: i32, z: usize) -> u8 {
        let mut sum = 0.0;
        for (dx, dz) in WAYS {
            let mut steep = 0.0f32;
            for far in LOOKS {
                let (x, z) = (x as i32 + dx * far, z as i32 + dz * far);
                if (0..WIDE as i32).contains(&x) && (0..WIDE as i32).contains(&z) {
                    let above = self.tops[z as usize * WIDE + x as usize] as f32 + 0.5 - y as f32;
                    steep = steep.max(above / (far as f32 * if dx * dz == 0 { 1.0 } else { 1.414 }));
                }
            }
            sum += 1.0 / (1.0 + steep * steep);
        }
        losses((sum / WAYS.len() as f32 * GENEROUS).min(1.0))
    }

    /// Whether all of the chunk lies below the open sky.
    fn bright(&self) -> bool {
        let edge = REACH as usize - 1;
        (0..KEPT * KEPT).all(|i| {
            let (x, z) = (edge + i % KEPT, edge + i / KEPT);
            let top = self.tops[z * WIDE + x];
            self.open(x, top + 1, z) == 0 && (0..top as usize).all(|y| self.shut(x, y, z) || y == 0)
        })
    }
}

impl Sky {
    /// `None` if nothing in the chunk is darker than open land.
    pub fn new(world: &World, cx: i32, cz: i32) -> Option<Self> {
        let field = Field::new(world, cx, cz);
        if field.bright() {
            return None;
        }
        let high = *field.tops.iter().max()? as usize + 2;
        let layer = WIDE * WIDE;
        // Most hollows are caves no light gets to, nobody looks at those.
        let mut cells = vec![DARK; layer * high];
        // Cells by their losses, the brightest go on first.
        let mut queue: [Vec<u32>; DARK as usize] = core::array::from_fn(|_| Vec::new());
        for (i, &top) in field.tops.iter().enumerate() {
            let (x, z) = (i % WIDE, i / WIDE);
            let mut clear = false;
            for y in top as usize + 1..high {
                let n = if clear { 0 } else { field.open(x, y as i32, z) };
                clear |= n == 0;
                cells[y * layer + i] = n;
                if n < DARK {
                    queue[n as usize].push((y * layer + i) as u32);
                }
            }
        }
        for n in 0..DARK {
            let next = n + STEP;
            while let Some(at) = queue[n as usize].pop() {
                let at = at as usize;
                if cells[at] != n || next >= DARK {
                    continue;
                }
                let (x, z) = (at % layer % WIDE, at % layer / WIDE);
                let ways = [(x > 0, at.wrapping_sub(1)), (x + 1 < WIDE, at + 1), (z > 0, at.wrapping_sub(WIDE)), (z + 1 < WIDE, at + WIDE), (at >= layer, at.wrapping_sub(layer)), (at + layer < cells.len(), at + layer)];
                for (_, to) in ways.into_iter().filter(|w| w.0) {
                    // `SHUT` is above everything, so it is asked for once.
                    if cells[to] == SHUT || cells[to] <= next {
                        continue;
                    }
                    let (x, y, z) = (to % layer % WIDE, to / layer, to % layer / WIDE);
                    if cells[to] == DARK && field.shut(x, y, z) {
                        cells[to] = SHUT;
                        continue;
                    }
                    cells[to] = next;
                    queue[next as usize].push(to as u32);
                }
            }
        }
        let edge = REACH as usize - 1;
        let shares = shares();
        let kept = (0..high * KEPT * KEPT).map(|i| {
            let (y, z, x) = (i / (KEPT * KEPT), i / KEPT % KEPT, i % KEPT);
            match cells[y * layer + (z + edge) * WIDE + x + edge] {
                SHUT => SHUT,
                DARK if field.shut(x + edge, y, z + edge) => SHUT,
                n => shares[n as usize],
            }
        });
        Some(Self { from: [cx * 16 - 1, cz * 16 - 1], cells: kept.collect() })
    }

    fn cell(&self, x: i32, y: i32, z: i32) -> u8 {
        let (x, z) = ((x - self.from[0]).clamp(0, KEPT as i32 - 1) as usize, (z - self.from[1]).clamp(0, KEPT as i32 - 1) as usize);
        self.cells.get((y.max(0) as usize * KEPT + z) * KEPT + x).copied().unwrap_or(FULL)
    }

    /// Whether the light changes around a cell, so that a face there has to
    /// stay small.
    pub fn uneven(&self, x: i32, y: i32, z: i32) -> bool {
        let (a, b) = (x - self.from[0], z - self.from[1]);
        let inside = 1..KEPT as i32 - 1;
        let first = ((y - 1).max(0) as usize * KEPT + (b - 1).max(0) as usize) * KEPT + (a - 1).max(0) as usize;
        if y > 0 && inside.contains(&a) && inside.contains(&b) && first + (2 * KEPT + 2) * KEPT + 3 <= self.cells.len() {
            // The usual case, without asking for the border at every cell.
            let mut known = SHUT;
            for at in (0..9).map(|i| first + (i / 3 * KEPT + i % 3) * KEPT) {
                for &n in &self.cells[at..at + 3] {
                    if n != SHUT && known != SHUT && n != known {
                        return true;
                    }
                    known = if n == SHUT { known } else { n };
                }
            }
            return false;
        }
        let around = (0..27).map(|i| self.cell(x + i % 3 - 1, y + i / 3 % 3 - 1, z + i / 9 - 1)).filter(|n| *n != SHUT);
        let (low, high) = around.fold((SHUT, 0), |(low, high), n| (low.min(n), high.max(n)));
        low < high
    }

    /// Share of the light of the sky in front of a point of a surface.
    pub fn at(&self, p: V3, n: V3) -> f32 {
        let q: V3 = core::array::from_fn(|i| p[i] + n[i] * 0.5 - 0.5);
        // The ground may end inside of its block.
        (0..5).find_map(|up| self.mean([q[0], q[1] + up as f32 * 0.5, q[2]])).unwrap_or(0.0)
    }

    /// Whether this cell and the seven after it lie under the open sky.
    fn open(&self, [x, y, z]: [i32; 3]) -> bool {
        let (x, z) = (x - self.from[0], z - self.from[1]);
        let inside = 0..KEPT as i32 - 1;
        if y < 0 || !inside.contains(&x) || !inside.contains(&z) {
            return false;
        }
        let first = (y as usize * KEPT + z as usize) * KEPT + x as usize;
        // Above everything kept is only air.
        [0, KEPT, KEPT * KEPT, KEPT * KEPT + KEPT].iter().all(|row| self.cells.get(first + row..first + row + 2).is_none_or(|two| two == [FULL; 2]))
    }

    /// Mean of the cells around that light gets into.
    fn mean(&self, q: V3) -> Option<f32> {
        let low = q.map(crate::math::floor);
        if self.open(low) {
            return Some(1.0);
        }
        let part: V3 = core::array::from_fn(|i| q[i] - low[i] as f32);
        let (mut sum, mut all) = (0.0, 0.0);
        for i in 0..8 {
            let d = [i & 1, i >> 1 & 1, i >> 2];
            let weight: f32 = (0..3).map(|k| if d[k] == 1 { part[k] } else { 1.0 - part[k] }).product();
            let n = if weight > 0.001 { self.cell(low[0] + d[0], low[1] + d[1], low[2] + d[2]) } else { SHUT };
            if n != SHUT {
                sum += weight * n as f32 / FULL as f32;
                all += weight;
            }
        }
        (all > 0.001).then(|| sum / all)
    }
}
