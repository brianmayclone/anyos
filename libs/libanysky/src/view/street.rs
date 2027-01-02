//! Traffic on the roads. The rules say which cart is on which errand; here
//! every cart and everybody on foot finds a way there without running over
//! others.
//!
//! Who moves holds the cells of the road below and ahead of it. Nobody enters
//! a cell that somebody else holds. Junctions, crossings and the turn at the
//! end of an errand are taken as a whole with room behind them, or one waits
//! before them. So they never block each other in the middle.

mod farm;
mod hands;
mod meet;
mod pupils;
mod ways;
mod wide;
mod works;

use alloc::rc::Rc;
use alloc::vec;
use alloc::vec::Vec;

pub use super::lanes::Body;
pub use farm::Tractor;
pub use hands::{on_field, Hand, State, HIRED, LEAVE};
pub use meet::Busy;
use meet::{Stand, Stop};
use super::actors;
use super::motion::Age;
use super::lanes::{cover, field_of, open, road, walks, Path, Spot, Yard, CELLS, GAP};
use crate::math::*;
use crate::rules::carts::{Cart, Trip, LOADING};
use crate::rules::island::{place, Top, AROUND};
use crate::rules::mood::comforts;
use crate::rules::rails::Train;
use crate::rules::{Good, Kind, World};

const WAGON: Body = Body { ahead: 0.40, back: 0.40, side: 0.165 };
const TRACTOR: Body = Body { ahead: 0.60, back: 0.68, side: 0.183 };
const OMNIBUS: Body = Body { ahead: 0.66, back: 0.72, side: 0.183 };
const PERSON: Body = Body { ahead: 0.07, back: 0.07, side: 0.07 };

/// The steam roller with all the road it rolls to and fro on.
const ROLLER: Body = Body { ahead: 1.0, back: 0.85, side: 0.18 };

/// Seconds a cart stands to be unloaded.
const UNLOAD: f32 = 0.8;
/// After so many seconds without any way on it goes home. This should not happen.
const LOST: f32 = 45.0;
/// The same if carts wait for each other in a ring.
const RING: f32 = 3.0;
/// Nobody takes more steps at once, not even on a square.
const MOST: usize = 90;
/// Seconds before a train that nobody starts to cross: by cart, and
/// on foot or with the long and slow omnibus.
const TRAIN: [f32; 2] = [1.5, 3.2];
/// Fields around a train that is about to leave where nobody starts to cross.
const NEAR: i32 = 5;

const NOBODY: u16 = 0;
/// Holds cells for what others put on the road.
const THING: u16 = u16::MAX;
/// A repair closes both lanes until the crew leaves.
const WORKS: u16 = u16::MAX - 2;
/// A large dump truck comes along here.
const LARGE: u16 = u16::MAX - 3;
/// Waits for cells in the name of all who walk.
const CROWD: u16 = u16::MAX - 1;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Who {
    /// Depot and number of the cart.
    Cart(u16, u8),
    /// House and number of the resident.
    Walker(u16, u32),
    /// The omnibus of this yard.
    Bus(u16),
    /// The tractor of this yard that ploughs.
    Farm(u16),
}

/// An errand as the rules began it.
struct Errand {
    other: u16,
    until: u64,
    /// Fields in a second.
    pace: f32,
    /// What it brings back, once that is known.
    back: Option<(Good, u16)>,
    rest: f32,
    /// The route of the rules that was looked at last.
    route: u32,
}

pub struct Mover {
    pub who: Who,
    pub at: V3,
    pub turn: f32,
    /// How much it goes up ahead.
    pub rise: f32,
    pub load: Option<Good>,
    /// The way it has gone, for wheels and legs.
    pub roll: f32,
    pub speed: f32,
    pub body: Body,
    /// On an errand or a walk, not in the yard.
    pub out: bool,
    /// What somebody on foot does who stands.
    pub busy: Option<Busy>,
    /// How far it is beside the line: on foot to get past others, on wheels
    /// to let a large truck through.
    pub beside: [f32; 2],
    /// On the shoulder of somebody on the way to a field: a hoe, or a scythe.
    pub tool: Option<bool>,
    /// Where the omnibus has to stop, and for how long it has stood there.
    halt: Option<f32>,
    rest: f32,
    /// Where somebody has to look out for tractors, and at last where that ends.
    posts: Vec<f32>,
    stop: Option<Stop>,
    /// Seconds without any wish to talk, and to look at monuments.
    calm: f32,
    seen: f32,
    id: u16,
    path: Option<Rc<Path>>,
    errand: Option<Errand>,
    pace: f32,
    way: f32,
    /// All steps up to this one are its own.
    upto: usize,
    wait: f32,
    /// Who stands in its way.
    by: u16,
    held: Vec<u16>,
}

