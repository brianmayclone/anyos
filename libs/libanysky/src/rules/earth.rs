//! Earthworks: what the player draws into the ground, and the machines that
//! do it corner by corner. The steam excavator shapes soil, the rock mill
//! steep walls and tunnels, the dredger beds for streams.

use alloc::vec::Vec;

use super::goods::Good;
use super::island::{index, inside, place, Ground, Top};
use super::kinds::Kind;
use super::land::{corner, BASE, ROW, TOP};
use super::links::{between, Link, Span};
use super::reclaim::Fill;
use super::world::{Note, World};
use super::Refused;

/// Fields along each side that one job may cover.
pub const WIDE: i32 = 16;
/// Steps the excavator gets over, more is rock.
pub const SOFT: u8 = 2;
/// Steps a machine moves in one round.
pub const STEPS: u32 = 4;
/// Jobs that can wait on one isle.
pub const JOBS: usize = 24;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shaping {
    /// Everything as high as the first field.
    Level,
    /// A straight way up or down from the first field to the last.
    Ramp,
    /// One step each.
    Raise,
    Lower,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Task {
    /// Corners and how high they shall be, in rock or in soil.
    Ground { rock: bool, corners: Vec<(u16, u8)> },
    /// Fields and their water, from the source down.
    Canal(Vec<(u16, u8)>),
    /// So many steps are left.
    Tunnel(Link, u16),
    /// New land over the sky.
    Fill(Fill),
    /// Down to the vein below the pump on this field, so many steps are left.
    Bore(u16, u16),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Dig {
    pub task: Task,
    /// Steps there were in the beginning.
    pub whole: u32,
}

/// What a job would do, before it is given.
#[derive(Default, Debug)]
pub struct Survey {
    /// How high they shall be, and whether it takes the rock mill.
    pub corners: Vec<([i32; 2], u8, bool)>,
    /// Corners that hold something up, or are rock and there is no mill.
    pub blocked: Vec<[i32; 2]>,
    pub dug: u32,
    pub filled: u32,
    pub rock: bool,
}

impl World {
    /// Seconds the machines of this isle need for so many steps.
    pub fn digging_time(&self, kind: Kind, steps: u32) -> u32 {
        self.digging_time_at(kind, steps, 1)
    }

    /// Working time of the machines that can reach this height, without haulage.
    pub fn digging_time_at(&self, kind: Kind, steps: u32, required: u8) -> u32 {
        if kind == Kind::Digger {
            let speed: u32 = self.all().filter(|(_, b)| b.kind == kind && b.level >= required).map(|(_, b)| super::haul::spec(b.level).steps).sum();
            return (steps * 60).div_ceil(speed.max(30));
        }
        let ms = kind.spec().recipe.as_ref().map_or(0, |r| r.ms) / if kind == Kind::Dredger { 1 } else { STEPS };
        steps * ms / 1000 / (self.count(kind) as u32).max(1)
    }
}

impl Task {
    /// Who can do it.
    pub fn machine(&self) -> Kind {
        match self {
            Task::Ground { rock: false, .. } | Task::Fill(_) | Task::Bore(..) => Kind::Digger,
            Task::Ground { .. } | Task::Tunnel(..) => Kind::Miller,
            Task::Canal(_) => Kind::Dredger,
        }
    }
    pub fn name(&self) -> &'static str {
        match self {
            Task::Ground { rock: false, .. } => "Erdarbeiten",
            Task::Ground { .. } => "Fels fräsen",
            Task::Canal(_) => "Bachbett",
            Task::Tunnel(..) => "Tunnel",
            Task::Fill(_) => "Neues Land",
            Task::Bore(..) => "Quelle bohren",
        }
    }
}

impl Kind {
    /// Whether it works on what is drawn into the ground.
    pub fn digs(self) -> bool {
        matches!(self, Kind::Digger | Kind::Miller | Kind::Dredger)
    }
}

/// The four fields around a corner.
fn around(x: i32, y: i32) -> [[i32; 2]; 4] {
    [[x - 1, y - 1], [x, y - 1], [x - 1, y], [x, y]]
}

impl World {
    /// How low this corner may become at most, `None` if it holds something up:
    /// a building, a road, a platform on posts.
    fn bottom(&self, x: i32, y: i32) -> Option<u8> {
        if !(1..ROW - 1).contains(&x) || !(1..ROW - 1).contains(&y) {
            return None;
        }
        let (mut rock, mut low) = (false, 0);
        for [a, b] in around(x, y) {
            let f = self.field(a, b);
            match f.ground {
                Ground::Sky => {}
                Ground::Deck if !f.posts => {}
                Ground::Water => low = low.max(f.level),
                Ground::Rock if f.building == 0 && f.top == Top::Free && !self.settled(index(a, b)) => rock = true,
                _ => return None,
            }
        }
        rock.then_some(low)
    }
    /// Whether a wall beside this corner is too steep for a shovel.
    fn rocky(&self, x: i32, y: i32) -> bool {
        around(x, y).into_iter().filter(|[a, b]| self.field(*a, *b).ground == Ground::Rock).any(|[a, b]| {
            let c = self.soil(a, b);
            c.iter().max().unwrap_or(&0) - c.iter().min().unwrap_or(&0) > SOFT
        })
    }

    /// What shaping the ground from one field to another would mean.
    pub fn survey(&self, how: Shaping, from: [i32; 2], to: [i32; 2]) -> Result<Survey, Refused> {
        if !inside(from[0], from[1]) || self.field(from[0], from[1]).ground == Ground::Sky {
            return Err(Refused::Sky);
        }
        let to = [0, 1].map(|k| to[k].clamp(from[k] - WIDE + 1, from[k] + WIDE - 1));
        let mut goals: Vec<([i32; 2], i32)> = Vec::new();
        let area = |goals: &mut Vec<([i32; 2], i32)>, goal: &dyn Fn(i32, i32) -> i32| {
            for (n, y) in (from[1].min(to[1])..=from[1].max(to[1]) + 1).enumerate() {
                let row = from[0].min(to[0])..=from[0].max(to[0]) + 1;
                // There and back, as a machine would drive.
                let row: Vec<i32> = if n % 2 == 0 { row.collect() } else { row.rev().collect() };
                goals.extend(row.into_iter().map(|x| ([x, y], goal(x, y))));
            }
        };
        match how {
            Shaping::Level => {
                let c = self.corners(from[0], from[1]).map(i32::from);
                let mid = (c.iter().sum::<i32>() + 2) / 4;
                area(&mut goals, &|_, _| mid);
            }
            Shaping::Raise => area(&mut goals, &|x, y| i32::from(self.level(x, y)) + 1),
            Shaping::Lower => area(&mut goals, &|x, y| i32::from(self.level(x, y)) - 1),
            Shaping::Ramp => {
                let d = [to[0] - from[0], to[1] - from[1]];
                let along_x = d[0].abs() >= d[1].abs();
                let far = if along_x { d[0] } else { d[1] };
                let (count, step) = (far.abs() + 1, if far < 0 { -1 } else { 1 });
                // Edge number i across the way, the first one before the first field.
                let edge = |i: i32| {
                    let back = i32::from(step < 0);
                    if along_x { [[from[0] + step * i + back, from[1]], [from[0] + step * i + back, from[1] + 1]] } else { [[from[0], from[1] + step * i + back], [from[0] + 1, from[1] + step * i + back]] }
                };
                let height = |i: i32| { let [a, b] = edge(i); (i32::from(self.level(a[0], a[1])) + i32::from(self.level(b[0], b[1])) + 1) / 2 };
                let (a, b) = (height(0), height(count));
                if (b - a).abs() > count {
                    return Err(Refused::Sheer);
                }
                for i in 0..=count {
                    // Rounded to the nearest step, the same in both directions.
                    let h = a + ((b - a) * i * 2 + count * (b - a).signum()) / (2 * count);
                    goals.extend(edge(i).map(|p| (p, h)));
                }
            }
        }
        let (mut s, mill) = (Survey::default(), self.count(Kind::Miller) > 0);
        for ([x, y], goal) in goals {
            if !(0..ROW).contains(&x) || !(0..ROW).contains(&y) {
                continue;
            }
            let now = i32::from(self.level(x, y));
            if goal == now {
                continue;
            }
            // Nothing to do where there is only sky.
            if around(x, y).into_iter().all(|[a, b]| matches!(self.field(a, b).ground, Ground::Sky | Ground::Deck) && !self.field(a, b).posts) {
                continue;
            }
            match self.bottom(x, y) {
                Some(low) if (i32::from(low)..=i32::from(TOP)).contains(&goal) => {
                    let rock = self.rocky(x, y);
                    s.rock |= rock;
                    if rock && !mill {
                        s.blocked.push([x, y]);
                        continue;
                    }
                    s.dug += (now - goal).max(0) as u32;
                    s.filled += (goal - now).max(0) as u32;
                    s.corners.push(([x, y], goal as u8, rock));
                }
                _ => s.blocked.push([x, y]),
            }
        }
        Ok(s)
    }

    /// Whether a machine for this task stands on this isle.
    pub(super) fn has_machine(&self, kind: Kind) -> Result<(), Refused> {
        if self.count(kind) > 0 {
            return Ok(());
        }
        Err(match kind { Kind::Digger => Refused::NoDigger, Kind::Miller => Refused::NoMiller, _ => Refused::NoDredger })
    }

    pub(super) fn shape(&mut self, how: Shaping, from: [i32; 2], to: [i32; 2]) -> Result<(), Refused> {
        let s = self.survey(how, from, to)?;
        // Half a ramp is of no use to anybody.
        if s.corners.is_empty() || (how == Shaping::Ramp && !s.blocked.is_empty()) {
            return Err(if s.rock { Refused::NoMiller } else if s.blocked.is_empty() { Refused::Even } else { Refused::Held });
        }
        if self.digs.len() + 2 > JOBS {
            return Err(Refused::Swamped);
        }
        if s.corners.iter().any(|c| !c.2) {
            self.has_machine(Kind::Digger)?;
        }
        for rock in [false, true] {
            let corners: Vec<(u16, u8)> = s.corners.iter().filter(|c| c.2 == rock).map(|([x, y], h, _)| (corner(*x, *y) as u16, *h)).collect();
            if !corners.is_empty() {
                let whole = corners.iter().map(|(c, h)| u32::from(self.land[usize::from(*c)].abs_diff(*h))).sum();
                self.order(Task::Ground { rock, corners }, whole)?;
            }
        }
        Ok(())
    }

    pub(super) fn order(&mut self, task: Task, whole: u32) -> Result<(), Refused> {
        self.has_machine(task.machine())?;
        if self.digs.len() >= JOBS {
            return Err(Refused::Swamped);
        }
        self.digs.push(Dig { task, whole });
        self.lay_out();
        Ok(())
    }
    /// The job is called off. What was paid for a tunnel comes back.
    pub(super) fn drop_dig(&mut self, n: u8) -> Result<(), Refused> {
        if usize::from(n) >= self.digs.len() {
            return Err(Refused::Nothing);
        }
        let dig = self.digs.remove(usize::from(n));
        match dig.task {
            Task::Tunnel(link, _) => self.refund_link(&link),
            Task::Fill(mut fill) => self.take_back(&mut fill),
            // Nobody wants a pump without a well.
            Task::Bore(at, _) => if let Some(n) = self.bores(at) { self.demolish(n)?; },
            _ => {}
        }
        self.lay_out();
        Ok(())
    }

    /// Steps a job still needs.
    pub fn steps_left(&self, dig: &Dig) -> u32 {
        match &dig.task {
            Task::Ground { corners, .. } => corners.iter().map(|(c, h)| u32::from(self.land[usize::from(*c)].abs_diff(*h))).sum(),
            Task::Canal(fields) => fields.len() as u32,
            Task::Tunnel(_, left) => u32::from(*left),
            Task::Fill(fill) => fill.steps(),
            Task::Bore(_, left) => u32::from(*left),
        }
    }

    /// Where a machine of this kind works next: the job and its corner or
    /// field. First it digs, so that there is something to fill with.
    pub fn next_dig(&self, kind: Kind) -> Option<(usize, u16)> {
        self.next_for(kind, u8::MAX)
    }
    pub(super) fn next_for(&self, kind: Kind, level: u8) -> Option<(usize, u16)> {
        let spoil = self.stock[Good::Spoil as usize] > 0;
        self.digs.iter().enumerate().filter(|(_, d)| d.task.machine() == kind).find_map(|(n, d)| {
            let at = match &d.task {
                Task::Ground { corners, .. } => {
                    let find = |down: bool| corners.iter().find(|(c, h)| if down { self.land[usize::from(*c)] > *h } else { self.land[usize::from(*c)] < *h }).map(|c| c.0);
                    find(true).or_else(|| if spoil { find(false) } else { None })?
                }
                Task::Canal(fields) => fields.last()?.0,
                Task::Tunnel(link, _) => link.from,
                Task::Bore(at, _) => *at,
                Task::Fill(fill) => {
                    if level < fill.required || self.waiting_for(fill).is_some() { return None; }
                    self.next_load(fill)?.0
                }
            };
            Some((n, at))
        })
    }
    /// What the machines of this kind wait for.
    pub fn dig_lacks(&self, kind: Kind) -> Option<Good> {
        if self.next_dig(kind).is_some() {
            return None;
        }
        self.digs.iter().filter(|d| d.task.machine() == kind).find_map(|d| match &d.task {
            Task::Ground { .. } => Some(Good::Spoil),
            Task::Fill(fill) => self.waiting_for(fill).filter(|g| {
                self.stock[*g as usize] <= 0 && !fill.trucks.iter().any(|t| {
                    super::haul::MATERIAL.into_iter().zip(t.load).any(|(item, qty)| item == *g && qty > 0)
                })
            }),
            _ => None,
        })
    }

    /// The place in the picture where a machine of this kind works, and to
    /// which side of `AROUND` it has to look, if that matters.
    pub fn dig_site(&self, kind: Kind) -> Option<([f32; 2], Option<u8>)> {
        self.site_for(kind, u8::MAX)
    }
    pub fn dig_site_at(&self, yard: u16) -> Option<([f32; 2], Option<u8>)> {
        let b = self.building(yard)?;
        self.site_for(b.kind, b.level)
    }
    fn site_for(&self, kind: Kind, level: u8) -> Option<([f32; 2], Option<u8>)> {
        let (n, at) = self.next_for(kind, level)?;
        Some(match &self.digs[n].task {
            Task::Ground { .. } => ([f32::from(at % ROW as u16), f32::from(at / ROW as u16)], None),
            Task::Canal(_) => (place(usize::from(at)).map(|v| v as f32 + 0.5), None),
            // Beside the pump, with the arm over the hole.
            Task::Bore(..) => { let [x, y] = place(usize::from(at)); ([x as f32 + 3.6, y as f32 + 1.5], Some(2)) }
            Task::Tunnel(link, _) => {
                let [a, b] = link.ends();
                (a.map(|v| v as f32 + 0.5), between(a, b).map(|b| b.1))
            }
            Task::Fill(_) => {
                // From firm ground, best from where nothing stands.
                let [x, y] = place(usize::from(at));
                let side = (0..4u8).filter(|s| { let [a, b] = World::neighbour(x, y, *s); self.field(a, b).ground != Ground::Sky })
                    .min_by_key(|s| { let [a, b] = World::neighbour(x, y, *s); let f = self.field(a, b); (f.building > 0, f.ground == Ground::Water, f.top != Top::Free) })?;
                (World::neighbour(x, y, side).map(|v| v as f32 + 0.5), Some((side + 2) % 4))
            }
        })
    }

    fn heap(&mut self) {
        // What finds no room goes over the edge.
        let room = self.room();
        let s = &mut self.stock[Good::Spoil as usize];
        *s += i32::from(*s < room);
        self.made[Good::Spoil as usize] += 1;
    }

    /// A machine has done one round.
    pub(super) fn dig(&mut self, yard: u16, kind: Kind) {
        let Some(b) = self.building(yard) else { return };
        let level = b.level;
        let steps = match kind {
            // A round takes eight seconds, 7.5 rounds a minute.
            Kind::Digger => super::haul::spec(level).steps * 8 / 60,
            Kind::Dredger => 1,
            _ => STEPS,
        };
        for _ in 0..steps {
            let Some((n, at)) = self.next_for(kind, level) else { return };
            let mut dig = self.digs.remove(n);
            let mut laid = true;
            match &mut dig.task {
                Task::Ground { corners, .. } => {
                    let goal = corners.iter().find(|c| c.0 == at).map_or(BASE, |c| c.1);
                    let up = self.land[usize::from(at)] < goal;
                    if up {
                        self.land[usize::from(at)] += 1;
                        self.stock[Good::Spoil as usize] -= 1;
                    } else {
                        self.land[usize::from(at)] -= 1;
                        self.heap();
                    }
                    laid = false;
                }
                Task::Canal(fields) => {
                    if let Some((i, level)) = fields.pop() {
                        self.wet(usize::from(i), level);
                        self.heap();
                    }
                }
                Task::Tunnel(link, left) => {
                    *left = left.saturating_sub(1);
                    if *left == 0 {
                        self.links.push(*link);
                        // Somebody may have taken the road at an end away.
                        for i in [link.from, link.to] {
                            let f = &mut self.fields[usize::from(i)];
                            f.top = if f.top == Top::Free { Top::Road } else { f.top };
                        }
                    }
                    self.heap();
                }
                Task::Fill(fill) => laid = self.fill_up(fill),
                Task::Bore(_, left) => {
                    *left = left.saturating_sub(1);
                    laid = *left == 0;
                    self.heap();
                }
            }
            self.digs.insert(n, dig);
            self.changed = self.changed.wrapping_add(1);
            let jobs = self.digs.len();
            self.tidy_digs();
            if self.digs.len() < jobs && !laid {
                // New level ground may belong to the lake of a weir.
                let weirs: Vec<u16> = self.all().filter(|(_, b)| b.kind == Kind::Weir).map(|b| b.0).collect();
                laid = !weirs.is_empty();
                weirs.into_iter().for_each(|n| self.dam(n));
            }
            if laid {
                self.lay_out();
            }
        }
    }
    /// They look for work every few seconds, earth to fill with may have come.
    pub(super) fn wake_diggers(&mut self) {
        if self.digs.is_empty() {
            return;
        }
        self.send_trucks();
        for n in 0..self.buildings.len() as u16 {
            if self.building(n).is_some_and(|b| b.kind.digs()) {
                self.begin(n);
            }
        }
    }

    /// Forget what is done or has become impossible because somebody built there.
    pub(super) fn tidy_digs(&mut self) {
        if self.digs.is_empty() {
            return;
        }
        let mut digs = core::mem::take(&mut self.digs);
        digs.retain_mut(|d| match &mut d.task {
            Task::Ground { corners, .. } => {
                corners.retain(|(c, h)| {
                    let (x, y) = (i32::from(*c) % ROW, i32::from(*c) / ROW);
                    self.land[usize::from(*c)] != *h && self.bottom(x, y).is_some_and(|low| low <= *h)
                });
                !corners.is_empty()
            }
            Task::Canal(fields) => !fields.is_empty() && fields.iter().all(|(i, _)| self.dry(usize::from(*i))),
            Task::Tunnel(link, left) => {
                if *left > 0 && self.can_span(Span::Tunnel, link.ends()[0], link.ends()[1]).is_err() {
                    self.refund_link(&link.clone());
                    return false;
                }
                *left > 0
            }
            Task::Fill(fill) => self.tidy_fill(fill),
            Task::Bore(at, left) => *left > 0 && self.bores(*at).is_some(),
        });
        self.digs = digs;
        if self.digs.is_empty() && self.here == self.looks {
            self.say(Note::Dug);
        }
    }
}
