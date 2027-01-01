//! Aquantia and Marvell AQtion AQC100, AQC107, AQC108, AQC109, AQC111 and
//! AQC112, and of the second generation AQC113, AQC114, AQC115 and AQC116:
//! wired network with up to 10 Gbit/s. The way the chip is started
//! follows sys/dev/pci/if_aq_pci.c of OpenBSD at commit
//! 78428be2acd1786c21b559b20c911d613d4b9131 (SHA-256
//! c23e096c79870ea2f734162d5f4104b825d9343a12c2d948f6e4be29b51d4f49), under
//! the terms in LICENSE.
mod chip;
mod engine;
mod mapping;
mod registers;
mod rings;
mod second;

use super::{
    bus,
    pcie::{self, Mmio},
    watch,
};
use crate::{
    drivers::{pci::{self, PciDevice}, pci_msi},
    memory::{address::PhysAddr, virtual_mem},
    sync::spinlock::Spinlock,
};
use alloc::{boxed::Box, vec::Vec};
use chip::Chip;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use engine::Engine;
use mapping::Mapping;
use rings::Rings;

pub const IDS: &[u16] = &chip::IDS;
pub const SECOND_IDS: &[u16] = &second::IDS;
pub const NAME: &str = "Aquantia AQtion Ethernet";
const MASTER: u32 = 1 << 2;

struct Device {
    pci: PciDevice,
    engine: Engine<Mmio>,
    /// Message instead of the shared line
    message: Option<u8>,
}

static DEVICE: Spinlock<Option<Device>> = Spinlock::new(None);
/// The device is out of its place to be started anew.
static AWAY: AtomicBool = AtomicBool::new(false);
/// Registers for the interrupt handler, which must not take the lock. 0 while
/// the chip is stopped
static ARMED: AtomicU64 = AtomicU64::new(0);
static MAPPED: Spinlock<Option<Mapping>> = Spinlock::new(None);

/// Whether the adapter may reach memory by itself
fn allow_memory(p: &PciDevice, allowed: bool) {
    let command = pci::pci_config_read32(p.bus, p.device, p.function, 4) & 0xffff & !MASTER;
    pci::pci_config_write32(p.bus, p.device, p.function, 4, command | if allowed { MASTER } else { 0 });
}

impl Device {
    fn start(&mut self) -> bus::Result<u32> {
        self.engine.start(|allowed| allow_memory(&self.pci, allowed))
    }
    fn stop(&mut self) {
        self.engine.stop(|allowed| allow_memory(&self.pci, allowed));
    }
    fn release_interrupt(&self) {
        match self.message {
            Some(vector) => pci_msi::disable_msi(&self.pci, vector),
            None => crate::arch::x86::irq::unregister_handler(self.pci.interrupt_line, interrupt),
        }
    }
}

fn interrupt(_: u8) {
    let base = ARMED.load(Ordering::Acquire);
    // Only a registered interface may deliver frames, in the same order as polling.
    if base != 0 && Chip::events(&mut Mmio(base)) && super::serves(NAME) {
        crate::net::poll_primary_rx();
    }
}

fn attach(p: &PciDevice) -> bus::Result<()> {
    {
        // Both under the lock, or the end of a restart falls between them.
        let device = DEVICE.lock();
        if device.is_some() || AWAY.load(Ordering::Acquire) {
            return Err("another adapter of this family is in use");
        }
    }
    let physical = pcie::window(&p.bars, 0).ok_or("no memory window")?;
    let pages = Chip { id: p.device_id, messages: false }.pages();
    let known = *MAPPED.lock();
    let base = match known.and_then(|m| m.serves(physical, pages)) {
        Some(base) => base,
        None => {
            let base = virtual_mem::map_mmio(PhysAddr::new(physical), pages).ok_or("mapping failed")?.as_u64();
            *MAPPED.lock() = Some(Mapping { physical, base, pages });
            base
        }
    };
    pcie::wake(p);
    let rings = Rings::allocate().ok_or("out of memory")?;
    let message = pci_msi::enable_msi(p);
    if let Some(vector) = message {
        pci_msi::register_msi_handler(vector, interrupt);
    }
    let chip = Chip { id: p.device_id, messages: message.is_some() };
    let mut device = Device { pci: p.clone(), engine: Engine::new(chip, Mmio(base), rings), message };
    let firmware = match device.start() {
        Ok(firmware) => firmware,
        Err(why) => {
            if let Some(vector) = message {
                pci_msi::disable_msi(p, vector);
            }
            return Err(why);
        }
    };
    let irq = p.interrupt_line;
    *DEVICE.lock() = Some(device);
    ARMED.store(base, Ordering::Release);
    if message.is_none() && irq > 0 && irq < 32 {
        crate::arch::x86::irq::register_irq(irq, interrupt);
        if crate::arch::x86::apic::is_initialized() {
            crate::arch::x86::ioapic::unmask_irq(irq);
        } else {
            crate::arch::x86::pic::unmask(irq);
        }
    }
    Chip::listen(&mut Mmio(base));
    let (major, minor, build) = (firmware >> 24, firmware >> 16 & 0xff, firmware & 0xffff);
    crate::serial_println!("[OK] {} ({:04x}, firmware {}.{}.{})", NAME, p.device_id, major, minor, build);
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
        let Some(d) = device.as_mut() else { return false };
        d.engine.transmit(data)
    }
    fn poll_rx_into(&mut self, out: &mut Vec<Vec<u8>>) {
        if let Some(d) = DEVICE.lock().as_mut() {
            d.engine.poll(out);
        }
    }
    fn get_mac(&self) -> [u8; 6] {
        DEVICE.lock().as_ref().map_or([0; 6], |d| d.engine.mac)
    }
    fn link_up(&self) -> bool {
        DEVICE.lock().as_ref().is_some_and(|d| d.engine.link().is_some())
    }
    fn tend(&mut self, now: u32) -> bool {
        let mut device = DEVICE.lock();
        let Some(d) = device.as_mut() else { return false };
        let due = d.engine.stuck(now);
        if due {
            crate::serial_println!("[WARN] {}: the chip sent nothing for five seconds", NAME);
        }
        due
    }
    fn restart(&mut self) {
        AWAY.store(true, Ordering::Release);
        let taken = DEVICE.lock().take();
        if let Some(mut d) = taken {
            // The handler of the interrupt uses the registers without the lock.
            let base = ARMED.swap(0, Ordering::SeqCst);
            d.stop();
            // After a failure it stays in its place without a link, until it
            // is pulled out or the driver starts again.
            let result = d.start();
            if result.is_ok() {
                ARMED.store(base, Ordering::SeqCst);
                Chip::listen(&mut d.engine.regs);
            }
            crate::serial_println!("[WARN] {}: started anew: {:?}", NAME, result.map(|_| ()));
            *DEVICE.lock() = Some(d);
        }
        AWAY.store(false, Ordering::Release);
    }
    fn place(&self) -> Option<(u8, u8, u8)> {
        DEVICE.lock().as_ref().map(|d| (d.pci.bus, d.pci.device, d.pci.function))
    }
    fn retire(&mut self) -> bool {
        let Some(mut old) = DEVICE.lock().take() else { return false };
        ARMED.store(0, Ordering::SeqCst);
        old.stop();
        old.release_interrupt();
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
