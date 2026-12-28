//! Addresses of devices at UHCI, OHCI and EHCI, and the way to each of them.
//!
//! A computer has several of these controllers, a chipset of 2009 for example
//! two EHCI and eight UHCI. The address alone tells which one to ask.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Route {
    /// Which controller of its type
    pub host: u8,
    /// EHCI only speaks high speed itself. A slower device behind a high speed
    /// hub is reached through the translator in this hub, at this port (EHCI
    /// 1.0, 3.6 and 4.12). Hub 0 = none needed.
    pub hub: u8,
    pub port: u8,
}

/// One entry for each address. Address 0 is the device that is being set up.
/// The three types share the table, so an address is never used twice.
pub struct Routes {
    of: [Option<Route>; 128],
    last: u8,
}

impl Routes {
    pub const fn new() -> Self {
        Self { of: [None; 128], last: 0 }
    }
    pub fn of(&self, address: u8) -> Option<Route> {
        *self.of.get(usize::from(address))?
    }
    /// The next device is at a socket of the controller itself.
    pub fn root(&mut self, host: u8) {
        self.of[0] = Some(Route { host, hub: 0, port: 0 });
    }
    /// The next device is at `port` of a hub. False if the hub is unknown.
    pub fn behind(&mut self, hub: u8, port: u8, hub_is_fast: bool, device_is_fast: bool) -> bool {
        self.of[0] = self.of(hub).filter(|_| hub != 0).map(|above| match (hub_is_fast, device_is_fast) {
            (true, false) => Route { hub, port, ..above },
            (true, true) => Route { hub: 0, port: 0, ..above },
            // A slow hub is itself behind the translator that its devices use.
            (false, _) => above,
        });
        self.of[0].is_some()
    }
    /// A free address. One that was given back is used as late as possible.
    pub fn free(&mut self, taken: impl Fn(u8) -> bool) -> Option<u8> {
        let first = self.last % 127 + 1;
        let address = (first..=127).chain(1..first).find(|&a| self.of[usize::from(a)].is_none() && !taken(a))?;
        self.last = address;
        Some(address)
    }
    /// The device that is being set up gets this address.
    pub fn settle(&mut self, address: u8) {
        let new = self.of[0];
        if let Some(entry) = self.of.get_mut(usize::from(address)) {
            *entry = new;
        }
    }
    pub fn forget(&mut self, address: u8) {
        if let Some(entry) = self.of.get_mut(usize::from(address)) {
            *entry = None;
        }
    }
}
