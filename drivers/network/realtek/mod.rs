//! Realtek network adapters: RTL8168, RTL8111, RTL810x and RTL8169 with up to
//! 1 Gbit/s, RTL8125, RTL8126 and RTL8127 with 2.5, 5 and 10 Gbit/s.
mod bus;
mod gigabit;
mod layout;
mod multigig;
mod rings;
#[rustfmt::skip]
mod tables;

use crate::{
    arch::x86::pit,
    drivers::pci::{self, PciDevice},
    memory::{address::PhysAddr, virtual_mem},
    sync::spinlock::Spinlock,
};
use alloc::{boxed::Box, vec::Vec};
use bus::Bus;
use core::sync::atomic::{AtomicU64, Ordering};
use rings::{Rings, BUFFER};

pub const GIGABIT_IDS: &[u16] = &[0x8168, 0x8136, 0x8161, 0x8162, 0x8167, 0x8169, 0x2502, 0x2600];
pub const MULTIGIG_IDS: &[u16] = &[0x8125, 0x8126, 0x8127, 0x3000, 0x5000];

#[derive(Clone, Copy)]
struct Mmio(u64);

impl Bus for Mmio {
    fn read8(&self, reg: u32) -> u8 {
        unsafe { ((self.0 + u64::from(reg)) as *const u8).read_volatile() }
    }
    fn read16(&self, reg: u32) -> u16 {
        unsafe { ((self.0 + u64::from(reg)) as *const u16).read_volatile() }
    }
    fn read32(&self, reg: u32) -> u32 {
        unsafe { ((self.0 + u64::from(reg)) as *const u32).read_volatile() }
    }
    fn write8(&mut self, reg: u32, value: u8) {
        unsafe { ((self.0 + u64::from(reg)) as *mut u8).write_volatile(value) }
    }
    fn write16(&mut self, reg: u32, value: u16) {
        unsafe { ((self.0 + u64::from(reg)) as *mut u16).write_volatile(value) }
    }
    fn write32(&mut self, reg: u32, value: u32) {
        unsafe { ((self.0 + u64::from(reg)) as *mut u32).write_volatile(value) }
    }
    fn wait_us(&self, us: u64) {
        let start = pit::elapsed_100ns();
        for _ in 0..us * 1000 {
            if pit::elapsed_100ns().wrapping_sub(start) >= us * 10 {
                break;
            }
            core::hint::spin_loop();
        }
    }
}

#[derive(Clone, Copy)]
enum Chip {
    Gigabit(gigabit::Chip),
    Multigig(multigig::Chip),
}

struct Device {
    chip: Chip,
    regs: Mmio,
    rings: Rings,
    mac: [u8; 6],
    irq: u8,
}

impl Device {
    fn start(&mut self) -> bus::Result<()> {
        let (rx, tx) = self.rings.bases();
        self.mac = match self.chip {
            Chip::Gigabit(c) => c.start(&mut self.regs, rx, tx, BUFFER as u16),
            Chip::Multigig(c) => c.start(&mut self.regs, rx, tx, BUFFER as u16),
        }?;
        Ok(())
    }
    fn stop(&mut self) -> bus::Result<()> {
        match self.chip {
            Chip::Gigabit(c) => c.stop(&mut self.regs),
            Chip::Multigig(c) => c.stop(&mut self.regs),
        }
    }
}

/// One adapter of each family can be in use.
struct Slot {
    device: Spinlock<Option<Device>>,
    /// Registers for the interrupt handler, which must not take the lock.
    armed: AtomicU64,
    /// Physical address and mapping, kept for the next start.
    mapped: Spinlock<Option<(u64, u64)>>,
    name: &'static str,
    irq: fn(u8),
}

static GIGABIT: Slot = Slot {
    device: Spinlock::new(None),
    armed: AtomicU64::new(0),
    mapped: Spinlock::new(None),
    name: "Realtek RTL8168",
    irq: |_| interrupt(&GIGABIT, gigabit::Chip::events),
};
static MULTIGIG: Slot = Slot {
    device: Spinlock::new(None),
    armed: AtomicU64::new(0),
    mapped: Spinlock::new(None),
    name: "Realtek RTL8125",
    irq: |_| interrupt(&MULTIGIG, multigig::Chip::events),
};

fn interrupt(slot: &Slot, events: fn(&mut Mmio) -> Option<bool>) {
    let base = slot.armed.load(Ordering::Acquire);
    // Only the selected interface may deliver frames, in the same order as polling.
    if base != 0 && events(&mut Mmio(base)) == Some(true) && super::serves(slot.name) {
        crate::net::poll_primary_rx();
    }
}

/// Memory window with the registers. Old chips have it in the second slot,
/// PCI Express ones in the third.
fn registers(bars: &[u32; 6]) -> Option<u64> {
    let (low, high) = (bars[2], bars[3]);
    if low & 1 == 0 && low & !0xf != 0 {
        let upper = if low & 6 == 4 { u64::from(high) << 32 } else { 0 };
        return Some(upper | u64::from(low & !0xf));
    }
    (bars[1] & 1 == 0 && bars[1] & !0xf != 0).then_some(u64::from(bars[1] & !0xf))
}

