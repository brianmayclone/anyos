//! Tunnels inside: a vault of bricks on the walls of stone, with ribs.

use alloc::vec::Vec;

use super::masonry::{sheet, Mason};
use super::portal;
use crate::block;
use crate::land::line::bore::Bore;
use crate::math::*;
use crate::world::World;

/// Height of the walls and radius of the vault on them. Together they fill
/// the four free blocks.
pub const SPRING: f32 = 2.5;
pub const BOW: f32 = 1.5;
/// Steps from rib to rib, as the walls have them.
const RIBS: i32 = 6;
const RIB: f32 = 0.1;
/// Half the width of a rib. It covers the frame in the wall.
const WIDE: f32 = 0.47;
const PARTS: usize = 14;

pub fn build(world: &World, cx: i32, cz: i32, far: bool, out: &mut Vec<f32>) {
    if world.lines.leg(cx * 16, cz * 16).is_none() && world.lines.leg(cx * 16 + 15, cz * 16 + 15).is_none() {
        return;
    }
    let heights = portal::Heights::new(world);
    for (x, z) in (0..256).map(|i| (cx * 16 + i % 16, cz * 16 + i / 16)) {
        let Some(bore) = world.lines.bore(x, z) else { continue };
        if bore.mouth != [false; 2] {
            portal::build(&heights, [x, z], &bore, out);
        }
        if bore.beside == 0 && !far && whole(world, [x, z], &bore) {
            vault([x, z], &bore, out);
            ballast(world, [x, z], &bore, out);
        }
    }
}

/// Whether nobody has changed the roof and it did not come down.
fn whole(world: &World, [x, z]: [i32; 2], bore: &Bore) -> bool {
    let side = if bore.ahead % 2 == 1 { [0, 1] } else { [1, 0] };
    let solid = |s: i32, y: i32| world.is_solid(x + side[0] * s, bore.y + y, z + side[1] * s);
    (-1..=1).all(|s| solid(s, 5) && !solid(s, 4)) && [-2, 2].iter().all(|s| solid(*s, 4) && solid(*s, 1))
}

fn bow(i: usize, radius: f32) -> ([f32; 2], [f32; 2]) {
    let (s, c) = sin_cos(core::f32::consts::PI * i as f32 / PARTS as f32);
    ([c * radius, SPRING + s * radius], [-c, -s])
}

/// The floor goes up with the rails, over its whole width.
fn ballast(world: &World, [x, z]: [i32; 2], bore: &Bore, out: &mut Vec<f32>) {
    let Some(ramp) = block::rail(world.get_block(x, bore.y + 1, z)).and_then(|shape| shape.checked_sub(block::RAMP)) else { return };
    let (up, piece) = ((ramp / block::PIECES) as usize, ramp % block::PIECES);
    let way = [[0.0, -1.0], [1.0, 0.0], [0.0, 1.0], [-1.0, 0.0]][up];
    // A little below the sleepers.
    let high = |n: u8| (n as f32 / block::PIECES as f32 - 0.01).max(0.004);
    let mut mason = Mason { to: out, at: [x as f32 + 0.5, bore.y as f32 + 1.0, z as f32 + 0.5], out: way, deep: false };
    mason.ramp([-0.5, 0.5], [-BOW, BOW], [high(piece), high(piece + 1)], block::GRAVEL);
}

fn vault([x, z]: [i32; 2], bore: &Bore, out: &mut Vec<f32>) {
    let way = [[0.0, -1.0], [1.0, 0.0], [0.0, 1.0], [-1.0, 0.0]][bore.ahead];
    let middle = [x as f32 + 0.5, bore.y as f32 + 1.0, z as f32 + 0.5];
    let turn = |along: f32, [side, up]: [f32; 2]| [way[0] * along - way[1] * side, up, way[1] * along + way[0] * side];
    let mut surface = |radius: f32, half: f32, tile: block::Id| {
        for i in 0..PARTS {
            let ((a, na), (b, nb)) = (bow(i, radius), bow(i + 1, radius));
            // Courses of bricks run along the tunnel.
            let long = core::f32::consts::PI * BOW / PARTS as f32;
            let from = i as f32 * long;
            let place = |[u, v]: [f32; 2]| {
                let t = (v - from) / long;
                let mix = |a: [f32; 2], b: [f32; 2]| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                (add(middle, turn(u - 0.5, mix(a, b))), turn(0.0, mix(na, nb)))
            };
            let (u0, u1) = (0.5 - half, 0.5 + half);
            sheet(out, &[[u0, from], [u1, from], [u1, from + long], [u0, from + long]], tile, place, |_| true);
        }
    };
    surface(BOW, 0.5, block::BRICK);
    let rib = bore.step % RIBS == 0;
    if rib {
        surface(BOW - RIB, WIDE, block::STONE);
    }
    for end in 0..2 {
        let to = if end == 1 { way } else { [-way[0], -way[1]] };
        let mut mason = Mason { to: out, at: add(middle, [to[0] * 0.5, 0.0, to[1] * 0.5]), out: to, deep: false };
        // Where the vault ends its stones close the corners up to the roof.
        if !bore.goes_on[end] && !bore.mouth[end] {
            for i in 0..PARTS {
                let (a, b) = (bow(i, BOW).0, bow(i + 1, BOW).0);
                mason.front(0.0, true, &[a, b, [b[0], SPRING + BOW], [a[0], SPRING + BOW]], block::BRICK, |_| true);
            }
        }
        if !rib {
            continue;
        }
        let edge = WIDE - 0.5;
        for i in 0..PARTS {
            let ((a, na), (b, nb)) = (bow(i, BOW), bow(i + 1, BOW));
            let [c, d] = [i + 1, i].map(|i| bow(i, BOW - RIB).0);
            mason.worn(edge, &[a, b, c, d], [(na[0] + nb[0]) * 0.5, (na[1] + nb[1]) * 0.5], block::STONE);
        }
        for s in [-1.0f32, 1.0] {
            let (low, high) = if s < 0.0 { (-BOW, RIB - BOW) } else { (BOW - RIB, BOW) };
            mason.worn(edge, &[[low, 0.0], [high, 0.0], [high, SPRING], [low, SPRING]], [-s, 0.0], block::STONE);
            // The side towards the rails, once for both ends.
            if end == 1 {
                mason.flat(1, s * (BOW - RIB), s < 0.0, &[[edge - 2.0 * WIDE, 0.0], [edge, 0.0], [edge, SPRING], [edge - 2.0 * WIDE, SPRING]], block::STONE, |_| true);
            }
        }
    }
}
