//! Turns a chunk of the world into triangles: which faces are seen, how the
//! land slopes, and the light in every corner. The modules below draw what is not
//! a cube. No OpenGL; `render` uploads the result.

extern crate alloc;

use alloc::vec::Vec;

use crate::textures::{self, Face};
use crate::world::World;
use crate::{block, surface};

#[path = "mesh/airlane.rs"]
pub mod airlane;
#[path = "mesh/facade.rs"]
mod facade;
#[path = "mesh/shop.rs"]
mod shop;
#[path = "mesh/staircase.rs"]
mod staircase;
#[path = "mesh/ceiling.rs"]
mod ceiling;
#[path = "mesh/city_roofs.rs"]
mod city_roofs;
#[path = "mesh/lift_gate.rs"]
mod lift_gate;
#[path = "mesh/streetlight.rs"]
mod streetlight;
#[path = "mesh/distant.rs"]
pub mod distant;
#[path = "mesh/crops.rs"]
mod crops;
#[path = "mesh/apiary.rs"]
mod apiary;
#[path = "mesh/castle.rs"]
mod castle;
#[path = "mesh/study.rs"]
pub mod study;
#[path = "mesh/hall.rs"]
pub mod hall;
#[path = "mesh/knight.rs"]
mod knight;
#[path = "mesh/vault.rs"]
mod vault;
#[path = "mesh/letters.rs"]
mod letters;
#[path = "mesh/cove.rs"]
mod cove;
#[path = "mesh/sunflower.rs"]
pub mod sunflower;
#[path = "mesh/flowers.rs"]
mod flowers;
#[path = "mesh/duct.rs"]
pub mod duct;
#[path = "mesh/devices.rs"]
mod devices;
pub use devices::{beam, rope};
#[path = "mesh/gantry.rs"]
mod gantry;
#[path = "mesh/furniture.rs"]
pub mod furniture;
#[path = "mesh/shed.rs"]
mod shed;
#[path = "mesh/boiler.rs"]
mod boiler;
#[path = "mesh/reactor.rs"]
mod reactor;
#[path = "mesh/ring.rs"]
mod ring;
#[path = "mesh/machines.rs"]
pub mod machines;
#[path = "mesh/rigging.rs"]
pub mod rigging;
#[path = "mesh/cactus.rs"]
mod cactus;
#[path = "mesh/flood.rs"]
mod flood;
#[path = "mesh/rain.rs"]
pub mod rain;
#[path = "mesh/masonry.rs"]
mod masonry;
#[path = "mesh/portal.rs"]
mod portal;
#[path = "mesh/tunnel.rs"]
mod tunnel;
#[path = "mesh/shingles.rs"]
pub mod shingles;
#[path = "mesh/roofs.rs"]
mod roofs;
#[path = "mesh/sunny.rs"]
pub mod sunny;
#[path = "mesh/ground.rs"]
pub mod ground;
#[path = "mesh/cells.rs"]
mod cells;
#[path = "mesh/caves.rs"]
pub mod caves;
#[path = "mesh/foliage.rs"]
pub mod foliage;
#[path = "mesh/turf.rs"]
pub mod turf;
#[path = "mesh/vegetation.rs"]
mod vegetation;
#[path = "mesh/shelter.rs"]
pub mod shelter;
#[path = "mesh/skylight.rs"]
pub mod skylight;
#[path = "mesh/viaduct.rs"]
mod viaduct;
#[path = "mesh/rubble.rs"]
mod rubble;
#[path = "mesh/bole.rs"]
mod bole;
#[path = "mesh/crowns.rs"]
mod crowns;
#[path = "mesh/limbs.rs"]
mod limbs;
#[path = "mesh/oak.rs"]
mod oak;
#[path = "mesh/spruce.rs"]
mod spruce;
#[path = "mesh/rock.rs"]
mod rock;
#[path = "mesh/torch.rs"]
pub mod torch;
#[path = "mesh/firelight.rs"]
pub mod firelight;
#[path = "mesh/damp.rs"]
pub mod damp;
#[path = "mesh/sunlight.rs"]
pub mod sunlight;
#[path = "mesh/visibility.rs"]
mod visibility;
pub use visibility::{in_view, Kind, Ranges};

pub const FLOATS_PER_VERTEX: usize = 10;

const CHUNK_X: usize = 16;
const CHUNK_Y: usize = 256;
const CHUNK_Z: usize = 16;

const FACE_DIRS: [(i32, i32, i32); 6] = [
    (0, 1, 0),
    (0, -1, 0),
    (1, 0, 0),
    (-1, 0, 0),
    (0, 0, 1),
    (0, 0, -1),
];

const FACE_NORMALS: [[f32; 3]; 6] = [
    [0.0, 1.0, 0.0],
    [0.0, -1.0, 0.0],
    [1.0, 0.0, 0.0],
    [-1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0],
    [0.0, 0.0, -1.0],
];

