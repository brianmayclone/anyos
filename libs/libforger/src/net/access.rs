//! Who may come in: how many at once, how many from one address, how often
//! somebody may guess the password, and whose name is whose. Rules only.

use alloc::string::String;
use alloc::vec::Vec;

pub type Ip = [u8; 4];
pub type Key = [u8; 32];

/// Addresses that are remembered at most; the oldest make room.
const KNOWN: usize = 4096;
/// Names that are kept at most.
pub const MEMBERS: usize = 10_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Limits {
    pub players: usize,
    pub per_address: usize,
    /// Wrong passwords before an address has to wait, and how long, in
    /// seconds. Every further round takes twice as long.
    pub tries: u32,
    pub wait: u64,
    /// New connections from one address per minute.
    pub calls: u32,
    /// Whether somebody without a name here may come.
    pub newcomers: bool,
}

impl Default for Limits {
    fn default() -> Self {
        Self { players: 8, per_address: 4, tries: 5, wait: 60, calls: 20, newcomers: true }
    }
}

/// Why somebody stays outside. The guest reads it, so it tells nothing that
/// helps with guessing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum No {
    Full,
    TooMany,
    Wait,
    Password,
    /// The name belongs to another key.
    Taken,
    Closed,
    Banned,
}

impl No {
    pub fn text(self) -> &'static str {
        match self {
            Self::Full => "The server is full.",
            Self::TooMany => "Too many connections from this address.",
            Self::Wait => "Too many attempts. Try again later.",
            Self::Password => "The password is wrong.",
            Self::Taken => "This name belongs to somebody else here.",
            Self::Closed => "This server takes no new players.",
            Self::Banned => "You are banned from this server.",
        }
    }
}

struct Visitor {
    ip: Ip,
    /// Wrong passwords since the last right one, and until when to wait.
    wrong: u32,
    until: u64,
    /// Calls within the present minute.
    minute: u64,
    calls: u32,
    seen: u64,
}

/// A name and the key it belongs to.
#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub name: String,
    pub key: Key,
    pub banned: bool,
    /// May use commands.
    pub trusted: bool,
}

#[derive(Default)]
pub struct Access {
    pub limits: Limits,
    pub members: Vec<Member>,
    /// Name of the player at the hosting machine.
    pub reserved: Option<String>,
    visitors: Vec<Visitor>,
}

/// Names that look the same are the same.
pub fn same(a: &str, b: &str) -> bool {
    a.chars().flat_map(char::to_lowercase).eq(b.chars().flat_map(char::to_lowercase))
}

impl Access {
    pub fn new(limits: Limits, members: Vec<Member>) -> Self {
        Self { limits, members, reserved: None, visitors: Vec::new() }
    }

    fn visitor(&mut self, ip: Ip, now: u64) -> &mut Visitor {
        let at = match self.visitors.iter().position(|v| v.ip == ip) {
            Some(at) => at,
            None => {
                if self.visitors.len() >= KNOWN {
                    // Who has to wait is forgotten last.
                    if let Some(old) = (0..self.visitors.len()).min_by_key(|&i| (self.visitors[i].until > now, self.visitors[i].seen)) {
                        self.visitors.swap_remove(old);
                    }
                }
                self.visitors.push(Visitor { ip, wrong: 0, until: 0, minute: now / 60, calls: 0, seen: now });
                self.visitors.len() - 1
            }
        };
        let v = &mut self.visitors[at];
        v.seen = now;
        v
    }

    /// Somebody calls, before anything was said. `open` holds the addresses
    /// of all connections there are, `now` counts seconds.
    pub fn call(&mut self, ip: Ip, open: &[Ip], now: u64) -> Result<(), No> {
        let (most, calls) = (self.limits.per_address, self.limits.calls);
        // Room for a few who have not said who they are.
        let full = open.len() >= self.limits.players + 4;
        let v = self.visitor(ip, now);
        if v.until > now {
            return Err(No::Wait);
        }
        if v.minute != now / 60 {
            (v.minute, v.calls) = (now / 60, 0);
        }
        v.calls += 1;
        match () {
            _ if v.calls > calls => Err(No::Wait),
            _ if open.iter().filter(|o| **o == ip).count() >= most => Err(No::TooMany),
            _ if full => Err(No::Full),
            _ => Ok(()),
        }
    }

    /// Somebody with a proven key wants in under a name. `right` tells
    /// whether the password fits, `playing` counts who is in the game.
    pub fn enter(&mut self, ip: Ip, key: Key, name: &str, right: bool, playing: usize, now: u64) -> Result<(), No> {
        let (tries, wait) = (self.limits.tries.max(1), self.limits.wait);
        let v = self.visitor(ip, now);
        // Several connections do not give more attempts.
        if v.until > now {
            return Err(No::Wait);
        }
        if !right {
            v.wrong += 1;
            if v.wrong % tries == 0 {
                v.until = now + (wait << (v.wrong / tries - 1).min(10));
            }
            return Err(No::Password);
        }
        v.wrong = 0;
        if self.members.iter().any(|m| m.key == key && m.banned) {
            return Err(No::Banned);
        }
        if playing >= self.limits.players {
            return Err(No::Full);
        }
        if self.reserved.as_ref().is_some_and(|r| same(r, name)) {
            return Err(No::Taken);
        }
        match self.members.iter().find(|m| same(&m.name, name)) {
            Some(m) if m.key == key => Ok(()),
            Some(_) => Err(No::Taken),
            None if !self.limits.newcomers || self.members.len() >= MEMBERS => Err(No::Closed),
            None => {
                self.members.push(Member { name: String::from(name), key, banned: false, trusted: false });
                Ok(())
            }
        }
    }

    /// Keep somebody out, or let them in again. False if nobody has the name.
    pub fn ban(&mut self, name: &str, banned: bool) -> bool {
        let Some(m) = self.members.iter_mut().find(|m| same(&m.name, name)) else { return false };
        m.banned = banned;
        true
    }

    /// Let somebody use commands, or no longer. Only a name with a key can be
    /// trusted, so nobody gets it by taking the name.
    pub fn trust(&mut self, name: &str, trusted: bool) -> bool {
        let Some(m) = self.members.iter_mut().find(|m| same(&m.name, name)) else { return false };
        m.trusted = trusted;
        true
    }

    pub fn trusts(&self, name: &str) -> bool {
        self.members.iter().any(|m| m.trusted && !m.banned && same(&m.name, name))
    }

    /// Free a name, for somebody who lost the key.
    pub fn forget(&mut self, name: &str) -> bool {
        let before = self.members.len();
        self.members.retain(|m| m.banned || !same(&m.name, name));
        self.members.len() < before
    }
}
