//! Orders and commands at a server with a door: who may give them, and what
//! they do to the people there.

use alloc::string::String;
use alloc::vec::Vec;

use super::access::same;
use super::commands::{self, Command, Deed, Host, Rank};
use super::lan::Door;
use super::orders::Order;
use super::server::{Notice, Server, HOST};
use super::telling::{line, Cue, Line};
use crate::sim::Sim;

/// What the program has to do after the commands of guests.
#[derive(Default)]
pub struct Outcome {
    pub deeds: Vec<Deed>,
    pub save: bool,
}

/// Carry out an order about people. False if there is nobody by that name.
/// `Say` and `Who` are answered by whoever has a place for the answer.
pub fn manage(order: &Order, door: &mut Door, server: &mut Server) -> bool {
    match order {
        Order::Kick(name) => server.dismiss(name, "You were sent away."),
        Order::Ban(name) => {
            server.dismiss(name, "You are banned from this server.");
            door.members(|a| a.ban(name, true))
        }
        Order::Pardon(name) => door.members(|a| a.ban(name, false)),
        Order::Forget(name) => door.members(|a| a.forget(name)),
        Order::Trust(name) => door.members(|a| a.trust(name, true)),
        Order::Distrust(name) => door.members(|a| a.trust(name, false)),
        Order::Say(_) | Order::Who | Order::Stop | Order::Save => true,
    }
}

/// Everybody who is there, in one line.
pub fn present(server: &Server) -> Line {
    let names: Vec<&str> = server.host.as_deref().into_iter().chain(server.guests.iter().filter_map(|g| g.name.as_deref())).collect();
    line("Here: {}").name(names.join(", "))
}

/// An order that somebody in the game gave. `rank` is that of `from`.
pub fn order(order: &Order, rank: Rank, from: &str, door: &mut Door, server: &mut Server) -> Line {
    match order {
        Order::Who => return present(server),
        Order::Say(text) => {
            server.say(from, text);
            server.news.push((String::from(from), Notice::Said(text.clone())));
            return line("Everybody reads it.");
        }
        Order::Save => return line("The world is being saved."),
        Order::Stop => return line("Only a server without a window is ended like this."),
        // Those who are trusted cannot turn against each other.
        Order::Kick(name) | Order::Ban(name) | Order::Forget(name) if rank < Rank::Owner && door.trusts(name) => {
            return line("Only the owner may do this.");
        }
        _ => {}
    }
    line(if manage(order, door, server) { "Done." } else { "There is no player by that name." })
}

/// Commands that guests have sent.
pub fn listen(door: &mut Door, server: &mut Server, sim: &mut Sim, host: Option<(&str, crate::math::V3, bool)>) -> Outcome {
    let mut out = Outcome::default();
    for (who, text) in core::mem::take(&mut server.asked) {
        // The name that was proven at the gate counts, not the shown one.
        let Some(name) = server.guests.iter().find(|g| g.id == who && g.gone.is_none()).and_then(|g| g.proven()).map(String::from) else { continue };
        let rank = if door.trusts(&name) { Rank::Trusted } else { Rank::Anybody };
        let answer = match commands::read(&text, &|_| None) {
            Err(fault) => fault,
            Ok(c) if c.rank() > rank => line(if c.rank() == Rank::Owner { "Only the owner may do this." } else { "The owner has to trust you first: /trust with your name." }),
            Ok(Command::Order(o)) => {
                out.save |= o == Order::Save;
                order(&o, rank, &name, door, server)
            }
            Ok(command) => {
                let host = host.map(|(name, at, lies)| Host { name, at, lies });
                let (answer, deed) = commands::carry_out(&command, who, host, sim, Some(server));
                out.deeds.extend(deed);
                answer
            }
        };
        if rank == Rank::Trusted {
            // Without what was said, talk is private.
            anyos_std::println!("forger: {} used /{}", name, text.split_whitespace().next().unwrap_or(""));
        }
        server.cue(Some(who), &Cue::Say("".into(), answer));
    }
    out
}

/// A command of the player at the hosting machine, who owns the game.
pub fn own(command: &Command, name: &str, at: crate::math::V3, lies: bool, door: &mut Door, server: &mut Server, sim: &mut Sim) -> (Line, Option<Deed>) {
    match command {
        // The door knows its host by a name of their own.
        Command::Order(Order::Kick(who) | Order::Ban(who)) if same(who, name) => (line("This is you."), None),
        Command::Order(o) => (order(o, Rank::Owner, name, door, server), None),
        _ => commands::carry_out(command, HOST, Some(Host { name, at, lies }), sim, Some(server)),
    }
}