// Kept as a light occlusion / artistic floor, not as the main sun term.
const FACE_LIGHT: [f32; 6] = [1.0, 0.65, 0.95, 0.95, 0.92, 0.92];

#[derive(Clone, Copy, PartialEq, Eq)]
struct MaskCell {
    block_id: block::Id,
    tex_id: block::Id,
    face: usize,
    /// Depth of the water at the corners x + 2 z, in parts of a block.
    water_depth: [u8; 4],
    /// Never becomes one face with others: waves need corners.
    single: bool,
    /// Corners of a water surface that touch the land, one bit each.
    shore: u8,
    /// Number of natural banks at each corner, two bits per corner.
    bank: u8,
    /// Under a roof or in a cave neither rain nor the sky reach it.
    shelter: shelter::Shelter,
    /// Its light is told by `skylight` once everything is drawn.
    exact: bool,
}

impl MaskCell {
    fn sky(&self) -> f32 {
        if self.exact { 1.0 } else { self.shelter.light() }
    }
}

#[allow(dead_code)] // Tests look at the parts.
pub struct ChunkMesh {
    pub rooms: Option<bool>,
    /// Light below ground, for what moves there. `None` in open land.
    pub sky: Option<skylight::Sky>,
    pub ranges: Ranges,
    /// Flames of the torches in this chunk.
    pub torches: Vec<[f32; 3]>,
    pub vertices: Vec<f32>,
    /// Voxel materials and empty-space skips above sea level.
    pub surface: Option<surface::Tile>,
    pub vertex_count: u32,
    pub solid_vertex_count: u32,
    pub detail_vertex_count: u32,
    pub water_vertex_count: u32,
}

pub fn build_chunk_mesh(world: &World, cx: i32, cz: i32) -> ChunkMesh {
    chunk_mesh(world, cx, cz, foliage::bare())
}

/// The same with or without cutout shoots, see `foliage::without_shoots`.
pub fn chunk_mesh(world: &World, cx: i32, cz: i32, bare: bool) -> ChunkMesh {
    street(world, cx, cz, bare, false)
}

/// Resolve rooms in all neighbouring chunks before reaching their entrances.
pub fn within_reach((px, pz): (i32, i32), (x, z): (i32, i32)) -> bool {
    (x - px).abs().max((z - pz).abs()) <= 1
}

pub fn viewed(world: &World, cx: i32, cz: i32, rooms: bool) -> ChunkMesh {
    street(world, cx, cz, foliage::bare(), rooms)
}

fn street(world: &World, cx: i32, cz: i32, bare: bool, rooms: bool) -> ChunkMesh {
    build(world, cx, cz, &ground::Ground::new(world, cx, cz).unblended(bare).shaded(world), false, bare, rooms)
}

