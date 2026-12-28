//! Tarantulas: shy, but with a temper. They come at night, live in caves by
//! day as well, warn before they bite, and grow with every skin they shed.
//! Who strikes one makes it larger and angry. On a fishing line one can be
//! tamed.

use alloc::vec::Vec;

use super::dread::{self, indoors};
use super::farm::{Care, MEAL};
use super::mind::{follow, go, nearest, Others};
use super::{lit, Creature, Deed, Life, Order, Person, Species, Wish};
use crate::block;
use crate::math::*;
use crate::physics::Cell;
use crate::world::World;

/// How often one can grow, and how much with every skin.
pub const MOST: u8 = 3;
const GROWS: f32 = 0.35;
/// Health that comes with every new skin.
const TOUGHER: f32 = 14.0;
/// Seconds it lies on its back, and stays soft after that.
pub const MOLTS: f32 = 20.0;
pub const SOFT: f32 = 10.0;
/// Wild ones around everybody at once.
pub const CROWD: usize = 3;
/// Closer than this it warns, and then bites. Seconds it only warns.
const WARNS: f32 = 3.4;
const BITES: f32 = 1.5;
const PATIENCE: f32 = 0.9;
/// Whom an angry one sees, and whom it feels through walls.
const SEES: f32 = 18.0;
const FEELS: f32 = 8.0;
/// Seconds one that was struck cares for nothing else, not even for light.
const RAGES: f32 = 25.0;
/// A torch in a hand keeps the others so far away.
const HELD: f32 = 6.0;
/// Seconds of daylight until one has dug itself in, seen or not.
const DIGS_IN: f32 = 75.0;
/// Seconds an empty skin lies around, and bites until one falls to pieces.
const CRUMBLES: f32 = 300.0;
const TOUGH: u8 = 4;
/// What a tame one needs before it sheds its skin.
pub const MEALS: u8 = 3;
pub const NIGHTS: u8 = 2;
/// How fast a blow throws one back and up: some five blocks on level ground.
const THROWN: f32 = 10.5;
const LIFTED: f32 = 6.0;
/// Seconds after which it stops waiting for ground under its legs.
const FLIES: f32 = 3.0;
/// So many blocks below the surface begin the caves.
const DEEP: i32 = 3;

/// What is special about one of them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Nature {
    /// Skins it has shed, 0 to `MOST`.
    pub stage: u8,
    pub angry: bool,
    pub tame: bool,
    /// 1 has eaten chitin, 2 wears it since the last skin.
    pub plates: u8,
    /// Seconds left on its back, seconds it is still soft and pale.
    pub molt: f32,
    pub soft: f32,
    /// Front legs up as a warning.
    pub rears: bool,
    /// Seconds hearts rise from it.
    pub joy: f32,
    pub meals: u8,
    pub nights: u8,
    /// How far it lies on its back, for the picture.
    pub turned: f32,
    pub warned: f32,
    pub rage: f32,
    /// Seconds until it turns angry by itself, 0 for never.
    pub turns: f32,
    /// Seconds until the next skin in peace.
    pub until: f32,
    pub leaves: f32,
    pub dazed: f32,
    /// The skin of another it goes for, and bites into it.
    pub lure: Option<Cell>,
    pub bites: u8,
    /// There is room for all of it where it stands.
    pub broad: bool,
    /// The way a blow throws it, and for how long already. It sheds its skin
    /// where it lands.
    pub thrown: Option<(V3, f32)>,
    /// Where a line pulls it.
    pub hook: Option<V3>,
}

impl Nature {
    /// What others see of it, for the way to a guest.
    pub fn to_u16(&self) -> u16 {
        let bits = [self.angry, self.tame, self.molt > 0.0, self.soft > 0.0, self.rears, self.joy > 0.0];
        let flags = bits.iter().enumerate().map(|(i, b)| (*b as u16) << (i + 4)).sum::<u16>();
        self.stage as u16 | (self.plates as u16) << 2 | flags
    }

    pub fn from_u16(n: u16) -> Option<Self> {
        let has = |bit: u16| n >> bit & 1 == 1;
        let time = |bit: u16| has(bit) as u8 as f32;
        let plates = (n >> 2 & 3) as u8;
        (n < 1 << 10 && plates < 3).then(|| Self { stage: (n & 3) as u8, plates, angry: has(4), tame: has(5), molt: time(6), soft: time(7), rears: has(8), joy: time(9), ..Self::default() })
    }
}

