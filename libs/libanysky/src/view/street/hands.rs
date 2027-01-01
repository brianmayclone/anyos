//! Those who work on the fields come from a house nearby and go back there.
//! On the way they are on foot like everybody else, or take the omnibus if it
//! comes at the right time and is worth it.

use super::farm::clear;
use super::meet::turn_to;
use super::ways::{beside, bus_stops, accesses, flood, in_front, doorstep, route, BusStop, End, FAR};
use super::*;
use crate::rules::island::index;
use crate::rules::weather::DAY;
use crate::view::life::door;
use crate::view::scene::centre;

/// Numbers of residents from here on belong to those who work on a field.
pub const HIRED: u32 = 1 << 16;
/// Nobody lives further away from the work, in fields.
const AWAY: u16 = 48;
/// Seconds from the work to the edge of the field, or from there to the work.
pub const LEAVE: f32 = 8.6;
/// Nobody waits longer for the omnibus.
const PATIENCE: f32 = 65.0;
/// How long the omnibus stands at most, and how long it takes to get in.
const STAND: f32 = 9.0;
const STEP_IN: f32 = 1.5;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    Home,
    /// On foot, to the field or back.
    Walk,
    /// Waits for an omnibus, with its number among those on the road. `board`:
    /// for how many seconds it has stood here.
    Wait { bus: u16, since: u64, board: f32 },
    /// In the omnibus, last seen there.
    Ride { bus: u16, at: V3 },
    /// Got out and lets the omnibus drive on before going anywhere.
    Off { since: u64 },
    /// Works, or waits at the edge while the tractor is there.
    Field { since: u64 },
    /// Done for the day: to the edge, and a few more words.
    Done { since: u64 },
}

/// One of up to three people who work on a field.
pub struct Hand {
    pub acre: u16,
    pub n: u32,
    pub house: u16,
    /// What he or she looks like.
    pub look: u32,
    /// Hoes, sows or mows.
    pub trade: u32,
    /// The place at the edge where one waits for the tractor to go, from the
    /// middle of the field. 1 if one stands there, 0 at work.
    pub edge: [f32; 2],
    pub aside: f32,
    /// On the way from there to the work.
    pub back: bool,
    pub state: State,
    /// To the field and not home.
    out: bool,
    /// Where to get in and out.
    trip: Option<[BusStop; 2]>,
    /// And which omnibus that is.
    bus: u16,
    /// Ends of the way: at home and at the field.
    ends: [End; 2],
    /// Seconds it takes on foot.
    long: f32,
}

impl Hand {
    /// A bypass changes the step numbers of stops beyond it.
    pub(super) fn divert(&mut self, bus: u16, shift: usize, old_len: usize, changes: &[works::Change]) {
        if let Some(stops) = self.trip.as_mut().filter(|_| self.bus == bus) {
            for stop in stops {
                stop.step = works::moved_step((stop.step + old_len - shift) % old_len, changes);
            }
        }
    }

    pub fn who(&self) -> Who {
        Who::Walker(self.house, HIRED + u32::from(self.acre) * 4 + self.n)
    }
    /// What is carried on the shoulder. Who sows has nothing there.
    fn tool(&self) -> Option<bool> {
        (self.trade != 1).then_some(self.trade == 2)
    }
    fn goal(&self) -> &End {
        &self.ends[usize::from(self.out)]
    }
}

pub(super) fn since(world: &World, t: u64) -> f32 {
    world.now.saturating_sub(t) as f32 / 1000.0
}

/// The time of the day from -0.5 to 0.5, and 0 is dawn.
pub(super) fn clock(world: &World) -> f32 {
    let p = (world.now % DAY) as f32 / DAY as f32;
    if p > 0.5 { p - 1.0 } else { p }
}

/// Who lives not too far from here: how far, which house, and the road there.
fn homes(world: &World, here: [i32; 2]) -> Vec<(u16, u16, [i32; 2])> {
    let from_here = flood(world, here, AWAY);
    world.all().filter(|(_, h)| h.kind == Kind::House && h.people > 0).filter_map(|(n, h)| {
        let (far, _, f) = beside(world, h).map(|f| (from_here[index(f[0], f[1])], !in_front(h, f), f)).filter(|f| f.0 != FAR).min_by_key(|f| (f.1, f.0))?;
        Some((far, n, f))
    }).collect()
}