struct Grid {
    /// Who drives here, and how many walk here.
    cars: Vec<u16>,
    feet: Vec<u16>,
    /// Who has waited for this cell for a long time.
    claims: Vec<u16>,
    claimed: Vec<u16>,
    /// Crossings, and in how many seconds a train is there.
    trains: Vec<([i32; 2], f32)>,
    closed: Vec<[i32; 2]>,
}

pub struct Street {
    pub movers: Vec<Mover>,
    grid: Grid,
    now: Option<u64>,
    seen: u32,
    looked: u64,
    ids: u16,
    things: Vec<u16>,
    /// The way from a house to a monument, and which one that is.
    sights: Vec<(u16, Vec<[i32; 2]>, u16)>,
    pupils: pupils::Journeys,
    /// Who works on the fields, and when somebody last looked for more of them.
    pub hands: Vec<Hand>,
    pub tractors: Vec<Tractor>,
    hired: u64,
    /// Fields that large trucks use for the land being filled. No omnibus there.
    hauled: Vec<[i32; 2]>,
    /// How many gave up on their way. For tests.
    pub lost: u32,
    /// How often a large truck touched somebody. For tests.
    pub caught: u32,
}

impl Default for Street {
    fn default() -> Street {
        let all = CELLS * CELLS;
        let grid = Grid { cars: vec![NOBODY; all], feet: vec![0; all], claims: vec![NOBODY; all], claimed: Vec::new(), trains: Vec::new(), closed: Vec::new() };
        Street { movers: Vec::new(), grid, now: None, seen: 0, looked: 0, ids: 0, things: Vec::new(), sights: Vec::new(), pupils: pupils::Journeys::default(), hands: Vec::new(), tractors: Vec::new(), hired: 0, hauled: Vec::new(), lost: 0, caught: 0 }
    }
}

impl Grid {
    /// Whether `m` may take these cells, or else who is there. Who stands in
    /// the way of somebody waiting may pass: that clears it.
    fn free(&self, m: &Mover, cells: &[u16]) -> Result<(), u16> {
        let walks = matches!(m.who, Who::Walker(..));
        for &c in cells {
            let i = c as usize;
            if m.held.binary_search(&c).is_ok() {
                continue;
            }
            if !walks && self.closed(c) && !m.held.iter().any(|h| field_of(*h) == field_of(c)) {
                return Err(WORKS);
            }
            if self.cars[i] != NOBODY {
                return Err(self.cars[i]);
            }
            if (!walks && self.feet[i] > 0) || (self.claims[i] != NOBODY && self.claims[i] != m.name() && !m.held.iter().any(|h| self.claims[*h as usize] != NOBODY)) {
                return Err(NOBODY);
            }
            if !self.trains.is_empty() {
                let f = field_of(c);
                if self.trains.iter().any(|t| t.0 == f && t.1 <= TRAIN[usize::from(walks || matches!(m.who, Who::Bus(_)))]) {
                    return Err(NOBODY);
                }
            }
        }
        Ok(())
    }
    /// Check the steps in order: the first obstacle decides how to react.
    fn free_way(&self, m: &Mover, path: &Path, from: usize, to: usize) -> Result<(), u16> {
        (from..=to).try_for_each(|i| self.free(m, path.cells(i)))
    }
    /// Give `m` exactly the cells from its place to `m.upto`.
    fn hold(&mut self, m: &mut Mover) {
        self.release(m);
        let cells = &mut m.held;
        if let Some(path) = &m.path {
            for i in (m.way / GAP) as usize..=m.upto {
                cells.extend_from_slice(path.cells(i));
            }
        }
        cells.sort_unstable();
        cells.dedup();
        for &c in cells.iter() {
            match m.who {
                Who::Walker(..) => self.feet[c as usize] += 1,
                _ => self.cars[c as usize] = m.id,
            }
        }
    }
    fn release(&mut self, m: &mut Mover) {
        for c in m.held.drain(..) {
            match m.who {
                Who::Walker(..) => self.feet[c as usize] -= 1,
                _ => self.cars[c as usize] = NOBODY,
            }
        }
    }
    /// Where a train goes is known only once it leaves. So shortly before,
    /// nobody starts to cross the track around it.
    fn departs(&mut self, world: &World, t: &Train) {
        let leaves = match (t.stands, t.shunts) {
            (true, _) => t.until,
            (false, 0) => return,
            _ => t.until + 300,
        };
        let soon = leaves.saturating_sub(world.now) as f32 / 1000.0;
        if soon > TRAIN[1] {
            return;
        }
        let below = &t.way[t.way.len().saturating_sub(Train::length(t.large))..];
        for [x, y] in below.iter().map(|i| crate::rules::island::place(*i as usize)) {
            for (a, b) in (-NEAR..=NEAR).flat_map(|a| (a.abs() - NEAR..=NEAR - a.abs()).map(move |b| (a, b))) {
                let f = [x + a, y + b];
                // It starts slowly.
                let ahead = soon + 0.4 * (a.abs() + b.abs()) as f32;
                if world.field(f[0], f[1]).top == Top::Crossing && !self.trains.iter().any(|t| t.0 == f && t.1 <= ahead) {
                    self.trains.push((f, ahead));
                }
            }
        }
    }
    fn claim(&mut self, id: u16, cells: &[u16]) {
        for &c in cells {
            if self.claims[c as usize] == NOBODY {
                self.claims[c as usize] = id;
                self.claimed.push(c);
            }
        }
    }
}

