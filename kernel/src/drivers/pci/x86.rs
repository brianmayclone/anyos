//! PCI configuration space of a PC through its two ports, see `arm.rs` for
//! ARM64. The callers hold no lock, `access` runs under `CONFIG_ACCESS`.
use super::{PciDevice, CONFIG_ACCESS};
use crate::arch::x86::port::{inb, inl, inw, outb, outl, outw};
use alloc::vec::Vec;

/// PCI configuration address port (write bus/device/function/register here).
const PCI_CONFIG_ADDRESS: u16 = 0x0CF8;
/// PCI configuration data port (read/write the selected register here).
const PCI_CONFIG_DATA: u16 = 0x0CFC;

/// Build PCI config address: enable bit | bus | device | function | register (dword-aligned)
fn address(bus: u8, device: u8, function: u8, offset: u8) -> u32 {
    0x8000_0000
        | ((bus as u32) << 16)
        | ((device as u32) << 11)
        | ((function as u32) << 8)
        | ((offset as u32) & 0xFC)
}

#[inline(always)]
pub(super) fn read32(bus: u8, device: u8, function: u8, offset: u8) -> u32 {
    let _guard = CONFIG_ACCESS.lock();
    let address = address(bus, device, function, offset);
    unsafe {
        outl(PCI_CONFIG_ADDRESS, address);
        inl(PCI_CONFIG_DATA)
    }
}

#[inline(always)]
pub(super) fn write32(bus: u8, device: u8, function: u8, offset: u8, value: u32) {
    let _guard = CONFIG_ACCESS.lock();
    let address = address(bus, device, function, offset);
    unsafe {
        outl(PCI_CONFIG_ADDRESS, address);
        outl(PCI_CONFIG_DATA, value);
    }
}

/// The caller has checked the place and holds the lock.
#[inline(always)]
pub(super) fn access(bus: u8, device: u8, function: u8, offset: u8, width: u8, write: Option<u32>) -> Option<u32> {
    let port = PCI_CONFIG_DATA + u16::from(offset & 3);
    unsafe {
        outl(PCI_CONFIG_ADDRESS, address(bus, device, function, offset));
        match (width, write) {
            (1, Some(v)) => outb(port, v as u8),
            (2, Some(v)) => outw(port, v as u16),
            (4, Some(v)) => outl(port, v),
            (1, None) => return Some(u32::from(inb(port))),
            (2, None) => return Some(u32::from(inw(port))),
            (4, None) => return Some(inl(port)),
            _ => unreachable!(),
        }
    }
    Some(0)
}

/// Every bus may be asked.
#[inline(always)]
pub(super) fn reachable(_bus: u8, _known: &[PciDevice]) -> bool {
    true
}

/// The firmware has given out the addresses.
#[inline(always)]
pub(super) fn configure(_devices: &mut Vec<PciDevice>) {}
