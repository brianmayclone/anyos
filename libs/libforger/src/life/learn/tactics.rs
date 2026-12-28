//! Night walkers try ways to attack and keep to what works against the
//! players of this world. Whoever changes the defence is learned anew.

use crate::math::Random;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Tactic {
    /// Straight ahead.
    #[default]
    Charge = 0,
    /// Around to the back.
    Flank = 1,
    /// Stands still while somebody looks.
    Stalk = 2,
    /// Waits for others.
    Pack = 3,
}

impl Tactic {
    pub const ALL: [Tactic; 4] = [Self::Charge, Self::Flank, Self::Stalk, Self::Pack];
}

/// Share of attempts that are only made to learn something.
const CURIOUS: f32 = 0.2;
/// Weight of the latest attempt.
const LEARNS: f32 = 0.25;

#[derive(Clone, PartialEq, Debug)]
pub struct Tactics {
    /// What to expect from each, from zero to one.
    pub worth: [f32; 4],
}

impl Default for Tactics {
    fn default() -> Self {
        Self { worth: [0.5; 4] }
    }
}

impl Tactics {
    pub fn choose(&self, random: &mut Random) -> Tactic {
        if random.unit() < CURIOUS {
            return Tactic::ALL[random.next() as usize % 4];
        }
        // Close ones take turns.
        let worth = self.worth.map(|w| w + random.unit() * 0.12);
        Tactic::ALL.into_iter().max_by(|a, b| worth[*a as usize].total_cmp(&worth[*b as usize])).unwrap_or_default()
    }

    /// An attack is over after so many hits on players.
    pub fn learn(&mut self, tactic: Tactic, hits: u16) {
        let gain = hits as f32 / (hits as f32 + 1.0);
        let worth = &mut self.worth[tactic as usize];
        *worth += (gain - *worth) * LEARNS;
    }
}
