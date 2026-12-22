//! Intel I225/I226/I210/I211 Ethernet driver (igc family).
//!
//! Covers Intel's 2.5 GbE and 1 GbE controllers found in modern desktops,
//! NUCs, and servers. Register-compatible with E1000 but with enhanced features.
//!
//! PCI IDs are kept with the driver. Matching an ID alone does not establish
//! that the board-specific PHY has been verified on physical hardware.
//!
//! Architecture is very close to E1000: MMIO registers, TX/RX descriptor
//! rings, DMA, interrupt coalescing. Main differences:
//! - 2.5 Gbps PHY support (I225)
//! - Extended registers at higher offsets
//! - Slightly different reset sequence

use super::dma::Ring;
use crate::drivers::pci::PciDevice;
use crate::memory::address::PhysAddr;
use crate::memory::virtual_mem;
use crate::sync::spinlock::Spinlock;
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::sync::atomic::{fence, AtomicU64, Ordering};

// ── Register Offsets (E1000-compatible) ─────────────────────────────────────

const REG_CTRL: u32 = 0x0000;
const REG_STATUS: u32 = 0x0008;
const REG_EERD: u32 = 0x0012;
const REG_ICR: u32 = 0x00C0;
const REG_IMS: u32 = 0x00D0;
const REG_IMC: u32 = 0x00D8;
const REG_RCTL: u32 = 0x0100;
const REG_TCTL: u32 = 0x0400;
const REG_TIPG: u32 = 0x0410;
const REG_RDBAL: u32 = 0x2800;
const REG_RDBAH: u32 = 0x2804;
const REG_RDLEN: u32 = 0x2808;
const REG_RDH: u32 = 0x2810;
const REG_RDT: u32 = 0x2818;
const REG_RDTR: u32 = 0x2820;
const REG_TDBAL: u32 = 0x3800;
const REG_TDBAH: u32 = 0x3804;
const REG_TDLEN: u32 = 0x3808;
const REG_TDH: u32 = 0x3810;
const REG_TDT: u32 = 0x3818;
const REG_RAL0: u32 = 0x5400;
const REG_RAH0: u32 = 0x5404;
const REG_MTA: u32 = 0x5200;

// Control register bits
const CTRL_SLU: u32 = 1 << 6; // Set Link Up
const CTRL_RST: u32 = 1 << 26; // Device Reset
const CTRL_PHY_RST: u32 = 1 << 31; // PHY Reset

// RX Control bits
const RCTL_EN: u32 = 1 << 1; // Receiver Enable
const RCTL_BAM: u32 = 1 << 15; // Broadcast Accept Mode
const RCTL_BSIZE_2048: u32 = 0; // Buffer Size 2048 bytes
const RCTL_SECRC: u32 = 1 << 26; // Strip Ethernet CRC

// TX Control bits
const TCTL_EN: u32 = 1 << 1; // Transmitter Enable
const TCTL_PSP: u32 = 1 << 3; // Pad Short Packets

// Interrupt Cause bits
const ICR_TXDW: u32 = 1 << 0;
const ICR_LSC: u32 = 1 << 2;
const ICR_RXT0: u32 = 1 << 7;

// TX Descriptor command bits
const TDESC_CMD_EOP: u8 = 1 << 0;
const TDESC_CMD_IFCS: u8 = 1 << 1;
const TDESC_CMD_RS: u8 = 1 << 3;

// ── Descriptors ─────────────────────────────────────────────────────────────

const NUM_RX_DESC: usize = 256;
const NUM_TX_DESC: usize = 256;
const RX_BUF_SIZE: usize = 2048;

#[repr(C)]
struct RxDesc {
    buffer_addr: u64,
    length: u16,
    checksum: u16,
    status: u8,
    errors: u8,
    special: u16,
}

#[repr(C)]
struct TxDesc {
    buffer_addr: u64,
    length: u16,
    cso: u8,
    cmd: u8,
    status: u8,
    css: u8,
    special: u16,
}