/// One of them as the others see it.
#[derive(Clone, Copy)]
pub(super) struct Kin {
    pub id: u32,
    pub pos: V3,
    pub angry: bool,
    pub tame: bool,
}

/// Everything around one of them.
pub(super) struct Around<'a> {
    pub world: &'a World,
    pub people: &'a [Person],
    pub others: Others<'a>,
    pub kin: &'a [Kin],
    /// Skins that were shed here, which fool nobody.
    pub sheds: &'a [(Cell, f32)],
    pub dark: bool,
}

/// Whether a place is below the ground, where it is always night.
pub fn buried(world: &World, pos: V3) -> bool {
    let [x, y, z] = cell(add(pos, [0.0, 0.2, 0.0]));
    y + DEEP < world.natural(x, z) && world.top(x, z) > y + 1
}

/// The floor closest to a height, also in a cave.
fn floor_at(world: &World, x: i32, y: i32, z: i32) -> Option<i32> {
    let free = |y| !world.is_solid(x, y, z) && world.get_block(x, y, z) != block::WATER;
    [0, 1, -1, 2, -2, 3, -3, 4, -4].into_iter().map(|d| y + d).find(|&y| free(y) && free(y + 1) && world.is_solid(x, y - 1, z))
}

impl Creature {
    pub fn is_wild_spider(&self) -> bool {
        self.species == Species::Spider && !self.nature.tame && !self.is_down()
    }

    pub fn is_tame(&self) -> bool {
        self.species == Species::Spider && self.nature.tame
    }

    /// How much larger than its first skin it is.
    pub(super) fn bulk(&self) -> f32 {
        1.0 + GROWS * self.nature.stage as f32
    }

    /// Health it can have.
    pub fn whole(&self) -> f32 {
        self.species.health() + TOUGHER * self.nature.stage as f32
    }

    /// Out of the old skin, which stays behind.
    fn shed(&mut self, deeds: &mut Vec<Deed>) {
        let old = self.nature.stage;
        let n = &mut self.nature;
        n.stage = (old + 1).min(MOST);
        (n.molt, n.soft, n.meals, n.nights) = (0.0, SOFT, 0, 0);
        n.plates = if n.plates > 0 { 2 } else { 0 };
        self.health = (self.health + TOUGHER).min(self.whole());
        deeds.push(Deed::Shed(cell(add(self.pos, [0.0, 0.2, 0.0])), old));
    }

    fn enrage(&mut self) {
        let n = &mut self.nature;
        (n.angry, n.rage, n.turns, n.dazed, n.rears, n.molt) = (true, RAGES, 0.0, 0.0, false, 0.0);
        self.wary.flees = 0.0;
        self.mind.way.clear();
    }

    /// A night walker strikes back at a tame one that is close.
    pub(super) fn defy(&mut self, kin: &[Kin], fights: &mut Vec<(u32, f32, V3)>) {
        if self.species != Species::Husk || self.mind.strike > 0.0 {
            return;
        }
        if let Some(k) = kin.iter().find(|k| k.tame && length(sub(k.pos, self.pos)) < 1.7) {
            self.mind.strike = 1.2;
            fights.push((k.id, 6.0, self.pos));
        }
    }

    /// What a hand can do for a tame one.
    pub(super) fn comfort(&self, hand: block::Id) -> Option<Care> {
        if !self.is_tame() || self.is_down() {
            return None;
        }
        Some(match hand {
            block::MEAT | block::ROAST if self.farm.full > MEAL * 0.5 && self.health >= self.whole() => Care::NotHungry,
            block::MEAT | block::ROAST => Care::Meat(hand),
            block::CHITIN if self.nature.plates == 0 => Care::Plates,
            _ if self.order == Order::Stay => Care::Come,
            _ => Care::Wait,
        })
    }

