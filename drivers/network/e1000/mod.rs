//! Intel E1000 NIC driver (82540EM / 82545EM / 82574L).
//!
//! MMIO-based Ethernet controller with DMA ring buffers for RX/TX.
//! Supports IRQ-driven and polled packet reception, transmit via descriptor rings,
//! and MAC address reading from EEPROM/RAL registers.
//! PCI and PCIe variants share the legacy descriptor layout.

mod burst;
mod controller;
use controller::Controller;

use super::dma::Ring;
use crate::arch::x86::vtd::{self, Access};
use crate::drivers::pci::PciDevice;
use crate::memory::address::{PhysAddr, VirtAddr};
use crate::memory::{physical::FrameAllocPolicy, virtual_mem, FRAME_SIZE};
use crate::sync::spinlock::Spinlock;
use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::vec::Vec;

// ──────────────────────────────────────────────
// E1000 Register Offsets
// ──────────────────────────────────────────────

const REG_CTRL: u32 = 0x0000; // Device Control
const REG_STATUS: u32 = 0x0008; // Device Status
const REG_EERD: u32 = 0x0014; // EEPROM Read
const REG_ICR: u32 = 0x00C0; // Interrupt Cause Read
const REG_IMS: u32 = 0x00D0; // Interrupt Mask Set
const REG_IMC: u32 = 0x00D8; // Interrupt Mask Clear
const REG_RCTL: u32 = 0x0100; // Receive Control
const REG_RDBAL: u32 = 0x2800; // RX Descriptor Base Low
const REG_RDBAH: u32 = 0x2804; // RX Descriptor Base High
const REG_RDLEN: u32 = 0x2808; // RX Descriptor Length
const REG_RDH: u32 = 0x2810; // RX Descriptor Head
const REG_RDT: u32 = 0x2818; // RX Descriptor Tail
const REG_RDTR: u32 = 0x2820; // RX Delay Timer (microseconds, coalescing)
const REG_TCTL: u32 = 0x0400; // Transmit Control
const REG_TDBAL: u32 = 0x3800; // TX Descriptor Base Low
const REG_TDBAH: u32 = 0x3804; // TX Descriptor Base High
const REG_TDLEN: u32 = 0x3808; // TX Descriptor Length
const REG_TDH: u32 = 0x3810; // TX Descriptor Head
const REG_TDT: u32 = 0x3818; // TX Descriptor Tail
const REG_RAL0: u32 = 0x5400; // Receive Address Low (MAC bytes 0-3)
const REG_RAH0: u32 = 0x5404; // Receive Address High (MAC bytes 4-5 + flags)
const REG_MTA: u32 = 0x5200; // Multicast Table Array (128 u32s)
const REG_TIPG: u32 = 0x0410; // Transmit IPG

// CTRL bits
const CTRL_SLU: u32 = 1 << 6; // Set Link Up
const CTRL_RST: u32 = 1 << 26; // Device Reset

// RCTL bits
const RCTL_EN: u32 = 1 << 1; // Receiver Enable
const RCTL_BAM: u32 = 1 << 15; // Broadcast Accept Mode
const RCTL_BSIZE_2048: u32 = 0; // Buffer size 2048 (bits 16-17 = 00)
const RCTL_SECRC: u32 = 1 << 26; // Strip Ethernet CRC

// TCTL bits
const TCTL_EN: u32 = 1 << 1; // Transmit Enable
const TCTL_PSP: u32 = 1 << 3; // Pad Short Packets
const TCTL_CT_SHIFT: u32 = 4; // Collision Threshold shift
const TCTL_COLD_SHIFT: u32 = 12; // Collision Distance shift

// ICR / IMS bits
const ICR_TXDW: u32 = 1 << 0; // TX Descriptor Written Back
const ICR_RXT0: u32 = 1 << 7; // RX Timer Interrupt
const ICR_LSC: u32 = 1 << 2; // Link Status Change

// TX descriptor command bits
const TDESC_CMD_EOP: u8 = 1 << 0; // End of Packet
const TDESC_CMD_IFCS: u8 = 1 << 1; // Insert FCS
const TDESC_CMD_RS: u8 = 1 << 3; // Report Status

// TX descriptor status bits
const TDESC_STA_DD: u8 = 1 << 0; // Descriptor Done