/// `far` leaves out grown ground and everything too small to be seen from
/// afar, see `distant`.
fn build(world: &World, cx: i32, cz: i32, ground: &ground::Ground, far: bool, bare: bool, rooms: bool) -> ChunkMesh {
    let surface = world.chunks.get(&(cx, cz)).filter(|_| !far).and_then(surface::build);
    let mut ranges = Ranges::default();
    let mut layers: [Vec<f32>; CHUNK_Y / 16] = Default::default();
    let mut water_vertices = Vec::with_capacity(8 * 1024);
    let mut glass: Vec<f32> = Vec::new();
    let mut torches = Vec::new();
    let mut plants = vegetation::Plants::new(world, cx, cz, ground, far, bare);
    let near = rooms && !far;
    plants.close = near;
    let mut vertex_count: u32 = 0;
    let mut water_vertex_count: u32 = 0;
    let mut mask_a: Vec<Option<MaskCell>> = Vec::new();
    let mut mask_b: Vec<Option<MaskCell>> = Vec::new();
    let mut used_a: Vec<bool> = Vec::new();
    let mut used_b: Vec<bool> = Vec::new();

    let base_x = cx * CHUNK_X as i32;
    let base_z = cz * CHUNK_Z as i32;
    let max_y = world
        .chunks
        .get(&(cx, cz))
        .map_or(0, |c| c.max_y + 1)
        .min(CHUNK_Y);

    if max_y == 0 {
        return ChunkMesh {
            rooms: None,
            sky: None,
            vertices: Vec::new(),
            ranges,
            torches: Vec::new(),
            surface,
            vertex_count,
            solid_vertex_count: vertex_count,
            detail_vertex_count: 0,
            water_vertex_count,
        };
    }

    let mut cells = cells::Cells::new(world, cx, cz, max_y);
    let mut fronts = Vec::new();
    let stairs = !far && staircase::build(world, cx, cz, rooms, &mut cells, &mut plants.trees);
    let gates = !far && lift_gate::build(world, cx, cz, rooms, &mut fronts);
    if !far && rooms {
        ceiling::build(world, &mut cells, cx, cz, &mut fronts);
    }
    let rooms = (if cells.windows {
        facade::build(&mut cells, [base_x, base_z], max_y as i32, rooms, far, &mut fronts, &mut glass)
    } else { None }).or((stairs || gates).then_some(rooms));
    city_roofs::build(world, cx, cz, far, &mut plants.trees);
    streetlight::build(world, &mut cells, [base_x, base_z], max_y as i32, ground, far, &mut fronts);
    if !far {
        shop::build(world, cx, cz, &mut plants.trees);
    }
    let slopes = if far { Vec::new() } else { shingles::find(world, cx, cz) };
    slopes.iter().for_each(|([x, z], p)| cells.hide(*x, p.y, *z));
    let arches = viaduct::find(world, cx, cz, &mut cells);
    let rock = if far { None } else { rock::Rock::new(world, &cells, cx, cz, max_y) };
    let fire = if firelight::wanted() && !far { firelight::Firelight::new(world, cx, cz) } else { None };
    let worn = |x: i32, y: i32, z: i32, cell: MaskCell| {
        let apart = rock.as_ref().is_some_and(|r| r.bent([x, y, z], cell.face)) || fire.as_ref().is_some_and(|f| f.shines([x, y, z], cell.face));
        MaskCell { single: cell.single || apart, ..cell }
    };
    // Cells up to here belong to the ground, which is drawn apart.
    let mut own = [0; CHUNK_X * CHUNK_Z];
    let mut low = 0;
    if far {
        own = core::array::from_fn(|i| world.natural(base_x + (i % CHUNK_X) as i32, base_z + (i / CHUNK_X) as i32));
        low = own.iter().map(|y| *y as usize).min().unwrap_or(0);
    }

    // Top / bottom faces: scan X/Z for each Y layer.
    for y in low..max_y {
        let wy = y as i32;
        let mask_len = CHUNK_X * CHUNK_Z;
        prepare_mask(&mut mask_a, &mut used_a, mask_len);
        prepare_mask(&mut mask_b, &mut used_b, mask_len);

        for z in 0..CHUNK_Z {
            for x in 0..CHUNK_X {
                let wx = base_x + x as i32;
                let wz = base_z + z as i32;
                let idx = z * CHUNK_X + x;
                if wy <= own[idx] && far {
                    continue;
                }
                mask_a[idx] = cells.may_show(wx, wy, wz, 0).then(|| plants.scan(world, wx, wy, wz, 0)).flatten().filter(|cell| !ground.take(world, &mut layers[wy as usize / 16], [wx, wy, wz], *cell)).map(|cell| worn(wx, wy, wz, cell));
                torches.extend(firelight::flame(world, cells.get(wx, wy, wz), [wx, wy, wz]));
                mask_b[idx] = cells.may_show(wx, wy, wz, 1).then(|| plants.scan(world, wx, wy, wz, 1)).flatten().filter(|cell| !ground.take(world, &mut layers[wy as usize / 16], [wx, wy, wz], *cell)).map(|cell| worn(wx, wy, wz, cell));
            }
        }

        greedy_mask(
            CHUNK_X,
            CHUNK_Z,
            &mask_a[..mask_len],
            &mut used_a[..mask_len],
            |x, z, w, h, cell| {
                let (out, count) = output_for_cell(
                    cell,
                    &mut layers[wy as usize / 16],
                    &mut vertex_count,
                    &mut water_vertices,
                    &mut water_vertex_count,
                    &mut glass,
                );
                emit_top_quad(
                    out,
                    count,
                    base_x + x as i32,
                    wy,
                    base_z + z as i32,
                    w,
                    h,
                    cell,
                );
            },
        );
        greedy_mask(
            CHUNK_X,
            CHUNK_Z,
            &mask_b[..mask_len],
            &mut used_b[..mask_len],
            |x, z, w, h, cell| {
                let (out, count) = output_for_cell(
                    cell,
                    &mut layers[wy as usize / 16],
                    &mut vertex_count,
                    &mut water_vertices,
                    &mut water_vertex_count,
                    &mut glass,
                );
                emit_bottom_quad(
                    out,
                    count,
                    base_x + x as i32,
                    wy,
                    base_z + z as i32,
                    w,
                    h,
                    cell,
                );
            },
        );
    }

    // East / west faces: scan Z/Y for each X slice.
    for x in 0..CHUNK_X {
        let wx = base_x + x as i32;
        let mask_len = CHUNK_Z * max_y;
        prepare_mask(&mut mask_a, &mut used_a, mask_len);
        prepare_mask(&mut mask_b, &mut used_b, mask_len);

        for y in low..max_y {
            let wy = y as i32;
            for z in 0..CHUNK_Z {
                let wz = base_z + z as i32;
                let idx = y * CHUNK_Z + z;
                if wy <= own[z * CHUNK_X + x] && far {
                    continue;
                }
                mask_a[idx] = cells.may_show(wx, wy, wz, 2).then(|| plants.scan(world, wx, wy, wz, 2)).flatten().map(|cell| shingles::clad(world, &slopes, [wx, wy, wz], cell)).filter(|cell| !ground.take(world, &mut layers[wy as usize / 16], [wx, wy, wz], *cell)).map(|cell| worn(wx, wy, wz, cell));
                mask_b[idx] = cells.may_show(wx, wy, wz, 3).then(|| plants.scan(world, wx, wy, wz, 3)).flatten().map(|cell| shingles::clad(world, &slopes, [wx, wy, wz], cell)).filter(|cell| !ground.take(world, &mut layers[wy as usize / 16], [wx, wy, wz], *cell)).map(|cell| worn(wx, wy, wz, cell));
            }
        }

        greedy_mask(
            CHUNK_Z,
            max_y,
            &mask_a[..mask_len],
            &mut used_a[..mask_len],
            |z, y, d, h, cell| {
                let (out, count) = output_for_cell(
                    cell,
                    &mut layers[(y + h - 1) / 16],
                    &mut vertex_count,
                    &mut water_vertices,
                    &mut water_vertex_count,
                    &mut glass,
                );
                emit_east_quad(out, count, wx, y as i32, base_z + z as i32, d, h, cell);
            },
        );
        greedy_mask(
            CHUNK_Z,
            max_y,
            &mask_b[..mask_len],
            &mut used_b[..mask_len],
            |z, y, d, h, cell| {
                let (out, count) = output_for_cell(
                    cell,
                    &mut layers[(y + h - 1) / 16],
                    &mut vertex_count,
                    &mut water_vertices,
                    &mut water_vertex_count,
                    &mut glass,
                );
                emit_west_quad(out, count, wx, y as i32, base_z + z as i32, d, h, cell);
            },
        );
    }

    // South / north faces: scan X/Y for each Z slice.
    for z in 0..CHUNK_Z {
        let wz = base_z + z as i32;
        let mask_len = CHUNK_X * max_y;
        prepare_mask(&mut mask_a, &mut used_a, mask_len);
        prepare_mask(&mut mask_b, &mut used_b, mask_len);

        for y in low..max_y {
            let wy = y as i32;
            for x in 0..CHUNK_X {
                let wx = base_x + x as i32;
                let idx = y * CHUNK_X + x;
                if wy <= own[z * CHUNK_X + x] && far {
                    continue;
                }
                mask_a[idx] = cells.may_show(wx, wy, wz, 4).then(|| plants.scan(world, wx, wy, wz, 4)).flatten().map(|cell| shingles::clad(world, &slopes, [wx, wy, wz], cell)).filter(|cell| !ground.take(world, &mut layers[wy as usize / 16], [wx, wy, wz], *cell)).map(|cell| worn(wx, wy, wz, cell));
                mask_b[idx] = cells.may_show(wx, wy, wz, 5).then(|| plants.scan(world, wx, wy, wz, 5)).flatten().map(|cell| shingles::clad(world, &slopes, [wx, wy, wz], cell)).filter(|cell| !ground.take(world, &mut layers[wy as usize / 16], [wx, wy, wz], *cell)).map(|cell| worn(wx, wy, wz, cell));
            }
        }

        greedy_mask(
            CHUNK_X,
            max_y,
            &mask_a[..mask_len],
            &mut used_a[..mask_len],
            |x, y, w, h, cell| {
                let (out, count) = output_for_cell(
                    cell,
                    &mut layers[(y + h - 1) / 16],
                    &mut vertex_count,
                    &mut water_vertices,
                    &mut water_vertex_count,
                    &mut glass,
                );
                emit_south_quad(out, count, base_x + x as i32, y as i32, wz, w, h, cell);
            },
        );
        greedy_mask(
            CHUNK_X,
            max_y,
            &mask_b[..mask_len],
            &mut used_b[..mask_len],
            |x, y, w, h, cell| {
                let (out, count) = output_for_cell(
                    cell,
                    &mut layers[(y + h - 1) / 16],
                    &mut vertex_count,
                    &mut water_vertices,
                    &mut water_vertex_count,
                    &mut glass,
                );
                emit_north_quad(out, count, base_x + x as i32, y as i32, wz, w, h, cell);
            },
        );
    }

    plants.trunks(world, cx, cz);
    ground.feet(world, &mut plants.trees);
    tunnel::build(world, cx, cz, far, &mut plants.trees);
    viaduct::build(&arches, far, &mut plants.trees);
    if !far {
        viaduct::beds(world, cx, cz, &mut plants.trees);
    }
    castle::build(world, cx, cz, far, &mut plants.trees);
    // Only solid branches and leaf clusters enter the opaque ray and
    // shadow meshes. Distant regions are rasterized exclusively.
    let mut sprays = plants.sprays;
    let (mut crowns, mut hulls) = (Vec::new(), Vec::new());
    let wood = if far { &mut crowns } else { &mut plants.trees };
    spruce::build(wood, &mut sprays, world, cx, cz, far, bare);
    oak::build(wood, &mut sprays, world, cx, cz, far, bare);
    if far {
        spruce::hulls(&mut hulls, world, cx, cz);
        oak::hulls(&mut hulls, world, cx, cz);
    }
    flood::build(world, cx, cz, ground, far, &mut water_vertices);
    if !far {
        shingles::build(world, &slopes, &mut layers);
        roofs::build(world, cx, cz, &mut layers);
        caves::darken(plants.sky.as_ref(), &mut water_vertices);
        ground.below_trees(world, &mut plants.trees);
        ground.ends(world, &mut plants.trees);
        for part in layers.iter_mut().chain(&mut plants.devices).chain([&mut plants.trees, &mut plants.detail]) {
            shelter::cover(world, &plants.roofs, plants.sky.as_ref(), part);
        }
        if let Some(rock) = &rock {
            layers.iter_mut().for_each(|part| rock.wear(part));
            rock.carry(&mut water_vertices);
        }
        if let Some(waters) = &plants.waters {
            layers.iter_mut().chain(&mut plants.devices).chain([&mut plants.trees]).for_each(|part| waters.mark(part));
        }
    }
    if let Some(fire) = &fire {
        layers.iter_mut().chain(&mut plants.devices).chain([&mut plants.trees, &mut plants.detail]).for_each(|part| fire.mark(part));
    }
    plants.trees.append(&mut fronts);
    let detail_vertex_count = (plants.detail.len() / FLOATS_PER_VERTEX) as u32;
    let mut vertices = Vec::with_capacity(
        vertex_count as usize * FLOATS_PER_VERTEX
            + plants.devices.iter().map(Vec::len).sum::<usize>()
            + plants.trees.len() + crowns.len() + hulls.len()
            + sprays.main.len() + sprays.close.len()
            + plants.detail.len()
            + glass.len()
            + water_vertices.len(),
    );
    for (devices, layer) in plants.devices.iter_mut().zip(&mut layers) {
        ranges.append(&mut vertices, devices, Kind::Terrain);
        ranges.append(&mut vertices, layer, Kind::Terrain);
    }
    ranges.append(&mut vertices, &mut plants.trees, Kind::Terrain);
    ranges.append(&mut vertices, &mut plants.detail, Kind::Grass);
    ranges.append(&mut vertices, &mut crowns, Kind::Crowns);
    ranges.append(&mut vertices, &mut hulls, Kind::Hulls);
    for (part, kind) in [(&mut sprays.main, Kind::Sprays), (&mut sprays.close, Kind::Tips)] {
        if !part.is_empty() {
            sunlight::mark(world, cx, cz, part);
            ranges.append(&mut vertices, part, kind);
        }
    }
    vertex_count = (vertices.len() / FLOATS_PER_VERTEX) as u32;
    let solid_vertex_count = vertex_count;
    rims(&mut glass);
    shelter::dry(world, &mut glass);
    ranges.append(&mut vertices, &mut glass, Kind::Glass);
    vertex_count = (vertices.len() / FLOATS_PER_VERTEX) as u32;
    ranges.append(&mut vertices, &mut water_vertices, Kind::Water);
    let water_vertex_count = (vertices.len() / FLOATS_PER_VERTEX) as u32 - vertex_count;
    vertex_count += water_vertex_count;

    ChunkMesh {
        rooms: rooms.or((plants.crops && !far).then_some(near)),
        sky: plants.sky,
        ranges,
        torches,
        vertices,
        surface,
        vertex_count,
        solid_vertex_count,
        detail_vertex_count,
        water_vertex_count,
    }
}

