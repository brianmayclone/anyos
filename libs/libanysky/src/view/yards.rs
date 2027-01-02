//! Machines at work away from the roads of the carts: the tractor on its
//! fields, the steam roller, the ship on the slip and those who are not human.

use alloc::vec::Vec;

use super::bodies::ROLLER;
use super::traffic::TRUCK;
use super::models::Looker;
use super::scene::{middle, quarter_matrix, upon, Craft, Painter};
use super::shape::Shape;
use super::sprites::{Face, Sprites};
use super::{ship, tractor, vehicles, works};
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

impl Painter {
    /// A tractor that ploughs. `steam`: it has fire below its kettle.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn farm(&self, world: &World, s: &mut Shape, smoke: &mut Sprites, below: &mut Sprites, crafts: &mut Crafts, face: Face, at: V3, turn: f32, roll: f32, steam: Option<(f32, V3)>, signs: bool) {
        crafts.push((Craft::Truck, at, turn));
        let place = upon(world, at, turn, 0.4);
        s.within(mul(&place, &sized([TRUCK; 3])), |s| tractor::moving(s, None, roll / TRUCK));
        if signs {
            return;
        }
        below.below(at, turn, [1.36, 0.56], 0.7);
        if let Some((t, light)) = steam.filter(|_| !self.simple) {
            smoke.puffs(face, point(&place, [0.50 * TRUCK, 0.70 * TRUCK, 0.0]), t * 1.7, true, 0.3, light);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn yards(&self, world: &World, by: &Looker, s: &mut Shape, [smoke, signals, below]: [&mut Sprites; 3], crafts: &mut Crafts, face: Face, t: f32, signs: bool, light: V3) {
        for (n, b) in world.all() {
            let m = mul(&moved(middle(world, b)), &quarter_matrix(b.turn));
            let turn = -f32::from(b.turn) * PI / 2.0;
            match b.kind {
                Kind::TractorYard => {
                    // On its way it is one of those on the road.
                    let Some(tractor) = self.street.tractors.iter().find(|t| t.yard == n && !t.drives) else { continue };
                    let Some(dot) = by.dot(tractor.at, 1.5) else { continue };
                    s.dot = dot;
                    self.farm(world, s, smoke, below, crafts, face, tractor.at, tractor.turn, tractor.roll, if b.work.is_some() { Some((t, light)) } else { None }, signs);
                }
                Kind::Paver => {
                    let work = rolling(world, n, t);
                    let (at, turn) = work.unwrap_or((point(&m, [-0.05, 0.1, 0.15]), turn));
                    let Some(dot) = by.dot(at, 1.4) else { continue };
                    s.dot = dot;
                    let m = mul(&upon(world, at, turn, 0.4), &sized([ROLLER; 3]));
                    crafts.push((Craft::Roller, at, turn));
                    s.within(m, |s| vehicles::roller(s, if work.is_some() { 0.45 * sin(t * 0.8) } else { 0.0 }));
                    if !signs {
                        below.below(at, turn, [1.4, 0.7], 0.7);
                        if work.is_some() && !self.simple {
                            smoke.puffs(face, point(&m, [0.27, 0.72, 0.0]), t, true, 0.4, light);
                        }
                    }
                }
                Kind::Yard => {
                    let ship = world.ships.iter().flatten().find(|s| s.new && s.ends[0] == world.here);
                    if let Some(ship) = ship {
                        let part = (world.now.saturating_sub(ship.since) * 24 / BUILD).min(23) as u32;
                        crafts.push((Craft::Slip(part | ship::look(ship) << 8), point(&m, [0.0, 0.55, 0.42]), turn));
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
                        if signs && !self.hide_green {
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
            let Some(side) = side.filter(|_| !world.runs_dry(i)) else { continue };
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
