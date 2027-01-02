//! People of the villages: where they live, how their day goes, what they
//! mend and what they ask players for.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use super::mind::{go, nearest, Others};
use super::{Creature, Deed, Life, Person, Species, Wish};
use crate::block;
use super::homes::Room;
use crate::land::{self, dice, Region};
use super::market::{Markets, Trade, ANGRY};
pub use super::market::Favour;
use crate::math::*;
use crate::physics::Cell;
use crate::world::{Chunk, World};

/// Players this close to a house see somebody living in it.
const AWAKE: f32 = 60.0;
/// Fewer missing blocks are taken for the wish of a player.
const DAMAGE: usize = 10;
/// Tries per cell before the village gives it up.
const TRIES: u8 = 3;
/// Seconds until somebody new moves into the house of a dead one.
const VACANT: f32 = 900.0;

pub const NAMES: [&str; 24] = [
    "Mara", "Jorin", "Elske", "Tomas", "Runa", "Veit", "Alma", "Kasper", "Ida", "Bjarne", "Lene", "Oskar", "Frida", "Matti", "Nele", "Arvid", "Wanda", "Emil",
    "Tilda", "Henrik", "Sunna", "Piet", "Greta", "Levin",
];

/// Houses players have built count from here.
const NEW: u8 = 100;

/// The second one of a family in the town at the ford counts from here.
const FAMILY: u8 = 50;