/// Tell the shader of the glass where a pane ends: each point carries its
/// place from the middle of the pane and half of the size, in blocks.
fn rims(glass: &mut [f32]) {
    for pane in glass.chunks_exact_mut(6 * FLOATS_PER_VERTEX) {
        let normal = [pane[6], pane[7], pane[8]];
        let axes = if normal[0].abs() > 0.5 { [2, 1] } else if normal[1].abs() > 0.5 { [0, 2] } else { [0, 1] };
        for (k, axis) in axes.into_iter().enumerate() {
            let along = |i: usize| pane[i * FLOATS_PER_VERTEX + axis];
            let low = (0..6).map(along).fold(f32::MAX, f32::min);
            let high = (0..6).map(along).fold(f32::MIN, f32::max);
            for v in pane.chunks_exact_mut(FLOATS_PER_VERTEX) {
                v[3 + k] = v[axis] - (low + high) * 0.5;
                v[[5, 9][k]] = (high - low) * 0.5;
            }
        }
    }
}

/// The point in front of a lamp the light comes from. Its middle is inside
/// of the block and would leave the lamp dark on the outside.
fn lamp_glow(world: &World, x: i32, y: i32, z: i32) -> [f32; 3] {
    let free = [(0, -1, 0), (0, 1, 0), (1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1)]
        .into_iter()
        .find(|(dx, dy, dz)| block::is_transparent(world.get_block(x + dx, y + dy, z + dz)));
    let (dx, dy, dz) = free.unwrap_or((0, 0, 0));
    [x as f32 + 0.5 + dx as f32 * 0.7, y as f32 + 0.5 + dy as f32 * 0.7, z as f32 + 0.5 + dz as f32 * 0.7]
}

