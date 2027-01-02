//! PCI bus enumeration and configuration space access.
//!
//! Scans all 256 PCI buses to discover devices, reads their BARs and capabilities,
//! and provides lookup functions by class/subclass or vendor/device ID.

use crate::arch::x86::port::{inb, inl, inw, outb, outl, outw};
use crate::sync::spinlock::Spinlock;
use alloc::vec::Vec;

mod aspm;
mod awake;

/// PCI configuration address port (write bus/device/function/register here).
const PCI_CONFIG_ADDRESS: u16 = 0x0CF8;
/// PCI configuration data port (read/write the selected register here).
const PCI_CONFIG_DATA: u16 = 0x0CFC;

/// A discovered PCI device
#[derive(Debug, Clone)]
pub struct PciDevice {
    pub bus: u8,
    pub device: u8,
    pub function: u8,
    pub vendor_id: u16,
    pub device_id: u16,
    /// Subsystem vendor/device IDs from the function's configuration header.
    pub subsystem: Option<[u16; 2]>,
    pub class_code: u8,
    pub subclass: u8,
    pub prog_if: u8,
    pub revision_id: u8,
    pub header_type: u8,
    pub interrupt_line: u8,
    pub interrupt_pin: u8,
    pub bars: [u32; 6],
}

/// Global list of all discovered PCI devices, populated by [`scan_all`].
static PCI_DEVICES: Spinlock<Vec<PciDevice>> = Spinlock::new(Vec::new());
static CONFIG_ACCESS: Spinlock<()> = Spinlock::new(());

/// Build PCI config address: enable bit | bus | device | function | register (dword-aligned)
fn pci_config_address(bus: u8, device: u8, function: u8, offset: u8) -> u32 {
    0x8000_0000
        | ((bus as u32) << 16)
        | ((device as u32) << 11)
        | ((function as u32) << 8)
        | ((offset as u32) & 0xFC)
}

/// Read a 32-bit value from PCI configuration space.
pub fn pci_config_read32(bus: u8, device: u8, function: u8, offset: u8) -> u32 {
    let _guard = CONFIG_ACCESS.lock();
    let address = pci_config_address(bus, device, function, offset);
    unsafe {
        outl(PCI_CONFIG_ADDRESS, address);
        let value = inl(PCI_CONFIG_DATA);
        #[cfg(feature = "display-disguise-test")]
        let value = disguised(bus, device, function, offset & 0xFC, value);
        value
    }
}

/// Maker and model of the board that a card of a test sits on, as VENDOR:MODEL in the
/// variable ANYOS_TEST_BOARD of the build. Otherwise that of QEMU.
#[cfg(feature = "display-disguise-test")]
const BOARD: u32 = match option_env!("ANYOS_TEST_BOARD") {
    Some(text) => {
        assert!(text.len() == 9, "ANYOS_TEST_BOARD is not like 1af4:1100");
        numbers(text.as_bytes(), 0)
    }
    None => 0x1100_1af4,
};
/// Maker and model of the cards in place 8 and after it, as two of VENDOR:MODEL with a comma
/// in the variable ANYOS_TEST_CARDS of the build. All their other registers are those of QEMU.
#[cfg(feature = "display-disguise-test")]
const CARDS: Option<[u32; 2]> = match option_env!("ANYOS_TEST_CARDS") {
    Some(text) => {
        let text = text.as_bytes();
        assert!(text.len() == 19 && text[9] == b',', "ANYOS_TEST_CARDS is not like 1af4:1050,1af4:1050");
        Some([numbers(text, 0), numbers(text, 10)])
    }
    None => None,
};
/// VENDOR:MODEL at this place of the text, as the first register of a card has it
#[cfg(feature = "display-disguise-test")]
const fn numbers(text: &[u8], from: usize) -> u32 {
    assert!(text[from + 4] == b':', "numbers of a card are not like 1af4:1100");
    let (mut number, mut i) = (0, 0);
    while i < 9 {
        if i != 4 {
            let digit = (text[from + i] as char).to_digit(16);
            number = number << 4 | digit.expect("numbers of a card are not like 1af4:1100");
        }
        i += 1;
    }
    number << 16 | number >> 16
}

