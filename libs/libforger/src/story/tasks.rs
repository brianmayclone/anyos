//! What there is to do, chapter by chapter. Numbers are kept in saves and
//! never change; new tasks take new ones.

use super::choices::{COAL, CORE, DAM, LIGHT, NORTH, OWNER, POWER, RAILS, TRUTH};
use super::{Facts, Taker, Who, Who::*};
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
    /// So many of these run close by.
    Works(Id, u16),
    /// A line close by gets so many kilowatts.
    Power(u16),
    /// So many villages have electric light at the same time.
    Lit(u16),
    /// Whoever cuts the line at night.
    Catch,
    /// So many old places from charts were visited.
    Places(u16),
    /// A stake at every mark of a way to the north.
    Survey(u8),
    /// Rails along a way to the north, without a gap.
    Line(u8),
    /// All parts of a station: 0 in the north, 1 halfway.
    Station(u8),
    /// Every diary in the ruin of the plant.
    Read,
    /// Be at a stop once, with something to tell.
    Tell(i32),
    /// A topic that has to be found out, by its number.
    Known(u8),
    /// A reactor that runs well, in kilowatts.
    Chain(u16),
    /// Percent of the old core that have to be shut in.
    Seal(u16),
    /// Every leak of the old plant is closed with concrete.
    Leaks,
    /// A fountain that runs in the last village of the north.
    Spring,
    /// Dams that keep high water from the lower houses of three villages.
    Dams,
    /// Live through the flood that comes for it.
    Flood,
    /// Homes around the first of the lower yards.
    Lower(u16),
    /// So many of a part stand around the heart of a Tokamak.
    Ring(Part, u16),
    /// Kilowatts of electricity from gas that burns by itself.
    Burns(u16),
    /// Towns with all the power they want, at the same time.
    Cities(u16),
    /// Pages that lie in old places, and temples somebody has come to.
    Pages(u16),
    Temples(u16),
    /// Metres on a craft over water.
    Sail(u16),
    /// Metres of water above the eyes.
    Under(u16),
    /// Blocks above the bottom of the world.
    Above(u16),
    /// Animals somebody keeps, close by.
    Herd(u16),
    /// Loads of salt brought past the guards at night.
    Smuggle(u16),
    /// Wolves: places on their trail, those that were shot, raids on a flock
    /// that failed, and places they were led to with meat.
    Trail(u16),
    Cull(u16),
    Raids(u16),
    Lead(u16),
    /// Houses a helper has built from what it was shown, its skill at that,
    /// and houses it has put up in one village.
    Copied(u16),
    Skilled(u16),
    Street(u16),
    /// By train to a village off the line, and coal in wagons there.
    Branch,
    Cargo(u16),
    /// So many kilometres per hour in a power car, with power from the wire.
    Swift(u16),
    /// From the first platform to the second within so many seconds, with a
    /// train that takes its power from the wire.
    Dash(u16),
    /// The second engine is dug out, it stands at the first station, and it
    /// was there within so many seconds.
    Shed,
    Second,
    Record(u16),
    /// Rounds of the mail train without a late bag, and ripe wheat in houses
    /// of glass.
    Post(u16),
    Glass(u16),
    /// People who came out of the buried mine.
    Rescue(u16),
    /// Flames put out with buckets.
    Quench(u16),
    /// Pieces of coal that belts bring to boilers.
    Fed(u16),
    /// Beside a lighthouse whose lamp burns; so many metres out from it by
    /// ship, and back at it in the dark.
    Beacon,
    Voyage(u16),
    /// Fish through a hole in the ice, and metres on foot over ice.
    IceFish(u16),
    Frozen(u16),
    /// So many kinds of machines run close by at the same time.
    Kinds(u16),
}

/// What a Tokamak needs, and how full its tank is in percent.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    Vessel,
    Coil,
    Cooler,
    Heater,
    Pump,
    Turbine,
    Tank,
}

impl Part {
    pub const COUNT: usize = 7;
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

