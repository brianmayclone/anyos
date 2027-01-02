//! A street view of stacked floors. Derive it from the blocks, including
//! edits, without storing a second model in the world. Rooms within reach
//! and floors with openings still go through the ordinary mesher.
use super::{cells::Cells, *};

#[derive(Clone, Copy)]
struct Floor {
    lo: [i32; 2],
    hi: [i32; 2],
    y: i32,
    material: block::Id,
}

fn masonry(id: block::Id) -> bool {
    matches!(id, block::CONCRETE | block::BRICK | block::WOOD_PLANKS)
}

impl Floor {
    // A continuous rectangular slab, clipped to this chunk.
    fn find(c: &Cells, origin: [i32; 2], y: i32) -> Option<Self> {
        let [x, z] = origin;
        let mut lo = [x + 16, z + 16];
        let mut hi = origin;
        let mut count = 0;
        let mut material = block::AIR;
        for i in x..x + 16 {
            for j in z..z + 16 {
                let id = c.get(i, y, j);
                if !masonry(id) {
                    continue;
                }
                if count > 0 && id != material {
                    return None;
                }
                material = id;
                count += 1;
                lo = [lo[0].min(i), lo[1].min(j)];
                hi = [hi[0].max(i), hi[1].max(j)];
            }
        }
        let [w, d] = [hi[0] - lo[0] + 1, hi[1] - lo[1] + 1];
        (w >= 3 && d >= 3 && count == w * d).then_some(Self {
            lo,
            hi,
            y,
            material,
        })
    }

    fn edge(&self, face: usize) -> (i32, i32, i32) {
        let axis = (face - 2) / 2;
        let fixed = if face % 2 == 0 { self.hi } else { self.lo };
        (fixed[axis], self.lo[1 - axis], self.hi[1 - axis])
    }

    fn place(&self, face: usize, along: i32, offset: i32) -> [i32; 2] {
        let n = self.edge(face).0 + if face % 2 == 0 { offset } else { -offset };
        if face < 4 {
            [n, along]
        } else {
            [along, n]
        }
    }

    // Reject even a single missing pane. At chunk seams check the neighbouring
    // slab rather than putting a wall across the middle of a room.
    fn walls(&self, c: &Cells, end: i32) -> Option<Vec<usize>> {
        let mut walls = Vec::new();
        let mut windows = 0;
        for face in 2..6 {
            let (_, a, b) = self.edge(face);
            let mut adjoining = 0;
            for k in a..=b {
                let [x, z] = self.place(face, k, 1);
                adjoining += (c.get(x, self.y, z) == self.material) as i32;
            }
            if adjoining == b - a + 1 {
                // A balcony may continue the slab past a real outer wall.
                // Keep the detailed mesh if the seam has glazing or is closed.
                for h in self.y + 1..end {
                    let mut closed = true;
                    for k in a + 1..b {
                        let [x, z] = self.place(face, k, 0);
                        let id = c.get(x, h, z);
                        if block::is_glass(id) {
                            return None;
                        }
                        closed &= masonry(id);
                    }
                    if closed {
                        return None;
                    }
                }
                continue;
            }
            if adjoining != 0 {
                return None;
            }
            for k in a..=b {
                let [x, z] = self.place(face, k, 0);
                let id = c.get(x, self.y + 1, z);
                if !(masonry(id) || block::is_glass(id))
                    || (self.y + 2..end).any(|h| c.get(x, h, z) != id)
                {
                    return None;
                }
                windows += block::is_glass(id) as usize;
            }
            walls.push(face);
        }
        if windows == 0 {
            return None;
        }
        for x in self.lo[0]..=self.hi[0] {
            for z in self.lo[1]..=self.hi[1] {
                for h in self.y + 1..end {
                    let id = c.get(x, h, z);
                    if !masonry(id)
                        && !block::is_glass(id)
                        && !matches!(id, block::AIR | block::LAMP_ON | block::LAMP)
                    {
                        return None;
                    }
                }
            }
        }
        Some(walls)
    }