/// The registers with the numbers of a card, as its driver is to see them. The
/// caller holds the lock.
#[cfg(feature = "display-disguise-test")]
unsafe fn disguised(bus: u8, device: u8, function: u8, register: u8, value: u32) -> u32 {
    if let Some([first, second]) = CARDS {
        return match (register, value) {
            (0x00, 0x1050_1af4) => if device > 8 { second } else { first },
            _ => value,
        };
    }
    let card: [u32; 3] = if cfg!(feature = "display-disguise-intel-test") {
        [0x9b41_8086, 0x0300_0002, BOARD]
    } else {
        [0x13c0_1002, 0x0300_00c1, BOARD]
    };
    let numbers = match register {
        0x00 => card[0],
        0x08 => card[1],
        0x2c => card[2],
        _ => return value,
    };
    outl(PCI_CONFIG_ADDRESS, pci_config_address(bus, device, function, 0));
    match inl(PCI_CONFIG_DATA) {
        0x1050_1af4 => numbers,
        // The chipset of QEMU, which Intel's driver looks at, as that of a notebook
        0x2918_8086 if register == 0 && cfg!(feature = "display-disguise-intel-test") => 0x0284_8086,
        _ => value,
    }
}

/// Read a 16-bit value from PCI configuration space.
pub fn pci_config_read16(bus: u8, device: u8, function: u8, offset: u8) -> u16 {
    let dword = pci_config_read32(bus, device, function, offset & 0xFC);
    ((dword >> ((offset & 2) * 8)) & 0xFFFF) as u16
}

/// Read an 8-bit value from PCI configuration space.
pub fn pci_config_read8(bus: u8, device: u8, function: u8, offset: u8) -> u8 {
    let dword = pci_config_read32(bus, device, function, offset & 0xFC);
    ((dword >> ((offset & 3) * 8)) & 0xFF) as u8
}

/// Write a 32-bit value to PCI configuration space.
pub fn pci_config_write32(bus: u8, device: u8, function: u8, offset: u8, value: u32) {
    let _guard = CONFIG_ACCESS.lock();
    let address = pci_config_address(bus, device, function, offset);
    unsafe {
        outl(PCI_CONFIG_ADDRESS, address);
        outl(PCI_CONFIG_DATA, value);
    }
}

