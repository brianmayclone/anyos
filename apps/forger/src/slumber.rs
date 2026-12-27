//! Lying down, waiting for the others and waking up, in the running game.
//! `rest` has the rules.

use anyos_std::i18n::{t, tf};

use crate::net::protocol::ToServer;
use crate::net::server::HOST;
use crate::physics::Cell;
use crate::render;
use crate::rest::{self, Night, MORNING};
use crate::session::{say, Session};
use crate::sim::beds;
use crate::state::GameState;

/// Use a bed: by day it becomes the home, at night somebody lies down.
pub fn lie_down(s: &mut GameState, at: Cell) {
    let Some(bed) = beds::of(&s.sim.world, at) else { return };
    if crate::session::others(s).iter().any(|o| o.bed == Some(bed)) {
        return say(s, "", t("Somebody sleeps in this bed already."));
    }
    s.home = Some(bed);
    // Whoever decides over the world has to know the home too.
    if let Some(client) = s.session.guest() {
        client.send(ToServer::Bed(bed));
    }
    if !rest::dark(render::hour(anyos_std::sys::uptime_ms())) {
        return say(s, "", t("You will come back to this bed. You can sleep in it at night."));
    }
    s.player.clear_keys();
    match &mut s.session {
        Session::Alone => {
            tuck_in(s);
            s.rest.begin(anyos_std::sys::uptime_ms());
        }
        Session::Host { server, .. } => {
            server.vigil.lie(HOST, bed);
        }
        Session::Guest { .. } => {}
    }
}

/// The eyes are on the pillow and look over the blanket.
fn tuck_in(s: &mut GameState) {
    s.abed = s.home;
    if let Some(berth) = s.abed.and_then(|bed| beds::berth(&s.sim.world, bed)) {
        (s.player.yaw, s.player.pitch) = (berth.eye().1, 0.0);
    }
}

/// Every step: whoever wants to walk gets up, and the night passes.
pub fn step(s: &mut GameState) {
    if s.rest.morning(anyos_std::sys::uptime_ms()) {
        if let Session::Alone = s.session {
            render::set_day(s.settings.day_seconds(), MORNING);
            s.abed = None;
        }
        s.vitals.rest();
        say(s, "", t("Good morning! You have slept well."));
    }
    let p = &s.player;
    if s.abed.is_some() && !s.rest.sleeps() && (p.forward || p.backward || p.left || p.right || p.jump) {
        match &mut s.session {
            Session::Guest { client, .. } => client.send(ToServer::Rise),
            Session::Host { server, .. } => server.vigil.up(HOST),
            Session::Alone => {}
        }
        s.abed = None;
    }
    if s.rest.sleeps() || s.abed.is_some() {
        s.player.clear_keys();
    }
}

/// How the shared night goes, as told by the server.
pub fn hear(s: &mut GameState, lies: bool, night: Night) {
    let old = core::mem::replace(&mut s.night, night);
    if !lies {
        s.abed = None;
    } else if s.abed.is_none() && old != night {
        tuck_in(s);
    }
    if lies && night.shut && !old.shut {
        s.rest.begin(anyos_std::sys::uptime_ms());
    }
    if !lies && !night.shut && night.abed > old.abed {
        say(s, "", &tf("{} of {} players are in bed. When enough sleep, the night passes.", &[&night.abed, &night.needed]));
    }
}

/// Another world, nobody sleeps.
pub fn reset(s: &mut GameState) {
    (s.abed, s.night) = (None, Night::default());
}

/// Line for somebody who lies awake.
pub fn waiting(s: &GameState) -> Option<alloc::string::String> {
    (s.abed.is_some() && s.session.online() && !s.rest.sleeps()).then(|| tf("{} of {} players sleep. Walk to get up.", &[&s.night.abed, &s.night.needed]))
}
