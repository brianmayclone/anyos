//! Qualcomm Atheros AR8161, AR8162, AR8171 and AR8172 and the Killer E2200,
//! E2400 and E2500 made of them: wired network on many gaming boards. Also
//! AR8131, AR8132, AR8151 and AR8152, in many computers from 2009 to 2012.
mod chip;
mod early;
mod kind;
mod rings;

use super::{
    bus::{self, Bus},
    pcie::{self, Mmio},
    watch::{Sign, Watch},
};
use crate::{
    arch::x86::pit,
    drivers::pci::{self, PciDevice},
    memory::{address::PhysAddr, virtual_mem},
    sync::spinlock::Spinlock,
};
use alloc::{boxed::Box, vec::Vec};
use chip::{Chip, Link};
use early::Early;
use kind::Kind;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use rings::Rings;

pub const IDS: &[u16] = &[0x1091, 0x1090, 0x10a1, 0x10a0, 0xe091, 0xe0a1, 0xe0b1];
pub const EARLY_IDS: &[u16] = &early::IDS;
pub const NAME: &str = "Qualcomm Atheros Gigabit Ethernet";
const FAST_ONLY: [u16; 2] = [0x1090, 0x10a0];
/// Time between two looks at the port, in 100 ns
const LOOK: u64 = 5_000_000;
/// A chip that keeps failing stays off.
const RESTARTS: u32 = 8;

struct Device {
    /// On the PCI bus
    place: (u8, u8, u8),
    chip: Kind,
    regs: Mmio,
    rings: Rings,
    mac: [u8; 6],
    irq: u8,
    link: Option<Link>,
    looked: Option<u64>,
    restarts: u32,
    watch: Watch,
}

static DEVICE: Spinlock<Option<Device>> = Spinlock::new(None);
/// Registers for the interrupt handler, which must not take the lock.
static ARMED: AtomicU64 = AtomicU64::new(0);
static FAULT: AtomicBool = AtomicBool::new(false);
/// Generation of the chip at `ARMED`
static EARLY: AtomicBool = AtomicBool::new(false);
/// Physical address and mapping, kept for the next start
static MAPPED: Spinlock<Option<(u64, u64)>> = Spinlock::new(None);

impl Device {
    /// Notice a cable that was plugged in or pulled out.
    fn look(&mut self) {
        let now = pit::elapsed_100ns();
        if self.restarts >= RESTARTS || self.looked.is_some_and(|t| now.wrapping_sub(t) < LOOK) {
            return;
        }
        self.looked = Some(now);
        let link = self.chip.link(&mut self.regs);
        if link != self.link {
            self.link = link;
            if self.chip.follow(&mut self.regs, link).is_err() {
                FAULT.store(true, Ordering::Release);
            }
        }
    }

    fn recover(&mut self) {
        if self.restarts >= RESTARTS {
            return;
        }
        self.restarts += 1;
        let _ = self.chip.stop(&mut self.regs);
        self.rings.rewind();
        let ready = self.restarts < RESTARTS
            && self.chip.set_up(&mut self.regs, self.mac, &self.rings.bases()).is_ok()
            && self.chip.follow(&mut self.regs, self.link).is_ok();
        if !ready {
            self.restarts = RESTARTS;
            self.link = None;
            let _ = self.chip.stop(&mut self.regs);
        }
        crate::serial_println!("{}: {}", NAME, if ready { "restarted after an error" } else { "gives up" });
    }
}

fn interrupt(_: u8) {
    let base = ARMED.load(Ordering::Acquire);
    if base == 0 {
        return;
    }
    let regs = &mut Mmio(base);
    let event = if EARLY.load(Ordering::Acquire) { Early::events(regs) } else { Chip::events(regs) };
    if let Some(fault) = event {
        if fault {
            FAULT.store(true, Ordering::Release);
        }
        // Only a registered interface may deliver frames, in the same order as polling.
        if super::serves(NAME) {
            crate::net::poll_primary_rx();
        }
    }
}