// RX descriptor status bits
const RDESC_STA_DD: u8 = 1 << 0; // Descriptor Done
const RDESC_STA_EOP: u8 = 1 << 1; // End of Packet

// ──────────────────────────────────────────────
// DMA Descriptors
// Each descriptor is exactly 16 bytes with repr(C), no padding needed.
// ──────────────────────────────────────────────

/// Number of receive descriptors in the RX ring.
/// 256 descriptors prevents ring starvation during burst traffic.
const NUM_RX_DESC: usize = 256;
/// Number of transmit descriptors in the TX ring.
/// 256 descriptors allows batching many segments with a single tail update.
const NUM_TX_DESC: usize = 256;
/// Size of each receive buffer in bytes.
const RX_BUFFER_SIZE: usize = 2048;

#[repr(C)]
#[derive(Clone, Copy)]
struct RxDescriptor {
    buffer_addr: u64, // DMA address of receive buffer
    length: u16,      // Length of received data
    checksum: u16,    // Packet checksum
    status: u8,       // Status bits
    errors: u8,       // Error bits
    special: u16,     // VLAN tag
}

#[repr(C)]
#[derive(Clone, Copy)]
struct TxDescriptor {
    buffer_addr: u64, // DMA address of transmit buffer
    length: u16,      // Data length
    cso: u8,          // Checksum offset
    cmd: u8,          // Command field
    status: u8,       // Status bits
    css: u8,          // Checksum start
    special: u16,     // Special field
}

/// 6-byte MAC address type alias.
pub type MacBytes = [u8; 6];

// ──────────────────────────────────────────────
// E1000 Driver State
// ──────────────────────────────────────────────

/// Virtual address where the E1000 MMIO region is mapped (128 KiB).
const E1000_MMIO_VIRT: u64 = 0xFFFF_FFFF_D000_0000;

struct E1000 {
    bdf: (u8, u8, u8),
    pcie: bool,
    mmio_base: u64, // Virtual address of MMIO region
    mac: [u8; 6],

    // These pages stay pinned, including when a link is disabled.
    rx: Ring<RxDescriptor, NUM_RX_DESC>,
    rx_tail: u16,
    tx: Ring<TxDescriptor, NUM_TX_DESC>,
    tx_tail: u16,

    // Received packets queue
    rx_queue: VecDeque<Vec<u8>>,

    // IRQ line
    irq: u8,

    // Statistics
    rx_packets: u64,
    tx_packets: u64,
    rx_bytes: u64,
    tx_bytes: u64,
    rx_errors: u64,
    tx_errors: u64,
}

static RETIRED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
static E1000_STATE: Spinlock<Option<E1000>> = Spinlock::new(None);

// ──────────────────────────────────────────────
// MMIO helpers
// ──────────────────────────────────────────────

unsafe fn mmio_read(base: u64, reg: u32) -> u32 {
    let addr = (base + reg as u64) as *const u32;
    core::ptr::read_volatile(addr)
}

unsafe fn mmio_write(base: u64, reg: u32, value: u32) {
    let addr = (base + reg as u64) as *mut u32;
    core::ptr::write_volatile(addr, value);
}

// ──────────────────────────────────────────────
// Public API
// ──────────────────────────────────────────────

