//! A visit to the game of others: the connection, the gate and which server
//! it is. Everything between the network and the words of the game.

use alloc::string::String;
use alloc::vec::Vec;

use super::access::Key;
use super::gate::{invited, Caller, Failed};
use super::keys;
use super::link::{Link, State};
use super::protocol::VERSION;

pub struct Visit {
    link: Link,
    caller: Caller,
    address: String,
    /// The key came with an invitation, so it is right from the start.
    pub invited: bool,
    noted: bool,
}

impl Visit {
    /// `text` is an address or an invitation. `trust` takes the server as it
    /// is now, even if it had another key before.
    pub fn begin(text: &str, name: &str, password: &str, trust: bool) -> Option<Visit> {
        let (address, key) = invited(text)?;
        let expected: Option<Key> = key.or_else(|| if trust { None } else { keys::known(address) });
        let (own, once) = (keys::own(keys::PLAYER)?, keys::fresh()?);
        let caller = Caller::new(own, once, VERSION, name, password, expected);
        Some(Visit { link: Link::call(address)?, caller, address: String::from(address), invited: key.is_some(), noted: false })
    }

    pub fn state(&self) -> State {
        self.link.state()
    }

    /// Whether the server has let us in.
    pub fn inside(&self) -> bool {
        self.caller.inside
    }

    pub fn read(&mut self) -> Result<Vec<u8>, Failed> {
        let plain = self.caller.receive(&self.link.read());
        if self.caller.inside && !core::mem::replace(&mut self.noted, true) {
            if let Some(key) = self.caller.server() {
                keys::remember(&self.address, &key);
            }
        }
        self.link.write(self.caller.out());
        plain
    }

    pub fn write(&mut self, bytes: &mut Vec<u8>) {
        self.caller.send(bytes);
        self.link.write(self.caller.out());
    }
}
