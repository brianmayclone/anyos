//! The open door of a hosted game, and looking for such doors. Both stay in
//! the local network: calls and questions from outside get no answer.

use alloc::string::String;
use alloc::vec::Vec;

use anyos_std::net;

use super::link::{Link, State};
use super::protocol::{clip, MAGIC, PORT, VERSION};
use super::server::Server;
use crate::sim::{Effect, Sim};

/// Port that asks for games.
const ASKING: u16 = PORT + 1;
const NAME: usize = 40;

fn local([a, b, ..]: [u8; 4]) -> bool {
    matches!((a, b), (10 | 127, _) | (172, 16..=31) | (192, 168) | (169, 254))
}

fn head() -> Vec<u8> {
    let mut out = Vec::from(MAGIC.to_le_bytes());
    out.extend(VERSION.to_le_bytes());
    out
}

/// A hosted game: listens, answers questions and moves the bytes.
pub struct Door {
    listener: u32,
    asks: bool,
    title: String,
    links: Vec<Link>,
}

impl Door {
    pub fn open(title: &str) -> Option<Door> {
        let listener = net::tcp_listen(PORT, 8);
        if listener == u32::MAX {
            return None;
        }
        let asks = net::udp_bind(PORT) == 0;
        if asks {
            net::udp_set_opt(PORT, 2, 0);
        }
        Some(Door { listener, asks, title: String::from(clip(title, NAME)), links: Vec::new() })
    }

    /// Take new guests and pass on bytes in both directions.
    pub fn step(&mut self, server: &mut Server, sim: &mut Sim, hour: f32) -> Vec<Effect> {
        let mut effects = Vec::new();
        loop {
            let (socket, ip, _) = net::tcp_accept_nowait(self.listener);
            if socket == u32::MAX {
                break;
            }
            let link = if local(ip) && server.guests.len() < super::server::GUESTS { Link::take(socket) } else { None };
            match link {
                Some(link) => {
                    server.open(link.number());
                    self.links.push(link);
                }
                None => {
                    net::tcp_close(socket);
                }
            }
        }
        self.answer(server);
        self.links.retain(|link| {
            let number = link.number();
            let bytes = link.read();
            if !bytes.is_empty() {
                effects.extend(server.receive(number, &bytes, sim, hour));
            }
            let Some(guest) = server.guests.iter_mut().find(|g| g.link == number) else { return false };
            if let Some(why) = guest.gone {
                anyos_std::println!("forger: guest {} dropped: {}", guest.id, why);
                let mut last = super::protocol::ToGuest::Refused(String::from(why)).encode();
                link.write(&mut last);
                server.close(number);
                return false;
            }
            link.write(&mut guest.out);
            guest.waiting = link.waiting();
            if link.state() == State::Lost {
                server.close(number);
                return false;
            }
            true
        });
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
                out.extend(self.title.bytes());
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