/// Initialize the E1000 NIC. Call after PCI scan, heap init, and virtual memory init.
pub(crate) fn init(request: vtd::Request) -> bool {
    if E1000_STATE.lock().is_some() {
        return true;
    }
    // Keep the existing primary NIC priority on machines with multiple adapters.
    let pci_dev = match [0x100e, 0x100f, 0x10d3]
        .into_iter()
        .find_map(|id| crate::drivers::pci::find_by_id(0x8086, id))
    {
        Some(dev) => dev,
        None => {
            if request.is_some() {
                crate::serial_println!("[vt-d] no E1000 requester, remapping inactive");
            }
            crate::serial_verbose_println!("  E1000: device not found on PCI bus");
            return false;
        }
    };

    crate::serial_verbose_println!(
        "  E1000: found at PCI {:02x}:{:02x}.{}",
        pci_dev.bus,
        pci_dev.device,
        pci_dev.function
    );

    let Some(model) = Controller::identify(pci_dev.device_id) else {
        return false;
    };
    let Some(bar0) = controller::registers(pci_dev.bars[0], pci_dev.bars[1]) else {
        return false;
    };
    let command =
        crate::drivers::pci::pci_config_read16(pci_dev.bus, pci_dev.device, pci_dev.function, 4);
    if command & 6 != 2 {
        crate::drivers::pci::pci_config_write32(
            pci_dev.bus,
            pci_dev.device,
            pci_dev.function,
            4,
            u32::from((command | 2) & !4),
        );
    }

    let controller = if let Some(unit) = request {
        match vtd::Controller::prepare(unit, &pci_dev) {
            Ok(c) => Some(c),
            Err(e) => {
                crate::serial_println!("[vt-d] E1000 refused: {}", e);
                return false;
            }
        }
    } else {
        None
    };

    crate::serial_verbose_println!("  E1000: BAR0 = {:#010x}", bar0);

    // Map MMIO region (128 KiB should be enough for E1000 registers)
    let mmio_virt = E1000_MMIO_VIRT;
    // Roll back the aperture on all failed probes, including a reset timeout.
    struct Aperture(usize);
    impl Drop for Aperture {
        fn drop(&mut self) {
            for j in 0..self.0 {
                virtual_mem::unmap_page(VirtAddr::new(E1000_MMIO_VIRT + (j * FRAME_SIZE) as u64));
            }
        }
    }
    let mut aperture = Aperture(0);
    let mmio_pages = 32; // 128 KiB = 32 pages
    for i in 0..mmio_pages {
        let phys = PhysAddr::new(bar0 as u64 + (i as u64) * FRAME_SIZE as u64);
        let virt = VirtAddr::new(mmio_virt + (i as u64) * FRAME_SIZE as u64);
        if virtual_mem::read_pte(virt) != 0 || !virtual_mem::map_page(virt, phys, 0x13) {
            return false;
        }
        aperture.0 += 1;
    }

    // Get IRQ line from PCI config
    let irq = pci_dev.interrupt_line;
    crate::serial_verbose_println!("  E1000: IRQ = {}", irq);

    // --- Device Reset ---
    unsafe {
        let ctrl = mmio_read(mmio_virt, REG_CTRL);
        mmio_write(mmio_virt, REG_CTRL, ctrl | CTRL_RST);
        // Wait for reset to complete (busy loop ~10ms)
        for _ in 0..100_000 {
            core::hint::spin_loop();
        }
        if model == Controller::Pcie82574 {
            // EECD.AUTO_RD must be set before consuming the station address.
            let mut ready = false;
            for _ in 0..1_000_000 {
                if mmio_read(mmio_virt, REG_CTRL) & CTRL_RST == 0
                    && mmio_read(mmio_virt, 0x10) & (1 << 9) != 0
                {
                    ready = true;
                    break;
                }
                core::hint::spin_loop();
            }
            if !ready {
                return false;
            }
            let txdctl = mmio_read(mmio_virt, 0x3828);
            mmio_write(mmio_virt, 0x3828, controller::tx_writeback(txdctl));
        }
        // Set Link Up, clear reset
        let ctrl = mmio_read(mmio_virt, REG_CTRL);
        mmio_write(mmio_virt, REG_CTRL, (ctrl & !CTRL_RST) | CTRL_SLU);
    }

    // Small delay for link
    for _ in 0..100_000 {
        core::hint::spin_loop();
    }

    // --- Read MAC address from RAL0/RAH0 ---
    let mac: [u8; 6] = unsafe {
        let ral = mmio_read(mmio_virt, REG_RAL0);
        let rah = mmio_read(mmio_virt, REG_RAH0);
        [
            (ral & 0xFF) as u8,
            ((ral >> 8) & 0xFF) as u8,
            ((ral >> 16) & 0xFF) as u8,
            ((ral >> 24) & 0xFF) as u8,
            (rah & 0xFF) as u8,
            ((rah >> 8) & 0xFF) as u8,
        ]
    };
    crate::serial_verbose_println!(
        "  E1000: MAC = {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
        mac[0],
        mac[1],
        mac[2],
        mac[3],
        mac[4],
        mac[5]
    );

    if mac == [0; 6] || mac[0] & 1 != 0 {
        return false;
    }

    // --- Clear Multicast Table Array ---
    unsafe {
        for i in 0..128 {
            mmio_write(mmio_virt, REG_MTA + i * 4, 0);
        }
    }

    // --- Disable all interrupts during setup ---
    unsafe {
        mmio_write(mmio_virt, REG_IMC, 0xFFFFFFFF);
        mmio_read(mmio_virt, REG_ICR); // Clear pending
    }

    // Keep the 32-bit DMA contract but avoid spending 514 low frames
    // when the remapper can map high RAM into the NIC's IOVA window.
    let policy = if controller.is_some() {
        FrameAllocPolicy::Any
    } else {
        FrameAllocPolicy::LowIdentity
    };
    let Some(mut rx) = Ring::<RxDescriptor, NUM_RX_DESC>::allocate_with(policy) else {
        return false;
    };
    let Some(mut tx) = Ring::<TxDescriptor, NUM_TX_DESC>::allocate_with(policy) else {
        return false;
    };

    if let Some(controller) = controller {
        // The NIC reads and updates descriptors, writes incoming packets,
        // and only reads outgoing packets. Nothing else is mapped.
        let result = {
            let pages = core::iter::once((rx.dma_base(), Access::ReadWrite))
                .chain((0..NUM_RX_DESC).map(|i| (rx.buffer_address(i), Access::Write)))
                .chain(core::iter::once((tx.dma_base(), Access::ReadWrite)))
                .chain((0..NUM_TX_DESC).map(|i| (tx.buffer_address(i), Access::Read)));
            unsafe { controller.activate(pages) }
        };
        let base = match result {
            Ok(base) => base,
            Err(vtd::ActivationError::BeforePublish(e)) => {
                crate::serial_println!("[vt-d] E1000 refused: {}", e);
                return false;
            }
            Err(vtd::ActivationError::AfterPublish(e)) => {
                // A remapper that timed out may still reach these frames.
                // Keep bus mastering disabled and quarantine both rings.
                core::mem::forget((rx, tx));
                crate::serial_println!("[vt-d] E1000 refused: {}", e);
                return false;
            }
        };
        rx.set_iova(base);
        tx.set_iova(base + ((1 + NUM_RX_DESC) * FRAME_SIZE) as u64);
    }

    unsafe {
        for i in 0..NUM_RX_DESC {
            (*rx.descriptor(i)).buffer_addr = rx.buffer_address(i);
        }
        for i in 0..NUM_TX_DESC {
            (*tx.descriptor(i)).buffer_addr = tx.buffer_address(i);
            (*tx.descriptor(i)).status = TDESC_STA_DD;
        }
    }
    core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);

    // --- Program RX ring registers ---
    unsafe {
        mmio_write(mmio_virt, REG_RDBAL, rx.dma_base() as u32);
        mmio_write(mmio_virt, REG_RDBAH, 0);
        mmio_write(
            mmio_virt,
            REG_RDLEN,
            (NUM_RX_DESC * core::mem::size_of::<RxDescriptor>()) as u32,
        );
        mmio_write(mmio_virt, REG_RDH, 0);
        mmio_write(mmio_virt, REG_RDT, (NUM_RX_DESC - 1) as u32);
    }

    // --- Program TX ring registers ---
    unsafe {
        mmio_write(mmio_virt, REG_TDBAL, tx.dma_base() as u32);
        mmio_write(mmio_virt, REG_TDBAH, 0);
        mmio_write(
            mmio_virt,
            REG_TDLEN,
            (NUM_TX_DESC * core::mem::size_of::<TxDescriptor>()) as u32,
        );
        mmio_write(mmio_virt, REG_TDH, 0);
        mmio_write(mmio_virt, REG_TDT, 0);
    }

    // --- Set Transmit IPG (Inter Packet Gap) ---
    unsafe {
        // Standard values: IPGT=10, IPGR1=8, IPGR2=6
        mmio_write(mmio_virt, REG_TIPG, 10 | (8 << 10) | (6 << 20));
    }

    // The device now owns both rings and the mapping until shutdown.
    core::mem::forget(aperture);
    crate::drivers::pci::enable_bus_master(&pci_dev);

    // --- Enable RX ---
    unsafe {
        mmio_write(
            mmio_virt,
            REG_RCTL,
            RCTL_EN | RCTL_BAM | RCTL_BSIZE_2048 | RCTL_SECRC,
        );
    }

    // --- Enable TX ---
    unsafe {
        mmio_write(
            mmio_virt,
            REG_TCTL,
            TCTL_EN | TCTL_PSP
            | (15 << TCTL_CT_SHIFT)    // Collision Threshold
            | (64 << TCTL_COLD_SHIFT), // Collision Distance (full duplex)
        );
    }

    // Store driver state
    let e1000 = E1000 {
        bdf: (pci_dev.bus, pci_dev.device, pci_dev.function),
        pcie: model == Controller::Pcie82574,
        mmio_base: mmio_virt,
        mac,
        rx,
        rx_tail: (NUM_RX_DESC - 1) as u16,
        tx,
        tx_tail: 0,
        rx_queue: VecDeque::new(),
        irq,
        rx_packets: 0,
        tx_packets: 0,
        rx_bytes: 0,
        tx_bytes: 0,
        rx_errors: 0,
        tx_errors: 0,
    };

    {
        let mut state = E1000_STATE.lock();
        *state = Some(e1000);
    }

    // Poll if firmware has no usable INTx route or the shared line is full.
    if (1..16).contains(&irq) && crate::arch::x86::irq::register_irq(irq, e1000_irq_handler) {
        if crate::arch::x86::apic::is_initialized() {
            crate::arch::x86::ioapic::unmask_irq(irq);
        } else {
            crate::arch::x86::pic::unmask(irq);
        }
        unsafe {
            mmio_read(mmio_virt, REG_ICR);
            mmio_write(mmio_virt, REG_RDTR, 64);
            mmio_write(mmio_virt, REG_IMS, ICR_RXT0 | ICR_LSC | ICR_TXDW);
        }
    }

    // Check link status
    let link_up = unsafe { mmio_read(mmio_virt, REG_STATUS) & 2 != 0 };
    crate::serial_verbose_println!("  E1000: link {}", if link_up { "UP" } else { "DOWN" });
    crate::serial_verbose_println!(
        "[OK] E1000 NIC initialized ({} RX + {} TX descriptors)",
        NUM_RX_DESC,
        NUM_TX_DESC
    );

    // Register with the generic network subsystem
    super::register(Box::new(E1000NetworkDriver(model)));

    true
}