/// The next step where one may wait.
fn stretch(path: &Path, from: usize) -> usize {
    let last = if path.round { usize::MAX } else { path.len() - 1 };
    let mut to = from.min(last);
    while !path.waits(to) && to < last && to - from < MOST {
        to += 1;
    }
    to
}

/// Where cart `c` waits, clear of the next one.
fn yard(world: &World, depot: u16, c: u8, first: Option<[i32; 2]>) -> Option<Yard> {
    let b = world.building(depot)?;
    let m = mul(&moved(super::scene::middle(world, b)), &super::scene::quarter_matrix(b.turn));
    let row = [-0.80, 0.13, 0.98][c as usize % 3];
    let front = direction(&m, [0.0, 0.0, 1.0]);
    let out = first.and_then(|f| b.around().find(|a| a.0 == f)).map_or([0, 1], |a| AROUND[a.1 as usize]);
    Some(Yard { at: point(&m, [row, 0.12, 1.2]), turn: -f32::from(b.turn) * PI / 2.0, open: front[0] * out[0] as f32 + front[2] * out[1] as f32 > 0.9, out, gate: [b.x, b.y] })
}

impl Mover {
    fn new(who: Who, id: u16, body: Body) -> Mover {
        Mover { who, at: [0.0; 3], turn: 0.0, rise: 0.0, load: None, roll: 0.0, speed: 0.0, body, out: false, busy: None, beside: [0.0; 2], tool: None, halt: None, rest: 0.0, posts: Vec::new(), stop: None, calm: 0.0, seen: 0.0, id, path: None, errand: None, pace: 1.0, way: 0.0, upto: 0, wait: 0.0, by: NOBODY, held: Vec::new() }
    }

    /// From its own place to the world, leaning with the road.
    pub fn place(&self) -> M4 {
        let mut m = mul(&moved([self.at[0] + self.beside[0], self.at[1], self.at[2] + self.beside[1]]), &turned(1, self.turn));
        m[1] += self.rise;
        m
    }

    /// Its name when it waits. People do not wait for each other.
    fn name(&self) -> u16 {
        if matches!(self.who, Who::Walker(..)) { CROWD } else { self.id }
    }

    /// Start on `path` at this step, if there is room.
    fn enter(&mut self, grid: &mut Grid, path: Rc<Path>, at: usize) -> bool {
        let mut to = stretch(&path, at);
        // It may stand between two steps.
        if to == at {
            to = stretch(&path, at + 1);
        }
        let to = match grid.free_way(self, &path, at, to) {
            Ok(()) => to,
            Err(WORKS) if at + 1 < path.len() && grid.free_way(self, &path, at, at + 1).is_ok() => at + 1,
            _ => return false,
        };
        (self.path, self.way, self.upto, self.out, self.speed, self.wait) = (Some(path), at as f32 * GAP, to, true, 0.0, 0.0);
        grid.hold(self);
        self.stand();
        true
    }
    fn stand(&mut self) {
        if let Some(p) = &self.path {
            let s = p.at(self.way);
            (self.at, self.turn, self.rise) = ([s.at[0], s.at[1] + s.floor, s.at[2]], s.turn, s.rise);
        }
    }
    fn go_home(&mut self, grid: &mut Grid) {
        grid.release(self);
        (self.stop, self.busy) = (None, None);
        (self.path, self.errand, self.out, self.load, self.speed, self.wait) = (None, None, false, None, 0.0, 0.0);
        self.beside = [0.0; 2];
    }