/// Who works on this field, and where they live.
fn hire(world: &World, acre: u16, count: u32) -> Vec<Hand> {
    let Some(b) = world.building(acre) else { return Vec::new() };
    // The first way on which people live.
    let mut tried = Vec::new();
    let found = accesses(world, acre).into_iter().find_map(|a| {
        if tried.contains(&a.road) {
            return None;
        }
        tried.push(a.road);
        let homes = homes(world, a.road);
        (!homes.is_empty()).then_some((a, homes))
    });
    let Some((access, mut homes)) = found else { return Vec::new() };
    homes.sort_unstable();
    // Fine people only if nobody else lives here.
    let plain = |h: &(u16, u16, [i32; 2])| world.building(h.1).is_some_and(|b| b.level <= 2);
    if homes.iter().any(plain) {
        homes.retain(plain);
    }
    let m = centre(b);
    (0..count).filter_map(|n| {
        let h = hash(u32::from(acre) * 631 + n * 7 + 17);
        // Two are neighbours, the third one comes from further away.
        let some = homes.len().min(6);
        let list = if n == 2 { &homes[homes.len() / 2..] } else { &homes[..some] };
        let &(far, house, door) = list.get(h as usize % list.len().max(1))?;
        let home = world.building(house)?;
        let edge = [[-0.62, -0.26, 0.65][n as usize % 3], access.line[0][1] - m[2]];
        let mut line = vec![[m[0] + edge[0], m[2] + edge[1]]];
        line.extend_from_slice(&access.line);
        let across: f32 = line.windows(2).map(|w| (w[0][0] - w[1][0]).abs() + (w[0][1] - w[1][1]).abs()).sum();
        let field = End { field: access.road, line, over: true };
        let k = HIRED + u32::from(acre) * 4 + n;
        Some(Hand {
            acre, n, house, look: seed(house, k), trade: (hash(u32::from(acre)) + n) % 3, edge, aside: 1.0, back: false, state: State::Home, out: true, trip: None, bus: NOBODY,
            ends: [End { field: door, line: doorstep(home, { let [x, z] = self::door(home.level); [x, z - 0.06] }, 0.8, door), over: false }, field], long: (f32::from(far) + across) / 0.45,
        })
    }).collect()
}

impl Hand {
    /// Whether everything that belongs to the way is still there.
    fn holds(&self, world: &World) -> bool {
        world.building(self.house).is_some_and(|b| b.kind == Kind::House) && world.building(self.acre).is_some_and(|b| b.kind == Kind::Acre) && self.ends.iter().all(|e| road(world, e.field))
    }
    /// Whether there is work at this time.
    fn wanted(&self, world: &World) -> bool {
        world.storm == 0 && world.building(self.acre).is_some_and(|b| b.on) && world.tended(self.acre)
    }
}

impl Mover {
    /// A few steps into the omnibus or out of it.
    fn tread(&mut self, world: &World, a: [f32; 2], b: [f32; 2], k: f32, dt: f32) {
        // Down from the pavement in the middle of the way.
        let (x, z) = (mix(a[0], b[0], k), mix(a[1], b[1], k));
        self.at = [x, mix(self.at[1], world.height_at(x, z) + 0.030, k * 0.2), z];
        self.speed = if k > 0.0 && k < 1.0 { 0.3 } else { 0.0 };
        self.roll += self.speed * dt;
    }
}

impl Street {
    /// After something was built, or from time to time: find people for fields
    /// without any. Those who are out keep their work if they still can.
    /// `built`: who is at home may find a shorter way now.
    pub(super) fn hire(&mut self, world: &World, count: u32, built: bool) {
        self.hired = world.now.max(1);
        let mut old = core::mem::take(&mut self.hands);
        old.retain(|h| {
            let stays = h.n < count && h.holds(world) && !(built && h.state == State::Home);
            if !stays {
                self.dismiss(h.who());
            }
            stays
        });
        for (acre, _) in world.all().filter(|(_, b)| b.kind == Kind::Acre) {
            let before = self.hands.len();
            while let Some(i) = old.iter().position(|h| h.acre == acre) {
                self.hands.push(old.swap_remove(i));
            }
            if (self.hands.len() - before) < count as usize {
                for h in hire(world, acre, count) {
                    if !self.hands[before..].iter().any(|o| o.n == h.n) {
                        self.hands.push(h);
                    }
                }
            }
        }
        // Who walked on a road that is gone looks for another one from here.
        for i in 0..self.hands.len() {
            let who = self.hands[i].who();
            let Some(m) = self.movers.iter().find(|m| m.who == who) else { continue };
            let at = m.at;
            if m.out && !m.path.as_ref().is_some_and(|p| p.fields.iter().all(|f| road(world, *f))) && !self.onward(world, i, at) {
                self.dismiss(who);
                self.hands[i].state = State::Home;
            }
        }
    }