/// Transmit a raw Ethernet frame (including Ethernet header).
/// Returns true on success.
pub fn transmit(data: &[u8]) -> bool {
    if data.len() > RX_BUFFER_SIZE {
        return false;
    }

    let mut state = E1000_STATE.lock();
    let e1000 = match state.as_mut() {
        Some(e) => e,
        None => return false,
    };

    let idx = e1000.tx_tail as usize;
    let desc_ptr = e1000.tx.descriptor(idx);

    // Check if descriptor is available (DD bit set means hardware is done with it)
    let status = unsafe { core::ptr::read_volatile(&(*desc_ptr).status) };
    if status & TDESC_STA_DD == 0 {
        // Descriptor not yet processed by hardware
        return false;
    }

    // Copy data to TX buffer
    let buf_virt = e1000.tx.buffer_ptr(idx);
    unsafe {
        core::ptr::copy_nonoverlapping(data.as_ptr(), buf_virt, data.len());
    }

    // Update descriptor
    unsafe {
        // A burst uses the whole descriptor.
        (*desc_ptr).buffer_addr = e1000.tx.buffer_address(idx);
        ((*desc_ptr).cso, (*desc_ptr).css, (*desc_ptr).special) = (0, 0, 0);
        (*desc_ptr).length = data.len() as u16;
        (*desc_ptr).cmd = TDESC_CMD_EOP | TDESC_CMD_IFCS | TDESC_CMD_RS;
        (*desc_ptr).status = 0; // Clear DD
    }

    // Statistics
    e1000.tx_packets += 1;
    e1000.tx_bytes += data.len() as u64;

    // Advance tail
    e1000.tx_tail = ((idx + 1) % NUM_TX_DESC) as u16;
    unsafe {
        mmio_write(e1000.mmio_base, REG_TDT, e1000.tx_tail as u32);
    }

    true
}

