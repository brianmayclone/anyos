//! Machines at work away from the roads of the carts: the tractor on its
//! fields, the steam roller, the ship on the slip and those who are not human.

use alloc::vec::Vec;

use super::models::Looker;
use super::scene::{middle, quarter_matrix, upon, Craft, Painter};
use super::shape::Shape;
use super::sprites::{Face, Sprites};
use super::{tractor, vehicles, works};
use crate::math::*;
use crate::rules::island::{place, Ground};
use crate::rules::land::high;
use super::ground::STREAM;
use crate::rules::ships::BUILD;
use crate::rules::{Kind, World};

type Crafts = Vec<(Craft, V3, f32)>;

/// Where the first roller at work is, and where it looks.
pub fn roller_at(world: &World, t: f32) -> Option<(V3, f32)> {
    world.all().filter(|(_, b)| b.kind == Kind::Paver).find_map(|(n, _)| rolling(world, n, t))
}

/// The place of the roller of this shed, `None` while it rests.
fn rolling(world: &World, shed: u16, t: f32) -> Option<(V3, f32)> {
    let b = world.building(shed)?;
    let [x, y] = place(world.next_to_pave(shed).filter(|_| b.work.is_some_and(|w| w.rate > 0))?);
    // Along the road, there and back.
    let road = |side: u8| { let [a, b] = World::neighbour(x, y, side); world.field(a, b).top.road() };
    let flat = road(0) || road(2) || !(road(1) || road(3));
    let k = 0.45 * sin(t * 0.8);
    let turn = if flat { 0.0 } else { -PI / 2.0 };
    // On the right side, so that carts get past on the other one.
    let at = if flat { [x as f32 + 0.5 + k, 0.024 + world.height_at(x as f32 + 0.5 + k, y as f32 + 0.7), y as f32 + 0.7] } else { [x as f32 + 0.3, 0.024 + world.height_at(x as f32 + 0.3, y as f32 + 0.5 + k), y as f32 + 0.5 + k] };
    // It also rolls backwards, the driver never turns the machine.
    Some((at, turn))
}

/// Along the furrows of one field after the other, 26 seconds for each.
fn ploughing(world: &World, yard: u16, t: f32) -> Option<(V3, f32)> {
    const ROWS: usize = 4;
    const ONE: f32 = 26.0;
    let b = world.building(yard)?;
    let fields: Vec<V3> = b.near.iter().filter_map(|a| world.building(*a)).filter(|a| a.on).map(|a| middle(world, a)).collect();
    if fields.is_empty() || b.work.is_none() {
        return None;
    }
    let run = t / ONE;
    let at = |run: f32| {
        let n = floor(run) as usize;
        let c = fields[n % fields.len()];
        let k = fract(run) * (ROWS as f32 + 0.6);
        let row = (k as usize).min(ROWS - 1);
        let side = |row: usize| if row % 2 == 0 { 1.0 } else { -1.0 };
        let z = |row: usize| c[2] - 1.35 + row as f32 * 0.9;
        if k < ROWS as f32 {
            let f = k - row as f32;
            // The last fifth of each row is the turn into the next one.
            let (go, bend) = ((f / 0.8).min(1.0), ((f - 0.8) / 0.2).max(0.0));
            let x = c[0] + side(row) * (-1.5 + 3.0 * go + 0.35 * sin(bend * PI));
            let next = if row + 1 < ROWS { z(row + 1) } else { z(row) };
            [x, c[1] + 0.06, mix(z(row), next, bend)]
        } else {
            let next = fields[(n + 1) % fields.len()];
            let f = (k - ROWS as f32) / 0.6;
            let p = mix3([c[0] - 1.5, 0.0, z(ROWS - 1)], [next[0] - 1.5, 0.0, next[2] - 1.35], f);
            [p[0], world.height_at(p[0], p[2]) + 0.06, p[2]]
        }
    };
    let (p, ahead) = (at(run), at(run + 0.008));
    let d = [ahead[0] - p[0], ahead[2] - p[2]];
    Some((p, atan2(-d[1], d[0])))
}