fn attach(p: &PciDevice) -> bus::Result<()> {
    if DEVICE.lock().is_some() {
        return Err("another adapter of this family is in use");
    }
    let physical = pcie::window(&p.bars, 0).ok_or("no memory window")?;
    let known = *MAPPED.lock();
    let base = match known {
        Some((address, base)) if address == physical => base,
        _ => {
            let base = virtual_mem::map_mmio(PhysAddr::new(physical), 64).ok_or("mapping failed")?.as_u64();
            *MAPPED.lock() = Some((physical, base));
            base
        }
    };
    let control = pcie::wake(p);
    let read = |at| pci::pci_config_read32(p.bus, p.device, p.function, at);
    let revision = read(8) as u8;
    let read_burst = u32::from(control >> 12 & 7);
    let early = early::IDS.contains(&p.device_id);
    let chip = if early {
        Kind::Early(Early { device: p.device_id, revision, read_burst, write_burst: u32::from(control >> 5 & 7) })
    } else {
        Kind::Later(Chip {
            revision,
            fast_only: FAST_ONLY.contains(&p.device_id),
            patch: revision == 0 && read(0x2c) == 0x0091_1969,
            read_burst,
        })
    };
    let mut regs = Mmio(base);
    if regs.read32(chip::MAC_CONFIG) == u32::MAX {
        return Err("the chip does not answer");
    }
    let rings = Rings::allocate().ok_or("out of memory")?;
    let mac = match chip.start(&mut regs, &rings.bases()) {
        Ok(mac) => mac,
        Err(why) => {
            if chip.stop(&mut regs).is_err() {
                // The chip may still write into the rings.
                core::mem::forget(rings);
            }
            return Err(why);
        }
    };
    let irq = p.interrupt_line;
    FAULT.store(false, Ordering::Release);
    EARLY.store(early, Ordering::Release);
    let place = (p.bus, p.device, p.function);
    *DEVICE.lock() = Some(Device { place, chip, regs, rings, mac, irq, link: None, looked: None, restarts: 0, watch: Watch::default() });
    ARMED.store(base, Ordering::Release);
    if irq > 0 && irq < 32 {
        crate::arch::x86::irq::register_irq(irq, interrupt);
        if crate::arch::x86::apic::is_initialized() {
            crate::arch::x86::ioapic::unmask_irq(irq);
        } else {
            crate::arch::x86::pic::unmask(irq);
        }
    }
    crate::serial_println!("[OK] {} ({:04x} revision {:02x}, IRQ {})", NAME, p.device_id, revision, irq);
    super::register(Box::new(Handle));
    Ok(())
}

struct Handle;

impl super::NetworkDriver for Handle {
    fn name(&self) -> &str {
        NAME
    }
    fn transmit(&mut self, data: &[u8]) -> bool {
        let mut device = DEVICE.lock();
        let Some(d) = device.as_mut().filter(|d| d.link.is_some()) else { return false };
        let (chip, regs) = (d.chip, d.regs);
        let Some(next) = d.rings.transmit(data, || chip.sent(&regs)) else { return false };
        chip.send(&mut d.regs, next);
        true
    }
    fn poll_rx_into(&mut self, out: &mut Vec<Vec<u8>>) {
        let mut device = DEVICE.lock();
        let Some(d) = device.as_mut() else { return };
        let taken = d.rings.poll(out);
        if let Ok(Some(free)) = taken {
            d.regs.write16(chip::RX_FREE, free);
        }
        if FAULT.swap(false, Ordering::AcqRel) || taken.is_err() {
            d.recover();
        }
        d.look();
    }
    fn get_mac(&self) -> [u8; 6] {
        DEVICE.lock().as_ref().map_or([0; 6], |d| d.mac)
    }
    fn link_up(&self) -> bool {
        DEVICE.lock().as_mut().is_some_and(|d| {
            d.look();
            d.link.is_some()
        })
    }
    fn tend(&mut self, now: u32) -> bool {
        let mut device = DEVICE.lock();
        let Some(d) = device.as_mut() else { return false };
        let oldest = match d.link {
            Some(_) if d.regs.read32(chip::MAC_CONFIG) != u32::MAX => d.rings.oldest(d.chip.sent(&d.regs)),
            _ => None,
        };
        if d.watch.look(oldest.map_or(Sign::Idle, Sign::Sending), now) {
            // As after an error the chip reports, when frames are fetched next
            crate::serial_println!("[WARN] {}: the chip sent nothing for five seconds", NAME);
            // `watch` spaces these starts, so they do not count towards the limit.
            d.restarts = d.restarts.saturating_sub(1);
            FAULT.store(true, Ordering::Release);
        }
        false
    }
    fn place(&self) -> Option<(u8, u8, u8)> {
        DEVICE.lock().as_ref().map(|d| d.place)
    }
    fn retire(&mut self) -> bool {
        let Some(mut old) = DEVICE.lock().take() else { return false };
        ARMED.store(0, Ordering::Release);
        let stopped = old.chip.stop(&mut old.regs);
        crate::arch::x86::irq::unregister_handler(old.irq, interrupt);
        if let Err(why) = stopped {
            crate::serial_println!("{}: {}", NAME, why);
            // The chip may still write into the rings.
            core::mem::forget(old);
        }
        true
    }
}

pub fn probe(p: &PciDevice) -> Option<Box<dyn crate::drivers::hal::Driver>> {
    match attach(p) {
        Ok(()) => super::create_hal_driver(NAME),
        Err(why) => {
            crate::serial_println!("  {} {:04x}: {}", NAME, p.device_id, why);
            None
        }
    }
}