    /// Get a cart to do what the rules say. False: it stays in the yard.
    fn errand(&mut self, world: &World, grid: &mut Grid, cart: &Cart, jumped: bool) {
        let Who::Cart(depot, c) = self.who else { return };
        self.turn_back(world, grid, cart);
        if let Some(e) = &mut self.errand {
            if cart.trip == Trip::Back && cart.other == e.other && cart.since >= e.until && cart.since < e.until + 50 {
                e.back = cart.load.map(|l| (l.0, l.1));
            }
            return;
        }
        let mut route: Vec<_> = cart.route.iter().map(|i| place(*i as usize)).collect();
        if cart.trip == Trip::Back {
            route.reverse();
        }
        let way = if route.is_empty() {
            world.building(depot).and_then(|b| b.reach.iter().find(|r| r.0 == cart.other)).map(|r| &r.2)
        } else {
            Some(&route)
        };
        let way = way.filter(|w| cart.trip != Trip::Idle && !w.is_empty() && open(world, w));
        let Some(home) = yard(world, depot, c, way.map(|w| w[0])) else { return };
        (self.at, self.turn) = (home.at, home.turn);
        let since = world.now.saturating_sub(cart.since);
        let Some(way) = way.filter(|_| jumped || cart.waiting.is_some() || (cart.trip == Trip::Out && since >= LOADING / 2)) else { return };
        let whole = (cart.until - cart.since).saturating_sub(LOADING).max(1);
        let mut path = Path::errand(world, way, &home, self.body);
        if !grid.closed.is_empty() {
            path.divert(world, 0, self.body);
        }
        let (stop, last) = (path.stop, path.len() - 1);
        // After a jump in time it is in the middle of its errand.
        let k = (since.saturating_sub(LOADING) as f32 / whole as f32).min(1.0);
        let mut at = match cart.trip {
            _ if !jumped => 0,
            Trip::Back => stop + 1 + (k * (last - stop - 1) as f32) as usize,
            _ => (k * stop as f32) as usize,
        };
        if cart.waiting.is_some() && (jumped || cart.trip == Trip::Back) {
            let start = if cart.trip == Trip::Back { stop + 1 } else { 0 };
            at = (start..=at).find(|i| path.cells(*i).iter().any(|c| grid.closed(*c)))
                .map_or(at, |i| i.saturating_sub(2).max(start));
        }
        let path = Rc::new(path);
        let start = if cart.trip == Trip::Back { stop + 1 } else { 0 };
        let begin = if cart.waiting.is_some() { start } else { at };
        if at + 1 < last && (begin..=at).rev().any(|i| self.enter(grid, path.clone(), i)) {
            let back = cart.trip == Trip::Back;
            self.errand = Some(Errand {
                other: cart.other, until: if back { cart.since } else { cart.until }, pace: way.len() as f32 * 1000.0 / whole as f32,
                back: cart.load.filter(|_| back).map(|l| (l.0, l.1)), rest: if back { 0.0 } else { UNLOAD }, route: wide::sign(&cart.route),
            });
            self.load = cart.load.map(|l| l.0);
        }
    }

    /// How fast it wants to be, to keep pace with the rules.
    fn wish(&self, path: &Path, cart: Option<&Cart>, now: u64) -> f32 {
        let Some(e) = &self.errand else { return self.pace * if path.waits((self.way / GAP) as usize) { 1.0 } else { 2.0 } };
        let (stop, all) = (path.stop as f32 * GAP, (path.len() - 1) as f32 * GAP);
        let k = |c: &Cart| (now.saturating_sub(c.since + LOADING) as f32 / (c.until - c.since).saturating_sub(LOADING).max(1) as f32).min(1.0);
        let goal = match cart {
            Some(c) if c.trip == Trip::Out && c.until == e.until => k(c) * stop,
            Some(c) if c.trip == Trip::Back && c.other == e.other && c.since >= e.until && c.since < e.until + 50 => stop + k(c) * (all - stop),
            _ => all + 9.0,
        };
        let v = e.pace * (1.0 + (goal - self.way) * 0.35).clamp(0.75, 1.6);
        let here = (self.way / GAP) as usize;
        if path.bends(here) || path.bends(here + 2) { v.min(2.6) } else { v }
    }

