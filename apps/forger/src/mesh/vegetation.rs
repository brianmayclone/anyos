//! Static details are generated only on a dirty chunk. The voxel data still
//! drives mining, collision, saves and the coarser reflected silhouettes.
use super::skylight::Sky;
use super::damp::Waters;
use super::shelter::{Roofs, Shelter};
use crate::math;
use super::{block, push_vertex, textures, visible_face_cell, MaskCell, Vec, World, FACE_NORMALS};

pub(super) const RING: [[f32; 2]; 8] = [
    [1.0, 0.0],
    [0.707, 0.707],
    [0.0, 1.0],
    [-0.707, 0.707],
    [-1.0, 0.0],
    [-0.707, -0.707],
    [0.0, -1.0],
    [0.707, -0.707],
];

pub(super) fn hash(x: i32, y: i32, z: i32) -> u32 {
    let a = (x as u32).wrapping_mul(0x9e3779b9)
        ^ (z as u32).wrapping_mul(0x21f0aaad)
        ^ (y as u32).wrapping_mul(0x735a2d97);
    let b = (a ^ (a >> 16)).wrapping_mul(0x846ca68b);
    b ^ (b >> 16)
}

pub(super) fn unit(seed: u32, shift: u32) -> f32 {
    ((seed >> shift) & 255) as f32 / 255.0
}

pub(super) struct Plants<'a> {
    ground: &'a super::ground::Ground,
    pub roofs: Roofs,
    pub sky: Option<Sky>,
    /// Where waves keep the land wet. `None` from afar.
    pub waters: Option<Waters>,
    /// Without what is too small to be seen from afar.
    far: bool,
    /// Whether somebody is close enough for single ears of wheat.
    pub close: bool,
    /// Whether there is anything that looks different up close.
    pub crops: bool,
    /// Without cutout shoots, see `foliage::without_shoots`.
    bare: bool,
    corners: Corners,
    pub trees: Vec<f32>,
    /// Group static shapes by their anchor. The bounds include the whole
    /// model even for a sail or a dripstone crossing the layer boundary.
    pub devices: [Vec<f32>; super::CHUNK_Y / 16],
    pub sprays: super::foliage::Sprays,
    pub detail: Vec<f32>,
}

impl<'a> Plants<'a> {
    /// The trunks of all trees in a chunk. No single side of a foot tells of
    /// them: on a hillside any of them may be in the ground.
    pub fn trunks(&mut self, world: &World, cx: i32, cz: i32) {
        let Some(chunk) = world.chunks.get(&(cx, cz)) else { return };
        let fine = !self.far && !self.bare && super::foliage::fine();
        for (lx, lz) in (0..16).flat_map(|x| (0..16).map(move |z| (x, z))) {
            let (x, z) = (cx * 16 + lx as i32, cz * 16 + lz as i32);
            for y in 1..=chunk.max_y {
                if chunk.get(lx, y, lz) != block::WOOD_LOG || chunk.get(lx, y - 1, lz) == block::WOOD_LOG {
                    continue;
                }
                let Some((base, top)) = tree_column_for(world, x, y as i32, z, fine) else { continue };
                let ground = world.get_block(x, base - 1, z);
                let from = self.trees.len();
                let spruce = world.get_block(x, top, z) == block::NEEDLES;
                let flat = !self.ground.slopes([x, base - 1, z]);
                if fine {
                    super::bole::Bole::new([x, base, z], top, spruce).build(&mut self.trees, 1.0, world);
                    if flat {
                        floor(&mut self.trees, [x, base, z], ground);
                    }
                    continue;
                }
                trunk(&mut self.trees, [x, base, z], top, spruce, flat.then_some(ground), self.far);
                if self.far {
                    super::distant::root(&mut self.trees[from..], x, z);
                }
            }
        }
    }

    pub fn new(world: &World, cx: i32, cz: i32, ground: &'a super::ground::Ground, far: bool, bare: bool) -> Self {
        Self { ground, roofs: Roofs::new(world, cx, cz), sky: if far { None } else { Sky::new(world, cx, cz) }, waters: (!far).then(|| Waters::new(world, cx, cz)), far, close: false, crops: false, bare, corners: Corners::new(), sprays: Default::default(), trees: Vec::new(), devices: Default::default(), detail: Vec::new() }
    }

