//! Marvell Yukon 2 network adapters (88E8035 to 88E8072), on many boards and in
//! many notebooks from 2005 to 2011.
//!
//! The steps of the chip are in `chip.rs`, the port in `port.rs`. Only the
//! first port of an adapter with two is used. Matching an ID does not mean
//! that the board has been tried.
use super::{pcie::{self, Mmio}, watch::{Sign, Watch}};
use crate::drivers::{pci::{self, PciDevice}, pci_msi};
use crate::memory::{address::PhysAddr, virtual_mem};
use crate::sync::spinlock::Spinlock;
use alloc::{boxed::Box, vec::Vec};
use chip::Kind;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use port::Link;
use rings::Rings;
use super::{bus::Result, dma::Area};

mod chip;
mod port;
mod registers;
mod rings;

pub const NAME: &str = "Marvell Yukon Ethernet";
/// Marvell
pub(crate) const IDS: &[u16] = &[
    0x4350, 0x4351, 0x4352, 0x4353, 0x4354, 0x4355, 0x4357, 0x435a, // Up to 100 Mbit/s
    0x4360, 0x4361, 0x4362, 0x4363, 0x4364, 0x4365, 0x436a, 0x436b, 0x436c, 0x436d, 0x4370, 0x4380, 0x4381,
];
/// D-Link DGE-560T
pub(crate) const DLINK_IDS: &[u16] = &[0x4b00];
/// Messages of the 88E8036 and 88E8053 get lost.
const LINE_ONLY: [u16; 2] = [0x4351, 0x4362];

struct Device {
    regs: Mmio,
    place: (u8, u8, u8),
    kind: Kind,
    irq: u8,
    /// Message instead of the shared line
    message: Option<(PciDevice, u8)>,
    mac: [u8; 6],
    rings: Rings,
    watch: Watch,
    link: Option<Link>,
    /// What the receiver held at the last look, and the frames until then
    held: Option<(chip::Held, usize)>,
    stalled: bool,
    /// The last restart did not succeed, so the chip is still in its reset.
    failed: bool,
    /// When the port was asked last
    asked: u32,
}

static DEVICE: Spinlock<Option<Device>> = Spinlock::new(None);
/// The device is out of `DEVICE` to be started anew.
static AWAY: AtomicBool = AtomicBool::new(false);
/// Registers stay mapped for the next start.
static MAPPED: Spinlock<Option<(u64, u64)>> = Spinlock::new(None);
static IRQ_MMIO: AtomicU64 = AtomicU64::new(0);

fn map(p: &PciDevice) -> Result<u64> {
    let physical = pcie::window(&p.bars, 0).ok_or("no memory window")?;
    let mut mapped = MAPPED.lock();
    match *mapped {
        Some((address, base)) if address == physical => Ok(base),
        _ => {
            // 16 KiB
            let base = virtual_mem::map_mmio(PhysAddr::new(physical), 4).ok_or("mapping failed")?.as_u64();
            *mapped = Some((physical, base));
            Ok(base)
        }
    }
}

fn in_use() -> bool {
    // Both under the lock, or the end of a restart falls between them.
    let device = DEVICE.lock();
    device.is_some() || AWAY.load(Ordering::Acquire)
}

fn attach(p: &PciDevice) -> Result<()> {
    if in_use() {
        return Err("another adapter of this family is in use");
    }
    let base = map(p)?;
    pcie::wake(p);
    let mut regs = Mmio(base);
    let kind = chip::identify(&mut regs)?;
    // A chip that is running must not write into rings that are new to it.
    chip::stop(&mut regs);
    let area = Area::allocate(rings::PAGES).ok_or("out of memory")?;
    let rings = Rings::new(area, kind.unsure()).ok_or("out of memory")?;
    let mac = match chip::start(&mut regs, &kind, rings.places()) {
        Ok(mac) => mac,
        Err(why) => {
            // The rings go back to the system, so the chip must let go of them.
            chip::stop(&mut regs);
            return Err(why);
        }
    };
    rings.open(&mut regs);
    let irq = p.interrupt_line;
    let line_only = p.vendor_id == 0x11ab && LINE_ONLY.contains(&p.device_id);
    let vector = if line_only { None } else { pci_msi::enable_msi(p) };
    *DEVICE.lock() = Some(Device {
        regs,
        place: (p.bus, p.device, p.function),
        kind,
        irq,
        message: vector.map(|v| (p.clone(), v)),
        mac,
        rings,
        watch: Watch::default(),
        link: None,
        held: None,
        stalled: false,
        failed: false,
        asked: 0,
    });
    IRQ_MMIO.store(base, Ordering::SeqCst);
    // Without any interrupt `net::worker` fetches the frames, a little later.
    if let Some(vector) = vector {
        pci_msi::register_msi_handler(vector, interrupt);
    } else if irq > 0 && irq < 32 {
        let command = pci::pci_config_read32(p.bus, p.device, p.function, 4) & 0xffff;
        pci::pci_config_write32(p.bus, p.device, p.function, 4, command & !(1 << 10));
        crate::arch::x86::irq::register_irq(irq, interrupt);
        if crate::arch::x86::apic::is_initialized() {
            crate::arch::x86::ioapic::unmask_irq(irq);
        }
    }
    if let Some(device) = DEVICE.lock().as_mut() {
        chip::listen(&mut device.regs);
    }
    crate::serial_println!(
        "[OK] Marvell network {:04x}:{:04x}, {:?} revision {} ({} {})",
        p.vendor_id, p.device_id, kind.family, kind.revision,
        if vector.is_some() { "MSI" } else { "IRQ" }, vector.unwrap_or(irq),
    );
    super::register(Box::new(Driver));
    Ok(())
}