    /// One step in time. Gives whether it is stuck for good.
    fn go(&mut self, world: &World, grid: &mut Grid, cart: Option<&Cart>, stands: &mut Vec<Stand>, dt: f32) -> bool {
        let walks = matches!(self.who, Who::Walker(..));
        if walks {
            self.sidle(world, dt);
        }
        if self.stop.is_some() {
            self.pause(world, grid, stands, dt);
            return false;
        }
        let Some(mut path) = self.path.clone() else { return false };
        let (brake, look) = if walks { (3.0, 0.12) } else { (13.0, 0.35) };
        let mut wish = self.wish(&path, cart, world.now);
        if walks && self.held.iter().any(|c| !matches!(grid.claims[*c as usize], NOBODY | CROWD)) {
            // Somebody waits to come through here.
            wish = self.pace * 2.6;
        }
        // Look further ahead than it takes to stop.
        let want = self.way + self.speed * self.speed / brake + self.speed * dt + look;
        let last = if path.round { usize::MAX } else { path.len() - 1 };
        let (mut blocked, mut behind) = (false, false);
        while (self.upto as f32) * GAP < want && self.upto < last {
            let from = self.upto + 1;
            let mut to = stretch(&path, from);
            // The bypass may be nothing but junctions. Reserve up to the
            // unloading bay first so the next driver can still turn.
            if !grid.closed.is_empty() && self.errand.is_some() && self.upto < path.stop && to > path.stop {
                to = path.stop;
            }
            match grid.free_way(self, &path, from, to) {
                Ok(()) => {
                    self.upto = to;
                    grid.hold(self);
                }
                Err(who) => {
                    blocked = true;
                    self.by = who;
                    behind = who == THING && !walks;
                    if behind {
                        let from = (self.way / GAP) as usize + 2;
                        let found = [50, 60].into_iter().find_map(|n| {
                            let new = path.around(world, from, n, self.body)?;
                            grid.free_way(self, &new, from - 2, from + n).ok().map(|()| (new, from + n))
                        });
                        if let Some((new, to)) = found {
                            path = Rc::new(new);
                            self.path = Some(path.clone());
                            self.upto = to;
                            grid.hold(self);
                            behind = false;
                            continue;
                        }
                    }
                    if who == WORKS {
                        // A junction can span the whole dead end. Approach the
                        // barrier until the front bumper would touch it.
                        self.upto = grid.before_works(self, &path, to);
                        grid.hold(self);
                        break;
                    }
                    // Who waits long goes first, but not all the time: others
                    // may have to leave through here.
                    let patience = if walks { 2.5 } else { 1.0 };
                    if self.wait > patience && fract((self.wait - patience) / 8.0) < 0.85 {
                        for i in from..=to {
                            grid.claim(self.name(), path.cells(i));
                        }
                    }
                    break;
                }
            }
        }
        let mut limit = self.upto as f32 * GAP - if behind { 0.8 } else { 0.0 };
        if let Some(e) = &mut self.errand {
            if e.rest > 0.0 {
                let stop = path.stop as f32 * GAP;
                if self.way >= stop - 0.01 {
                    e.rest -= dt;
                    if e.rest <= 0.0 {
                        self.load = e.back.map(|b| b.0);
                    }
                }
                limit = limit.min(stop);
            }
        }
        if let Some(halt) = cart.and_then(|c| self.aside(grid, &path, c)) {
            limit = limit.min(halt);
        }
        if let Some(halt) = self.halt {
            limit = limit.min(halt);
        }
        let most = sqrt(2.0 * brake * (limit - self.way).max(0.0)).min(wish);
        self.speed = most.min(self.speed + if walks { 3.0 } else { 9.0 } * dt);
        let old = (self.way / GAP) as usize;
        let step = (self.speed * dt).min((limit - self.way).max(0.0));
        self.way += step;
        self.roll += step;
        self.wait = if blocked && self.speed < 0.05 { self.wait + dt } else { 0.0 };
        if path.round && self.way >= path.len() as f32 * GAP {
            self.way -= path.len() as f32 * GAP;
            self.upto -= path.len();
        }
        if (self.way / GAP) as usize != old {
            grid.hold(self);
        }
        let facing = self.turn;
        self.stand();
        if walks {
            // Turn round on the spot.
            let d = self.turn - facing;
            self.turn = facing + (d - TAU * floor(d / TAU + 0.5)).clamp(-7.0 * dt, 7.0 * dt);
            if (self.way / GAP) as usize != old {
                self.visit(world, stands);
            }
        }
        if !path.round && self.way >= last as f32 * GAP - 0.01 {
            self.go_home(grid);
        }
        // A queue lasts exactly as long as the repair, even on a dead end.
        !walks && self.wait > LOST && self.by != LARGE && grid.closed.is_empty()
    }

    /// Everybody keeps a little to the right, so that two who meet do not walk
    /// through each other. Towards the houses there is more room than towards
    /// the road.
    fn sidle(&mut self, world: &World, dt: f32) {
        let right = [sin(self.turn), cos(self.turn)];
        let mid = [0, 2].map(|k| self.at[k] - floor(self.at[k]) - 0.5);
        let far = if mid[0] * right[0] + mid[1] * right[1] > 0.0 { 0.030 } else { 0.015 };
        let far = if self.stop.is_some() || !self.out || !road(world, [floor(self.at[0]) as i32, floor(self.at[2]) as i32]) { 0.0 } else { far };
        for k in 0..2 {
            self.beside[k] += (right[k] * far - self.beside[k]) * (dt * 4.0).min(1.0);
        }
    }
}

