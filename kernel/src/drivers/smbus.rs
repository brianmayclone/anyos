//! SMBus/I²C Host Controller driver.
//!
//! Supports Intel ICH/PCH SMBus (PCI class 0x0C, subclass 0x05) and
//! AMD FCH SMBus (same class/subclass). Provides byte, word, and block
//! data read/write operations using the host controller's I/O registers.
//!
//! The registers and the transfers are in smbus_host.rs.
//! Intel: I/O base from BAR4. AMD: from config offset 0x90 or BAR0.

use crate::arch::x86::port::{inb, outb};
use crate::drivers::pci::PciDevice;
use crate::sync::spinlock::Spinlock;

#[path = "smbus_host.rs"]
pub(crate) mod host;
use core::sync::atomic::{AtomicBool, Ordering};
use host::{Host, Io};

// Looks at the status before a transfer is given up. A look takes about a
// microsecond, the longest block four milliseconds. Keep it short: in VMs the
// SMBus may be missing, and every probe at boot waits that long.
const PATIENCE: u32 = 10_000;
/// The same for a thread that sleeps a millisecond between two looks
#[cfg(feature = "smbus-touchpad")]
const PATIENCE_ASLEEP: u32 = 60;

// ── Public Types ─────────────────────────────────────────────────────────────

/// Identifies the vendor of the detected SMBus host controller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmBusVendor {
    Intel,
    Amd,
}

/// SMBus host controller state.
pub struct SmBusController {
    address: (u8, u8, u8),
    /// I/O base port for the SMBus registers.
    pub base_port: u16,
    /// Controller vendor (affects which config register to read the base from).
    pub vendor: SmBusVendor,
}

/// Global singleton SMBus controller, initialised by `init()`.
static SMBUS: Spinlock<Option<SmBusController>> = Spinlock::new(None);

// ── Initialization ────────────────────────────────────────────────────────────

pub fn owns(pci: &PciDevice) -> bool {
    SMBUS.lock().as_ref().is_some_and(|bus| bus.address == (pci.bus, pci.device, pci.function))
}

/// Find an SMBus controller in the PCI device list (class 0x0C / subclass 0x05)
/// and record its I/O base port.
///
/// Must be called after `drivers::pci::scan_all()`.
pub fn init(pci_devices: &[PciDevice]) {
    if SMBUS.lock().is_some() { return; }
    for dev in pci_devices {
        if dev.class_code != 0x0C || dev.subclass != 0x05 {
            continue;
        }

        // Determine vendor and I/O base address.
        // Intel: I/O BAR is BAR4 (offset 0x20 in config space); lower bits are BAR type flags.
        // AMD:   I/O BAR is BAR0 or from config offset 0x90.
        let (base_port, vendor) = if dev.vendor_id == 0x8086 {
            // Intel: BAR4 (bars[4]) holds the I/O base; mask off lower 4 bits (I/O BAR flags)
            let raw_bar = dev.bars[4];
            if raw_bar & 1 == 0 || raw_bar > 0xffff { continue; }
            let port = (raw_bar & 0xFFFC) as u16;
            crate::serial_verbose_println!(
                "  SMBus: Intel ICH/PCH at {:02x}:{:02x}.{} I/O={:#06x}",
                dev.bus,
                dev.device,
                dev.function,
                port
            );
            (port, SmBusVendor::Intel)
        } else if dev.vendor_id == 0x1022 || dev.vendor_id == 0x1002 {
            // AMD/ATI: read from config offset 0x90 (or BAR0)
            let cfg90 =
                crate::drivers::pci::pci_config_read32(dev.bus, dev.device, dev.function, 0x90);
            let port_cfg = (cfg90 & 0xFFFC) as u16;
            // If config 0x90 looks like a valid I/O port, use it; otherwise fall back to BAR0
            let port = if cfg90 != u32::MAX && port_cfg > 0x100 {
                port_cfg
            } else {
                if dev.bars[0] & 1 == 0 || dev.bars[0] > 0xffff { continue; }
                (dev.bars[0] & 0xFFFC) as u16
            };
            crate::serial_verbose_println!(
                "  SMBus: AMD FCH at {:02x}:{:02x}.{} I/O={:#06x}",
                dev.bus,
                dev.device,
                dev.function,
                port
            );
            (port, SmBusVendor::Amd)
        } else {
            // The PCI class alone does not specify a register layout.
            continue;
        };

        if base_port == 0 {
            crate::serial_verbose_println!("  SMBus: I/O base is 0, skipping");
            continue;
        }

        let mut guard = SMBUS.lock();
        *guard = Some(SmBusController { base_port, vendor, address: (dev.bus, dev.device, dev.function) });
        crate::serial_verbose_println!(
            "[OK] SMBus host controller initialized at {:#06x}",
            base_port
        );
        return;
    }

    crate::serial_verbose_println!("  SMBus: no host controller found");
}

