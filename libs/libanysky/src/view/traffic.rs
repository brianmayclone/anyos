//! Everything that drives, walks and flies: carts, tractors, the roller,
//! residents and airships.

use alloc::vec::Vec;

use super::scene::{middle, upon, Craft, Painter, REACH};
use super::models::Looker;
use super::shape::Shape;
use super::sprites::{Face, Sprites};
use super::motion::{flame, Age, Deed, Pose, PACE};
use super::street::{seed, Busy, Who, HIRED};
use super::{actors, bus, links, loco, rail, ship, tractor, vehicles};
use crate::math::*;
use crate::rules::island::{Ground, SIDE};
use crate::rules::rails::Train;
use crate::rules::{trade, Kind, World};

/// How large tractors are on a road. Two of them have to pass each other.
pub(super) const TRUCK: f32 = 0.8;

impl Painter {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn traffic(&self, world: &World, by: &Looker, s: &mut Shape, [smoke, signals, below]: [&mut Sprites; 3], lamps: &mut Vec<V3>, night: f32, crafts: &mut Vec<(Craft, V3, f32)>, face: Face, t: f32, signs: bool, light: V3) {
        super::cyclist::draw(world, by, s, below, signs);
        for m in &self.street.movers {
            let (at, turn, load) = (m.at, m.turn, m.load);
            match m.who {
                Who::Cart(d, c) => {
                    let Some(dot) = by.dot(at, 1.4) else { continue };
                    s.dot = dot;
                    if links::buried(world, at) {
                        continue;
                    }
                    let place = m.place();
                    let large = c == 1;
                    links::platform(s, world, at, turn);
                    if large {
                        crafts.push((Craft::Truck, at, turn));
                        s.within(mul(&place, &sized([TRUCK; 3])), |s| tractor::moving(s, load, m.roll / TRUCK));
                        below.below(at, turn, [1.36, 0.56], 0.7);
                    } else {
                        crafts.push((Craft::Cart, at, turn));
                        s.within(place, |s| vehicles::cart(s, load, m.roll));
                        below.below(at, turn, [0.95, 0.5], 0.65);
                    }
                    if signs && !self.hide_green {
                        if let Some(good) = load {
                            for k in 0..4 {
                                signals.sign(face, [at[0], at[1] + 0.53 + k as f32 * 0.26, at[2]], 0.28, good as u32 * 31 + k, [0.45, 1.0, 0.6, 1.0 - k as f32 * 0.22]);
                            }
                        }
                    } else if !signs && !self.simple {
                        let pipe = point(&place, if large { [0.50 * TRUCK, 0.70 * TRUCK, 0.0] } else { [0.27, 0.48, 0.0] });
                        smoke.puffs(face, pipe, t * 1.7 + f32::from(c) * 0.4 + f32::from(d), large, 0.3, light);
                    }
                }
                Who::Farm(_) => {
                    let Some(dot) = by.dot(at, 1.4) else { continue };
                    s.dot = dot;
                    self.farm(world, s, smoke, below, crafts, face, at, turn, m.roll, Some((t, light)), signs);
                }
                Who::Bus(_) => {
                    let Some(dot) = by.dot(at, 1.4).filter(|_| !links::buried(world, at)) else { continue };
                    s.dot = dot;
                    let place = m.place();
                    crafts.push((Craft::Omnibus, at, turn));
                    s.within(place, |s| bus::moving(s, m.roll));
                    // Who got in sits on the upper deck, as long as there is room.
                    for (h, at) in self.street.riders(m).zip(bus::SEATS) {
                        let level = world.building(h.house).map_or(1, |b| b.level);
                        let pose = Pose { deed: Deed::Sit(1.0), time: t, ..Pose::STILL };
                        s.within(mul(&place, &mul(&moved(at), &sized([0.78; 3]))), |s| actors::act(s, level, h.look, &pose));
                    }
                    if signs && !self.hide_green {
                        signals.sign(face, [at[0], at[1] + 1.03, at[2]], 0.3, 88, [0.45, 1.0, 0.6, 1.0]);
                    } else if !signs {
                        below.below(at, turn, [1.5, 0.6], 0.7);
                        if !self.simple {
                            smoke.puffs(face, point(&place, [0.52, 0.74, 0.0]), t * 1.6, true, 0.35, light);
                        }
                    }
                }
                Who::Walker(n, k) => {
                    let (Some(house), Some(dot)) = (world.building(n), by.dot(at, 0.6).filter(|_| !links::buried(world, at))) else { continue };
                    s.dot = dot;
                    let h = seed(n, k);
                    let at = [at[0] + m.beside[0], at[1], at[2] + m.beside[1]];
                    let age = if k >= HIRED { Age::Grown } else { actors::age(h) };
                    let tall = actors::height(h, age);
                    let pose = Pose {
                        deed: match m.busy {
                            Some(Busy::Talk { first, topic }) => talk(first, topic, t),
                            Some(Busy::Look) => Deed::Look,
                            None => m.tool.map_or(Deed::Free, Deed::Shoulder),
                        },
                        // Legs stand still when there is no way on.
                        step: if m.speed > 0.02 { m.roll * PACE / tall + unit(h) * 6.0 + 0.001 } else { 0.0 },
                        time: t,
                        age,
                        // Most take a lantern with them, one after the other lights it.
                        lantern: night > 0.30 + 0.35 * unit(hash(h ^ 21)) && hash(h ^ 22) % 8 < 5 && m.tool.is_none(),
                    };
                    if !self.simple {
                        below.shadow(at, 0.26 * tall);
                    }
                    let place = mul(&moved(at), &turned(1, turn));
                    if pose.lantern {
                        lamps.push(point(&place, flame(tall)));
                    }
                    s.within(place, |s| actors::act(s, house.level, h, &pose));
                    let need = house.mood < crate::rules::mood::LIFT;
                    if signs && (need || !self.hide_green) {
                        signals.sign(face, [at[0], at[1] + 0.56, at[2]], 0.2, h, if need { [1.0, 0.62, 0.12, 1.0] } else { [0.6, 1.0, 0.7, 0.9] });
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn trains(&self, world: &World, by: &Looker, s: &mut Shape, [smoke, signals, below]: [&mut Sprites; 3], crafts: &mut Vec<(Craft, V3, f32)>, face: Face, t: f32, signs: bool, light: V3) {
        for train in world.trains.iter().flatten() {
            let full = f32::from(train.count()) / f32::from(Train::space(train.large));
            let way = train.front(world.now) * if train.pulls { 1.0 } else { -1.0 };
            for p in rail::parts(world, train, world.now) {
                let Some(dot) = by.dot(p.at, 2.5) else { continue };
                s.dot = dot;
                crafts.push((p.craft, p.at, p.turn));
                let m = upon(world, p.at, p.turn, 0.4);
                s.within(m, |s| rail::moving(s, &p, way, full));
                let (long, vents): (f32, &[(V3, bool, f32)]) = match p.craft {
                    Craft::Engine => (2.4, &loco::LARGE_VENTS),
                    Craft::Tram => (1.5, &loco::SMALL_VENTS),
                    _ => (1.1, &[]),
                };
                if signs && !self.hide_green {
                    for (k, good) in p.good.iter().flat_map(|g| (0..3).map(move |k| (k, *g))) {
                        signals.sign(face, [p.at[0], p.at[1] + 0.7 + k as f32 * 0.28, p.at[2]], 0.30, good as u32 * 31 + k, [0.45, 1.0, 0.6, 1.0 - k as f32 * 0.28]);
                    }
                } else if !signs && !self.simple {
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
            s.within(m, |s| ship::propellers(s, 0, t));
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
            let m = middle(world, b);
            let berth = [m[0] + ox * 2.7, m[1] + 0.15, m[2] + oy * 2.7];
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
                Craft::Ship(look) => ship::propellers(s, *look, t),
                Craft::Omnibus => bus::moving(s, *roll),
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

/// Who of two speaks at the moment. They take turns, some speak longer.
pub(super) fn talk(first: bool, topic: u32, t: f32) -> Deed {
    let turn = hash(topic ^ floor(t / 2.7 + unit(topic)) as i32 as u32) % 2 == 0;
    if turn == first { Deed::Talk } else { Deed::Listen }
}

/// The place on a way from 0 to 1 and the direction there. Everybody keeps to
/// the right by `lane`.
pub(super) fn along(world: &World, way: &[[i32; 2]], k: f32, dir: f32, lane: f32) -> (V3, f32) {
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
    let p = [p[0] - d[1] * lane, p[1] + d[0] * lane];
    let link = [floor(p[0]) as i32, floor(p[1]) as i32];
    let link = way.iter().zip(world.on_links(way)).find(|(f, _)| **f == link).and_then(|f| f.1);
    let y = link.map_or_else(|| world.height_at(p[0], p[1]), |l| world.link_height(&l, p[0], p[1]));
    ([p[0], 0.024 + y, p[1]], atan2(-d[1], d[0]))
}
