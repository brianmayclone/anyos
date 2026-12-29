// SPDX-License-Identifier: MIT
//! HDA command and response ring controls. All accesses are byte wide.

pub(crate) const REG_CORBCTL: u32 = 0x4c;
pub(crate) const REG_RIRBCTL: u32 = 0x5c;
pub(crate) const REG_RIRBSTS: u32 = 0x5d;
pub(crate) const RING_RUN: u8 = 1 << 1;

/// A latched response interrupt can block the next command ring start.
/// Discard it only after both DMA engines report stopped in the same poll.
pub(crate) fn stop_and_ack(mut read: impl FnMut(u32) -> u8, mut write: impl FnMut(u32, u8)) -> bool {
    write(REG_CORBCTL, 0);
    write(REG_RIRBCTL, 0);
    for _ in 0..1000 {
        let command = read(REG_CORBCTL);
        let response = read(REG_RIRBCTL);
        if (command | response) & RING_RUN == 0 {
            write(REG_RIRBSTS, 0x05);
            return true;
        }
        core::hint::spin_loop();
    }
    false
}
