//! A visit to the game of others: the connection, the gate and which server
//! it is. Everything between the network and the words of the game.

use alloc::string::String;
use alloc::vec::Vec;

use super::access::Key;
use super::gate::{invited, Caller, Failed};
use super::keys;
use super::link::{Link, State};
use super::protocol::VERSION;
use super::retry::{Next, Retry};

pub struct Visit {
    link: Link,
    caller: Caller,
    address: String,
    /// The key came with an invitation, so it is right from the start.
    pub invited: bool,
    noted: bool,
    /// Whether we have been in the world, so that it is worth to call again.
    pub played: bool,
    retry: Retry,
    /// When `read` was called last.
    then: u32,
}

/// What a look at the connection brought.
pub enum Came {
    Bytes(Vec<u8>),
    /// The connection broke, and the next attempt follows by itself.
    Broke,
    /// Still broken.
    Nothing,
    /// A new connection is on its way, greet again.
    Again,
    Failed(Failed),
    /// Broken for good, or nobody answered at all.
    Gone,
}

impl Visit {
    /// `text` is an address or an invitation. `trust` takes the server as it
    /// is now, even if it had another key before.
    pub fn begin(text: &str, name: &str, password: &str, trust: bool) -> Option<Visit> {
        let (address, key) = invited(text)?;
        let expected: Option<Key> = key.or_else(|| if trust { None } else { keys::known(address) });
        let (own, once) = (keys::own(keys::PLAYER)?, keys::fresh()?);
        let caller = Caller::new(own, once, VERSION, name, password, expected);
        Some(Visit { link: Link::call(address)?, caller, address: String::from(address), invited: key.is_some(), noted: false,
            played: false, retry: Retry::new(text, password), then: anyos_std::sys::uptime_ms() })
    }

    /// Whether the server has let us in.
    pub fn inside(&self) -> bool {
        self.caller.inside
    }

    /// See what came in. `name` is needed to call again.
    pub fn read(&mut self, name: &str) -> Came {
        let now = anyos_std::sys::uptime_ms();
        let dt = (now.wrapping_sub(self.then) as f32 / 1000.0).min(1.0);
        self.then = now;
        if self.retry.broken() {
            return if self.retry.step(dt) == Next::Call { self.call(name) } else { Came::Nothing };
        }
        let bytes = self.link.read();
        let silent = self.caller.inside && self.retry.holds(!bytes.is_empty(), dt);
        let plain = self.caller.receive(&bytes);
        if self.caller.inside && !core::mem::replace(&mut self.noted, true) {
            if let Some(key) = self.caller.server() {
                keys::remember(&self.address, &key);
            }
        }
        self.link.write(self.caller.out());
        match plain {
            // The last words of the server count, even if it is gone by now.
            Ok(plain) if !plain.is_empty() => Came::Bytes(plain),
            Ok(_) if self.link.state() != State::Lost && !silent => Came::Bytes(Vec::new()),
            Err(why) if why != Failed::Broken || !self.played => Came::Failed(why),
            _ => self.lost(),
        }
    }

    fn lost(&mut self) -> Came {
        match self.played && self.retry.lost() {
            true if self.retry.first() => Came::Broke,
            true => Came::Nothing,
            false => Came::Gone,
        }
    }

    fn call(&mut self, name: &str) -> Came {
        let (address, password) = (self.retry.address.clone(), self.retry.password.clone());
        let Some(fresh) = Visit::begin(&address, name, &password, false) else { return self.lost() };
        self.link = fresh.link;
        self.caller = fresh.caller;
        Came::Again
    }

    pub fn write(&mut self, bytes: &mut Vec<u8>) {
        self.caller.send(bytes);
        self.link.write(self.caller.out());
    }
}
