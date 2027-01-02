//! Cables on wooden posts. They run beside the middle of their fields, clear of
//! pipes, and go down into a box of iron at the edge of a building.

use super::{joins, step, CABLE_HEIGHT};
use crate::math::*;
use crate::rules::energy::connected;
use crate::rules::island::{CABLE, PYLON, STATION, VOLTAGE};
use crate::rules::World;
use crate::view::shape::*;

/// How far beside the middle of a field the posts stand.
const BESIDE: f32 = 0.3;
const WIRE: f32 = 0.018;
/// The box stands this far from the middle, inside the field of the cable.
const EDGE: f32 = 0.44;
const BOX: f32 = 0.30;

/// Whether this cable leads down into the building on that side. Of several
/// fields in a row beside the same building only the first one does.
fn enters(world: &World, x: i32, y: i32, side: u8) -> bool {
    let f = world.field(x, y);
    let [a, b] = World::neighbour(x, y, side);
    let building = world.field(a, b).building;
    if building == 0 || f.above & (VOLTAGE | STATION) != 0 || !joins(world, a, b, CABLE) {
        return false;
    }
    let [dx, dy] = [(b - y).abs(), (a - x).abs()];
    let before = world.field(x - dx, y - dy).above;
    let same = world.field(a - dx, b - dy).building == building;
    !(same && before & CABLE != 0 && before & (VOLTAGE | STATION) == 0 && connected(f.above, before))
}

pub(super) fn field(s: &mut Shape, world: &World, x: i32, y: i32) {
    let f = world.field(x, y);
    let (cx, cz) = (x as f32 + 0.5, y as f32 + 0.5);
    let c = [cx + BESIDE, CABLE_HEIGHT, cz + BESIDE];
    let links = [0u8, 1, 2, 3].map(|side| {
        let [a, b] = World::neighbour(x, y, side);
        let other = world.field(a, b).above;
        other & CABLE != 0 && connected(f.above, other)
    });
    let mut post = links != [true, false, true, false] && links != [false, true, false, true];
    for side in 0..4u8 {
        let [a, b] = World::neighbour(0, 0, side);
        let [dx, dz] = [a as f32, b as f32];
        if links[side as usize] {
            let to = [c[0] + dx * 0.5, CABLE_HEIGHT - 0.06, c[2] + dz * 0.5];
            s.paint(COAL).tube(c, to, WIRE, WIRE, 4);
            // Up a wall to where the neighbour begins.
            let up = step(world, [x, y], [x + a, y + b], [to[0], to[2]]);
            if up > 0.005 {
                s.tube(to, [to[0], to[1] + up, to[2]], WIRE, WIRE, 4);
            }
        } else if enters(world, x, y, side) {
            post = true;
            // Beside belts that lead into the building.
            let foot = [cx + dx * EDGE + dz.abs() * 0.37, 0.0, cz + dz * EDGE + dx.abs() * 0.37];
            entry(s, c, foot, a + b < 0);
        }
    }
    if f.above & (PYLON | STATION) != 0 {
        s.paint(COPPER).tube(c, [cx, CABLE_HEIGHT, cz], 0.03, 0.03, 5);
    } else if post || (x + y) % 3 == 0 {
        s.paint(DARK_WOOD).post([c[0], 0.0, c[2]], CABLE_HEIGHT - 0.05, 0.03, 5);
        s.paint(PLASTER).ball(c, [0.045, 0.06, 0.045], 6);
    }
}

/// The box a cable ends in. Across the field the cable stays high above the
/// pipes, up to a rod on the box.
fn entry(s: &mut Shape, from: V3, [x, y, z]: V3, across: bool) {
    s.paint(IRON).block([x, y, z], [0.11, BOX, 0.11]);
    s.paint(BRASS).block([x, y + BOX, z], [0.13, 0.025, 0.13]);
    let gland = [x, y + BOX + 0.07, z];
    s.paint(PLASTER).post([x, y + BOX + 0.02, z], 0.05, 0.03, 6);
    if across {
        let top = [x, CABLE_HEIGHT - 0.06, z];
        s.paint(DARK_WOOD).post([x, y + BOX, z], top[1] - BOX - 0.03, 0.02, 5);
        s.paint(PLASTER).ball(top, [0.04, 0.05, 0.04], 6);
        let mid = mix3(from, top, 0.5);
        let mid = [mid[0], mid[1] - 0.05, mid[2]];
        // Down along the rod, on the side of the line.
        let d = normalize([from[0] - x, 0.0, from[2] - z]);
        let beside = |p: V3| add(p, scale(d, 0.035));
        s.paint(COAL).tube(from, mid, WIRE, WIRE, 4).tube(mid, top, WIRE, WIRE, 4).tube(beside(top), beside(gland), WIRE, WIRE, 4);
    } else {
        s.paint(COAL).tube(from, gland, WIRE, WIRE, 4);
    }
}