/// Transmit multiple Ethernet frames in a single batch (one MMIO tail write).
///
/// Takes a slice of frame slices. Returns the number of frames successfully queued.
/// This is significantly faster than calling `transmit()` in a loop because it
/// avoids per-frame lock acquisition and MMIO tail register writes.
pub fn transmit_batch(frames: &[&[u8]]) -> usize {
    if frames.is_empty() {
        return 0;
    }

    let mut state = E1000_STATE.lock();
    let e1000 = match state.as_mut() {
        Some(e) => e,
        None => return 0,
    };

    let mut queued = 0usize;

    for frame in frames {
        if frame.len() > RX_BUFFER_SIZE || frame.is_empty() {
            continue;
        }

        let idx = e1000.tx_tail as usize;
        let desc_ptr = e1000.tx.descriptor(idx);

        // Check if descriptor is available
        let status = unsafe { core::ptr::read_volatile(&(*desc_ptr).status) };
        if status & TDESC_STA_DD == 0 {
            break; // No more available descriptors
        }

        // Copy data to TX buffer
        let buf_virt = e1000.tx.buffer_ptr(idx);
        unsafe {
            core::ptr::copy_nonoverlapping(frame.as_ptr(), buf_virt, frame.len());
        }

        // Update descriptor
        unsafe {
            (*desc_ptr).buffer_addr = e1000.tx.buffer_address(idx);
            ((*desc_ptr).cso, (*desc_ptr).css, (*desc_ptr).special) = (0, 0, 0);
            (*desc_ptr).length = frame.len() as u16;
            (*desc_ptr).cmd = TDESC_CMD_EOP | TDESC_CMD_IFCS | TDESC_CMD_RS;
            (*desc_ptr).status = 0;
        }

        // Statistics
        e1000.tx_packets += 1;
        e1000.tx_bytes += frame.len() as u64;

        // Advance tail (but don't write MMIO yet)
        e1000.tx_tail = ((idx + 1) % NUM_TX_DESC) as u16;
        queued += 1;
    }

    // Single MMIO write to kick off all queued frames at once.
    if queued > 0 {
        unsafe {
            mmio_write(e1000.mmio_base, REG_TDT, e1000.tx_tail as u32);
        }
    }

    queued
}