/// The village and the number of the house in it.
pub type Address = (Cell, u8);

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Home {
    pub address: Address,
    /// Free cell in front of the door, and one inside.
    pub step: Cell,
    pub bed: Cell,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Speech {
    /// Number of the speaker's name.
    pub name: u8,
    pub thanks: bool,
    pub favour: Favour,
    pub trade: Trade,
    /// Favours done so far.
    pub friend: u8,
    /// Does not deal after what was done to the houses.
    pub sulks: bool,
    /// Something another village lacks, and where that is.
    pub rumour: Option<(block::Id, [i32; 2])>,
}

/// What the villages know and remember.
#[derive(Default)]
pub struct Village {
    /// How many favours somebody has been done.
    pub done: BTreeMap<Address, u16>,
    /// Who asked whom, so nothing is handed over unasked.
    asked: Vec<(u32, Address, Favour)>,
    pub markets: Markets,
    /// How people talk about the player of the story, -10 to 10.
    pub fame: i8,
    /// A storm blows, everybody stays at home.
    pub indoors: bool,
    /// Homes that players have built for others.
    pub newcomers: Vec<Home>,
    /// Villages next to one along the railway.
    next: BTreeMap<Cell, Vec<Cell>>,
    /// Seconds until somebody complains again.
    calm: f32,
    /// Houses whose people died, and since when.
    vacant: BTreeMap<Address, f32>,
    /// Cells to fill again, the next one last.
    repairs: Vec<(Cell, block::Id)>,
    mending: bool,
    tries: BTreeMap<Cell, u8>,
    /// Chunks as they were once, only where something has changed.
    once: BTreeMap<(i32, i32), Chunk>,
}

/// People of the story live in the first village, one in each house. Their
/// numbers in `NAMES`: Mara, Jorin, Kasper, Runa. Levin comes from afar.
const CAST: [u8; 4] = [0, 1, 7, 4];
pub const LEVIN: u8 = 23;

/// The name of somebody in the land of the story. `house` counts the houses
/// of the first village, elsewhere it is `None`.
pub fn role(address: Address, house: Option<usize>) -> u8 {
    if let Some(who) = house.and_then(|i| CAST.get(i)) {
        return *who;
    }
    // Nobody else has these names.
    let from = name(address);
    (0..NAMES.len() as u8).map(|i| (from + i) % NAMES.len() as u8).find(|n| *n != LEVIN && !CAST.contains(n)).unwrap_or(from)
}

pub fn name(address: Address) -> u8 {
    let ([x, y, z], house) = address;
    // Neighbours never share a name.
    ((dice(y as u32, x, z, 41) as usize + house as usize * 5) % NAMES.len()) as u8
}

impl Life {
    /// The homes somebody has built in the village at `site`. People move in
    /// while players are near, and leave with the house.
    pub fn settle(&mut self, site: Cell, homes: &[Room]) {
        let new: Vec<Home> = homes.iter().zip(NEW..).map(|(r, n)| Home { address: (site, n), step: r.step, bed: r.floor }).collect();
        self.creatures.retain(|c| c.mind.home.is_none_or(|h| h.address.1 < NEW || new.contains(&h)));
        self.village.newcomers = new;
    }

    /// Somebody is spoken to. With `thanks` the goods change hands.
    pub fn talk(&mut self, id: u32, person: u32, has: impl Fn(block::Id) -> u16) -> Option<Speech> {
        let c = self.creatures.iter_mut().find(|c| c.id == id)?;
        let address = c.mind.home?.address;
        // Stay a moment and listen.
        c.mind.rest = 5.0;
        let called = c.master as u8;
        let done = self.village.done.get(&address).copied().unwrap_or(0);
        let (at, house) = address;
        let fame = self.village.fame;
        let market = self.village.markets.at(at, Region::Meadow);
        let (trade, sulks) = (market.trade_of(house), market.grudge > ANGRY);
        // What was offered holds until it is answered.
        let open = self.village.asked.iter().find(|a| (a.0, a.1) == (person, address)).map(|a| a.2);
        let favour = open.unwrap_or_else(|| market.offer_to(house, done, fame));
        let thanks = !sulks && open.is_some() && has(favour.want.0) >= favour.want.1;
        if thanks {
            market.swap(&favour);
        }
        // Only a second question in a row is an answer.
        self.village.asked.retain(|a| (a.0, a.1) != (person, address));
        if thanks {
            self.village.done.insert(address, done.saturating_add(1));
        } else if !sulks {
            self.village.asked.push((person, address, favour));
        }
        let rumour = self.village.rumour(at, house);
        Some(Speech { name: called, thanks, favour, trade, friend: (done + thanks as u16).min(255) as u8, sulks, rumour })
    }

    /// Somebody breaks a house of the village at `site`. Whoever sees it is
    /// angry. The name of one who says so comes back.
    pub fn wronged(&mut self, site: Cell, at: Cell) -> Option<u8> {
        let middle = crate::physics::centre(at);
        let witness = self.creatures.iter().find(|c| c.mind.home.is_some_and(|h| h.address.0 == site) && length(sub(c.pos, middle)) < 14.0)?;
        let name = witness.master as u8;
        let market = self.village.markets.at(site, Region::Meadow);
        market.grudge = (market.grudge + 0.12).min(1.0);
        (core::mem::replace(&mut self.village.calm, 12.0) <= 0.0).then_some(name)
    }

    /// People come out where players are, and look at what is broken.
    pub(super) fn tend_villages(&mut self, world: &World, people: &[Person], dt: f32) {
        self.village.markets.pass(dt);
        self.village.calm = (self.village.calm - dt).max(0.0);
        for age in self.village.vacant.values_mut() {
            *age += dt;
        }
        self.village.vacant.retain(|_, age| *age < VACANT);
        for p in people {
            self.tend_ford(world, p);
            let Some(site) = world.village(floor(p.pos[0]), floor(p.pos[2])) else { continue };
            self.village.trade_routes(world, &site);
            self.village.markets.at(site.pos, Region::Meadow).lit = world.lit(site.pos);
            let told = land::campaign(world.land);
            let first = told && world.lines.at_stop(site.pos) == Some(0);
            let old = land::houses(&site).map(|house| Home { address: (site.pos, house.number), step: house.step(), bed: house.bed() });
            let new = self.village.newcomers.iter().copied().filter(|h| h.address.0 == site.pos);
            let first = first.then_some(0);
            let homes: Vec<Home> = old.chain(new).collect();
            self.move_in(world, site.pos, &homes, p, |i, home| if told { role(home.address, first.map(|n| n + i)) } else { name(home.address) });
            self.village.survey(world, &site);
        }
    }

    /// Who lives in these houses is there when somebody comes near.
    fn move_in(&mut self, world: &World, site: Cell, homes: &[Home], p: &Person, name: impl Fn(usize, &Home) -> u8) {
        for (i, home) in homes.iter().enumerate() {
            let [x, y, z] = home.bed;
            let at = [x as f32 + 0.5, y as f32, z as f32 + 0.5];
            let lives = self.creatures.iter().any(|c| c.mind.home.is_some_and(|h| h.address == home.address));
            if lives || self.village.vacant.contains_key(&home.address) || length(sub(at, p.pos)) > AWAKE || !super::path::stands(world, home.bed, 2) {
                continue;
            }
            let trade = self.village.markets.at(site, Region::Meadow).trade_of(home.address.1);
            let c = self.add(Species::Villager, at);
            c.mind.home = Some(*home);
            c.master = name(i, home) as u32 | (trade as u32) << 8;
        }
    }

    /// The town at the ford has its own people. A family stays in its house
    /// through all ages.
    fn tend_ford(&mut self, world: &World, p: &Person) {
        let Some(town) = world.lines.ford.as_ref().filter(|t| t.lives(floor(p.pos[0]), floor(p.pos[2]))) else { return };
        let site = town.well();
        let homes: Vec<Home> = (0..land::ford::PLOTS.len()).filter_map(|n| town.doorway(n).map(|[step, bed]| Home { address: (site, n as u8), step, bed })).collect();
        // Most houses have room for two, side by side as seen from the door.
        let second = homes.iter().filter(|h| h.address.1 % 3 != 0).filter_map(|h| {
            let [x, y, z] = h.bed;
            let deep = (h.step[0] - x).abs() > (h.step[2] - z).abs();
            let beside = [1, -1].map(|d| if deep { [x, y, z + d] } else { [x + d, y, z] });
            let bed = beside.into_iter().find(|c| super::path::stands(world, *c, 2))?;
            Some(Home { address: (site, h.address.1 + FAMILY), step: h.step, bed })
        });
        let all: Vec<Home> = homes.iter().copied().chain(second).collect();
        self.move_in(world, site, &all, p, |_, home| name(home.address));
        // Hens run about between the wagons, and deer graze where nothing
        // rolls any more.
        let (species, most) = match town.era() {
            1 | 2 => (Species::Hen, 7),
            land::ford::LAST => (Species::Deer, 4),
            _ => return,
        };
        let close = |at: V3| length(sub(at, p.pos)) < AWAKE;
        let here = self.creatures.iter().filter(|c| c.species == species && close(c.pos)).count();
        if here >= most || self.wild_animals() >= super::ANIMALS {
            return;
        }
        let door = homes.iter().filter(|h| h.address.1 % 4 == 1).map(|h| h.step).filter(|c| super::path::stands(world, *c, 2)).map(crate::physics::centre);
        let free = |at: V3| !self.creatures.iter().any(|c| length(sub(c.pos, at)) < 3.0);
        let door = door.filter(|at| close(*at) && length(sub(*at, p.pos)) > 14.0).find(|at| free(*at));
        if let Some(at) = door {
            self.add(species, at);
        }
    }

    pub(super) fn mourn(&mut self, c: &Creature) {
        if let Some(home) = c.mind.home {
            self.village.vacant.insert(home.address, 0.0);
        }
    }
}

impl Village {
    /// The markets here and at both ends of the railway from here.
    fn trade_routes(&mut self, world: &World, site: &land::Site) {
        self.markets.at(site.pos, world.lines.region(site.pos));
        if !self.next.contains_key(&site.pos) {
            let all = world.lines.neighbours(site.pos);
            all.iter().for_each(|at| {
                self.markets.at(*at, world.lines.region(*at));
            });
            self.next.insert(site.pos, all);
        }
    }

    /// What people have heard from the next villages, half of them each.
    fn rumour(&self, at: Cell, house: u8) -> Option<(block::Id, [i32; 2])> {
        let all = self.next.get(&at).filter(|n| !n.is_empty())?;
        let there = all[house as usize % all.len()];
        self.markets.gap(at, there).map(|g| (g.0, [there[0], there[2]]))
    }

    /// Compare the village with what it was. A chunk is built once more for
    /// it, at most one each time.
    fn survey(&mut self, world: &World, site: &land::Site) {
        let [x, h, z] = site.pos;
        let range = (x - 26, 0, i32::MIN)..=(x + 26, i32::MAX, i32::MAX);
        let mut missing = Vec::new();
        let mut built = false;
        for (&(cx, cy, cz), &id) in world.modifications.range(range) {
            if block::is_solid(id) || (cz - z).abs() > 26 || !(h - 1..h + 16).contains(&cy) || world.is_solid(cx, cy, cz) {
                continue;
            }
            let key = (cx.div_euclid(16), cz.div_euclid(16));
            if !self.once.contains_key(&key) {
                if built {
                    return;
                }
                built = true;
                self.once.insert(key, world.untouched(key.0, key.1));
            }
            let was = self.once[&key].get(cx.rem_euclid(16) as usize, cy as usize, cz.rem_euclid(16) as usize);
            let house = matches!(was, block::WOOD_PLANKS | block::WOOD_LOG | block::BRICK | block::COBBLESTONE | block::STONE | block::CLAY | block::GLASS | block::TORCH);
            if house && self.tries.get(&[cx, cy, cz]).is_none_or(|t| *t < TRIES) {
                missing.push(([cx, cy, cz], was));
            }
        }
        if self.once.len() > 40 {
            self.once.clear();
        }
        self.mending = !missing.is_empty() && (self.mending || missing.len() >= DAMAGE);
        // From the ground up, the lowest is taken from the end.
        missing.sort_unstable_by_key(|&([x, y, z], _)| (core::cmp::Reverse(y), x, z));
        self.repairs = if self.mending { missing } else { Vec::new() };
    }

    /// The next cell somebody at `from` can fill.
    fn repair(&self, world: &World, from: V3) -> Option<(Cell, block::Id)> {
        let lowest = self.repairs.last()?.0[1];
        self.repairs
            .iter()
            .rev()
            .take_while(|(c, _)| c[1] <= lowest + 1)
            .filter(|(c, _)| crate::physics::SIDES.iter().any(|s| {
                let [x, y, z] = crate::physics::step(*c, *s);
                world.is_solid(x, y, z)
            }))
            .min_by(|a, b| {
                let far = |c: Cell| length(sub(crate::physics::centre(c), from)) + c[1] as f32 * 4.0;
                far(a.0).total_cmp(&far(b.0))
            })
            .copied()
    }
}

fn walk_home(c: &mut Creature, world: &World, home: Home, pace: f32, dt: f32) -> Wish {
    let far = |to: Cell| length([to[0] as f32 + 0.5 - c.pos[0], 0.0, to[2] as f32 + 0.5 - c.pos[2]]);
    if far(home.bed) < 0.8 {
        c.mind.way.clear();
        return Wish::default();
    }
    // First to the door, then in.
    let to = if far(home.bed) > 5.5 { home.step } else { home.bed };
    go(c, world, to, 0, pace, dt)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn dwell(c: &mut Creature, world: &World, people: &[Person], others: Others, village: &mut Village, dark: bool, random: &mut Random, deeds: &mut Vec<Deed>, dt: f32) -> Wish {
    if let Some(errand) = c.mind.errand {
        return super::errand::run(c, errand, world, people, deeds, dt);
    }
    let Some(home) = c.mind.home else {
        // A guest without a house looks at whoever comes.
        let near = nearest(people, c.pos, |_| true).filter(|n| n.1 < 6.0);
        return Wish { look: near.map(|(p, _)| sub(p.pos, c.pos)), ..Wish::default() };
    };
    if c.hurt > 8.0 {
        c.health = (c.health + dt).min(c.species.health());
    }
    let threat = others.iter().any(|(_, species, pos)| *species == Species::Husk && length(sub(*pos, c.pos)) < 12.0);
    if threat || c.hurt < 4.0 {
        return walk_home(c, world, home, 1.5, dt);
    }
    c.mind.rest -= dt;
    if village.indoors {
        return walk_home(c, world, home, 1.3, dt);
    }
    if let Some((who, far)) = nearest(people, c.pos, |_| true) {
        // Who has time or was spoken to looks up.
        if far < 5.0 && c.mind.rest > 0.0 {
            c.mind.way.clear();
            return Wish { look: Some(sub(who.pos, c.pos)), ..Wish::default() };
        }
    }
    if dark {
        return walk_home(c, world, home, 0.8, dt);
    }
    if let Some((at, id)) = village.repair(world, c.pos) {
        return mend(c, world, people, others, village, at, id, deeds, dt);
    }
    if c.mind.rest > 0.0 {
        c.mind.way.clear();
        // Two who meet have something to tell each other.
        let other = others.iter().filter(|o| o.0 != c.id && o.1 == Species::Villager).map(|o| sub(o.2, c.pos)).find(|way| length(*way) < 3.0);
        return Wish { look: other, ..Wish::default() };
    }
    // Where somebody stands already one stops beside them.
    let goal = crate::physics::centre(c.mind.goal);
    let full = |to: V3, room: f32| others.iter().any(|o| o.0 != c.id && o.1 == Species::Villager && length([o.2[0] - to[0], 0.0, o.2[2] - to[2]]) < room);
    if !c.mind.way.is_empty() && length([goal[0] - c.pos[0], 0.0, goal[2] - c.pos[2]]) < 2.4 && full(goal, 1.3) {
        c.mind.way.clear();
    }
    if c.mind.way.is_empty() || c.mind.work <= 0.0 {
        if c.mind.work > 0.0 {
            // Arrived.
            c.mind.work = 0.0;
            c.mind.rest = 3.0 + random.unit() * 8.0;
            return Wish::default();
        }
        c.mind.work = 30.0;
        let [x, y, z] = home.address.0;
        let mut place = || match random.next() % 5 {
            0 => home.step,
            // At the well.
            1 | 2 => [x + 3 - (random.next() % 7) as i32, y + 1, z + if random.next() % 2 == 0 { 3 } else { -3 }],
            // Along the ways.
            _ => {
                let far = random.around(21.0) as i32;
                if random.next() % 2 == 0 { [x + far, y + 1, z + 1] } else { [x + 1, y + 1, z + far] }
            }
        };
        let first = place();
        let to = (0..3).map(|_| place()).find(|to| !full(crate::physics::centre(*to), 1.8)).unwrap_or(first);
        return go(c, world, to, 1, 0.45, dt);
    }
    let goal = c.mind.goal;
    go(c, world, goal, 1, 0.45, dt)
}

#[allow(clippy::too_many_arguments)]
fn mend(c: &mut Creature, world: &World, people: &[Person], others: Others, village: &mut Village, at: Cell, id: block::Id, deeds: &mut Vec<Deed>, dt: f32) -> Wish {
    let middle = crate::physics::centre(at);
    let to = sub(middle, c.pos);
    if length(to) > 6.5 {
        return go(c, world, [at[0], c.mind.home.map_or(at[1], |h| h.address.0[1] + 1), at[2]], 3, 0.9, dt);
    }
    c.mind.way.clear();
    let in_the_way = |pos: V3, wide: f32| {
        let gap = sub(middle, pos);
        gap[0].abs() < wide && gap[2].abs() < wide && (-0.6..2.4).contains(&gap[1])
    };
    if in_the_way(c.pos, 0.9) {
        // One step back.
        let away = normalize([c.pos[0] - middle[0] + 0.01, 0.0, c.pos[2] - middle[2]]);
        return Wish { go: away, jump: false, look: Some(to) };
    }
    if c.mind.strike <= 0.0 {
        c.mind.strike = 0.9;
        let taken = people.iter().any(|p| in_the_way(p.pos, 0.85)) || others.iter().any(|o| in_the_way(o.2, 0.85));
        *village.tries.entry(at).or_insert(0) += 1;
        village.repairs.retain(|r| r.0 != at);
        if !taken && world.can_place(at[0], at[1], at[2]) {
            deeds.push(Deed::Place(at, id));
        }
    }
    Wish { look: Some(to), ..Wish::default() }
}
