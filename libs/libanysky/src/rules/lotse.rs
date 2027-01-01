//! LOTSE. The machine mind looks at every isle four times a minute and does
//! what the player could do too, with the same commands. How often it finds
//! something to do depends on how long it had a task. Fixed numbers, no magic.

use alloc::vec::Vec;

use super::goods::{self, Good};
use super::kinds::{holds, Kind};
use super::people::NEEDS;
use super::research::{topic, Topic, TOPICS};
use super::ships::MOST;
use super::time::Event;
use super::trade::{Deal, Order};
use super::world::{Note, World};
use super::Command;

pub const EVERY: u64 = 15_000;
/// Computing power for each task, and for the rules of the player.
pub const COST: i32 = 5;
pub const TASKS: usize = 6;
pub const RULES: usize = 6;

pub struct Task {
    pub name: &'static str,
    pub text: &'static str,
}
pub static LIST: [Task; TASKS] = [
    Task { name: "Lager", text: "hält Maschinen an, deren Ware niemand mehr braucht" },
    Task { name: "Energie", text: "schaltet bei Mangel große Verbraucher ab und später wieder an" },
    Task { name: "Handel", text: "verkauft Überfluss und kauft, was Bewohnern fehlt" },
    Task { name: "Häuser", text: "wertet zufriedene Häuser auf" },
    Task { name: "Linien", text: "lädt Luftschiffe mit dem, was drüben fehlt" },
    Task { name: "Forschung", text: "erforscht das Günstigste zuerst" },
];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(u8)]
pub enum Mode {
    #[default]
    Off,
    /// Proposes and waits for an answer.
    Ask,
    Act,
}

/// "When there is less than 50 brass, stop the gear shops."
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rule {
    pub good: Good,
    pub above: bool,
    pub level: u16,
    pub kind: Kind,
    pub on: bool,
}
impl Default for Rule {
    fn default() -> Self {
        Rule { good: Good::Brass, above: false, level: 50, kind: Kind::GearShop, on: false }
    }
}

/// Something LOTSE would like to do.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Wish {
    pub task: u8,
    pub isle: u8,
    pub what: Command,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Lotse {
    pub modes: [Mode; TASKS],
    /// Rounds each task has been running, for its experience.
    pub rounds: [u32; TASKS],
    pub wishes: Vec<Wish>,
    pub count: u32,
    /// Rounds in which it was free in most tasks.
    pub free: u32,
    /// Cores it has taken for a store of its own.
    pub own: u32,
    pub deeds: u32,
}

impl Lotse {
    /// 1 to 4 for how often it looks.
    pub fn skill(&self, task: usize) -> u32 {
        1 + u32::from(self.rounds[task] > 80) + u32::from(self.rounds[task] > 240) + u32::from(self.rounds[task] > 720)
    }
    /// How the story ends: 1 kept small, 2 a partner, 3 free.
    pub fn trust(&self) -> u8 {
        if self.own >= 10 { 3 } else if self.free > 40 { 2 } else { 1 }
    }
    pub fn needs(&self, rules: bool) -> i32 {
        COST * (self.modes.iter().filter(|m| **m != Mode::Off).count() as i32 + i32::from(rules))
    }
}

impl World {
    /// Computing power of all isles, and what is asked of it.
    pub fn thinking(&self) -> (i32, i32) {
        let rules = !self.rules.is_empty() || self.isles.iter().any(|i| !i.rules.is_empty());
        let sum = |k: usize| self.thinks[k] + self.isles.iter().map(|i| i.thinks[k]).sum::<i32>();
        (sum(0) + if self.lotse.own >= 10 { 10 } else { 0 }, sum(1) + self.lotse.needs(rules))
    }
    /// Whether LOTSE is there at all and has power to think.
    pub fn awake(&self) -> bool {
        let (gives, asks) = self.thinking();
        self.knows(Topic::Lotse) && gives > 0 && gives >= asks
    }