/// Dequeue a received packet. Returns None if no packets available.
pub fn recv_packet() -> Option<Vec<u8>> {
    let mut state = E1000_STATE.lock();
    let e1000 = state.as_mut()?;
    e1000.rx_queue.pop_front()
}

/// Drain all received packets from the queue in a single lock acquisition.
/// Much more efficient than calling recv_packet() in a loop when processing
/// a burst of packets.
pub fn recv_all_packets(out: &mut Vec<Vec<u8>>) {
    let mut state = E1000_STATE.lock();
    let e1000 = match state.as_mut() {
        Some(e) => e,
        None => return,
    };
    while let Some(pkt) = e1000.rx_queue.pop_front() {
        out.push(pkt);
    }
}

/// Poll the hardware RX ring and drain all queued packets in one lock hold.
///
/// The network stack handles frames after this returns, so ACK generation and
/// possible TX paths never run while the E1000 lock is held.
pub fn poll_rx_into(out: &mut Vec<Vec<u8>>) {
    let mut state = E1000_STATE.lock();
    let e1000 = match state.as_mut() {
        Some(e) => e,
        None => return,
    };
    while let Some(pkt) = e1000.rx_queue.pop_front() {
        out.push(pkt);
    }
    process_rx_ring(e1000);
    while let Some(pkt) = e1000.rx_queue.pop_front() {
        out.push(pkt);
    }
}

/// Get the MAC address of the NIC.
pub fn get_mac() -> Option<[u8; 6]> {
    let state = E1000_STATE.lock();
    state.as_ref().map(|e| e.mac)
}