    /// Do it, and say what is used up.
    pub(super) fn cared(&mut self, care: Care) -> Option<block::Id> {
        self.nature.joy = 3.0;
        match care {
            Care::Meat(id) => {
                if self.farm.full <= MEAL * 0.5 {
                    self.nature.meals = self.nature.meals.saturating_add(1);
                }
                (self.farm.full, self.health) = (MEAL, self.whole());
                Some(id)
            }
            Care::Plates => {
                self.nature.plates = 1;
                Some(block::CHITIN)
            }
            Care::Come | Care::Wait => {
                self.order = if care == Care::Come { Order::Follow } else { Order::Stay };
                None
            }
            _ => None,
        }
    }

    /// How hard it bites.
    fn bite(&self) -> f32 {
        let n = &self.nature;
        (7.0 + 5.0 * n.stage as f32) * if n.soft > 0.0 { 0.5 } else { 1.0 }
    }

    /// How far its fangs reach.
    fn reach(&self) -> f32 {
        BITES + 0.3 * self.nature.stage as f32
    }
}

/// Away from a place, over any ground.
fn retreat(c: &mut Creature, world: &World, from: V3, pace: f32, dt: f32) -> Wish {
    let away = normalize([c.pos[0] - from[0], 0.0, c.pos[2] - from[2] + 0.001]);
    let side = [-away[2], 0.0, away[0]];
    let y = floor(c.pos[1] + 0.2);
    let goal = [0.0, 0.8, -0.8, 2.0, -2.0].into_iter().find_map(|turn| {
        let to = add(c.pos, scale(normalize(add(away, scale(side, turn))), 7.0));
        let (x, z) = (floor(to[0]), floor(to[2]));
        floor_at(world, x, y, z).map(|y| [x, y, z])
    });
    goal.map_or(Wish::default(), |to| go(c, world, to, 1, pace, dt))
}

fn look_at(c: &mut Creature, pos: V3) -> Wish {
    c.mind.way.clear();
    Wish { look: Some(sub(pos, c.pos)), ..Wish::default() }
}

/// Go for something and say when it is in reach.
fn chase(c: &mut Creature, world: &World, pos: V3, pace: f32, dt: f32) -> (bool, Wish) {
    let to = sub(pos, c.pos);
    let far = length([to[0], 0.0, to[2]]);
    if far < c.reach() && to[1].abs() < 1.3 {
        return (true, look_at(c, pos));
    }
    // The last steps go straight, a way of cells is too coarse for them.
    if far < 2.6 && to[1].abs() < 0.6 {
        return (false, Wish { go: scale(normalize([to[0], 0.0, to[2]]), pace), jump: false, look: Some(to) });
    }
    (false, go(c, world, cell(add(pos, [0.0, 0.2, 0.0])), 1, pace, dt))
}

pub(super) fn prowl(c: &mut Creature, a: &Around, random: &mut Random, deeds: &mut Vec<Deed>, fights: &mut Vec<(u32, f32, V3)>, dt: f32) -> Wish {
    let n = &mut c.nature;
    n.soft = (n.soft - dt).max(0.0);
    n.joy = (n.joy - dt).max(0.0);
    n.rage = (n.rage - dt).max(0.0);
    n.dazed = (n.dazed - dt).max(0.0);
    c.wary.flees = (c.wary.flees - dt).max(0.0);
    (c.farm.lying, c.farm.alert) = (false, n.angry);
    if let Some((way, time)) = n.thrown {
        n.hook = None;
        if !c.grounded && time < FLIES {
            n.thrown = Some((way, time + dt));
            (c.vel[0], c.vel[2]) = (way[0] * THROWN, way[2] * THROWN);
        } else {
            n.thrown = None;
            (c.vel[0], c.vel[2]) = (0.0, 0.0);
            if c.nature.stage < MOST {
                c.shed(deeds);
            }
        }
        return Wish::default();
    }
    if let Some(pull) = n.hook.take() {
        (n.rears, n.molt) = (false, 0.0);
        c.mind.way.clear();
        return Wish { go: scale(pull, 1.0 / Species::Spider.speed()), ..Wish::default() };
    }
    if n.dazed > 0.0 {
        n.rears = false;
        return Wish::default();
    }
    let near = nearest(a.people, c.pos, |_| true);
    if n.molt > 0.0 {
        n.molt -= dt;
        n.rears = false;
        c.mind.way.clear();
        if !c.nature.tame && near.is_some_and(|n| n.1 < BITES) {
            c.enrage();
        } else if c.nature.molt <= 0.0 {
            c.shed(deeds);
        }
        return Wish::default();
    }
    if n.tame {
        return accompany(c, a, fights, dt);
    }
    // Daylight drives them into the ground, but not in a cave.
    if a.dark || buried(a.world, c.pos) {
        n.leaves = 0.0;
    } else {
        n.leaves += dt;
        n.rears = false;
        return near.map_or(Wish::default(), |(who, _)| retreat(c, a.world, who.pos, 1.1, dt));
    }
    if n.turns > 0.0 {
        n.turns -= dt;
        n.angry |= n.turns <= 0.0;
    }
    if !n.angry && n.stage < MOST {
        n.until -= dt;
        if n.until <= 0.0 && c.grounded && near.is_none_or(|n| n.1 > 7.0) {
            (c.nature.molt, c.nature.until) = (MOLTS, 240.0 + random.unit() * 240.0);
            c.mind.way.clear();
            return Wish::default();
        }
    }
    if c.nature.rage <= 0.0 {
        if let Some(from) = dread::glare(c, a.world, a.people, HELD, dt) {
            c.nature.rears = false;
            return retreat(c, a.world, from, 1.0, dt);
        }
    }
    let wish = if c.nature.angry { hunt(c, a, random, deeds, fights, dt) } else { stroll(c, a, random, deeds, fights, dt) };
    if c.nature.rage > 0.0 { wish } else { dread::hold(c, a.world, wish) }
}

