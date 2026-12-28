//! The open door of a hosted game, and looking for such doors. Questions are
//! only answered in the local network, and so are calls, unless the rules of
//! the server open it to the internet.

use alloc::string::String;
use alloc::vec::Vec;

use anyos_std::net;

use super::link::{Link, State};
use super::access::{Access, Ip, Key};
use super::gate::{tidy, Keeper, Passed};
use super::keys;
use super::protocol::{clip, MAGIC, PORT, VERSION};
use super::rules::{members, write_members, Rules};
use super::server::Server;
use crate::saver;
use crate::sim::{Effect, Sim};
use crate::survival::STEP;

/// Port that asks for games.
const ASKING: u16 = PORT + 1;
const NAME: usize = 40;

pub fn local([a, b, ..]: [u8; 4]) -> bool {
    matches!((a, b), (10 | 127, _) | (172, 16..=31) | (192, 168) | (169, 254))
}

fn head() -> Vec<u8> {
    let mut out = Vec::from(MAGIC.to_le_bytes());
    out.extend(VERSION.to_le_bytes());
    out
}

/// A hosted game: listens, lets people in through the gate, answers questions
/// and moves the bytes.
pub struct Door {
    listener: u32,
    asks: bool,
    rules: Rules,
    own: Key,
    access: Access,
    /// File with the names of this world.
    names: String,
    /// The names changed and are not on the disk yet.
    unsaved: bool,
    links: Vec<(Link, Keeper)>,
    /// Steps since the door opened. The clock of the system starts over
    /// after some weeks, and servers run longer.
    steps: u64,
}

impl Door {
    /// `names` is the file that tells whose name is whose.
    pub fn open(rules: Rules, names: &str, host: Option<&str>) -> Option<Door> {
        let own = keys::own(keys::SERVER)?;
        let listener = net::tcp_listen(rules.port, 16);
        if listener == u32::MAX {
            return None;
        }
        // Questions always go to the usual port.
        let asks = rules.shown && rules.port == PORT && net::udp_bind(PORT) == 0;
        if asks {
            net::udp_set_opt(PORT, 2, 0);
        }
        let mut access = Access::new(rules.limits.clone(), members(&keys::read(names).unwrap_or_default()));
        access.reserved = host.map(tidy);
        Some(Door { listener, asks, rules, own, access, names: String::from(names), unsaved: false, links: Vec::new(), steps: 0 })
    }

    /// What others need to know this server by.
    pub fn key(&self) -> Key {
        libnoise::public(&self.own)
    }

    /// Keep somebody out, let them in again, or free a name.
    pub fn members(&mut self, change: impl FnOnce(&mut Access) -> bool) -> bool {
        let changed = change(&mut self.access);
        self.unsaved |= changed;
        changed
    }

    /// Whether the player with this name may use commands.
    pub fn trusts(&self, name: &str) -> bool {
        self.access.trusts(name)
    }

    /// Write the names now, before the game ends.
    pub fn flush(&self) {
        if self.unsaved {
            keys::keep(&self.names, &write_members(&self.access.members));
        }
    }

    fn accept(&mut self, now: u64) {
        // No more than a few at once, the game goes on in between.
        for _ in 0..8 {
            let (socket, ip, _) = net::tcp_accept_nowait(self.listener);
            if socket == u32::MAX {
                break;
            }
            let open: Vec<Ip> = self.links.iter().map(|(_, k)| k.ip).collect();
            let welcome = (self.rules.internet || local(ip)) && self.access.call(ip, &open, now).is_ok();
            let once = if welcome { keys::fresh() } else { None };
            match once.and_then(|once| Some((Link::take(socket)?, once))) {
                Some((link, once)) => self.links.push((link, Keeper::new(ip, self.own, once, VERSION))),
                None => {
                    net::tcp_close(socket);
                }
            }
        }
    }

