//! Opening a world to others, joining one, and what comes in from the net.

use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::t;
use crate::net::client::{Client, News};
use crate::net::gate::Failed;
use crate::net::lan::Door;
use crate::net::rules::Rules;
use crate::net::server::Server;
use crate::net::visit::{Came, Visit};
use crate::physics::craft::Refusal;
use crate::state::{AppMode, GameState};
use super::finds::{angled, show_find};
use super::talk::{answer, told};
use super::{Session, own, say, shake, strike};

fn house_file(s: &GameState) -> String {
    alloc::format!("worlds/{}/host.conf", s.current_world_id)
}

/// How this world was open the last time.
pub fn house(s: &GameState) -> Rules {
    crate::net::keys::read(&house_file(s)).and_then(|text| Rules::read(&text).ok()).unwrap_or_default()
}

/// Remember it for the next time. The password is only in it as a hash.
pub fn keep_house(s: &GameState, rules: &Rules) {
    if !s.current_world_id.is_empty() {
        crate::net::keys::keep(&house_file(s), &rules.write());
    }
}

/// Open the present world to others.
pub fn open(s: &mut GameState, rules: Rules) -> bool {
    if s.session.online() {
        return false;
    }
    let players = rules.limits.players;
    let names = alloc::format!("worlds/{}/names.txt", s.current_world_id);
    let Some(door) = Door::open(rules, &names, Some(&s.settings.name())) else { return false };
    let mut server = Server::new(s.vitals.survival, s.settings.day_seconds(), Some(s.settings.name()));
    server.absent = s.absent.clone();
    server.room = players;
    s.sim.world.journal.clear();
    s.sim.world.hosting = true;
    s.sim.bodies.bursts.clear();
    s.session = Session::Host { door, server };
    true
}

/// Leave the game of others, or close the own one.
pub fn close(s: &mut GameState) {
    if let Session::Host { server, .. } = &s.session {
        s.absent = crate::net::alone::everybody(server);
    }
    s.sim.world.hosting = false;
    s.sim.world.journal.clear();
    s.session = Session::Alone;
}

pub fn join(s: &mut GameState, address: &str, password: &str, trust: bool) -> bool {
    let name = s.settings.name();
    let Some(visit) = Visit::begin(address, &name, password, trust) else { return false };
    s.session = Session::Guest { visit, client: Client::new(&name) };
    true
}

/// Why the gate stayed closed.
fn stopped(why: Failed) -> String {
    String::from(t(match why {
        Failed::Stranger => "Another version of the game runs there, or no game at all.",
        Failed::Version { older: true } => "The server has an older version of the game. Its owner has to update it.",
        Failed::Version { older: false } => "The server has a newer version of the game. Update yours to join.",
        Failed::Broken => "The connection was disturbed. Try it again.",
        Failed::Changed => "This is not the server you know from this address. Somebody may pretend to be it. Join again only if you know why.",
        Failed::Password => "This game asks for a password.",
        Failed::Refused(why) => return String::from(t(&why)),
    }))
}

/// Take in what the server sent. Called for every picture.
pub fn read(s: &mut GameState) {
    s.sim.rough = s.settings.weather;
    let mut session = core::mem::replace(&mut s.session, Session::Alone);
    let mut lost = None;
    if let Session::Guest { visit, client } = &mut session {
        let name = s.settings.name();
        let bytes = match visit.read(&name) {
            Came::Bytes(bytes) => bytes,
            Came::Nothing => {
                client.out.clear();
                Vec::new()
            }
            Came::Broke => {
                say(s, "", t("The connection broke. Trying again..."));
                Vec::new()
            }
            Came::Again => {
                *client = Client::new(&name);
                Vec::new()
            }
            Came::Failed(why) => {
                s.menu.doubt = why == Failed::Changed && !visit.invited;
                lost = Some(stopped(why));
                Vec::new()
            }
            Came::Gone => {
                let why = if visit.played { "The connection to the game was lost." } else { "There is no game at this address." };
                lost = Some(String::from(t(why)));
                Vec::new()
            }
        };
        for news in client.receive(&bytes, &mut s.sim) {
            match news {
                News::Begin { survival, spawn, day_seconds, hour } => {
                    crate::slumber::reset(s);
                    crate::clock::set_day(day_seconds, hour);
                    s.day_seconds = day_seconds;
                    crate::state::enter_as_guest(s, survival, spawn);
                    if core::mem::replace(&mut visit.played, true) {
                        say(s, "", t("Connected again."));
                    }
                }
                News::Supplies(counts) => {
                    s.inventory.receive(&counts);
                    crate::game::sync_selected_block(&s.inventory, &mut s.player);
                }
                News::Strike { damage, from, cause } => strike(s, damage, from, cause),
                News::Died { name, cause } => crate::death::tell(s, &name, cause),
                News::Deaths(n) => s.vitals.deaths = n,
                News::Teleport(to) => super::console::arrive(s, to),
                News::Blast(pos) => shake(s, pos),
                News::Hour(hour) => crate::clock::set_day(s.day_seconds, hour),
                News::Night { lies, night } => crate::slumber::hear(s, lies, night),
                News::Said { from, text } => say(s, &from, &text),
                News::Speech(speech) => answer(s, speech),
                News::Story(board) => crate::theatre::hang(s, board),
                News::Cue(cue) => crate::theatre::perform(s, cue),
                News::Cannot(why) => refuse(s, why),
                News::Angled(what) => angled(s, what),
                News::Word(word) => told(s, word),
                News::Found(found) => {
                    let me = own(s);
                    found.chart.into_iter().for_each(|c| s.sim.learn_way(me, c));
                    show_find(s, &found);
                }
                News::Lost(why) => lost = lost.or(Some(String::from(t(&why)))),
            }
        }
        visit.write(&mut client.out);
    }
    s.session = session;
    if let Some(why) = lost {
        close(s);
        crate::menu::ended(s, &why);
    }
}

pub(super) fn refuse(s: &mut GameState, why: Refusal) {
    let text = match why {
        Refusal::TooLarge => "Too much hangs on this helm. A craft has at most 96 blocks.",
        Refusal::TooHeavy => "This is too heavy to float. Wood carries, stone pulls down.",
        Refusal::NoRails => "A vehicle needs a free track of three rails or more. Use it on a rail.",
        Refusal::NoWheels => "A helm needs water around the hull or at least two wheels.",
    };
    say(s, "", t(text));
}

/// Leave a world whatever it is.
pub fn leave(s: &mut GameState) {
    crate::state::save_if_needed(s);
    close(s);
    s.in_world = false;
    s.chat = None;
    s.orders = false;
    s.app_mode = AppMode::MainMenu;
}