// ── Driver State ────────────────────────────────────────────────────────────

struct IgcState {
    irq: u8,
    mmio: u64,
    mac: [u8; 6],
    rx: Ring<RxDesc, NUM_RX_DESC>,
    tx: Ring<TxDesc, NUM_TX_DESC>,
    rx_next: usize,
    tx_next: usize,
}

// Keep existing I210/I211 and chipset probes, but never probe an unknown
// Intel NIC by vendor alone. Exclude blank-NVM provisioning IDs.
pub(crate) const PCI_IDS: &[u16] = &[
    0x1533, 0x1539, 0x15f6, // I210 and I211
    0x15b7, 0x15b8, 0x15f4, 0x15f5, 0x15f9, 0x15fa, 0x15fb, 0x15fc, // chipset LAN
    0x15f2, 0x15f3, 0x15f8, 0x3100, 0x3101, 0x5502, 0x0d9f, // I225
    0x125b, 0x125c, 0x125d, 0x3102, 0x5503, // I226
    0x15f7, 0x125e, // I220 and I221
];

const DRIVER_NAME: &str = "Intel I225";
static IRQ_MMIO: AtomicU64 = AtomicU64::new(0);
/// Registers stay mapped for the next start.
static MAPPED: AtomicU64 = AtomicU64::new(0);
static IGC_STATE: Spinlock<Option<IgcState>> = Spinlock::new(None);

// ── MMIO Helpers ────────────────────────────────────────────────────────────

#[inline(always)]
unsafe fn rd(base: u64, reg: u32) -> u32 {
    core::ptr::read_volatile((base + reg as u64) as *const u32)
}

#[inline(always)]
unsafe fn wr(base: u64, reg: u32, val: u32) {
    core::ptr::write_volatile((base + reg as u64) as *mut u32, val);
}

// ── Initialization ──────────────────────────────────────────────────────────