    /// Take new guests and pass on bytes in both directions.
    pub fn step(&mut self, server: &mut Server, sim: &mut Sim, hour: f32) -> Vec<Effect> {
        self.steps += 1;
        let now = self.steps / 60;
        let mut effects = Vec::new();
        self.accept(now);
        self.answer(server);
        let mut replaced = Vec::new();
        if self.unsaved {
            // The disk may be slow, the game does not wait for it.
            self.unsaved = !saver::begin_text(keys::keep, &self.names, write_members(&self.access.members));
        }
        let known = self.access.members.len();
        let Door { links, access, rules, .. } = self;
        links.retain_mut(|(link, keeper)| {
            let number = link.number();
            let bytes = link.read();
            let playing = server.guests.len() + server.host.is_some() as usize;
            let mut plain = Vec::new();
            if !bytes.is_empty() {
                match keeper.receive(&bytes, &rules.title, rules.secret.as_ref(), access, playing, now) {
                    Passed::Bytes(bytes) => plain = bytes,
                    Passed::In { name, rest, .. } => {
                        replaced.extend(server.enter(number, &name));
                        plain = rest;
                    }
                    Passed::Out(why) => {
                        let [a, b, c, d] = keeper.ip;
                        anyos_std::println!("forger: {}.{}.{}.{} turned away: {}", a, b, c, d, why);
                        link.write(keeper.out());
                        server.close(number);
                        return false;
                    }
                }
            }
            if keeper.name().is_none() {
                link.write(keeper.out());
                return link.state() != State::Lost && !keeper.wait(STEP);
            }
            if !plain.is_empty() {
                effects.extend(server.receive(number, &plain, sim, hour));
            }
            let Some(guest) = server.guests.iter_mut().find(|g| g.link == number) else { return false };
            if let Some(why) = guest.gone {
                anyos_std::println!("forger: guest {} dropped: {}", guest.id, why);
                keeper.send(&mut super::protocol::ToGuest::Refused(String::from(why)).encode());
                link.write(keeper.out());
                server.close(number);
                return false;
            }
            keeper.send(&mut guest.out);
            link.write(keeper.out());
            guest.waiting = link.waiting();
            if link.state() == State::Lost {
                server.close(number);
                return false;
            }
            true
        });
        links.retain(|(link, _)| !replaced.contains(&link.number()));
        self.unsaved |= self.access.members.len() != known;
        effects
    }

    fn answer(&self, server: &Server) {
        let mut buf = [0u8; 64];
        for _ in 0..8 {
            if !self.asks {
                return;
            }
            let n = net::udp_recvfrom(PORT, &mut buf);
            if n == u32::MAX || n < 8 {
                return;
            }
            let ip = [buf[0], buf[1], buf[2], buf[3]];
            let port = u16::from_le_bytes([buf[4], buf[5]]);
            if local(ip) && port == ASKING && buf[8..].starts_with(&head()) {
                let mut out = head();
                out.push((server.guests.len() + server.host.is_some() as usize) as u8);
                out.extend(clip(&self.rules.title, NAME).bytes());
                net::udp_sendto(&ip, port, PORT, &out, 0);
            }
        }
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        net::tcp_close(self.listener);
        if self.asks {
            net::udp_unbind(PORT);
        }
    }
}

#[derive(Clone, PartialEq)]
pub struct Found {
    pub ip: [u8; 4],
    pub players: u8,
    pub title: String,
}

/// Looks for games as long as it lives.
pub struct Search {
    pub found: Vec<(Found, u32)>,
    asked: Option<u32>,
}

impl Search {
    pub fn new() -> Option<Search> {
        if net::udp_bind(ASKING) != 0 {
            return None;
        }
        net::udp_set_opt(ASKING, 1, 1);
        net::udp_set_opt(ASKING, 2, 0);
        Some(Search { found: Vec::new(), asked: None })
    }

    /// Ask every two seconds. True when the list changed.
    pub fn step(&mut self, now: u32) -> bool {
        if self.asked.is_none_or(|t| now.wrapping_sub(t) > 2000) {
            self.asked = Some(now);
            net::udp_sendto(&[255; 4], PORT, ASKING, &head(), 1);
            // The broadcast does not come back to this machine.
            net::udp_sendto(&[127, 0, 0, 1], PORT, ASKING, &head(), 0);
        }
        let before: Vec<Found> = self.found.iter().map(|(f, _)| f.clone()).collect();
        let mut buf = [0u8; 128];
        for _ in 0..16 {
            let n = net::udp_recvfrom(ASKING, &mut buf) as usize;
            if !(15..=buf.len()).contains(&n) || !buf[8..n].starts_with(&head()) {
                break;
            }
            let ip = [buf[0], buf[1], buf[2], buf[3]];
            let Ok(title) = core::str::from_utf8(&buf[15..n]) else { continue };
            if !local(ip) || title.len() > NAME || title.chars().any(char::is_control) {
                continue;
            }
            let found = Found { ip, players: buf[14], title: String::from(title) };
            self.found.retain(|(f, _)| f.ip != ip);
            if self.found.len() < 32 {
                self.found.push((found, now));
            }
        }
        self.found.retain(|(_, seen)| now.wrapping_sub(*seen) < 7000);
        self.found.sort_by_key(|(f, _)| f.ip);
        !self.found.iter().map(|(f, _)| f).eq(before.iter())
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        net::udp_unbind(ASKING);
    }
}
