//! Everything that drives, walks and flies: carts, tractors, the roller,
//! residents and airships.

use alloc::vec::Vec;

use super::scene::{middle, quarter_matrix, Craft, Painter, REACH};
use super::models::Looker;
use super::shape::Shape;
use super::sprites::{Face, Sprites};
use super::{actors, loco, rail, ship, tractor, vehicles};
use crate::math::*;
use crate::rules::carts::{Trip, LOADING};
use crate::rules::island::{Ground, SIDE};
use crate::rules::rails::Train;
use crate::rules::{trade, Kind, World};

impl Painter {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn traffic(&self, world: &World, by: &Looker, s: &mut Shape, [smoke, signals, below]: [&mut Sprites; 3], crafts: &mut Vec<(Craft, V3, f32)>, face: Face, t: f32, signs: bool, night: f32, light: V3) {
        let mut longest: Option<&[[i32; 2]]> = None;
        for (d, depot) in world.all().filter(|(_, b)| b.kind == Kind::Depot) {
            for (c, cart) in depot.carts.iter().enumerate() {
                let way = depot.reach.iter().find(|r| r.0 == cart.other).map(|r| &r.2[..]);
                let load = cart.load.map(|l| l.0);
                let (at, turn, roll) = match way.filter(|_| cart.trip != Trip::Idle) {
                    Some(way) => {
                        let whole = (cart.until - cart.since).saturating_sub(LOADING).max(1) as f32;
                        let k = ((world.now - cart.since) as f32 - LOADING as f32).max(0.0) / whole;
                        let k = if cart.trip == Trip::Out { k } else { 1.0 - k };
                        let (p, turn) = along(way, k, if cart.trip == Trip::Out { 1.0 } else { -1.0 }, 0.21);
                        (p, turn, k * way.len() as f32)
                    }
                    None => {
                        let m = mul(&moved(middle(depot)), &quarter_matrix(depot.turn));
                        (point(&m, [c as f32 * 0.75 - 0.5, 0.12, 1.2]), -f32::from(depot.turn) * PI / 2.0, 0.0)
                    }
                };
                let Some(dot) = by.dot(at, 1.4) else { continue };
                s.dot = dot;
                let m = mul(&moved(at), &turned(1, turn));
                if c == 1 {
                    crafts.push((Craft::Tractor, at, turn));
                    s.within(m, |s| tractor::moving(s, load, roll));
                    below.below(at, turn, [1.7, 0.7], 0.7);
                } else {
                    s.within(m, |s| vehicles::cart(s, load, roll));
                    below.below(at, turn, [0.95, 0.5], 0.65);
                }
                if signs {
                    if let Some(good) = load {
                        for k in 0..4 {
                            signals.sign(face, [at[0], 0.55 + k as f32 * 0.26, at[2]], 0.28, good as u32 * 31 + k, [0.45, 1.0, 0.6, 1.0 - k as f32 * 0.22]);
                        }
                    }
                } else if !self.simple {
                    let pipe = point(&m, if c == 1 { [0.50, 0.70, 0.0] } else { [0.28, 0.48, 0.0] });
                    smoke.puffs(face, pipe, t * 1.7 + c as f32 * 0.4 + f32::from(d), c == 1, 0.3, light);
                }
            }
            for r in &depot.reach {
                if longest.is_none_or(|l| r.2.len() > l.len()) {
                    longest = Some(&r.2);
                }
            }
        }
        // The roller has a long way and all the time in the world.
        let roller = longest.filter(|w| w.len() > 5).and_then(|way| {
            let whole = way.len() as f32 * 3.0;
            let k = fract(t / (2.0 * whole)) * 2.0;
            let (k, dir) = if k < 1.0 { (k, 1.0) } else { (2.0 - k, -1.0) };
            let (p, turn) = along(way, k, dir, 0.22);
            Some((way, k, dir, p, turn, by.dot(p, 1.4)?))
        });
        if let Some((way, k, dir, p, turn, dot)) = roller {
            s.dot = dot;
            let m = mul(&moved(p), &turned(1, turn));
            s.within(m, |s| vehicles::roller(s, k * way.len() as f32 * dir));
            below.below(p, turn, [1.2, 0.6], 0.7);
            if !signs && !self.simple {
                smoke.puffs(face, point(&m, [0.36, 0.72, 0.0]), t, true, 0.4, light);
            }
        }
        // People walk between home and depot. At night most stay in.
        for (n, house) in world.all().filter(|(_, b)| b.kind == Kind::House && b.people > 0) {
            let way = world.all().filter(|(_, b)| b.kind == Kind::Depot).flat_map(|(_, b)| &b.reach).filter(|r| r.0 == n).min_by_key(|r| r.1).map(|r| &r.2[..]);
            let Some(way) = way else { continue };
            let count = (house.people as u32).div_ceil(if self.simple { 8 } else { 3 });
            for k in 0..count {
                let h = hash(u32::from(n) * 131 + k);
                if unit(hash(h)) < night * 0.75 {
                    continue;
                }
                let whole = way.len().max(2) as f32 * (2.2 + unit(h));
                let r = fract(t / (2.0 * whole) + unit(hash(h ^ 5))) * 2.0;
                let (r, dir) = if r < 1.0 { (r, 1.0) } else { (2.0 - r, -1.0) };
                let (mut p, turn) = along(way, r, dir, 0.40);
                if way.len() == 1 {
                    p = add(p, [cos(h as f32) * 0.3, 0.0, 0.0]);
                }
                let Some(dot) = by.dot(p, 0.6) else { continue };
                s.dot = dot;
                let step = t * 7.0 + unit(h) * 6.0;
                if !self.simple {
                    below.below(p, 0.0, [0.26, 0.26], 0.6);
                }
                s.within(mul(&moved(p), &turned(1, turn)), |s| actors::person(s, house.level, h, step));
                if signs {
                    let need = house.content.count_ones() < crate::rules::people::needs(house.level).len() as u32;
                    signals.sign(face, [p[0], 0.58, p[2]], 0.2, h, if need { [1.0, 0.62, 0.12, 1.0] } else { [0.6, 1.0, 0.7, 0.9] });
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn trains(&self, world: &World, by: &Looker, s: &mut Shape, [smoke, signals, below]: [&mut Sprites; 3], crafts: &mut Vec<(Craft, V3, f32)>, face: Face, t: f32, signs: bool, light: V3) {
        for train in world.trains.iter().flatten() {
            let full = f32::from(train.count()) / f32::from(Train::space(train.large));
            let way = train.front(world.now) * if train.pulls { 1.0 } else { -1.0 };
            for p in rail::parts(train, world.now) {
                let Some(dot) = by.dot(p.at, 2.5) else { continue };
                s.dot = dot;
                crafts.push((p.craft, p.at, p.turn));
                let m = mul(&moved(p.at), &turned(1, p.turn));
                s.within(m, |s| rail::moving(s, &p, way, full));
                let (long, vents): (f32, &[(V3, bool, f32)]) = match p.craft {
                    Craft::Engine => (2.4, &loco::LARGE_VENTS),
                    Craft::Tram => (1.5, &loco::SMALL_VENTS),
                    _ => (1.1, &[]),
                };
                if signs {
                    for (k, good) in p.good.iter().flat_map(|g| (0..3).map(move |k| (k, *g))) {
                        signals.sign(face, [p.at[0], 0.7 + k as f32 * 0.28, p.at[2]], 0.30, good as u32 * 31 + k, [0.45, 1.0, 0.6, 1.0 - k as f32 * 0.28]);
                    }
                } else if !self.simple {
                    below.below(point(&m, [0.0, 0.02, 0.0]), p.turn, [long, 0.62], 0.7);
                    for (v, dark, k) in vents {
                        smoke.puffs(face, point(&m, scale(*v, rail::SIZE)), t * if train.stands { 1.0 } else { 2.2 } + v[0], *dark, k * 0.8, light);
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn ships(&self, world: &World, by: &Looker, s: &mut Shape, smoke: &mut Sprites, crafts: &mut Vec<(Craft, V3, f32)>, face: Face, t: f32, signs: bool, light: V3) {
        let mut ship = |p: V3, turn: f32, look: u32| {
            let Some(dot) = by.dot(p, REACH) else { return };
            s.dot = dot;
            let m = mul(&moved(p), &turned(1, turn));
            crafts.push((Craft::Ship(look % 4), p, turn));
            s.within(m, |s| ship::propellers(s, t));
            if !signs && !self.simple {
                smoke.puffs(face, point(&m, [-0.25, 0.88, 0.0]), t, true, 0.45, light);
            }
        };
        let mid = SIDE as f32 / 2.0;
        // One wide round belongs to every sky over this island.
        for (i, (r, h, speed)) in [(27.0, 5.5, 0.030), (41.0, 1.0, -0.019)].into_iter().enumerate() {
            let a = t * speed + i as f32 * 2.4 + 0.6;
            let p = [mid + cos(a) * r, h + sin(t * 0.3 + i as f32) * 0.3, mid + sin(a) * r];
            let ahead = [-sin(a) * speed, cos(a) * speed];
            ship(p, atan2(-ahead[1], ahead[0]), i as u32);
        }
        for (n, b) in world.all().filter(|(_, b)| b.kind == Kind::Dock) {
            let side = b.around().find(|([x, y], _)| world.field(*x, *y).ground == Ground::Sky).map_or(0, |a| a.1);
            let [ox, oy] = World::neighbour(0, 0, side).map(|v| v as f32);
            let m = middle(b);
            let berth = [m[0] + ox * 2.7, 0.15, m[2] + oy * 2.7];
            const GLIDE: f32 = 18.0;
            let Some(visit) = b.visit else { continue };
            let since = (world.now - visit) as f32 / 1000.0;
            let (every, stay) = (trade::EVERY as f32 / 1000.0, trade::STAY as f32 / 1000.0);
            // 0 at the berth, 1 far away; comes from one side, leaves to the other.
            let (k, dir) = if since < stay { (0.0, 1.0) } else if since < stay + GLIDE { ((since - stay) / GLIDE, 1.0) } else if since > every - GLIDE { ((every - since) / GLIDE, -1.0) } else { continue };
            let along_edge = [-oy, ox];
            let far = k * k * 75.0 * dir;
            let p = [berth[0] + along_edge[0] * far + ox * k * 14.0, berth[1] + k * k * 14.0 + 0.05 * sin(t), berth[2] + along_edge[1] * far + oy * k * 14.0];
            ship(p, atan2(-along_edge[1], along_edge[0]), u32::from(n) + (visit / trade::EVERY) as u32);
        }
    }

    /// Engines and ships that were put somewhere by hand.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn show(&self, by: &Looker, s: &mut Shape, smoke: &mut Sprites, below: &mut Sprites, crafts: &mut Vec<(Craft, V3, f32)>, face: Face, t: f32, signs: bool, steam: V3) {
        for (craft, at, turn, roll) in &self.shown {
            let Some(dot) = by.dot(*at, REACH) else { continue };
            s.dot = dot;
            crafts.push((*craft, *at, *turn));
            let m = mul(&moved(*at), &turned(1, *turn));
            let vents: &[(V3, bool, f32)] = match craft {
                Craft::LargeEngine => &loco::LARGE_VENTS,
                Craft::SmallEngine => &loco::SMALL_VENTS,
                Craft::Tractor => &[([0.50, 0.70, 0.0], true, 0.35), ([0.32, 0.52, 0.03], false, 0.22)],
                _ => &[],
            };
            s.within(m, |s| match craft {
                Craft::LargeEngine => loco::large_moving(s, *roll),
                Craft::SmallEngine => loco::small_moving(s, *roll),
                Craft::Tractor => tractor::moving(s, None, *roll),
                Craft::Ship(_) => ship::propellers(s, t),
                _ => {}
            });
            if !signs && !self.simple {
                if matches!(craft, Craft::LargeEngine | Craft::SmallEngine | Craft::Tractor) {
                    below.below(*at, *turn, if *craft == Craft::LargeEngine { [4.4, 1.0] } else { [1.8, 0.9] }, 0.75);
                }
                for (v, dark, k) in vents {
                    smoke.puffs(face, point(&m, *v), t + v[0], *dark, *k, steam);
                }
            }
        }
    }
}

/// The place on a way from 0 to 1 and the direction there. Everybody keeps to
/// the right by `lane`.
fn along(way: &[[i32; 2]], k: f32, dir: f32, lane: f32) -> (V3, f32) {
    let last = way.len() - 1;
    let at = |k: f32| {
        let k = k.clamp(0.0, last as f32);
        let i = (k as usize).min(last.saturating_sub(1));
        let (a, b) = (way[i], way[(i + 1).min(last)]);
        let f = k - i as f32;
        [mix(a[0] as f32, b[0] as f32, f) + 0.5, mix(a[1] as f32, b[1] as f32, f) + 0.5]
    };
    let x = k.clamp(0.0, 1.0) * last as f32;
    let (a, b) = (at(x - 0.3), at(x + 0.3));
    let d = [(b[0] - a[0]) * dir, (b[1] - a[1]) * dir];
    let l = sqrt(d[0] * d[0] + d[1] * d[1]);
    let d = if l > 0.01 { [d[0] / l, d[1] / l] } else { [1.0, 0.0] };
    let p = at(x);
    ([p[0] - d[1] * lane, 0.024, p[1] + d[0] * lane], atan2(-d[1], d[0]))
}
