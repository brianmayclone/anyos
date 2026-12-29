//! The campaign "The last rail": which tasks are open, what somebody decided
//! and what comes of it. Rules only: no drawing, no network, no files. What
//! there is to do stands in `story/tasks.rs`, the questions in `story/choices.rs`.

#[path = "story/choices.rs"]
pub mod choices;
#[path = "story/curtain.rs"]
pub mod curtain;
#[path = "story/epilogue.rs"]
pub mod epilogue;
#[path = "story/dash.rs"]
pub mod dash;
#[path = "story/voyage.rs"]
pub mod voyage;
#[path = "story/post.rs"]
pub mod post;
#[path = "story/bonds.rs"]
pub mod bonds;
#[path = "story/diary.rs"]
pub mod diary;
#[path = "story/errands.rs"]
pub mod errands;
#[path = "story/pages.rs"]
pub mod pages;
#[path = "story/prologue.rs"]
pub mod prologue;
#[path = "story/sheets.rs"]
pub mod sheets;
#[path = "story/advice.rs"]
pub mod advice;
#[path = "story/voices.rs"]
pub mod voices;
#[path = "story/tasks.rs"]
pub mod tasks;

use alloc::vec::Vec;

use crate::block;
use choices::{Choice, End, CHOICES, KEPT};
use tasks::{Need, Task};

/// People with a part in the story.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Who {
    Mara = 0,
    Jorin = 1,
    Kasper = 2,
    Runa = 3,
    Levin = 4,
}

impl Who {
    pub const ALL: [Who; 5] = [Self::Mara, Self::Jorin, Self::Kasper, Self::Runa, Self::Levin];
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|w| w.name() == name)
    }
    pub fn name(self) -> &'static str {
        ["Mara", "Jorin", "Kasper", "Runa", "Levin"][self as usize]
    }
}

/// Who takes goods: somebody of the story, or whoever lives at a stop.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Taker {
    Cast(Who),
    Stop(i32),
}

impl From<Who> for Taker {
    fn from(who: Who) -> Self {
        Self::Cast(who)
    }
}

/// Marks on each way to the north.
pub const MARKS: usize = 5;
/// Parts of a station: a waiting room, a store and a shed.
pub const PARTS: u32 = 3;
/// Leaks of the old plant.
pub const LEAKS: u32 = 8;
/// Yards of lower houses.
pub const YARDS: u32 = 3;
/// In a save, instead of the number of a task: an answer to a later question.
const ANSWER: u8 = 255;
/// How far trust goes, up and down.
pub const TRUST: i8 = 10;