/// Disable the E1000 NIC (stop RX/TX). Returns true if state changed.
pub fn set_enabled(enabled: bool) -> bool {
    let state = E1000_STATE.lock();
    if let Some(e) = state.as_ref() {
        unsafe {
            if enabled {
                // Re-enable RX and TX
                let rctl = mmio_read(e.mmio_base, REG_RCTL);
                mmio_write(e.mmio_base, REG_RCTL, rctl | RCTL_EN);
                let tctl = mmio_read(e.mmio_base, REG_TCTL);
                mmio_write(e.mmio_base, REG_TCTL, tctl | TCTL_EN);
            } else {
                // Disable RX and TX
                let rctl = mmio_read(e.mmio_base, REG_RCTL);
                mmio_write(e.mmio_base, REG_RCTL, rctl & !RCTL_EN);
                let tctl = mmio_read(e.mmio_base, REG_TCTL);
                mmio_write(e.mmio_base, REG_TCTL, tctl & !TCTL_EN);
            }
        }
        true
    } else {
        false
    }
}

/// Check if the E1000 NIC RX is enabled.
pub fn is_enabled() -> bool {
    let state = E1000_STATE.lock();
    if let Some(e) = state.as_ref() {
        unsafe { mmio_read(e.mmio_base, REG_RCTL) & RCTL_EN != 0 }
    } else {
        false
    }
}

/// Check if E1000 hardware was detected and initialized.
pub fn is_available() -> bool {
    E1000_STATE.lock().is_some()
}

/// Check if the E1000 is initialized and link is up.
pub fn is_link_up() -> bool {
    let state = E1000_STATE.lock();
    if let Some(e) = state.as_ref() {
        unsafe { mmio_read(e.mmio_base, REG_STATUS) & 2 != 0 }
    } else {
        false
    }
}

/// Get NIC statistics: (rx_packets, tx_packets, rx_bytes, tx_bytes, rx_errors, tx_errors).
pub fn get_stats() -> (u64, u64, u64, u64, u64, u64) {
    let state = E1000_STATE.lock();
    if let Some(e) = state.as_ref() {
        (
            e.rx_packets,
            e.tx_packets,
            e.rx_bytes,
            e.tx_bytes,
            e.rx_errors,
            e.tx_errors,
        )
    } else {
        (0, 0, 0, 0, 0, 0)
    }
}

/// Poll for received packets (non-interrupt driven).
/// Call this to process any packets that arrived since last check.
pub fn poll_rx() {
    let mut state = E1000_STATE.lock();
    let e1000 = match state.as_mut() {
        Some(e) => e,
        None => return,
    };
    process_rx_ring(e1000);
}

// ──────────────────────────────────────────────
// Internal: RX ring processing
// ──────────────────────────────────────────────

fn process_rx_ring(e1000: &mut E1000) {
    let mut new_tail = e1000.rx_tail;
    loop {
        let idx = ((new_tail + 1) % NUM_RX_DESC as u16) as usize;
        let desc_ptr = e1000.rx.descriptor(idx);

        let status = unsafe { core::ptr::read_volatile(&(*desc_ptr).status) };
        if status & RDESC_STA_DD == 0 {
            break;
        }

        let length = unsafe { core::ptr::read_volatile(&(*desc_ptr).length) } as usize;
        if length > 0 && length <= RX_BUFFER_SIZE && (status & RDESC_STA_EOP != 0) {
            let buf_ptr = e1000.rx.buffer_ptr(idx);

            let mut packet = Vec::with_capacity(length);
            unsafe {
                packet.set_len(length);
                core::ptr::copy_nonoverlapping(buf_ptr, packet.as_mut_ptr(), length);
            }

            e1000.rx_packets += 1;
            e1000.rx_bytes += length as u64;

            if e1000.rx_queue.len() < 1024 {
                e1000.rx_queue.push_back(packet);
            } else {
                e1000.rx_errors += 1;
            }
        } else if length > 0 {
            e1000.rx_errors += 1;
        }

        unsafe {
            (*desc_ptr).status = 0;
        }
        new_tail = idx as u16;
    }

    // Batch: single MMIO write after processing all descriptors
    if new_tail != e1000.rx_tail {
        e1000.rx_tail = new_tail;
        unsafe {
            mmio_write(e1000.mmio_base, REG_RDT, new_tail as u32);
        }
    }
}

// ──────────────────────────────────────────────
// IRQ Handler
// ──────────────────────────────────────────────