    fn wall(
        &self,
        c: &Cells,
        face: usize,
        end: i32,
        far: bool,
        band: bool,
        stack: Option<i32>,
        solid: &mut Vec<f32>,
        glass: &mut Vec<f32>,
    ) {
        let (_, a, b) = self.edge(face);
        let lit = |k| {
            let [x, z] = self.place(face, k, -1);
            (self.y + 1..end).any(|y| c.get(x, y, z) == block::LAMP_ON)
        };
        let strip = |out: &mut Vec<f32>, id, start, last, y, top, recess: f32| {
            let [x, z] = self.place(face, start, 0);
            let first = out.len();
            let emit = match face {
                2 => emit_east_quad,
                3 => emit_west_quad,
                4 => emit_south_quad,
                _ => emit_north_quad,
            };
            emit(
                out,
                &mut 0,
                x,
                y,
                z,
                (last - start + 1) as usize,
                (top - y) as usize,
                cell(id, face),
            );
            // The same switch time and warmth at both distances. The sign
            // distinguishes a window backing from a real lamp in the room.
            if id == block::LAMP_ON {
                let key = (x as u32).wrapping_mul(0x9e3779b9)
                    ^ (z as u32).wrapping_mul(0x85ebca6b)
                    ^ (y as u32).wrapping_mul(0xc2b2ae35);
                let phase = (key.wrapping_mul(0x27d4eb2d) >> 24) as f32 / 256.0;
                for v in out[first..].chunks_exact_mut(FLOATS_PER_VERTEX) {
                    v[9] = -4.0 - phase;
                }
            }
            if recess > 0.0 {
                for v in out[first..].chunks_exact_mut(FLOATS_PER_VERTEX) {
                    v[0] -= v[6] * recess;
                    v[2] -= v[8] * recess;
                }
            }
        };
        // A stack of identical storeys shares the uprights and the dark
        // backing of the windows. The lights are still per window.
        if !far || band {
            strip(solid, self.material, a, b, self.y, self.y + 1, 0.0);
        }
        let at = |k| {
            let [x, z] = self.place(face, k, 0);
            c.get(x, self.y + 1, z)
        };
        let mut first = a;
        while first <= b {
            let id = at(first);
            let mut last = first;
            while last < b && at(last + 1) == id {
                last += 1
            }
            if block::is_glass(id) {
                if !far {
                    strip(glass, id, first, last, self.y + 1, end, 0.0);
                }
                if let Some(top) = stack {
                    strip(solid, block::BASALT, first, last, self.y, top, 0.16);
                }
                if (first..=last).any(lit) {
                    strip(solid, block::LAMP_ON, first, last, self.y + 1, end, 0.08);
                } else if !far {
                    strip(solid, block::BASALT, first, last, self.y + 1, end, 0.16);
                }
            } else if !far {
                strip(solid, id, first, last, self.y + 1, end, 0.0);
            } else if let Some(top) = stack {
                strip(solid, id, first, last, self.y, top, 0.04);
            }
            first = last + 1;
        }
    }
}

fn cell(id: block::Id, face: usize) -> MaskCell {
    let side = [
        Face::Top,
        Face::Bottom,
        Face::East,
        Face::West,
        Face::South,
        Face::North,
    ][face];
    MaskCell {
        block_id: id,
        tex_id: textures::face_block_id(id, side),
        face,
        single: false,
        water_depth: [0; 4],
        shore: 0,
        bank: 0,
        shelter: shelter::Shelter::Open,
        exact: true,
    }
}

/// None for ordinary chunks, otherwise remember whether rooms were requested.
pub(super) fn build(
    c: &mut Cells,
    origin: [i32; 2],
    height: i32,
    rooms: bool,
    far: bool,
    solid: &mut Vec<f32>,
    glass: &mut Vec<f32>,
) -> Option<bool> {
    let floors: Vec<_> = (0..height)
        .filter_map(|y| Floor::find(c, origin, y))
        .collect();
    let mut mode = None;
    let mut storeys = Vec::new();
    for (i, f) in floors.iter().enumerate() {
        let same = |g: &Floor| g.lo == f.lo && g.hi == f.hi;
        let end = floors.get(i + 1).map_or(height, |g| g.y);
        if !(3..=10).contains(&(end - f.y))
            || !(i > 0 && same(&floors[i - 1]) || floors.get(i + 1).is_some_and(same))
        {
            continue;
        }
        let Some(walls) = f.walls(c, end) else {
            continue;
        };
        mode = Some(rooms);
        if rooms {
            return mode;
        }
        storeys.push((f, end, walls));
    }
    let joins = |lower: usize| {
        let (f, end, _) = &storeys[lower];
        storeys
            .get(lower + 1)
            .is_some_and(|(next, _, _)| next.y == *end && f.lo == next.lo && f.hi == next.hi)
    };
    let mut until = 0;
    for (i, (f, end, walls)) in storeys.iter().enumerate() {
        let [x, z] = f.lo;
        let (w, d) = ((f.hi[0] - x + 1) as usize, (f.hi[1] - z + 1) as usize);
        let bottom = i == 0 || !joins(i - 1);
        if bottom {
            emit_bottom_quad(solid, &mut 0, x, f.y, z, w, d, cell(f.material, 1));
        }
        let mut stack = None;
        if far && i >= until {
            until = i + 1;
            while joins(until - 1)
                && storeys[until].2 == *walls
                && walls.iter().all(|&face| {
                    let (_, a, b) = f.edge(face);
                    (a..=b).all(|k| {
                        let [x, z] = f.place(face, k, 0);
                        c.get(x, f.y + 1, z) == c.get(x, storeys[until].0.y + 1, z)
                    })
                })
            {
                until += 1;
            }
            stack = Some(storeys[until - 1].1);
        }
        for &face in walls {
            f.wall(
                c,
                face,
                *end,
                far,
                bottom || i % 2 == 0,
                stack,
                solid,
                glass,
            )
        }
        if !joins(i) {
            emit_top_quad(solid, &mut 0, x, f.y, z, w, d, cell(f.material, 0));
        }
        for a in x..x + w as i32 {
            for b in z..z + d as i32 {
                for y in f.y..*end {
                    c.hide(a, y, b)
                }
            }
        }
    }
    mode
}