    pub fn scan(&mut self, world: &World, x: i32, y: i32, z: i32, face: usize) -> Option<MaskCell> {
        let mut cell = visible_face_cell(world, x, y, z, face)?;
        let [nx, ny, nz] = FACE_NORMALS[face].map(|n| n as i32);
        cell.shelter = self.roofs.over(x + nx, y + ny, z + nz);
        cell.exact = !self.far;
        cell.single |= self.sky.as_ref().is_some_and(|s| s.uneven(x + nx, y + ny, z + nz));
        cell.single |= self.waters.as_ref().is_some_and(|w| w.uneven([x, y, z]));
        match cell.block_id {
            // These turn with the sun, see `render/field.rs`.
            id @ (block::SUNFLOWER | block::SPROUT) => {
                if face == 0 && self.far && id == block::SUNFLOWER {
                    let from = self.trees.len();
                    super::sunflower::distant(&mut self.trees, [x, y, z]);
                    super::distant::root(&mut self.trees[from..], x, z);
                }
                return None;
            }
            id if block::is_flower(id) => {
                if face == 0 && !self.far {
                    let ground = self.ground;
                    super::flowers::flower(&mut self.trees, [x, y, z], id, &|cx, cz| ground.height(cx, y - 1, cz));
                }
                return None;
            }
            id if block::is_shaped(id) => {
                // Nobody looks into a room from so far away.
                if face == 0 && !(self.far && cell.shelter == Shelter::Roof) {
                    let crop = block::is_field(id) || block::wheat(id).is_some();
                    self.crops |= crop;
                    if crop && !self.close && super::crops::apart(&mut self.devices[y as usize / 16], world, [x, y, z], id, self.far) {
                        return None;
                    }
                    super::devices::device(&mut self.devices[y as usize / 16], world, [x, y, z], id);
                }
                return None;
            }
            block::NEEDLES if super::spruce::grown(world, [x, y, z]) => return None,
            block::LEAVES if super::oak::belongs(world, [x, y, z], !self.far && !self.bare && super::foliage::fine()) => return None,
            block::LEAVES if super::cove::old_crown(world, [x, y, z]) => {
                let corners = crown_corners(world, &mut self.corners, [x, y, z], cell.face);
                super::cove::shoots(
                    &mut self.trees, &mut self.sprays, corners, hash(x, y * 6 + face as i32, z), block::LEAVES,
                    world.in_flower(x, z), self.far || self.bare,
                );
                return None;
            }
            // The end of a bough that grew past the trunk of another tree. What
            // somebody planted keeps the shape of a hedge.
            block::NEEDLES if !world.modifications.contains_key(&(x, y, z)) => {
                let corners = crown_corners(world, &mut self.corners, [x, y, z], cell.face);
                super::cove::shoots(&mut self.trees, &mut self.sprays, corners, hash(x, y * 6 + face as i32, z), block::NEEDLES, false, self.far || self.bare);
                return None;
            }
            block::LEAVES if !self.far && !self.bare && super::foliage::fine()
                && !world.modifications.contains_key(&(x, y, z)) => {
                let corners = crown_corners(world, &mut self.corners, [x, y, z], cell.face);
                super::foliage::remnant(&mut self.trees, &mut self.sprays, corners,
                    hash(x, y * 6 + face as i32, z), world.in_flower(x, z));
                return None;
            }
            block::LEAVES | block::NEEDLES => {
                crown(&mut self.trees, world, &mut self.corners, [x, y, z], cell);
                if !self.far && world.in_flower(x, z) {
                    let corners = crown_corners(world, &mut self.corners, [x, y, z], cell.face);
                    super::cove::blossoms(&mut self.trees, corners.map(|c| (c.0, c.1)), hash(x + face as i32, y, z));
                }
                return None;
            }
            block::WOOD_LOG => {
                // See `trunks`.
                let fine = !self.far && !self.bare && super::foliage::fine();
                if tree_column_for(world, x, y, z, fine).is_some() {
                    return None;
                }
            }
            block::CACTUS => {
                if let Some((base, tall)) = super::cactus::column(world, super::cactus::top(world, [x, y, z])) {
                    if face == 0 && y + 1 == base + tall {
                        let ground = (!self.ground.slopes([x, base - 1, z])).then(|| world.get_block(x, base - 1, z));
                        let from = self.trees.len();
                        super::cactus::cactus(&mut self.trees, [x, base, z], tall, ground);
                        if self.far {
                            super::distant::root(&mut self.trees[from..], x, z);
                        }
                    }
                    return None;
                }
            }
            block::GRAVEL if face == 0 && !self.far && world.get_block(x, y + 1, z) == block::AIR && super::rubble::seen(world, [x, y, z]) => {
                super::rubble::scatter(&mut self.detail, self.ground, [x, y, z]);
            }
            block::GRASS if face == 0 && !self.far && world.get_block(x, y + 1, z) == block::AIR => {
                if world.in_flower(x, z) {
                    let ground = self.ground;
                    super::flowers::meadow(&mut self.trees, [x, y + 1, z], &|cx, cz| ground.height(cx, y, cz));
                }
                let seed = hash(x, y, z);
                if seed % 100 < 52 {
                    meadow(&mut self.detail, self.ground, [x, y, z], seed);
                }
            }
            _ => {}
        }
        Some(cell)
    }
}

