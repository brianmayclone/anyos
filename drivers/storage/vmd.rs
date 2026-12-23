//! Intel Volume Management Device. Firmware with Rapid Storage turned on hides
//! the NVMe drives of the computer behind this function. It carries a PCI
//! hierarchy of its own: one window for configuration space and one for the
//! registers of the devices. Nothing in there has addresses, so this module
//! hands them out and gives the drives to the NVMe driver.
//!
//! RAID volumes are not assembled. Each drive appears on its own.
use super::nvme;
use crate::drivers::pci::{self, PciDevice};
use crate::memory::{address::PhysAddr, virtual_mem};
use crate::sync::spinlock::Spinlock;
use alloc::{boxed::Box, vec::Vec};

pub(crate) const PCI_IDS: &[u16] = &[
    0x201D, 0x28C0, 0x467F, 0x4C3D, 0x7D0B, 0x9A0B, 0xA77F, 0xAD0B, 0xB06F, 0xB07F, 0xB60B,
    0xD70B, 0xD73B,
];
const PAGE: usize = 4096;
/// Smallest window that every bridge can describe is 1 MiB.
const STEP: u64 = 1 << 20;

struct Bridge {
    registers: u64,
    child: u64,
    bus: u8,
    window: u64,
    size: u64,
}
struct Domain {
    first: u8,
    bridges: Vec<Bridge>,
}
static DOMAIN: Spinlock<Option<Domain>> = Spinlock::new(None);

fn read(page: u64, at: u64) -> u32 {
    unsafe { ((page + at) as *const u32).read_volatile() }
}
/// Reading back makes sure that the function has the value.
fn write(page: u64, at: u64, value: u32) {
    unsafe { ((page + at) as *mut u32).write_volatile(value) };
    read(page, at);
}
fn wait(ms: u64) {
    let now = crate::arch::x86::pit::elapsed_100ns;
    let end = now() + ms * 10_000;
    while now() < end {
        core::hint::spin_loop();
    }
}

/// First bus number of the hidden hierarchy
pub(crate) fn first_bus(capability: u16, setting: u16) -> Option<u8> {
    if capability & 1 == 0 {
        return Some(0);
    }
    match setting >> 8 & 3 {
        0 => Some(0),
        1 => Some(128),
        2 => Some(224),
        _ => None,
    }
}

/// Values for the three address windows of a bridge (0x1c to 0x2c). Memory
/// that lies above 4 GiB only fits the prefetchable window.
pub(crate) fn windows(base: u64, size: u64) -> [u32; 5] {
    let end = base + size - 1;
    let range = |base: u64, end: u64| (end >> 16 & 0xfff0) << 16 | base >> 16 & 0xfff0;
    let (off, io_off) = (0x0000_fff0, 0x0000_00f0);
    if end >> 32 == 0 {
        [io_off, range(base, end) as u32, off, 0, 0]
    } else {
        [io_off, off, range(base, end) as u32, (base >> 32) as u32, (end >> 32) as u32]
    }
}

/// Bytes of a memory register, from its value after writing ones
pub(crate) fn bar_size(low: u32, high: u32) -> Option<u64> {
    let high = if low & 6 == 4 { high } else { u32::MAX };
    let mask = u64::from(high) << 32 | u64::from(low & !15);
    let size = (!mask).wrapping_add(1);
    (low & 1 == 0 && low & !15 != 0 && size.is_power_of_two()).then_some(size)
}

impl Bridge {
    fn open(&self, first: u8) {
        write(self.registers, 4, read(self.registers, 4) & 0xffff & !7);
        let buses = u32::from(self.bus) << 16 | u32::from(self.bus) << 8 | u32::from(first);
        write(self.registers, 0x18, read(self.registers, 0x18) & 0xff00_0000 | buses);
        for (i, value) in windows(self.window, self.size).into_iter().enumerate() {
            write(self.registers, 0x1c + i as u64 * 4, value);
        }
        // The devices behind it are not in reset.
        write(self.registers, 0x3c, read(self.registers, 0x3c) & !(0x40 << 16));
        write(self.registers, 4, 0x406);
    }
    fn answers(&self) -> bool {
        // A drive may still start its link.
        (0..20).any(|_| {
            let id = read(self.child, 0);
            let there = id != u32::MAX && id != 0 && id != 0xffff_0001;
            if !there {
                wait(10);
            }
            there
        })
    }
    /// Give the registers of the drive their address.
    fn place(&self) {
        write(self.child, 4, 0x400);
        write(self.child, 0x10, self.window as u32);
        if read(self.child, 0x10) & 6 == 4 {
            write(self.child, 0x14, (self.window >> 32) as u32);
        }
        write(self.child, 4, 0x406);
    }
}