fn output_for_cell<'a>(
    cell: MaskCell,
    solid_vertices: &'a mut Vec<f32>,
    solid_count: &'a mut u32,
    water_vertices: &'a mut Vec<f32>,
    water_count: &'a mut u32,
    glass: &'a mut Vec<f32>,
) -> (&'a mut Vec<f32>, &'a mut u32) {
    if cell.block_id == block::WATER {
        (water_vertices, water_count)
    } else if block::is_glass(cell.block_id) {
        // Counted with the water, the exact numbers follow from the lengths.
        (glass, water_count)
    } else {
        (solid_vertices, solid_count)
    }
}

fn prepare_mask(mask: &mut Vec<Option<MaskCell>>, used: &mut Vec<bool>, len: usize) {
    if mask.len() < len {
        mask.resize(len, None);
    }
    for cell in mask.iter_mut().take(len) {
        *cell = None;
    }
    if used.len() < len {
        used.resize(len, false);
    }
}

/// Height of the surface of rivers and lakes, a little above the waves.
pub const SURFACE: f32 = crate::world::SEA_LEVEL as f32 + 1.02;

fn visible_face_cell(world: &World, wx: i32, wy: i32, wz: i32, face: usize) -> Option<MaskCell> {
    let id = world.seen(wx, wy, wz);
    if id == block::AIR {
        return None;
    }

    // A filled excavation keeps its water block while draining. Its surface
    // follows the stored fraction every frame, even between chunk rebuilds.
    if id == block::WATER && (face != 0 || world.rain.stored.contains_key(&[wx, wy, wz])) {
        return None;
    }

    let (dx, dy, dz) = FACE_DIRS[face];
    let neighbor = world.seen(wx + dx, wy + dy, wz + dz);
    // Land sinks around a trunk and leaves the side of its foot open, and a
    // crown that lies on a slope.
    let bared = || (id == block::WOOD_LOG && face >= 2 || block::is_leaves(id) && face != 0) && crate::relief::Column::of(world, wx + dx, wz + dz).cell() == Some(wy + dy);
    if !block::is_shaped(id) && (neighbor == id || !block::is_transparent(neighbor) && !bared() || block::is_glass(id) && block::is_glass(neighbor)) {
        return None;
    }

    let tex_face = match face {
        0 => Face::Top,
        1 => Face::Bottom,
        2 => Face::East,
        3 => Face::West,
        4 => Face::South,
        _ => Face::North,
    };

    let (shore, bank, beside) = if id == block::WATER { shore(world, wx, wy, wz) } else { (0, 0, false) };
    Some(MaskCell {
        block_id: id,
        tex_id: textures::face_block_id(id, tex_face),
        face,
        single: bank != 0 || (id == block::WATER && wy == crate::world::SEA_LEVEL && (world.sea.fine || beside)),
        water_depth: if id == block::WATER { depths(world, wx, wy, wz) } else { [0; 4] },
        shore,
        bank,
        shelter: shelter::Shelter::Open,
        exact: false,
    })
}