/// Corners of crowns that are known already. Several faces share each of them.
pub(super) struct Corners(Vec<Option<([i32; 3], Option<Corner>)>>);

/// Place and normal of a corner.
type Corner = ([f32; 3], [f32; 3]);

const KNOWN: usize = 1024;

impl Corners {
    pub fn new() -> Self {
        Self(alloc::vec![None; KNOWN])
    }

    fn at(&mut self, world: &World, at: [i32; 3], face: [f32; 3]) -> Corner {
        let own = &mut self.0[hash(at[0], at[1], at[2]) as usize % KNOWN];
        let found = match own {
            Some((of, corner)) if *of == at => *corner,
            _ => {
                let corner = corner(world, at);
                *own = Some((at, corner));
                corner
            }
        };
        found.unwrap_or((at.map(|c| c as f32), face))
    }
}

/// How much the two cells on each side of a corner count, along one axis.
const NEAR: [f32; 4] = [0.125, 0.375, 0.375, 0.125];
/// Share of leaves around a corner on the surface of a crown.
const SURFACE: f32 = 0.46;
/// Farthest way of a corner along one axis. Beyond the middle of a leaf the
/// crown would turn inside out.
const WAY: f32 = 0.44;

// Adjacent faces must choose identical positions. Leaves are blocks, a crown
// is the soft shape around them: every corner moves to where the leaves near
// it get half as dense. The way there is also the normal. Contact with other
// solids stays on the grid.
fn corner(world: &World, [x, y, z]: [i32; 3]) -> Option<Corner> {
    let mut inward = [0.0; 3];
    let (mut dense, mut needles, mut count, mut last) = (0.0, 0.0, 0, [0; 3]);
    for i in 0..64 {
        let d = [i & 3, i >> 2 & 3, i >> 4];
        let at = [x + d[0] as i32 - 2, y + d[1] as i32 - 2, z + d[2] as i32 - 2];
        let close = d.iter().all(|d| *d == 1 || *d == 2);
        let id = world.get_block(at[0], at[1], at[2]);
        if id == block::AIR {
            continue;
        }
        if !block::is_leaves(id) {
            if close {
                return None;
            }
            continue;
        }
        let weight = NEAR[d[0]] * NEAR[d[1]] * NEAR[d[2]];
        dense += weight;
        needles += if id == block::NEEDLES { weight } else { 0.0 };
        for (to, d) in inward.iter_mut().zip(d) {
            *to += weight * (d as f32 - 1.5);
        }
        if close {
            count += 1;
            last = at;
        }
    }
    let long = math::length(inward).max(1e-4);
    let to = inward.map(|v| v / long);
    let most = to.iter().fold(0.0, |m: f32, v| m.max(v.abs()));
    let sharp = count == 1 && inward[1] < 0.0 && tip(world, last);
    let way = ((SURFACE - dense) * 2.6).clamp(-0.3, WAY / most);
    // The top of a spruce runs into a point.
    let (off, loose) = if sharp { ([0, 1, 2].map(|j| (last[j] - [x, y, z][j]) as f32 * 0.92 + 0.46), 0.06) } else { (to.map(|v| v * way), 0.056) };
    let h = hash(x, y, z);
    let mut point = [0, 1, 2].map(|j| [x, y, z][j] as f32 + off[j] + (unit(h, j as u32 * 8) - 0.5) * loose);
    // Branches of a spruce hang at their ends, some longer than others.
    if !sharp {
        let end = (1.0 - to[1] * to[1]).max(0.0) * needles / dense.max(1e-4);
        let reach = (unit(h, 24) - 0.35) * 0.23 * end;
        point = [point[0] - to[0] * reach, point[1] - 0.38 * end, point[2] - to[2] * reach];
    }
    Some((point, to.map(|v| -v)))
}