fn attach(p: &PciDevice) -> Option<()> {
    let config = pci::bar(p, 0).filter(|b| !b.io && b.bytes as u64 >= 2 * STEP)?;
    let memory = pci::bar(p, 2).filter(|b| !b.io && b.bytes as u64 >= STEP)?;
    let word = |at| pci::config_access(p.bus, p.device, p.function, at, 2, None);
    let first = if p.device_id == 0x201D {
        0
    } else {
        first_bus(word(0x40)? as u16, word(0x44)? as u16)?
    };
    if !pci::bus_master(p, true) {
        return None;
    }
    let map = |bus: u8, slot: u64, pages| {
        let at = config.base + u64::from(bus - first) * STEP + slot * PAGE as u64;
        virtual_mem::map_mmio(PhysAddr::new(at), pages).map(|v| v.as_u64())
    };
    let ports = map(first, 0, 256)?;
    let (mut next, last) = (memory.base, memory.base + memory.bytes as u64);
    let mut domain = Domain { first, bridges: Vec::new() };
    let mut drives = Vec::new();
    for slot in 0..256u64 {
        let registers = ports + slot * PAGE as u64;
        let id = read(registers, 0);
        if id == u32::MAX || id == 0 {
            continue;
        }
        let class = read(registers, 8) >> 16;
        crate::serial_println!(
            "VMD: {:04x}:{:04x} at {:x}.{} class {:04x}",
            id & 0xffff, id >> 16, slot >> 3, slot & 7, class
        );
        let bus = first as usize + domain.bridges.len() + 1;
        let fits = bus < 256 && (bus - first as usize + 1) as u64 * STEP <= config.bytes as u64;
        if class != 0x0604 || !fits || next + STEP > last {
            continue;
        }
        let child = map(bus as u8, 0, 1)?;
        let mut bridge = Bridge { registers, child, bus: bus as u8, window: next, size: STEP };
        bridge.open(first);
        if !bridge.answers() {
            domain.bridges.push(bridge);
            next += STEP;
            continue;
        }
        let class = read(child, 8) >> 16;
        crate::serial_println!(
            "VMD: device {:04x}:{:04x} class {:04x}",
            read(child, 0) & 0xffff, read(child, 0) >> 16, class
        );
        if class == 0x0108 {
            write(child, 4, 0x400);
            write(child, 0x10, u32::MAX);
            write(child, 0x14, u32::MAX);
            let size = bar_size(read(child, 0x10), read(child, 0x14));
            if let Some(size) = size.filter(|s| *s <= memory.bytes as u64) {
                bridge.size = size.max(STEP);
                bridge.window = next.next_multiple_of(bridge.size);
                if bridge.window + bridge.size <= last {
                    bridge.open(first);
                    bridge.place();
                    drives.push(bridge.window);
                    next = bridge.window + bridge.size;
                }
            }
        } else {
            next += STEP;
        }
        domain.bridges.push(bridge);
    }
    *DOMAIN.lock() = Some(domain);
    for registers in &drives {
        nvme::attach(*registers);
    }
    (!drives.is_empty()).then_some(())
}

pub fn probe(p: &PciDevice) -> Option<Box<dyn crate::drivers::hal::Driver>> {
    if DOMAIN.lock().is_some() {
        return None;
    }
    if attach(p).is_none() || nvme::geometry().is_none() {
        crate::serial_println!("VMD: controller {:04x} gave no drive", p.device_id);
        return None;
    }
    super::create_hal_driver("Intel VMD NVMe Controller")
}

/// The hierarchy forgets its addresses in S3.
pub(super) fn resume() {
    if let Some(domain) = DOMAIN.lock().as_ref() {
        for bridge in &domain.bridges {
            bridge.open(domain.first);
            if bridge.answers() && read(bridge.child, 8) >> 16 == 0x0108 {
                bridge.place();
            }
        }
    }
}

