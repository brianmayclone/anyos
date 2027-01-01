//! What creatures want. Every kind has its own day.

use alloc::vec::Vec;

use super::farm::{self, Tie};
use super::learn::skill::Skill;
use super::learn::{places, tactics::Tactic, Apprentice, Lore, Word};
use super::path;
use super::{Creature, Deed, Order, Person, Species, Wish};
use crate::block;
use crate::math::*;
use crate::physics::Cell;
use crate::world::World;

#[derive(Clone, Default)]
pub struct Mind {
    pub age: f32,
    /// Cells still to go, the next one last.
    pub(super) way: Vec<Cell>,
    pub(super) goal: Cell,
    /// Seconds until the way may be looked for again.
    wait: f32,
    pub(super) rest: f32,
    pub(super) strike: f32,
    pub(super) work: f32,
    stuck: f32,
    last: V3,
    /// Where a helper builds, and how far it is.
    site: Option<(Cell, usize)>,
    /// What a helper copies, and what it digs for.
    pub(super) job: Option<super::copy::Job>,
    pub(super) target: Option<Cell>,
    /// Cells it could not reach.
    pub(super) vain: Vec<Cell>,
    pub(super) since: f32,
    pub(super) bring: bool,
    /// Places its ways lead around.
    shuns: Vec<Cell>,
    /// Where others stand in its way.
    pub(super) taken: Vec<Cell>,
    /// Cells below vehicles, found when it did not go on.
    pub(super) barred: Vec<Cell>,
    /// How a night walker attacks, whether it does so by now, and how often
    /// it has hit a player.
    pub tactic: Tactic,
    pub(super) close: bool,
    pub(super) met: bool,
    pub(super) hits: u16,
    /// A bale an animal goes to.
    food: Option<Cell>,
    /// What a wolf runs after, or whom a desert animal has warned.
    pub(super) prey: Option<u32>,
    /// Where somebody of a village lives.
    pub home: Option<super::village::Home>,
    /// What somebody of the story has come for.
    pub errand: Option<super::errand::Errand>,
    /// Angry spiders, which a helper fights.
    pub(super) threats: Vec<u32>,
    /// A door or gate a helper has to shut again.
    pub(super) opened: Option<Cell>,
    /// What a night walker shies away from.
    pub(super) dread: super::dread::Dread,
}

impl Mind {
    /// Stay where one is for so many seconds.
    pub fn listen(&mut self, seconds: f32) {
        self.rest = seconds;
    }

    pub(super) fn is_stuck(&self) -> bool {
        self.stuck > 0.5
    }

    /// On a way that goes on without a step up from `height`.
    pub(super) fn walks_level(&self, height: f32) -> bool {
        self.way.last().is_some_and(|next| self.stuck < 0.6 || next[1] as f32 <= height + 0.3)
    }

    #[allow(dead_code)] // Tests ask it.
    pub fn rests(&self) -> bool {
        self.rest > 0.0
    }

    pub(super) fn tick(&mut self, dt: f32) {
        self.wait -= dt;
        self.strike -= dt;
        self.work -= dt;
    }
}

pub(super) type Others<'a> = &'a [(u32, Species, V3)];

