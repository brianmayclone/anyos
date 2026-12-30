// SPDX-License-Identifier: MIT
//! Root ports use numbers 1 through 128. Removing a controller must never
//! renumber another controller or its attached devices.
pub(super) fn reserve(used: impl Iterator<Item = (u8, u8)>, count: u8) -> Option<u8> {
    if !(1..=32).contains(&count) {
        return None;
    }
    let mut occupied = 0u128;
    for (base, ports) in used {
        occupied |= ((1u128 << ports) - 1) << base;
    }
    let mask = (1u128 << count) - 1;
    (0..=128 - count).find(|base| occupied & (mask << base) == 0)
}
