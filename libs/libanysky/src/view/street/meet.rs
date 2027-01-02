//! People on foot who stop: two who meet on the pavement and talk, and those
//! who step aside to a fountain or a statue, look at it and find company.
//!
//! Who steps aside gives back the road and takes it again before the way goes
//! on, so nobody has to drive around them.

use super::*;
use crate::view::scene::middle;

/// What somebody does who does not walk on.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Busy {
    /// Looks up at what stands there.
    Look,
    /// Both who talk have the same `topic`, and only one of them is the `first`.
    Talk { first: bool, topic: u32 },
}

pub(super) struct Stop {
    /// Where the way was left, and where one stands.
    from: V3,
    spot: V3,
    /// Where one looks if there is nobody to talk to.
    view: V3,
    gone: f32,
    back: bool,
    /// Seconds to stay.
    left: f32,
    /// Beside the road. Else on the pavement with somebody at `view`.
    aside: bool,
    company: bool,
}

/// Somebody who stands or is about to.
pub(super) struct Stand {
    id: u16,
    spot: V3,
    there: bool,
}

/// How far apart two stand who talk.
const TALK: f32 = 0.42;

fn apart(a: V3, b: V3) -> f32 {
    sqrt((a[0] - b[0]) * (a[0] - b[0]) + (a[2] - b[2]) * (a[2] - b[2]))
}

fn heading(from: V3, to: V3) -> f32 {
    atan2(-(to[2] - from[2]), to[0] - from[0])
}

pub(super) fn turn_to(now: f32, goal: f32, most: f32) -> f32 {
    let d = goal - now;
    now + (d - TAU * floor(d / TAU + 0.5)).clamp(-most, most)
}

/// The field below.
fn below(p: V3) -> [i32; 2] {
    [floor(p[0]) as i32, floor(p[2]) as i32]
}

/// Places in front of a monument, where one gets straight from the pavement:
/// along its side and how deep. Neighbours see each other.
fn places(side: i32) -> &'static [[f32; 2]] {
    if side >= 2 { &[[-0.88, 0.38], [-0.62, 0.12], [0.62, 0.12], [0.88, 0.38]] } else { &[[-0.19, 0.07], [0.19, 0.07]] }
}

/// Nobody walks further for a look at something, in fields.
const STROLL: usize = 32;

/// The way from each house to a monument near it, if there is one, and which.
/// It takes some searching, so it is done only after something was built.
pub(super) fn sights(world: &World) -> Vec<(u16, Vec<[i32; 2]>, u16)> {
    let list: Vec<_> = world.all().filter(|(_, b)| b.kind.decoration()).collect();
    world.all().filter(|(_, b)| b.kind == Kind::House).filter_map(|(n, house)| {
        let mut near: Vec<(u32, u16)> = list.iter().filter(|(_, b)| crate::rules::mood::apart(house, b) <= b.kind.reach()).map(|(to, _)| (hash(seed(n, 1) ^ u32::from(*to)), *to)).collect();
        // Each house has its own favourite.
        near.sort_unstable();
        near.into_iter().find_map(|(_, to)| Some((n, walk(world, n, to)?, to)))
    }).collect()
}

/// The shortest way along the roads from one building to another.
pub(super) fn walk(world: &World, from: u16, to: u16) -> Option<Vec<[i32; 2]>> {
    // Each field with the one before it in this list.
    let mut seen: Vec<([i32; 2], usize, usize)> = world.building(from)?.around().filter(|a| road(world, a.0)).map(|a| (a.0, usize::MAX, 1)).collect();
    let goal = world.building(to)?;
    let mut i = 0;
    while let Some(&([x, y], _, far)) = seen.get(i) {
        if goal.around().any(|a| a.0 == [x, y]) {
            let mut way = Vec::new();
            let mut at = i;
            while let Some(&(f, before, _)) = seen.get(at) {
                way.push(f);
                at = before;
            }
            way.reverse();
            return Some(way);
        }
        for d in AROUND {
            let f = [x + d[0], y + d[1]];
            if far < STROLL && road(world, f) && !seen.iter().any(|s| s.0 == f) {
                seen.push((f, i, far + 1));
            }
        }
        i += 1;
    }
    None
}