/// Full power, memory access on, no sleep states on the PCI Express link:
/// these chips lose frames or hang with them on many boards.
fn wake(p: &PciDevice) {
    let read = |at| pci::pci_config_read32(p.bus, p.device, p.function, at);
    let write = |at, value| pci::pci_config_write32(p.bus, p.device, p.function, at, value);
    let mut at = if read(4) >> 20 & 1 == 1 { read(0x34) as u8 & 0xfc } else { 0 };
    for _ in 0..48 {
        if at < 0x40 {
            break;
        }
        let head = read(at);
        match head as u8 {
            0x01 if at <= 0xf8 && read(at + 4) & 3 != 0 => {
                write(at + 4, read(at + 4) & !0x8003);
                pit::delay_ms(10);
            }
            0x10 if at <= 0xe8 => write(at + 0x10, read(at + 0x10) & 0xffff & !0x0103),
            _ => {}
        }
        at = (head >> 8) as u8 & 0xfc;
    }
    write(4, read(4) & 0xffff & !0x400 | 0x06);
}

fn attach(slot: &'static Slot, p: &PciDevice, multi: bool) -> bus::Result<&'static str> {
    if slot.device.lock().is_some() {
        return Err("another adapter of this family is in use");
    }
    let physical = registers(&p.bars).ok_or("no memory window")?;
    let known = *slot.mapped.lock();
    let base = match known {
        Some((address, base)) if address == physical => base,
        _ => {
            let pages = if multi { 16 } else { 1 };
            let base = virtual_mem::map_mmio(PhysAddr::new(physical), pages).ok_or("mapping failed")?.as_u64();
            *slot.mapped.lock() = Some((physical, base));
            base
        }
    };
    wake(p);
    let regs = Mmio(base);
    let version = regs.read32(bus::TX_CONFIG);
    if version == u32::MAX {
        return Err("the chip does not answer");
    }
    let (chip, layout, name) = if multi {
        let chip = multigig::Chip::identify(version).ok_or("unknown chip version")?;
        let layout = layout::multigig(chip.short_rx(), chip.short_tx());
        (Chip::Multigig(chip), layout, chip.name())
    } else {
        (Chip::Gigabit(gigabit::Chip::identify(version)), layout::GIGABIT, "Realtek Gigabit Ethernet")
    };
    let rings = Rings::allocate(layout).ok_or("out of memory")?;
    let mut device = Device { chip, regs, rings, mac: [0; 6], irq: p.interrupt_line };
    if let Err(why) = device.start() {
        if device.stop().is_err() {
            // The chip may still write into the rings.
            core::mem::forget(device);
        }
        return Err(why);
    }
    let irq = device.irq;
    *slot.device.lock() = Some(device);
    slot.armed.store(base, Ordering::Release);
    if irq > 0 && irq < 32 {
        crate::arch::x86::irq::register_irq(irq, slot.irq);
        if crate::arch::x86::apic::is_initialized() {
            crate::arch::x86::ioapic::unmask_irq(irq);
        } else {
            crate::arch::x86::pic::unmask(irq);
        }
    }
    crate::serial_println!("[OK] {} (version {:08x}, IRQ {})", name, version & 0x7cf0_0000, irq);
    super::register(Box::new(Handle(slot)));
    Ok(name)
}

struct Handle(&'static Slot);

impl super::NetworkDriver for Handle {
    fn name(&self) -> &str {
        self.0.name
    }
    fn transmit(&mut self, data: &[u8]) -> bool {
        let mut device = self.0.device.lock();
        let Some(d) = device.as_mut() else { return false };
        if !d.rings.transmit(data) {
            return false;
        }
        match d.chip {
            Chip::Gigabit(_) => gigabit::Chip::send(&mut d.regs),
            Chip::Multigig(_) => multigig::Chip::send(&mut d.regs),
        }
        true
    }
    fn poll_rx_into(&mut self, out: &mut Vec<Vec<u8>>) {
        if let Some(d) = self.0.device.lock().as_mut() {
            d.rings.poll(out);
        }
    }
    fn get_mac(&self) -> [u8; 6] {
        self.0.device.lock().as_ref().map_or([0; 6], |d| d.mac)
    }
    fn link_up(&self) -> bool {
        self.0.device.lock().as_ref().is_some_and(|d| d.regs.read8(bus::LINK) & 2 != 0)
    }
    fn retire(&mut self) -> bool {
        let Some(mut old) = self.0.device.lock().take() else { return false };
        self.0.armed.store(0, Ordering::Release);
        let stopped = old.stop();
        crate::arch::x86::irq::unregister_handler(old.irq, self.0.irq);
        if let Err(why) = stopped {
            crate::serial_println!("{}: {}", self.0.name, why);
            // The chip may still write into the rings.
            core::mem::forget(old);
        }
        true
    }
}

pub fn probe(p: &PciDevice) -> Option<Box<dyn crate::drivers::hal::Driver>> {
    let multi = MULTIGIG_IDS.contains(&p.device_id);
    match attach(if multi { &MULTIGIG } else { &GIGABIT }, p, multi) {
        Ok(name) => super::create_hal_driver(name),
        Err(why) => {
            crate::serial_println!("  Realtek network {:04x}: {}", p.device_id, why);
            None
        }
    }
}
