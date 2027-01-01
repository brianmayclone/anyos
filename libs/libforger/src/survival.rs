//! Gameplay state is advanced at a fixed simulation frequency. A long menu
//! pause or slow frame cannot cause arbitrarily large collision steps.
pub const STEP: f32 = 1.0 / 60.0;

use crate::diving::Breath;

#[path = "survival/cause.rs"]
mod cause;
pub use cause::Cause;

#[derive(Default)]
pub struct Clock {
    last_ms: Option<u32>,
    remainder: u32,
}

impl Clock {
    pub fn steps(&mut self, now: u32) -> u32 {
        let dt = self.last_ms.replace(now).map_or(0, |t| now.wrapping_sub(t));
        self.remainder += dt.min(150) * 60;
        let steps = self.remainder / 1000;
        self.remainder %= 1000;
        steps
    }
}

/// What somebody wears over their clothes.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(u8)]
pub enum Outfit {
    #[default]
    None,
    Diving,
    /// Against radiation.
    Suit,
    /// Against claws and fangs.
    Chitin,
}

/// Part of a bite or a blow that gets through chitin.
pub const DENTS: f32 = 0.5;
/// Part of the radiation that gets through a suit.
pub const LEAKS: f32 = 0.04;

impl Outfit {
    pub fn from_u8(n: u8) -> Option<Self> {
        [Self::None, Self::Diving, Self::Suit, Self::Chitin].get(n as usize).copied()
    }

    /// What has to be in the bag for it.
    pub fn item(self) -> Option<crate::block::Id> {
        match self {
            Self::None => None,
            Self::Diving => Some(crate::block::GEAR),
            Self::Suit => Some(crate::block::SUIT),
            Self::Chitin => Some(crate::block::ARMOUR),
        }
    }

    pub fn of(item: crate::block::Id) -> Option<Self> {
        [Self::Diving, Self::Suit, Self::Chitin].into_iter().find(|o| o.item() == Some(item))
    }
}

#[derive(Clone, Copy)]
pub struct Vitals {
    pub survival: bool,
    pub health: f32,
    pub breath: Breath,
    /// What takes the breath is bad air, not water.
    pub stuffy: bool,
    /// Wears a protective suit.
    pub suit: bool,
    /// Wears armour of chitin.
    pub armour: bool,
    /// How often the player has died.
    pub deaths: u32,
    /// Set from the death until the player comes back.
    pub dead: Option<Cause>,
    /// What took health last.
    hurt_by: Cause,
    pub recovering: f32,
    fall_start: Option<f32>,
}

impl Vitals {
    pub fn new(survival: bool) -> Self {
        Self {
            survival,
            health: 100.0,
            breath: Breath::default(),
            stuffy: false,
            suit: false,
            armour: false,
            deaths: 0,
            dead: None,
            hurt_by: Cause::Unknown,
            recovering: 0.0,
            fall_start: None,
        }
    }

    /// Both strikes and hard landings interrupt healing. A second hit
    /// must not shorten a longer recovery period already in progress.
    pub fn strike(&mut self, damage: f32, cause: Cause) {
        self.hurt(damage, cause);
        self.recovering = self.recovering.max(5.0);
    }

    /// Take health away. What somebody dies of is what took the last of it.
    pub fn hurt(&mut self, damage: f32, cause: Cause) {
        if self.survival && self.dead.is_none() && self.health > 0.0 && damage > 0.0 {
            self.health -= damage;
            self.hurt_by = cause;
            // Venom delays natural recovery without inflicting more damage.
            if matches!(cause, Cause::Snake | Cause::Scorpion) {
                self.recovering = self.recovering.max(12.0);
            }
        }
    }

    /// The gel in a laboratory bandage lets recovery start immediately.
    pub fn treat(&mut self, id: crate::block::Id, good: f32) {
        self.health = (self.health + good).min(100.0);
        if id == crate::block::BANDAGE {
            self.recovering = 0.0;
        }
    }

    /// True in the step in which the player dies.
    pub fn step(&mut self, y: f32, grounded: bool, wet: bool, submerged: bool) -> bool {
        if !self.survival || self.dead.is_some() {
            return false;
        }
        self.recovering = (self.recovering - STEP).max(0.0);
        if self.breath.step(submerged, STEP) {
            self.hurt(12.0 * STEP, if self.stuffy { Cause::Air } else { Cause::Drowned });
        }
        if wet {
            self.fall_start = None;
        } else if grounded {
            if let Some(top) = self.fall_start.take() {
                let fall = (top - y - 3.5).max(0.0);
                if fall > 0.0 {
                    self.strike(fall * 8.0, Cause::Fall);
                }
            }
            if self.recovering == 0.0 && self.health > 0.0 {
                self.health = (self.health + 1.5 * STEP).min(100.0);
            }
        } else {
            self.fall_start = Some(self.fall_start.unwrap_or(y).max(y));
        }
        self.dead = match () {
            _ if self.health <= 0.0 => Some(self.hurt_by),
            _ if y < -16.0 => Some(Cause::Void),
            _ => return false,
        };
        self.health = 0.0;
        self.deaths = self.deaths.saturating_add(1);
        true
    }

    /// Was put somewhere else, which is no fall.
    pub fn landed(&mut self) {
        self.fall_start = None;
    }

    pub fn outfit(&self) -> Outfit {
        match () {
            _ if self.breath.worn => Outfit::Diving,
            _ if self.suit => Outfit::Suit,
            _ if self.armour => Outfit::Chitin,
            _ => Outfit::None,
        }
    }

    pub fn wear(&mut self, outfit: Outfit) {
        self.breath.worn = outfit == Outfit::Diving;
        self.suit = outfit == Outfit::Suit;
        self.armour = outfit == Outfit::Chitin;
    }

    /// A night in a bed.
    pub fn rest(&mut self) {
        self.health = 100.0;
        self.recovering = 0.0;
    }

    /// Back to life.
    pub fn rescue(&mut self) {
        *self = Self { deaths: self.deaths, ..Self::new(true) };
        self.recovering = 4.0;
    }
}

/// Health a meal gives back.
pub fn food(id: crate::block::Id) -> Option<f32> {
    match id {
        crate::block::EGG => Some(20.0),
        crate::block::MILK => Some(35.0),
        crate::block::FISH => Some(12.0),
        crate::block::GRILLED => Some(45.0),
        crate::block::MEAT => Some(8.0),
        crate::block::BREAD => Some(35.0),
        crate::block::HONEY => Some(40.0),
        crate::block::ROAST => Some(60.0),
        // To wash wounds with.
        crate::block::SOAP => Some(25.0),
        crate::block::BANDAGE => Some(80.0),
        _ => None,
    }
}

pub fn overlaps_player(
    pos: (f32, f32, f32),
    width: f32,
    height: f32,
    cell: (i32, i32, i32),
) -> bool {
    let (x, y, z) = pos;
    let (bx, by, bz) = (cell.0 as f32, cell.1 as f32, cell.2 as f32);
    let r = width * 0.5;
    x + r > bx
        && x - r < bx + 1.0
        && z + r > bz
        && z - r < bz + 1.0
        && y + height > by
        && y < by + 1.0
}
