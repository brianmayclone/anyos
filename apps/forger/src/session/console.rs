//! The line that is written: talk, or a command after a slash. What fits to it
//! so far, earlier commands, and what a command does to this player.

use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::t;
use crate::block;
use crate::inventory::MATERIALS;
use crate::math::{length, sub};
use crate::net::access::same;
use crate::net::commands::{self, fitting, read, Command, Deed, Host};
use crate::net::orders::Order;
use crate::net::protocol::ToServer;
use crate::net::server::HOST;
use crate::net::steward;
use crate::net::telling::{line, Cue, Line};
use crate::state::GameState;
use super::{place, say, Session};

/// Commands that are kept, and hints that are shown.
const PAST: usize = 30;
pub const HINTS: usize = 15;

/// Commands of this game, the newest last.
#[derive(Default)]
pub struct Past {
    lines: Vec<String>,
    /// The one that is shown, counted from the newest.
    at: usize,
}

impl Past {
    fn keep(&mut self, line: &str) {
        self.lines.retain(|l| l != line);
        self.lines.push(String::from(line));
        if self.lines.len() > PAST {
            self.lines.remove(0);
        }
    }

    /// The next older or newer one. Empty after the newest.
    fn step(&mut self, older: bool) -> String {
        self.at = if older { (self.at + 1).min(self.lines.len()) } else { self.at.saturating_sub(1) };
        self.lines.len().checked_sub(self.at).and_then(|i| self.lines.get(i)).cloned().unwrap_or_default()
    }
}

/// Begin to write.
pub fn write(s: &mut GameState, begin: &str) {
    s.player.clear_keys();
    s.past.at = 0;
    s.chat = Some(String::from(begin));
}

/// Show an earlier command.
pub fn leaf(s: &mut GameState, older: bool) {
    if s.chat.as_ref().is_some_and(|l| l.is_empty() || l.starts_with('/')) {
        s.chat = Some(s.past.step(older));
    }
}

/// Something that fits to the line so far.
pub struct Hint {
    /// The line with it.
    pub line: String,
    pub shown: String,
    pub does: &'static str,
}

pub fn hints(s: &GameState) -> Vec<Hint> {
    let Some(typed) = s.chat.as_deref().and_then(|l| l.strip_prefix('/')) else { return Vec::new() };
    let mut all: Vec<Hint> = fitting(typed)
        .map(|e| Hint { line: alloc::format!("/{}{}", e.word, if e.rest.is_empty() { "" } else { " " }), shown: alloc::format!("/{} {}", e.word, t(e.rest)), does: e.does })
        .collect();
    let Some((word, rest)) = typed.split_once(' ') else { return all };
    all.iter_mut().for_each(|h| h.line.clear());
    match word {
        "season" => {
            for name in commands::SEASONS {
                if name.starts_with(rest) {
                    all.push(Hint { line: alloc::format!("/season {}", name), shown: String::from(name), does: "" });
                }
            }
        }
        "give" => {
            for name in commands::fitting_items(rest, t, HINTS - all.len()) {
                all.push(Hint { line: alloc::format!("/give {} ", name), shown: String::from(name), does: "" });
            }
        }
        "tp" | "kick" | "ban" | "trust" | "distrust" | "forget" if !rest.is_empty() => {
            let begun = rest.to_lowercase();
            for other in s.session.others() {
                let name = other.name.to_lowercase();
                if name.starts_with(&begun) && name != begun {
                    all.push(Hint { line: alloc::format!("/{} {}", word, other.name), shown: other.name, does: "" });
                }
            }
        }
        _ => {}
    }
    all.truncate(HINTS);
    all
}

/// Take over the first hint.
pub fn complete(s: &mut GameState) {
    if let Some(hint) = hints(s).into_iter().find(|h| !h.line.is_empty()) {
        s.chat = Some(hint.line);
    }
}

fn thing(name: &str) -> Option<block::Id> {
    MATERIALS.into_iter().find(|&id| same(t(block::name(id)), name) || same(block::name(id), name))
}

/// What somebody typed after the slash.
pub fn command(s: &mut GameState, text: &str) {
    s.past.keep(&alloc::format!("/{}", text));
    let command = match read(text, &thing) {
        Ok(command) => command,
        Err(fault) => return tell(s, fault),
    };
    if command == Command::Help {
        // The list of what fits to nothing shows everything.
        return write(s, "/");
    }
    let name = s.settings.name();
    let (at, lies) = (place(s), s.abed.is_some());
    let mut session = core::mem::replace(&mut s.session, Session::Alone);
    let (answer, deed) = match &mut session {
        Session::Guest { client, .. } => {
            client.send(ToServer::Command(command.write()));
            s.session = session;
            return;
        }
        Session::Host { door, server } => steward::own(&command, &name, at, lies, door, server, &mut s.sim),
        Session::Alone => match &command {
            Command::Order(Order::Save) => (line("The world is being saved."), None),
            Command::Order(Order::Who) => (line("Here: {}").name(name.clone()), None),
            Command::Order(Order::Stop) => (line("Only a server without a window is ended like this."), None),
            Command::Order(_) => (line("You play alone. Open the world to others first."), None),
            _ => commands::carry_out(&command, HOST, Some(Host { name: &name, at, lies }), &mut s.sim, None),
        },
    };
    s.session = session;
    if command == Command::Order(Order::Save) {
        save_soon(s);
    }
    if let Some(deed) = deed {
        perform(s, deed);
    }
    tell(s, answer);
}

fn tell(s: &mut GameState, answer: Line) {
    crate::theatre::perform(s, Cue::Say("".into(), answer));
}

pub(super) fn save_soon(s: &mut GameState) {
    s.autosave_at_ms = anyos_std::sys::uptime_ms();
}

/// What a command does to the player or the clock at this machine.
pub(super) fn perform(s: &mut GameState, deed: Deed) {
    match deed {
        Deed::Hour(hour) => crate::theatre::perform(s, Cue::Hour(hour)),
        Deed::Goes(to) => arrive(s, to),
        Deed::Gets(id, count) => {
            s.inventory.gain(id, count);
            crate::game::sync_selected_block(&s.inventory, &mut s.player);
        }
    }
}

/// Be somewhere else at once. The land has to be there before the feet.
pub(super) fn arrive(s: &mut GameState, to: crate::math::V3) {
    if length(sub(to, place(s))) > 8.0 {
        s.sim.world.ensure_chunks_around(crate::math::floor(to[0]), crate::math::floor(to[2]), 1);
        s.vitals.landed();
    }
    s.player.move_to(to[0], to[1], to[2]);
}

/// Commands of guests in the game of this machine.
pub(super) fn serve(s: &mut GameState, session: &mut Session) {
    let Session::Host { door, server } = session else { return };
    if server.asked.is_empty() {
        return;
    }
    let name = s.settings.name();
    let me = (name.as_str(), place(s), s.abed.is_some());
    let out = steward::listen(door, server, &mut s.sim, Some(me));
    if out.save {
        save_soon(s);
    }
    out.deeds.into_iter().for_each(|deed| perform(s, deed));
}

/// The end of a written line.
pub fn send(s: &mut GameState) {
    let line = s.chat.take().unwrap_or_default();
    match line.trim().strip_prefix('/') {
        Some("") => {}
        Some(text) => command(s, text),
        None => {
            if !s.session.online() && !line.trim().is_empty() {
                return say(s, "", t("Nobody else is here. Commands begin with a slash."));
            }
            super::talk(s, &line);
        }
    }
}