/// Walk a bit, stop for long, warn who comes too close.
fn stroll(c: &mut Creature, a: &Around, random: &mut Random, deeds: &mut Vec<Deed>, fights: &mut Vec<(u32, f32, V3)>, dt: f32) -> Wish {
    if c.wary.flees > 0.0 {
        c.nature.rears = false;
        let from = c.wary.from;
        return retreat(c, a.world, from, 1.1, dt);
    }
    let near = nearest(a.people, c.pos, |_| true).filter(|n| n.1 < WARNS && dread::reaches(c, a.world, &n.0));
    c.nature.rears = near.is_some();
    c.nature.warned = if near.is_some() { c.nature.warned + dt } else { (c.nature.warned - dt).max(0.0) };
    if let Some((who, far)) = near {
        if far < BITES && who.mortal && c.nature.warned > PATIENCE && c.mind.strike <= 0.0 {
            c.mind.strike = 3.0;
            deeds.push(Deed::Strike { person: who.id, damage: c.bite(), from: c.pos, by: c.species });
            (c.wary.flees, c.wary.from, c.nature.warned) = (5.0, who.pos, 0.0);
        }
        return look_at(c, who.pos);
    }
    if c.farm.full <= 0.0 {
        let small = |s: Species| matches!(s, Species::Hopper | Species::Hen);
        let prey = a.others.iter().filter(|o| small(o.1)).map(|o| (o.0, o.2, length(sub(o.2, c.pos)))).filter(|p| p.2 < 10.0).min_by(|a, b| a.2.total_cmp(&b.2));
        if let Some((id, pos, _)) = prey.filter(|p| !lit(a.world, cell(add(p.1, [0.0, 0.5, 0.0])))) {
            let (there, wish) = chase(c, a.world, pos, 0.9, dt);
            if there && c.mind.strike <= 0.0 {
                (c.mind.strike, c.farm.full) = (2.0, 240.0);
                fights.push((id, c.bite(), c.pos));
            }
            return wish;
        }
    }
    wander(c, a.world, random, dt)
}

fn wander(c: &mut Creature, world: &World, random: &mut Random, dt: f32) -> Wish {
    c.mind.rest -= dt;
    if c.mind.rest > 0.0 {
        return Wish::default();
    }
    if c.mind.way.is_empty() {
        if random.next() % 2 == 0 {
            c.mind.rest = 2.0 + random.unit() * 5.0;
            return Wish::default();
        }
        let [x, y, z] = cell(add(c.pos, [random.around(8.0), 0.2, random.around(8.0)]));
        return floor_at(world, x, y, z).map_or(Wish::default(), |y| go(c, world, [x, y, z], 1, 0.35, dt));
    }
    let goal = c.mind.goal;
    go(c, world, goal, 1, 0.35, dt)
}

