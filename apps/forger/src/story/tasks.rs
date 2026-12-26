//! What there is to do, chapter by chapter. Numbers are kept in saves and
//! never change; new tasks take new ones.

use super::choices::{COAL, RAILS};
use super::{Who, Who::*};
use crate::block::{self, Id};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Need {
    /// Hand over to somebody.
    Bring(Who, Id, u16),
    Carry(Id, u16),
    /// Blocks that stand close by.
    Stand(Id, u16),
    /// Rails without a gap from the first station to this stop.
    Join(i32),
    /// Be at a stop of the line.
    Reach(i32),
    Depth(u16),
    Ride,
    Decide(u8),
}

pub struct Task {
    pub number: u8,
    pub chapter: u8,
    pub side: bool,
    pub name: &'static str,
    pub hint: &'static str,
    pub after: &'static [u8],
    /// Only on this way of a question.
    pub only: Option<(u8, u8)>,
    pub needs: &'static [Need],
    pub trust: &'static [(Who, i8)],
    /// What somebody gets when it is done.
    pub gift: Option<(Id, u16)>,
    /// Who tells of it, and their words.
    pub told: Option<(Who, &'static str)>,
}

/// Mends the engine.
pub const BOILER: u8 = 1;
/// Jorin draws the track wagon.
pub const WAGON: u8 = 13;

pub const CHAPTERS: [&str; 8] = ["End of the line", "Silent tracks", "What a village is worth", "The first light", "The line to the north", "The glowing stone", "High water", "A sun in a ring"];

const fn main(number: u8, chapter: u8, name: &'static str, hint: &'static str, after: &'static [u8], needs: &'static [Need]) -> Task {
    Task { number, chapter, side: false, name, hint, after, only: None, needs, trust: &[], gift: None, told: None }
}

impl Task {
    const fn if_way(mut self, choice: u8, way: u8) -> Self {
        self.only = Some((choice, way));
        self
    }
    const fn by(mut self, who: Who, words: &'static str) -> Self {
        self.told = Some((who, words));
        self
    }
    const fn gives(mut self, id: Id, n: u16) -> Self {
        self.gift = Some((id, n));
        self
    }
    const fn earns(mut self, trust: &'static [(Who, i8)]) -> Self {
        self.trust = trust;
        self
    }
}

pub fn by_number(n: u8) -> Option<&'static Task> {
    TASKS.iter().find(|t| t.number == n)
}

use Need::*;

