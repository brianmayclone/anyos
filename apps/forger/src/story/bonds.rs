//! What it means during the game whether people trust somebody: friends keep
//! something for them, and word of it goes around at the markets.

use super::{Story, Who, Who::*};
use crate::block::{self, Id};

/// From this trust on somebody is a friend, and a very good one.
pub const FRIEND: i8 = 3;
const CLOSE: i8 = 6;
/// Down here nobody has anything to say to somebody.
pub const HURT: i8 = -5;

/// What a friend has put aside, more of it if they are close.
pub fn gift(who: Who, trust: i8) -> Option<(Id, u16)> {
    let (small, large) = match who {
        Mara => ((block::BREAD, 4), (block::BREAD, 12)),
        Jorin => ((block::COAL_ORE, 12), (block::COAL_ORE, 48)),
        Kasper => ((block::GLASS, 8), (block::GOLD_ORE, 6)),
        Runa => ((block::CABLE, 12), (block::LAMP, 6)),
        Levin => ((block::ARROW, 10), (block::IRON_ORE, 24)),
    };
    match trust {
        CLOSE.. => Some(large),
        FRIEND.. => Some(small),
        _ => None,
    }
}

/// What they say with it.
pub fn words(who: Who) -> &'static str {
    match who {
        Mara => "I have baked too much again. No, I have not, I have baked it for you. Take it.",
        Jorin => "Fell off the tender, this coal. Funny how that happens whenever you come by.",
        Kasper => "A sample. Free of charge. If anybody asks, you have haggled hard.",
        Runa => "I had some left over and thought of you. That is the same thing, more or less.",
        Levin => "Here. We do not give presents in the north. We only put things where the right people find them.",
    }
}

/// And what somebody hears who has let them down.
pub fn cold(who: Who) -> &'static str {
    match who {
        Mara => "I have work to do. You know the way out.",
        Jorin => "Mind the step.",
        Kasper => "We are closed. For you, we are closed.",
        Runa => "I am in the middle of a calculation. A long one.",
        Levin => "The wind is loud today. I cannot hear you.",
    }
}

/// What the villages think of somebody, from -10 to 10. Mara counts twice,
/// everybody listens to her.
pub fn fame(s: &Story) -> i8 {
    let all: i32 = Who::ALL.iter().map(|w| s.trust(*w) as i32).sum::<i32>() + s.trust(Mara) as i32;
    (all / (Who::ALL.len() as i32 + 1)) as i8
}