// ── Public API ────────────────────────────────────────────────────────────────

pub(crate) struct Ports {
    base: u16,
    left: u32,
    rest: fn(),
}
impl Io for Ports {
    fn read(&mut self, register: u16) -> u8 {
        unsafe { inb(self.base + register) }
    }
    fn write(&mut self, register: u16, value: u8) {
        unsafe { outb(self.base + register, value) }
    }
    fn wait(&mut self) -> bool {
        (self.rest)();
        self.left = self.left.saturating_sub(1);
        self.left != 0
    }
}

/// One transfer at a time, with interrupts on: a block takes milliseconds.
static TAKEN: AtomicBool = AtomicBool::new(false);
struct Turn;
impl Drop for Turn {
    fn drop(&mut self) {
        TAKEN.store(false, Ordering::Release);
    }
}
fn turn(rest: fn(), tries: u32) -> Option<Turn> {
    for _ in 0..tries {
        if !TAKEN.swap(true, Ordering::Acquire) {
            return Some(Turn);
        }
        rest();
    }
    // Its owner may wait for the very processor that asks here.
    None
}

fn on<R>(rest: fn(), looks: u32, tries: u32, transfer: impl FnOnce(&mut Host<Ports>) -> Option<R>) -> Option<R> {
    let (base, intel) = SMBUS.lock().as_ref().map(|bus| (bus.base_port, bus.vendor == SmBusVendor::Intel))?;
    let _turn = turn(rest, tries)?;
    transfer(&mut Host { io: &mut Ports { base, left: looks, rest }, intel })
}
/// None if there is no controller, too.
pub(crate) fn with<R>(transfer: impl FnOnce(&mut Host<Ports>) -> Option<R>) -> Option<R> {
    on(core::hint::spin_loop, PATIENCE, 200_000, transfer)
}
/// For threads. `rest` sleeps for a millisecond.
#[cfg(feature = "smbus-touchpad")]
pub(crate) fn with_rest<R>(rest: fn(), transfer: impl FnOnce(&mut Host<Ports>) -> Option<R>) -> Option<R> {
    on(rest, PATIENCE_ASLEEP, PATIENCE_ASLEEP, transfer)
}

/// Sends `cmd` to the device at `addr` and reads one byte back.
/// None if the bus is busy, the device does not answer, or it takes too long.
pub fn read_byte(addr: u8, cmd: u8) -> Option<u8> {
    with(|bus| bus.read_byte(addr, cmd))
}

/// Sends `cmd` and `value` to the device at `addr`. True on success.
pub fn write_byte(addr: u8, cmd: u8, value: u8) -> bool {
    with(|bus| bus.write_byte(addr, cmd, value)).is_some()
}

/// Reads two bytes from register `cmd`, the lower one first.
pub fn read_word(addr: u8, cmd: u8) -> Option<u16> {
    with(|bus| bus.read_word(addr, cmd))
}

/// Reads up to 32 bytes from register `cmd`. The device says how many there
/// are. Returns the number of bytes written into `buf`.
pub fn read_block(addr: u8, cmd: u8, buf: &mut [u8]) -> Option<usize> {
    with(|bus| bus.read_block(addr, cmd, buf))
}

/// Writes 1 to 32 bytes to register `cmd`. True on success.
pub fn write_block(addr: u8, cmd: u8, bytes: &[u8]) -> bool {
    with(|bus| bus.write_block(addr, cmd, bytes)).is_some()
}

/// Only the address, for writing. True if a device is there.
pub fn quick_write(addr: u8) -> bool {
    with(|bus| bus.quick_write(addr)).is_some()
}
