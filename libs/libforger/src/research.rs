//! What people can find out. Every topic rests on others, asks for samples,
//! and for things somebody has to have seen or done. So the way to the great
//! machines leads through the whole game and not through waiting.

use crate::block::{self, Id};
use crate::inventory::Inventory;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Topic {
    Metals = 0,
    Steam = 1,
    Currents = 2,
    Acids = 3,
    Concrete = 4,
    Turbines = 5,
    Grid = 6,
    Rays = 7,
    Fuel = 8,
    Fission = 9,
    Safety = 10,
    Magnets = 11,
    Cold = 12,
    Plasma = 13,
    HeavyWater = 14,
    Fusion = 15,
}
use Topic::*;

/// What somebody must have done, counted over the whole game.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Deed {
    /// Different substances made in the flask.
    Substances = 0,
    /// Kilometres driven under steam.
    SteamWay = 1,
    /// Hours of the world in which a lamp burnt by electricity.
    PowerHours = 2,
    /// Blocks below the surface.
    Depth = 3,
    /// Villages visited.
    Villages = 4,
    /// Minutes a reactor ran without an alarm.
    QuietMinutes = 5,
    /// Megawatt hours of the world that went to villages.
    Supplied = 6,
}
pub const DEEDS: usize = 7;

pub struct Study {
    pub topic: Topic,
    pub name: &'static str,
    pub hint: &'static str,
    pub after: &'static [Topic],
    /// Samples the desk uses up.
    pub samples: &'static [(Id, u16)],
    pub deeds: &'static [(Deed, u32)],
}

const fn about(topic: Topic, name: &'static str, hint: &'static str, after: &'static [Topic], samples: &'static [(Id, u16)], deeds: &'static [(Deed, u32)]) -> Study {
    Study { topic, name, hint, after, samples, deeds }
}

pub static STUDIES: [Study; 16] = [
    about(Metals, "Metals", "Compare ores and what the flame makes of them.", &[], &[(block::IRON_ORE, 12), (block::IRON, 6), (block::COAL_ORE, 12)], &[]),
    about(Steam, "Steam", "Learn from an engine at work.", &[Metals], &[(block::IRON, 12), (block::COAL_ORE, 24)], &[(Deed::SteamWay, 3)]),
    about(Currents, "Currents", "Keep a line under power and watch it.", &[Metals], &[(block::CABLE, 40), (block::BATTERY, 4), (block::LAMP, 8)], &[(Deed::PowerHours, 2)]),
    about(Acids, "Substances", "Make many different substances in the flask.", &[Metals], &[(block::ACID, 8), (block::LYE, 8), (block::SALT, 8)], &[(Deed::Substances, 7)]),
    about(Concrete, "Strong walls", "Mix better and better concrete.", &[Acids], &[(block::CEMENT, 40), (block::IRON, 20), (block::SAND, 60)], &[]),
    about(Turbines, "Turbines", "Turn steam into electricity.", &[Steam, Currents], &[(block::IRON, 40), (block::WHEEL, 12)], &[(Deed::SteamWay, 12)]),
    about(Grid, "Long lines", "Bring power to people far away.", &[Currents], &[(block::CABLE, 160), (block::IRON, 30)], &[(Deed::PowerHours, 8), (Deed::Villages, 5)]),
    about(Rays, "The glowing stone", "Something shines deep below the mountains.", &[Acids], &[(block::PITCH, 6), (block::GLASS, 24)], &[(Deed::Depth, 45)]),
    about(Fuel, "Fuel rods", "Clean the glowing stone in many steps.", &[Rays, Acids], &[(block::PITCH, 24), (block::ACID, 48), (block::IRON, 40)], &[(Deed::Substances, 10)]),
    about(Fission, "The chain", "How one splitting starts the next, and how to stop it.", &[Fuel, Turbines, Concrete], &[(block::BATTERY, 12), (block::GOLD, 12), (block::CEMENT, 120)], &[]),
    about(Safety, "Falling rods", "Rods that fall by themselves when it gets too hot.", &[Fission], &[(block::GATE_AND, 8), (block::WHEEL, 24), (block::GOLD, 16)], &[(Deed::QuietMinutes, 10)]),
    about(Magnets, "Strong magnets", "Coils that hold what no wall can hold.", &[Grid, Metals], &[(block::CABLE, 400), (block::GOLD, 30), (block::IRON, 120)], &[(Deed::PowerHours, 24)]),
    about(Cold, "Great cold", "Coils without resistance need it very cold.", &[Magnets, Acids], &[(block::GLASS, 80), (block::GOLD, 40), (block::BATTERY, 24)], &[(Deed::Substances, 13)]),
    about(Plasma, "Plasma", "Matter so hot that it touches nothing any more.", &[Cold, Safety], &[(block::GOLD, 80), (block::DIAMOND_ORE, 24)], &[(Deed::QuietMinutes, 40)]),
    about(HeavyWater, "Heavy water", "A few drops of every river are heavier than the others.", &[Rays, Grid], &[(block::GLASS, 60), (block::ACID, 60)], &[(Deed::Supplied, 10)]),
    about(Fusion, "A sun in a ring", "Everything together: the Tokamak.", &[Plasma, HeavyWater], &[(block::GOLD, 120), (block::DIAMOND_ORE, 60), (block::CEMENT, 600)], &[(Deed::Supplied, 40), (Deed::Villages, 12)]),
];