/// Intel SATA controllers in RAID mode keep the AHCI registers. RAID volumes
/// are not assembled here either.
pub(crate) fn is_raid_ahci(p: &PciDevice) -> bool {
    (p.vendor_id, p.class_code, p.subclass) == (0x8086, 1, 4)
        && RAID_AHCI.contains(&p.device_id)
        && p.bars[5] & 1 == 0
        && p.bars[5] & !15 != 0
}
const RAID_AHCI: &[u16] = &[
    0x02D3, 0x02D7, 0x06D6, 0x06D7, 0x0F22, 0x0F23, 0x19B0, 0x19B1, 0x19B2, 0x19B3,
    0x19B4, 0x19B5, 0x19B6, 0x19B7, 0x19BE, 0x19BF, 0x19C0, 0x19C1, 0x19C2, 0x19C3,
    0x19C4, 0x19C5, 0x19C6, 0x19C7, 0x19CE, 0x19CF, 0x1C02, 0x1C03, 0x1C04, 0x1C05,
    0x1C06, 0x1C07, 0x1D02, 0x1D04, 0x1D06, 0x1E02, 0x1E03, 0x1E04, 0x1E05, 0x1E06,
    0x1E07, 0x1E0E, 0x1F22, 0x1F23, 0x1F24, 0x1F25, 0x1F26, 0x1F27, 0x1F2E, 0x1F2F,
    0x1F32, 0x1F33, 0x1F34, 0x1F35, 0x1F36, 0x1F37, 0x1F3E, 0x1F3F, 0x22A3, 0x2323,
    0x23A3, 0x2652, 0x2653, 0x2681, 0x2682, 0x2683, 0x27C1, 0x27C3, 0x27C5, 0x27C6,
    0x2821, 0x2822, 0x2823, 0x2824, 0x2826, 0x2827, 0x2829, 0x282A, 0x282F, 0x2922,
    0x2923, 0x2924, 0x2925, 0x2927, 0x2929, 0x292A, 0x292B, 0x292C, 0x292F, 0x294D,
    0x294E, 0x34D3, 0x3A05, 0x3A22, 0x3A25, 0x3B22, 0x3B23, 0x3B24, 0x3B25, 0x3B29,
    0x3B2B, 0x3B2C, 0x3B2F, 0x43D4, 0x43D5, 0x43D6, 0x43D7, 0x4B63, 0x502A, 0x502B,
    0x5AE3, 0x8C02, 0x8C03, 0x8C04, 0x8C05, 0x8C06, 0x8C07, 0x8C0E, 0x8C0F, 0x8C82,
    0x8C83, 0x8C84, 0x8C85, 0x8C86, 0x8C87, 0x8C8E, 0x8C8F, 0x8D02, 0x8D04, 0x8D06,
    0x8D0E, 0x8D62, 0x8D64, 0x8D66, 0x8D6E, 0x9C02, 0x9C03, 0x9C04, 0x9C05, 0x9C06,
    0x9C07, 0x9C0E, 0x9C0F, 0x9C83, 0x9C85, 0x9C87, 0x9C8F, 0x9D03, 0x9D05, 0x9D07,
    0x9DD3, 0xA102, 0xA103, 0xA105, 0xA106, 0xA107, 0xA10F, 0xA182, 0xA186, 0xA1D2,
    0xA1D6, 0xA202, 0xA206, 0xA252, 0xA256, 0xA356, 0xA386,
];

#[cfg(feature = "kunit")]
pub(crate) fn test_addresses(ctx: &mut crate::kunit::TestContext) {
    ctx.expect_true(first_bus(0, 0x200) == Some(0), "no restriction");
    ctx.expect_true(first_bus(1, 0x100) == Some(128), "upper half");
    ctx.expect_true(first_bus(1, 0x200) == Some(224), "last buses");
    ctx.expect_true(first_bus(1, 0x300).is_none(), "unknown restriction");
    let low = windows(0x8010_0000, STEP);
    ctx.expect_true(low[1] == 0x8010_8010 && low[2] == 0xfff0, "window below 4 GiB");
    let high = windows(0x60_5010_0000, 2 * STEP);
    ctx.expect_true(high[1] == 0xfff0 && high[2] == 0x5020_5010, "window above 4 GiB");
    ctx.expect_true(high[3] == 0x60 && high[4] == 0x60, "upper halves");
    ctx.expect_true(bar_size(0xffff_c004, u32::MAX) == Some(0x4000), "64-bit register");
    ctx.expect_true(bar_size(0xfff0_0000, 0) == Some(STEP), "32-bit register");
    ctx.expect_true(bar_size(0, 0).is_none(), "no register");
    ctx.expect_true(bar_size(0xffff_ff01, 0).is_none(), "ports");
}