    /// After a jump in time everybody is where the clock says.
    pub(super) fn place_hands(&mut self, world: &World) {
        for h in self.hands.iter_mut() {
            let works = h.wanted(world) && (0.03..0.44).contains(&clock(world));
            h.state = if works { State::Field { since: world.now.saturating_sub(60_000) } } else { State::Home };
            (h.trip, h.back) = (None, false);
            h.aside = if works && !self.tractors.iter().any(|t| t.claims(h.acre)) { 0.0 } else { 1.0 };
        }
    }

    /// Aside if a tractor comes or work is over, else back to it.
    pub(super) fn step_aside(&mut self, dt: f32) {
        for h in self.hands.iter_mut() {
            let away = !matches!(h.state, State::Field { .. }) || self.tractors.iter().any(|t| t.claims(h.acre));
            h.back = !away;
            h.aside = (h.aside + if away { dt } else { -dt } / LEAVE).clamp(0.0, 1.0);
        }
    }

    pub(super) fn dismiss(&mut self, who: Who) {
        if let Some(i) = self.movers.iter().position(|m| m.who == who) {
            self.grid.release(&mut self.movers[i]);
            self.movers.swap_remove(i);
        }
    }

    /// Send somebody from one place to another on foot, if there is room to start.
    fn send(&mut self, world: &World, i: usize, from: &End, to: &End) -> bool {
        let Some(way) = route(world, &flood(world, to.field, FAR - 1), from.field) else { return false };
        let h = &self.hands[i];
        let path = Path::commute(world, &from.line, &way, &to.line, PERSON);
        self.ids = if self.ids >= WORKS - 1 { 1 } else { self.ids + 1 };
        let mut m = Mover::new(h.who(), self.ids, PERSON);
        m.pace = 0.44 + 0.06 * unit(h.look);
        m.tool = h.tool();
        // No time for a chat or a look at a statue.
        (m.calm, m.seen) = (f32::INFINITY, f32::INFINITY);
        // Where to look out for tractors, and where that ends.
        if from.over {
            m.posts = path.posts(from.line.iter());
        } else if to.over {
            m.posts = path.posts(to.line.iter().rev());
        }
        if !m.enter(&mut self.grid, Rc::new(path), 0) {
            return false;
        }
        self.dismiss(h.who());
        self.movers.push(m);
        self.hands[i].state = State::Walk;
        true
    }

    /// Without an omnibus from here to the end of the way.
    fn onward(&mut self, world: &World, i: usize, at: V3) -> bool {
        let to = self.hands[i].goal().clone();
        let field = [floor(at[0]) as i32, floor(at[2]) as i32];
        let near = AROUND.iter().map(|d| [field[0] + d[0], field[1] + d[1]]).chain([field]).filter(|f| road(world, *f)).min_by(|a, b| {
            let far = |f: &[i32; 2]| (f[0] as f32 + 0.5 - at[0]).abs() + (f[1] as f32 + 0.5 - at[2]).abs();
            far(a).total_cmp(&far(b))
        });
        let Some(field) = near else { return false };
        self.hands[i].trip = None;
        self.send(world, i, &End { field, line: vec![[at[0], at[2]]], over: false }, &to)
    }

    /// Set out, on foot or to a stop of the omnibus. `late`: nobody waits any
    /// longer for it. `lone`: go at once if none is of any use. `first`:
    /// seconds until one is on the road.
    fn start(&mut self, world: &World, i: usize, late: bool, lone: bool, first: f32) -> bool {
        let h = &self.hands[i];
        let (from, to) = (&h.ends[usize::from(!h.out)], &h.ends[usize::from(h.out)]);
        let found = bus_stops(world, &self.movers, from, to, first, (f32::from(h.acre * 3 % 6) + h.n as f32 - 2.5) * 0.11);
        let goes = match found {
            Some((_, _, fits)) => fits || late,
            None => lone || late,
        };
        if !goes {
            return false;
        }
        self.hands[i].trip = found.filter(|f| f.2).map(|f| f.1);
        self.hands[i].bus = found.filter(|f| f.2).map_or(NOBODY, |f| f.0);
        true
    }

