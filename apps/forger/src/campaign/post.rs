//! Letters on the line: what the train does, told to the rules of the round.

use alloc::string::String;
use anyos_std::i18n::{t, tf};

use crate::math::floor;
use crate::session::{engine, say};
use crate::state::GameState;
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

pub fn tick(s: &mut GameState, dt: f32) {
    if !s.campaign.as_ref().is_some_and(|c| c.story.open().any(|t| t.needs.iter().any(|n| matches!(n, Need::Post(_))))) {
        return;
    }
    let train = engine(s).map(|e| (e.pos.map(floor), e.speed));
    let lines = &s.sim.world.lines;
    let at = train.filter(|t| t.1.abs() < STANDS).and_then(|t| lines.at_platform(t.0));
    let Some(c) = &mut s.campaign else { return };
    let Some(news) = step(&mut c.post.round, train.is_some(), at, dt) else { return };
    let words = match news {
        News::Loaded => String::from(t("The bags are aboard. The clock starts when the train leaves.")),
        News::Handed(stop, left) => {
            let [x, _, z] = lines.village(stop).unwrap_or_default();
            tf("Letters for {}, {} seconds early.", &[&lines.called([x, z]).unwrap_or_default(), &left])
        }
        News::Done => {
            c.post.done += 1;
            String::from(t("The last bag, and in time. The round counts."))
        }
        News::Late => String::from(t("Too late. The round does not count, begin again at one end of the line.")),
        News::GivenUp => String::from(t("The mail stands on the line, and nobody is in the cab. Begin again at one end.")),
    };
    if let Some(sound) = s.sound.as_mut().filter(|_| matches!(news, News::Handed(..) | News::Done)) {
        sound.near(crate::audio::sounds::PICK_UP, 0.9);
    }
    say(s, "", &words);
}