pub fn init_and_register(pci: &PciDevice) -> bool {
    let bar0 = (pci.bars[0] & !0xF) as u64;
    if bar0 == 0 {
        return false;
    }

    if IGC_STATE.lock().is_some() {
        return false;
    }
    let Some(rx) = Ring::<RxDesc, NUM_RX_DESC>::allocate() else {
        crate::serial_println!("  IGC: insufficient RX DMA memory");
        return false;
    };
    let Some(tx) = Ring::<TxDesc, NUM_TX_DESC>::allocate() else {
        crate::serial_println!("  IGC: insufficient TX DMA memory");
        return false;
    };

    // Enable bus mastering + memory space
    let cmd = crate::drivers::pci::pci_config_read32(pci.bus, pci.device, pci.function, 0x04);
    crate::drivers::pci::pci_config_write32(pci.bus, pci.device, pci.function, 0x04, cmd | 0x07);

    // Map MMIO (128 KiB for igc)
    let mmio = match MAPPED.load(Ordering::Acquire) {
        0 => match virtual_mem::map_mmio(PhysAddr::new(bar0), 32) {
            Some(v) => v.as_u64(),
            None => return false,
        },
        known => known,
    };
    MAPPED.store(mmio, Ordering::Release);

    let irq = pci.interrupt_line;

    unsafe {
        // Device reset
        wr(mmio, REG_CTRL, rd(mmio, REG_CTRL) | CTRL_RST);
        for _ in 0..100_000 {
            core::hint::spin_loop();
        }
        // Set link up
        wr(mmio, REG_CTRL, rd(mmio, REG_CTRL) | CTRL_SLU);

        // Disable interrupts during setup
        wr(mmio, REG_IMC, 0xFFFF_FFFF);
        rd(mmio, REG_ICR); // Clear pending

        // Read MAC from RAL/RAH registers
        let ral = rd(mmio, REG_RAL0);
        let rah = rd(mmio, REG_RAH0);
        let mac = [
            (ral & 0xFF) as u8,
            ((ral >> 8) & 0xFF) as u8,
            ((ral >> 16) & 0xFF) as u8,
            ((ral >> 24) & 0xFF) as u8,
            (rah & 0xFF) as u8,
            ((rah >> 8) & 0xFF) as u8,
        ];

        // If MAC is all zeros/FF, try reading from EEPROM
        let mac = if mac == [0; 6] || mac == [0xFF; 6] {
            read_mac_eeprom(mmio)
        } else {
            mac
        };

        crate::serial_println!(
            "  IGC: MAC {:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
            mac[0],
            mac[1],
            mac[2],
            mac[3],
            mac[4],
            mac[5]
        );

        // Clear MTA
        for i in 0..128u32 {
            wr(mmio, REG_MTA + i * 4, 0);
        }

        for i in 0..NUM_RX_DESC {
            (*rx.descriptor(i)).buffer_addr = rx.buffer_address(i);
        }
        for i in 0..NUM_TX_DESC {
            let desc = tx.descriptor(i);
            (*desc).buffer_addr = tx.buffer_address(i);
            (*desc).status = 1; // DD=1 (available)
        }
        fence(Ordering::Release);
        let mut state = IGC_STATE.lock();
        if state.is_some() {
            return false;
        }
        let rx_phys = rx.dma_base();
        let tx_phys = tx.dma_base();

        // Program RX
        wr(mmio, REG_RDBAL, rx_phys as u32);
        wr(mmio, REG_RDBAH, (rx_phys >> 32) as u32);
        wr(mmio, REG_RDLEN, (NUM_RX_DESC * 16) as u32);
        wr(mmio, REG_RDH, 0);
        wr(mmio, REG_RDT, (NUM_RX_DESC - 1) as u32);

        // Program TX
        wr(mmio, REG_TDBAL, tx_phys as u32);
        wr(mmio, REG_TDBAH, (tx_phys >> 32) as u32);
        wr(mmio, REG_TDLEN, (NUM_TX_DESC * 16) as u32);
        wr(mmio, REG_TDH, 0);
        wr(mmio, REG_TDT, 0);

        // IPG
        wr(mmio, REG_TIPG, 10 | (8 << 10) | (6 << 20));

        // Enable RX
        wr(
            mmio,
            REG_RCTL,
            RCTL_EN | RCTL_BAM | RCTL_BSIZE_2048 | RCTL_SECRC,
        );

        // Enable TX
        wr(mmio, REG_TCTL, TCTL_EN | TCTL_PSP | (15 << 4) | (64 << 12));

        // Enable interrupts
        wr(mmio, REG_RDTR, 64); // RX coalescing 64µs
        wr(mmio, REG_IMS, ICR_RXT0 | ICR_LSC | ICR_TXDW);

        *state = Some(IgcState {
            irq,
            mmio,
            mac,
            rx,
            tx,
            // RDH starts at zero. RDT is the last returned descriptor,
            // not the index of the first frame to consume.
            rx_next: 0,
            tx_next: 0,
        });
        IRQ_MMIO.store(mmio, Ordering::Release);
        drop(state);

        // Register IRQ
        if irq > 0 && irq < 32 {
            crate::arch::x86::irq::register_irq(irq, igc_irq_handler);
            if crate::arch::x86::apic::is_initialized() {
                crate::arch::x86::ioapic::unmask_irq(irq);
            }
        }

        let link = rd(mmio, REG_STATUS) & (1 << 1) != 0;
        crate::serial_println!("[OK] Intel IGC Ethernet (IRQ={}, link={})", irq, link);
    }

    super::register(Box::new(IgcDriver));
    true
}

unsafe fn read_mac_eeprom(mmio: u64) -> [u8; 6] {
    let mut mac = [0u8; 6];
    for i in 0..3u32 {
        wr(mmio, REG_EERD, (i << 8) | 1); // Start read
        for _ in 0..10_000 {
            let val = rd(mmio, REG_EERD);
            if val & (1 << 4) != 0 {
                let data = (val >> 16) as u16;
                mac[i as usize * 2] = (data & 0xFF) as u8;
                mac[i as usize * 2 + 1] = (data >> 8) as u8;
                break;
            }
            core::hint::spin_loop();
        }
    }
    mac
}

