//! The story as a guest sees it: written where it is decided, and put into
//! the game of the guest, whose own world knows only a part of it.

use alloc::vec::Vec;

use super::stage::Stage;
use super::sun::Finale;
use super::{course, ruin, survey, targets, Campaign, Speaker, Tale};
use crate::life::village::NAMES;
use crate::net::telling::{Board, Row, Voice};
use crate::story::tasks::{self, FEAST};
use crate::story::{Story, Who};

fn voice(who: Speaker) -> Voice {
    match who {
        Speaker::Letter => Voice::Letter,
        Speaker::Cast(who) => Voice::Cast(who as u8),
        Speaker::Local(name, stop) => Voice::Local(NAMES.iter().position(|n| *n == name).unwrap_or(0) as u8, stop as i8),
        Speaker::Page(n) => Voice::Page(n),
        Speaker::Sheet(n) => Voice::Sheet(n),
    }
}

pub(super) fn speaker(voice: Voice) -> Option<Speaker> {
    Some(match voice {
        Voice::Letter => Speaker::Letter,
        Voice::Cast(n) => Speaker::Cast(*Who::ALL.get(n as usize)?),
        Voice::Local(n, stop) => Speaker::Local(NAMES.get(n as usize)?, stop as i32),
        Voice::Page(n) => Speaker::Page(n),
        Voice::Sheet(n) => Speaker::Sheet(n),
    })
}

/// Times that run for one player.
#[derive(Clone, Copy, Default)]
pub struct Clocks {
    /// Seconds of the two races.
    pub record: Option<u16>,
    pub dash: Option<u16>,
    /// The next stop of the mail, and the seconds left for it.
    pub mail: Option<(i8, i16)>,
}

pub fn clocks(c: &Campaign) -> Clocks {
    if let Some(b) = &c.board {
        return Clocks { record: b.record, dash: b.dash, mail: b.mail };
    }
    let seconds = |t: f32| t.clamp(0.0, 60_000.0) as u16;
    Clocks {
        record: c.second.race.time.map(seconds),
        dash: c.express.ride.time.map(seconds),
        mail: c.post.round.map(|r| (r.next() as i8, r.due().clamp(-30_000.0, 30_000.0) as i16)),
    }
}

/// The board of whoever has the turn.
pub fn of(s: &Stage) -> Option<Board> {
    let c = s.campaign.as_ref()?;
    let rows = course::facts(s.view(), c.seen(), |f| {
        c.story.open().flat_map(|t| (0..t.needs.len()).map(move |i| (t, i))).map(|(t, i)| {
            let (has, all) = c.story.progress(t, i, f);
            Row { task: t.number, need: i as u8, has, all }
        }).collect()
    });
    let Clocks { record, dash, mail } = clocks(c);
    Some(Board {
        story: c.story.pack(),
        rows,
        marks: targets::of(c, s.sim).into_iter().map(|t| (t.at, t.name)).collect(),
        record,
        dash,
        mail,
        tale: c.tale.as_ref().map(|t| (voice(t.who), t.task.map(|t| t.number))),
    })
}

/// Twice a second for a guest: what goes on by itself.
pub fn pass(c: &mut Campaign, dt: f32) {
    c.stone.lift(c.story.is_done(tasks::SEALED), dt);
    if c.sun.finale.as_ref().is_some_and(|f| f.part().is_none()) {
        c.sun.finale = None;
    }
}

/// Progress a guest was told of, for a need of an open task.
pub fn told(c: &Campaign, task: u8, need: usize) -> Option<(u32, u32)> {
    let rows: &Vec<Row> = &c.board.as_ref()?.rows;
    Some(rows.iter().find(|r| (r.task, r.need) == (task, need as u8)).map_or((0, 1), |r| (r.has, r.all)))
}