impl Mover {
    /// Whether it may stop here at all.
    fn idle(&self) -> bool {
        let i = (self.way / GAP) as usize;
        matches!(self.who, Who::Walker(..)) && self.out && self.stop.is_none() && self.speed > 0.05 && self.path.as_ref().is_some_and(|p| p.waits(i) && p.waits(i + 1))
    }

    /// Step aside if there is something to see and a free place.
    pub(super) fn visit(&mut self, world: &World, stands: &mut Vec<Stand>) {
        if world.storm > 0 || self.seen > 0.0 || !self.idle() {
            return;
        }
        let (p, [x, y]) = (self.at, below(self.at));
        for d in AROUND {
            let (dx, dz) = (d[0] as f32, d[1] as f32);
            if (p[0] - x as f32 - 0.5) * dx + (p[2] - y as f32 - 0.5) * dz < 0.3 {
                continue;
            }
            let Some(b) = world.field(x + d[0], y + d[1]).building.checked_sub(1).and_then(|n| world.building(n)).filter(|b| b.kind.decoration()) else { continue };
            let m = middle(world, b);
            let half = b.size().map(|v| v as f32 / 2.0);
            let deep = if d[0] != 0 { half[0] } else { half[1] };
            let u = (p[0] - m[0]) * -dz + (p[2] - m[2]) * dx;
            let Some([a, k]) = places(b.size()[0]).iter().find(|q| (q[0] - u).abs() <= GAP / 2.0) else { continue };
            let spot = [m[0] - dx * (deep - k) - dz * a, m[1] + 0.1, m[2] - dz * (deep - k) + dx * a];
            if stands.iter().any(|s| apart(s.spot, spot) < 0.1) {
                continue;
            }
            // Company is more interesting than bronze.
            let company = stands.iter().any(|s| apart(s.spot, spot) < TALK);
            let h = hash(u32::from(self.id) * 7919 ^ (world.now / 64) as u32);
            if unit(h) < if company { 0.75 } else { 0.28 } {
                self.stop = Some(Stop { from: p, spot, view: m, gone: 0.0, back: false, left: 14.0 + 22.0 * unit(hash(h)), aside: true, company: false });
                stands.push(Stand { id: self.id, spot, there: false });
                return;
            }
        }
    }

    /// One step in time for somebody who has stopped.
    pub(super) fn pause(&mut self, world: &World, grid: &mut Grid, stands: &[Stand], dt: f32) {
        let Some(mut stop) = self.stop.take() else { return };
        self.busy = None;
        self.wait = 0.0;
        let far = apart(stop.from, stop.spot);
        let gone = !world.field(below(stop.spot)[0], below(stop.spot)[1]).building.checked_sub(1).and_then(|n| world.building(n)).is_some_and(|b| b.kind.decoration());
        let here = (self.way / GAP) as usize;
        let walk = self.pace * dt;
        if !stop.back && stop.gone < far {
            stop.gone = (stop.gone + walk).min(far);
            self.stride(&stop, far, heading(stop.from, stop.spot), dt);
            if stop.gone >= far {
                grid.release(self);
            }
        } else if stop.back {
            stop.gone = (stop.gone - walk).max(0.0);
            self.stride(&stop, far, heading(stop.spot, stop.from), dt);
            if stop.gone <= 0.0 {
                self.seen = 20.0 + 25.0 * unit(hash(u32::from(self.id) ^ world.now as u32));
                return;
            }
        } else {
            self.speed = 0.0;
            stop.left -= dt;
            let id = self.id;
            let near = |p: V3, r: f32| stands.iter().filter(move |s| s.id != id && s.there && apart(s.spot, p) < r).min_by(|a, b| apart(a.spot, p).total_cmp(&apart(b.spot, p)));
            let mate = if stop.aside { near(stop.spot, TALK) } else { near(stop.view, 0.1) }.map(|s| s.spot);
            if let Some(mate) = mate {
                if !stop.company && stop.aside {
                    stop.left = stop.left.max(12.0);
                }
                let me = stop.spot;
                let topic = hash((me[0] + mate[0]).to_bits() ^ (me[2] + mate[2]).to_bits().rotate_left(13));
                self.busy = Some(Busy::Talk { first: (me[0], me[2]) < (mate[0], mate[2]), topic });
            } else if stop.aside {
                self.busy = Some(Busy::Look);
            } else if stop.company {
                // The other one has gone.
                stop.left = stop.left.min(0.4);
            }
            stop.company = mate.is_some();
            self.turn = turn_to(self.turn, heading(stop.spot, mate.unwrap_or(stop.view)), 4.0 * dt);
            if stop.aside {
                if stop.left <= 0.0 || gone {
                    // Back only if there is room on the pavement.
                    let Some(path) = self.path.clone() else { return };
                    let cells = [path.cells(here), path.cells(here + 1)].concat();
                    if grid.free(self, &cells).is_ok() {
                        self.upto = here + 1;
                        grid.hold(self);
                        stop.back = true;
                        self.busy = None;
                    }
                }
            } else if stop.left <= 0.0 || self.held.iter().any(|c| !matches!(grid.claims[*c as usize], NOBODY | CROWD)) {
                self.busy = None;
                self.calm = 15.0 + 25.0 * unit(hash(u32::from(self.id) ^ world.now as u32));
                return;
            }
        }
        self.at[1] = world.height_at(self.at[0], self.at[2]) + if road(world, below(self.at)) { 0.024 } else { 0.1 };
        self.stop = Some(stop);
    }

