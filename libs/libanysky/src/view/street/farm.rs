//! Tractors that plough: out of their yard, along the roads like all that
//! drives, over one field after the other and home again.
//!
//! A tractor gets on a field only after everybody there has stepped aside and
//! nobody walks across its way. Who walks looks where it is going to drive.

use super::hands::clock;
use super::ways::{doorstep, flood, route, spread, FAR};
use super::*;
use crate::rules::island::index;
use crate::rules::world::Building;
use crate::view::scene::{centre, middle, quarter_matrix};

/// Where the outer furrows begin, from the middle of a field. There is a gap
/// in the fence behind each of these corners.
const CORNER: [f32; 2] = [1.5, 1.35];
/// Fields in a second: on the way, and with the plough in the ground.
const DRIVE: f32 = 0.85;
const PLOUGH: f32 = 0.62;
/// Seconds to take coal and water in the yard.
const REST: f32 = 24.0;
/// So many seconds before it comes people step aside.
const WARN: f32 = 11.0;
/// Where it stands in its yard.
const PARK: [f32; 2] = [0.2, 0.98];

/// The next part of its way.
struct Leg {
    /// Where to, or home.
    acre: Option<u16>,
    path: Rc<Path>,
    /// Fields it crosses before it is on the road, and after that.
    first: Vec<u16>,
    then: Vec<u16>,
    /// Steps along the way: on the road, where it waits before it turns off
    /// the road, and where it begins to plough. Without a road the first two are 0.
    leaves: f32,
    halt: f32,
    rows: f32,
    /// It may turn off the road.
    goes: bool,
}

pub struct Tractor {
    pub yard: u16,
    pub at: V3,
    pub turn: f32,
    pub roll: f32,
    /// The field it stands or ploughs on.
    pub place: Option<u16>,
    /// It is on its way, as one of those on the road.
    pub drives: bool,
    since: u64,
    /// Fields that are done in this round.
    done: Vec<u16>,
    leg: Option<Leg>,
    /// Seconds it has waited for people.
    waits: f32,
    /// These fields are its own for now.
    claims: Vec<u16>,
}

/// What others have to know about a tractor to keep out of its way.
pub(super) struct Ahead {
    at: V3,
    turn: f32,
    /// Its way from here to where it may go for now, and where it ploughs.
    way: Option<(Rc<Path>, f32, f32, f32)>,
}

/// Whether somebody at `p` is hit by a tractor there.
fn hits(p: V3, at: V3, turn: f32) -> bool {
    let d = [p[0] - at[0], p[2] - at[2]];
    if d[0].abs() > 1.1 || d[1].abs() > 1.1 {
        return false;
    }
    let (along, side) = (d[0] * cos(turn) - d[1] * sin(turn), d[0] * sin(turn) + d[1] * cos(turn));
    along < 0.78 && along > -0.85 && side.abs() < 0.32
}

/// Whether one may walk on from `way` to `end` now.
pub(super) fn clear(tractors: &[Ahead], path: &Path, way: f32, end: f32, pace: f32) -> bool {
    let steps = ((end - way) / pace / 0.3) as u32 + 2;
    (0..=steps).all(|k| {
        let t = k as f32 * 0.3;
        let p = path.at((way + t * pace).min(end)).at;
        tractors.iter().all(|a| match &a.way {
            None => !hits(p, a.at, a.turn),
            // While it ploughs one knows where it is at any time.
            Some((path, way, until, rows)) if way >= rows => {
                // It may be a little early or late.
                [-0.25f32, 0.0, 0.25].iter().all(|d| { let s = path.at((way + t * PLOUGH + d).clamp(0.0, *until)); !hits(p, s.at, s.turn) })
            }
            // Others may hold it up, so its whole way has to be free.
            Some((path, way, until, _)) => ((way / GAP) as usize..=(until / GAP) as usize).step_by(2).all(|i| { let s = path.at(i as f32 * GAP); !hits(p, s.at, s.turn) }),
        })
    })
}

/// The furrows of a field from the corner where it gets in, to the middle of the last one.
fn rows(b: &Building, corner: [f32; 2]) -> Vec<[f32; 2]> {
    let m = centre(b);
    let s = [if corner[0] < m[0] { -1.0 } else { 1.0 }, if corner[1] < m[2] { -1.0 } else { 1.0 }];
    let mut line = Vec::new();
    for row in 0..4 {
        let z = s[1] * (1.35 - 0.9 * row as f32);
        let x = s[0] * if row % 2 == 0 { CORNER[0] } else { -CORNER[0] };
        line.push([m[0] + x, m[2] + z]);
        line.push([m[0] + if row < 3 { -x } else { 0.0 }, m[2] + z]);
    }
    line
}

