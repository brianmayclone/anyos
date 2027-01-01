// SPDX-License-Identifier: MIT
//! A vendor PCI match alone never authorizes a station to start.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Startup {
    Disabled,
    Trial,
    Automatic,
}

pub fn policy(vendor: u16, device: u16) -> Startup {
    match (vendor, device) {
        // Only the RTL8922AE has passed association and data transfer on hardware.
        (0x10ec, 0x8922) => Startup::Automatic,
        (0x10ec, 0xb852 | 0xc852) => Startup::Trial,
        // RTL8821CE, RTL8822BE and RTL8822CE, never run on a card so far.
        (0x10ec, 0xb821 | 0xc821 | 0xb822 | 0xc822 | 0xc82f) => Startup::Trial,
        // RTL8723DE, RTL8851BE, RTL8852AE and RTL8852BTE, never run on a card either.
        (0x10ec, 0xd723 | 0xb851 | 0x8852 | 0xa85a | 0xb520) => Startup::Trial,
        // Includes B85B, which shares the BE vendor table but has no trial.
        _ => Startup::Disabled,
    }
}
