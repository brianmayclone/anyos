//! What is invented in the makerspaces. The happier the people around them,
//! the sooner an idea is ripe. Then the player chooses one of three. Every
//! idea comes only once, and a ripe one waits, however long nobody looks.

use alloc::vec::Vec;

use super::kinds::Kind;
use super::world::{Note, World};
use super::Refused;
use crate::math::hash;

pub const COUNT: usize = 15;
/// Points for the first idea, and more for each one after it. One round of a
/// makerspace gives as many as its guests are content.
const FIRST: u32 = 600;
const MORE: u32 = 300;

pub struct Idea {
    pub name: &'static str,
    pub text: &'static str,
    /// Whose speed it changes. Fires that burn slower need less fuel.
    kinds: &'static [Kind],
    speed: i32,
}
const fn idea(name: &'static str, text: &'static str, kinds: &'static [Kind], speed: i32) -> Idea {
    Idea { name, text, kinds, speed }
}
pub const CARTS: u8 = 0;
pub const LABS: u8 = 1;
pub const SEEDER: u8 = 12;
pub const CATCHER: u8 = 13;
pub const DOSER: u8 = 14;
pub static IDEAS: [Idea; COUNT] = [
    idea("Kugellager", "Dampfkarren fahren 5 % schneller", &[], 1000),
    idea("Rechenschieber", "Forschung dauert 5 % kürzer", &[], 1000),
    idea("Sparbrenner", "Kessel brauchen 5 % weniger Briketts und Wasser", &[Kind::Boiler], 950),
    idea("Schnellkochtopf", "Garküchen arbeiten 5 % schneller", &[Kind::Kitchen], 1050),
    idea("Taunetz", "Kondensatoren arbeiten 5 % schneller", &[Kind::Condenser], 1050),
    idea("Rührwerk", "Algentanks arbeiten 5 % schneller", &[Kind::Tank], 1050),
    idea("Magnetsieb", "Sortierwerke arbeiten 5 % schneller", &[Kind::Sorter], 1050),
    idea("Blasebalg", "Messinghütten arbeiten 5 % schneller", &[Kind::Foundry], 1050),
    idea("Fräskopf", "Getriebewerkstätten arbeiten 5 % schneller", &[Kind::GearShop], 1050),
    idea("Musterkarten", "Webereien und Schmieden arbeiten 5 % schneller", &[Kind::Weaver, Kind::Smith], 1050),
    idea("Knetmaschine", "Dampfbäckereien arbeiten 5 % schneller", &[Kind::Bakery], 1050),
    idea("Glaspfeife", "Glashütten und Röhrenwerke arbeiten 5 % schneller", &[Kind::GlassWorks, Kind::TubeShop], 1050),
    idea("Saatwalze", "Lochstreifen am Hof wechseln jede Saison die Saat", &[], 1000),
    idea("Käfersammler", "Bürsten am Schlepper retten bis zu 15 % der Ernte", &[], 1000),
    idea("Dosierwagen", "Eine Dose Pflanzenschutz reicht für zwei Äcker", &[], 1000),
];

impl World {
    pub fn invented(&self, idea: u8) -> bool {
        self.ideas & (1 << idea) != 0
    }
    /// Points until the next idea is ripe, `None` if there is nothing left.
    pub fn riddle(&self) -> Option<u32> {
        let n = self.ideas.count_ones();
        (n < COUNT as u32).then_some(FIRST + MORE * n)
    }
    /// What may be chosen now, nothing while it is not ripe.
    pub fn choices(&self) -> Vec<u8> {
        if self.riddle().is_none_or(|most| self.sparks < most) {
            return Vec::new();
        }
        let mut left: Vec<u8> = (0..COUNT as u8).filter(|n| !self.invented(*n)).collect();
        let mut dice = hash(self.seed ^ self.ideas);
        while left.len() > 3 {
            left.remove(dice as usize % left.len());
            dice = hash(dice);
        }
        left
    }
    /// How content those are who come to this makerspace.
    pub fn spirit(&self, shop: u16) -> u32 {
        let (people, points) = self.guests(shop).fold((0, 0), |s, b| (s.0 + u32::from(b.people), s.1 + u32::from(b.people) * u32::from(b.mood)));
        points / people.max(1)
    }

    /// A makerspace has finished a round.
    pub(super) fn spark(&mut self, shop: u16) {
        let Some(most) = self.riddle().filter(|most| self.sparks < *most) else { return };
        self.sparks = (self.sparks + self.spirit(shop)).min(most);
        if self.sparks == most {
            self.say(Note::Idea);
        }
    }

    pub(super) fn invent(&mut self, idea: u8) -> Result<(), Refused> {
        if !self.choices().contains(&idea) {
            return Err(Refused::Busy);
        }
        self.ideas |= 1 << idea;
        self.sparks = 0;
        self.everywhere(World::share_energy);
        Ok(())
    }

    /// Speed of this kind after all inventions, in thousandths.
    pub fn refined(&self, kind: Kind) -> i32 {
        IDEAS.iter().enumerate().find(|(n, i)| i.kinds.contains(&kind) && self.invented(*n as u8)).map_or(1000, |(_, i)| i.speed)
    }
}
