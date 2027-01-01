//! Animals somebody looks after: food, ropes, wool, eggs, milk and young.

use alloc::vec::Vec;

use super::family::Genes;
use super::{Creature, Deed, Life, Person, Species};
use crate::block;
use crate::math::*;
use crate::physics::Cell;
use crate::world::World;

/// Seconds a meal lasts, and seconds until an animal is grown.
pub const MEAL: f32 = 300.0;
pub const YOUNG: f32 = 420.0;
/// Length of a rope, and how far it stretches before it tears.
pub const ROPE: f32 = 4.5;
const TEARS: f32 = 6.0;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Tie {
    #[default]
    Free,
    /// In the hand of a player.
    Hand(u32),
    /// To a fence.
    Post(Cell),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Farm {
    /// Belongs to somebody, is never forgotten.
    pub kept: bool,
    /// Seconds until it is grown.
    pub young: f32,
    /// Seconds until it is hungry.
    pub full: f32,
    /// Seconds until wool, milk or the next egg is ready.
    pub wares: f32,
    /// Seconds it looks for a mate, and the number of the one it found.
    pub fond: f32,
    pub mate: u32,
    pub genes: Genes,
    /// Seconds until its young are born, and their father.
    pub carries: f32,
    pub sire: Genes,
    /// Whom the young follow.
    pub mother: u32,
    pub tie: Tie,
    /// Asleep on the ground.
    pub lying: bool,
    /// Has noticed somebody or runs.
    pub alert: bool,
}

/// What an animal gives, how much and how long it takes for more.
pub fn wares(species: Species) -> Option<(block::Id, u16, f32)> {
    match species {
        Species::Woolly => Some((block::WOOL, 3, 300.0)),
        Species::Hen => Some((block::EGG, 1, 120.0)),
        Species::Shaggy => Some((block::MILK, 1, 200.0)),
        _ => None,
    }
}

/// What happens when somebody uses an animal with something in the hand.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Care {
    Feed,
    NotHungry,
    Rope,
    Untie,
    Take(block::Id, u16),
    /// It is too young, or needs food and time.
    TooYoung,
    NotReady,
    /// For a tame spider: meat, chitin, and whether it comes along. The last
    /// is one that belongs to somebody else.
    Meat(block::Id),
    Plates,
    Come,
    Wait,
    Stranger,
}

impl Creature {
    pub fn is_animal(&self) -> bool {
        self.species.is_animal()
    }

    /// 0.5 for a newborn, 1 for a grown animal, more for a spider that has
    /// shed its skin.
    pub fn growth(&self) -> f32 {
        if self.species == Species::Spider {
            return self.bulk();
        }
        1.0 - 0.5 * (self.farm.young / YOUNG).clamp(0.0, 1.0)
    }

    /// Half of the width, and the height.
    pub fn size(&self) -> (f32, f32) {
        let (half, height) = self.species.size();
        (half * self.growth(), height * self.growth())
    }

    /// Where a rope lies around it.
    pub fn neck(&self) -> V3 {
        let (half, height) = self.size();
        add(add(self.pos, [0.0, height * 0.72, 0.0]), scale(self.ahead, half * 0.95))
    }

    /// Bulls give no milk and cocks lay no eggs.
    pub fn gives(&self) -> bool {
        wares(self.species).is_some() && (self.farm.genes.female || self.species == Species::Woolly)
    }

    /// Wool, milk or eggs can be taken.
    pub fn ready(&self) -> bool {
        self.farm.young <= 0.0 && self.farm.wares <= 0.0 && self.gives()
    }

    pub fn care(&self, hand: block::Id) -> Option<Care> {
        if self.species == Species::Spider {
            return self.comfort(hand);
        }
        if !self.is_animal() || self.species.is_desert() || self.species == Species::Wolf || self.species.is_adrift() || self.is_down() {
            return None;
        }
        let tied = self.farm.tie != Tie::Free;
        Some(match hand {
            block::HAY if self.farm.full > MEAL * 0.8 => Care::NotHungry,
            block::HAY => Care::Feed,
            block::ROPE if !tied => Care::Rope,
            // Hens lay their eggs by themselves.
            _ if self.ready() && self.species != Species::Hen => wares(self.species).map(|(id, n, _)| Care::Take(id, n))?,
            _ if tied => Care::Untie,
            _ if self.farm.young > 0.0 => Care::TooYoung,
            _ => Care::NotReady,
        })
    }

    fn eat(&mut self) {
        self.farm.kept = true;
        self.farm.full = MEAL;
        self.health = self.species.health();
    }

    /// Time passes for an animal.
    pub(super) fn age(&mut self, dt: f32, deeds: &mut Vec<Deed>) {
        let f = &mut self.farm;
        f.young = (f.young - dt).max(0.0);
        f.fond = (f.fond - dt).max(0.0);
        // Only who eats grows wool.
        if f.full > 0.0 {
            f.full -= dt;
            f.wares = (f.wares - dt).max(0.0);
        }
        if self.species == Species::Hen && self.farm.kept && self.farm.full > 0.0 && self.ready() {
            self.farm.wares = wares(Species::Hen).map_or(0.0, |w| w.2);
            deeds.push(Deed::Drop(block::EGG, add(self.pos, [0.0, 0.25, 0.0])));
        }
    }

