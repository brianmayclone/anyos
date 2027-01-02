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
    matches!(
        id,
        block::CONCRETE | block::BRICK | block::WOOD_PLANKS | block::SANDSTONE | block::CLAY
    )
}

impl Floor {
    // Allow small stairwells and lift shafts inside an otherwise solid slab.
    fn find(c: &Cells, origin: [i32; 2], y: i32) -> Option<Self> {
        let [x, z] = origin;
        let mut lo = [x + 16, z + 16];
        let mut hi = origin;
        let mut count = 0;
        let mut material = block::AIR;
        let mut votes = 0;
        for i in x..x + 16 {
            for j in z..z + 16 {
                let id = c.get(i, y, j);
                if !masonry(id) {
                    continue;
                }
                if votes == 0 {
                    material = id;
                }
                votes += if id == material { 1 } else { -1 };
                count += 1;
                lo = [lo[0].min(i), lo[1].min(j)];
                hi = [hi[0].max(i), hi[1].max(j)];
            }
        }
        let [w, d] = [hi[0] - lo[0] + 1, hi[1] - lo[1] + 1];
        (w >= 3 && d >= 3 && count * 4 >= 3 * w * d).then_some(Self {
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
    fn walls(&self, c: &Cells, end: i32, slab: i32, lobby: bool) -> Option<Vec<usize>> {
        let mut walls = Vec::new();
        let mut windows = 0;
        for face in 2..6 {
            let (_, a, b) = self.edge(face);
            let mut adjoining = 0;
            for k in a..=b {
                let [x, z] = self.place(face, k, 1);
                let id = c.get(x, slab, z);
                adjoining += (masonry(id) || matches!(id, block::BATTERY | block::LIFT)) as i32;
            }
            // Shaft openings can cut two cells from an internal chunk seam.
            // A partial extension inside this chunk may instead be a balcony.
            if adjoining == b - a + 1
                || adjoining >= 4
                    && adjoining + 2 >= b - a + 1
                    && self.edge(face).0.rem_euclid(16) == if face % 2 == 0 { 15 } else { 0 }
            {
                // A balcony may continue the slab past a real outer wall.
                // Keep the detailed mesh if the seam has glazing or is closed.
                for h in self.y + 1..end {
                    let mut closed = true;
                    for k in a + 1..b {
                        let [x, z] = self.place(face, k, 0);
                        let id = c.get(x, h, z);
                        closed &= masonry(id) || block::is_glass(id);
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
                if !masonry(c.get(x, self.y, z)) {
                    return None;
                }
                // Ground-floor arcade with a solid lintel. Preserve its opening.
                if lobby
                    && id == block::AIR
                    && end - self.y == 5
                    && (self.y + 2..end - 1).all(|h| c.get(x, h, z) == block::AIR)
                    && masonry(c.get(x, end - 1, z))
                {
                    continue;
                }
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
                        && !matches!(
                            block::item(id),
                            block::AIR
                                | block::LAMP_ON
                                | block::LAMP
                                | block::BED
                                | block::TABLE
                                | block::CHAIR
                                | block::LADDER
                                | block::SHELF
                                | block::BATTERY
                                | block::LIFT
                        )
                    {
                        return None;
                    }
                }
            }
        }
        Some(walls)
    }

    // A solid cap at the farthest level hides rooms through the stairwell.
    // The regular pass still owns the parapet and individual rooftop props.
    fn cap(&self, c: &mut Cells, walls: &[usize], out: &mut Vec<f32>) {
        let [x, z] = self.lo;
        let [w, d] = [self.hi[0] - x + 1, self.hi[1] - z + 1];
        emit_top_quad(
            out,
            &mut 0,
            x,
            self.y,
            z,
            w as usize,
            d as usize,
            cell(self.material, 0),
        );
        for &face in walls {
            let (_, a, b) = self.edge(face);
            let [x, z] = self.place(face, a, 0);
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
                self.y,
                z,
                (b - a + 1) as usize,
                1,
                cell(self.material, face),
            );
        }
        for u in x..x + w {
            for v in z..z + d {
                c.hide(u, self.y, v);
            }
        }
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
            if id == block::AIR {
                strip(solid, self.material, first, last, end - 1, end, 0.0);
                strip(solid, block::BASALT, first, last, self.y + 1, end - 1, 0.5);
            } else if block::is_glass(id) {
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

pub(super) fn cell(id: block::Id, face: usize) -> MaskCell {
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
        // A stepped tower has a terrace projecting past the next storey.
        let mut face = *f;
        if let Some(next) = floors.get(i + 1) {
            if (0..2).all(|a| next.lo[a] >= f.lo[a] && next.hi[a] <= f.hi[a]) && !same(next) {
                face.lo = next.lo;
                face.hi = next.hi;
            }
        }
        let Some(walls) = face.walls(c, end, if same(&face) { f.y } else { end }, i == 0) else {
            continue;
        };
        mode = Some(rooms);
        if rooms {
            return mode;
        }
        storeys.push((face, end, walls));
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
        if bottom
            && (!far
                || (x..x + w as i32)
                    .any(|a| (z..z + d as i32).any(|b| !block::is_solid(c.get(a, f.y - 1, b)))))
        {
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
                bottom || i % 16 == 0,
                stack,
                solid,
                glass,
            )
        }
        if far
            && !joins(i)
            && storeys.get(i + 1).is_none_or(|(next, _, _)| next.y == *end)
            && floors
                .iter()
                .any(|g| g.y == *end && f.lo == g.lo && f.hi == g.hi)
        {
            Floor { y: *end, ..*f }.cap(c, walls, solid);
        } else if !joins(i) {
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