impl Street {
    /// The steam roller works here, on one field. Call it before `step`, every
    /// time.
    pub fn roller(&mut self, world: &World, at: V3, turn: f32) {
        let mid = |v: f32| floor(v) + 0.5;
        let along_x = cos(turn).abs() > 0.5;
        self.block(world, if along_x { [mid(at[0]), at[1], at[2]] } else { [at[0], at[1], mid(at[2])] }, turn, ROLLER);
    }

    /// Something else that stands on the road in this picture.
    fn block(&mut self, world: &World, at: V3, turn: f32, body: Body) {
        let mut cells = Vec::new();
        cover(world, &Spot { at, turn, floor: 0.0, rise: 0.0 }, body, &[], &mut cells);
        for c in cells {
            if self.grid.cars[c as usize] == NOBODY {
                self.grid.cars[c as usize] = THING;
                self.things.push(c);
            }
        }
    }

    /// Bring everybody to where they are at `world.now`. `share`: one of so
    /// many residents is on the road, `night`: 1 if most of them sleep.
    pub fn step(&mut self, world: &World, share: u32, night: f32) {
        let past = self.now.and_then(|n| world.now.checked_sub(n));
        let jumped = past.is_none_or(|p| p > 2500);
        if jumped {
            for m in self.movers.iter_mut() {
                m.go_home(&mut self.grid);
            }
            self.movers.clear();
        }
        self.now = Some(world.now);
        if jumped || self.seen != world.changed {
            self.seen = world.changed;
            self.roadworks(world);
            self.sights = meet::sights(world);
            self.pupils.clear();
            self.looked = 0;
            self.drivers(world);
            self.hire(world, if share > 3 { 1 } else { 3 }, true);
            for m in self.movers.iter_mut() {
                if m.path.as_ref().is_some_and(|p| !open(world, &p.fields)) {
                    m.go_home(&mut self.grid);
                }
            }
        }
        if jumped {
            self.place_tractors(world);
            self.place_hands(world);
        } else if world.now >= self.hired + 10_000 {
            self.hire(world, if share > 3 { 1 } else { 3 }, false);
        }
        let looks = jumped || self.looked == 0 || world.now >= self.looked + 500;
        if looks {
            self.looked = world.now.max(1);
            self.muster(world, share, night);
        }
        self.trains(world);
        let large = self.make_room(world);
        let mut left = if jumped { 0.0 } else { past.unwrap_or(0) as f32 / 1000.0 };
        self.errands(world, jumped);
        let whole = left;
        while left > 0.0 {
            let dt = left.min(0.04);
            left -= dt;
            self.tick(world, dt);
        }
        self.squeeze(&large, whole);
        self.tend(world, looks);
        self.plough(world, looks, whole);
        for c in self.things.drain(..) {
            self.grid.cars[c as usize] = NOBODY;
        }
    }

