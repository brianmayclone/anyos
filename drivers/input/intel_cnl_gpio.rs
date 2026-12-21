//! Cannon Lake-LP (INT34BB) physical GPIO groups in ACPI memory order.
//! Group layout and register offsets verified against Linux
//! drivers/pinctrl/intel/pinctrl-cannonlake.c (cnllp_communities).
//! SPI, virtual GPIO, JTAG and HVCMOS are never input candidates.

pub(super) const GROUPS: [&[(u16, u32)]; 3] = [
    &[(0, 25), (32, 26), (64, 8)],       // A, B, G
    &[(96, 25), (128, 24), (160, 24)],  // D, F, H
    &[(256, 24), (288, 24)],            // C, E
];
