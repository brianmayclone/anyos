//! NVIDIA nForce network adapters (MCP51 to MCP89), on boards and in notebooks
//! with chipsets of NVIDIA from 2005 to 2010.
//!
//! The steps of the chip are in `chip.rs`, the port in `port.rs`. The chips
//! before the MCP51 use other rings and are not served. Matching an ID does
//! not mean that the board has been tried.
use super::{bus::Result, pcie::{self, Mmio}, watch::{Sign, Watch}};
use crate::drivers::pci::{self, PciDevice};
use crate::memory::{address::PhysAddr, virtual_mem};
use crate::sync::spinlock::Spinlock;
use alloc::{boxed::Box, vec::Vec};
use chip::Chip;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use port::Link;
use rings::Rings;

mod chip;
mod port;
mod registers;
mod rings;

pub const NAME: &str = "NVIDIA nForce Ethernet";
pub(crate) const IDS: &[u16] = &[
    0x0268, 0x0269, 0x0372, 0x0373, 0x03e5, 0x03e6, 0x03ee, 0x03ef, 0x0450, 0x0451, 0x0452, 0x0453,
    0x054c, 0x054d, 0x054e, 0x054f, 0x0760, 0x0761, 0x0762, 0x0763, 0x07dc, 0x07dd, 0x07de, 0x07df,
    0x0ab0, 0x0ab1, 0x0ab2, 0x0ab3, 0x0d7d,
];

type Place = (u8, u8, u8);

struct Device {
    regs: Mmio,
    place: Place,
    chip: Chip,
    irq: u8,
    mac: [u8; 6],
    rings: Rings,
    watch: Watch,
    link: Option<Link>,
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
/// The chip has told that it cannot go on.
static BROKEN: AtomicBool = AtomicBool::new(false);
/// The address gets lost while the computer sleeps.
static ADDRESS: Spinlock<Option<(Place, [u8; 6])>> = Spinlock::new(None);

fn map(p: &PciDevice) -> Result<u64> {
    let physical = pcie::window(&p.bars, 0).ok_or("no memory window")?;
    let mut mapped = MAPPED.lock();
    match *mapped {
        Some((address, base)) if address == physical => Ok(base),
        _ => {
            let base = virtual_mem::map_mmio(PhysAddr::new(physical), 1).ok_or("mapping failed")?.as_u64();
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
    let revision = pci::pci_config_read32(p.bus, p.device, p.function, 8) as u8;
    let kind = chip::kind(p.device_id, revision).ok_or("unknown chip")?;
    // A chip that is running must not write into rings that are new to it.
    let chip = chip::take_over(&mut regs, kind)?;
    let place = (p.bus, p.device, p.function);
    let known = ADDRESS.lock().filter(|(at, _)| *at == place).map(|(_, mac)| mac);
    let ready = known.or_else(|| chip::address(&regs, &kind)).ok_or("no valid address");
    let ready = ready.and_then(|mac| Ok((mac, Rings::new(kind.limit).ok_or("out of memory")?)));
    let (mac, rings) = match ready {
        Ok(ready) => ready,
        Err(why) => {
            chip::let_go(&mut regs, &kind);
            return Err(why);
        }
    };
    *ADDRESS.lock() = Some((place, mac));
    if let Err(why) = chip::start(&mut regs, &chip, &rings.places(), mac) {
        // The rings go back to the system, so the chip must let go of them.
        chip::stop(&mut regs, &chip);
        chip::hand_back(&mut regs, &chip, mac);
        return Err(why);
    }
    let irq = p.interrupt_line;
    BROKEN.store(false, Ordering::SeqCst);
    *DEVICE.lock() = Some(Device {
        regs,
        place,
        chip,
        irq,
        mac,
        rings,
        watch: Watch::default(),
        link: None,
        failed: false,
        asked: 0,
    });
    IRQ_MMIO.store(base, Ordering::SeqCst);
    // Without any interrupt `net::worker` fetches the frames, a little later.
    // Messages do not arrive on many of these boards, so the line is used.
    if irq > 0 && irq < 32 {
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
        "[OK] NVIDIA network 10de:{:04x}, {} revision {:x}, port {:?}{} (IRQ {})",
        p.device_id, kind.name, revision, chip.port, if chip.shared { ", shared with the management" } else { "" }, irq,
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
    let events = chip::event(&mut regs);
    if events == 0 {
        return;
    }
    if events & registers::BROKEN != 0 {
        BROKEN.store(true, Ordering::SeqCst);
    }
    if super::serves(NAME) {
        crate::net::poll_primary_rx();
    }
}

impl Device {
    fn sign(&self) -> Sign {
        // Pulled out, which others take care of
        if chip::gone(&self.regs) {
            Sign::Idle
        } else if self.failed || BROKEN.load(Ordering::SeqCst) {
            Sign::Off
        } else if self.link.is_none() {
            Sign::Idle
        } else if !chip::works(&self.regs) {
            Sign::Off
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
        let link = port::link(&mut self.regs, &self.chip.port);
        if link != self.link {
            chip::follow(&mut self.regs, &self.chip, link);
            self.link = link;
        }
    }

    /// Frames in the rings are lost.
    fn restart(&mut self) -> Result<()> {
        chip::stop(&mut self.regs, &self.chip);
        self.rings.clear();
        self.link = None;
        let started = chip::start(&mut self.regs, &self.chip, &self.rings.places(), self.mac);
        if started.is_err() {
            chip::stop(&mut self.regs, &self.chip);
        }
        self.failed = started.is_err();
        BROKEN.store(false, Ordering::SeqCst);
        started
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
                _ => "sent nothing for five seconds",
            };
            crate::serial_println!("[WARN] NVIDIA network: the chip {}", why);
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
            crate::serial_println!("[WARN] NVIDIA network: started anew: {:?}", result);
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
        chip::stop(&mut old.regs, &old.chip);
        chip::hand_back(&mut old.regs, &old.chip, old.mac);
        crate::arch::x86::irq::unregister_handler(old.irq, interrupt);
        true
    }
}

pub fn probe(p: &PciDevice) -> Option<Box<dyn crate::drivers::hal::Driver>> {
    match attach(p) {
        Ok(()) => super::create_hal_driver(NAME),
        Err(why) => {
            crate::serial_println!("[WARN] NVIDIA network 10de:{:04x}: {}", p.device_id, why);
            None
        }
    }
}