/// From where it stands on a field to one of its corners. It cannot turn round
/// on the spot. `ahead`: 1 if it looks to +x, else -1.
fn off_row(b: &Building, at: V3, ahead: f32, corner: [f32; 2]) -> Vec<[f32; 2]> {
    let m = centre(b);
    let (x, z) = (m[0] + ahead * CORNER[0], at[2]);
    let mut line = vec![[at[0], z], [x, z]];
    if (corner[0] - m[0]) * ahead < 0.0 {
        // One furrow back to the other side.
        let z = z + if z > m[2] { -0.9 } else { 0.9 };
        line.extend([[x, z], [m[0] - ahead * CORNER[0], z]]);
    }
    line.push(corner);
    line
}

fn long(line: &[[f32; 2]]) -> f32 {
    line.windows(2).map(|w| (w[0][0] - w[1][0]).abs() + (w[0][1] - w[1][1]).abs()).sum()
}

impl Tractor {
    /// Keep field work and the turn off the road in sync with a longer drive.
    pub(super) fn divert(&mut self, path: Rc<Path>, changes: &[works::Change]) {
        if let Some(leg) = &mut self.leg {
            leg.path = path;
            for post in [&mut leg.leaves, &mut leg.halt, &mut leg.rows] {
                if post.is_finite() {
                    *post = works::moved_step((*post / GAP + 0.5) as usize, changes) as f32 * GAP;
                }
            }
        }
    }

    /// On foot one may be on its fields, but not in its way.
    pub fn claims(&self, acre: u16) -> bool {
        self.claims.contains(&acre)
    }

    fn parked(world: &World, yard: u16) -> Option<(V3, f32)> {
        let b = world.building(yard)?;
        let (m, turn) = (middle(world, b), quarter_matrix(b.turn));
        Some((add([m[0], m[1] + 0.1, m[2]], direction(&turn, [PARK[0], 0.0, PARK[1]])), -f32::from(b.turn) * PI / 2.0))
    }

    /// The road beside the yard where it gets out.
    fn door(world: &World, yard: u16) -> Option<([i32; 2], Vec<[f32; 2]>)> {
        let b = world.building(yard)?;
        ways::beside(world, b).map(|f| (f, doorstep(b, PARK, 0.9, f))).min_by(|a, b| long(&a.1).total_cmp(&long(&b.1)))
    }