fn interrupt(_: u8) {
    let base = IRQ_MMIO.load(Ordering::SeqCst);
    if base == 0 {
        return;
    }
    let mut regs = Mmio(base);
    if !chip::event(&mut regs) {
        return;
    }
    if super::serves(NAME) {
        crate::net::poll_primary_rx();
    }
    // Given up in the meantime: it must stay silent.
    if IRQ_MMIO.load(Ordering::SeqCst) != 0 {
        chip::release(&mut regs);
    }
}

impl Device {
    fn sign(&self) -> Sign {
        // Pulled out, which others take care of
        if chip::gone(&self.regs) {
            Sign::Idle
        } else if self.failed {
            Sign::Off
        } else if self.link.is_none() {
            Sign::Idle
        } else if !chip::works(&self.regs) {
            Sign::Off
        } else if self.stalled {
            Sign::Deaf
        } else {
            self.rings.oldest().map_or(Sign::Idle, Sign::Sending)
        }
    }

    /// The chip does not follow the port by itself.
    fn follow(&mut self, now: u32) {
        if self.failed || now.wrapping_sub(self.asked) < 500 || chip::gone(&self.regs) {
            return;
        }
        self.asked = now;
        chip::clear_faults(&mut self.regs);
        let link = port::link(&mut self.regs, &self.kind);
        if link != self.link {
            chip::follow(&mut self.regs, link);
            self.link = link;
        }
        if link.is_some() && chip::may_stall(&self.regs) {
            let now = (chip::held(&self.regs), self.rings.taken());
            self.stalled = self.held.is_some_and(|old| old.1 == now.1 && now.0.stuck_since(&old.0));
            self.held = Some(now);
        } else {
            (self.held, self.stalled) = (None, false);
        }
    }

    /// Frames in the rings are lost.
    fn restart(&mut self) -> Result<()> {
        chip::stop(&mut self.regs);
        self.rings.clear();
        (self.link, self.held, self.stalled) = (None, None, false);
        let started = chip::start(&mut self.regs, &self.kind, self.rings.places());
        match started {
            Ok(_) => self.rings.open(&mut self.regs),
            Err(_) => chip::stop(&mut self.regs),
        }
        self.failed = started.is_err();
        started.map(|_| ())
    }
}

struct Driver;
impl super::NetworkDriver for Driver {
    fn name(&self) -> &str {
        NAME
    }
    fn transmit(&mut self, data: &[u8]) -> bool {
        DEVICE.lock().as_mut().is_some_and(|d| d.rings.transmit(&mut d.regs, data))
    }
    fn poll_rx_into(&mut self, out: &mut Vec<Vec<u8>>) {
        if let Some(d) = DEVICE.lock().as_mut() {
            d.rings.receive(&mut d.regs, out);
        }
    }
    fn get_mac(&self) -> [u8; 6] {
        DEVICE.lock().as_ref().map_or([0; 6], |d| d.mac)
    }
    fn link_up(&self) -> bool {
        DEVICE.lock().as_ref().is_some_and(|d| d.link.is_some())
    }
    fn tend(&mut self, now: u32) -> bool {
        let mut device = DEVICE.lock();
        let Some(device) = device.as_mut() else { return false };
        device.follow(now);
        let sign = device.sign();
        let due = device.watch.look(sign, now);
        if due {
            let why = match sign {
                Sign::Off => "had switched itself off",
                Sign::Deaf => "kept received frames for five seconds",
                _ => "sent nothing for five seconds",
            };
            crate::serial_println!("[WARN] Marvell network: the chip {}", why);
        }
        due
    }
    fn restart(&mut self) {
        AWAY.store(true, Ordering::Release);
        let taken = DEVICE.lock().take();
        if let Some(mut device) = taken {
            // The interrupt uses the registers without the lock.
            let base = IRQ_MMIO.swap(0, Ordering::SeqCst);
            let result = device.restart();
            IRQ_MMIO.store(base, Ordering::SeqCst);
            if result.is_ok() {
                chip::listen(&mut device.regs);
            }
            crate::serial_println!("[WARN] Marvell network: started anew: {:?}", result);
            *DEVICE.lock() = Some(device);
        }
        AWAY.store(false, Ordering::Release);
    }
    fn place(&self) -> Option<(u8, u8, u8)> {
        DEVICE.lock().as_ref().map(|d| d.place)
    }
    fn retire(&mut self) -> bool {
        let Some(mut old) = DEVICE.lock().take() else { return false };
        IRQ_MMIO.store(0, Ordering::SeqCst);
        chip::stop(&mut old.regs);
        match &old.message {
            Some((p, vector)) => pci_msi::disable_msi(p, *vector),
            None => crate::arch::x86::irq::unregister_handler(old.irq, interrupt),
        }
        true
    }
}

pub fn probe(p: &PciDevice) -> Option<Box<dyn crate::drivers::hal::Driver>> {
    match attach(p) {
        Ok(()) => super::create_hal_driver(NAME),
        Err(why) => {
            crate::serial_println!("[WARN] Marvell network {:04x}:{:04x}: {}", p.vendor_id, p.device_id, why);
            None
        }
    }
}
