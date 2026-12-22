//! Realtek RTL8111/8168 Gigabit Ethernet driver.
//!
//! Covers the most common Ethernet chipset family found in consumer hardware.
//! PCI vendor 0x10EC, devices 0x8168 (RTL8111B+), 0x8136 (RTL8101/8102),
//! 0x8161 (RTL8111C), 0x8167 (RTL8169SC).
//!
//! Uses MMIO registers (BAR2) for control, and descriptor rings for DMA.
//! Supports basic TX/RX with interrupt-driven receive.

use super::rtl_ring::{Rings, RX_BUF_SIZE};
use crate::drivers::pci::PciDevice;
use crate::memory::address::PhysAddr;
use crate::memory::virtual_mem;
use crate::sync::spinlock::Spinlock;
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

// ── MMIO Register Offsets ───────────────────────────────────────────────────

const REG_MAC0: u32 = 0x00; // MAC address bytes 0-3
const REG_MAC4: u32 = 0x04; // MAC address bytes 4-5
const REG_TNPDS_LO: u32 = 0x20; // TX Normal Priority Desc Start Addr (low)
const REG_TNPDS_HI: u32 = 0x24; // TX Normal Priority Desc Start Addr (high)
const REG_CMD: u32 = 0x37; // Command register (8-bit)
const REG_TPPOLL: u32 = 0x38; // TX Priority Poll (8-bit)
const REG_IMR: u32 = 0x3C; // Interrupt Mask Register (16-bit)
const REG_ISR: u32 = 0x3E; // Interrupt Status Register (16-bit)
const REG_TX_CONFIG: u32 = 0x40; // TX Configuration
const REG_RX_CONFIG: u32 = 0x44; // RX Configuration
const REG_9346CR: u32 = 0x50; // 93C46 Command Register
const REG_CONFIG1: u32 = 0x52; // Configuration Register 1
const REG_PHYAR: u32 = 0x60; // PHY Access Register
const REG_PHY_STATUS: u32 = 0x6C; // PHY Status
const REG_RMS: u32 = 0xDA; // RX Max Size (16-bit)
const REG_CPCR: u32 = 0xE0; // C+ Command Register (16-bit)
const REG_RDSAR_LO: u32 = 0xE4; // RX Desc Start Addr (low)
const REG_RDSAR_HI: u32 = 0xE8; // RX Desc Start Addr (high)
const REG_MTPS: u32 = 0xEC; // Max TX Packet Size (8-bit)

// Command register bits
const CMD_TX_ENABLE: u8 = 1 << 2;
const CMD_RX_ENABLE: u8 = 1 << 3;
const CMD_RESET: u8 = 1 << 4;

// Interrupt bits
const INT_ROK: u16 = 1 << 0; // RX OK
const INT_TOK: u16 = 1 << 2; // TX OK
const INT_LINK_CHG: u16 = 1 << 5; // Link Change
const INT_RDU: u16 = 1 << 4; // RX Descriptor Unavailable

const PHY_LINK_STATUS: u32 = 1 << 1;
const DRIVER_NAME: &str = "Realtek RTL8168";

struct Rtl8168 {
    irq: u8,
    mmio_base: u64,
    mac: [u8; 6],
    rings: Rings,
}

static IRQ_MMIO: AtomicU64 = AtomicU64::new(0);
/// Registers stay mapped for the next start.
static MAPPED: AtomicU64 = AtomicU64::new(0);
static RTL_STATE: Spinlock<Option<Rtl8168>> = Spinlock::new(None);

// ── MMIO Helpers ────────────────────────────────────────────────────────────

#[inline(always)]
unsafe fn mmio_read8(base: u64, reg: u32) -> u8 {
    core::ptr::read_volatile((base + reg as u64) as *const u8)
}

#[inline(always)]
unsafe fn mmio_read16(base: u64, reg: u32) -> u16 {
    core::ptr::read_volatile((base + reg as u64) as *const u16)
}

#[inline(always)]
unsafe fn mmio_read32(base: u64, reg: u32) -> u32 {
    core::ptr::read_volatile((base + reg as u64) as *const u32)
}

#[inline(always)]
unsafe fn mmio_write8(base: u64, reg: u32, val: u8) {
    core::ptr::write_volatile((base + reg as u64) as *mut u8, val);
}