    /// The way from here to a field or home, and how long it is.
    fn way(&self, world: &World, to: Option<u16>) -> Option<(f32, Leg)> {
        // Where it gets on the road from here: the field there, the line to it, other fields on it.
        let mut starts: Vec<([i32; 2], Vec<[f32; 2]>, Vec<u16>)> = Vec::new();
        let ahead = if cos(self.turn) < 0.0 { -1.0 } else { 1.0 };
        let mut best: Option<(f32, Vec<[f32; 2]>, Vec<[i32; 2]>, Vec<[f32; 2]>, [Vec<u16>; 2])> = None;
        let mut none = true;
        let mut offer = |cost: f32, from: Vec<[f32; 2]>, way: Vec<[i32; 2]>, to: Vec<[f32; 2]>, over: [Vec<u16>; 2]| {
            none = false;
            if best.as_ref().is_none_or(|b| cost < b.0) {
                best = Some((cost, from, way, to, over));
            }
        };
        match self.place {
            Some(here) => {
                let b = world.building(here)?;
                let net = spread(world, here, CORNER);
                starts.extend(net.accesses(world).into_iter().take(6).map(|a| {
                    let mut line = off_row(b, self.at, ahead, a.line[0]);
                    line.extend_from_slice(&a.line[1..]);
                    (a.road, line, a.over)
                }));
                if let Some(to) = to {
                    // Straight across, if the fields lie side by side.
                    for (corners, over) in spread(world, to, CORNER).from_field(here) {
                        let mut line = off_row(b, self.at, ahead, corners[0]);
                        line.extend_from_slice(&corners[1..]);
                        let end = line.pop()?;
                        offer(long(&line) + long(&[line[line.len() - 1], end]), line, Vec::new(), rows(world.building(to)?, end), [over, Vec::new()]);
                    }
                }
            }
            None => starts.extend(Tractor::door(world, self.yard).map(|d| (d.0, d.1, Vec::new()))),
        }
        // Where it leaves the road again.
        let ends: Vec<([i32; 2], Vec<[f32; 2]>, Vec<u16>)> = match to {
            Some(to) => {
                let b = world.building(to)?;
                spread(world, to, CORNER).accesses(world).into_iter().take(6).map(|a| {
                    let mut line: Vec<[f32; 2]> = a.line.iter().skip(1).rev().copied().collect();
                    line.extend(rows(b, a.line[0]));
                    (a.road, line, a.over)
                }).collect()
            }
            None => Tractor::door(world, self.yard).map(|d| (d.0, d.1.into_iter().rev().collect(), Vec::new())).into_iter().collect(),
        };
        for end in &ends {
            let far = flood(world, end.0, FAR - 1);
            for start in &starts {
                let d = far[index(start.0[0], start.0[1])];
                if d != FAR {
                    if let Some(way) = route(world, &far, start.0) {
                        offer(f32::from(d) + long(&start.1) + long(&end.1), start.1.clone(), way, end.1.clone(), [start.2.clone(), end.2.clone()]);
                    }
                }
            }
        }
        if none {
            // No road at all, as with drones: over the meadows.
            let (from, over) = match self.place {
                Some(here) => (vec![[self.at[0], self.at[2]], [self.at[0] + ahead * CORNER[0], self.at[2]]], vec![here]),
                None => (vec![[self.at[0], self.at[2]]], Vec::new()),
            };
            let (line, into) = match to {
                Some(to) => {
                    let b = world.building(to)?;
                    let m = centre(b);
                    let corner = [0, 2].map(|k| m[k] + CORNER[k / 2] * if self.at[k] < m[k] { -1.0 } else { 1.0 });
                    (rows(b, corner), vec![to])
                }
                None => { let p = Tractor::parked(world, self.yard)?.0; (vec![[p[0], p[2]]], Vec::new()) }
            };
            best = Some((0.0, from, Vec::new(), line, [[over, into].concat(), Vec::new()]));
        }
        let (cost, from, way, line, [first, then]) = best?;
        let path = Path::drive(world, &from, &way, &line, TRACTOR);
        let begin = if to.is_some() { let n = line.len(); path.posts([line[n.saturating_sub(8)]].iter())[0] } else { f32::INFINITY };
        let on = |s: &Spot| road(world, [floor(s.at[0]) as i32, floor(s.at[2]) as i32]);
        let leaves = path.spots.iter().position(on).unwrap_or(0);
        let last = path.spots.iter().rposition(on).unwrap_or(0);
        // A place on the road where it is in nobody's way, a little before it turns.
        let halt = (leaves..last.saturating_sub(9)).rev().find(|i| path.waits(*i) && on(&path.spots[*i])).unwrap_or(leaves);
        Some((cost, Leg { acre: to, path: Rc::new(path), first, then, leaves: leaves as f32 * GAP, halt: halt as f32 * GAP, rows: begin, goes: way.is_empty() || to.is_none() }))
    }
}

/// Whether it has fuel, and it is a good time to work.
fn works(world: &World, yard: u16) -> bool {
    world.storm == 0 && (-0.01..0.45).contains(&clock(world)) && world.building(yard).is_some_and(|b| b.on && b.work.is_some())
}

/// The fields of this yard.
fn fields(world: &World, yard: u16) -> Vec<u16> {
    world.building(yard).map_or(Vec::new(), |b| b.near.iter().copied().filter(|a| world.building(*a).is_some_and(|a| a.kind == Kind::Acre && a.on)).collect())
}

