//! The player dies, reads of what, and comes back to life.

use anyos_std::i18n::{t, tf};

use crate::net::protocol::ToServer;
use crate::net::server::HOST;
use crate::session::{say, Session};
use crate::state::GameState;
use crate::survival::Cause;
use crate::{game, player};

/// Milliseconds until a key counts, as the hands are still busy at first.
const PAUSE: u32 = 1200;
/// Steps for which the player reads where they are now.
const NOTICE: u32 = 180;

/// Everybody reads who has died, and of what.
pub fn tell(s: &mut GameState, name: &str, cause: Cause) {
    say(s, "", &tf("{} has died: {}", &[&name, &t(cause.words())]));
}

/// The step in which the player has died. The world goes on without them.
pub fn begin(s: &mut GameState, cause: Cause) {
    let name = s.settings.name();
    match &mut s.session {
        Session::Guest { client, .. } => client.send(ToServer::Died(cause)),
        Session::Host { server, .. } => {
            server.vigil.up(HOST);
            server.died(HOST, &name, cause);
        }
        Session::Alone => {}
    }
    if s.session.guest().is_none() {
        s.sim.leave(HOST);
    }
    tell(s, &name, cause);
    s.died_at = anyos_std::sys::uptime_ms();
    s.abed = None;
    s.player.clear_keys();
    s.mining_active = false;
    game::reset_mining(s);
    // Whatever was open is of no use now. A line for the others stays.
    s.backpack = false;
    s.lab = None;
    s.orders = false;
    s.deal = None;
    s.sheet = None;
    s.diary = None;
    s.terminal.open = false;
    s.tome = None;
}

/// Whether a key or a click brings the player back by now.
pub fn ready(s: &GameState) -> bool {
    s.vitals.dead.is_some() && anyos_std::sys::uptime_ms().wrapping_sub(s.died_at) >= PAUSE
}

/// Back to life at the own bed or the first place, if it is time for that.
pub fn end(s: &mut GameState) {
    if !ready(s) {
        return;
    }
    s.sim.world.load_start();
    let (x, y, z) = crate::session::home(s);
    libphysics_client::physics_init(crate::state::world_query);
    s.player = player::Player::new(x, y, z);
    s.player.look_speed = s.settings.look_speed();
    game::sync_selected_block(&s.inventory, &mut s.player);
    if let Some(client) = s.session.guest() {
        client.send(ToServer::Rescue);
    }
    s.sim.life.spare(HOST);
    s.vitals.rescue();
    s.rescue_notice = NOTICE;
}