    /// Bits seen now, where every one counts for itself.
    pub fn marks(&self, f: &Facts) -> Option<u16> {
        match *self {
            Self::Survey(way) => Some(f.staked[way as usize]),
            Self::Station(which) => Some(f.built[which as usize]),
            Self::Read => Some(f.read),
            Self::Leaks => Some(f.closed),
            Self::Dams => Some(f.dry),
            _ => None,
        }
    }

    /// What has been added since the last look, for things that add up, and
    /// how much it takes.
    pub fn gains(&self, f: &Facts) -> Option<(u16, u16)> {
        match *self {
            Self::Pages(n) => Some((f.pages, n)),
            Self::Temples(n) => Some((f.temples, n)),
            Self::Sail(n) => Some((f.sailed, n)),
            Self::Smuggle(n) => Some((f.smuggled, n)),
            Self::Trail(n) => Some((f.trail, n)),
            Self::Cull(n) => Some((f.culled, n)),
            Self::Raids(n) => Some((f.raids, n)),
            Self::Lead(n) => Some((f.led, n)),
            Self::Copied(n) => Some((f.copied, n)),
            Self::Street(n) => Some((f.street, n)),
            Self::Post(n) => Some((f.posted, n)),
            Self::Rescue(n) => Some((f.rescued, n)),
            Self::Quench(n) => Some((f.quenched, n)),
            Self::Fed(n) => Some((f.fed, n)),
            Self::IceFish(n) => Some((f.icefish, n)),
            Self::Frozen(n) => Some((f.frozen, n)),
            _ => None,
        }
    }