// ── TX / RX ─────────────────────────────────────────────────────────────────

fn transmit(data: &[u8]) -> bool {
    if data.is_empty() || data.len() > 1536 {
        return false;
    }
    let mut guard = IGC_STATE.lock();
    let igc = match guard.as_mut() {
        Some(s) => s,
        None => return false,
    };
    let index = igc.tx_next;
    let desc = igc.tx.descriptor(index);
    unsafe {
        if (&raw const (*desc).status).read_volatile() & 1 == 0 {
            return false;
        }
        fence(Ordering::Acquire);
        igc.tx.transmit(index, data);
        (&raw mut (*desc).length).write_volatile(data.len() as u16);
        (&raw mut (*desc).cmd).write_volatile(TDESC_CMD_EOP | TDESC_CMD_IFCS | TDESC_CMD_RS);
        (&raw mut (*desc).status).write_volatile(0);
        fence(Ordering::Release);
        igc.tx_next = (index + 1) % NUM_TX_DESC;
        wr(igc.mmio, REG_TDT, igc.tx_next as u32);
    }
    true
}

fn process_rx(igc: &mut IgcState, out: &mut Vec<Vec<u8>>) {
    let mut returned = None;
    for _ in 0..NUM_RX_DESC {
        let index = igc.rx_next;
        let desc = igc.rx.descriptor(index);
        unsafe {
            let status = (&raw const (*desc).status).read_volatile();
            if status & 1 == 0 {
                break;
            }
            fence(Ordering::Acquire);
            let len = (&raw const (*desc).length).read_volatile() as usize;
            if len <= RX_BUF_SIZE && status & 2 != 0 {
                igc.rx.receive(index, len, out);
            }
            (&raw mut (*desc).status).write_volatile(0);
        }
        returned = Some(index);
        igc.rx_next = (index + 1) % NUM_RX_DESC;
    }
    if let Some(tail) = returned {
        fence(Ordering::Release);
        unsafe { wr(igc.mmio, REG_RDT, tail as u32) };
    }
}

fn igc_irq_handler(_irq: u8) {
    // ICR is read-to-clear. Acknowledge it even if this port isn't primary.
    let base = IRQ_MMIO.load(Ordering::Acquire);
    if base == 0 {
        return;
    }
    let status = unsafe { rd(base, REG_ICR) };
    if status != u32::MAX && status & ICR_RXT0 != 0 && super::serves(DRIVER_NAME) {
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
            .map(|s| unsafe { rd(s.mmio, REG_STATUS) & 2 != 0 })
            .unwrap_or(false)
    }
    fn retire(&mut self) -> bool {
        let Some(old) = IGC_STATE.lock().take() else { return false };
        IRQ_MMIO.store(0, Ordering::Release);
        unsafe {
            // Interrupts, receiver and transmitter off, then a reset. The
            // device reads or writes no memory afterwards.
            wr(old.mmio, REG_IMC, u32::MAX);
            wr(old.mmio, REG_RCTL, 0);
            wr(old.mmio, REG_TCTL, 0);
            crate::arch::x86::pit::delay_ms(10);
            wr(old.mmio, REG_CTRL, rd(old.mmio, REG_CTRL) | CTRL_RST);
            crate::arch::x86::pit::delay_ms(10);
            wr(old.mmio, REG_IMC, u32::MAX);
            rd(old.mmio, REG_ICR);
        }
        crate::arch::x86::irq::unregister_handler(old.irq, igc_irq_handler);
        true
    }
}

pub fn probe(pci: &PciDevice) -> Option<Box<dyn crate::drivers::hal::Driver>> {
    if init_and_register(pci) {
        super::create_hal_driver("Intel I225/I210 Ethernet")
    } else {
        None
    }
}
