//! PCI xHCI on ARM64. The host bridge must supply coherent, direct DMA.
//! Transfer and event rings are shared with the polling implementation.
use super::{rd32, wr32, PciDevice, OP_PORTSC_BASE, OP_USBCMD, OP_USBSTS, RING_SIZE,
            RT_IMAN0, XHCI_CTRL, XHCI_MMIO_PAGES};
use crate::drivers::pci::{arm as pci, config_access};
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

pub(super) fn delay_ms(ms: u32) {
    crate::arch::hal::delay_ms(u64::from(ms));
}

// A DMA master can be outside the CPUs' inner shareable domain.
#[inline]
pub(super) fn publish() {
    // All TRB words precede the producer cycle bit.
    unsafe { core::arch::asm!("dmb oshst", options(nostack, preserves_flags)); }
}

#[inline]
pub(super) fn consume() {
    // The event cycle bit precedes reads of status and any received bytes.
    unsafe { core::arch::asm!("dmb oshld", options(nostack, preserves_flags)); }
}

#[inline]
pub(super) fn before_mmio() {
    // Finish event reads before ERDP, and publish requests before doorbells.
    unsafe { core::arch::asm!("dmb osh", options(nostack, preserves_flags)); }
}

pub(super) fn window(p: &PciDevice) -> Option<(u64, u64)> {
    if !pci::dma_coherent() {
        return None;
    }
    let phys = pci::bar_address(p, 0)?;
    let bytes = pci::bar_size(p, 0)?.min(XHCI_MMIO_PAGES as u64 * 4096);
    (bytes >= 4096 && bytes % 4096 == 0 && phys % 4096 == 0).then_some((phys, bytes))
}

pub(super) fn map(p: &PciDevice, phys: u64, bytes: u64) -> Option<u64> {
    let mmio = pci::map_registers(p, phys, (bytes / 4096) as usize)?;
    // Access only PCI_COMMAND. The upper half of the DWORD contains W1C bits.
    let command = |v| config_access(p.bus, p.device, p.function, 4, 2, v);
    let initial = command(None)?;
    if initial == 0xffff {
        return None;
    }
    command(Some(initial | 6))?;
    let enabled = command(None)?;
    if enabled == 0xffff || enabled & 6 != 6 {
        return None;
    }
    consume();
    Some(mmio)
}

// QEMU's BAR can be smaller than the common driver's 64 KiB aperture.
// Include the last PORTSC, doorbell and interrupter zero's 64-bit ERDP.
pub(super) fn valid_layout(
    bytes: u64, caps: u32, ports: u8, slots: u8, doorbells: u32, runtime: u32,
) -> bool {
    caps & 7 == 0
        && u64::from(caps + OP_PORTSC_BASE) + 16 * u64::from(ports) <= bytes
        && doorbells >= caps + 0x40
        && u64::from(doorbells) + 4 * (u64::from(slots) + 1) <= bytes
        && runtime >= caps + 0x40
        && u64::from(runtime) + 0x40 <= bytes
}

const INTE: u32 = 1 << 2;
const EINT: u32 = 1 << 3;
const IP: u32 = 1;
const IE: u32 = 2;

// Keep the two permanent register addresses available even while another
// CPU owns the command ring. A shared INTx line must be released before EOI.
struct Route {
    op: AtomicU64,
    rt: AtomicU64,
}

static ROUTES: [Route; 256] = [const {
    Route { op: AtomicU64::new(0), rt: AtomicU64::new(0) }
}; 256];

pub(super) fn enable_irq(p: &PciDevice, op: u64, rt: u64) {
    let Some((vector, _)) = pci::enable_irq(p, interrupt) else {
        crate::serial_println!("  xHCI: no PCI interrupt route, polling");
        return;
    };
    let route = &ROUTES[vector as usize];
    route.rt.store(rt, Ordering::Relaxed);
    route.op.store(op, Ordering::Release);
    wr32(rt, RT_IMAN0, IE);
    wr32(op, OP_USBCMD, rd32(op, OP_USBCMD) | INTE);
    crate::serial_println!("  xHCI: interrupter 0 enabled, vector {}", vector);
}

// Keep diagnostics outside the interrupt handler and off the ring lock.
static RECEIVED: AtomicBool = AtomicBool::new(false);

pub(super) fn report_irq() {
    static REPORTED: AtomicBool = AtomicBool::new(false);
    if !REPORTED.load(Ordering::Relaxed) && RECEIVED.load(Ordering::Relaxed)
        && !REPORTED.swap(true, Ordering::Relaxed)
    {
        crate::serial_println!("  xHCI: PCI interrupt received");
    }
}

fn interrupt(vector: u8) {
    let route = &ROUTES[vector as usize];
    let op = route.op.load(Ordering::Acquire);
    if op == 0 {
        return;
    }
    let rt = route.rt.load(Ordering::Relaxed);
    let status = rd32(op, OP_USBSTS);
    let iman = rd32(rt, RT_IMAN0);
    // MSI-X can clear IP on delivery. EINT still needs acknowledgement.
    if status & EINT == 0 && iman & IP == 0 {
        return;
    }
    RECEIVED.store(true, Ordering::Relaxed);
    wr32(op, OP_USBSTS, EINT);
    if iman & IP != 0 {
        wr32(rt, RT_IMAN0, (iman & IE) | IP);
    }
    // Never steal the event expected by a synchronous waiter. If busy, the
    // owner or next USB poll advances ERDP and clears Event Handler Busy.
    let Some(mut registry) = XHCI_CTRL.try_lock() else { return };
    let Some(ctrl) = registry.hosts.iter_mut().find(|c| c.op_base == op && !c.halted) else {
        return;
    };
    for _ in 0..RING_SIZE {
        if ctrl.next_event().is_none() {
            break;
        }
    }
}
