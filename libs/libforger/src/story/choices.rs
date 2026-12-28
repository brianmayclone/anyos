//! The questions of the story, and how it ends by the answers.

use super::{Story, Who, Who::*};

pub struct Way {
    pub name: &'static str,
    /// What everybody can foresee.
    pub means: &'static str,
    pub trust: &'static [(Who, i8)],
}

pub struct Choice {
    pub ask: &'static str,
    pub ways: &'static [Way],
}

const fn way(name: &'static str, means: &'static str, trust: &'static [(Who, i8)]) -> Way {
    Way { name, means, trust }
}

pub const COAL: u8 = 0;
pub const RAILS: u8 = 1;
pub const OWNER: u8 = 2;
pub const POWER: u8 = 3;
pub const NORTH: u8 = 4;
pub const TRUTH: u8 = 5;
pub const CORE: u8 = 6;
pub const DAM: u8 = 7;
pub const LIGHT: u8 = 8;
/// Beside the main story.
pub const DEBT: u8 = 9;
pub const WOLVES: u8 = 10;
pub const AMBITION: u8 = 11;
/// Questions with a place of their own in saves. Later ones are kept as notes.
pub const KEPT: usize = 9;

pub static CHOICES: [Choice; 12] = [
    Choice { ask: "Who gets the last coal?", ways: &[
        way("The village", "The houses stay warm. The boiler freezes and needs new parts.", &[(Mara, 3), (Jorin, -2)]),
        way("The engine", "It can run sooner. One family will not stay.", &[(Jorin, 3), (Mara, -2)]),
    ] },
    Choice { ask: "Where do the rails come from?", ways: &[
        way("Claim them back", "Cheap, but two villages will resent it.", &[(Mara, -2), (Jorin, 1)]),
        way("Buy them from Kasper", "Dear, and it makes him powerful.", &[(Kasper, 3)]),
        way("Forge new ones", "A lot of work, and you owe nobody.", &[(Kasper, -2), (Jorin, 1)]),
    ] },
    Choice { ask: "Whose railway is it?", ways: &[
        way("Everybody's", "The villages help to build. There is little to earn.", &[(Mara, 2), (Kasper, -3)]),
        way("Kasper's", "He pays for material and decides what runs.", &[(Kasper, 4), (Jorin, -2)]),
        way("Mine", "A free hand, and no help unasked.", &[(Mara, -1), (Kasper, -1)]),
    ] },
    Choice { ask: "What makes the first power?", ways: &[
        way("Water wheels", "Clean. A flood can take them.", &[(Mara, 2)]),
        way("Coal", "Strong. It needs a train every day.", &[(Jorin, 2)]),
    ] },
    Choice { ask: "Which way does the line to the north take?", ways: &[
        way("Through the mountain", "Short, with long tunnels.", &[(Runa, 1)]),
        way("Along the water", "Bridges that stand in every storm.", &[(Jorin, 1)]),
    ] },
    Choice { ask: "Who hears why the rails were taken up?", ways: &[
        way("Everybody", "Mara will step down. The north will be heard.", &[(Levin, 4), (Mara, -4), (Runa, 2)]),
        way("Only the council", "It stays calm. Levin will not trust you.", &[(Levin, -2), (Mara, 1)]),
        way("Nobody", "Mara is in your debt. It may come out some day.", &[(Mara, 3), (Levin, -4), (Runa, -2)]),
    ] },
    Choice { ask: "What becomes of the glowing stone?", ways: &[
        way("Build a reactor", "A lot of power, at your own risk.", &[(Runa, 3), (Mara, -1)]),
        way("Seal the old plant", "People can live in the north again.", &[(Levin, 4), (Runa, 1)]),
        way("Leave it alone", "More coal and more water wheels instead.", &[(Mara, 2), (Runa, -2)]),
    ] },
    Choice { ask: "What do you hold tonight?", ways: &[
        way("The power plant", "The lights stay on. The lower town floods.", &[(Runa, 2), (Mara, -3)]),
        way("The lower town", "The people stay. The plant is lost for now.", &[(Mara, 3), (Levin, 1)]),
    ] },
    Choice { ask: "Whose is the light?", ways: &[
        way("Everybody's", "Nobody pays, everybody cares for it.", &[(Mara, 2), (Levin, 2)]),
        way("A company's", "Fixed prices, and it runs on time.", &[(Kasper, 4)]),
        way("Mine", "You decide who gets it.", &[(Mara, -3), (Levin, -3), (Kasper, -2)]),
    ] },
    Choice { ask: "What becomes of Kasper's debts?", ways: &[
        way("Carry his salt", "By night, past the guards. He is rid of them, and so are you.", &[(Kasper, 3), (Jorin, -1)]),
        way("Put the book on the table", "The villages hear of it, and somebody has to pay.", &[(Kasper, -3), (Mara, 2)]),
    ] },
    Choice { ask: "What becomes of the wolves?", ways: &[
        way("Hunt them", "The sheep are safe, and the hills are silent.", &[(Mara, 1), (Levin, -3)]),
        way("Guard the sheep", "They stay, and somebody has to stay awake.", &[(Levin, 2)]),
        way("Lead them away", "With meat, to a valley where nobody lives.", &[(Levin, 3), (Runa, 1)]),
    ] },
    Choice { ask: "What becomes of your helper?", ways: &[
        way("A workshop of its own", "It builds for others now, and new houses stand in the fifth village.", &[(Mara, 2)]),
        way("Stay with me", "It works for you, faster than before.", &[(Jorin, 1)]),
    ] },
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum End {
    OpenLand,
    Company,
    Tower,
    Divided,
}

pub(super) fn end(s: &Story) -> Option<End> {
    let light = s.way(LIGHT)?;
    // A north that was lied to does not come to the feast.
    let split = s.way(TRUTH) != Some(0) && s.trust(Levin) < 0;
    Some(match light {
        2 => End::Tower,
        1 => End::Company,
        _ if split => End::Divided,
        _ => End::OpenLand,
    })
}