fn e1000_irq_handler(_irq: u8) {
    let mut has_rx = false;

    if !super::serves("e1000") && !super::serves("e1000e") {
        return;
    }

    // Use try_lock to avoid deadlock if we're already holding the lock
    if let Some(mut state) = E1000_STATE.try_lock() {
        if let Some(e1000) = state.as_mut() {
            // Read and acknowledge interrupt cause
            let icr = unsafe { mmio_read(e1000.mmio_base, REG_ICR) };

            if icr & ICR_LSC != 0 {
                let link = unsafe { mmio_read(e1000.mmio_base, REG_STATUS) & 2 != 0 };
                crate::serial_verbose_println!(
                    "  E1000: link status changed: {}",
                    if link { "UP" } else { "DOWN" }
                );
            }

            if icr & ICR_RXT0 != 0 {
                process_rx_ring(e1000);
                has_rx = !e1000.rx_queue.is_empty();
            }
        }
    }
    // E1000_STATE lock dropped here

    // IRQ delivery and concurrent syscall polling share one ordered queue.
    if has_rx {
        crate::net::poll_primary_rx();
    }
}

// ── NetworkDriver trait implementation ──────────────────────────────────────

/// Thin wrapper that delegates to the E1000 static state.
struct E1000NetworkDriver(Controller);

impl super::NetworkDriver for E1000NetworkDriver {
    fn name(&self) -> &str {
        self.0.name()
    }
    fn transmit(&mut self, data: &[u8]) -> bool {
        transmit(data)
    }
    fn cuts_bursts(&self) -> bool {
        burst::cuts_bursts()
    }
    fn transmit_burst(&mut self, headers: &[u8], payload: &[u8], mss: u16) -> bool {
        burst::transmit(headers, payload, mss)
    }
    fn get_mac(&self) -> [u8; 6] {
        get_mac().unwrap_or([0; 6])
    }
    fn link_up(&self) -> bool {
        is_link_up()
    }
    fn poll_rx_into(&mut self, out: &mut Vec<Vec<u8>>) {
        poll_rx_into(out);
    }
    fn set_enabled(&mut self, enabled: bool) {
        set_enabled(enabled);
    }
    fn is_enabled(&self) -> bool {
        is_enabled()
    }
    fn get_stats(&self) -> (u64, u64, u64, u64, u64, u64) {
        get_stats()
    }
    fn driver_name(&self) -> &str {
        self.0.driver()
    }
    fn place(&self) -> Option<(u8, u8, u8)> {
        E1000_STATE.lock().as_ref().map(|e| e.bdf)
    }
    fn retire(&mut self) -> bool {
        let old = E1000_STATE.lock().take();
        let Some(e) = old else { return false };
        unsafe {
            // Interrupts, receiver and transmitter off, then a reset. The
            // device reads or writes no memory afterwards.
            mmio_write(e.mmio_base, 0xd8, u32::MAX);
            mmio_write(e.mmio_base, REG_RCTL, 0);
            mmio_write(e.mmio_base, REG_TCTL, 0);
            crate::arch::x86::pit::delay_ms(10);
            let ctrl = mmio_read(e.mmio_base, REG_CTRL);
            mmio_write(e.mmio_base, REG_CTRL, ctrl | CTRL_RST);
            crate::arch::x86::pit::delay_ms(10);
            mmio_write(e.mmio_base, 0xd8, u32::MAX);
            mmio_read(e.mmio_base, REG_ICR);
        }
        crate::arch::x86::irq::unregister_handler(e.irq, e1000_irq_handler);
        for page in 0..32 {
            virtual_mem::unmap_page(VirtAddr::new(E1000_MMIO_VIRT + page * FRAME_SIZE as u64));
        }
        RETIRED.store(true, core::sync::atomic::Ordering::Release);
        true
    }
}

/// Probe: return a HAL driver wrapper for the E1000 Ethernet controller.
pub fn probe(pci: &PciDevice) -> Option<Box<dyn crate::drivers::hal::Driver>> {
    // Back in service after another driver had the device
    if RETIRED.swap(false, core::sync::atomic::Ordering::AcqRel) {
        init(None);
    }
    if E1000_STATE.lock().as_ref()?.bdf != (pci.bus, pci.device, pci.function) {
        return None;
    }
    super::create_hal_driver(Controller::identify(pci.device_id)?.name())
}