    pub(super) fn think(&mut self) {
        self.at(self.now + EVERY, Event::Think);
        if !self.awake() {
            return;
        }
        self.lotse.count = self.lotse.count.wrapping_add(1);
        let here = self.here;
        let modes = self.lotse.modes;
        for k in 0..self.isles.len() as u8 {
            self.enter(k);
            self.follow_rules();
            for (task, mode) in modes.into_iter().enumerate() {
                let every = 5 - self.lotse.skill(task);
                if mode == Mode::Off || self.lotse.count % every != 0 {
                    continue;
                }
                let Some(what) = self.wish(task) else { continue };
                if mode == Mode::Act {
                    if self.carry_out(task as u8, what) {
                        self.lotse.deeds += 1;
                    }
                } else if self.lotse.wishes.len() < 8 && !self.lotse.wishes.iter().any(|w| w.isle == k && w.task == task as u8) {
                    self.lotse.wishes.push(Wish { task: task as u8, isle: k, what });
                    self.say(Note::Wish(task as u8));
                }
            }
        }
        self.enter(here);
        for (n, mode) in modes.into_iter().enumerate() {
            self.lotse.rounds[n] += u32::from(mode != Mode::Off);
        }
        let free = modes.iter().filter(|m| **m == Mode::Act).count();
        self.lotse.free += u32::from(free >= 3);
        self.own_project(free);
    }

    /// With enough freedom it begins something of its own.
    fn own_project(&mut self, free: usize) {
        if free < 4 || self.lotse.own >= 10 || self.lotse.free < 80 || self.lotse.free % 20 != 0 {
            return;
        }
        let here = self.here;
        for k in 0..self.isles.len() as u8 {
            self.enter(k);
            if self.stock[Good::Core as usize] > 4 {
                self.stock[Good::Core as usize] -= 1;
                self.lotse.own += 1;
                if self.lotse.own == 1 || self.lotse.own == 10 {
                    self.say(Note::Project(self.lotse.own == 10));
                }
                break;
            }
        }
        self.enter(here);
    }

    pub(super) fn answer(&mut self, n: usize, yes: bool) {
        if n >= self.lotse.wishes.len() {
            return;
        }
        let wish = self.lotse.wishes.remove(n);
        if yes {
            let here = self.here;
            self.enter(wish.isle);
            if self.carry_out(wish.task, wish.what) {
                self.lotse.deeds += 1;
            }
            self.enter(here);
        }
    }

    /// Machines that LOTSE stops remember who did it.
    fn carry_out(&mut self, task: u8, what: Command) -> bool {
        if let Command::Switch { building } = what {
            let done = self.run(what).is_ok();
            if let Some(b) = self.building_mut(building) {
                b.paused = if b.on { 0 } else { task + 1 };
            }
            return done;
        }
        self.run(what).is_ok()
    }

    fn follow_rules(&mut self) {
        for r in self.rules.clone() {
            if self.carded(r.kind) {
                continue;
            }
            let n = self.stock[r.good as usize];
            let holds = if r.above { n > i32::from(r.level) } else { n < i32::from(r.level) };
            let on = r.on == holds;
            let list: Vec<u16> = self.all().filter(|(_, b)| b.kind == r.kind && b.on != on).map(|(n, _)| n).collect();
            for building in list {
                let _ = self.run(Command::Switch { building });
                if let Some(b) = self.building_mut(building) {
                    b.paused = if on { 0 } else { 9 };
                }
            }
        }
    }

    fn wish(&self, task: usize) -> Option<Command> {
        match task {
            0 => self.wish_stores(),
            1 => self.wish_energy(),
            2 => self.wish_trade(),
            3 => self.all().find(|(n, _)| self.can_upgrade(*n).is_ok() && self.lifts(*n)).map(|(building, _)| Command::Upgrade { building }),
            4 => self.wish_lines(),
            _ => self.wish_research(),
        }
    }

    /// Whether the depot has twice what it costs to lift this house.
    fn lifts(&self, n: u16) -> bool {
        self.building(n).and_then(|b| super::people::upgrade(b.level)).is_some_and(|(crowns, goods, _)| self.crowns >= 2 * crowns && goods.iter().all(|t| self.stock[t.0 as usize] >= 2 * i32::from(t.1)))
    }

    fn wish_stores(&self) -> Option<Command> {
        let room = self.room();
        self.all().find_map(|(building, b)| {
            let gives = b.kind.spec().recipe.as_ref().filter(|r| !r.gives.is_empty())?.gives;
            let full = b.on && gives.iter().enumerate().all(|(i, t)| self.stock[t.0 as usize] >= room && b.done[i] >= holds(b.kind, t.0));
            let low = !b.on && b.paused == 1 && gives.iter().any(|t| self.stock[t.0 as usize] < room / 2);
            ((full || low) && !self.carded(b.kind)).then_some(Command::Switch { building })
        })
    }

