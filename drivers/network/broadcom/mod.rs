//! Broadcom NetXtreme and NetLink network adapters from the 5755 to the 57795,
//! in many notebooks and office computers from 2006 to 2014.
//!
//! The steps of the chip are in `chip.rs`, the port in `port.rs`. Chips with a
//! second processor for remote management (5717 to 5720, 5761, 5762) are left
//! alone. Matching an ID does not mean that the board has been tried.
use super::{pcie::{self, Mmio}, watch::{Sign, Watch}};
use crate::drivers::{pci::{self, PciDevice}, pci_msi};
use crate::memory::{address::PhysAddr, virtual_mem};
use crate::sync::spinlock::Spinlock;
use alloc::{boxed::Box, vec::Vec};
use chip::{Chip, Kind};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use port::Link;
use registers::{BOX_EVENTS, STATE, STATE_QUIET};
use rings::Rings;
use super::{bus::{Bus, Result}, dma::Area};

mod chip;
mod port;
mod registers;
mod rings;

pub const NAME: &str = "Broadcom Gigabit Ethernet";
pub(crate) const IDS: &[u16] = &[
    0x165a, 0x1673, 0x1674, 0x167b, // 5722, 5755, 5756
    0x167a, 0x1672, 0x167f, 0x1693, 0x169a, 0x169b, // 5754, 5786, 5787
    0x165b, 0x1684, 0x1698, // 5723, 5764, 5784
    0x1690, 0x1691, 0x1692, 0x1694, // 57760, 57780, 57788, 57790
    0x1682, 0x1686, 0x16b0, 0x16b1, 0x16b2, 0x16b3, 0x16b4, 0x16b5, 0x16b6, 0x16b7, // 57761 to 57795
];

/// Registers and the place on the PCI bus
struct Board {
    regs: Mmio,
    place: (u8, u8, u8),
}

impl Bus for Board {
    fn read8(&self, reg: u32) -> u8 {
        self.regs.read8(reg)
    }
    fn read16(&self, reg: u32) -> u16 {
        self.regs.read16(reg)
    }
    fn read32(&self, reg: u32) -> u32 {
        self.regs.read32(reg)
    }
    fn write8(&mut self, reg: u32, value: u8) {
        self.regs.write8(reg, value)
    }
    fn write16(&mut self, reg: u32, value: u16) {
        self.regs.write16(reg, value)
    }
    fn write32(&mut self, reg: u32, value: u32) {
        self.regs.write32(reg, value)
    }
    fn wait_us(&self, us: u64) {
        self.regs.wait_us(us)
    }
}
impl Chip for Board {
    fn config(&self, at: u8) -> u32 {
        let (bus, device, function) = self.place;
        pci::pci_config_read32(bus, device, function, at)
    }
    fn set_config(&mut self, at: u8, value: u32) {
        let (bus, device, function) = self.place;
        pci::pci_config_write32(bus, device, function, at, value)
    }
}

struct Device {
    board: Board,
    kind: Kind,
    irq: u8,
    /// Message instead of the shared line
    message: Option<(PciDevice, u8)>,
    mac: [u8; 6],
    rings: Rings,
    watch: Watch,
    link: Option<Link>,
    /// When the port was asked last
    asked: u32,
}

static DEVICE: Spinlock<Option<Device>> = Spinlock::new(None);
/// The device is out of `DEVICE` to be started anew.
static AWAY: AtomicBool = AtomicBool::new(false);
/// Registers stay mapped for the next start.
static MAPPED: Spinlock<Option<(u64, u64)>> = Spinlock::new(None);
/// The interrupt reads the report without a lock, so the memory of a device
/// that was given up is kept for the next one.
static SPARE: Spinlock<Option<Area>> = Spinlock::new(None);

static IRQ_MMIO: AtomicU64 = AtomicU64::new(0);
/// These are set before `IRQ_MMIO`.
static IRQ_REPORT: AtomicU64 = AtomicU64::new(0);
static IRQ_SHARED: AtomicBool = AtomicBool::new(false);
static IRQ_TAG: AtomicU32 = AtomicU32::new(0);