/// The last needles at the top of a tree, with nothing around them.
fn tip(world: &World, [x, y, z]: [i32; 3]) -> bool {
    world.get_block(x, y, z) == block::NEEDLES
        && [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().all(|(dx, dz)| world.get_block(x + dx, y, z + dz) == block::AIR)
}

// Negative U selects explicit UVs in the block shader. One tile per curved
// patch avoids sliding and stretching when a normal crosses the main axis.
fn crown(out: &mut Vec<f32>, world: &World, known: &mut Corners, block_pos: [i32; 3], cell: MaskCell) {
    // The picture of its top would end at the edge of every block.
    let (u0, v0, u1, v1) = textures::block_uv(cell.block_id);
    let corners = crown_corners(world, known, block_pos, cell.face);
    let uv = [(-u0, v1), (-u1, v1), (-u1, v0), (-u0, v0)];
    for i in [0, 1, 2, 0, 2, 3] {
        let (p, normal, light) = corners[i];
        push_vertex(
            out,
            p,
            uv[i],
            light,
            normal,
            block::translucency(cell.block_id),
        );
    }
}

/// Place, normal and light of the corners of a face of a crown,
/// counterclockwise from outside.
pub(super) fn crown_corners(world: &World, known: &mut Corners, block_pos: [i32; 3], face: usize) -> [([f32; 3], [f32; 3], f32); 4] {
    let n = FACE_NORMALS[face];
    let (u, v) = if n[1] != 0.0 {
        ([1.0, 0.0, 0.0], [0.0, 0.0, -n[1]])
    } else {
        ([n[2], 0.0, -n[0]], [0.0, 1.0, 0.0])
    };
    [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(a, b)| {
        let lattice =
            [0, 1, 2].map(|i| block_pos[i] + ((1.0 + n[i] + a * u[i] + b * v[i]) * 0.5) as i32);
        let (p, normal) = known.at(world, lattice, n);
        let h = hash(lattice[0], lattice[1], lattice[2]);
        // Light from the sky falls on top, hollows and the underside are dark.
        let color = 0.84 + normal[1] * 0.24 + (unit(h, 24) - 0.5) * 0.15 + unit(h, 9) * 0.08;
        (p, normal, color)
    })
}

/// More wood in a column is a pillar.
const TALLEST: i32 = 16;

// Only replace free-standing columns rooted in grass with a leafy crown.
// Built structures, harvested trees and horizontal logs retain their faces.
pub(super) fn tree_column(world: &World, x: i32, y: i32, z: i32) -> Option<(i32, i32)> {
    tree_column_for(world, x, y, z, false)
}

/// Use the same decision when omitting log faces and when building the bole.
/// Only the detailed model can show two naturally grown trees side by side.
pub(super) fn tree_column_for(world: &World, x: i32, y: i32, z: i32, fine: bool) -> Option<(i32, i32)> {
    let (base, top, neighbour) = column(world, x, y, z, fine)?;
    if let Some([nx, ny, nz]) = neighbour {
        // Check the whole second column once. A third adjoining log column
        // on either side would make a wall, even at a different height.
        let (foot, cap, _) = column(world, nx, ny, nz, true)?;
        if top - base < 3 || cap - foot < 3 {
            return None;
        }
    }
    Some((base, top))
}

fn column(world: &World, x: i32, y: i32, z: i32, fine: bool) -> Option<(i32, i32, Option<[i32; 3]>)> {
    let mut base = y;
    while y - base < TALLEST && world.get_block(x, base - 1, z) == block::WOOD_LOG {
        base -= 1;
    }
    if !crate::relief::grown(world.get_block(x, base - 1, z)) {
        return None;
    }
    let mut neighbour = None;
    let mut top = base;
    while top - base < TALLEST && world.get_block(x, top, z) == block::WOOD_LOG {
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            // On a slope the ground stands beside its foot.
            let beside = world.get_block(x + dx, top, z + dz);
            if fine && beside == block::WOOD_LOG {
                let [nx, last, nz] = *neighbour.get_or_insert([x + dx, top, z + dz]);
                if nx != x + dx || nz != z + dz || top > last + 1 {
                    return None;
                }
                neighbour = Some([nx, top, nz]);
                continue;
            }
            if !(beside == block::AIR || block::is_leaves(beside) || crate::relief::grown(beside) || block::is_flower(beside) || block::item(beside) == block::NEST) {
                return None;
            }
        }
        top += 1;
    }
    if top == base || world.get_block(x, top, z) == block::AIR || !block::is_leaves(world.get_block(x, top, z)) {
        return None;
    }
    // Include the cap: placing leaves on a built post does not grow a tree.
    if fine && !world.modifications.is_empty() && (base..=top).any(|h| world.modifications.contains_key(&(x, h, z))) {
        return None;
    }
    Some((base, top, neighbour))
}