/// Beyond so many blocks the water is optically deep, those cells can still be
/// merged into a single quad.
const DEEP: i32 = 8;
/// Parts of a block in which the depth of the water is kept.
const DEPTH_PARTS: i32 = 12;

/// Depth of the water at the corners of a cell. Cells that share a corner find
/// the same value there, so its colour has no steps.
fn depths(world: &World, x: i32, y: i32, z: i32) -> [u8; 4] {
    let columns: [i32; 9] = core::array::from_fn(|i| {
        let (x, z) = (x + i as i32 % 3 - 1, z + i as i32 / 3 - 1);
        (0..DEEP).take_while(|down| world.seen(x, y - down, z) == block::WATER).count() as i32
    });
    core::array::from_fn(|corner| {
        let first = corner % 2 + corner / 2 * 3;
        // Walls do not count, a basin is as deep at its edge as in the middle.
        let wet = [0, 1, 3, 4].map(|i| columns[first + i]).into_iter().filter(|d| *d > 0);
        let (sum, n) = wet.fold((0, 0), |(sum, n), d| (sum + d, n + 1));
        (sum * DEPTH_PARTS / n.max(1)) as u8
    })
}

/// Foam, natural banks and whether this face borders anything but water.
/// Use the same four neighbours at each shared corner, even across chunks.
fn shore(world: &World, x: i32, y: i32, z: i32) -> (u8, u8, bool) {
    let at = |i: usize| (x + i as i32 % 3 - 1, y, z + i as i32 / 3 - 1);
    let ids: [_; 9] = core::array::from_fn(|i| {
        let (x, y, z) = at(i);
        world.seen(x, y, z)
    });
    if ids == [block::WATER; 9] {
        return (0, 0, false);
    }
    let land = ids.map(|id| block::is_solid(id) && !matches!(id, block::CONCRETE | block::BRICK | block::PUMP | block::CORE | block::CORE_ON | block::MELT) && !block::is_glass(id));
    // A ditch or a cave has no foam, but still has a shoreline.
    let foam = y >= world.natural(x, z) - 3 && !(land[3] && land[5] || land[1] && land[7]);
    // A placed stone is a wall even if the same material forms cliffs.
    let basin = y != crate::world::SEA_LEVEL;
    let grown: [bool; 9] = core::array::from_fn(|i| {
        basin && (crate::relief::grown(ids[i]) || rock::rock(ids[i])) && !world.modifications.contains_key(&at(i))
    });
    let (mut shore, mut bank) = (0, 0);
    for corner in 0..4 {
        let first = corner % 2 + corner / 2 * 3;
        let cells = [first, first + 1, first + 3, first + 4];
        if foam && cells.iter().any(|&i| land[i]) {
            shore |= 1 << corner;
        }
        // Sea-level water follows the smooth height of the ground instead.
        if basin {
            let count = cells.iter().filter(|&&i| grown[i]).count();
            bank |= (count as u8) << (corner * 2);
        }
    }
    (shore, bank, true)
}

