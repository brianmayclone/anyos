//! Steam lorries. The traffic follows the same timetable as the goods in the
//! hold. A saved game in mid-turn or mid-tipping needs no extra picture state.

use alloc::vec::Vec;

use super::ground::STREAM;
use super::links;
use super::models::Looker;
use super::scene::{middle, quarter_matrix, upon};
use super::shape::*;
use super::skin::*;
use super::sprites::{Face, Sprites};
use super::{tipper, tractor, vehicles};
use crate::math::*;
use crate::rules::haul::{spec, Truck, MATERIAL, UNLOAD};
use crate::rules::wide::WIDE;
use crate::rules::island::{place, Ground};
use crate::rules::land::high;
use crate::rules::{Good, Kind, World};

/// A large truck for the traffic: where it is, and what it drives over next.
pub(super) struct Wide {
    pub at: V3,
    pub turn: f32,
    pub ahead: Vec<(V3, f32)>,
    pub fields: Vec<[i32; 2]>,
}

pub(super) fn wide(world: &World) -> Vec<Wide> {
    /// Carts do not enter what it reaches in this time.
    const WARNING: u64 = 700;
    world.trucks().filter(|t| world.is_wide(t)).filter_map(|t| {
        let now = drive(world, t, world.now)?;
        let ahead = (1..=5).filter_map(|k| drive(world, t, world.now + k * WARNING / 5)).map(|d| (d.at, d.turn)).collect();
        Some(Wide { at: now.at, turn: now.turn, ahead, fields: t.route.iter().map(|i| place(usize::from(*i))).collect() })
    }).collect()
}

struct Drive {
    at: V3,
    turn: f32,
    roll: f32,
    /// From coming to a halt to leaving with the empty box.
    stop: f32,
}

/// How far the wheels sink where the way leads through a stream.
fn ford(world: &World, [x, y]: [i32; 2]) -> f32 {
    let f = world.field(x, y);
    if f.ground != Ground::Water || f.top.road() {
        return 0.0;
    }
    high(f.level) + STREAM - 0.05 - world.height_at(x as f32 + 0.5, y as f32 + 0.5)
}

