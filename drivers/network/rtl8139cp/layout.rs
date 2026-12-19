// SPDX-License-Identifier: MIT
//! C+ descriptors include the FCS in the receive length.
pub(super) const OWN: u32 = 1 << 31;
pub(super) const FRAME: u32 = 3 << 28;
pub(super) const BUFFER: u32 = 2048;

pub(super) fn io_base(vendor: u16, device: u16, rev: u8, bar: u32) -> Option<u16> {
    if (vendor, device) != (0x10ec, 0x8139) || rev < 0x20 || rev == 0xff {
        return None;
    }
    // A native I/O BAR must cover the whole 256-byte register bank.
    (bar & 0xffff00ff == 1 && bar > 0xff).then_some((bar & !3) as u16)
}

pub(super) fn received(status: u32) -> Option<usize> {
    let len = status & 0x1fff;
    if status & (OWN | FRAME | (1 << 20)) != FRAME || !(18..=BUFFER).contains(&len) {
        return None;
    }
    Some((len - 4) as usize)
}
