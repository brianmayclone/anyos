// SPDX-License-Identifier: MIT
//! Waking a PCI function, by the power management chapter of the PCI specification.

/// What a function forgets while it sleeps or is reset
pub(super) const PLACES: [u8; 9] = [0x0c, 0x10, 0x14, 0x18, 0x1c, 0x20, 0x24, 0x30, 0x3c];

/// `at`: its power management capability. `access` reads and writes like `config_access`.
/// Returns its state before and after, where 0 is awake. Many wake up without their
/// addresses, so they get them again.
pub(super) fn wake(at: u8, access: impl Fn(u8, u8, Option<u32>) -> Option<u32>, wait: impl Fn(u32)) -> (u32, u32) {
    let read = |o, w| access(o, w, None).unwrap_or(u32::MAX);
    let state = read(at + 4, 2);
    if state & 3 == 0 {
        return (0, 0);
    }
    let (command, kept) = (read(4, 2), PLACES.map(|o| (o, read(o, 4))));
    // Writing bit 15 would clear a wake event.
    access(at + 4, 2, Some(state & !0x8003));
    wait(20);
    for (o, v) in kept {
        if read(o, 4) != v {
            access(o, 4, Some(v));
        }
    }
    access(4, 2, Some(command));
    (state & 3, read(at + 4, 2) & 3)
}