fn drive(world: &World, truck: &Truck, now: u64) -> Option<Drive> {
    let last = truck.route.len().checked_sub(1)?;
    let end = *truck.times.last()?;
    let back = now >= truck.until;
    let ms = if back {
        end.saturating_sub(now.saturating_sub(truck.until) as u32)
    } else {
        (now.saturating_sub(truck.since) as u32).min(end)
    };
    let stop = 1.0 - (truck.until.saturating_sub(now) as f32 / UNLOAD as f32).min(1.0);
    let tile = |i: usize| place(usize::from(truck.route[i]));
    let center = |i: usize| tile(i).map(|x| x as f32 + 0.5);
    let k = truck.times.partition_point(|v| *v <= ms).saturating_sub(1).min(last);
    let mut way = k as f32;
    if k < last {
        way += (ms - truck.times[k]) as f32 / (truck.times[k + 1] - truck.times[k]).max(1) as f32;
    }
    // Leave the last field to the excavator and back the tailgate up to it.
    let way = way.min((last as f32 - 0.85).max(last as f32 * 0.55));
    let i = way as usize;
    let a = center(i);
    let b = center((i + 1).min(last));
    let dx = b[0] - a[0];
    let dz = b[1] - a[1];
    let spin = smooth(0.0, 0.22, stop);
    // The large one fills the road. Beside it there is room for two.
    let wide = world.is_wide(truck);
    let free = |i: usize| if !wide { 0.19 } else if world.field(tile(i)[0], tile(i)[1]).top.road() { 0.0 } else { 0.46 };
    let side = (1.0 - 2.0 * spin) * mix(free(i), free((i + 1).min(last)), fract(way)) * smooth(0.0, 1.0, last as f32 - way - 0.85);
    let x = mix(a[0], b[0], fract(way)) - dz * side;
    let z = mix(a[1], b[1], fract(way)) + dx * side;
    let next = (i + 1).min(last);
    let mut y = world.height_at(x, z) + mix(ford(world, tile(i)), ford(world, tile(next)), fract(way));
    if !world.links.is_empty() {
        // When a road also runs under a viaduct, only the truck following
        // the bridge path belongs on its deck.
        let field = if fract(way) < 0.5 { i } else { (i + 1).min(last) };
        if let Some(link) = world.link_over(usize::from(truck.route[field])) {
            let [p, q] = link.ends();
            let span = p[0].abs_diff(q[0]) as usize + p[1].abs_diff(q[1]) as usize;
            let h = tile(field);
            let offset = h[0].abs_diff(p[0]) as usize + h[1].abs_diff(p[1]) as usize;
            for (start, end, length) in [(link.from, link.to, offset), (link.to, link.from, span - offset)] {
                let Some(a) = field.checked_sub(length) else { continue };
                if truck.route[a] == start && truck.route.get(a + span) == Some(&end) {
                    y = world.link_height(link, x, z);
                    break;
                }
            }
        }
    }
    Some(Drive { at: [x, y + 0.024, z], turn: atan2(-dz, dx) + PI * spin, roll: if back { -way } else { way }, stop })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw(world: &World, by: &Looker, s: &mut Shape, [smoke, below]: [&mut Sprites; 2], face: Face, t: f32, plain: bool, light: V3) {
    parked(world, by, s, [&mut *smoke, &mut *below], face, t, plain, light);
    for truck in world.trucks() {
        let Some(b) = world.building(truck.yard) else { continue };
        let Some(Drive { at, turn, roll, stop }) = drive(world, truck, world.now) else { continue };
        let Some(dot) = by.dot(at, 2.0) else { continue };
        if links::buried(world, at) { continue; }
        s.dot = dot;
        let size = match b.level { 1 => 0.50, 2 => 0.59, 3 => 0.68, _ => tipper::SIZE };
        let pose = upon(world, at, turn, 0.45);
        links::platform(s, world, at, turn);
        let m = mul(&pose, &sized([size; 3]));
        s.within(m, |s| lorry(s, b.level, roll / size, truck.load, stop));
        if plain { continue; }
        below.below(at, turn, [2.2 * size, 1.1 * size], 0.68);
        let loaded = truck.load != [0; 3];
        let phase = t * 2.4 + f32::from(truck.yard) + f32::from(truck.slot) * 1.7;
        let wide = world.is_wide(truck);
        let [stack, other, steam] = if wide { tipper::SMOKES } else { [[0.18, 1.42, 0.0]; 3] };
        if wide && !s.far() {
            smoke.puffs(face, point(&m, other), phase * 0.9 + 0.4, true, if loaded { size * 0.44 } else { size * 0.24 }, light);
            smoke.puffs(face, point(&m, steam), phase * 1.2, false, size * 0.30, light);
        }
        smoke.puffs(face, point(&m, stack), phase, true, if loaded { size * 0.53 } else { size * 0.29 }, light);
        if wide && loaded && !s.far() {
            // Embers fly out of the first exhaust.
            for i in 0..6 {
                let k = fract(phase + i as f32 / 6.0);
                let p = add(stack, [k * 0.19, k * 0.45, (unit(hash(i)) - 0.5) * k * 0.4]);
                smoke.dot(face, point(&m, p), 0.026 * size, [1.0, 0.53, 0.16, 1.0 - k]);
            }
        }
        if stop > 0.51 && stop < 1.0 {
            for i in 0..5 {
                let k = (stop - 0.51) * 2.0;
                let p = [-1.0 - 0.22 * k, 0.08 + 0.24 * k, (unit(hash(i)) - 0.5) * 0.88];
                smoke.puff(face, point(&m, p), (0.28 + k * 0.58) * size, i, [0.51, 0.41, 0.31, 0.72 * (1.0 - k)]);
            }
        }
    }
}

/// A large truck without a load to carry stands below the hoppers of a shed.
#[allow(clippy::too_many_arguments)]
fn parked(world: &World, by: &Looker, s: &mut Shape, [smoke, below]: [&mut Sprites; 2], face: Face, t: f32, plain: bool, light: V3) {
    let busy = |n: u16, slot: u8| world.trucks().any(|t| (t.yard, t.slot) == (n, slot));
    let yards = world.all().filter(|(_, b)| b.kind == Kind::Digger && b.level >= WIDE).flat_map(|(n, b)| (0..spec(b.level).trucks).map(move |k| (n, k)));
    let sheds = world.all().filter(|(_, b)| b.kind == Kind::TipperShed);
    for ((_, b), _) in sheds.zip(yards.filter(|(n, k)| !busy(*n, *k))) {
        let yard = mul(&moved(middle(world, b)), &quarter_matrix(b.turn));
        let m = mul(&yard, &mul(&moved(tipper::BAY), &sized([tipper::SIZE; 3])));
        let at = point(&m, [0.0; 3]);
        let Some(dot) = by.dot(at, 2.0) else { continue };
        s.dot = dot;
        s.within(m, |s| tipper::truck(s, 0.0, [0; 3], 0.0));
        if plain { continue; }
        below.below(at, -f32::from(b.turn) * PI / 2.0, [2.2 * tipper::SIZE, 1.1 * tipper::SIZE], 0.68);
        smoke.puffs(face, point(&m, tipper::SMOKES[0]), t * 0.8, false, 0.18, light);
    }
}

/// Wheels and gear train, all facing +x. The last pair has twin tyres.
fn running(s: &mut Shape, level: u8, roll: f32) {
    let r = 0.225;
    let axles: &[f32] = match level {
        3 => &[0.62, -0.23, -0.70],
        _ => &[0.61, -0.58],
    };
    for &x in axles {
        s.paint(IRON).tube([x, r, -0.36], [x, r, 0.36], 0.046, 0.046, 6);
        for side in [-1.0, 1.0] {
            let hub = [x, r, side * 0.35];
            s.within(mul(&moved(hub), &turned(2, -roll / r)), |s| {
                s.paint(BRASS).wheel(r, 0.065, 8);
                if s.far() || s.thrift < 1.0 { return; }
                s.within(moved([0.0, 0.0, side * 0.035]), |s| {
                    s.paint(COPPER).gear(r * 0.35, 0.036, 10);
                });
            });
        }
    }
    if s.far() || s.thrift < 1.0 { return; }
    // Two flat runs of chain and the open links travelling along them.
    for z in [-0.26, 0.26] {
        let [a, b] = [axles[axles.len() - 1], axles[0]];
        for dy in [-0.066, 0.066] {
            s.paint(COAL).block([(a + b) / 2.0, r + dy, z], [b - a, 0.023, 0.044]);
            for k in 0..10 {
                let x = mix(a, b, fract(k as f32 * 0.1 + roll * dy.signum() * 0.8));
                s.paint(STEEL).block([x, r + dy, z], [0.04, 0.03, 0.05]);
            }
        }
    }
}

fn engine(s: &mut Shape, level: u8, roll: f32) {
    let frame = 0.34;
    s.paint(IRON).block([0.0, frame - 0.10, 0.0], [1.81, 0.13, 0.46]);
    s.paint(BOILER).block([0.10, frame - 0.25, 0.0], [0.38, 0.26, 0.49]);
    s.paint(FIRE).block([0.10, frame - 0.22, 0.0], [0.26, 0.12, 0.50]);
    s.paint(IRON).block([0.58, frame + 0.14, 0.0], [0.65, 0.08, 0.78]);
    if level >= 2 {
        s.paint(BRASS).taper([0.86, frame - 0.04, 0.0], [0.13, 0.35, 0.34], 1.12);
        s.paint(COAL).block([0.936, frame, 0.0], [0.018, 0.24, 0.29]);
        if !s.far() {
            for i in 0..7 {
                s.paint(BRASS).block([0.95, frame, i as f32 * 0.04 - 0.12], [0.014, 0.24, 0.012]);
            }
        }
    }
    for z in [-1.0, 1.0] {
        tractor::lamp(s, [0.90, frame + 0.07, 0.28 * z], 0.067, LAMP);
        if s.far() { continue; }
        s.paint(IRON).block([0.09, frame - 0.23, 0.256 * z], [0.024, 0.18, 0.016]);
        s.paint(COPPER).tube([0.16, frame, 0.25 * z], [0.16, frame + 0.32, 0.25 * z], 0.029, 0.029, 6);
        s.paint(BRASS).within(mul(&moved([0.12, frame + 0.05, 0.26 * z]), &turned(2, 2.0 * roll)), |s| {
            s.wheel(0.08, 0.018, 5);
        });
    }
    // The vertical boiler stands just behind the front window.
    s.paint(BOILER).post([0.20, frame + 0.03, 0.0], 0.58, 0.125, 10);
    for y in [0.22, 0.52] {
        s.paint(BRASS).ring([0.20, frame + y, 0.0], 0.126, 0.015, 10);
    }
    let stacks: &[f32] = match level {
        1 | 2 => &[0.0],
        _ => &[-0.13, 0.13],
    };
    for &offset in stacks {
        let h = 1.42 - offset.abs() * 0.61;
        let r = if offset == 0.0 { 0.066 } else { 0.046 };
        let (x, z) = (0.18, offset);
        s.paint(IRON).post([x, frame + 0.22, z], h - frame - 0.22, r, 10);
        s.paint(BRASS).post([x, h - 0.08, z], 0.04, r * 1.25, 10);
    }
}

fn cab(s: &mut Shape) {
    let bottom = 0.56;
    s.paint(BOILER).taper([0.57, bottom, 0.0], [0.40, 0.44, 0.46], 0.93);
    s.paint(COPPER).dome([0.57, bottom + 0.43, 0.0], [0.25, 0.11, 0.30], 10);
    for z in [-1.0, 1.0] {
        s.paint(BLUE_GLASS).block([0.57, bottom + 0.18, z * 0.22], [0.27, 0.16, 0.024]);
        s.dome([0.57, bottom + 0.34, z * 0.22], [0.135, 0.066, 0.015], 8);
        s.paint(BLUE_GLASS).block([0.76, bottom + 0.18, z * 0.10], [0.024, 0.19, 0.15]);
        s.paint(LAMP).ball([0.81, bottom + 0.08, z * 0.26], [0.033, 0.055, 0.033], 6);
    }
}

/// Each material takes a strip of the visible heap. The stone is angular, the
/// earth dark; the lighter spoil has rock fragments scattered through it.
fn cargo(s: &mut Shape, load: [u8; 3], stop: f32) {
    let amount: u16 = load.iter().copied().map(u16::from).sum();
    if amount == 0 || stop >= 0.78 { return; }
    let slide = smooth(0.45, 0.78, stop);
    let mut left = -0.355;
    for (g, count) in MATERIAL.into_iter().zip(load) {
        if count == 0 { continue; }
        let width = 0.71 * f32::from(count) / f32::from(amount);
        let z = left + width / 2.0;
        left += width;
        let at = [0.49 - slide * 0.72, 0.074 - slide * slide * 0.44, z];
        s.within(moved(at), |s| {
            s.paint(vehicles::good_paint(g)).of(ROUGH);
            s.block([0.0; 3], [0.89, 0.41, width]);
            if g == Good::Stone {
                for x in [-0.31, 0.0, 0.31] {
                    s.of(ASHLAR).taper([x, 0.41, 0.0], [0.30, 0.135 - x.abs() * 0.18, width], 0.81);
                }
            } else {
                s.dome([0.0, 0.40, 0.0], [0.46, 0.15, width * 0.5], 8);
                if g == Good::Spoil {
                    s.paint(STONE).of(ROCK).ball([0.21, 0.50, 0.0], [0.08, 0.06, 0.06], 5);
                    s.ball([-0.15, 0.52, 0.0], [0.12, 0.09, 0.07], 5);
                }
            }
        });
    }
}

fn box_body(s: &mut Shape, load: [u8; 3], stop: f32) {
    s.paint(IRON).block([0.49, 0.0, 0.0], [1.04, 0.08, 0.82]);
    s.paint(BOILER).of(PLATE).block([0.98, 0.07, 0.0], [0.065, 0.51, 0.82]);
    for side in [-1.0, 1.0] {
        let z = 0.39 * side;
        s.paint(BOILER).of(PLATE).block([0.49, 0.055, z], [1.05, 0.49, 0.06]);
        s.paint(BRASS).block([0.49, 0.53, z], [1.09, 0.05, 0.08]);
        for x in [0.05, 0.49, 0.93] {
            s.paint(IRON).block([x, 0.05, z * 1.09], [0.045, 0.49, 0.03]);
        }
    }
    // The tailgate swings out while the bed rises.
    let gate = mul(&moved([-0.04, 0.56, 0.0]), &turned(2, -1.28 * smooth(0.33, 0.52, stop) * (1.0 - smooth(0.71, 1.0, stop))));
    s.within(gate, |s| {
        s.paint(BOILER).of(PLATE).block([0.0, -0.50, 0.0], [0.05, 0.50, 0.81]);
        s.paint(BRASS).tube([0.0, 0.0, -0.45], [0.0, 0.0, 0.45], 0.034, 0.034, 8);
    });
    cargo(s, load, stop);
}

fn lorry(s: &mut Shape, level: u8, roll: f32, load: [u8; 3], stop: f32) {
    if level >= WIDE {
        tipper::truck(s, roll, load, stop);
        return;
    }
    running(s, level, roll);
    engine(s, level, roll);
    cab(s);
    let lift = smooth(0.22, 0.61, stop) * (1.0 - smooth(0.71, 1.0, stop));
    let hinge = [-0.91, 0.47, 0.0];
    let bed = mul(&moved(hinge), &turned(2, lift * 0.84));
    for z in [-0.14, 0.14] {
        let a = [-0.42, hinge[1] - 0.22, z];
        let b = point(&bed, [0.83, 0.02, z]);
        s.paint(BOILER).tube(a, mix3(a, b, 0.55), 0.055, 0.055, 8);
        s.paint(STEEL).tube(mix3(a, b, 0.55), b, 0.033, 0.033, 6);
    }
    s.within(bed, |s| box_body(s, load, stop));
}