    fn cart<'a>(world: &'a World, who: &Who) -> Option<&'a Cart> {
        let Who::Cart(depot, c) = *who else { return None };
        world.building(depot).filter(|b| b.kind == Kind::Depot)?.carts.get(c as usize)
    }

    fn errands(&mut self, world: &World, jumped: bool) {
        for m in self.movers.iter_mut() {
            if let Some(cart) = Street::cart(world, &m.who) {
                m.errand(world, &mut self.grid, cart, jumped);
            }
        }
    }

    fn tick(&mut self, world: &World, dt: f32) {
        for c in self.grid.claimed.drain(..) {
            self.grid.claims[c as usize] = NOBODY;
        }
        self.untie();
        self.stops(world, dt);
        self.look_out(dt);
        self.step_aside(dt);
        let mut stands = self.greet(world, dt);
        // Who waits longest chooses first.
        self.movers.sort_by(|a, b| b.wait.total_cmp(&a.wait).then(a.id.cmp(&b.id)));
        for m in self.movers.iter_mut() {
            if m.go(world, &mut self.grid, Street::cart(world, &m.who), &mut stands, dt) {
                m.go_home(&mut self.grid);
                self.lost += 1;
            }
        }
    }

    /// If carts wait for each other in a ring, the one nearest to its depot
    /// goes home.
    fn untie(&mut self) {
        let next = |m: &Mover| self.movers.iter().position(|o| o.id == m.by).filter(|i| self.movers[*i].wait > RING);
        let ring = self.movers.iter().enumerate().filter(|(_, m)| m.errand.is_some() && m.wait > RING).find_map(|(first, m)| {
            let mut ring = vec![first];
            let mut at = next(m)?;
            while at != first {
                if ring.contains(&at) {
                    return None;
                }
                ring.push(at);
                at = next(&self.movers[at])?;
            }
            Some(ring)
        });
        let home = |m: &Mover| m.path.as_ref().map_or(0.0, |p| m.way.min(p.len() as f32 * GAP - m.way));
        if let Some(i) = ring.and_then(|r| r.into_iter().min_by(|a, b| home(&self.movers[*a]).total_cmp(&home(&self.movers[*b])))) {
            self.movers[i].go_home(&mut self.grid);
            self.lost += 1;
        }
    }

    /// When trains are on the crossings.
    fn trains(&mut self, world: &World) {
        self.grid.trains.clear();
        for t in world.trains.iter().flatten() {
            self.grid.departs(world, t);
            let mut near: Vec<[i32; 2]> = t.way.iter().map(|i| crate::rules::island::place(*i as usize)).filter(|[x, y]| world.field(*x, *y).top == Top::Crossing).collect();
            near.dedup();
            if near.is_empty() {
                continue;
            }
            let long = Train::length(t.large) as f32;
            for k in 0..=8 {
                let ahead = k as f32 * 0.4;
                let front = t.front(world.now + (ahead * 1000.0) as u64);
                for (i, f) in t.way.iter().enumerate() {
                    let f = crate::rules::island::place(*f as usize);
                    let on = (i as f32) < front + 0.2 && i as f32 + 1.0 > front - long - 0.2;
                    if on && near.contains(&f) && !self.grid.trains.iter().any(|t| t.0 == f && t.1 <= ahead) {
                        self.grid.trains.push((f, ahead));
                    }
                }
            }
        }
    }

    /// Who should be there: all carts, and residents by day.
    fn muster(&mut self, world: &World, share: u32, night: f32) {
        // Who, which way, and what stands at its end.
        let mut wanted: Vec<(Who, Option<&[[i32; 2]]>, u16)> = Vec::new();
        let evening = evenings(world, night);
        self.pupils.refresh(world);
        let depots: Vec<_> = world.all().filter(|(_, b)| b.kind == Kind::Depot).collect();
        for (d, depot) in &depots {
            wanted.extend((0..depot.carts.len()).map(|c| (Who::Cart(*d, c as u8), None, *d)));
        }
        for (n, house) in world.all().filter(|(_, b)| b.kind == Kind::House && b.people > 0) {
            // Children may walk between two neighbouring buildings even
            // before a depot reaches their street.
            let outing = self.pupils.trip(n);
            if let Some((to, path)) = outing {
                let count = if share > 3 { 1 } else { usize::from(house.education.children) };
                wanted.extend(pupils::slots(n).take(count).map(|k| (Who::Walker(n, k), Some(path), to)));
            }
            let way = depots.iter().flat_map(|(_, b)| &b.reach).filter(|r| r.0 == n).min_by_key(|r| r.1).map(|r| r.2.as_slice());
            let Some(way) = way.filter(|w| walks(world, w)) else { continue };
            // At night most stay in.
            let out = evening.iter().find(|e| e.0 == n).map(|e| e.1.as_slice());
            let sight = self.sights.iter().find(|e| e.0 == n);
            wanted.extend((0..u32::from(house.people).div_ceil(share)).filter_map(|k| {
                let h = hash(seed(n, k));
                if (outing.is_some() || house.education.children == 0) && actors::age(seed(n, k)) == Age::Child {
                    return None;
                }
                // One after the other goes out instead of to work.
                let going = out.filter(|_| night > 0.15 + 0.6 * unit(hash(h ^ 9)));
                (unit(h) >= night * if going.is_some() { 0.45 } else { 0.75 }).then(|| match (going, sight) {
                    (Some(going), _) => (Who::Walker(n, k), Some(going), n),
                    // Every third one goes to see something.
                    (None, Some((_, way, to))) if hash(h ^ 10) % 3 == 0 => (Who::Walker(n, k), Some(way.as_slice()), *to),
                    _ => (Who::Walker(n, k), Some(way), n),
                })
            }));
        }
        // The omnibus drives along the longest road there is.
        let longest = depots.iter().flat_map(|(_, b)| &b.reach).filter(|r| r.2.len() > 3 && walks(world, &r.2) && !r.2.iter().any(|f| self.hauled.contains(f))).max_by_key(|r| r.2.len());
        if let Some((_, _, way)) = longest {
            wanted.extend(world.all().filter(|(_, b)| b.kind == Kind::BusYard && b.on && b.work.is_some()).take(2).map(|(n, _)| (Who::Bus(n), Some(way.as_slice()), n)));
        }
        let keep_bus = !self.grid.closed.is_empty();
        let mut found = vec![false; wanted.len()];
        let mut movers = core::mem::take(&mut self.movers);
        movers.retain_mut(|m| {
            if matches!(m.who, Who::Farm(_)) || matches!(m.who, Who::Walker(_, k) if k >= HIRED) {
                return true;
            }
            let place = wanted.iter().position(|w| w.0 == m.who && w.1.is_none_or(|way| (keep_bus && matches!(m.who, Who::Bus(_))) || m.stop.is_some() || m.path.as_ref().is_some_and(|p| p.fields.as_slice() == way)));
            match place {
                Some(i) => found[i] = true,
                None => self.grid.release(m),
            }
            place.is_some()
        });
        self.movers = movers;
        let mut last: Option<(u16, Rc<Path>)> = None;
        for ((who, way, to), _) in wanted.into_iter().zip(found).filter(|w| !w.1) {
            self.ids = if self.ids >= LARGE - 1 { 1 } else { self.ids + 1 };
            let body = match who { Who::Cart(_, 1) | Who::Farm(_) => TRACTOR, Who::Cart(..) => WAGON, Who::Bus(_) => OMNIBUS, Who::Walker(..) => PERSON };
            let mut m = Mover::new(who, self.ids, body);
            if let (Who::Bus(n), Some(way)) = (who, way) {
                let mut path = Path::tour(world, way, body);
                if keep_bus {
                    path.divert(world, 0, body);
                }
                let path = Rc::new(path);
                m.pace = 0.75;
                let begin = seed(n, 3) as usize % path.len();
                if !(0..path.len()).step_by(3).map(|i| (begin + i) % path.len()).any(|i| path.waits(i) && path.waits(i + 1) && m.enter(&mut self.grid, path.clone(), i)) {
                    continue;
                }
            }
            if let (Who::Walker(n, k), Some(way)) = (who, way) {
                let path = match &last {
                    Some((house, path)) if *house == n && path.fields.as_slice() == way => path.clone(),
                    _ => Rc::new(Path::stroll(world, way, to, if to == n { 0.0 } else { 0.35 }, body)),
                };
                last = Some((n, path.clone()));
                let h = seed(n, k);
                m.pace = (0.31 + 0.14 * unit(h)) * match actors::age(h) { Age::Child => 1.15, Age::Old => 0.62, Age::Grown => 1.0 };
                let begin = (unit(hash(h ^ 5)) * path.len() as f32) as usize;
                // From the kerb, or not at all for now.
                let at = (0..path.len()).step_by(3).map(|i| (begin + i) % path.len()).find(|i| path.waits(*i) && path.waits(*i + 1) && m.enter(&mut self.grid, path.clone(), *i));
                if at.is_none() {
                    continue;
                }
            }
            self.movers.push(m);
        }
    }
}