#[allow(clippy::too_many_arguments)]
pub fn think(
    c: &mut Creature,
    world: &World,
    people: &[Person],
    others: Others,
    village: &mut super::village::Village,
    lore: &mut Lore,
    litter: &[(block::Id, V3)],
    dark: bool,
    random: &mut Random,
    deeds: &mut Vec<Deed>,
    fights: &mut Vec<(u32, f32, V3)>,
    dt: f32,
) -> Wish {
    c.mind.tick(dt);
    match c.species {
        Species::Woolly | Species::Hopper | Species::Hen | Species::Shaggy => graze(c, world, people, others, dark, random, deeds, dt),
        Species::Deer | Species::Boar => graze(c, world, people, others, dark, random, deeds, dt),
        Species::Wolf => super::wolf::prowl(c, world, people, others, litter, dark, random, deeds, fights, dt),
        Species::Snake | Species::Scorpion => super::desert::roam(c, world, people, dark, random, deeds, dt),
        Species::Husk => {
            let wish = hunt(c, world, people, others, lore.nights, random, deeds, fights, dt);
            super::dread::hold(c, world, wish)
        }
        // They have rules of their own.
        Species::Spider | Species::Bat | Species::Olm | Species::Blindfish => Wish::default(),
        Species::Villager => super::village::dwell(c, world, people, others, village, dark, random, deeds, dt),
        Species::Helper => help(c, world, people, others, lore, litter, random, deeds, fights, dt),
    }
}