fn greedy_mask<F>(
    width: usize,
    height: usize,
    mask: &[Option<MaskCell>],
    used: &mut [bool],
    mut emit: F,
) where
    F: FnMut(usize, usize, usize, usize, MaskCell),
{
    for flag in used.iter_mut().take(width * height) {
        *flag = false;
    }

    for y in 0..height {
        for x in 0..width {
            let idx = y * width + x;
            let Some(cell) = mask[idx] else { continue };
            if used[idx] {
                continue;
            }
            if cell.single || cell.water_depth != [cell.water_depth[0]; 4] {
                used[idx] = true;
                emit(x, y, 1, 1, cell);
                continue;
            }

            let mut quad_w = 1usize;
            while x + quad_w < width {
                let next_idx = y * width + (x + quad_w);
                if used[next_idx] || mask[next_idx] != Some(cell) {
                    break;
                }
                quad_w += 1;
            }

            let mut quad_h = 1usize;
            'grow: while y + quad_h < height {
                for dx in 0..quad_w {
                    let next_idx = (y + quad_h) * width + (x + dx);
                    if used[next_idx] || mask[next_idx] != Some(cell) {
                        break 'grow;
                    }
                }
                quad_h += 1;
            }

            for dy in 0..quad_h {
                for dx in 0..quad_w {
                    used[(y + dy) * width + (x + dx)] = true;
                }
            }

            emit(x, y, quad_w, quad_h, cell);
        }
    }
}

pub fn push_vertex(
    vertices: &mut Vec<f32>,
    pos: [f32; 3],
    uv: (f32, f32),
    light: f32,
    normal: [f32; 3],
    translucency: f32,
) {
    vertices.push(pos[0]);
    vertices.push(pos[1]);
    vertices.push(pos[2]);
    vertices.push(uv.0);
    vertices.push(uv.1);
    vertices.push(light);
    vertices.push(normal[0]);
    vertices.push(normal[1]);
    vertices.push(normal[2]);
    vertices.push(translucency);
}

fn emit_quad(
    vertices: &mut Vec<f32>,
    vertex_count: &mut u32,
    positions: [[f32; 3]; 6],
    cell: MaskCell,
) {
    let (u0, mut v0, u1, mut v1) = textures::block_uv(cell.tex_id);
    if cell.face >= 2 {
        core::mem::swap(&mut v0, &mut v1);
    }
    let mut uvs = [(u0, v0), (u1, v1), (u1, v0), (u0, v0), (u0, v1), (u1, v1)];
    if cell.block_id == block::WATER {
        // Water has no picture. Its corners tell where the land is, and
        // whether it is a basin that rivers do not fill.
        let still = if positions[0][1] as i32 == crate::world::SEA_LEVEL + 1 { 0.0 } else { 2.0 };
        uvs = [0, 3, 1, 0, 2, 3].map(|corner| (f32::from(cell.shore >> corner & 1), still));
    }
    let light = if cell.block_id == block::LAMP_ON {
        2.5
    } else if cell.block_id == block::SLAG {
        2.0
    } else if cell.block_id == block::LAVA {
        2.8
    } else {
        FACE_LIGHT[cell.face] * cell.sky()
    };
    // The normal of a pane is longer the further its colour stands in the row,
    // the shader of the glass reads it from there.
    let tint = 1.0 + cell.block_id.saturating_sub(block::CONCRETE) as f32 * block::is_glass(cell.block_id) as u8 as f32;
    let normal = FACE_NORMALS[cell.face].map(|n| n * tint);
    let translucency = block::translucency(cell.block_id);

    for (i, corner) in [0, 3, 1, 0, 2, 3].into_iter().enumerate() {
        // The water pass reuses the scalar light slot for optical depth.
        let light = match cell.water_depth[corner] {
            0 => light,
            depth => f32::from(depth) / (DEEP * DEPTH_PARTS) as f32,
        };
        let mut normal = normal;
        if cell.bank != 0 {
            // Water uses only x and z for wave tilt. Keep some opacity even
            // in a stream one block wide, where every corner touches land.
            let banks = (cell.bank >> (corner * 2)) & 3;
            normal[1] += [0.0, 0.26, 0.58, 0.78][banks as usize];
        }
        push_vertex(vertices, positions[i], uvs[i], light, normal, translucency);
    }
    *vertex_count += 6;
}