/// An angry one goes for the empty skin of another first, then for people.
fn hunt(c: &mut Creature, a: &Around, random: &mut Random, deeds: &mut Vec<Deed>, fights: &mut Vec<(u32, f32, V3)>, dt: f32) -> Wish {
    c.nature.rears = false;
    let pace = 1.15 + 0.12 * c.nature.stage as f32;
    if c.mind.work <= 0.0 {
        c.mind.work = 1.0 + (c.id % 5) as f32 * 0.07;
        c.nature.lure = lure(a.world, a.sheds, c.pos);
    }
    if let Some(at) = c.nature.lure.filter(|c| block::shed(a.world.get_block(c[0], c[1], c[2])).is_some()) {
        let (there, wish) = chase(c, a.world, add(crate::physics::centre(at), [0.0, -0.5, 0.0]), pace, dt);
        if there && c.mind.strike <= 0.0 {
            c.mind.strike = 1.1;
            c.nature.bites += 1;
            if c.nature.bites >= TOUGH {
                (c.nature.bites, c.nature.lure) = (0, None);
                deeds.push(Deed::Crumble(at));
            }
        }
        return wish;
    }
    let world = a.world;
    let prey = nearest(a.people, c.pos, |p| p.mortal).filter(|(who, far)| *far < FEELS || *far < SEES && dread::reaches(c, world, who));
    // Whoever protects somebody is attacked as well.
    let friends = a.kin.iter().filter(|k| k.tame).map(|k| (k.id, k.pos)).chain(a.others.iter().filter(|o| o.1 == Species::Helper).map(|o| (o.0, o.2)));
    let friend = friends.map(|(id, pos)| (id, pos, length(sub(pos, c.pos)))).filter(|f| f.2 < 5.0).min_by(|a, b| a.2.total_cmp(&b.2));
    if let Some((id, pos, _)) = friend.filter(|f| prey.is_none_or(|p| f.2 < p.1)) {
        let (there, wish) = chase(c, world, pos, pace, dt);
        if there && c.mind.strike <= 0.0 {
            c.mind.strike = 1.3;
            fights.push((id, c.bite(), c.pos));
        }
        return wish;
    }
    let Some((who, _)) = prey else { return wander(c, world, random, dt) };
    let (there, wish) = chase(c, world, who.pos, pace, dt);
    if there && c.mind.strike <= 0.0 && dread::reaches(c, world, &who) {
        c.mind.strike = 1.3;
        deeds.push(Deed::Strike { person: who.id, damage: c.bite(), from: c.pos, by: c.species });
    }
    wish
}

/// The closest skin somebody has put there.
fn lure(world: &World, sheds: &[(Cell, f32)], pos: V3) -> Option<Cell> {
    let [x, y, z] = cell(add(pos, [0.0, 0.2, 0.0]));
    let far = |c: &Cell| (c[0] - x).pow(2) + (c[1] - y).pow(2) + (c[2] - z).pow(2);
    (-10..=10)
        .flat_map(|dx| (-10..=10).flat_map(move |dz| (-2..=2).map(move |dy| [x + dx, y + dy, z + dz])))
        .filter(|c| block::shed(world.get_block(c[0], c[1], c[2])).is_some() && !sheds.iter().any(|s| s.0 == *c))
        .min_by_key(far)
}

/// A tame one stays with its friend and fights for them.
fn accompany(c: &mut Creature, a: &Around, fights: &mut Vec<(u32, f32, V3)>, dt: f32) -> Wish {
    c.nature.rears = false;
    let master = a.people.iter().find(|p| p.id == c.master).copied();
    let stays = c.order == Order::Stay;
    if c.nature.meals >= MEALS && c.nature.nights >= NIGHTS && c.nature.stage < MOST && c.grounded && master.is_some_and(|p| length(sub(p.pos, c.pos)) < 12.0) {
        c.nature.molt = MOLTS;
        c.mind.way.clear();
        return Wish::default();
    }
    let watch = if stays { 4.0 } else { 9.0 };
    let foes = a.kin.iter().filter(|k| k.angry && !k.tame).map(|k| (k.id, k.pos)).chain(a.others.iter().filter(|o| o.1 == Species::Husk).map(|o| (o.0, o.2)));
    let foe = foes.map(|(id, pos)| (id, pos, length(sub(pos, c.pos)))).filter(|f| f.2 < watch).min_by(|a, b| a.2.total_cmp(&b.2));
    // It does not run off after somebody.
    if let Some((id, pos, _)) = foe.filter(|f| stays || master.is_none_or(|p| length(sub(f.1, p.pos)) < 13.0)) {
        let (there, wish) = chase(c, a.world, pos, 1.3, dt);
        if there && c.mind.strike <= 0.0 {
            c.mind.strike = 0.9;
            fights.push((id, c.bite() + 2.0, c.pos));
        }
        return wish;
    }
    match master.filter(|_| !stays) {
        Some(who) if length(sub(who.pos, c.pos)) > 8.0 => go(c, a.world, cell(add(who.pos, [0.0, 0.2, 0.0])), 1, 2.0, dt),
        Some(who) => follow(c, a.world, who, 2.4, dt),
        None => {
            c.mind.way.clear();
            Wish::default()
        }
    }
}