impl Street {
    /// After something was built: a tractor for each yard. Who has lost the
    /// road or the field below it is back in the yard.
    pub(super) fn drivers(&mut self, world: &World) {
        let mut old = core::mem::take(&mut self.tractors);
        for (yard, _) in world.all().filter(|(_, b)| b.kind == Kind::TractorYard) {
            let Some((at, turn)) = Tractor::parked(world, yard) else { continue };
            let acre = |a: &u16| world.building(*a).is_some_and(|b| b.kind == Kind::Acre);
            let kept = old.iter().position(|t| t.yard == yard).map(|i| old.swap_remove(i)).filter(|t| {
                t.place.iter().all(acre) && (t.place.is_some() || t.drives || (t.at[0] - at[0]).abs() + (t.at[2] - at[2]).abs() < 0.1)
                    && t.leg.as_ref().is_none_or(|l| l.first.iter().chain(&l.then).all(acre) && l.path.fields.iter().all(|f| road(world, *f)))
            });
            let tractor = match kept {
                Some(mut t) => {
                    if !t.drives {
                        // There may be a better way now.
                        t.leg = None;
                    }
                    t
                }
                None => {
                    self.dismiss(Who::Farm(yard));
                    Tractor { yard, at, turn, roll: 0.0, place: None, drives: false, since: world.now.saturating_sub(15_000), done: Vec::new(), leg: None, waits: 0.0, claims: Vec::new() }
                }
            };
            self.tractors.push(tractor);
        }
        for t in old {
            self.dismiss(Who::Farm(t.yard));
        }
    }

    /// After a jump in time: by day on its first field.
    pub(super) fn place_tractors(&mut self, world: &World) {
        for t in self.tractors.iter_mut() {
            let Some((at, turn)) = Tractor::parked(world, t.yard) else { continue };
            (t.at, t.turn, t.place, t.drives, t.leg, t.waits) = (at, turn, None, false, None, 0.0);
            t.claims.clear();
            t.done.clear();
            if let Some((a, b)) = fields(world, t.yard).first().filter(|_| works(world, t.yard)).and_then(|a| Some((*a, world.building(*a)?))) {
                let m = middle(world, b);
                (t.at, t.turn, t.place) = ([m[0], m[1] + 0.055, m[2] - 1.35], 0.0, Some(a));
                t.claims.push(a);
                t.done.push(a);
            }
        }
    }

    /// Where all tractors are and go.
    pub(super) fn ahead(&self) -> Vec<Ahead> {
        self.tractors.iter().map(|t| {
            let m = self.movers.iter().find(|m| t.drives && m.who == Who::Farm(t.yard));
            let way = m.zip(t.leg.as_ref()).map(|(m, l)| (l.path.clone(), m.way, if l.goes { (l.path.len() - 1) as f32 * GAP } else { l.halt }, l.rows));
            Ahead { at: m.map_or(t.at, |m| m.at), turn: m.map_or(t.turn, |m| m.turn), way }
        }).collect()
    }

    /// Whether nobody works on these fields or walks where the tractor goes.
    /// `brave`: it has waited for a long time, and those who stand there have to jump.
    fn empty(&self, world: &World, acres: &[u16], path: &Path, from: f32, to: f32, brave: bool) -> bool {
        if on_fields(&self.hands, acres).any(|h| h.aside < 1.0) {
            return false;
        }
        let spots: Vec<Spot> = ((from / GAP) as usize..=(to / GAP) as usize).step_by(2).map(|i| path.at(i as f32 * GAP)).collect();
        self.hands.iter().filter_map(|h| self.movers.iter().find(|m| m.who == h.who() && m.out)).all(|m| {
            let Some(way) = &m.path else { return true };
            let end = m.posts.first().copied().unwrap_or((way.len() - 1) as f32 * GAP);
            if brave && m.speed < 0.01 {
                return true;
            }
            ((m.way / GAP) as usize..=(end.max(m.way) / GAP) as usize).step_by(2).map(|i| way.at(i as f32 * GAP).at).chain([m.at]).all(|p| {
                road(world, [floor(p[0]) as i32, floor(p[2]) as i32]) || !spots.iter().any(|s| hits(p, s.at, s.turn))
            })
        })
    }