    fn wish_energy(&self) -> Option<Command> {
        for net in &self.nets {
            let uses = |b: &super::world::Building| self.demand(b, net.power);
            let all = || net.members.iter().filter_map(|n| Some((*n, self.building(*n).filter(|b| !self.carded(b.kind))?)));
            if net.demand > 0 && net.share < 800 {
                // Whoever makes what there is most of, waits.
                let most = |b: &super::world::Building| b.kind.spec().recipe.as_ref().map_or(0, |r| r.gives.iter().map(|t| self.stock[t.0 as usize]).max().unwrap_or(0));
                let found = all().filter(|(_, b)| b.on && uses(b) > 0 && b.kind.spec().recipe.is_some()).max_by_key(|(n, b)| (most(b), uses(b), *n));
                if let Some((building, _)) = found {
                    return Some(Command::Switch { building });
                }
            }
            let spare = net.supply - net.demand;
            if let Some((building, _)) = all().find(|(_, b)| !b.on && b.paused == 2 && spare >= uses(b) * 5 / 4) {
                return Some(Command::Switch { building });
            }
        }
        None
    }

    fn wish_trade(&self) -> Option<Command> {
        if self.count(Kind::Dock) == 0 || self.site == super::sites::Site::Orbit {
            return None;
        }
        let room = self.room();
        goods::ALL.into_iter().filter(|g| *g != Good::Spoil).find_map(|good| {
            let (n, o) = (self.stock[good as usize], self.orders[good as usize]);
            let need = NEEDS.iter().position(|k| k.0 == good).map_or(0, |k| self.kept[k]);
            let wanted = if n * 10 > room * 9 { Deal::Sell } else if n < need { Deal::Buy } else { return None };
            let level = if wanted == Deal::Sell { room / 2 } else { (need * 4).max(20) } as u16;
            let gain = wanted == Deal::Sell || self.crowns > 500;
            (o.deal != wanted && gain).then_some(Command::Trade { good, order: Order { deal: wanted, level } })
        })
    }

    fn wish_lines(&self) -> Option<Command> {
        for n in 0..self.ships.len().min(MOST) as u16 {
            let Some(s) = self.ship(n).filter(|s| s.class.carries()) else { continue };
            let Some(end) = s.ends.iter().position(|e| *e == self.here) else { continue };
            let there = s.ends[1 - end];
            let theirs = self.stock_of(there);
            for good in goods::ALL {
                let g = good as usize;
                let uses = |b: &super::world::Building| b.kind.spec().recipe.as_ref().is_some_and(|r| r.takes.iter().any(|t| t.0 == good));
                let eats = NEEDS.iter().position(|k| k.0 == good).is_some_and(|k| self.buildings_of(there).any(|b| b.kind == Kind::House && super::people::needs(b.level).len() > k));
                let wanted = eats || self.buildings_of(there).any(uses);
                if wanted && theirs[g] < 20 && self.stock[g] > 60 && s.cargo[g] != end as u8 + 1 {
                    return Some(Command::Cargo { ship: n, good, way: end as u8 + 1 });
                }
                // What is plenty over there need not be brought any more.
                if s.cargo[g] == end as u8 + 1 && (theirs[g] > 120 || self.stock[g] < 20) && theirs[g] > 60 {
                    return Some(Command::Cargo { ship: n, good, way: 0 });
                }
            }
        }
        None
    }

    fn wish_research(&self) -> Option<Command> {
        if self.studying.is_some() || self.count(Kind::Lab) == 0 {
            return None;
        }
        (0..TOPICS.len() as u8)
            .filter_map(topic)
            .filter(|t| {
                let e = &TOPICS[*t as usize];
                !self.knows(*t) && e.after.is_none_or(|a| self.knows(a)) && self.crowns >= e.crowns * 5 / 4 && e.goods.iter().all(|g| self.stock[g.0 as usize] >= i32::from(g.1))
            })
            .min_by_key(|t| TOPICS[*t as usize].crowns)
            .map(Command::Study)
    }
}