    /// Begin the way that `start` has chosen.
    fn set_out(&mut self, world: &World, i: usize) -> bool {
        let h = &self.hands[i];
        let from = h.ends[usize::from(!h.out)].clone();
        let to = h.trip.as_ref().map_or_else(|| h.goal().clone(), |t| t[0].end());
        self.send(world, i, &from, &to)
    }

    /// Who begins or ends something now. `looks`: also decide who sets out.
    pub(super) fn tend(&mut self, world: &World, looks: bool) {
        for i in 0..self.hands.len() {
            let h = &self.hands[i];
            let (who, p) = (h.who(), clock(world));
            let works = h.wanted(world) && p > -0.2 && p < 0.44;
            match h.state {
                State::Home if looks && h.wanted(world) => {
                    // So that one is there soon after dawn.
                    let begin = (0.03 - h.long / (DAY as f32 / 1000.0)).max(-0.06) + 0.008 * h.n as f32;
                    self.hands[i].out = true;
                    if p > (begin - 0.10).max(-0.11) && p < 0.34 && self.start(world, i, p >= begin, false, 0.0) {
                        self.set_out(world, i);
                    }
                }
                State::Walk => {
                    let Some(m) = self.movers.iter().find(|m| m.who == who) else {
                        self.hands[i].state = State::Home;
                        continue;
                    };
                    if m.out {
                        continue;
                    }
                    let h = &mut self.hands[i];
                    if h.trip.is_some() {
                        h.state = State::Wait { bus: h.bus, since: world.now, board: 0.0 };
                        continue;
                    }
                    h.state = if h.out { State::Field { since: world.now } } else { State::Home };
                    self.dismiss(who);
                }
                State::Wait { bus, since: t, board } => {
                    let gone = !self.movers.iter().any(|m| m.id == bus);
                    if gone || (board == 0.0 && since(world, t) > PATIENCE) {
                        let Some(at) = self.movers.iter().find(|m| m.who == who).map(|m| m.at) else { continue };
                        self.onward(world, i, at);
                    }
                }
                State::Ride { bus, at } => match self.movers.iter().find(|m| m.id == bus).map(|m| m.at) {
                    Some(at) => self.hands[i].state = State::Ride { bus, at },
                    // The omnibus is no longer there.
                    None => if !self.onward(world, i, at) {
                        self.hands[i].state = State::Home;
                    },
                },
                State::Off { since: t } if since(world, t) > STEP_IN => {
                    let (Some([_, stop]), to) = (h.trip, h.goal().clone()) else { continue };
                    if self.send(world, i, &stop.end(), &to) {
                        self.hands[i].trip = None;
                    }
                }
                State::Field { .. } if !works => {
                    self.hands[i].state = State::Done { since: world.now };
                }
                State::Done { since: t } if looks && h.aside >= 1.0 && since(world, t) > LEAVE + 4.0 + 3.0 * h.n as f32 => {
                    let late = since(world, t) > LEAVE + 40.0 + 3.0 * h.n as f32;
                    self.hands[i].out = false;
                    if self.start(world, i, late || world.storm > 0, true, 3.0) {
                        self.set_out(world, i);
                    }
                }
                _ => {}
            }
        }
    }

    /// Who walks over fields goes on only if no tractor comes.
    pub(super) fn look_out(&mut self, dt: f32) {
        let tractors = self.ahead();
        for m in self.movers.iter_mut().filter(|m| m.posts.len() > 1) {
            let (Some(path), next) = (m.path.clone(), m.posts[0]) else { continue };
            m.halt = Some(next);
            if m.way < next - 0.12 {
                continue;
            }
            // At first and then every half second.
            let old = m.rest;
            m.rest += dt;
            if old > 0.0 && floor(old * 2.0) == floor(m.rest * 2.0) {
                continue;
            }
            if old > 70.0 || clear(&tractors, &path, m.way, m.posts[m.posts.len() - 1], m.pace) {
                m.posts.clear();
            } else if old > 25.0 && clear(&tractors, &path, m.way, m.posts[1], m.pace) {
                // At least to the next corner.
                m.posts.remove(0);
            } else {
                continue;
            }
            (m.halt, m.rest) = (None, 0.0);
        }
    }