/// Exact-width config transaction, including sub-DWORD writes to W1C registers.
pub(crate) fn config_access(
    bus: u8,
    device: u8,
    function: u8,
    offset: u8,
    width: u8,
    write: Option<u32>,
) -> Option<u32> {
    if device >= 32 || function >= 8 || !matches!(width, 1 | 2 | 4) || offset % width != 0 {
        return None;
    }
    #[cfg(feature = "display-disguise-test")]
    if write.is_none() {
        let whole = pci_config_read32(bus, device, function, offset & 0xFC) >> ((offset & 3) * 8);
        return Some(whole & (u32::MAX >> (32 - u32::from(width) * 8)));
    }
    let _guard = CONFIG_ACCESS.lock();
    let port = PCI_CONFIG_DATA + u16::from(offset & 3);
    unsafe {
        outl(
            PCI_CONFIG_ADDRESS,
            pci_config_address(bus, device, function, offset),
        );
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

/// One base address register with its size.
pub(crate) struct Bar {
    pub base: u64,
    pub bytes: usize,
    pub io: bool,
}

/// Bus, device, function and index, what the device is, both registers, and the size
type Measured = ([u8; 4], [u16; 2], [u32; 2], u64);
/// Sizes that were read before. To read one the device must be off for a moment, and a
/// virtual machine takes about 100 ms for that with a large card.
static MEASURED: Spinlock<Vec<Measured>> = Spinlock::new(Vec::new());

/// Forgets the sizes of a device. Each start of a driver does it: a card with resizable
/// ranges may have another size then, at the same address.
pub(crate) fn measure_again(p: &PciDevice) {
    MEASURED.lock().retain(|m| m.0[..3] != [p.bus, p.device, p.function]);
}

/// Decoding is off while the size is read, which happens once for each start of a driver. `None` for unused registers and
/// for the upper half of a 64-bit one.
pub(crate) fn bar(p: &PciDevice, index: usize) -> Option<Bar> {
    let mut i = 0;
    while i < index {
        i += if p.bars[i] & 7 == 4 { 2 } else { 1 };
    }
    if i != index || index >= 6 {
        return None;
    }
    let low = p.bars[index];
    let io = low & 1 != 0;
    let wide = low & 7 == 4 && index < 5;
    let mask = if io { !3 } else { !15 };
    let high = if wide { u64::from(p.bars[index + 1]) << 32 } else { 0 };
    let base = high | u64::from(low & mask);
    let at = 0x10 + index as u8 * 4;
    let access = |o, w, v| config_access(p.bus, p.device, p.function, o, w, v);
    let command = access(4, 2, None)?;
    if base == 0 || access(at, 4, None)? != low {
        return None;
    }
    let place = [p.bus, p.device, p.function, index as u8];
    let (kind, registers) = ([p.vendor_id, p.device_id], [low, (high >> 32) as u32]);
    let range = |bytes: u64| (base % bytes == 0).then_some(Bar { base, bytes: bytes as usize, io });
    let known = MEASURED.lock().iter().find(|m| (m.0, m.1, m.2) == (place, kind, registers)).map(|m| m.3);
    if let Some(bytes) = known {
        return range(bytes);
    }
    access(4, 2, Some(command & !7))?;
    access(at, 4, Some(u32::MAX))?;
    let size = access(at, 4, None)?;
    let mut upper = None;
    access(at, 4, Some(low))?;
    if wide {
        access(at + 4, 4, Some(u32::MAX))?;
        upper = Some(access(at + 4, 4, None)?);
        access(at + 4, 4, Some(p.bars[index + 1]))?;
    }
    access(4, 2, Some(command))?;
    let bytes = super::pci_size::bytes(size, upper, io)?;
    let found = range(bytes)?;
    // Only a good answer is kept: a card that was away for a moment gets another try.
    if access(at, 4, None)? == low && (!wide || access(at + 4, 4, None)? == registers[1]) {
        let mut all = MEASURED.lock();
        all.retain(|m| m.0 != place);
        all.push((place, kind, registers, bytes));
    }
    Some(found)
}

/// Turn memory and port decoding on and device DMA on or off. The legacy
/// interrupt line stays off.
pub(crate) fn bus_master(p: &PciDevice, on: bool) -> bool {
    let access = |v| config_access(p.bus, p.device, p.function, 4, 2, v);
    let Some(now) = access(None) else { return false };
    let next = if on { now | 0x407 } else { (now | 0x403) & !4 };
    access(Some(next));
    access(None).is_some_and(|v| v != 0xffff && v & 0x404 == next & 0x404)
}

fn read_bars(bus: u8, device: u8, function: u8) -> [u32; 6] {
    let mut bars = [0u32; 6];
    for i in 0..6 {
        bars[i] = pci_config_read32(bus, device, function, 0x10 + (i as u8 * 4));
    }
    bars
}

fn probe_function(bus: u8, device: u8, function: u8) -> Option<PciDevice> {
    let vendor_id = pci_config_read16(bus, device, function, 0x00);
    if vendor_id == 0xFFFF {
        return None;
    }

    let device_id = pci_config_read16(bus, device, function, 0x02);
    let revision_id = pci_config_read8(bus, device, function, 0x08);
    let prog_if = pci_config_read8(bus, device, function, 0x09);
    let subclass = pci_config_read8(bus, device, function, 0x0A);
    let class_code = pci_config_read8(bus, device, function, 0x0B);
    let header_type = pci_config_read8(bus, device, function, 0x0E);
    let interrupt_line = pci_config_read8(bus, device, function, 0x3C);
    let interrupt_pin = pci_config_read8(bus, device, function, 0x3D);
    let subsystem = match header_type & 0x7F {
        0 => Some(pci_config_read32(bus, device, function, 0x2C)),
        2 => Some(pci_config_read32(bus, device, function, 0x40)),
        _ => None,
    }
    .map(|ids| [ids as u16, (ids >> 16) as u16]);

    let bars = if header_type & 0x7F == 0x00 {
        read_bars(bus, device, function)
    } else {
        [0u32; 6]
    };

    Some(PciDevice {
        bus,
        device,
        function,
        vendor_id,
        device_id,
        subsystem,
        class_code,
        subclass,
        prog_if,
        revision_id,
        header_type,
        interrupt_line,
        interrupt_pin,
        bars,
    })
}

/// Position of a capability of a function
pub(crate) fn capability(p: &PciDevice, wanted: u8) -> Option<u8> {
    let read = |o, w| config_access(p.bus, p.device, p.function, o, w, None);
    if read(6, 2)? & 0x10 == 0 {
        return None;
    }
    let mut at = read(0x34, 1)? as u8 & !3;
    for _ in 0..48 {
        if at < 0x40 {
            return None;
        }
        let head = read(at, 2)?;
        if head as u8 == wanted {
            return Some(at);
        }
        at = (head >> 8) as u8 & !3;
    }
    None
}
/// Wake a function that the firmware or another system has left asleep. True if it is awake
/// afterwards, or cannot sleep.
pub(crate) fn awake(p: &PciDevice, wait: impl Fn(u32)) -> bool {
    let Some(at) = capability(p, 1) else { return true };
    let access = |o, w, v| config_access(p.bus, p.device, p.function, o, w, v);
    let (before, now) = awake::wake(at, access, wait);
    if before != 0 {
        // After such a sleep a card may answer hundreds of times slower until its bus is reset.
        const READS: u64 = 64;
        let since = crate::arch::x86::pit::elapsed_100ns();
        for _ in 0..READS {
            access(0, 4, None);
        }
        let each = crate::arch::x86::pit::elapsed_100ns().saturating_sub(since) * 100 / READS;
        crate::serial_println!(
            "PCI: {:02x}:{:02x}.{} was asleep in D{}, now D{}, {} ns for each look at it",
            p.bus, p.device, p.function, before, now, each
        );
    }
    now == 0
}

/// Bring a function back to its state after power-on, whatever its driver or
/// firmware did. Nothing may use the function meanwhile. `wait` sleeps for a
/// number of milliseconds. False if the function has no way to do that or
/// does not come back.
pub(crate) fn reset(p: &PciDevice, wait: impl Fn(u32)) -> bool {
    reset_kind(p, wait, None::<fn() -> bool>).unwrap_or(false)
}

/// Only PCIe FLR. None leaves the function untouched, including when
/// the caller cannot relinquish its display. No power or bus reset.
pub(crate) fn reset_function(p: &PciDevice, wait: impl Fn(u32), detach: impl FnOnce() -> bool) -> Option<bool> {
    reset_kind(p, wait, Some(detach))
}

fn reset_kind(p: &PciDevice, wait: impl Fn(u32), detach: Option<impl FnOnce() -> bool>) -> Option<bool> {
    let access = |o, w, v| config_access(p.bus, p.device, p.function, o, w, v);
    let read = |o, w| access(o, w, None).unwrap_or(u32::MAX);
    let express = capability(p, 0x10);
    let power = capability(p, 1);
    let advanced = capability(p, 0x13);
    let strict = detach.is_some();
    if let Some(detach) = detach {
        // Check before invalidating an existing firmware picture. A failed
        // capability read (all ones) must never look like FLR support.
        let at = express.filter(|&o| o <= 0xd4)?;
        let caps = read(at + 4, 4);
        if caps == u32::MAX || caps & (1 << 28) == 0
            || power.is_some_and(|o| o > 0xf8 || read(o + 4, 2) & 3 != 0)
            || read(4, 2) == 0xffff || read(at + 8, 2) == 0xffff
            || read(at + 0x0a, 2) & 0x20 != 0 || !detach()
        {
            return None;
        }
    }
    // Awake, and without memory access of its own
    // The strict way was refused above for a card that sleeps.
    if !strict {
        awake(p, &wait);
    }
    let command = read(4, 2);
    if strict && command == 0xffff { return Some(false); }
    access(4, 2, Some((command | 0x400) & !7));
    if strict && read(4, 2) & 7 != 0 { return Some(false); }
    // Messages of the last driver, also where no reset follows
    if let Some(at) = capability(p, 5) {
        access(at + 2, 2, Some(read(at + 2, 2) & !1));
    }
    if let Some(at) = capability(p, 0x11) {
        access(at + 2, 2, Some(read(at + 2, 2) & !0x8000));
    }
    let kept = awake::PLACES.map(|o| (o, read(o, 4)));
    let control = express.map(|at| (at, read(at + 8, 2), read(at + 0x10, 2), read(at + 0x28, 2)));
    let by_function = if strict { express } else { express.filter(|at| read(at + 4, 4) & 1 << 28 != 0) };
    let by_feature = advanced.filter(|at| read(at + 3, 1) & 2 != 0);
    let by_power = power.filter(|at| read(at + 4, 4) & 8 == 0);
    if let Some(at) = by_function {
        for _ in 0..10 {
            if read(at + 0x0a, 2) & 0x20 == 0 {
                break;
            }
            wait(10);
        }
        let device = read(at + 8, 2);
        if strict && (device == 0xffff || read(at + 0x0a, 2) & 0x20 != 0) {
            return Some(false);
        }
        access(at + 8, 2, Some(device | 0x8000));
        wait(100);
    } else if strict {
        return Some(false);
    } else if let Some(at) = by_feature {
        access(at + 4, 1, Some(1));
        wait(100);
    } else if let Some(at) = by_power {
        let state = read(at + 4, 2) & !0x8003;
        access(at + 4, 2, Some(state | 3));
        wait(20);
        access(at + 4, 2, Some(state));
        wait(20);
    } else {
        access(4, 2, Some(command));
        return Some(false);
    }
    for _ in 0..50 {
        if read(0, 2) == u32::from(p.vendor_id) {
            if strict && read(2, 2) != u32::from(p.device_id) { return Some(false); }
            for (o, v) in &kept {
                access(*o, 4, Some(*v));
            }
            if let Some((at, device, link, more)) = control {
                access(at + 8, 2, Some(device & 0x7fff));
                access(at + 0x10, 2, Some(link));
                access(at + 0x28, 2, Some(more));
            }
            access(4, 2, Some((command | 0x402) & !4));
            return Some(read(0x10, 4) == p.bars[0] && (!strict || read(4, 2) & 6 == 2));
        }
        wait(20);
    }
    Some(false)
}

/// Read the current resources only if the function still matches the
/// identity recorded before a queued PCI operation.
pub(crate) fn revalidate(p: &PciDevice) -> Option<PciDevice> {
    probe_function(p.bus, p.device, p.function).filter(|now| {
        now.vendor_id == p.vendor_id && now.device_id == p.device_id
            && now.subsystem == p.subsystem && now.revision_id == p.revision_id
            && now.class_code == p.class_code && now.subclass == p.subclass
            && now.prog_if == p.prog_if && now.header_type == p.header_type
    })
}

/// Take a function that was plugged in into the list.
pub(crate) fn add(bus: u8, device: u8, function: u8) -> Option<PciDevice> {
    let found = probe_function(bus, device, function)?;
    let mut all = PCI_DEVICES.lock();
    all.retain(|p| (p.bus, p.device, p.function) != (bus, device, function));
    all.push(found.clone());
    Some(found)
}
pub(crate) fn remove(gone: &PciDevice) {
    let at = (gone.bus, gone.device, gone.function);
    PCI_DEVICES.lock().retain(|p| (p.bus, p.device, p.function) != at);
}

/// Scan all PCI buses and populate the global device list.
pub fn scan_all() {
    let mut devices = PCI_DEVICES.lock();
    devices.clear();

    for bus in 0..=255u16 {
        for device in 0..32u8 {
            let vendor = pci_config_read16(bus as u8, device, 0, 0x00);
            if vendor == 0xFFFF {
                continue;
            }

            if let Some(dev) = probe_function(bus as u8, device, 0) {
                let is_multifunction = dev.header_type & 0x80 != 0;
                devices.push(dev);

                if is_multifunction {
                    for function in 1..8u8 {
                        if let Some(dev) = probe_function(bus as u8, device, function) {
                            devices.push(dev);
                        }
                    }
                }
            }
        }
    }

    crate::serial_println!("[OK] PCI scan: {} device(s) found", devices.len());
    // Debug: print all devices with BARs for storage controller diagnosis
    for dev in devices.iter() {
        crate::serial_println!(
            "  PCI {:02x}:{:02x}.{} {:04x}:{:04x} class={:02x}:{:02x} IRQ={} BARs=[{:#x},{:#x},{:#x},{:#x},{:#x},{:#x}]",
            dev.bus, dev.device, dev.function,
            dev.vendor_id, dev.device_id,
            dev.class_code, dev.subclass,
            dev.interrupt_line,
            dev.bars[0], dev.bars[1], dev.bars[2], dev.bars[3], dev.bars[4], dev.bars[5]
        );
    }
}

/// Human-readable name for a PCI class/subclass
pub fn class_name(class: u8, subclass: u8) -> &'static str {
    match (class, subclass) {
        (0x00, 0x00) => "Non-VGA unclassified device",
        (0x00, 0x01) => "VGA-compatible unclassified device",
        (0x01, 0x00) => "SCSI bus controller",
        (0x01, 0x01) => "IDE controller",
        (0x01, 0x02) => "Floppy disk controller",
        (0x01, 0x05) => "ATA controller",
        (0x01, 0x06) => "SATA controller",
        (0x01, 0x08) => "NVMe controller",
        (0x02, 0x00) => "Ethernet controller",
        (0x02, 0x80) => "Other network controller",
        (0x03, 0x00) => "VGA-compatible controller",
        (0x03, 0x01) => "XGA controller",
        (0x04, 0x00) => "Multimedia video controller",
        (0x04, 0x01) => "Multimedia audio controller",
        (0x04, 0x03) => "Audio device (HD Audio)",
        (0x05, 0x00) => "RAM controller",
        (0x06, 0x00) => "Host bridge",
        (0x06, 0x01) => "ISA bridge",
        (0x06, 0x04) => "PCI-to-PCI bridge",
        (0x06, 0x80) => "Other bridge",
        (0x07, 0x00) => "Serial controller",
        (0x07, 0x01) => "Parallel controller",
        (0x08, 0x00) => "PIC",
        (0x08, 0x01) => "DMA controller",
        (0x08, 0x02) => "Timer",
        (0x08, 0x03) => "RTC controller",
        (0x0C, 0x00) => "FireWire controller",
        (0x0C, 0x03) => "USB controller",
        (0x0C, 0x05) => "SMBus controller",
        _ => "Unknown device",
    }
}

/// Print all discovered devices to serial output.
pub fn print_devices() {
    let devices = PCI_DEVICES.lock();
    for dev in devices.iter() {
        crate::serial_verbose_println!(
            "  PCI {:02x}:{:02x}.{} - {:04x}:{:04x} - {} (class {:02x}:{:02x})",
            dev.bus,
            dev.device,
            dev.function,
            dev.vendor_id,
            dev.device_id,
            class_name(dev.class_code, dev.subclass),
            dev.class_code,
            dev.subclass
        );

        #[cfg(feature = "debug_verbose")]
        {
            crate::serial_verbose_println!(
                "    prog_if={:02x} rev={:02x} hdr={:02x} IRQ={} PIN={}",
                dev.prog_if,
                dev.revision_id,
                dev.header_type,
                dev.interrupt_line,
                dev.interrupt_pin
            );
            for (i, bar) in dev.bars.iter().enumerate() {
                if *bar != 0 {
                    if bar & 1 == 0 {
                        crate::serial_verbose_println!(
                            "    BAR{}: MMIO {:#010x}",
                            i,
                            bar & 0xFFFFFFF0
                        );
                    } else {
                        crate::serial_verbose_println!(
                            "    BAR{}: I/O  {:#06x}",
                            i,
                            bar & 0xFFFFFFFC
                        );
                    }
                }
            }
        }
    }
    drop(devices);
    if crate::drivers::serial::is_verbose() {
        report_aspm(&self::devices());
    }
}

/// Keep slow configuration reads and serial output outside the inventory lock.
fn report_aspm(devices: &[PciDevice]) {
    let mut nodes = Vec::with_capacity(devices.len());
    let mut complete = true;
    for p in devices {
        let read = |o, w| config_access(p.bus, p.device, p.function, o, w, None);
        let header = p.header_type & 0x7f;
        let identity = (u32::from(p.device_id) << 16) | u32::from(p.vendor_id);
        let present = read(0, 4) == Some(identity);
        let buses = if present && header == 1 {
            match read(0x18, 4) {
                Some(value) if value != u32::MAX => {
                    let [primary, secondary, last, _] = value.to_le_bytes();
                    Some([primary, secondary, last])
                }
                _ => {
                    complete = false;
                    None
                }
            }
        } else {
            None
        };
        let snapshot = if present && header <= 1 {
            capability(p, 0x10).and_then(|at| aspm::sample(header, at, read))
        } else {
            None
        };
        let mut kind = None;
        if !present || read(0, 4) != Some(identity) {
            complete = false;
        } else if let Some(link) = snapshot {
            kind = Some(link.kind);
            crate::serial_verbose_println!(
                "  PCIe ASPM {:02x}:{:02x}.{} type={} support={} control={}",
                p.bus, p.device, p.function, link.kind, link.supported, link.enabled
            );
        }
        nodes.push(aspm::Node {
            bus: p.bus, device: p.device, function: p.function, kind, buses,
        });
    }
    if complete {
        for (i, end) in nodes.iter().enumerate() {
            if let Some(j) = aspm::parent(&nodes, i) {
                let port = nodes[j];
                crate::serial_verbose_println!(
                    "  PCIe ASPM pair {:02x}:{:02x}.{} -> {:02x}:{:02x}.{}",
                    port.bus, port.device, port.function, end.bus, end.device, end.function
                );
            } else if aspm::unavailable(&nodes, i) {
                crate::serial_verbose_println!(
                    "  PCIe ASPM {:02x}:{:02x}.{} unavailable",
                    end.bus, end.device, end.function
                );
            }
        }
    }
}

/// Get a clone of the device list
pub fn devices() -> Vec<PciDevice> {
    PCI_DEVICES.lock().clone()
}

/// Find a PCI device by class and subclass
pub fn find_by_class(class: u8, subclass: u8) -> Option<PciDevice> {
    PCI_DEVICES
        .lock()
        .iter()
        .find(|d| d.class_code == class && d.subclass == subclass)
        .cloned()
}

/// Find a PCI device by vendor and device ID
pub fn find_by_id(vendor_id: u16, device_id: u16) -> Option<PciDevice> {
    PCI_DEVICES
        .lock()
        .iter()
        .find(|d| d.vendor_id == vendor_id && d.device_id == device_id)
        .cloned()
}

/// Stop a device from reading and writing memory by itself.
#[cfg(feature = "signed-drivers")]
pub fn disable_bus_master((bus, device, function): (u8, u8, u8)) {
    if let Some(command) = config_access(bus, device, function, 4, 2, None) {
        config_access(bus, device, function, 4, 2, Some(command & !4));
    }
}
/// The same without waiting, for the crash handler. False: another access was
/// under way, which may belong to the thread that crashed.
#[cfg(target_arch = "x86_64")]
pub fn try_disable_bus_master((bus, device, function): (u8, u8, u8)) -> bool {
    let Some(_guard) = CONFIG_ACCESS.try_lock() else { return false };
    // SAFETY: the lock covers both ports. The upper half of the register is
    // the status, where zeros change nothing.
    unsafe {
        outl(PCI_CONFIG_ADDRESS, pci_config_address(bus, device, function, 4));
        let command = inw(PCI_CONFIG_DATA);
        outw(PCI_CONFIG_DATA, command & !4);
    }
    true
}
/// Enable bus mastering for a PCI device (needed for DMA)
pub fn enable_bus_master(dev: &PciDevice) {
    let cmd = pci_config_read16(dev.bus, dev.device, dev.function, 0x04);
    pci_config_write32(dev.bus, dev.device, dev.function, 0x04, (cmd | 0x04) as u32);
}
