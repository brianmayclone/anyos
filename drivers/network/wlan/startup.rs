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
        // Includes B85B, which shares the BE vendor table but has no trial.
        _ => Startup::Disabled,
    }
}