pub(super) fn limb(out: &mut Vec<f32>, start: [f32; 3], end: [f32; 3], r0: f32, r1: f32) {
    limb_of(out, start, end, r0, r1, 8, block::WOOD_LOG)
}

/// A limb with four or eight sides.
fn limb_of(out: &mut Vec<f32>, start: [f32; 3], end: [f32; 3], r0: f32, r1: f32, sides: usize, bark: block::Id) {
    let (u0, v0, u1, v1) = textures::block_uv(bark);
    let wraps = if r0 > 0.28 { 4 } else { 8 };
    let step = 8 / sides;
    for i in 0..sides {
        for (next, upper) in [
            (0, false),
            (0, true),
            (1, true),
            (0, false),
            (1, true),
            (1, false),
        ] {
            let [x, z] = RING[(i + next) * step % 8];
            let (origin, r, v) = if upper {
                (end, r1, v0)
            } else {
                (start, r0, v1)
            };
            let p = [origin[0] + x * r, origin[1], origin[2] + z * r];
            let u = u0 + (u1 - u0) * ((i % wraps + next) as f32 / wraps as f32);
            push_vertex(out, p, (-u, v), 0.98, [x, 0.0, z], 0.0);
        }
    }
}

/// Open crowns expose the ends of the stem and the upper limbs. Use the
/// same ring as the bark, with the winding facing up. Internal joints stay open.
fn cap(out: &mut Vec<f32>, [x, y, z]: [f32; 3], radius: f32, sides: usize) {
    let (u, v, s, t) = textures::block_uv(block::WOOD_LOG);
    let step = RING.len() / sides;
    for i in 1..sides - 1 {
        for j in [0, i + 1, i] {
            let [dx, dz] = RING[j * step];
            let uv = (-(u + (dx + 1.) * 0.5 * (s - u)), v + (dz + 1.) * 0.5 * (t - v));
            push_vertex(out, [x + dx * radius, y, z + dz * radius], uv, 0.98, [0., 1., 0.], 0.);
        }
    }
}

fn trunk(out: &mut Vec<f32>, [x, base, z]: [i32; 3], top: i32, spruce: bool, ground: Option<block::Id>, far: bool) {
    let seed = hash(x, base, z);
    let bark = if far && spruce && super::foliage::fine() && !super::foliage::bare() { textures::PINE_BARK } else { block::WOOD_LOG };
    let cx = x as f32 + 0.5;
    let cz = z as f32 + 0.5;
    let height = (top - base) as f32;
    let stem = |y: i32| {
        let scale = (y - base) as f32 / height;
        let center = [
            cx + (unit(seed, 0) - 0.5) * 0.33 * scale,
            y as f32,
            cz + (unit(seed, 8) - 0.5) * 0.33 * scale,
        ];
        // A young tree is slim.
        let age = (0.3 + 0.14 * height).min(1.0);
        let radius = age * match (spruce, y == base) {
            // It ends in a point, between boughs that do not hide it.
            (true, true) => 0.4,
            (true, false) => 0.31 - 0.27 * scale,
            (false, true) => 0.49,
            (false, false) => 0.39 - 0.18 * scale,
        };
        (center, radius)
    };
    let (end, radius) = stem(top);
    cap(out, end, radius, if far { 4 } else { 8 });
    if far {
        // One piece down into the slope, its branches hide in the crown.
        let ((a, r0), (b, r1)) = (stem(base), stem(top));
        return limb_of(out, [a[0], a[1] - 2.0, a[2]], b, r0, r1, 4, bark);
    }
    for y in base..top {
        let (a, r0) = stem(y);
        let (b, r1) = stem(y + 1);
        limb_of(out, a, b, r0, r1, 8, bark);
    }
    for i in 0..if height < 4.0 || spruce { 0 } else { 3 } {
        let [dx, dz] = RING[((seed as usize & 7) + i * 3) % 8];
        let (a, _) = stem(top - 3);
        let b = [cx + dx * 1.35, top as f32 - 1.28, cz + dz * 1.35];
        limb(out, a, b, 0.19, 0.075);
        cap(out, b, 0.075, 8);
    }
    let Some(ground) = ground else {
        // Roots reach down the slope.
        let (foot, wide) = stem(base);
        limb_of(out, [foot[0], foot[1] - 2.0, foot[2]], foot, wide * 1.25, wide, 8, bark);
        return;
    };
    floor(out, [x, base, z], ground);
}

