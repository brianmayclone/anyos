//! Intel I210, I211, I220, I221, I225 and I226 network adapters, and the 82576
//! they come from: rings, interrupts and the way into the network stack.
//!
//! The steps of the chip are in `igc/chip.rs`. PCI IDs are kept here. Matching
//! an ID alone does not establish that the board has been verified.

use super::{bus::{self, Bus}, dma::Ring, pcie::{self, Mmio}, watch::{Sign, Watch}};
use crate::drivers::{pci::{self, PciDevice}, pci_msi};
use crate::memory::{address::PhysAddr, virtual_mem};
use crate::sync::spinlock::Spinlock;
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::sync::atomic::{fence, AtomicBool, AtomicU64, Ordering};

#[path = "igc/chip.rs"]
mod chip;

const ENTRIES: usize = 256;
const RX_BUF_SIZE: usize = 2048;

/// Entry of a ring. The chip writes its report over the address, so that has to
/// be set again before an entry is used anew.
#[repr(C)]
struct Entry {
    address: u64,
    /// Sending: command and length. Received: state.
    command: u32,
    /// Sending: length, then state. Received: length in the lower half.
    state: u32,
}

struct IgcState {
    /// On the PCI bus
    place: (u8, u8, u8),
    irq: u8,
    /// Message instead of the shared line
    message: Option<(PciDevice, u8)>,
    regs: Mmio,
    mac: [u8; 6],
    /// 82576
    old: bool,
    port: u32,
    watch: Watch,
    rx: Ring<Entry, ENTRIES>,
    tx: Ring<Entry, ENTRIES>,
    rx_next: usize,
    tx_next: usize,
}

/// All buffers free, nothing to send. The chip must be stopped.
fn clear(rx: &Ring<Entry, ENTRIES>, tx: &Ring<Entry, ENTRIES>) {
    for i in 0..ENTRIES {
        let (rx_entry, tx_entry) = (rx.descriptor(i), tx.descriptor(i));
        unsafe {
            rx_entry.write_volatile(Entry { address: rx.buffer_address(i), command: 0, state: 0 });
            // As if the chip had sent it
            tx_entry.write_volatile(Entry { address: 0, command: 0, state: 1 });
        }
    }
    fence(Ordering::Release);
}

impl IgcState {
    fn sign(&self) -> Sign {
        let status = self.regs.read32(chip::STATUS);
        // Pulled out, which others take care of
        if status == u32::MAX {
            return Sign::Idle;
        }
        if !chip::works(&self.regs) {
            return Sign::Off;
        }
        if status & 2 == 0 {
            return Sign::Idle;
        }
        let waits = |i: &usize| unsafe { (&raw const (*self.tx.descriptor(*i)).state).read_volatile() } & 1 == 0;
        let oldest = (self.tx_next..self.tx_next + ENTRIES).map(|i| i % ENTRIES).find(waits);
        oldest.map_or(Sign::Idle, Sign::Sending)
    }

    /// Frames in the rings are lost. Events stay unannounced.
    fn restart(&mut self) -> bus::Result<()> {
        let at = chip::interrupts(self.old);
        // Until then the chip may still write into the rings.
        chip::stop(&mut self.regs, at);
        clear(&self.rx, &self.tx);
        (self.rx_next, self.tx_next) = (0, 0);
        let (rx, tx) = (self.rx.dma_base(), self.tx.dma_base());
        let started = chip::start(&mut self.regs, self.old, self.port, rx, tx, ENTRIES as u32);
        if started.is_err() {
            chip::stop(&mut self.regs, at);
        }
        started.map(|_| ())
    }
}

// Chipset LAN belongs to the i219 driver. Never probe an unknown
// Intel NIC by vendor alone. Exclude blank-NVM provisioning IDs.
pub(crate) const PCI_IDS: &[u16] = &[
    0x1533, 0x1539, 0x15f6, // I210 and I211
    0x15f2, 0x15f3, 0x15f8, 0x3100, 0x3101, 0x5502, 0x0d9f, // I225
    0x125b, 0x125c, 0x125d, 0x3102, 0x5503, // I226
    0x15f7, 0x125e, // I220 and I221
    OLD,
];
/// 82576
const OLD: u16 = 0x10c9;

const DRIVER_NAME: &str = "Intel I225";
static IRQ_MMIO: AtomicU64 = AtomicU64::new(0);
/// Set before `IRQ_MMIO`
static IRQ_OLD: AtomicBool = AtomicBool::new(false);
/// Registers stay mapped for the next start.
static MAPPED: Spinlock<Option<(u64, u64)>> = Spinlock::new(None);
static IGC_STATE: Spinlock<Option<IgcState>> = Spinlock::new(None);
/// The device is out of `IGC_STATE` to be started anew.
static AWAY: AtomicBool = AtomicBool::new(false);