    /// The omnibus stops where somebody wants to get in or out.
    pub(super) fn stops(&mut self, world: &World, dt: f32) {
        for h in &self.hands {
            let (who, Some([on, off])) = (h.who(), h.trip) else { continue };
            let Some(m) = self.movers.iter_mut().find(|m| m.who == who) else { continue };
            match h.state {
                // Who waits looks at the road.
                State::Wait { .. } => m.turn = turn_to(m.turn, on.turn() + PI, 4.0 * dt),
                State::Off { since: t } => m.tread(world, off.door, off.stand, smooth(0.0, STEP_IN, since(world, t)), dt),
                _ => {}
            }
        }
        // By name, since the list changes when somebody gets in or out.
        let buses: Vec<u16> = self.movers.iter().filter(|m| matches!(m.who, Who::Bus(_))).map(|m| m.id).collect();
        for id in buses {
            let Some(b) = self.movers.iter().position(|m| m.id == id) else { continue };
            let m = &self.movers[b];
            let Some(path) = m.path.clone() else { continue };
            let (all, way) = (path.len() as f32 * GAP, m.way);
            // How far ahead it is, and just below 0 when it stands there.
            let ahead = |stop: &BusStop| {
                let d = stop.step as f32 * GAP - way;
                let d = d - all * floor(d / all);
                if d > all - 0.03 { d - all } else { d }
            };
            let mut next = f32::INFINITY;
            let mut here = Vec::new();
            for (i, h) in self.hands.iter().enumerate() {
                let Some(trip) = &h.trip else { continue };
                let d = match h.state {
                    State::Wait { bus, .. } if bus == id => ahead(&trip[0]),
                    State::Ride { bus, .. } if bus == id => ahead(&trip[1]),
                    _ => continue,
                };
                if d < 0.03 {
                    here.push(i);
                } else {
                    next = next.min(d);
                }
            }
            let m = &mut self.movers[b];
            if here.is_empty() || m.rest > STAND {
                m.halt = (next < 4.0).then_some(way + next);
                if here.is_empty() && m.speed > 0.3 {
                    m.rest = 0.0;
                }
                continue;
            }
            m.halt = Some(way);
            m.rest += dt;
            let (rest, at) = (m.rest, m.at);
            for i in here {
                let who = self.hands[i].who();
                let Some(trip) = self.hands[i].trip else { continue };
                match &mut self.hands[i].state {
                    State::Wait { board, .. } => {
                        // First those who want to get out.
                        *board += dt;
                        let k = *board;
                        if let Some(m) = self.movers.iter_mut().find(|m| m.who == who) {
                            m.tread(world, trip[0].stand, trip[0].door, smooth(0.4, STEP_IN, k), dt);
                        }
                        if k >= STEP_IN {
                            self.hands[i].state = State::Ride { bus: id, at };
                            self.dismiss(who);
                        }
                    }
                    State::Ride { .. } if rest > 0.8 => {
                        self.ids = if self.ids >= WORKS - 1 { 1 } else { self.ids + 1 };
                        let mut m = Mover::new(who, self.ids, PERSON);
                        (m.at, m.turn, m.tool) = ([trip[1].door[0], world.height_at(trip[1].door[0], trip[1].door[1]) + 0.024, trip[1].door[1]], trip[1].turn(), self.hands[i].tool());
                        self.movers.push(m);
                        self.hands[i].state = State::Off { since: world.now };
                    }
                    _ => {}
                }
            }
        }
    }

    /// Looks of those who sit in this omnibus.
    pub fn riders(&self, bus: &Mover) -> impl Iterator<Item = &Hand> + '_ {
        let id = bus.id;
        self.hands.iter().filter(move |h| matches!(h.state, State::Ride { bus, .. } if bus == id))
    }
}

/// Everybody on this field.
pub fn on_field(hands: &[Hand], acre: u16) -> impl Iterator<Item = &Hand> {
    hands.iter().filter(move |h| h.acre == acre && matches!(h.state, State::Field { .. } | State::Done { .. }))
}
