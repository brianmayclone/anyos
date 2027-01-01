// SPDX-License-Identifier: MIT
//! Only the station worker registers this driver. A failed switch can leave
//! its offline interface registered because the primary cannot be removed.
use super::{microseconds, network, pause, Box, Card, NAME};

fn owned() -> bool {
    network::with_wifi(|driver| driver.name() == NAME).unwrap_or(false)
}

// The enable switch is reached by MAC through a registered interface.
// An offline radio cannot get to connect() to register its own card.
// Retry on idle polls if a different adapter currently owns the slot.
pub(super) fn restore_disabled(mac: [u8; 6]) {
    if network::with_wifi(|_| ()).is_none() {
        network::try_register_wifi(Box::new(Card(mac)));
    }
}

fn try_release(exiting: bool) -> bool {
    // A failed join can reach cleanup before acquiring the data slot.
    if !owned() {
        return true;
    }
    if crate::net::physical_wifi() && !network::select_wifi_primary(false) {
        return false;
    }
    // Settings can only re-enable a registered adapter. Leave the offline
    // slot visible until re-enable or final handover to another worker.
    if !exiting && network::with_wifi(|d| d.name() == NAME && !d.is_enabled()) == Some(true) {
        return true;
    }
    network::unregister_wifi(NAME);
    !owned()
}

pub(super) fn release() {
    let start = microseconds();
    while !try_release(false) && microseconds().wrapping_sub(start) < 500_000 {
        pause(1);
    }
}

// On exit there may never be another join. Keep LOCATION claimed until
// the offline interface is gone. The stop caller retains its own timeout.
pub(super) fn handover() {
    while !try_release(true) {
        pause(10);
    }
}