/// Close the ground that the square block of a stem had hidden.
pub(super) fn floor(out: &mut Vec<f32>, [x, y, z]: [i32; 3], ground: block::Id) {
    let (u0, v0, u1, v1) = textures::block_uv(ground);
    for (a, b) in [(0, 0), (1, 1), (1, 0), (0, 0), (0, 1), (1, 1)] {
        let p = [(x + a) as f32, y as f32, (z + b) as f32];
        let uv = (if a == 0 { u0 } else { u1 }, if b == 0 { v0 } else { v1 });
        push_vertex(out, p, uv, 0.86, [0.0, 1.0, 0.0], 0.0);
    }
}

/// A tuft of slim blades that grow up and bend outwards.
fn meadow(out: &mut Vec<f32>, ground: &super::ground::Ground, [x, y, z]: [i32; 3], seed: u32) {
    let cx = x as f32 + 0.24 + unit(seed, 0) * 0.52;
    let cz = z as f32 + 0.24 + unit(seed, 8) * 0.52;
    let base = ground.height(cx, y, cz) - 0.01;
    let tall = seed % 5 == 0;
    let height = if tall { 0.34 + unit(seed, 16) * 0.3 } else { 0.13 + unit(seed, 16) * 0.16 };
    let (u0, v0, u1, v1) = textures::block_uv(block::GRASS);
    for i in 0..if tall { 17 } else { 6 } {
        let own = hash(seed as i32, i, 3);
        let [dx, dz] = {
            let [a, b] = RING[((i * 3 + (seed & 7) as i32) % 8) as usize];
            let [c, d] = RING[((i * 3 + 1 + (seed & 7) as i32) % 8) as usize];
            let k = unit(own, 0) * 0.9;
            [a + (c - a) * k, b + (d - b) * k]
        };
        let h = height * (0.55 + unit(own, 8) * 0.55);
        // The ones in the middle stand upright.
        let reach = (0.05 + unit(own, 16) * 0.55) * h.max(0.16);
        let start = 0.015 + unit(own, 4) * if tall { 0.13 } else { 0.05 };
        let wide = if tall { 0.018 } else { 0.019 };
        // One colour out of the meadow for each blade.
        let (u, v) = (u0 + (u1 - u0) * (0.1 + 0.75 * unit(own, 12)), v0 + (v1 - v0) * (0.1 + 0.7 * unit(own, 20)));
        let (du, dv) = ((u1 - u0) * 0.03, (v1 - v0) * 0.12);
        let normal = [-dx * 0.32, 1.0, -dz * 0.32];
        let at = |out: &mut Vec<f32>, far: f32, up: f32, side: f32, light: f32| {
            let p = [cx + dx * far + dz * side, base + up, cz + dz * far - dx * side];
            push_vertex(out, p, (-(u + du * (0.5 + 0.5 * side / wide)), v + dv * (1.0 - up / h)), light, normal, 0.35);
        };
        if !tall {
            for (far, up, side, light) in [(start, 0.0, wide, 0.5), (start, 0.0, -wide, 0.5), (start + reach, h, 0.0, 1.2)] {
                at(out, far, up, side, light);
            }
            continue;
        }
        let (bend, waist) = ((start + reach * 0.32, h * 0.6), wide * 0.8);
        for (far, up, side, light) in [
            (start, 0.0, wide, 0.5), (start, 0.0, -wide, 0.5), (bend.0, bend.1, -waist, 0.95),
            (start, 0.0, wide, 0.5), (bend.0, bend.1, -waist, 0.95), (bend.0, bend.1, waist, 0.95),
            (bend.0, bend.1, waist, 0.95), (bend.0, bend.1, -waist, 0.95), (start + reach, h, 0.0, 1.2),
        ] {
            at(out, far, up, side, light);
        }
    }
}