pub(super) fn nearest(people: &[Person], pos: V3, only: impl Fn(&Person) -> bool) -> Option<(Person, f32)> {
    people
        .iter()
        .filter(|p| only(p))
        .map(|p| (*p, length(sub(p.pos, pos))))
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// Walk towards a cell, along a way that is looked for now and then.
pub(super) fn go(c: &mut Creature, world: &World, to: Cell, close: i32, pace: f32, dt: f32) -> Wish {
    let here = crate::relief::standing(world, c.pos);
    let moved = (0..3).any(|i| (c.mind.goal[i] - to[i]).abs() > 1);
    let step = sub(c.pos, c.mind.last);
    c.mind.stuck = if length([step[0], 0.0, step[2]]) > 0.25 * dt { 0.0 } else { c.mind.stuck + dt };
    c.mind.last = c.pos;
    if c.mind.wait <= 0.0 && (moved || c.mind.way.is_empty() || c.mind.stuck > 1.0) {
        let tall = floor(c.size().1) + 1;
        c.mind.way = path::find_with(world, here, to, close, tall, &|at| {
            let taken = c.mind.taken.iter().any(|t| (t[0], t[2]) == (at[0], at[2]) && (t[1] - at[1]).abs() < 2);
            let barred = c.mind.barred.iter().any(|b| (b[0], b[2]) == (at[0], at[2]) && (b[1] - at[1]).abs() < 2);
            let dread = c.species == Species::Husk && c.mind.dread.shuns(world, at);
            places::price(&c.mind.shuns, at) + c.narrow(world, at) + if taken { 80 } else { 0 } + if barred { 2000 } else { 0 } + if dread { 2000 } else { 0 }
        }, super::latch::has_hands(c.species));
        c.mind.way.reverse();
        c.mind.goal = to;
        c.mind.stuck = 0.0;
        // Spread the work, a crowd must not think at the same time.
        c.mind.wait = 0.6 + (c.id % 7) as f32 * 0.09;
    }
    while let Some(&next) = c.mind.way.last() {
        let gap = [next[0] as f32 + 0.5 - c.pos[0], 0.0, next[2] as f32 + 0.5 - c.pos[2]];
        let far = length(gap);
        // Who walked around somebody does not turn back for a mark.
        let passed = far < 0.8 && c.mind.way.len() > 1 && {
            let after = c.mind.way[c.mind.way.len() - 2];
            after[1] == next[1] && (after[0] - next[0]) as f32 * gap[0] + (after[2] - next[2]) as f32 * gap[2] < 0.0
        };
        if (far < 0.35 || passed) && (c.pos[1] - next[1] as f32).abs() < 1.2 {
            c.mind.way.pop();
            continue;
        }
        // Up a slope they walk.
        let ledge = next[1] as f32 > c.pos[1] + 0.5 && far < 1.3 && crate::relief::slope(world, next).is_none();
        return Wish { go: scale(gap, pace / far.max(0.01)), jump: ledge, look: None };
    }
    Wish::default()
}

/// Level way to a place at the pace of somebody who is led, without a search.
fn straight(c: &Creature, to: V3, pace: f32) -> Wish {
    let gap = sub(to, c.pos);
    let far = sqrt(gap[0] * gap[0] + gap[2] * gap[2]).max(0.01);
    Wish { go: scale([gap[0], 0.0, gap[2]], pace / far), ..Wish::default() }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn graze(c: &mut Creature, world: &World, people: &[Person], others: Others, dark: bool, random: &mut Random, deeds: &mut Vec<Deed>, dt: f32) -> Wish {
    c.farm.lying = false;
    // On a rope they follow whoever holds it.
    if let Tie::Hand(id) = c.farm.tie {
        if let Some(p) = people.iter().find(|p| p.id == id) {
            let far = length(sub(p.pos, c.pos));
            c.mind.way.clear();
            return if far > 2.6 { straight(c, p.pos, (0.5 + (far - 2.6) * 0.6).min(1.9)) } else { Wish::default() };
        }
    }
    if c.hurt > 5.0 {
        // Hay in a hand is worth a walk.
        let feeder = nearest(people, c.pos, |p| p.hand == block::HAY).filter(|(_, far)| *far < 10.0 && c.farm.full < farm::MEAL * 0.8);
        if let Some((who, far)) = feeder {
            if far < 2.0 {
                c.mind.way.clear();
                return Wish { look: Some(sub(who.pos, c.pos)), ..Wish::default() };
            }
            return go(c, world, cell(add(who.pos, [0.0, 0.2, 0.0])), 1, 0.9, dt);
        }
        if c.farm.fond > 0.0 {
            let mate = others.iter().find(|o| o.0 == c.farm.mate).map(|o| (o.2, length(sub(o.2, c.pos))));
            if let Some((pos, _)) = mate.filter(|(_, far)| *far > 1.6) {
                return go(c, world, cell(add(pos, [0.0, 0.2, 0.0])), 1, 0.7, dt);
            }
        }
        if c.farm.young > farm::YOUNG * 0.25 && c.farm.mother != 0 {
            let mother = others.iter().find(|o| o.0 == c.farm.mother).map(|o| (o.2, length(sub(o.2, c.pos))));
            if let Some((pos, far)) = mother.filter(|(_, far)| (3.2..40.0).contains(far)) {
                return go(c, world, cell(add(pos, [0.0, 0.2, 0.0])), 1, if far > 7.0 { 1.3 } else { 0.8 }, dt);
            }
        }
        if c.farm.kept && c.farm.full <= 0.0 && !dark {
            if c.mind.work <= 0.0 {
                c.mind.work = 3.0 + random.unit();
                c.mind.food = farm::bale(world, c.pos);
            }
            if let Some(at) = c.mind.food {
                if farm::beside(c.pos, at) {
                    c.mind.food = None;
                    c.mind.rest = 5.0;
                    c.mind.way.clear();
                    c.farm.full = farm::MEAL;
                    deeds.push(Deed::Nibble(at));
                    return Wish { look: Some(sub([at[0] as f32 + 0.5, c.pos[1], at[2] as f32 + 0.5], c.pos)), ..Wish::default() };
                }
                return go(c, world, at, 1, 0.8, dt);
            }
        }
    }
    if let Some(wolf) = super::wolf::threat(c, others) {
        let to = add(c.pos, scale(normalize([c.pos[0] - wolf[0], 0.0, c.pos[2] - wolf[2] + 0.001]), 7.0));
        let (x, z) = (floor(to[0]), floor(to[2]));
        let y = super::ground(world, x, z).unwrap_or(floor(c.pos[1]));
        return go(c, world, [x, y, z], 1, 1.6, dt);
    }
    let shy = matches!(c.species, Species::Hopper | Species::Hen) && !c.farm.kept;
    if let Some((who, far)) = nearest(people, c.pos, |_| true) {
        if c.hurt < 5.0 || shy && far < 4.5 {
            let away = sub(c.pos, who.pos);
            let to = add(c.pos, scale(normalize([away[0], 0.0, away[2]]), 7.0));
            let (x, z) = (floor(to[0]), floor(to[2]));
            let y = super::ground(world, x, z).unwrap_or(floor(c.pos[1]));
            return go(c, world, [x, y, z], 1, 1.6, dt);
        }
    }
    c.mind.rest -= dt;
    // At the end of its rope an animal gives in instead of pulling for ever.
    if matches!(c.farm.tie, Tie::Post(_)) && c.mind.is_stuck() {
        c.mind.stuck = 0.0;
        c.mind.rest = c.mind.rest.max(2.0 + random.unit() * 4.0);
    }
    // Animals sleep at night and stop often by day.
    if dark || c.mind.rest > 0.0 {
        c.mind.way.clear();
        c.farm.lying = dark && c.grounded && c.still > 4.0 + (c.id % 5) as f32;
        return Wish::default();
    }
    if c.mind.way.is_empty() {
        if random.next() % 3 != 0 {
            c.mind.rest = 1.0 + random.unit() * 5.0;
            return Wish::default();
        }
        let (from, wide) = match c.farm.tie {
            Tie::Post(at) => (farm::post(at), 2.6),
            _ if matches!(c.mind.errand, Some(super::errand::Errand::Flock(_))) => {
                let Some(super::errand::Errand::Flock(at)) = c.mind.errand else { return Wish::default() };
                ([at[0] as f32 + 0.5, at[1] as f32, at[2] as f32 + 0.5], 5.0)
            }
            _ => (c.pos, 9.0),
        };
        let (x, z) = (floor(from[0] + random.around(wide)), floor(from[2] + random.around(wide)));
        if let Some(y) = super::ground(world, x, z).filter(|y| (*y as f32 - c.pos[1]).abs() < 5.0) {
            return go(c, world, [x, y, z], 1, 0.5, dt);
        }
        return Wish::default();
    }
    let goal = c.mind.goal;
    go(c, world, goal, 1, 0.5, dt)
}

#[allow(clippy::too_many_arguments)]
fn hunt(c: &mut Creature, world: &World, people: &[Person], others: Others, nights: u16, random: &mut Random, deeds: &mut Vec<Deed>, fights: &mut Vec<(u32, f32, V3)>, dt: f32) -> Wish {
    if let Some(wish) = super::dread::flee(c, world, people, dt) {
        return wish;
    }
    if let Some(wish) = super::dread::leave(c, world, people, dt) {
        return wish;
    }
    let prey = nearest(people, c.pos, |p| p.mortal).filter(|(who, far)| super::dread::notices(c, world, who, *far, dt));
    // A helper in the way is attacked as well.
    let helper = others
        .iter()
        .filter(|(_, species, _)| matches!(species, Species::Helper | Species::Villager))
        .map(|&(id, _, pos)| (id, pos, length(sub(pos, c.pos))))
        .min_by(|a, b| a.2.total_cmp(&b.2));
    if let Some((id, pos, far)) = helper.filter(|(_, _, far)| *far < 1.7) {
        if c.mind.strike <= 0.0 {
            c.mind.strike = 1.2;
            fights.push((id, 6.0, c.pos));
        }
        if prey.is_none_or(|(_, other)| far < other) {
            return Wish { look: Some(sub(pos, c.pos)), ..Wish::default() };
        }
    }
    let Some((who, far)) = prey else {
        return graze(c, world, &[], others, false, random, deeds, dt);
    };
    let to = sub(who.pos, c.pos);
    c.mind.met |= far < 16.0;
    if far < 1.6 && super::dread::reaches(c, world, &who) {
        if c.mind.strike <= 0.0 {
            c.mind.strike = 1.6;
            c.mind.hits += 1;
            deeds.push(Deed::Strike { person: who.id, damage: super::dread::blow(nights), from: c.pos, by: c.species });
        }
        return Wish { look: Some(to), ..Wish::default() };
    }
    if let Some(wish) = super::dread::lurk(c, world, &who, far, dt) {
        return wish;
    }
    if let Some(wish) = super::prowl::approach(c, world, &who, others, dt) {
        return wish;
    }
    let goal = cell(add(who.pos, [0.0, 0.2, 0.0]));
    // The last steps go straight, a way of cells is too coarse for them.
    if far < 2.6 && to[1].abs() < 0.6 {
        return Wish { go: normalize([to[0], 0.0, to[2]]), jump: false, look: Some(to) };
    }
    go(c, world, goal, 0, 1.0, dt)
}

#[allow(clippy::too_many_arguments)]
fn help(c: &mut Creature, world: &World, people: &[Person], others: Others, lore: &mut Lore, litter: &[(block::Id, V3)], random: &mut Random, deeds: &mut Vec<Deed>, fights: &mut Vec<(u32, f32, V3)>, dt: f32) -> Wish {
    // Heal slowly in peace.
    if c.hurt > 8.0 {
        c.health = (c.health + dt).min(c.species.health());
    }
    let master = people.iter().find(|p| p.id == c.master).copied();
    let known: &mut Apprentice = lore.of(c.master);
    known.fears.fade(dt);
    if c.mind.shuns.len() != known.fears.list.len() {
        c.mind.shuns = known.fears.cells();
    }
    let watch = if c.order == Order::Guard { 14.0 } else { 6.0 };
    let foe = others
        .iter()
        .filter(|(id, species, _)| *species == Species::Husk || c.mind.threats.contains(id))
        .map(|&(id, _, pos)| (id, pos, length(sub(pos, c.pos))))
        .filter(|(_, _, far)| *far < watch)
        .min_by(|a, b| a.2.total_cmp(&b.2));
    if let Some((id, pos, far)) = foe {
        if far < 1.9 {
            if c.mind.strike <= 0.0 {
                c.mind.strike = 0.8;
                fights.push((id, 11.0 * known.skills.pace(Skill::Fighting), c.pos));
                if let Some(level) = known.skills.practise(Skill::Fighting) {
                    deeds.push(Deed::Say(c.master, Word::Better(Skill::Fighting, level)));
                }
            }
            return Wish { look: Some(sub(pos, c.pos)), ..Wish::default() };
        }
        return go(c, world, cell(pos), 1, 1.0, dt);
    }
    match (c.order, master) {
        (Order::Stay, _) => {
            c.mind.way.clear();
            Wish::default()
        }
        (Order::Gather, Some(who)) => super::collect::gather(c, world, who, litter, known, deeds, dt),
        (Order::Copy, Some(who)) => super::copy::copy(c, world, who, people, others, known, deeds, dt),
        (Order::Build, Some(who)) => build(c, world, who, deeds, dt),
        (_, Some(who)) => {
            hand_over(c, who, deeds);
            follow(c, world, who, 3.0, dt)
        }
        (_, None) => graze(c, world, &[], others, false, random, deeds, dt),
    }
}

pub(super) fn follow(c: &mut Creature, world: &World, who: Person, close: f32, dt: f32) -> Wish {
    let to = sub(who.pos, c.pos);
    if length(to) < close {
        c.mind.way.clear();
        return Wish { look: Some(to), ..Wish::default() };
    }
    let pace = if length(to) > 9.0 { 1.25 } else { 0.9 };
    go(c, world, cell(add(who.pos, [0.0, 0.2, 0.0])), 1, pace, dt)
}

pub(super) fn hand_over(c: &mut Creature, who: Person, deeds: &mut Vec<Deed>) {
    if length(sub(who.pos, c.pos)) < 3.5 {
        if let Some((id, count)) = c.load.take() {
            deeds.push(Deed::Give { person: who.id, id, count });
        }
    }
}

/// A hut: walls with a door and a window, a flat roof and a light inside.
pub fn plan() -> Vec<(Cell, block::Id)> {
    let mut out = Vec::new();
    for y in 0..3 {
        for x in 0..5 {
            for z in 0..5 {
                let wall = x == 0 || z == 0 || x == 4 || z == 4;
                let door = z == 4 && x == 2 && y < 2;
                if !wall || door {
                    continue;
                }
                let corner = (x == 0 || x == 4) && (z == 0 || z == 4);
                let window = y == 1 && (x == 2 || z == 2);
                let id = if corner { block::WOOD_LOG } else if window { block::GLASS } else { block::WOOD_PLANKS };
                out.push(([x, y, z], id));
            }
        }
    }
    // From the walls inwards, so every block has something to hold on to.
    for ring in 0..3 {
        for x in 0..5i32 {
            for z in 0..5i32 {
                if x.min(z).min(4 - x).min(4 - z) == ring {
                    out.push(([x, 3, z], block::WOOD_PLANKS));
                }
            }
        }
    }
    out.push(([1, 0, 1], block::TORCH));
    out
}

fn build(c: &mut Creature, world: &World, who: Person, deeds: &mut Vec<Deed>, dt: f32) -> Wish {
    let plan = plan();
    let (site, mut done) = match c.mind.site {
        Some(site) => site,
        None => {
            // In front of the master, on the height of the ground there.
            let spot = add(who.pos, scale(normalize([who.ahead[0], 0.0, who.ahead[2]]), 6.0));
            let (x, z) = (floor(spot[0]) - 2, floor(spot[2]) - 2);
            let high = (0..5).flat_map(|dx| (0..5).map(move |dz| (x + dx, z + dz)))
                .filter_map(|(x, z)| super::ground(world, x, z))
                .max();
            let Some(y) = high else {
                c.order = Order::Follow;
                return Wish::default();
            };
            c.mind.site = Some(([x, y, z], 0));
            ([x, y, z], 0)
        }
    };
    let place = |n: usize| {
        let ([x, y, z], id) = plan[n];
        ([site[0] + x, site[1] + y, site[2] + z], id)
    };
    while done < plan.len() {
        let ([x, y, z], id) = place(done);
        if world.get_block(x, y, z) != id && world.can_place(x, y, z) {
            break;
        }
        done += 1;
    }
    c.mind.site = Some((site, done));
    if done == plan.len() {
        c.mind.site = None;
        c.order = Order::Follow;
        return Wish::default();
    }
    // Walk around outside, never stand where a wall is to come.
    let middle = [site[0] as f32 + 2.5, site[1] as f32, site[2] as f32 + 2.5];
    let ([x, y, z], id) = place(done);
    let to = sub([x as f32 + 0.5, y as f32, z as f32 + 0.5], c.pos);
    let inside = (c.pos[0] - middle[0]).abs() < 3.0 && (c.pos[2] - middle[2]).abs() < 3.0;
    if length(to) < 7.5 && !inside {
        c.mind.way.clear();
        if c.mind.work <= 0.0 {
            c.mind.work = 0.22;
            // Fill up below the first layer on a slope.
            let mut low = y;
            while plan[done].0[1] == 0 && low > site[1] - 6 && world.can_place(x, low - 1, z) {
                low -= 1;
            }
            let id = if low < y { block::COBBLESTONE } else { id };
            deeds.push(Deed::Place([x, low, z], id));
        }
        return Wish { look: Some(to), ..Wish::default() };
    }
    let out = normalize([x as f32 + 0.5 - middle[0] + 0.01, 0.0, z as f32 + 0.5 - middle[2]]);
    let stand = add(middle, scale(out, 5.0));
    let (sx, sz) = (floor(stand[0]), floor(stand[2]));
    let y = super::ground(world, sx, sz).unwrap_or(site[1]);
    go(c, world, [sx, y, sz], 1, 1.0, dt)
}