fn in_use() -> bool {
    // Both under the lock, or the end of a restart falls between them.
    let state = IGC_STATE.lock();
    state.is_some() || AWAY.load(Ordering::Acquire)
}

fn attach(p: &PciDevice) -> super::bus::Result<()> {
    if in_use() {
        return Err("another adapter of this family is in use");
    }
    let physical = pcie::window(&p.bars, 0).ok_or("no memory window")?;
    let rx = Ring::<Entry, ENTRIES>::allocate().ok_or("out of memory")?;
    let tx = Ring::<Entry, ENTRIES>::allocate().ok_or("out of memory")?;
    let known = *MAPPED.lock();
    let base = match known {
        Some((address, base)) if address == physical => base,
        _ => {
            // 128 KiB
            let base = virtual_mem::map_mmio(PhysAddr::new(physical), 32).ok_or("mapping failed")?.as_u64();
            *MAPPED.lock() = Some((physical, base));
            base
        }
    };
    clear(&rx, &tx);
    pcie::wake(p);
    let mut regs = Mmio(base);
    // The I210, the I211 and the 82576 have their port at 1, the later ones at 0.
    let port = u32::from(matches!(p.device_id, 0x1533 | 0x1539 | 0x15f6 | OLD));
    let old = p.device_id == OLD;
    let mac = match chip::start(&mut regs, old, port, rx.dma_base(), tx.dma_base(), ENTRIES as u32) {
        Ok(mac) => mac,
        Err(why) => {
            // The rings go back to the system, so the chip must let go of them.
            chip::stop(&mut regs, chip::interrupts(old));
            return Err(why);
        }
    };
    let irq = p.interrupt_line;
    let vector = pci_msi::enable_msi(p);
    *IGC_STATE.lock() = Some(IgcState {
        place: (p.bus, p.device, p.function),
        irq,
        message: vector.map(|v| (p.clone(), v)),
        regs,
        mac,
        old,
        port,
        watch: Watch::default(),
        rx,
        tx,
        rx_next: 0,
        tx_next: 0,
    });
    IRQ_OLD.store(old, Ordering::SeqCst);
    IRQ_MMIO.store(base, Ordering::SeqCst);
    // Without any interrupt `net::worker` fetches the frames, a little later.
    if let Some(vector) = vector {
        pci_msi::register_msi_handler(vector, igc_irq_handler);
    } else if irq > 0 && irq < 32 {
        let command = pci::pci_config_read32(p.bus, p.device, p.function, 4) & 0xffff;
        pci::pci_config_write32(p.bus, p.device, p.function, 4, command & !(1 << 10));
        crate::arch::x86::irq::register_irq(irq, igc_irq_handler);
        if crate::arch::x86::apic::is_initialized() {
            crate::arch::x86::ioapic::unmask_irq(irq);
        }
    }
    chip::listen(&mut regs, chip::interrupts(old));
    match vector {
        Some(vector) => crate::serial_println!("[OK] Intel network 8086:{:04x} (MSI {})", p.device_id, vector),
        None => crate::serial_println!("[OK] Intel network 8086:{:04x} (IRQ {})", p.device_id, irq),
    }
    super::register(Box::new(IgcDriver));
    Ok(())
}

// ── TX / RX ─────────────────────────────────────────────────────────────────

fn transmit(data: &[u8]) -> bool {
    if data.is_empty() || data.len() > 1536 {
        return false;
    }
    let mut guard = IGC_STATE.lock();
    let Some(igc) = guard.as_mut() else { return false };
    let index = igc.tx_next;
    let entry = igc.tx.descriptor(index);
    unsafe {
        if (&raw const (*entry).state).read_volatile() & 1 == 0 {
            return false;
        }
        fence(Ordering::Acquire);
        igc.tx.transmit(index, data);
        let (command, state) = chip::sending(data.len());
        entry.write_volatile(Entry { address: igc.tx.buffer_address(index), command, state });
    }
    fence(Ordering::Release);
    igc.tx_next = (index + 1) % ENTRIES;
    igc.regs.write32(chip::TX_TAIL, igc.tx_next as u32);
    true
}