fn map(p: &PciDevice) -> Result<u64> {
    let physical = pcie::window(&p.bars, 0).ok_or("no memory window")?;
    let mut mapped = MAPPED.lock();
    match *mapped {
        Some((address, base)) if address == physical => Ok(base),
        _ => {
            // 64 KiB
            let base = virtual_mem::map_mmio(PhysAddr::new(physical), 16).ok_or("mapping failed")?.as_u64();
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
    let mut board = Board { regs: Mmio(base), place: (p.bus, p.device, p.function) };
    let kind = chip::identify(&board, p.device_id)?;
    let spare = SPARE.lock().take();
    let area = spare.or_else(|| Area::allocate(rings::PAGES)).ok_or("out of memory")?;
    let mut rings = Rings::new(area, kind.returned()).ok_or("out of memory")?;
    let mac = match chip::start(&mut board, &kind, rings.places()) {
        Ok(mac) => mac,
        Err(why) => {
            // The rings go back to the system, so the chip must let go of them.
            chip::stop(&mut board, &kind);
            *SPARE.lock() = Some(rings.area);
            return Err(why);
        }
    };
    rings.open(&mut board);
    let irq = p.interrupt_line;
    let vector = pci_msi::enable_msi(p);
    IRQ_REPORT.store(rings.report(), Ordering::SeqCst);
    IRQ_SHARED.store(vector.is_none(), Ordering::SeqCst);
    IRQ_TAG.store(0, Ordering::SeqCst);
    *DEVICE.lock() = Some(Device {
        board,
        kind,
        irq,
        message: vector.map(|v| (p.clone(), v)),
        mac,
        rings,
        watch: Watch::default(),
        link: None,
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
        chip::listen(&mut device.board, 0);
    }
    crate::serial_println!(
        "[OK] Broadcom network 14e4:{:04x}, chip {:x} ({} {})",
        p.device_id, kind.number, if vector.is_some() { "MSI" } else { "IRQ" }, vector.unwrap_or(irq),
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
    // The number of the report. That memory is never given back.
    let tag = unsafe { ((IRQ_REPORT.load(Ordering::SeqCst) + 4) as *const u32).read_volatile() } & 0xff;
    let known = IRQ_TAG.swap(tag, Ordering::SeqCst) == tag;
    if known && IRQ_SHARED.load(Ordering::SeqCst) && regs.read32(STATE) & STATE_QUIET != 0 {
        return;
    }
    regs.write32(BOX_EVENTS, 1);
    if super::serves(NAME) {
        crate::net::poll_primary_rx();
    }
    // Given up in the meantime: it must stay silent. A report that came after
    // this one raises the next event.
    if IRQ_MMIO.load(Ordering::SeqCst) != 0 {
        regs.write32(BOX_EVENTS, tag << 24);
    }
}

impl Device {
    fn sign(&self) -> Sign {
        // Pulled out, which others take care of
        if chip::gone(&self.board) {
            Sign::Idle
        } else if !chip::works(&self.board) {
            Sign::Off
        } else if self.link.is_none() {
            Sign::Idle
        } else {
            self.rings.oldest().map_or(Sign::Idle, Sign::Sending)
        }
    }

    /// The chip does not follow the port by itself.
    fn follow(&mut self, now: u32) {
        if now.wrapping_sub(self.asked) < 500 || chip::gone(&self.board) {
            return;
        }
        self.asked = now;
        let link = port::link(&mut self.board);
        if link != self.link {
            if let Some(link) = link {
                chip::follow(&mut self.board, link);
            }
            self.link = link;
        }
    }

    /// Frames in the rings are lost.
    fn restart(&mut self) -> Result<()> {
        chip::stop(&mut self.board, &self.kind);
        self.rings.clear();
        self.link = None;
        let started = chip::start(&mut self.board, &self.kind, self.rings.places());
        match started {
            Ok(_) => self.rings.open(&mut self.board),
            Err(_) => chip::stop(&mut self.board, &self.kind),
        }
        started.map(|_| ())
    }
}

struct Driver;
impl super::NetworkDriver for Driver {
    fn name(&self) -> &str {
        NAME
    }
    fn transmit(&mut self, data: &[u8]) -> bool {
        DEVICE.lock().as_mut().is_some_and(|d| d.rings.transmit(&mut d.board, data))
    }
    fn poll_rx_into(&mut self, out: &mut Vec<Vec<u8>>) {
        if let Some(d) = DEVICE.lock().as_mut() {
            d.rings.receive(&mut d.board, out);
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
            let why = if sign == Sign::Off { "had switched itself off" } else { "sent nothing for five seconds" };
            crate::serial_println!("[WARN] Broadcom network: the chip {}", why);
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
            IRQ_TAG.store(0, Ordering::SeqCst);
            IRQ_MMIO.store(base, Ordering::SeqCst);
            if result.is_ok() {
                chip::listen(&mut device.board, 0);
            }
            crate::serial_println!("[WARN] Broadcom network: started anew: {:?}", result);
            *DEVICE.lock() = Some(device);
        }
        AWAY.store(false, Ordering::Release);
    }
    fn place(&self) -> Option<(u8, u8, u8)> {
        DEVICE.lock().as_ref().map(|d| d.board.place)
    }
    fn retire(&mut self) -> bool {
        let Some(mut old) = DEVICE.lock().take() else { return false };
        IRQ_MMIO.store(0, Ordering::SeqCst);
        chip::stop(&mut old.board, &old.kind);
        match &old.message {
            Some((p, vector)) => pci_msi::disable_msi(p, *vector),
            None => crate::arch::x86::irq::unregister_handler(old.irq, interrupt),
        }
        *SPARE.lock() = Some(old.rings.area);
        true
    }
}

pub fn probe(p: &PciDevice) -> Option<Box<dyn crate::drivers::hal::Driver>> {
    match attach(p) {
        Ok(()) => super::create_hal_driver(NAME),
        Err(why) => {
            crate::serial_println!("[WARN] Broadcom network 14e4:{:04x}: {}", p.device_id, why);
            None
        }
    }
}
