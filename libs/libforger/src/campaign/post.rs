//! Letters on the line: what the train does, told to the rules of the round.

use super::stage::{engine, line, say, Stage, Tone};

use crate::math::floor;
use crate::story::post::{step, News, Round};
use crate::story::tasks::Need;

/// Slower than this a train stands.
const STANDS: f32 = 0.4;

#[derive(Default)]
pub struct Post {
    pub round: Option<Round>,
    /// Rounds in time since the story looked.
    pub done: u16,
}

pub fn tick(s: &mut Stage, dt: f32) {
    if !s.campaign.as_ref().is_some_and(|c| c.story.open().any(|t| t.needs.iter().any(|n| matches!(n, Need::Post(_))))) {
        return;
    }
    let train = engine(s).map(|e| (e.pos.map(floor), e.speed));
    let lines = &s.sim.world.lines;
    let at = train.filter(|t| t.1.abs() < STANDS).and_then(|t| lines.at_platform(t.0));
    let Some(c) = &mut s.campaign else { return };
    let Some(news) = step(&mut c.post.round, train.is_some(), at, dt) else { return };
    let words = match news {
        News::Loaded => line("The bags are aboard. The clock starts when the train leaves."),
        News::Handed(stop, left) => {
            let [x, _, z] = lines.village(stop).unwrap_or_default();
            line("Letters for {}, {} seconds early.").name(lines.called([x, z]).unwrap_or_default()).number(left)
        }
        News::Done => {
            c.post.done += 1;
            line("The last bag, and in time. The round counts.")
        }
        News::Late => line("Too late. The round does not count, begin again at one end of the line."),
        News::GivenUp => line("The mail stands on the line, and nobody is in the cab. Begin again at one end."),
    };
    if matches!(news, News::Handed(..) | News::Done) {
        s.near(Tone::PickUp, 0.9);
    }
    say(s, words);
}
