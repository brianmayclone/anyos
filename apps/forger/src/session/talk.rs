//! Words with other players, villagers and the helper.

use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::{t, tf};
use crate::{block, player};
use crate::land::hoard::Found;
use crate::life::{Order, Species};
use crate::life::learn::Word;
use crate::life::village::{NAMES, Speech};
use crate::math::*;
use crate::net::protocol::ToServer;
use crate::net::server::HOST;
use crate::physics::layer::Halt;
use crate::state::GameState;
use super::finds::show_find;
use super::{Session, own, place};

pub fn say(s: &mut GameState, from: &str, text: &str) {
    let line = if from.is_empty() { String::from(text) } else { alloc::format!("{}: {}", from, text) };
    crate::lines::put(&mut s.talk, line, from.is_empty(), anyos_std::sys::uptime_ms());
}

pub fn forget_old_talk(s: &mut GameState, now: u32) {
    crate::lines::forget(&mut s.talk, now);
}

/// Send a line everybody reads.
pub fn talk(s: &mut GameState, text: &str) {
    let text = String::from(text.trim());
    if text.is_empty() {
        return;
    }
    match &mut s.session {
        Session::Guest { client, .. } => client.send(ToServer::Chat(text)),
        Session::Host { server, .. } => {
            let name = s.settings.name();
            server.say(&name, &text);
            say(s, &name, &text);
        }
        Session::Alone => {}
    }
}

/// The creature in view, if it is nearer than the blocks behind it.
pub(super) fn in_view(s: &GameState) -> Option<u32> {
    let (x, y, z) = s.player.eye_position();
    let eye = [x, y, z];
    let (sy, cy) = sin_cos(s.player.yaw);
    let (sp, cp) = sin_cos(s.player.pitch);
    let Some((id, far)) = s.sim.life.looked_at(eye, [sy * cp, -sp, -cy * cp], 3.6) else { return None };
    if let Some(wall) = player::raycast(&s.sim.world, x, y, z, s.player.yaw, s.player.pitch) {
        if length(sub(crate::sim::middle([wall.x, wall.y, wall.z]), eye)) < far {
            return None;
        }
    }
    Some(id)
}

/// Speak to somebody of a village. False if nobody is in view.
pub fn speak(s: &mut GameState) -> bool {
    let Some(id) = in_view(s) else { return false };
    if !s.sim.life.creatures.iter().any(|c| c.id == id && c.species == Species::Villager) {
        return false;
    }
    if let Session::Guest { client, .. } = &mut s.session {
        client.send(ToServer::Talk(id));
        return true;
    }
    if crate::campaign::speak(s, id) {
        s.deal = None;
        return true;
    }
    crate::campaign::close(s);
    let inventory = &mut s.inventory;
    if let Some(speech) = s.sim.life.talk(id, HOST, |id| inventory.count(id)) {
        if speech.thanks {
            inventory.trade(speech.favour.want, speech.favour.give);
        }
        answer(s, speech);
        let at = cell(place(s));
        if let Some(chart) = s.sim.told_way(HOST, &speech, at) {
            show_find(s, &Found { goods: Vec::new(), chart: Some(chart) });
        }
    }
    true
}

/// Tell the player what the line does.
/// The own helper has something to say.
pub(super) fn told(s: &mut GameState, word: Word) {
    let line = match word {
        Word::Wronged(name) => return say(s, NAMES[name as usize], t("Hey! Leave our house alone!")),
        Word::Halt(why) => {
            let line = match why {
                Halt::Empty => "The track wagon has no rails left. Load it by right-click.",
                Halt::NoGround => "There is no ground for the next rail. Build a bridge.",
                Halt::Blocked => "Something is in the way of the next rail.",
            };
            return say(s, "", t(line));
        }
        Word::Watched => String::from(t("I have watched you. I can build that as well.")),
        Word::Nothing => String::from(t("Show me first: build something while I watch.")),
        Word::Lacks(id, count) => tf("I still need {} × {}", &[&alloc::format!("{}", count), &t(block::name(id))]),
        Word::Done => String::from(t("It is finished!")),
        Word::Better(skill, level) => tf("I am getting better: {}, level {}", &[&t(skill.name()), &alloc::format!("{}", level)]),
    };
    say(s, t("Helper"), &line);
}

/// What somebody of a village says, in the language of this player.
pub(super) fn answer(s: &mut GameState, speech: Speech) {
    s.goals.favours = s.goals.favours.saturating_add(speech.thanks as u16);
    if let Some(sound) = &mut s.sound {
        sound.near(if speech.thanks { crate::audio::sounds::PICK_UP } else { crate::audio::sounds::VILLAGER }, 0.9);
    }
    s.deal = Some((speech, anyos_std::sys::uptime_ms()));
}

/// Order of the own helper, None without one.
pub fn helper(s: &GameState) -> Option<Order> {
    let own = own(s);
    s.sim.life.creatures.iter().find(|c| c.species == Species::Helper && c.master == own).map(|c| c.order)
}

pub fn call_helper(s: &mut GameState) {
    let pos = place(s);
    match &mut s.session {
        Session::Guest { client, .. } => client.send(ToServer::CallHelper),
        _ => s.sim.life.call_helper(HOST, pos),
    }
}

pub fn order(s: &mut GameState, order: Order) {
    let own = own(s);
    let Some(c) = s.sim.life.creatures.iter_mut().find(|c| c.species == Species::Helper && c.master == own) else { return };
    c.order(order);
    let helper = c.id;
    if let Some(client) = s.session.guest() {
        client.send(ToServer::Order { helper, order });
    }
}