/// The way from a place to go out to for each house that has one, home last.
fn evenings(world: &World, night: f32) -> Vec<(u16, Vec<[i32; 2]>)> {
    if night <= 0.15 {
        return Vec::new();
    }
    let ways: Vec<_> = world.all().filter(|(_, b)| b.kind == Kind::Depot).map(|(_, b)| &b.reach).collect();
    world.all().filter(|(_, b)| b.kind == Kind::House && b.people > 0).filter_map(|(n, b)| {
        let open: Vec<u16> = comforts(b.level).iter().filter_map(|c| world.place_for(n, c.place?)).filter(|p| world.opened(*p)).collect();
        let place = *open.get(seed(n, 0) as usize % open.len().max(1))?;
        ways.iter().find_map(|reach| {
            let to = |b: u16| reach.iter().find(|r| r.0 == b).map(|r| &r.2);
            join(to(place)?, to(n)?)
        }).filter(|w| walks(world, w)).map(|w| (n, w))
    }).collect()
}

/// Two ways from the same depot as one, from the end of `a` to the end of `b`.
fn join(a: &[[i32; 2]], b: &[[i32; 2]]) -> Option<Vec<[i32; 2]>> {
    let same = a.iter().zip(b).take_while(|(a, b)| a == b).count();
    (same > 0).then(|| a[same - 1..].iter().rev().chain(&b[same..]).copied().collect())
}

/// A resident is always the same.
pub fn seed(house: u16, k: u32) -> u32 {
    hash(u32::from(house) * 131 + k)
}
