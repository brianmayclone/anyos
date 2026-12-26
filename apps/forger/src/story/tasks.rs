//! What there is to do, chapter by chapter. Numbers are kept in saves and
//! never change; new tasks take new ones.

use super::choices::{COAL, OWNER, RAILS};
use super::{Taker, Who, Who::*};
use crate::block::{self, Id};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Need {
    /// Hand over to somebody.
    Bring(Who, Id, u16),
    /// Hand over to anybody who lives at a stop.
    Supply(i32, Id, u16),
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
    /// Rooms with a door, a bed and light in the first village.
    Homes(u16),
    /// A fountain that runs in the village at a stop.
    Water(i32),
    /// Live through the storm that comes for it.
    Storm,
}

impl Need {
    /// Goods that change hands: who takes them, what and how many.
    pub fn goods(&self) -> Option<(Taker, Id, u16)> {
        match *self {
            Self::Bring(who, id, n) => Some((Taker::Cast(who), id, n)),
            Self::Supply(stop, id, n) => Some((Taker::Stop(stop), id, n)),
            _ => None,
        }
    }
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
/// From here on people move into new houses of the first village.
pub const HOUSES: u8 = 26;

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

pub const TASKS: [Task; 34] = [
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
    // Chapter 3: what a village is worth.
    main(19, 3, "The fifth village", "Lead the rails to the next stop. Four villages trade already, the fifth waits.", &[15], &[Join(4)]).earns(&[(Jorin, 1)]).by(Jorin, "She runs as if she had never stood still. One stop further there are people who have not seen a stranger for three years."),
    main(20, 3, "Goods for goods", "Every village has too much of one thing and none of another. Load the wagons and supply four of them.", &[19], &[Supply(1, block::COAL_ORE, 120), Supply(1, block::GLASS, 24), Supply(2, block::BRICK, 240), Supply(2, block::BREAD, 24), Supply(3, block::WOOD_PLANKS, 400), Supply(3, block::RAIL, 120), Supply(4, block::COAL_ORE, 120), Supply(4, block::WHEEL, 12)]).gives(block::GOLD_ORE, 24).earns(&[(Kasper, 1), (Mara, 1)]).by(Kasper, "They sit on their bricks and freeze, next door they sit on their coal and have no wall. Whoever drives between them does not need to ask for thanks. Go to the people there, they tell you what is missing."),
    main(21, 3, "Two villages, one spring", "Their spring has run dry and each blames the other. Lift river water with a ram and lead it through pipes to a fountain in both villages.", &[20], &[Water(2), Water(3)]).earns(&[(Runa, 2)]).by(Runa, "Two villages, one spring, and it has run dry. They no longer greet each other. Water does not climb, they say. It does, if the river pushes it. I have drawn you a ram: it stands beside the river, pipes lead on, and a fountain belongs in the middle of the village."),
    main(22, 3, "Whose railway is it?", "It runs, and everybody has an opinion. Decide who it belongs to.", &[21], &[Decide(OWNER)]).by(Kasper, "It runs. Now they all want to know who it belongs to. I would have an offer. Mara would have a speech. And you, what do you have?"),
    main(23, 3, "The first assembly", "Four villages send their people. Bring bread to each of them for the way.", &[22], &[Supply(1, block::BREAD, 16), Supply(2, block::BREAD, 16), Supply(3, block::BREAD, 16), Supply(4, block::BREAD, 16)]).if_way(OWNER, 0).gives(block::RAIL, 800).earns(&[(Mara, 2)]).by(Mara, "Everybody's railway, then everybody sits at one table. Bring them bread for the way. Whoever eats together forges rails together afterwards."),
    main(24, 3, "Kasper's timetable", "He pays, he decides. First he wants wheels and lamps for his trains.", &[22], &[Bring(Kasper, block::WHEEL, 24), Bring(Kasper, block::LAMP, 16)]).if_way(OWNER, 1).gives(block::RAIL, 1500).earns(&[(Kasper, 2)]).by(Kasper, "A wise decision. From today on she leaves when I say so. Wheels and lamps, and I pay with rails. More than you could ever forge."),
    main(25, 3, "An office of your own", "Whoever owns a railway needs a place for it. Bring Jorin what he builds it from.", &[22], &[Bring(Jorin, block::BRICK, 300), Bring(Jorin, block::GLASS, 24), Bring(Jorin, block::WOOD_PLANKS, 200)]).if_way(OWNER, 2).earns(&[(Jorin, 3)]).by(Jorin, "Yours, then. Fine by me, I drive for you. But nobody will come and help by himself any more. Bring me bricks, glass and planks, a railway needs an office."),
    main(26, 3, "New houses", "People come back. Build eight houses in Eikdal: closed, with a door, a bed and light.", &[23, 24, 25], &[Homes(8)]).earns(&[(Mara, 3)]).by(Mara, "A letter came with the train. Eight families want to come home. Build close to our houses. They need no palace: walls and a roof, a door, a bed and light. They move in as soon as it is ready."),
    main(27, 3, "Runa's laboratory", "Thirteen substances belong on her shelf. Make one of each.", &[23, 24, 25], &[
        Bring(Runa, block::SALT, 1), Bring(Runa, block::SULFUR, 1), Bring(Runa, block::LIME, 1), Bring(Runa, block::ACID, 1), Bring(Runa, block::LYE, 1), Bring(Runa, block::IRON, 1), Bring(Runa, block::GOLD, 1),
        Bring(Runa, block::FERTILIZER, 1), Bring(Runa, block::SOAP, 1), Bring(Runa, block::CEMENT, 1), Bring(Runa, block::RED_GLASS, 1), Bring(Runa, block::GREEN_GLASS, 1), Bring(Runa, block::AMBER_GLASS, 1),
    ]).earns(&[(Runa, 3)]).by(Runa, "I once had a shelf with thirteen jars, in the north. Everything one needs for a beginning. Help me fill one again, a single one of each is enough. Then I show you what I have learned."),
    main(28, 3, "House calls", "Fever in four villages. Bring soap and salt with the train.", &[27], &[Supply(1, block::SOAP, 6), Supply(1, block::SALT, 6), Supply(2, block::SOAP, 6), Supply(2, block::SALT, 6), Supply(3, block::SOAP, 6), Supply(3, block::SALT, 6), Supply(4, block::SOAP, 6), Supply(4, block::SALT, 6)]).earns(&[(Runa, 2), (Mara, 1)]).by(Runa, "The fever travels by train as well, I should have known. Soap and salt for four villages, before it is in every bed."),
    main(29, 3, "The glass is falling", "A storm is coming. Bring three villages logs, so that they can prop up their roofs.", &[26, 28], &[Supply(1, block::WOOD_LOG, 60), Supply(2, block::WOOD_LOG, 60), Supply(4, block::WOOD_LOG, 60)]).earns(&[(Mara, 1)]).by(Jorin, "Look at the barometer. In forty years I have never seen it this low. The others need logs to prop up their roofs, and you should look after your own walls: whatever stands high and thin goes first."),
    main(30, 3, "The night of the storm", "It comes within minutes. Prop up what stands high and thin, then stay under a roof until it is over.", &[29], &[Storm]).by(Mara, "I am sending everybody inside. Tie down what you love, and then come in too. Nobody has to be brave tonight."),
    main(31, 3, "Many hands", "The villages repair their own. Eikdal still needs planks.", &[30], &[Bring(Mara, block::WOOD_PLANKS, 300)]).if_way(OWNER, 0).earns(&[(Mara, 2)]).by(Mara, "This morning a train stood here, full of people with hammers. Nobody had called them. Planks are all we lack."),
    main(32, 3, "Kasper sends an invoice", "He repairs everything at once. It costs gold.", &[30], &[Bring(Kasper, block::GOLD_ORE, 50), Bring(Kasper, block::WOOD_PLANKS, 200)]).if_way(OWNER, 1).earns(&[(Kasper, 1)]).by(Kasper, "By noon everything stood again. My people are quick. Here is the invoice, I have written it neatly."),
    main(33, 3, "Alone on the roof", "Nobody comes unasked. Bring Jorin everything for the repairs.", &[30], &[Bring(Jorin, block::WOOD_PLANKS, 700), Bring(Jorin, block::BRICK, 300), Bring(Jorin, block::GLASS, 24)]).if_way(OWNER, 2).earns(&[(Jorin, 2)]).by(Jorin, "I looked down the line this morning. Nobody is coming. It is your railway, so they think it is your storm. Bring me the things, we do it together."),
    Task { number: 16, chapter: 1, side: true, name: "The great fish", hint: "Jorin's lunch is thin. Catch him five.", after: &[0], only: None, needs: &[Bring(Jorin, block::FISH, 5)], trust: &[(Jorin, 1)], gift: None, told: Some((Jorin, "Bread again. What I would give for a fish.")) },
    Task { number: 17, chapter: 2, side: true, name: "Salt and soap", hint: "Runa visits the sick. Bring her what she needs from your laboratory.", after: &[7], only: None, needs: &[Bring(Runa, block::SOAP, 12), Bring(Runa, block::SALT, 12)], trust: &[(Runa, 2)], gift: None, told: Some((Runa, "Three houses with fever. Soap helps more than any medicine, and salt when they cannot keep anything down.")) },
];