    fn stride(&mut self, stop: &Stop, far: f32, goal: f32, dt: f32) {
        self.at = mix3(stop.from, stop.spot, stop.gone / far.max(1e-3));
        self.turn = turn_to(self.turn, goal, 7.0 * dt);
        self.speed = self.pace;
        self.roll += self.pace * dt;
    }
}

impl Street {
    /// Two who come towards each other may stop and talk. Gives who stands where.
    pub(super) fn greet(&mut self, world: &World, dt: f32) -> Vec<Stand> {
        for m in self.movers.iter_mut() {
            (m.calm, m.seen) = ((m.calm - dt).max(0.0), (m.seen - dt).max(0.0));
        }
        if world.storm == 0 {
            let mut idle: Vec<usize> = (0..self.movers.len()).filter(|i| self.movers[*i].calm <= 0.0 && self.movers[*i].idle()).collect();
            idle.sort_by(|a, b| self.movers[*a].at[0].total_cmp(&self.movers[*b].at[0]));
            for (k, &i) in idle.iter().enumerate() {
                for &j in &idle[k + 1..] {
                    let (a, b) = (&self.movers[i], &self.movers[j]);
                    if b.at[0] - a.at[0] > 0.30 {
                        break;
                    }
                    let (far, ahead) = (apart(a.at, b.at), heading(a.at, b.at));
                    // Face to face, neither beside nor already past each other.
                    if a.stop.is_some() || b.stop.is_some() || !(0.18..0.30).contains(&far) || cos(a.turn - ahead) < 0.95 || cos(b.turn - ahead) > -0.95 {
                        continue;
                    }
                    let h = hash(u32::from(a.id) * 331 ^ u32::from(b.id) * 7919 ^ (world.now / 64) as u32);
                    let (p, q) = (a.at, b.at);
                    let left = 6.0 + 11.0 * unit(hash(h));
                    for (m, me, other) in [(i, p, q), (j, q, p)] {
                        let m = &mut self.movers[m];
                        if unit(h) < 0.45 {
                            m.stop = Some(Stop { from: me, spot: me, view: other, gone: 0.0, back: false, left, aside: false, company: false });
                        } else {
                            m.calm = 4.0;
                        }
                    }
                }
            }
        }
        self.movers.iter().filter_map(|m| m.stop.as_ref().map(|s| Stand { id: m.id, spot: s.spot, there: !s.back && s.gone >= apart(s.from, s.spot) })).collect()
    }
}