impl Life {
    /// Somebody strikes a creature with the hand. A spider is thrown back, and
    /// where it lands it bursts out of its skin, larger than before.
    pub fn slap(&mut self, id: u32, damage: f32, from: V3, deeds: &mut Vec<Deed>) {
        let soft = self.creatures.iter().any(|c| c.id == id && c.is_wild_spider() && c.nature.soft > 0.0);
        self.hit(id, damage * if soft { 2.0 } else { 1.0 }, from, deeds);
        if let Some(c) = self.creatures.iter_mut().find(|c| c.id == id && c.is_wild_spider()) {
            c.enrage();
            let level = [c.pos[0] - from[0], 0.0, c.pos[2] - from[2]];
            let way = if length(level) > 0.01 { normalize(level) } else { scale(c.ahead, -1.0) };
            c.nature.thrown = Some((way, 0.0));
            c.vel = [way[0] * THROWN, LIFTED, way[2] * THROWN];
            c.grounded = false;
        }
    }

    /// Those a line can catch.
    pub fn quarries(&self) -> impl Iterator<Item = &Creature> {
        self.creatures.iter().filter(|c| c.is_wild_spider() && c.nature.molt <= 0.0)
    }

    /// A line pulls one this way.
    pub fn pull(&mut self, id: u32, way: V3) {
        if let Some(c) = self.creatures.iter_mut().find(|c| c.id == id && c.is_wild_spider()) {
            c.nature.hook = Some(way);
        }
    }

    /// Somebody has drawn one to them: a small one becomes a friend, a large
    /// one loses silk and size.
    pub fn landed(&mut self, id: u32, who: u32, deeds: &mut Vec<Deed>) {
        let Some(c) = self.creatures.iter_mut().find(|c| c.id == id && c.is_wild_spider()) else { return };
        if c.nature.stage > 0 {
            c.nature.stage -= 1;
            (c.nature.rage, c.nature.dazed) = (0.0, 6.0);
            c.health = c.health.min(c.whole());
            deeds.push(Deed::Drop(block::ROPE, add(c.pos, [0.0, 0.5, 0.0])));
            return;
        }
        c.nature = Nature { tame: true, joy: 5.0, plates: c.nature.plates, ..Nature::default() };
        (c.master, c.order, c.farm.kept, c.health) = (who, Order::Follow, true, c.whole());
        c.mind.way.clear();
    }

    /// The line has torn, and one is furious.
    pub fn tore(&mut self, id: u32, deeds: &mut Vec<Deed>) {
        if let Some(c) = self.creatures.iter_mut().find(|c| c.id == id && c.is_wild_spider()) {
            c.enrage();
            if c.nature.stage < MOST {
                c.shed(deeds);
            }
        }
    }

    /// Skins on the ground fall to dust after a while.
    pub(super) fn wither(&mut self, world: &World, deeds: &mut Vec<Deed>, dt: f32) {
        self.sheds.retain_mut(|(c, age)| {
            *age += dt;
            if *age > CRUMBLES {
                deeds.push(Deed::Crumble(*c));
            }
            *age <= CRUMBLES && block::shed(world.get_block(c[0], c[1], c[2])).is_some()
        });
    }