/// What the tasks look at. All of it is counted by the game, never by the story.
pub struct Facts<'a> {
    pub carries: &'a dyn Fn(block::Id) -> u16,
    /// Blocks of a kind close to the player.
    pub stands: &'a dyn Fn(block::Id) -> u16,
    /// The furthest stop the rails reach from the first station.
    pub joined: i32,
    /// The stop of the line somebody stands at, counted from the first one.
    pub stop: Option<i32>,
    /// Blocks below the ground.
    pub depth: f32,
    pub rides: bool,
    /// Homes that were built in the first village.
    pub homes: u16,
    /// The stop at whose fountain water runs, while somebody is there.
    pub water: Option<i32>,
    /// A storm that was waited for has blown over.
    pub blown: bool,
    /// Wheels, lamps, lifts and the like that run close by.
    pub works: &'a dyn Fn(block::Id) -> u16,
    /// Kilowatts of the strongest line close by.
    pub power: f32,
    /// Villages with electric light at this moment.
    pub lit: u16,
    /// Who cut the line has been caught.
    pub caught: bool,
    /// Old places of the charts somebody has been to.
    pub places: u16,
    /// Marks of the two ways to the north with a stake close to the player,
    /// a bit for each.
    pub staked: [u16; 2],
    /// Marks the rails to the north have passed, and the station there.
    pub line: u16,
    /// Parts of both stations of the northern line, a bit for each.
    pub built: [u16; 2],
    /// Diaries that were read, a bit for each.
    pub read: u16,
    /// Topics that were found out, a bit for each.
    pub known: u32,
    /// Kilowatts of a reactor close at hand that runs without an alarm.
    pub chain: f32,
    /// Percent of the old core that is shut in.
    pub sealed: u16,
    /// Leaks that are closed, a bit for each.
    pub closed: u16,
    /// Water runs in the last village of the north.
    pub spring: bool,
    /// Yards of the lower houses that high water does not reach, a bit for each.
    pub dry: u16,
    /// The flood that was waited for has gone.
    pub flooded: bool,
    /// Homes around the first of these yards.
    pub lower: u16,
    /// Parts of the best Tokamak, by `Part`.
    pub ring: [u16; tasks::Part::COUNT],
    /// Kilowatts of a ring whose gas burns.
    pub burns: f32,
    /// Towns that get all the power they want.
    pub cities: u16,
    /// Since the last look: pages found, temples reached, metres sailed.
    pub pages: u16,
    pub temples: u16,
    pub sailed: u16,
    /// Metres of water above the eyes, and blocks above the bottom.
    pub under: u16,
    pub above: u16,
    /// Animals of a yard, and kinds of machines that run, close by.
    pub herd: u16,
    pub kinds: u16,
    /// Flames put out since the last look.
    pub quenched: u16,
    /// Pieces of coal belts have brought to boilers, fish from below the ice
    /// and metres on foot over it, all since the last look.
    pub fed: u16,
    pub icefish: u16,
    pub frozen: u16,
    /// Beside a lighthouse; metres out from one, and back at it in the dark.
    pub beacon: bool,
    pub voyage: u16,
    pub home: bool,
    pub rescued: u16,
    /// Loads that came past the guards since the last look.
    pub smuggled: u16,
    /// Wolves: places of their trail, shot, kept away, and led on.
    pub trail: u16,
    pub culled: u16,
    pub raids: u16,
    pub led: u16,
    /// The second engine: dug out, at home, and faster than the record.
    pub shed: bool,
    pub second: bool,
    pub record: bool,
    /// Houses a helper has built and how good it is at that; those of the
    /// street count for themselves.
    pub copied: u16,
    pub street: u16,
    pub skill: u16,
    /// A train has come to a village off the line, and what its wagons hold.
    pub branch: bool,
    pub cargo: u16,
    /// Rounds of the mail train in time since the last look, and ripe wheat
    /// under glass close by.
    pub posted: u16,
    pub glass: u16,
    /// The fast train: kilometres per hour just now, and there in time.
    pub swift: u16,
    pub dash: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Refused {
    /// Not open, or not one for this person.
    NotNow,
    /// So many of these are still missing.
    Lacks(block::Id, u16),
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Story {
    /// One bit for each task, by its number.
    done: u128,
    /// Answer to each question, 0 while it is open.
    chosen: [u8; CHOICES.len()],
    trust: [i8; Who::ALL.len()],
    /// What has been handed over for open tasks: task, which need, how many.
    given: Vec<(u8, u8, u16)>,
}

impl Story {
    pub fn is_done(&self, task: u8) -> bool {
        self.done >> task & 1 == 1
    }

    /// The way taken at a question, `None` while it is open.
    pub fn way(&self, choice: u8) -> Option<u8> {
        self.chosen[choice as usize].checked_sub(1)
    }

    pub fn trust(&self, who: Who) -> i8 {
        self.trust[who as usize]
    }

    fn moves(&mut self, by: &[(Who, i8)]) {
        for &(who, n) in by {
            let t = &mut self.trust[who as usize];
            *t = (*t + n).clamp(-TRUST, TRUST);
        }
    }

    /// Belongs to the way somebody has taken.
    fn fits(&self, task: &Task) -> bool {
        task.only.is_none_or(|(choice, way)| self.way(choice) == Some(way))
    }

    /// Whether what comes before is over. A task of a way not taken never
    /// holds anything up.
    fn free(&self, task: &Task) -> bool {
        task.after.iter().all(|&n| self.is_done(n) || tasks::by_number(n).is_some_and(|t| self.closed(t)))
    }

    /// Can no longer come, as somebody decided otherwise.
    fn closed(&self, task: &Task) -> bool {
        task.only.is_some_and(|(choice, way)| self.way(choice).is_some_and(|w| w != way))
    }

    /// Everything there is to do now, the main story first.
    pub fn open(&self) -> impl Iterator<Item = &'static Task> + '_ {
        let of = move |side: bool| tasks::all().filter(move |t| t.side == side && !self.is_done(t.number) && self.fits(t) && self.free(t));
        of(false).chain(of(true))
    }

    fn brought(&self, task: &Task) -> bool {
        task.needs.iter().enumerate().all(|(i, n)| n.goods().is_none_or(|(_, _, most)| self.handed(task.number, i) >= most))
    }

    /// Keep what cannot be seen any more later.
    fn note(&mut self, task: u8, need: u8, n: u16) {
        match self.given.iter_mut().find(|g| (g.0, g.1) == (task, need)) {
            Some(g) => g.2 += n,
            None => self.given.push((task, need, n)),
        }
    }

    /// The open task somebody has to talk about: one they wait for things
    /// for, or one they tell of. The main story comes first, unless somebody
    /// brings something for another task.
    pub fn business(&self, who: impl Into<Taker>, carries: impl Fn(block::Id) -> u16) -> Option<&'static Task> {
        let who = who.into();
        let waits = |t: &Task, id: &dyn Fn(block::Id) -> bool| t.needs.iter().enumerate().any(|(i, n)| n.goods().is_some_and(|(to, what, most)| to == who && self.handed(t.number, i) < most && id(what)));
        let tells = |t: &Task| t.told.is_some_and(|(by, _)| who == Taker::Cast(by));
        let brings = |t: &Task| waits(t, &|id| carries(id) > 0);
        let rank = |t: &Task| match () {
            _ if !t.side && waits(t, &|_| true) => 0,
            _ if brings(t) => 1,
            _ if !t.side && tells(t) => 2,
            _ if waits(t, &|_| true) => 3,
            _ if tells(t) => 4,
            _ => 5,
        };
        self.open().map(|t| (rank(t), t)).filter(|t| t.0 < 5).min_by_key(|t| t.0).map(|t| t.1)
    }

    /// The question of an open task, once everything for it was brought.
    pub fn question(&self) -> Option<(u8, &'static Choice)> {
        self.open().filter(|t| self.brought(t)).flat_map(|t| t.needs).find_map(|n| match n {
            Need::Decide(c) if self.way(*c).is_none() => Some((*c, &CHOICES[*c as usize])),
            _ => None,
        })
    }

    /// Decide. It cannot be taken back.
    pub fn decide(&mut self, choice: u8, way: u8) -> bool {
        let Some((open, c)) = self.question() else { return false };
        let Some(w) = c.ways.get(way as usize).filter(|_| open == choice) else { return false };
        self.chosen[choice as usize] = way + 1;
        self.moves(w.trust);
        true
    }

    pub fn handed(&self, task: u8, need: usize) -> u16 {
        self.given.iter().find(|g| (g.0, g.1) == (task, need as u8)).map_or(0, |g| g.2)
    }

    /// Give somebody what they wait for. What changes hands comes out; it is
    /// kept, so a long list can be brought in several loads.
    pub fn hand(&mut self, who: impl Into<Taker>, carries: impl Fn(block::Id) -> u16) -> Result<(block::Id, u16), Refused> {
        let who = who.into();
        let mut lacks = Refused::NotNow;
        let mut found = None;
        'search: for task in self.open() {
            for (i, need) in task.needs.iter().enumerate() {
                let Some((to, id, most)) = need.goods() else { continue };
                let left = most.saturating_sub(self.handed(task.number, i));
                if to != who || left == 0 {
                    continue;
                }
                let n = carries(id).min(left);
                if n > 0 {
                    found = Some((task.number, i as u8, id, n));
                    break 'search;
                }
                if lacks == Refused::NotNow {
                    lacks = Refused::Lacks(id, left);
                }
            }
        }
        let (task, need, id, n) = found.ok_or(lacks)?;
        self.note(task, need, n);
        Ok((id, n))
    }

    /// Marks of a way that got their stake, a bit for each.
    pub fn surveyed(&self, way: u8) -> u16 {
        self.counted(Need::Survey(way))
    }

    /// Bits that count for an open need.
    pub fn counted(&self, need: Need) -> u16 {
        self.open().find_map(|t| t.needs.iter().position(|n| *n == need).map(|i| self.handed(t.number, i))).unwrap_or(0)
    }

    /// How far a need is: what there is and what it takes.
    pub fn progress(&self, task: &Task, need: usize, f: &Facts) -> (u32, u32) {
        match task.needs[need] {
            Need::Bring(_, _, n) | Need::Supply(_, _, n) => (self.handed(task.number, need) as u32, n as u32),
            Need::Carry(id, n) => ((f.carries)(id).min(n) as u32, n as u32),
            Need::Stand(id, n) => ((f.stands)(id).min(n) as u32, n as u32),
            Need::Join(k) => (f.joined.clamp(0, k) as u32, k as u32),
            Need::Reach(stop) => ((f.stop == Some(stop)) as u32, 1),
            Need::Depth(n) => (f.depth.clamp(0.0, n as f32) as u32, n as u32),
            Need::Ride => (f.rides as u32, 1),
            Need::Skilled(n) => (f.skill as u32, n as u32),
            Need::Branch => (f.branch as u32, 1),
            Need::Cargo(n) => (f.cargo as u32, n as u32),
            Need::Beacon => (f.beacon as u32, 1),
            Need::Shed => (f.shed as u32, 1),
            Need::Second => (f.second as u32, 1),
            Need::Record(_) => (f.record as u32, 1),
            Need::Homes(n) => (f.homes.min(n) as u32, n as u32),
            Need::Water(_) | Need::Storm | Need::Catch | Need::Tell(_) | Need::Spring | Need::Flood | Need::Under(_) => (self.handed(task.number, need).min(1) as u32, 1),
            Need::Voyage(n) | Need::Works(_, n) | Need::Power(n) | Need::Lit(n) | Need::Chain(n) | Need::Burns(n) | Need::Swift(n) => {
                let there = match task.needs[need] {
                    _ if self.handed(task.number, need) > 0 => n,
                    Need::Works(id, _) => (f.works)(id),
                    Need::Voyage(_) => f.voyage,
                    Need::Swift(_) => f.swift,
                    Need::Power(_) => f.power as u16,
                    Need::Chain(_) => f.chain as u16,
                    Need::Burns(_) => f.burns as u16,
                    _ => f.lit,
                };
                (there.min(n) as u32, n as u32)
            }
            Need::Places(n) => (f.places.min(n) as u32, n as u32),
            Need::Survey(_) => (self.handed(task.number, need).count_ones(), MARKS as u32),
            Need::Station(_) => (self.handed(task.number, need).count_ones(), PARTS),
            Need::Leaks => (self.handed(task.number, need).count_ones(), LEAKS),
            Need::Dams => (self.handed(task.number, need).count_ones(), YARDS),
            Need::Ring(part, n) => (f.ring[part as usize].min(n) as u32, n as u32),
            Need::Fed(n) | Need::IceFish(n) | Need::Frozen(n) | Need::Pages(n) | Need::Temples(n) | Need::Sail(n) | Need::Quench(n) | Need::Rescue(n) | Need::Smuggle(n) | Need::Trail(n) | Need::Cull(n) | Need::Raids(n) | Need::Lead(n) | Need::Copied(n) | Need::Street(n) | Need::Post(n) => (self.handed(task.number, need).min(n) as u32, n as u32),
            Need::Above(n) => (f.above.min(n) as u32, n as u32),
            Need::Dash(_) => (f.dash as u32, 1),
            Need::Glass(n) => (f.glass.min(n) as u32, n as u32),
            Need::Herd(n) => (f.herd.min(n) as u32, n as u32),
            Need::Kinds(n) => (f.kinds.min(n) as u32, n as u32),
            Need::Cities(n) => (f.cities.min(n) as u32, n as u32),
            Need::Lower(n) => (f.lower.min(n) as u32, n as u32),
            Need::Seal(n) => (f.sealed.min(n) as u32, n as u32),
            Need::Known(topic) => (f.known >> topic & 1, 1),
            Need::Read => (self.handed(task.number, need).count_ones(), pages::PAGES.len() as u32),
            Need::Line(_) => (f.line.count_ones(), MARKS as u32 + 1),
            Need::Decide(c) => (self.way(c).is_some() as u32, 1),
        }
    }

    /// Note what is over. The finished tasks come out.
    pub fn check(&mut self, f: &Facts) -> Vec<&'static Task> {
        let seen: Vec<(u8, u8)> = self
            .open()
            .flat_map(|t| t.needs.iter().enumerate().map(move |(i, n)| (t.number, i, n)))
            .filter(|(t, i, n)| self.handed(*t, *i) == 0 && n.glimpsed(f))
            .map(|(t, i, _)| (t, i as u8))
            .collect();
        seen.into_iter().for_each(|(t, i)| self.note(t, i, 1));
        // Every stake, part and page counts for itself, and stays counted.
        let marks: Vec<(u8, u8, u16)> = self
            .open()
            .flat_map(|t| t.needs.iter().enumerate().map(move |(i, n)| (t.number, i, n)))
            .filter_map(|(t, i, n)| n.marks(f).map(|seen| (t, i as u8, seen & !self.handed(t, i))))
            .filter(|s| s.2 != 0)
            .collect();
        marks.into_iter().for_each(|(t, i, new)| self.note(t, i, new));
        // Ways and finds add up, but never to more than it takes.
        let gains: Vec<(u8, u8, u16)> = self
            .open()
            .flat_map(|t| t.needs.iter().enumerate().map(move |(i, n)| (t.number, i, n)))
            .filter_map(|(t, i, n)| n.gains(f).map(|(new, most)| (t, i as u8, new.min(most - self.handed(t, i).min(most)))))
            .filter(|s| s.2 != 0)
            .collect();
        gains.into_iter().for_each(|(t, i, new)| self.note(t, i, new));
        let over: Vec<&'static Task> = self.open().filter(|t| (0..t.needs.len()).all(|i| { let (has, all) = self.progress(t, i, f); has >= all })).collect();
        for t in &over {
            self.done |= 1 << t.number;
            self.given.retain(|g| g.0 != t.number);
            self.moves(t.trust);
        }
        over
    }

    /// The chapter of the main story, from 1.
    pub fn chapter(&self) -> u8 {
        self.open().find(|t| !t.side).map_or_else(|| tasks::all().filter(|t| self.is_done(t.number)).map(|t| t.chapter).max().unwrap_or(1), |t| t.chapter)
    }

    /// How it ends, once the last question is answered.
    pub fn end(&self) -> Option<End> {
        choices::end(self)
    }

    /// Everything as small numbers, for saves and the network.
    pub fn pack(&self) -> Vec<u8> {
        let mut out = self.done.to_le_bytes().to_vec();
        out.extend(&self.chosen[..KEPT]);
        out.extend(self.trust.map(|t| t as u8));
        for &(task, need, n) in &self.given {
            out.extend([task, need, n as u8, (n >> 8) as u8]);
        }
        for (i, way) in self.chosen.iter().enumerate().skip(KEPT).filter(|c| *c.1 != 0) {
            out.extend([ANSWER, i as u8, *way, 0]);
        }
        out
    }

    /// `None` if this cannot come from `pack`.
    pub fn unpack(b: &[u8]) -> Option<Self> {
        let (done, b) = b.split_at_checked(16)?;
        let (chosen, b) = b.split_at_checked(KEPT)?;
        let (trust, b) = b.split_at_checked(Who::ALL.len())?;
        let mut s = Self { done: u128::from_le_bytes(done.try_into().ok()?), ..Self::default() };
        s.chosen[..KEPT].copy_from_slice(chosen);
        s.trust.iter_mut().zip(trust).for_each(|(t, v)| *t = (*v as i8).clamp(-TRUST, TRUST));
        if b.len() % 4 != 0 {
            return None;
        }
        for g in b.chunks_exact(4).filter(|g| g[0] == ANSWER) {
            *s.chosen.get_mut(g[1] as usize)? = g[2];
        }
        if CHOICES.iter().zip(&s.chosen).any(|(c, w)| *w as usize > c.ways.len()) {
            return None;
        }
        s.given = b.chunks_exact(4).filter(|g| g[0] != ANSWER).map(|g| (g[0], g[1], g[2] as u16 | (g[3] as u16) << 8)).collect();
        Some(s)
    }
}