    /// `looks`: also decide where to go next.
    pub(super) fn plough(&mut self, world: &World, looks: bool, dt: f32) {
        for i in 0..self.tractors.len() {
            let who = Who::Farm(self.tractors[i].yard);
            if self.tractors[i].drives {
                self.drive(world, i, who, looks, dt);
                continue;
            }
            let t = &mut self.tractors[i];
            let rests = t.place.is_none() && world.now.saturating_sub(t.since) as f32 / 1000.0 < REST;
            if t.leg.is_none() {
                if !looks || rests {
                    continue;
                }
                let goes = works(world, t.yard);
                let mut best: Option<(f32, Leg)> = None;
                if goes {
                    for a in fields(world, t.yard).into_iter().filter(|a| !t.done.contains(a)) {
                        if let Some(way) = t.way(world, Some(a)).filter(|w| best.as_ref().is_none_or(|b| w.0 < b.0)) {
                            best = Some(way);
                        }
                    }
                }
                if best.is_none() {
                    // This round is over.
                    t.done.clear();
                    if t.place.is_some() {
                        best = t.way(world, None);
                    }
                }
                let Some((_, leg)) = best else { continue };
                // People have to know in time.
                t.claims.extend_from_slice(&leg.first);
                t.waits = 0.0;
                t.leg = Some(leg);
            }
            let t = &mut self.tractors[i];
            t.waits += dt;
            let Some(leg) = &t.leg else { continue };
            let (path, until) = (leg.path.clone(), if leg.goes && leg.then.is_empty() && leg.acre.is_some() { (leg.path.len() - 1) as f32 * GAP } else { leg.leaves });
            // In the yard there is a turntable.
            let to = path.spots[0].turn;
            t.turn = meet::turn_to(t.turn, to, 1.2 * dt);
            let d = (to - t.turn) / TAU;
            if !looks || (d - floor(d + 0.5)).abs() > 0.01 {
                continue;
            }
            let (acres, brave, roll, goes, at) = (leg.first.clone(), t.waits > 40.0, t.roll, leg.goes, t.at);
            if !self.empty(world, &acres, &path, 0.0, until, brave) {
                continue;
            }
            self.ids = if self.ids >= WORKS - 1 { 1 } else { self.ids + 1 };
            let mut m = Mover::new(who, self.ids, TRACTOR);
            (m.pace, m.roll, m.at) = (DRIVE, roll, at);
            m.halt = (!goes).then_some(leg_halt(&self.tractors[i]));
            if m.enter(&mut self.grid, path, 0) {
                self.movers.push(m);
                (self.tractors[i].drives, self.tractors[i].waits) = (true, 0.0);
            }
        }
    }

    /// One step for a tractor that is on its way.
    fn drive(&mut self, world: &World, i: usize, who: Who, looks: bool, dt: f32) {
        let Some(k) = self.movers.iter().position(|m| m.who == who) else {
            (self.tractors[i].drives, self.tractors[i].leg) = (false, None);
            return;
        };
        let t = &mut self.tractors[i];
        let Some(leg) = &mut t.leg else { return };
        let m = &mut self.movers[k];
        (t.at, t.turn, t.roll) = (m.at, m.turn, m.roll);
        let end = (leg.path.len() - 1) as f32 * GAP;
        if !m.out {
            // There, or others were in its way for too long.
            let there = m.way >= end - 0.1;
            t.place = if there { leg.acre } else { None };
            t.claims.clear();
            if let Some(a) = t.place {
                t.claims.push(a);
                t.done.push(a);
            } else if let Some((at, turn)) = Tractor::parked(world, t.yard).filter(|_| !there) {
                (t.at, t.turn) = (at, turn);
            }
            (t.drives, t.leg, t.since, t.waits) = (false, None, world.now, 0.0);
            self.dismiss(who);
            return;
        }
        m.pace = if m.way >= leg.rows { PLOUGH } else { DRIVE };
        t.claims.clear();
        if m.way < leg.leaves + 1.0 || leg.then.is_empty() {
            // The fields behind it are free again.
            t.claims.extend(leg.first.iter().filter(|a| m.way < leg.rows + 1.0 || Some(**a) == leg.acre));
        }
        let soon = m.way > leg.halt - WARN * DRIVE;
        if soon {
            t.claims.extend(leg.then.iter().filter(|a| m.way < leg.rows + 1.0 || Some(**a) == leg.acre));
        }
        if leg.goes {
            m.halt = None;
            return;
        }
        m.halt = Some(leg.halt);
        if m.way < leg.halt - 1.0 {
            t.waits = 0.0;
            return;
        }
        t.waits += dt;
        if looks || t.waits == dt {
            let (path, acres, from, brave) = (leg.path.clone(), leg.then.clone(), leg.halt, t.waits > 30.0);
            if self.empty(world, &acres, &path, from, end, brave) {
                if let Some(leg) = &mut self.tractors[i].leg {
                    leg.goes = true;
                }
                self.movers[k].halt = None;
            }
        }
    }
}

fn leg_halt(t: &Tractor) -> f32 {
    t.leg.as_ref().map_or(0.0, |l| l.halt)
}

fn on_fields<'a>(hands: &'a [Hand], acres: &'a [u16]) -> impl Iterator<Item = &'a Hand> {
    acres.iter().flat_map(move |a| on_field(hands, *a))
}