    /// The rope holds the animal, and pulls when somebody walks on.
    pub(super) fn tug(&mut self, world: &World, people: &[Person], deeds: &mut Vec<Deed>, dt: f32) {
        let holder = match self.farm.tie {
            Tie::Free => return,
            Tie::Hand(id) => people.iter().find(|p| p.id == id).map(|p| hand(p.pos, p.ahead)),
            Tie::Post(c) => (block::item(world.get_block(c[0], c[1], c[2])) == block::FENCE).then(|| post(c)),
        };
        let gap = holder.map(|h| sub(self.neck(), h));
        let far = gap.map_or(f32::MAX, length);
        if far > ROPE + TEARS {
            self.farm.tie = Tie::Free;
            deeds.push(Deed::Drop(block::ROPE, self.neck()));
            return;
        }
        let Some(gap) = gap.filter(|_| far > ROPE) else { return };
        let out = scale(gap, 1.0 / far);
        // No way further out, and back with the strength of the stretch.
        let away = dot(self.vel, out);
        self.vel = sub(self.vel, scale(out, away.max(0.0) + (far - ROPE) * 22.0 * dt));
        let next = sub(self.pos, scale(out, (far - ROPE).min(5.0 * dt)));
        for axis in [1, 0, 2] {
            let mut to = self.pos;
            to[axis] = next[axis];
            if self.fits(world, to) {
                self.pos = to;
            }
        }
    }
}

/// Where the hand of somebody is, and the top of a fence post.
pub fn hand(pos: V3, ahead: V3) -> V3 {
    let right = [-ahead[2], 0.0, ahead[0]];
    add(add(pos, [0.0, 0.95, 0.0]), add(scale(right, 0.34), scale(ahead, 0.25)))
}

pub fn post(c: Cell) -> V3 {
    [c[0] as f32 + 0.5, c[1] as f32 + 0.8, c[2] as f32 + 0.5]
}

impl Life {
    /// Look after an animal. Returns what changes hands: spent, then given.
    pub fn care(&mut self, id: u32, who: u32, hand: block::Id) -> Option<(Care, Option<block::Id>, Option<(block::Id, u16)>)> {
        let c = self.creatures.iter_mut().find(|c| c.id == id)?;
        let care = c.care(hand)?;
        if c.species == Species::Spider {
            // One without an owner takes whoever is kind to it.
            if c.master == 0 {
                c.master = who;
            }
            let own = c.master == who;
            return Some(if own { (care, c.cared(care), None) } else { (Care::Stranger, None, None) });
        }
        let (mut spent, mut given) = (None, None);
        match care {
            Care::Feed => {
                c.eat();
                if c.farm.young <= 0.0 && c.farm.carries <= 0.0 {
                    c.farm.fond = 60.0;
                }
                spent = Some(block::HAY);
            }
            Care::Rope => {
                c.farm.tie = Tie::Hand(who);
                c.farm.kept = true;
                spent = Some(block::ROPE);
            }
            Care::Untie => {
                c.farm.tie = Tie::Free;
                given = Some((block::ROPE, 1));
            }
            Care::Take(id, n) => {
                c.farm.wares = wares(c.species).map_or(0.0, |w| w.2);
                given = Some((id, n));
            }
            _ => {}
        }
        Some((care, spent, given))
    }

    /// Tie everybody `who` leads to a post. False if there is nobody.
    pub fn moor(&mut self, who: u32, at: Cell) -> bool {
        let mut any = false;
        for c in self.creatures.iter_mut().filter(|c| c.farm.tie == Tie::Hand(who)) {
            if length(sub(c.neck(), post(at))) < ROPE + 1.5 {
                c.farm.tie = Tie::Post(at);
                any = true;
            }
        }
        any
    }

    pub fn leads(&self, who: u32) -> bool {
        self.creatures.iter().any(|c| c.farm.tie == Tie::Hand(who))
    }
}

/// The nearest bale of hay on about the same height.
pub(super) fn bale(world: &World, pos: V3) -> Option<Cell> {
    let [x, y, z] = cell(add(pos, [0.0, 0.2, 0.0]));
    let near = |c: &Cell| (c[0] - x).abs() + (c[2] - z).abs() + (c[1] - y).abs();
    (-7..=7)
        .flat_map(|dx| (-7..=7).flat_map(move |dz| (-1..=1).map(move |dy| [x + dx, y + dy, z + dz])))
        .filter(|c| block::portions(world.get_block(c[0], c[1], c[2])).is_some())
        .min_by_key(near)
}

/// Close enough to take a bite.
pub(super) fn beside(pos: V3, c: Cell) -> bool {
    let d = sub(pos, [c[0] as f32 + 0.5, c[1] as f32, c[2] as f32 + 0.5]);
    d[0] * d[0] + d[2] * d[2] < 3.7 && d[1].abs() < 1.3
}