pub const TASKS: [Task; 19] = [
    // Chapter 1: the end of the line.
    main(0, 1, "The last train", "The line ends here. Make a workbench and torches before it gets dark.", &[], &[Stand(block::WORKBENCH, 1), Stand(block::TORCH, 2)]).by(Mara, "You came on the last train. There will be no other: somebody has taken up the rails. Make yourself a workbench and light before night falls."),
    main(1, 1, "An engine without rails", "Jorin wants to mend the boiler. Bring him iron and coal.", &[0], &[Bring(Jorin, block::IRON_ORE, 40), Bring(Jorin, block::COAL_ORE, 60)]).earns(&[(Jorin, 1)]).by(Jorin, "She has pulled forty years. Now her boiler is torn. Iron and coal, and I bring her back to life. Not that there is anywhere to go."),
    main(2, 1, "Wood and bread", "Winter comes to Eikdal. Bring Mara logs and bread.", &[0], &[Bring(Mara, block::WOOD_LOG, 260), Bring(Mara, block::BREAD, 60)]).earns(&[(Mara, 2)]).by(Mara, "The winter is long here and nobody brings us anything any more. Help us with logs and bread, and you are one of us."),
    main(3, 1, "Below the ground", "Dig a shaft with ladders and light, 45 metres deep.", &[1], &[Depth(45), Stand(block::LADDER, 6), Stand(block::TORCH, 2)]).by(Jorin, "The coal nearby is used up. Dig deep, but leave yourself ladders and light. I have seen men who forgot."),
    main(4, 1, "The last coal", "There is not enough for the houses and the engine.", &[2, 3], &[Bring(Mara, block::COAL_ORE, 120), Decide(COAL)]).by(Mara, "This is all the coal there is. It keeps the houses warm, or it keeps Jorin's boiler from freezing. Not both. You dug it, you decide."),
    main(5, 1, "A frozen boiler", "The frost has torn the pipes. Jorin needs pure iron.", &[4], &[Bring(Jorin, block::IRON, 24)]).if_way(COAL, 0).by(Jorin, "I heard the pipes burst last night. I do not blame you. But now I need pure iron, from the laboratory."),
    main(6, 1, "An empty house", "A family has packed. Bring Mara bricks and glass, so that others will come.", &[4], &[Bring(Mara, block::BRICK, 160), Bring(Mara, block::GLASS, 30)]).if_way(COAL, 1).by(Mara, "The Brandts left this morning, with two children. Bring me bricks and glass. An empty house draws the cold."),
    // Chapter 2: silent tracks.
    main(7, 2, "Traces in the grass", "Follow the old line to the east, two villages far.", &[5, 6], &[Reach(2)]).by(Mara, "You want to know where the rails are? Follow the old bed to the east. Ask there. And ask yourself whether you want to know."),
    main(8, 2, "Who has the rails?", "Somebody has taken them up. Decide where yours come from.", &[7], &[Decide(RAILS)]).by(Kasper, "Rails? I may have heard of some. Everything has its price, my friend. Or do you believe they grow on trees?"),
    main(9, 2, "An old claim", "The rails hold up roofs now. Bring Mara planks to replace them.", &[8], &[Bring(Mara, block::WOOD_PLANKS, 1500)]).if_way(RAILS, 0).by(Mara, "They hold up our roofs now. Take them, but bring planks first, or it will rain into every bed."),
    main(10, 2, "Kasper's price", "He does not take promises, only gold and bread.", &[8], &[Bring(Kasper, block::GOLD_ORE, 40), Bring(Kasper, block::BREAD, 40)]).if_way(RAILS, 1).by(Kasper, "Gold for the rails, bread for the men who carry them. A fair price. It is the only one."),
    main(11, 2, "Your own forge", "Iron and coal for fifteen hundred rails.", &[8], &[Carry(block::RAIL, 1500)]).if_way(RAILS, 2).earns(&[(Jorin, 2)]).by(Jorin, "Fifteen hundred rails, from your own fire. My father would have taken his hat off."),
    main(12, 2, "The first three kilometres", "Lay the track to the next stop. No gap, or the train stands.", &[9, 10, 11], &[Join(1)]).earns(&[(Jorin, 2), (Mara, 1)]).by(Jorin, "Three kilometres. Mind the gaps: she forgives a lot, but not a missing rail."),
    main(18, 2, "The broken viaduct", "Beyond the second stop a bridge has fallen and a tunnel is buried. Mend both and lead the rails across.", &[12], &[Join(2)]).earns(&[(Jorin, 1), (Runa, 1)]).by(Jorin, "The viaduct did not fall by itself. I have seen the edges. Somebody wanted nobody to come across."),
    main(13, 2, "The track wagon", "Jorin draws a wagon that lays rails. He needs iron, cable and wheels.", &[18], &[Bring(Jorin, block::IRON, 60), Bring(Jorin, block::CABLE, 40), Bring(Jorin, block::WHEEL, 8)]).gives(block::LAYER, 1).by(Jorin, "By hand it takes us a year. I have drawn a wagon that lays them as it goes. Do not laugh, bring me the parts."),
    main(14, 2, "To the mill", "Two more villages wait for the train.", &[13], &[Join(3)]).earns(&[(Mara, 2)]).by(Mara, "They light a lantern for the train every evening, at the mill. Every evening since it stopped."),
    main(15, 2, "The timetable", "Ride the whole line and roll into the last stop.", &[14], &[Ride, Reach(3)]).earns(&[(Jorin, 2)]).by(Jorin, "The whole line, once from end to end. I will ring the bell myself."),
    Task { number: 16, chapter: 1, side: true, name: "The great fish", hint: "Jorin's lunch is thin. Catch him five.", after: &[0], only: None, needs: &[Bring(Jorin, block::FISH, 5)], trust: &[(Jorin, 1)], gift: None, told: Some((Jorin, "Bread again. What I would give for a fish.")) },
    Task { number: 17, chapter: 2, side: true, name: "Salt and soap", hint: "Runa visits the sick. Bring her what she needs from your laboratory.", after: &[7], only: None, needs: &[Bring(Runa, block::SOAP, 12), Bring(Runa, block::SALT, 12)], trust: &[(Runa, 2)], gift: None, told: Some((Runa, "Three houses with fever. Soap helps more than any medicine, and salt when they cannot keep anything down.")) },
];