fn emit_top_quad(
    vertices: &mut Vec<f32>,
    vertex_count: &mut u32,
    x: i32,
    y: i32,
    z: i32,
    w: usize,
    h: usize,
    cell: MaskCell,
) {
    let x0 = x as f32;
    let x1 = (x + w as i32) as f32;
    let yy = (y + 1) as f32;
    let z0 = z as f32;
    let z1 = (z + h as i32) as f32;
    emit_quad(
        vertices,
        vertex_count,
        [
            [x0, yy, z0],
            [x1, yy, z1],
            [x1, yy, z0],
            [x0, yy, z0],
            [x0, yy, z1],
            [x1, yy, z1],
        ],
        cell,
    );
}

fn emit_bottom_quad(
    vertices: &mut Vec<f32>,
    vertex_count: &mut u32,
    x: i32,
    y: i32,
    z: i32,
    w: usize,
    h: usize,
    cell: MaskCell,
) {
    let x0 = x as f32;
    let x1 = (x + w as i32) as f32;
    let yy = y as f32;
    let z0 = z as f32;
    let z1 = (z + h as i32) as f32;
    emit_quad(
        vertices,
        vertex_count,
        [
            [x0, yy, z1],
            [x1, yy, z0],
            [x1, yy, z1],
            [x0, yy, z1],
            [x0, yy, z0],
            [x1, yy, z0],
        ],
        cell,
    );
}

fn emit_east_quad(
    vertices: &mut Vec<f32>,
    vertex_count: &mut u32,
    x: i32,
    y: i32,
    z: i32,
    depth: usize,
    height: usize,
    cell: MaskCell,
) {
    let xx = (x + 1) as f32;
    let y0 = y as f32;
    let y1 = (y + height as i32) as f32;
    let z0 = z as f32;
    let z1 = (z + depth as i32) as f32;
    emit_quad(
        vertices,
        vertex_count,
        [
            [xx, y0, z0],
            [xx, y1, z1],
            [xx, y0, z1],
            [xx, y0, z0],
            [xx, y1, z0],
            [xx, y1, z1],
        ],
        cell,
    );
}

fn emit_west_quad(
    vertices: &mut Vec<f32>,
    vertex_count: &mut u32,
    x: i32,
    y: i32,
    z: i32,
    depth: usize,
    height: usize,
    cell: MaskCell,
) {
    let xx = x as f32;
    let y0 = y as f32;
    let y1 = (y + height as i32) as f32;
    let z0 = z as f32;
    let z1 = (z + depth as i32) as f32;
    emit_quad(
        vertices,
        vertex_count,
        [
            [xx, y0, z1],
            [xx, y1, z0],
            [xx, y0, z0],
            [xx, y0, z1],
            [xx, y1, z1],
            [xx, y1, z0],
        ],
        cell,
    );
}

fn emit_south_quad(
    vertices: &mut Vec<f32>,
    vertex_count: &mut u32,
    x: i32,
    y: i32,
    z: i32,
    width: usize,
    height: usize,
    cell: MaskCell,
) {
    let x0 = x as f32;
    let x1 = (x + width as i32) as f32;
    let y0 = y as f32;
    let y1 = (y + height as i32) as f32;
    let zz = (z + 1) as f32;
    emit_quad(
        vertices,
        vertex_count,
        [
            [x1, y0, zz],
            [x0, y1, zz],
            [x0, y0, zz],
            [x1, y0, zz],
            [x1, y1, zz],
            [x0, y1, zz],
        ],
        cell,
    );
}

fn emit_north_quad(
    vertices: &mut Vec<f32>,
    vertex_count: &mut u32,
    x: i32,
    y: i32,
    z: i32,
    width: usize,
    height: usize,
    cell: MaskCell,
) {
    let x0 = x as f32;
    let x1 = (x + width as i32) as f32;
    let y0 = y as f32;
    let y1 = (y + height as i32) as f32;
    let zz = z as f32;
    emit_quad(
        vertices,
        vertex_count,
        [
            [x0, y0, zz],
            [x1, y1, zz],
            [x1, y0, zz],
            [x0, y0, zz],
            [x0, y1, zz],
            [x1, y1, zz],
        ],
        cell,
    );
}
