// SPDX-License-Identifier: MIT
//! A request to try one wireless adapter on the next boot. Consume it before
//! matching hardware so a missing card or an interrupted start cannot replay it.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Adapter {
    pub at: [u8; 3],
    pub revision: u8,
    pub ids: [u16; 4],
}

impl Adapter {
    pub fn record(self) -> [u8; 16] {
        let mut bytes = *b"WIF1............";
        bytes[4..7].copy_from_slice(&self.at);
        bytes[7] = self.revision;
        for (pair, id) in bytes[8..].chunks_exact_mut(2).zip(self.ids) {
            pair.copy_from_slice(&id.to_le_bytes());
        }
        bytes
    }
}

pub fn take(
    request: &[u8],
    clear: impl FnOnce() -> bool,
    allowed: bool,
    mut devices: impl Iterator<Item = Adapter>,
) -> Option<Adapter> {
    if request.is_empty() || !clear() || !allowed {
        return None;
    }
    devices.find(|card| card.record() == request)
}

/// There is a single station slot across all built-in radio drivers.
pub fn permitted(chosen: Option<Adapter>, card: Option<Adapter>, otherwise: bool) -> bool {
    match chosen {
        Some(_) => chosen == card,
        None => otherwise,
    }
}