#[inline(always)]
unsafe fn mmio_write16(base: u64, reg: u32, val: u16) {
    core::ptr::write_volatile((base + reg as u64) as *mut u16, val);
}

#[inline(always)]
unsafe fn mmio_write32(base: u64, reg: u32, val: u32) {
    core::ptr::write_volatile((base + reg as u64) as *mut u32, val);
}

// ── Initialization ──────────────────────────────────────────────────────────

pub fn init_and_register(pci: &PciDevice) -> bool {
    // Get BAR — RTL8168 uses BAR2 (MMIO) or BAR1 depending on variant
    let bar2 = pci.bars[2] & !0xF;
    let bar1 = pci.bars[1] & !0xF;
    let bar_phys = if bar2 != 0 { bar2 as u64 } else { bar1 as u64 };
    if bar_phys == 0 {
        crate::serial_println!("  RTL8168: no MMIO BAR found");
        return false;
    }

    if RTL_STATE.lock().is_some() {
        return false;
    }
    let Some(rings) = Rings::allocate() else {
        crate::serial_println!("  RTL8168: insufficient DMA memory");
        return false;
    };

    let cmd = crate::drivers::pci::pci_config_read32(pci.bus, pci.device, pci.function, 0x04);
    crate::drivers::pci::pci_config_write32(pci.bus, pci.device, pci.function, 0x04, cmd | 0x07);

    // Map MMIO (4 KiB is enough for RTL8168 registers)
    let mmio_virt = match MAPPED.load(Ordering::Acquire) {
        0 => match virtual_mem::map_mmio(PhysAddr::new(bar_phys), 4) {
            Some(v) => v.as_u64(),
            None => return false,
        },
        known => known,
    };
    MAPPED.store(mmio_virt, Ordering::Release);

    let irq = pci.interrupt_line;

    unsafe {
        // Software reset
        mmio_write8(mmio_virt, REG_CMD, CMD_RESET);
        for _ in 0..10_000 {
            if mmio_read8(mmio_virt, REG_CMD) & CMD_RESET == 0 {
                break;
            }
            core::hint::spin_loop();
        }

        // Unlock config registers (9346CR = 0xC0)
        mmio_write8(mmio_virt, REG_9346CR, 0xC0);

        // Read MAC address
        let mac_lo = mmio_read32(mmio_virt, REG_MAC0);
        let mac_hi = mmio_read16(mmio_virt, REG_MAC4);
        let mac = [
            (mac_lo & 0xFF) as u8,
            ((mac_lo >> 8) & 0xFF) as u8,
            ((mac_lo >> 16) & 0xFF) as u8,
            ((mac_lo >> 24) & 0xFF) as u8,
            (mac_hi & 0xFF) as u8,
            ((mac_hi >> 8) & 0xFF) as u8,
        ];

        crate::serial_println!(
            "  RTL8168: MAC {:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
            mac[0],
            mac[1],
            mac[2],
            mac[3],
            mac[4],
            mac[5]
        );

        // Set RX max packet size
        mmio_write16(mmio_virt, REG_RMS, RX_BUF_SIZE as u16);
        // Set TX max packet size (in units of 128 bytes, so 0x3B = 7552 bytes)
        mmio_write8(mmio_virt, REG_MTPS, 0x3B);

        // A live DMA ring must never be replaced while its device is armed.
        let mut state = RTL_STATE.lock();
        if state.is_some() {
            return false;
        }
        let (rx_phys, tx_phys) = rings.bases();
        // Program descriptor ring addresses
        mmio_write32(mmio_virt, REG_RDSAR_LO, rx_phys as u32);
        mmio_write32(mmio_virt, REG_RDSAR_HI, (rx_phys >> 32) as u32);
        mmio_write32(mmio_virt, REG_TNPDS_LO, tx_phys as u32);
        mmio_write32(mmio_virt, REG_TNPDS_HI, (tx_phys >> 32) as u32);

        // RX config: accept broadcast, accept physical match, no wrap
        mmio_write32(mmio_virt, REG_RX_CONFIG, 0x0000_E70F);
        // TX config: IFG standard, DMA burst
        mmio_write32(mmio_virt, REG_TX_CONFIG, 0x0300_0700);

        // C+ command: RX checksum offload, RX VLAN detagging
        let cpcr = mmio_read16(mmio_virt, REG_CPCR);
        mmio_write16(mmio_virt, REG_CPCR, cpcr | (1 << 5) | (1 << 6));

        // Enable TX and RX
        mmio_write8(mmio_virt, REG_CMD, CMD_TX_ENABLE | CMD_RX_ENABLE);

        // Enable interrupts: ROK, TOK, Link Change, RDU
        mmio_write16(
            mmio_virt,
            REG_IMR,
            INT_ROK | INT_TOK | INT_LINK_CHG | INT_RDU,
        );

        // Lock config registers
        mmio_write8(mmio_virt, REG_9346CR, 0x00);

        // Store state
        *state = Some(Rtl8168 {
            irq,
            mmio_base: mmio_virt,
            mac,
            rings,
        });
        IRQ_MMIO.store(mmio_virt, Ordering::Release);
        drop(state);

        if irq > 0 && irq < 32 {
            crate::arch::x86::irq::register_irq(irq, rtl_irq_handler);
            if crate::arch::x86::apic::is_initialized() {
                crate::arch::x86::ioapic::unmask_irq(irq);
            } else {
                crate::arch::x86::pic::unmask(irq);
            }
        }

        // Check link status
        let phy = mmio_read32(mmio_virt, REG_PHY_STATUS);
        let link = phy & PHY_LINK_STATUS != 0;
        crate::serial_println!("[OK] RTL8168 Gigabit Ethernet (IRQ={}, link={})", irq, link);
    }

    // Register with network subsystem
    super::register(Box::new(Rtl8168Driver));
    true
}

