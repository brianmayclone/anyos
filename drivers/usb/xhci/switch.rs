//! Sockets that two controllers share.
//!
//! In chipsets of Intel from 2012 to 2015 a socket can belong to EHCI until the
//! system hands it to xHCI. Four registers in the PCI settings of xHCI do
//! that, see the data sheets of the 7, 8 and 9 series (xHCI, D0h to DCh).

const USB2: u8 = 0xd0;
const USB2_MASK: u8 = 0xd4;
const USB3: u8 = 0xd8;
const USB3_MASK: u8 = 0xdc;

const SONY: u16 = 0x104d;

/// Whether the registers exist: in chipsets of Intel that also show an EHCI
/// controller. Those since 2015 have none, and there the addresses mean
/// something else. One series of Sony notebooks starts by itself after it was
/// shut down if the sockets were switched, it stays as it is.
pub fn shared(vendor: u16, board: Option<[u16; 2]>, mut others: impl Iterator<Item = (u16, [u8; 3])>) -> bool {
    vendor == 0x8086 && board != Some([SONY, 0x90a8]) && others.any(|other| other == (0x8086, [0x0c, 3, 0x20]))
}

/// Give all sockets to xHCI that the board allows, once it runs. Until then
/// EHCI serves them. True if something changed.
pub fn take(mut read: impl FnMut(u8) -> u32, mut write: impl FnMut(u8, u32)) -> bool {
    let mut changed = false;
    // USB 3 first, so that a fast device does not start as a slow one.
    let mut one = |register, mask| {
        let (before, allowed) = (read(register), read(mask));
        if before != u32::MAX && allowed != u32::MAX && before | allowed != before {
            write(register, before | allowed);
            changed = true;
        }
    };
    one(USB3, USB3_MASK);
    one(USB2, USB2_MASK);
    changed
}
