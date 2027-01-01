//! Realtek network adapters: RTL8168, RTL8111, RTL810x and RTL8169 with up to
//! 1 Gbit/s, RTL8125, RTL8126 and RTL8127 with 2.5, 5 and 10 Gbit/s.
mod corrections;
mod gigabit;
mod layout;
mod multigig;
mod patch;
mod registers;
mod rings;
#[rustfmt::skip]
mod tables;

use super::{
    bus::{self, Bus},
    pcie::{self, Mmio},
    watch::{Sign, Watch},
};
use crate::{
    drivers::{firmware::File, pci::{self, PciDevice}, pci_msi},
    memory::{address::PhysAddr, virtual_mem},
    net::health::ChipHealth,
    sync::spinlock::Spinlock,
};
use alloc::{boxed::Box, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use rings::{Rings, BUFFER};

pub const GIGABIT_IDS: &[u16] = &[0x8168, 0x8136, 0x8161, 0x8162, 0x8167, 0x8169, 0x2502, 0x2600];
/// Names in the device list, where sleep looks for them
pub const GIGABIT_NAME: &str = "Realtek Gigabit Ethernet";
pub const MULTIGIG_NAME: &str = "Realtek Multi-Gigabit Ethernet";
pub const MULTIGIG_IDS: &[u16] = &[0x8125, 0x8126, 0x8127, 0x3000, 0x5000];

#[derive(Clone, Copy)]
enum Chip {
    Gigabit(gigabit::Chip),
    Multigig(multigig::Chip),
}

struct Device {
    /// On the PCI bus
    place: (u8, u8, u8),
    chip: Chip,
    regs: Mmio,
    rings: Rings,
    mac: [u8; 6],
    irq: u8,
    /// Message instead of the shared line
    message: Option<(PciDevice, u8)>,
    watch: Watch,
    /// Without gigabit
    slow: bool,
    /// Corrections from the maker
    patch: Option<patch::Patch>,
}

impl Device {
    /// Frames wait in the ring.
    fn send(&mut self) {
        match self.chip {
            Chip::Gigabit(_) => gigabit::Chip::send(&mut self.regs),
            Chip::Multigig(_) => multigig::Chip::send(&mut self.regs),
        }
    }

    fn sign(&self) -> Sign {
        const WORKS: u8 = registers::TX_ON | registers::RX_ON;
        match self.regs.read8(registers::COMMAND) {
            // Pulled out, which others take care of
            u8::MAX => Sign::Idle,
            command if command & WORKS != WORKS => Sign::Off,
            _ if self.regs.read8(registers::LINK) & 2 == 0 => Sign::Idle,
            _ => self.rings.oldest().map_or(Sign::Idle, Sign::Sending),
        }
    }

    fn listen(&mut self) {
        match self.chip {
            Chip::Gigabit(_) => gigabit::Chip::listen(&mut self.regs),
            Chip::Multigig(_) => multigig::Chip::listen(&mut self.regs),
        }
    }

    /// Frames in the rings are lost. Events stay unannounced.
    fn restart(&mut self) -> bus::Result<()> {
        // Until then the chip may still write into the rings.
        self.stop()?;
        self.rings.clear();
        self.start()
    }

    fn start(&mut self) -> bus::Result<()> {
        self.start_plain()?;
        let Some(patch) = &self.patch else { return Ok(()) };
        // The chip must be ours and awake for this, but quiet.
        match self.chip {
            Chip::Gigabit(c) => c.stop(&mut self.regs),
            Chip::Multigig(c) => c.stop(&mut self.regs),
        }?;
        if let Err(why) = corrections::apply(&mut self.regs, patch) {
            crate::serial_println!("[WARN] Realtek network: {}, going on without them", why);
            self.patch = None;
        }
        self.start_plain()
    }
    fn start_plain(&mut self) -> bus::Result<()> {
        let (rx, tx) = self.rings.bases();
        self.mac = match self.chip {
            Chip::Gigabit(c) => c.start(&mut self.regs, rx, tx, BUFFER as u16).map(|(mac, late)| {
                if late != Default::default() {
                    crate::serial_println!("[WARN] Realtek RTL8168: the chip was slow to start: {:?}", late);
                }
                mac
            }),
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

/// Let the adapter send messages. They need no line that the firmware has to
/// describe and that other devices share.
fn use_messages(slot: &Slot, p: &PciDevice) -> Option<(PciDevice, u8)> {
    let vector = pci_msi::enable_msi(p)?;
    pci_msi::register_msi_handler(vector, slot.irq);
    Some((p.clone(), vector))
}

fn allow_line(p: &PciDevice) {
    let command = pci::pci_config_read16(p.bus, p.device, p.function, 4);
    pci::pci_config_write32(p.bus, p.device, p.function, 4, u32::from(command & !(1 << 10)));
}

/// One adapter of each family can be in use.
struct Slot {
    device: Spinlock<Option<Device>>,
    /// The device is out of its slot to be started anew.
    away: AtomicBool,
    /// Registers for the interrupt handler, which must not take the lock.
    armed: AtomicU64,
    interrupts: AtomicU32,
    /// Physical address and mapping, kept for the next start.
    mapped: Spinlock<Option<(u64, u64)>>,
    name: &'static str,
    irq: fn(u8),
}

static GIGABIT: Slot = Slot {
    device: Spinlock::new(None),
    away: AtomicBool::new(false),
    armed: AtomicU64::new(0),
    interrupts: AtomicU32::new(0),
    mapped: Spinlock::new(None),
    name: "Realtek RTL8168",
    irq: |_| {
        let base = GIGABIT.armed.load(Ordering::SeqCst);
        interrupt(&GIGABIT, gigabit::Chip::events);
        // The adapter was given up in the meantime, and must stay silent.
        if base != 0 && GIGABIT.armed.load(Ordering::SeqCst) == 0 {
            gigabit::Chip::silence(&mut Mmio(base));
        }
    },
};
static MULTIGIG: Slot = Slot {
    device: Spinlock::new(None),
    away: AtomicBool::new(false),
    armed: AtomicU64::new(0),
    interrupts: AtomicU32::new(0),
    mapped: Spinlock::new(None),
    name: "Realtek RTL8125",
    irq: |_| interrupt(&MULTIGIG, multigig::Chip::events),
};

fn interrupt(slot: &Slot, events: fn(&mut Mmio) -> Option<bool>) {
    let base = slot.armed.load(Ordering::Acquire);
    // Only the selected interface may deliver frames, in the same order as polling.
    slot.interrupts.fetch_add(1, Ordering::Relaxed);
    if base != 0 && events(&mut Mmio(base)) == Some(true) && super::serves(slot.name) {
        crate::net::poll_primary_rx();
    }
}

/// Memory window with the registers. Old chips have it in the second slot,
/// PCI Express ones in the third.
fn registers(bars: &[u32; 6]) -> Option<u64> {
    pcie::window(bars, 2).or_else(|| pcie::window(bars, 1))
}

fn in_use(slot: &Slot) -> bool {
    // Both under the lock, or the end of a restart falls between them.
    let device = slot.device.lock();
    device.is_some() || slot.away.load(Ordering::Acquire)
}

fn attach(slot: &'static Slot, p: &PciDevice, multi: bool) -> bus::Result<()> {
    if in_use(slot) {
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
    pcie::wake(p);
    let regs = Mmio(base);
    let version = regs.read32(registers::TX_CONFIG);
    if version == u32::MAX {
        return Err("the chip does not answer");
    }
    let (chip, layout, name) = if multi {
        let chip = multigig::Chip::identify(version).ok_or("unknown chip version")?;
        let layout = layout::multigig(chip.short_rx(), chip.short_tx());
        (Chip::Multigig(chip), layout, chip.name())
    } else {
        (Chip::Gigabit(gigabit::Chip::identify(version)), layout::GIGABIT, GIGABIT_NAME)
    };
    let rings = Rings::allocate(layout).ok_or("out of memory")?;
    let place = (p.bus, p.device, p.function);
    let mut device = Device { place, chip, regs, rings, mac: [0; 6], irq: p.interrupt_line, message: None, watch: Watch::default(), slow: p.device_id == 0x8136, patch: None };
    if matches!(chip, Chip::Gigabit(c) if c.messages) {
        device.message = use_messages(slot, p);
    }
    if let Err(why) = device.start() {
        let stopped = device.stop();
        if let Some((p, vector)) = &device.message {
            pci_msi::disable_msi(p, *vector);
        }
        if stopped.is_err() {
            // The chip may still write into the rings.
            core::mem::forget(device);
        }
        return Err(why);
    }
    let irq = device.irq;
    let message = device.message.as_ref().map(|(_, vector)| *vector);
    slot.armed.store(base, Ordering::Release);
    device.listen();
    *slot.device.lock() = Some(device);
    if message.is_some() {
        // What came up before now was not acknowledged, and nothing else would
        // be announced until it is. `net::worker` fetches the frames.
        (slot.irq)(0);
    } else if irq > 0 && irq < 32 {
        allow_line(p);
        crate::arch::x86::irq::register_irq(irq, slot.irq);
        if crate::arch::x86::apic::is_initialized() {
            crate::arch::x86::ioapic::unmask_irq(irq);
        } else {
            crate::arch::x86::pic::unmask(irq);
        }
    }
    match message {
        Some(vector) => crate::serial_println!("[OK] {} (version {:08x}, MSI {})", name, version & 0x7cf0_0000, vector),
        None => crate::serial_println!("[OK] {} (version {:08x}, IRQ {})", name, version & 0x7cf0_0000, irq),
    }
    super::register(Box::new(Handle(slot)));
    Ok(())
}

/// Once the files can be read: start the adapters anew with the corrections of
/// the maker. Only on request (`realtek_fw`), as no device was tried with them.
pub(crate) fn correct(params: &str) {
    if !params.split_ascii_whitespace().any(|token| token == "realtek_fw") {
        return;
    }
    for slot in [&GIGABIT, &MULTIGIG] {
        let known = slot.device.lock().as_ref().map(|d| (d.regs.read32(registers::TX_CONFIG), d.slow));
        let Some(name) = known.and_then(|(version, slow)| corrections::file(version, slow)) else { continue };
        let path = alloc::format!("/System/Drivers/ethernet/{}", name);
        let file = File::open(&path).and_then(|f| f.contents(64 * 1024));
        let Some(patch) = file.and_then(|file| patch::Patch::read(&file)) else {
            crate::serial_println!("[WARN] {}: {} is missing or damaged", slot.name, name);
            continue;
        };
        if let Some(d) = slot.device.lock().as_mut() {
            d.patch = Some(patch);
        }
        let started = start_anew(slot);
        let kept = slot.device.lock().as_mut().is_some_and(|d| match started {
            true => d.patch.is_some(),
            false => {
                d.patch = None;
                false
            }
        });
        if kept {
            crate::serial_println!("[OK] {}: {} applied", slot.name, name);
            continue;
        }
        // It worked without them before.
        let works = started || start_anew(slot);
        crate::serial_println!("[WARN] {}: {} not applied, the adapter {}", slot.name, name, if works { "works without it" } else { "does not start" });
    }
}

/// False if there is no adapter or it does not start.
fn start_anew(slot: &Slot) -> bool {
    slot.away.store(true, Ordering::Release);
    let taken = slot.device.lock().take();
    let mut works = false;
    if let Some(mut d) = taken {
        // The handler of the interrupt uses the registers without the lock.
        let base = slot.armed.swap(0, Ordering::SeqCst);
        let result = d.restart();
        slot.armed.store(base, Ordering::SeqCst);
        works = result.is_ok();
        if works {
            d.listen();
        }
        crate::serial_println!("[WARN] {}: started anew: {:?}", slot.name, result);
        *slot.device.lock() = Some(d);
    }
    slot.away.store(false, Ordering::Release);
    works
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
        d.send();
        true
    }
    fn poll_rx_into(&mut self, out: &mut Vec<Vec<u8>>) {
        if let Some(d) = self.0.device.lock().as_mut() {
            d.rings.poll(out);
            // A chip that just finished may miss the request for the next
            // frame, and then waits for one more that never comes.
            if d.rings.unsent() {
                d.send();
            }
        }
    }
    fn get_mac(&self) -> [u8; 6] {
        self.0.device.lock().as_ref().map_or([0; 6], |d| d.mac)
    }
    fn link_up(&self) -> bool {
        self.0.device.lock().as_ref().is_some_and(|d| d.regs.read8(registers::LINK) & 2 != 0)
    }
    fn health(&self) -> Option<ChipHealth> {
        let device = self.0.device.lock();
        let d = device.as_ref()?;
        let (unread, unsent) = d.rings.waiting();
        let (state, allowed) = match d.chip {
            Chip::Gigabit(_) => gigabit::Chip::state(&d.regs),
            Chip::Multigig(_) => multigig::Chip::state(&d.regs),
        };
        let registers = [state, allowed, d.regs.read8(registers::COMMAND).into()];
        Some(ChipHealth { interrupts: self.0.interrupts.load(Ordering::Relaxed), unread, unsent, registers })
    }
    fn tend(&mut self, now: u32) -> bool {
        let mut device = self.0.device.lock();
        let Some(d) = device.as_mut() else { return false };
        let sign = d.sign();
        let due = d.watch.look(sign, now);
        if due {
            let why = if sign == Sign::Off { "had switched itself off" } else { "sent nothing for five seconds" };
            crate::serial_println!("[WARN] {}: the chip {}", self.0.name, why);
        }
        due
    }
    fn restart(&mut self) {
        start_anew(self.0);
    }
    fn place(&self) -> Option<(u8, u8, u8)> {
        self.0.device.lock().as_ref().map(|d| d.place)
    }
    fn retire(&mut self) -> bool {
        let Some(mut old) = self.0.device.lock().take() else { return false };
        self.0.armed.store(0, Ordering::SeqCst);
        let stopped = old.stop();
        match &old.message {
            Some((p, vector)) => pci_msi::disable_msi(p, *vector),
            None => crate::arch::x86::irq::unregister_handler(old.irq, self.0.irq),
        }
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
        Ok(()) => super::create_hal_driver(if multi { MULTIGIG_NAME } else { GIGABIT_NAME }),
        Err(why) => {
            crate::serial_println!("  Realtek network {:04x}: {}", p.device_id, why);
            None
        }
    }
}