// ── TX ──────────────────────────────────────────────────────────────────────

fn transmit(data: &[u8]) -> bool {
    let mut state = RTL_STATE.lock();
    let Some(rtl) = state.as_mut() else {
        return false;
    };
    if !rtl.rings.transmit(data) {
        return false;
    }
    unsafe { mmio_write8(rtl.mmio_base, REG_TPPOLL, 0x40) };
    true
}

fn rtl_irq_handler(_irq: u8) {
    // Acknowledge the shared IRQ without acquiring the NIC lock. Only the
    // selected interface may deliver frames, in the same order as polling.
    let base = IRQ_MMIO.load(Ordering::Acquire);
    if base == 0 {
        return;
    }
    let status = unsafe { mmio_read16(base, REG_ISR) };
    if status == 0 || status == u16::MAX {
        return;
    }
    unsafe { mmio_write16(base, REG_ISR, status) };
    if status & (INT_ROK | INT_RDU) as u16 != 0 && super::serves(DRIVER_NAME) {
        crate::net::poll_primary_rx();
    }
}

pub struct Rtl8168Driver;

impl super::NetworkDriver for Rtl8168Driver {
    fn name(&self) -> &str {
        DRIVER_NAME
    }
    fn transmit(&mut self, data: &[u8]) -> bool {
        transmit(data)
    }
    fn poll_rx_into(&mut self, out: &mut Vec<Vec<u8>>) {
        if let Some(rtl) = RTL_STATE.lock().as_mut() {
            rtl.rings.poll(out);
        }
    }
    fn get_mac(&self) -> [u8; 6] {
        RTL_STATE.lock().as_ref().map(|r| r.mac).unwrap_or([0; 6])
    }
    fn link_up(&self) -> bool {
        RTL_STATE
            .lock()
            .as_ref()
            .map(|r| unsafe { mmio_read32(r.mmio_base, REG_PHY_STATUS) & PHY_LINK_STATUS != 0 })
            .unwrap_or(false)
    }
    fn retire(&mut self) -> bool {
        let Some(old) = RTL_STATE.lock().take() else { return false };
        IRQ_MMIO.store(0, Ordering::Release);
        unsafe {
            // No interrupts, then a reset, which ends all memory accesses.
            mmio_write16(old.mmio_base, REG_IMR, 0);
            mmio_write8(old.mmio_base, REG_CMD, CMD_RESET);
            crate::arch::x86::pit::delay_ms(10);
            mmio_write16(old.mmio_base, REG_ISR, u16::MAX);
        }
        crate::arch::x86::irq::unregister_handler(old.irq, rtl_irq_handler);
        true
    }
}

pub fn is_available() -> bool {
    RTL_STATE.lock().is_some()
}

pub fn probe(pci: &PciDevice) -> Option<Box<dyn crate::drivers::hal::Driver>> {
    if init_and_register(pci) {
        super::create_hal_driver("Realtek RTL8168 Gigabit Ethernet")
    } else {
        None
    }
}