impl Painter {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn yards(&self, world: &World, by: &Looker, s: &mut Shape, [smoke, signals, below]: [&mut Sprites; 3], crafts: &mut Crafts, face: Face, t: f32, signs: bool, light: V3) {
        for (n, b) in world.all() {
            let m = mul(&moved(middle(world, b)), &quarter_matrix(b.turn));
            let turn = -f32::from(b.turn) * PI / 2.0;
            match b.kind {
                Kind::TractorYard => {
                    let work = ploughing(world, n, t + f32::from(n) * 7.0);
                    let (at, turn) = work.unwrap_or((point(&m, [0.75, 0.1, 0.75]), turn));
                    let Some(dot) = by.dot(at, 1.5) else { continue };
                    s.dot = dot;
                    crafts.push((Craft::Tractor, at, turn));
                    let m = upon(world, at, turn, 0.4);
                    s.within(m, |s| tractor::moving(s, None, if work.is_some() { t * 0.55 } else { 0.0 }));
                    if !signs {
                        below.below(at, turn, [1.7, 0.7], 0.7);
                        if work.is_some() && !self.simple {
                            smoke.puffs(face, point(&m, [0.50, 0.70, 0.0]), t * 1.7, true, 0.3, light);
                        }
                    }
                }
                Kind::Paver => {
                    let work = rolling(world, n, t);
                    let (at, turn) = work.unwrap_or((point(&m, [-0.05, 0.1, 0.15]), turn));
                    let Some(dot) = by.dot(at, 1.4) else { continue };
                    s.dot = dot;
                    let m = mul(&upon(world, at, turn, 0.4), &sized([1.25; 3]));
                    s.within(m, |s| vehicles::roller(s, if work.is_some() { 0.45 * sin(t * 0.8) } else { 0.0 }));
                    if !signs {
                        below.below(at, turn, [1.4, 0.7], 0.7);
                        if work.is_some() && !self.simple {
                            smoke.puffs(face, point(&m, [0.36, 0.72, 0.0]), t, true, 0.4, light);
                        }
                    }
                }
                Kind::Yard => {
                    let ship = world.ships.iter().flatten().find(|s| s.new && s.ends[0] == world.here);
                    if let Some(ship) = ship {
                        let part = (world.now.saturating_sub(ship.since) * 24 / BUILD).min(23) as u32;
                        crafts.push((Craft::Slip(part), point(&m, [0.0, 0.55, 0.42]), turn));
                    }
                }
                Kind::SynthHall if b.runs() => {
                    // They walk from their hall to the depot, day and night.
                    let way = world.all().filter(|(_, d)| d.kind == Kind::Depot).flat_map(|(_, d)| &d.reach).filter(|r| r.0 == n).min_by_key(|r| r.1).map(|r| &r.2[..]);
                    let Some(way) = way.filter(|w| w.len() > 1) else { continue };
                    for k in 0..5u32 {
                        let whole = way.len() as f32 * 2.6;
                        let r = fract(t / (2.0 * whole) + k as f32 / 5.0) * 2.0;
                        let (r, dir) = if r < 1.0 { (r, 1.0) } else { (2.0 - r, -1.0) };
                        let (p, turn) = super::traffic::along(world, way, r, dir, 0.44);
                        let Some(dot) = by.dot(p, 0.6) else { continue };
                        s.dot = dot;
                        // Their front is towards +z.
                        s.within(mul(&moved(p), &turned(1, turn + PI / 2.0)), |s| works::synth(s, t * 6.0 + k as f32));
                        if signs {
                            signals.sign(face, [p[0], p[1] + 0.56, p[2]], 0.2, k * 77, [0.3, 1.0, 0.5, 0.9]);
                        }
                    }
                }
                _ => {}
            }
        }
        if !signs {
            self.stream(world, by, s, smoke, face, t, light);
        }
    }

    /// Foam that runs along the stream, down its steps and over the edge.
    #[allow(clippy::too_many_arguments)]
    fn stream(&self, world: &World, by: &Looker, s: &mut Shape, smoke: &mut Sprites, face: Face, t: f32, light: V3) {
        for (i, side) in world.drains() {
            let [x, y] = place(i);
            let floor = high(world.fields[i].level);
            let Some(dot) = by.dot([x as f32 + 0.5, floor, y as f32 + 0.5], 1.0) else { continue };
            s.dot = dot;
            let Some(side) = side else { continue };
            let [nx, ny] = World::neighbour(x, y, side);
            let next = world.field(nx, ny);
            let sky = next.ground == Ground::Sky;
            let drop = if sky { 0.0 } else { floor - high(next.level) };
            // Everything here looks to where the water goes, along +x.
            let m = mul(&moved([x as f32 + 0.5, floor, y as f32 + 0.5]), &turned(1, -f32::from(side) * PI / 2.0));
            let fast = if drop > 0.0 { 0.9 } else { 0.5 };
            s.within(m, |s| {
                for k in 0..3u32 {
                    let h = hash2(x, y, k + 60);
                    let run = fract(t * fast + unit(h));
                    let long = 0.10 + 0.22 * unit(hash(h));
                    s.paint([0.55, 0.68, 0.68, 0.3]).block([run - 0.5, STREAM + 0.004, unit(hash(h ^ 3)) * 0.7 - 0.35], [long, 0.012, 0.03]);
                }
                let (count, deep) = if sky { (9, 5.2) } else { ((drop * 6.0) as u32, drop) };
                for k in 0..count.min(9) {
                    let h = hash2(x, y, k + 90);
                    let run = fract(t * if sky { 0.55 } else { 1.1 } + k as f32 / count as f32 + unit(h) * 0.1);
                    let long = if sky { 0.16 + 0.5 * run } else { 0.14 };
                    s.paint([0.72, 0.84, 0.84, 0.2]).block([0.60 + run * if sky { 0.18 } else { 0.05 }, STREAM - run * run * deep - long * 0.5, unit(hash(h)) * 0.8 - 0.4], [0.02, long, 0.035]);
                }
            });
            if self.simple || (!sky && drop < 0.7) {
                continue;
            }
            let c = scale(light, 0.95);
            for k in 0..if sky { 4u32 } else { 2 } {
                let run = fract(t * if sky { 0.2 } else { 0.45 } + k as f32 / if sky { 4.0 } else { 2.0 });
                let (p, size) = if sky { ([0.8, -5.2 - run * 2.0, sin(k as f32 * 2.0) * 0.4], 1.0 + run * 2.2) } else { ([0.72, 0.05 - drop + run * 0.35, sin(k as f32 * 2.0) * 0.3], 0.3 + run * 0.5) };
                smoke.puff(face, point(&m, p), size, k + x as u32, [c[0], c[1], c[2], 0.35 * (1.0 - run)]);
            }
        }
    }
}