    /// They come at night, and at any hour to who is in a cave.
    pub(super) fn breed(&mut self, world: &World, people: &[Person], dark: bool) {
        if people.is_empty() || self.creatures.iter().filter(|c| c.is_wild_spider()).count() >= CROWD {
            return;
        }
        let deep = people.iter().find(|p| buried(world, p.pos)).copied();
        let who = match deep {
            Some(who) if self.random.next() % 10 == 0 => who,
            None if dark && !self.winter && self.random.next() % 8 == 0 => people[self.random.next() as usize % people.len()],
            _ => return,
        };
        let place = if deep.is_some() { (0..8).find_map(|_| self.hole(world, who.pos)) } else { self.lair(world, who.pos) };
        let Some([x, y, z]) = place else { return };
        let share = (5 + self.lore.nights as u32 * 5).min(25) + if deep.is_some() { 10 } else { 0 };
        let turns = if self.random.next() % 100 < share { 10.0 + self.random.unit() * 50.0 } else { 0.0 };
        let until = 40.0 + self.random.unit() * 400.0;
        let stage = (deep.is_some() && self.random.next() % 4 == 0) as u8;
        let c = self.add(Species::Spider, [x as f32 + 0.5, y as f32, z as f32 + 0.5]);
        c.nature = Nature { turns, until, stage, ..Nature::default() };
        c.health = c.whole();
    }

    fn beside(&mut self, pos: V3, near: f32, far: f32) -> V3 {
        let side = normalize([self.random.around(1.0), 0.0, self.random.around(1.0) + 0.001]);
        add(pos, scale(side, near + self.random.unit() * (far - near)))
    }

    /// Grass or sand under the open sky.
    fn lair(&mut self, world: &World, pos: V3) -> Option<Cell> {
        let to = self.beside(pos, 18.0, 42.0);
        let (x, z) = (floor(to[0]), floor(to[2]));
        let y = super::ground(world, x, z)?;
        let fine = matches!(world.get_block(x, y - 1, z), block::GRASS | block::SAND) && !lit(world, [x, y, z]) && !indoors(world, [x, y, z]);
        fine.then_some([x, y, z])
    }

    /// The floor of a cave on about the same height.
    fn hole(&mut self, world: &World, pos: V3) -> Option<Cell> {
        let to = self.beside(pos, 10.0, 30.0);
        let (x, z) = (floor(to[0]), floor(to[2]));
        let from = floor(pos[1]);
        let free = |y| !world.is_solid(x, y, z) && world.get_block(x, y, z) != block::WATER;
        let y = (from - 9..=from + 9).find(|&y| free(y) && free(y + 1) && world.is_solid(x, y - 1, z) && buried(world, [to[0], y as f32, to[2]]))?;
        (world.is_loaded(x, z) && !lit(world, [x, y, z])).then_some([x, y, z])
    }

    /// The number for a save game that stands for the owner of one.
    pub fn owner(&self, c: &Creature) -> u32 {
        self.marks.get(&c.master).copied().unwrap_or(c.master)
    }

    /// The friends of guests who are gone wait for them.
    pub fn part(&mut self, here: impl Fn(u32) -> bool) {
        let gone: Vec<(u32, u32)> = self.marks.iter().filter(|m| !here(*m.0)).map(|(a, b)| (*a, *b)).collect();
        for (id, mark) in gone {
            self.marks.remove(&id);
            self.hand_over(id, mark);
        }
    }

    /// Somebody of this name is here, and has friends from last time.
    pub fn meet(&mut self, id: u32, name: &str) {
        let mark = mark(name);
        self.marks.insert(id, mark);
        self.hand_over(mark, id);
    }

    /// Whether one of them has gone into the ground.
    pub(super) fn is_dug_in(c: &Creature, people: &[Person]) -> bool {
        let t = c.nature.leaves;
        c.is_wild_spider() && (t > DIGS_IN || t > 2.0 && !people.iter().any(|p| length(sub(p.pos, c.pos)) < 16.0))
    }

    /// The friends of one belong to another number from now on: a mark while
    /// their owner is away, and back.
    fn hand_over(&mut self, from: u32, to: u32) {
        self.creatures.iter_mut().filter(|c| c.is_tame() && c.master == from).for_each(|c| c.master = to);
    }
}

/// The number that stands for a name while its owner is away.
pub fn mark(name: &str) -> u32 {
    name.bytes().fold(0x811C_9DC5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193)) | 1 << 31
}