/// Every topic is known.
pub const ALL: u32 = (1 << STUDIES.len()) - 1;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Research {
    /// One bit for every topic.
    pub known: u32,
    pub deeds: [u32; DEEDS],
}

/// Why a topic cannot be finished yet.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Missing {
    Topic(Topic),
    Sample(Id, u16),
    Deed(Deed, u32),
}

impl Research {
    pub fn knows(&self, topic: Topic) -> bool {
        self.known >> topic as u32 & 1 == 1
    }

    /// Topics somebody can work on now.
    #[allow(dead_code)] // Tests ask it.
    pub fn open(&self) -> impl Iterator<Item = &'static Study> + '_ {
        STUDIES.iter().filter(|s| !self.knows(s.topic) && s.after.iter().all(|t| self.knows(*t)))
    }

    /// Everything that is missing, with how much of it.
    pub fn missing<'a>(&'a self, study: &'static Study, count: &'a dyn Fn(Id) -> u16) -> impl Iterator<Item = Missing> + 'a {
        let topics = study.after.iter().filter(|t| !self.knows(**t)).map(|t| Missing::Topic(*t));
        let samples = study.samples.iter().filter_map(|&(id, n)| n.checked_sub(count(id)).filter(|n| *n > 0).map(|n| Missing::Sample(id, n)));
        let deeds = study.deeds.iter().filter_map(|&(d, n)| n.checked_sub(self.deeds[d as usize]).filter(|n| *n > 0).map(|n| Missing::Deed(d, n)));
        topics.chain(samples).chain(deeds)
    }

    /// Finish a topic. The samples to take away come out, nothing if
    /// something is missing or it is known.
    pub fn finish(&mut self, topic: Topic, count: &dyn Fn(Id) -> u16) -> Option<&'static [(Id, u16)]> {
        let study = &STUDIES[topic as usize];
        if self.knows(topic) || self.missing(study, count).next().is_some() {
            return None;
        }
        self.known |= 1 << topic as u32;
        Some(study.samples)
    }

    pub fn add(&mut self, deed: Deed, more: u32) {
        let sum = &mut self.deeds[deed as usize];
        *sum = sum.saturating_add(more);
    }

    /// For deeds that count the most reached so far.
    pub fn reach(&mut self, deed: Deed, now: u32) {
        let best = &mut self.deeds[deed as usize];
        *best = (*best).max(now);
    }
}

/// Finish a topic with samples from these supplies. False if something is
/// missing.
pub fn study(research: &mut Research, topic: u8, inventory: &mut Inventory) -> bool {
    let Some(study) = STUDIES.get(topic as usize) else { return false };
    let Some(samples) = research.finish(study.topic, &|id| inventory.count(id)) else { return false };
    for &(id, n) in samples {
        inventory.hand_out(id, n);
    }
    true
}
