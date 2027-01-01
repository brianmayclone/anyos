//! Families of animals: two of a kind find each other, the mother carries
//! her young for a while, and coats are handed down from both parents.

use super::farm::{Farm, MEAL, YOUNG};
use super::{Creature, Life, Species};
use crate::math::*;

/// More than this many live nowhere.
const HERD: usize = 48;
/// Wild animals have no young when it is crowded.
const WILD: usize = 18;
/// How far they look for a mate, and how close they have to be.
const SEES: f32 = 14.0;
const TOUCH: f32 = 2.4;
/// Seconds between two looks at all families.
pub(super) const BEAT: f32 = 1.5;

/// What is handed down. A coat has two halves, one of each parent: 0 is the
/// common one and hides the others, 1 hides 2.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Genes {
    pub female: bool,
    pub coat: [u8; 2],
}

impl Default for Genes {
    fn default() -> Self {
        Self { female: true, coat: [0; 2] }
    }
}

impl Genes {
    pub fn random(random: &mut Random) -> Self {
        let mut half = || [0, 0, 1, 2][random.next() as usize % 4];
        let coat = [half(), half()];
        Self { female: random.next() % 5 < 3, coat }
    }

    /// A child gets one half of each parent.
    pub fn child(self, other: Genes, random: &mut Random) -> Self {
        let n = random.next() as usize;
        Self { female: n & 4 == 0, coat: [self.coat[n & 1], other.coat[n >> 1 & 1]] }
    }

    /// The coat that can be seen.
    pub fn look(self) -> usize {
        self.coat[0].min(self.coat[1]) as usize
    }

    pub fn to_u8(self) -> u8 {
        self.female as u8 | self.coat[0] << 1 | self.coat[1] << 3
    }

    pub fn from_u8(n: u8) -> Option<Self> {
        let coat = [n >> 1 & 3, n >> 3];
        coat.iter().all(|c| *c < 3).then_some(Self { female: n & 1 == 1, coat })
    }
}

/// Seconds until birth, and the most young at once.
pub fn term(species: Species) -> (f32, u32) {
    match species {
        Species::Hen => (50.0, 4),
        Species::Hopper => (45.0, 4),
        Species::Boar => (100.0, 4),
        Species::Woolly => (90.0, 2),
        Species::Deer => (110.0, 1),
        _ => (120.0, 1),
    }
}

impl Creature {
    /// 0, or from 0 to 1 how far the young inside have grown.
    pub fn expects(&self) -> f32 {
        if self.farm.carries <= 0.0 { 0.0 } else { (1.0 - self.farm.carries / term(self.species).0).clamp(0.1, 1.0) }
    }

    fn may_pair(&self) -> bool {
        self.is_animal() && !self.species.is_desert() && !matches!(self.species, Species::Wolf | Species::Spider) && !self.species.is_adrift() && !self.is_down() && self.farm.young <= 0.0 && self.farm.carries <= 0.0
    }
}

impl Life {
    pub(super) fn families(&mut self) {
        self.stir();
        self.court();
        self.bear();
    }

    /// In spring the animals outside look for each other by themselves.
    fn stir(&mut self) {
        let wild = self.creatures.iter().filter(|c| c.is_animal() && c.species != Species::Spider && !c.species.is_adrift() && !c.farm.kept).count();
        if !self.spring || wild >= WILD {
            return;
        }
        for c in self.creatures.iter_mut().filter(|c| !c.farm.kept && c.may_pair() && c.farm.fond <= 0.0) {
            if self.random.unit() < 0.02 {
                c.farm.fond = 90.0;
            }
        }
    }

    fn court(&mut self) {
        let kept = self.creatures.iter().filter(|c| c.farm.kept).count();
        let fond: alloc::vec::Vec<usize> = (0..self.creatures.len()).filter(|&i| self.creatures[i].farm.fond > 0.0 && self.creatures[i].may_pair()).collect();
        for c in &mut self.creatures {
            c.farm.mate = 0;
        }
        if kept >= HERD {
            return;
        }
        for &a in &fond {
            if !self.creatures[a].farm.genes.female {
                continue;
            }
            let she = &self.creatures[a];
            let him = fond
                .iter()
                .filter(|&&b| !self.creatures[b].farm.genes.female && self.creatures[b].species == she.species && self.creatures[b].farm.mate == 0)
                .map(|&b| (b, length(sub(self.creatures[b].pos, she.pos))))
                .filter(|(_, far)| *far < SEES)
                .min_by(|a, b| a.1.total_cmp(&b.1));
            let Some((b, far)) = him else { continue };
            let (her, his) = (self.creatures[a].id, self.creatures[b].id);
            if far > TOUCH {
                self.creatures[a].farm.mate = his;
                self.creatures[b].farm.mate = her;
                continue;
            }
            let sire = self.creatures[b].farm.genes;
            self.creatures[b].farm.fond = 0.0;
            let she = &mut self.creatures[a];
            (she.farm.fond, she.farm.sire) = (0.0, sire);
            she.farm.carries = term(she.species).0;
        }
    }

    fn bear(&mut self) {
        let mut due = alloc::vec::Vec::new();
        for c in self.creatures.iter_mut().filter(|c| c.farm.carries > 0.0 && !c.is_down()) {
            c.farm.carries -= BEAT;
            if c.farm.carries <= 0.0 {
                c.farm.carries = 0.0;
                due.push((c.id, c.species, c.pos, c.farm));
            }
        }
        for (mother, species, pos, farm) in due {
            for _ in 0..1 + self.random.next() % term(species).1 {
                let genes = farm.genes.child(farm.sire, &mut self.random);
                let child = self.add(species, pos);
                child.farm = Farm { kept: farm.kept, young: YOUNG, full: MEAL, genes, mother, ..Farm::default() };
            }
        }
    }
}
