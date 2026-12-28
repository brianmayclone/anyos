//! The story of a game with guests: everybody acts in the same one, and the
//! machine that serves the world plays it, with or without a player there.

use alloc::vec::Vec;

use super::stage::{Cue, Stage};
use super::{board, course, errands, ruin, coast, Campaign, Speaker};
use crate::beacon::Beacons;
use crate::math::cell;
use crate::net::server::{Member, Server, Wish};
use crate::sim::Sim;
use crate::story::tasks::WAGON;
use crate::story::Story;

/// Play a scene with everybody who is there. Guests get their cues at once,
/// those of the player at this machine come back, and without one what
/// everybody is told.
pub fn act<R: Default>(sim: &mut Sim, campaign: &mut Option<Campaign>, beacons: &Beacons, lead: Option<Member>, mut server: Option<&mut Server>, scene: impl FnOnce(&mut Stage) -> R) -> (R, Vec<Cue>) {
    let me = lead.as_ref().map(|m| m.who);
    let mut crew: Vec<Member> = lead.into_iter().collect();
    if let Some(server) = &mut server {
        crew.extend(server.crew());
    }
    let Some(mut stage) = Stage::new(sim, campaign, beacons, crew) else { return Default::default() };
    let first = stage.who;
    let out = scene(&mut stage);
    stage.turn_to(first);
    let cues = stage.cues;
    let mut mine = Vec::new();
    for (to, cue) in cues {
        if let Some(server) = &mut server {
            server.cue(to, &cue);
        }
        if to.is_none() || to == me {
            mine.push(cue);
        }
    }
    (out, mine)
}

/// Fulfil what guests want from the story.
pub fn serve(sim: &mut Sim, campaign: &mut Option<Campaign>, beacons: &Beacons, lead: Option<Member>, server: &mut Server) -> Vec<Cue> {
    server.story = campaign.is_some();
    let wishes = core::mem::take(&mut server.wishes);
    if wishes.is_empty() {
        return Vec::new();
    }
    let (trades, cues) = act(sim, campaign, beacons, lead, Some(server), |s| {
        let mut trades = Vec::new();
        for (who, wish) in wishes {
            s.turn_to(who);
            // They may have left since.
            if s.who != who {
                continue;
            }
            match wish {
                Wish::Speak(id) => {
                    if !course::speak(s, id) {
                        hush(s);
                        trades.push((who, id));
                    }
                }
                Wish::Choose(way) => _ = course::choose(s, way),
                Wish::Hush => hush(s),
                Wish::Read(at) => ruin::read(s, at),
                Wish::Stoke(car) => _ = course::cold(s, car),
                Wish::Angled(news) => coast::angled(s, &news),
            }
        }
        trades
    });
    trades.into_iter().for_each(|(who, id)| server.trade(who, id, sim));
    show(sim, campaign, beacons, server);
    cues
}

fn hush(s: &mut Stage) {
    if let Some(c) = &mut *s.campaign {
        c.tale = None;
    }
}

/// Show all guests how the story stands for them.
pub fn show(sim: &mut Sim, campaign: &mut Option<Campaign>, beacons: &Beacons, server: &mut Server) {
    let Some(c) = campaign else { return };
    // Whose part is in place now has to be there afterwards.
    let whose = c.whose;
    server.plan = c.story.is_done(WAGON);
    let fresh: Vec<u32> = server.crew().map(|m| m.who).collect::<Vec<_>>().into_iter().filter(|who| server.fresh(*who)).collect();
    let ((boards, cold), _) = act(sim, campaign, beacons, None, Some(server), |s| {
        let mut boards = Vec::new();
        for (who, at) in s.crew() {
            s.turn_to(who);
            if fresh.contains(&who) && s.campaign.as_ref().is_some_and(|c| c.story == Story::default()) {
                course::tale(s, Speaker::Letter, None);
            }
            if let Some(chart) = s.sim.arrive(who, cell(at)) {
                errands::arrived(s, chart.kind);
            }
            boards.extend(board::of(s).map(|b| (who, b)));
        }
        (boards, course::broken(s))
    });
    if let Some(c) = campaign.as_mut().filter(|_| whose != 0) {
        c.turn_to(whose);
    }
    server.cold = cold;
    boards.into_iter().for_each(|(who, board)| server.show(who, board));
}