    /// Seen now, for things that count from then on.
    pub fn glimpsed(&self, f: &Facts) -> bool {
        match *self {
            Self::Water(stop) => f.water == Some(stop),
            Self::Storm => f.blown,
            Self::Works(id, n) => (f.works)(id) >= n,
            Self::Power(n) => f.power >= n as f32,
            Self::Swift(n) => f.swift >= n,
            Self::Lit(n) => f.lit >= n,
            Self::Voyage(_) => f.home,
            Self::Catch => f.caught,
            Self::Spring => f.spring,
            Self::Flood => f.flooded,
            Self::Burns(n) => f.burns >= n as f32,
            Self::Chain(n) => f.chain >= n as f32,
            Self::Under(n) => f.under >= n,
            Self::Tell(stop) => f.stop == Some(stop),
            _ => false,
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
/// Jorin has mended the second engine.
pub const SECOND: u8 = 115;
/// Jorin draws the track wagon.
pub const WAGON: u8 = 13;
/// From here on people move into new houses of the first village.
pub const HOUSES: u8 = 26;
/// When five villages have light, it goes out again.
pub const DARK: u8 = 38;
/// Levin is caught, and stays at the station.
pub const WATCH: u8 = 40;

/// The old core is shut in.
pub const SEALED: u8 = 58;
/// Two villages become towns.
pub const TOWN: u8 = 68;
/// The feast, and with it the end.
pub const FEAST: u8 = 80;
/// Topics of the desk, by their numbers in `research.rs`.
const CONCRETE: u8 = 4;
const FISSION: u8 = 9;
const MAGNETS: u8 = 11;
const COLD: u8 = 12;
const PLASMA: u8 = 13;
const HEAVY_WATER: u8 = 14;
const FUSION: u8 = 15;

/// Both ways to the north are marked.
pub const STAKES: u8 = 44;

pub static CHAPTERS: [&str; 8] = ["End of the line", "Silent tracks", "What a village is worth", "The first light", "The line to the north", "The stone that glows", "High water", "A sun in a ring"];

const fn main(number: u8, chapter: u8, name: &'static str, hint: &'static str, after: &'static [u8], needs: &'static [Need]) -> Task {
    Task { number, chapter, side: false, name, hint, after, only: None, needs, trust: &[], gift: None, told: None }
}

/// A task nobody has to do.
pub(super) const fn side(number: u8, chapter: u8, name: &'static str, hint: &'static str, after: &'static [u8], needs: &'static [Need]) -> Task {
    let mut task = main(number, chapter, name, hint, after, needs);
    task.side = true;
    task
}

impl Task {
    pub(super) const fn if_way(mut self, choice: u8, way: u8) -> Self {
        self.only = Some((choice, way));
        self
    }
    pub(super) const fn by(mut self, who: Who, words: &'static str) -> Self {
        self.told = Some((who, words));
        self
    }
    pub(super) const fn gives(mut self, id: Id, n: u16) -> Self {
        self.gift = Some((id, n));
        self
    }
    pub(super) const fn earns(mut self, trust: &'static [(Who, i8)]) -> Self {
        self.trust = trust;
        self
    }
}

/// Everything there is, the main story first.
pub fn all() -> impl Iterator<Item = &'static Task> {
    TASKS.iter().chain(&super::errands::ERRANDS)
}

pub fn by_number(n: u8) -> Option<&'static Task> {
    all().find(|t| t.number == n)
}

use Need::*;

pub static TASKS: [Task; 81] = [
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
    // Chapter 4: the first light.
    main(34, 4, "Power for the smithy", "Put two water wheels into the river and lead a cable over a switch to four lamps.", &[31, 32, 33], &[Works(block::WATER_WHEEL, 2), Works(block::SWITCH, 1), Works(block::LAMP, 4)]).gives(block::CABLE, 60).earns(&[(Runa, 2)]).by(Runa, "The storm has put out every lantern in the valley. Rain takes a flame, wind takes a flame. In the north we had light that no rain could reach. A wheel in the river, a cable, a switch. Do you want to see it?"),
    main(35, 4, "River or fire?", "Four lamps are a beginning. Decide what is to drive the light of five villages.", &[34], &[Decide(POWER)]).by(Mara, "I stood before that lamp all evening. Now everybody wants one. Runa says the river, Jorin says coal, he would have something to carry every day. Both are right. What do we build?"),
    main(36, 4, "Eight wheels", "Eight water wheels in one row, all on one line.", &[35], &[Works(block::WATER_WHEEL, 8), Power(100)]).if_way(POWER, 0).earns(&[(Runa, 1)]).by(Runa, "Eight in a row, and none in the shadow of another. The river does not get tired and sends no invoice. Only when it rises I would not like to stand beside them."),
    main(37, 4, "The power house", "Four generators under fire on one line, and coal in stock for Jorin's trains.", &[35], &[Bring(Jorin, block::COAL_ORE, 200), Works(block::GENERATOR, 4), Power(200)]).if_way(POWER, 1).earns(&[(Jorin, 1)]).by(Jorin, "Four engines that go nowhere. My father would have laughed. They eat like the big one, so put coal by before you light them, or it is dark again by midnight."),
    main(38, 4, "Five villages on the line", "Lead masts along the railway and give five villages a connection. Everybody needs enough, so build more power if the line goes dark.", &[36, 37], &[Lit(5)]).earns(&[(Mara, 2), (Jorin, 1)]).by(Mara, "The rails lie there already, so put the masts beside them. One connection for each village. The old woman at the mill has asked whether she may blow out her lantern then. I told her to wait until she sees it."),
    main(39, 4, "Who took the light?", "Behind the gap every village is dark again. Walk along the line, find the gap and close it.", &[38], &[Lit(5)]).earns(&[(Mara, 1)]).by(Jorin, "One village after the other, at one stroke. That was no storm, there was no wind. Follow the masts until one is missing, and then look at the stump. I bet you it is cut clean."),
    main(40, 4, "The night watch", "He comes back in the dark. Wait beside the line, listen for the saw, and catch him.", &[39], &[Catch]).earns(&[(Jorin, 1)]).by(Jorin, "Cut clean, I knew it. Whoever did that comes again. Wait beside the masts at night, a bit away from them, and do not stare into the dark: he sees you as well. You will hear the saw. Then run."),
    main(41, 4, "A name from the north", "Levin waits at the station of Eikdal. Bring him bread and coal for those he speaks for.", &[40], &[Bring(Levin, block::BREAD, 60), Bring(Levin, block::COAL_ORE, 80)]).earns(&[(Levin, 3), (Mara, -1)]).by(Levin, "Let go, I will not run any more. Levin is my name. Forty people live up there, behind the mountains, and nobody here says it aloud. You light your streets, and our children learn beside a fire. I wanted you to sit in the dark for one night. Bring us bread and coal, and I leave your masts alone."),
    main(42, 4, "Belt and lift", "Bring the mine to life: a lift under power, twelve belts that run, 45 metres below the ground.", &[38], &[Works(block::LIFT, 1), Works(block::BELT, 12), Depth(45)]).gives(block::IRON, 30).earns(&[(Jorin, 2)]).by(Jorin, "Your shaft, and every basket of coal up the ladder on somebody's back. With power you need neither back nor ladder: a lift for people, belts for the rest. My knees would thank you."),
    // Chapter 5: the line to the north.
    main(43, 5, "The old map", "The company had posts in the wild. Visit five old places from the charts that lie in chests, towers and temples.", &[41, 42], &[Places(5)]).earns(&[(Levin, 1)]).by(Levin, "The company kept its maps in the old towers, a piece in every chest. Who follows them comes closer to us each time. Go and look. I could draw you the way, but you should not have to believe me."),
    main(44, 5, "Ten stakes", "Two ways lead to the north. Walk both and set a stake at each of the five marks. The map shows them.", &[43], &[Survey(0), Survey(1)]).earns(&[(Jorin, 2)]).by(Jorin, "A railway begins with a stake and wet feet. One way goes straight over the mountains, the other keeps to the water. Walk them both before you choose. The map lies, your knees do not."),
    main(45, 5, "Mountain or water?", "You have seen both ways. Decide where the rails go.", &[44], &[Decide(NORTH)]).by(Runa, "I know the mountain. We drilled there, and it holds. The way along the lakes is longer, and water takes what it wants. Jorin would build bridges all his life, if one let him. You have walked it, so you say it."),
    main(46, 5, "Under the mountain", "Lay the line along the stakes to the station in the north. It begins at the western end of the platform in Eikdal.", &[45], &[Line(0)]).if_way(NORTH, 0).earns(&[(Levin, 2), (Runa, 1)]).by(Jorin, "Then through it. Keep the tunnels level, light them, and look up before you hammer. Start behind the platform, in the west. When you see light at the other end, whistle."),
    main(47, 5, "Over the water", "Lay the line along the stakes to the station in the north. It begins at the western end of the platform in Eikdal.", &[45], &[Line(1)]).if_way(NORTH, 1).earns(&[(Levin, 2), (Jorin, 1)]).by(Jorin, "Along the water, then. A pillar every few steps, down to the rock, and not a single one less. Start behind the platform, in the west. I want to hear the waves when I drive over them."),
    main(48, 5, "Two stations in the north", "Build a station beside the platform in the north and one halfway. Each needs a waiting room with four chairs, a store with six shelves, and a shed above fourteen of your rails.", &[46, 47], &[Station(0), Station(1)]).earns(&[(Jorin, 1), (Levin, 2)]).by(Jorin, "Six kilometres in one go, and at the end she stands in the snow? No. A railway needs places to arrive at. A warm room for people, shelves for the goods, a roof over the rails for her. One in the north, and one halfway, where your third stake stands."),
    main(49, 5, "The plant in the fog", "North of the last station lies the company's plant. Wear a protective suit, take a counter along and read the four diaries.", &[48], &[Carry(block::SUIT, 1), Carry(block::COUNTER, 1), Read]).earns(&[(Runa, 2)]).by(Runa, "You see the fog behind the station? It never lifts. I worked there. Do not go without a suit, and carry a counter: when it clicks fast, you have been there long enough. We all kept diaries. Read them before you ask me anything."),
    main(50, 5, "Why the rails are gone", "You know now who gave the order. Decide who else is told.", &[49], &[Decide(TRUTH)]).by(Runa, "So you have read it. Then you know what I know, and what Mara has carried with her for years. She was afraid, for four hundred people. That was no reason, and yet it was one. I have kept silent long enough. What do you do?"),
    main(51, 5, "Read it aloud", "Take the diaries to four villages along the line and read them out at the station.", &[50], &[Tell(1), Tell(2), Tell(3), Tell(4)]).if_way(TRUTH, 0).earns(&[(Levin, 2), (Jorin, 2)]).by(Levin, "Mara has laid her key on the table and gone home. Nobody shouted. Now the others have to hear it, and not from me. Drive to them and read it aloud, every page. Jorin wants to come along. He has read the second one, and has not said a word since."),
    main(52, 5, "Behind closed doors", "The council sends help to the north and gives no reason. Bring Levin logs and bread.", &[50], &[Bring(Levin, block::WOOD_LOG, 200), Bring(Levin, block::BREAD, 60)]).if_way(TRUTH, 1).earns(&[(Levin, 1), (Mara, 1)]).by(Levin, "Logs and bread, from the council, with kind regards. And why just now? You look at the floor. So there is something. I take it, because people are freezing. But I do not forget that you did not tell me."),
    main(53, 5, "What the river says", "Runa has measured the water below the plant. Bring her cement and glass.", &[50], &[Bring(Runa, block::CEMENT, 40), Bring(Runa, block::GLASS, 12)]).if_way(TRUTH, 2).gives(block::RAIL, 600).earns(&[(Runa, 1)]).by(Runa, "Mara sends you six hundred rails and does not say what for. We both know it. I have measured the river, and it does not keep silent. Bring me cement and glass, then I can at least begin."),
    main(54, 6, "Far below", "Dig a mine sixty metres deep. The counter clicks faster where glowing stone hides in the rock. Bring Runa a few pieces to look at.", &[51, 52, 53], &[Depth(60), Bring(Runa, block::PITCH, 12)]).earns(&[(Runa, 1)]).by(Runa, "What burnt in the north came out of our own mountains. There is more of it, deep down. I do not want to be afraid of something I do not know. Dig sixty metres down, listen to the counter, and bring me a few pieces."),
    main(55, 6, "What keeps it in", "Nothing holds rays back like concrete. Find out how to mix it, burn lime, and lay in a store.", &[51, 52, 53], &[Known(CONCRETE), Carry(block::CEMENT, 80), Stand(block::CONCRETE, 120)]).by(Runa, "We had no lead then, and we have none now. But two steps of good concrete do the same. Set up kilns, a pit for sand and gravel, a place to mix. Whatever you decide later, you will need a lot of it."),
    main(56, 6, "The stone that glows", "Decide what becomes of the power in the stone.", &[54, 55], &[Decide(CORE)]).by(Runa, "Here it lies on my table, and it is warm. Twelve pieces, and in them more power than in all the coal of this valley. One can use it. One can bury it, with everything that is left up there. Or one leaves it where it was. I have been wrong once. This time you decide."),
    main(57, 6, "The second fire", "Find out how the chain is held, and build a reactor with a closed hull. It has to give 600 kilowatts without an alarm.", &[56], &[Known(FISSION), Chain(600)]).if_way(CORE, 0).earns(&[(Runa, 3)]).by(Runa, "Then we do it right. Four pumps, not two. A hull without a gap. And rods that fall by themselves, even if nobody wants to hear the alarm. I will stand beside you when it starts, and I will not say that it holds. I will look."),
    main(58, 6, "The stone coffin", "Shut the old core in: three blocks of concrete on every side and above. Wear your suit.", &[56], &[Seal(95)]).if_way(CORE, 1).earns(&[(Levin, 3), (Runa, 2)]).by(Levin, "You want to close it? Nobody has ever said that. They said: move away. They said: forget it. Three blocks thick, says Runa, on all sides. We will carry water for you, as far as the fence. Behind it you are alone."),
    main(59, 6, "Coal and water", "Without the stone the power must come from somewhere: more generators, more water wheels, and coal for the winter.", &[56], &[Works(block::GENERATOR, 8), Works(block::WATER_WHEEL, 12), Bring(Mara, block::COAL_ORE, 400)]).if_way(CORE, 2).earns(&[(Mara, 2), (Jorin, 1)]).by(Mara, "Good. Let it lie. But people have got used to the light, and they will not ask where it comes from as long as it burns. Eight generators, twelve wheels, and coal in the shed before the snow. That is honest work. I will count it."),
    main(60, 6, "The leak", "Slag from the plant lies in the ground on the way to the last village. Find eight places with the counter, dig them out and fill them with concrete. The village needs clean water from a pipe.", &[56], &[Leaks, Spring]).earns(&[(Levin, 2)]).by(Levin, "The children up here cough, and the well tastes of iron. Runa says it creeps through the ground, from the plant down to us. One sees nothing. But your box can hear it. Find the places, dig it out, pour concrete in. And until then we need water that comes from elsewhere."),
    main(61, 6, "Ten villages", "Lead the line on, to the north too, until ten villages have light at the same time.", &[57, 58, 59], &[Lit(10)]).gives(block::GOLD, 40).earns(&[(Jorin, 1), (Levin, 1), (Mara, 1)]).by(Jorin, "Do you remember the first evening, with a single lamp? Now they stand at the platform in every village and ask me when it is their turn. Ten, I said. I just said a number. Now you will have to make it true."),
    // Chapter 7: high water.
    main(62, 7, "The long rain", "The river is rising. Shut off the lower houses of three villages: stone or sandbags, two blocks high and two thick. The pointer shows where water would come through. And bring bread up the hill.", &[60, 61], &[Dams, Supply(1, block::BREAD, 30), Supply(2, block::BREAD, 30), Supply(3, block::BREAD, 30)]).earns(&[(Mara, 1), (Jorin, 1)]).by(Mara, "It has rained in the mountains for nine days. I have marked the river every morning, and every morning my mark was under water. People have built down at the bank, because the land is level there. If nobody builds a dam, they will have water in their beds. Three villages. I do not know if we have a week."),
    main(63, 7, "The night at the dam", "There are not enough hands for both. Decide what is held tonight.", &[62], &[Decide(DAM)]).by(Mara, "It comes tonight. I have counted twice: there are hands for one place. Either we stand at the power line and pile up sacks around the masts, and there is light tomorrow. Or we stand below, with the houses. I know what I would say. But I was wrong once already, and so I am asking you."),
    main(64, 7, "High water", "Go to a dam before the river comes, and stay out of the water.", &[63], &[Flood]).by(Jorin, "I have brought the engine up to the highest siding. If the bridge holds, I will come and get you in the morning. If it does not, I will come on foot."),
    main(65, 7, "Mud in the rooms", "The river has taken the first of the lower quarters. Six homes with a door, a bed and light have to stand there again.", &[64], &[Lower(6)]).if_way(DAM, 0).earns(&[(Mara, 2)]).by(Mara, "The light stayed on. From above one could see it all very well: how the water went into the houses. Nobody died. They sit in the waiting room and do not say anything. Build them something, please. And build it better."),
    main(66, 7, "Dark again", "The river has torn down masts. Ten villages want their light back, and Runa needs copper wire.", &[64], &[Bring(Runa, block::CABLE, 80), Lit(10)]).if_way(DAM, 1).earns(&[(Runa, 2)]).by(Runa, "The houses stand. I was against it, and I was wrong, write that down. But somewhere out there a mast lies in the mud, and behind it everything is dark. Bring me wire, and then we go and look."),
    main(67, 7, "The river keeps nothing", "A bridge is gone, and with it the rails. Join four villages to the first station again.", &[64], &[Join(4)]).earns(&[(Jorin, 2)]).by(Jorin, "Eighteen metres. I have paced it out, on this side. The river has taken deck, sleepers and rails, and on the other bank people wait for flour. My grandfather built this bridge in a summer. We have a week."),
    main(68, 7, "From village to town", "Two villages want to grow. Bring them bricks, planks and glass, they build the houses themselves.", &[65, 66, 67], &[Supply(1, block::BRICK, 600), Supply(1, block::WOOD_PLANKS, 900), Supply(1, block::GLASS, 72), Supply(2, block::BRICK, 600), Supply(2, block::WOOD_PLANKS, 900), Supply(2, block::GLASS, 72)]).gives(block::GOLD, 60).earns(&[(Mara, 2), (Kasper, 1), (Levin, 1)]).by(Mara, "Do you know who stood at my door this morning? Four families. From the north, from the east, one from very far away. They have heard that there is light here, and a train. I said we have no room. And then I thought: that is the most beautiful sentence I have said in thirty years."),
    // Chapter 8: a sun in a ring.
    main(69, 8, "What was kept silent", "The north has found the truth by itself. Go to the last three villages of the line and tell it there, before others do.", &[TOWN], &[Tell(6), Tell(7), Tell(8)]).if_way(TRUTH, 2).earns(&[(Levin, 5), (Mara, -2)]).by(Levin, "There was a second copy. Of course there was, in a plant one writes everything down twice. My cousin read it aloud, in the inn, on a full evening. Your name came up. Not with those who took the rails away. With those who knew it and kept their mouth shut. You can still go there yourself. I would go today."),
    main(70, 8, "Everything there is to know", "Magnets, great cold, plasma, heavy water and fusion: find it all out at the desk.", &[69, TOWN], &[Known(MAGNETS), Known(COLD), Known(PLASMA), Known(HEAVY_WATER), Known(FUSION)]).earns(&[(Runa, 2)]).by(Runa, "Two towns, and the coal lasts until spring. I have counted it three times. In the plant there was a drawer that nobody was allowed to open. I opened it, on the last day. In it lay a drawing: a ring, and in the ring a piece of sun. They thought it was a joke. I do not think it was a joke."),
    main(71, 8, "The place by the lake", "A level floor of concrete beside water, 25 blocks wide. The heart stands two blocks above its middle. Stand beside it.", &[70], &[Stand(block::CONCRETE, 160), Stand(block::HEART, 1)]).by(Levin, "It must stand by water, says Runa, and on ground that does not give way. I know a place. We used to skim stones there, my cousin and I. If you build it there, build it properly. Not like the other one."),
    main(72, 8, "Sixteen vessels", "Close the ring around the heart: vessels, a coil on every second one, coolers beside it, and pumps that stand in water.", &[71], &[Ring(Part::Vessel, 16), Ring(Part::Coil, 8), Ring(Part::Cooler, 4), Ring(Part::Pump, 8)]).earns(&[(Runa, 1), (Jorin, 1)]).by(Jorin, "I have carried coal, flour, sheep and once a piano. Now I carry sixteen pieces of something that is to become a sun. Runa says I may not drop any. I asked her what happens if I do. She has not answered yet."),
    main(73, 8, "The first push", "Heaters to warm the gas, turbines for its heat, and heavy water in the tank. A still beside the pumps draws it from the lake. Generators or a reactor give the power it starts with.", &[72], &[Ring(Part::Heater, 4), Ring(Part::Turbine, 7), Ring(Part::Tank, 50)]).by(Runa, "A sun has to be lit. That is the stupid thing about it: before it gives anything it wants more than all the villages together. Four heaters, a full thousand kilowatts, for a minute. Borrow it wherever you can. It will pay back with interest."),
    main(74, 8, "A sun in a ring", "Cool the coils first, then raise the field, then gas and heating. Once it burns, take the heating back. It has to give 3000 kilowatts.", &[73], &[Burns(3000)]).gives(block::GOLD, 80).earns(&[(Runa, 3), (Jorin, 1)]).by(Runa, "Slowly. First the cold, then the field, and only then the gas. If the needle for the pressure goes into the red, take gas away, not the field. Never the field. My hands are shaking. That is not fear. I have waited for this for twenty years."),
    main(75, 8, "Whose is the light?", "Everybody has come, and everybody wants to know the same thing.", &[74], &[Decide(LIGHT)]).by(Mara, "Do you see them out there? They stand on the platform and look at the glow above the lake, and nobody says a word. Tomorrow they will ask who it belongs to. Kasper has brought a contract. Levin has brought nothing but his hat. And I am an old woman and only want to hear it from you."),
    main(76, 8, "Lamps for everybody", "Nobody is to pay, and nobody is to be forgotten. Bring lamps and cable to three villages, they hang them up themselves.", &[75], &[Supply(3, block::LAMP, 24), Supply(3, block::CABLE, 80), Supply(4, block::LAMP, 24), Supply(4, block::CABLE, 80), Supply(5, block::LAMP, 24), Supply(5, block::CABLE, 80)]).if_way(LIGHT, 0).earns(&[(Levin, 2), (Mara, 1)]).by(Levin, "For everybody. You really said it, in front of all of them. I had a speech in my pocket, a rather angry one. I do not need it any more. Then come, there are three villages where people still sit by candles. They have hands. They only have no lamps."),
    main(77, 8, "The first bill", "The company needs meters: gold for the contacts, glass for the covers and cable. Kasper pays with what he has.", &[75], &[Bring(Kasper, block::GOLD, 40), Bring(Kasper, block::GLASS, 60), Bring(Kasper, block::CABLE, 200)]).if_way(LIGHT, 1).gives(block::DIAMOND_ORE, 20).earns(&[(Kasper, 2)]).by(Kasper, "I will tell you a secret, partner. People do not look after what costs nothing. A small box in every house, with a small wheel in it, and the wheel turns. That is honest. I even have a name for the company. No, not mine. All right, mine too."),
    main(78, 8, "The tower by the lake", "Your light needs a house of its own. Build a tower from brick with lamps on every floor, and stand inside.", &[75], &[Stand(block::BRICK, 300), Stand(block::GLASS, 40), Works(block::LAMP, 12)]).if_way(LIGHT, 2).by(Runa, "Yours. Good. Somebody has to answer for it, and you know at least which lever is which. Then build a tower, so that everybody sees where the light comes from. I will come by now and then, for the measurements. Only for the measurements."),
    main(79, 8, "Light for the whole land", "Two towns want 1200 kilowatts more each than a village. Lead the line from the ring to both of them, until twelve villages have light at the same time.", &[76, 77, 78], &[Cities(2), Lit(12)]).earns(&[(Mara, 1), (Jorin, 1), (Runa, 1), (Levin, 1)]).by(Jorin, "Two towns, and each eats as much as twelve thousand lamps. When you connect them, the needle will drop, says Runa, and then it will come back. I will be standing on the hill with the engine. If I see it getting bright down there, I will whistle. You will hear it. Everybody will hear it."),
    main(FEAST, 8, "The last train", "Come back to the first station, where it all began.", &[79], &[Reach(0)]).by(Mara, "On the first evening I told you there would be no train tomorrow. Do you remember? You stood on this platform with a bag and nothing else. Come tonight. Everybody will be there. And there is a train tomorrow. There is one every day."),
    Task { number: 16, chapter: 1, side: true, name: "The great fish", hint: "Jorin's lunch is thin. Catch him five.", after: &[0], only: None, needs: &[Bring(Jorin, block::FISH, 5)], trust: &[(Jorin, 1)], gift: None, told: Some((Jorin, "Bread again. What I would give for a fish.")) },
    Task { number: 17, chapter: 2, side: true, name: "Salt and soap", hint: "Runa visits the sick. Bring her what she needs from your laboratory.", after: &[7], only: None, needs: &[Bring(Runa, block::SOAP, 12), Bring(Runa, block::SALT, 12)], trust: &[(Runa, 2)], gift: None, told: Some((Runa, "Three houses with fever. Soap helps more than any medicine, and salt when they cannot keep anything down.")) },
];