fn process_rx(igc: &mut IgcState, out: &mut Vec<Vec<u8>>) {
    let mut returned = None;
    for _ in 0..ENTRIES {
        let index = igc.rx_next;
        let entry = igc.rx.descriptor(index);
        unsafe {
            let state = (&raw const (*entry).command).read_volatile();
            fence(Ordering::Acquire);
            let length = (&raw const (*entry).state).read_volatile() as u16;
            let Some(length) = chip::received(state, length) else { break };
            if length > 0 && length <= RX_BUF_SIZE {
                igc.rx.receive(index, length, out);
            }
            entry.write_volatile(Entry { address: igc.rx.buffer_address(index), command: 0, state: 0 });
        }
        returned = Some(index);
        igc.rx_next = (index + 1) % ENTRIES;
    }
    if let Some(tail) = returned {
        fence(Ordering::Release);
        igc.regs.write32(chip::RX_TAIL, tail as u32);
    }
}

fn igc_irq_handler(_: u8) {
    let base = IRQ_MMIO.load(Ordering::SeqCst);
    if base == 0 {
        return;
    }
    // Acknowledged even if another adapter carries the traffic.
    let at = chip::interrupts(IRQ_OLD.load(Ordering::SeqCst));
    let frames = chip::events(&mut Mmio(base), at) == Some(true);
    // Given up in the meantime: it must stay silent.
    if IRQ_MMIO.load(Ordering::SeqCst) == 0 {
        chip::silence(&mut Mmio(base), at);
    } else if frames && super::serves(DRIVER_NAME) {
        crate::net::poll_primary_rx();
    }
}

// ── NetworkDriver trait ─────────────────────────────────────────────────────

struct IgcDriver;
impl super::NetworkDriver for IgcDriver {
    fn name(&self) -> &str {
        DRIVER_NAME
    }
    fn transmit(&mut self, data: &[u8]) -> bool {
        transmit(data)
    }
    fn poll_rx_into(&mut self, out: &mut Vec<Vec<u8>>) {
        if let Some(igc) = IGC_STATE.lock().as_mut() {
            process_rx(igc, out);
        }
    }
    fn get_mac(&self) -> [u8; 6] {
        IGC_STATE.lock().as_ref().map(|s| s.mac).unwrap_or([0; 6])
    }
    fn link_up(&self) -> bool {
        IGC_STATE
            .lock()
            .as_ref()
            .is_some_and(|s| s.regs.read32(chip::STATUS) & 2 != 0)
    }
    fn tend(&mut self, now: u32) -> bool {
        let mut state = IGC_STATE.lock();
        let Some(igc) = state.as_mut() else { return false };
        let sign = igc.sign();
        let due = igc.watch.look(sign, now);
        if due {
            let why = if sign == Sign::Off { "had switched itself off" } else { "sent nothing for five seconds" };
            crate::serial_println!("[WARN] Intel network: the chip {}", why);
        }
        due
    }
    fn restart(&mut self) {
        AWAY.store(true, Ordering::Release);
        let taken = IGC_STATE.lock().take();
        if let Some(mut igc) = taken {
            // The handler of the interrupt uses the registers without the lock.
            let base = IRQ_MMIO.swap(0, Ordering::SeqCst);
            let result = igc.restart();
            IRQ_MMIO.store(base, Ordering::SeqCst);
            if result.is_ok() {
                chip::listen(&mut igc.regs, chip::interrupts(igc.old));
            }
            crate::serial_println!("[WARN] Intel network: started anew: {:?}", result);
            *IGC_STATE.lock() = Some(igc);
        }
        AWAY.store(false, Ordering::Release);
    }
    fn place(&self) -> Option<(u8, u8, u8)> {
        IGC_STATE.lock().as_ref().map(|s| s.place)
    }
    fn retire(&mut self) -> bool {
        let Some(mut old) = IGC_STATE.lock().take() else { return false };
        IRQ_MMIO.store(0, Ordering::SeqCst);
        chip::stop(&mut old.regs, chip::interrupts(IRQ_OLD.load(Ordering::SeqCst)));
        match &old.message {
            Some((p, vector)) => pci_msi::disable_msi(p, *vector),
            None => crate::arch::x86::irq::unregister_handler(old.irq, igc_irq_handler),
        }
        true
    }
}

pub fn probe(p: &PciDevice) -> Option<Box<dyn crate::drivers::hal::Driver>> {
    match attach(p) {
        Ok(()) => super::create_hal_driver("Intel I225/I210 Ethernet"),
        Err(why) => {
            crate::serial_println!("[WARN] Intel network 8086:{:04x}: {}", p.device_id, why);
            None
        }
    }
}
