//! Realtek RTL8125 2.5 Gigabit Ethernet driver.
//!
//! The RTL8125 is the successor to RTL8168 with 2.5 GbE support.
//! Found on most gaming motherboards manufactured since 2020.
//! PCI vendor 0x10EC, devices 0x8125 (RTL8125B), 0x3000 (RTL8125BG).
//!
//! Uses a similar architecture to RTL8168 but with larger descriptor rings,
//! extended register space, and 2.5 Gbps PHY. Register layout is mostly
//! compatible with RTL8168 for basic operation.

use super::rtl_ring::{Rings, RX_BUF_SIZE};
use crate::drivers::pci::PciDevice;
use crate::memory::address::PhysAddr;
use crate::memory::virtual_mem;
use crate::sync::spinlock::Spinlock;
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

// ── Register Offsets (RTL8125-specific) ─────────────────────────────────────
// Mostly compatible with RTL8168, but some registers moved or extended.

const REG_MAC0: u32 = 0x00;
const REG_MAC4: u32 = 0x04;
const REG_TNPDS_LO: u32 = 0x20;
const REG_TNPDS_HI: u32 = 0x24;
const REG_CMD: u32 = 0x37;
const REG_TPPOLL: u32 = 0x38;
const REG_IMR0: u32 = 0x38; // Interrupt Mask (RTL8125 uses 32-bit at 0x38 in new layout)
const REG_ISR0: u32 = 0x3C; // Interrupt Status
                            // RTL8125 uses extended interrupt registers
const REG_IMR_8125: u32 = 0x0800; // RTL8125B Interrupt Mask Register
const REG_ISR_8125: u32 = 0x0804; // RTL8125B Interrupt Status Register
const REG_TX_CONFIG: u32 = 0x40;
const REG_RX_CONFIG: u32 = 0x44;
const REG_9346CR: u32 = 0x50;
const REG_PHY_STATUS: u32 = 0x6C;
const REG_RMS: u32 = 0xDA;
const REG_CPCR: u32 = 0xE0;
const REG_RDSAR_LO: u32 = 0xE4;
const REG_RDSAR_HI: u32 = 0xE8;
const REG_MTPS: u32 = 0xEC;

// RTL8125 extended TX descriptor address (for queue 0)
const REG_Q0_TNPDS_LO: u32 = 0x2000;
const REG_Q0_TNPDS_HI: u32 = 0x2004;
const REG_Q0_RDT: u32 = 0x2010; // TX doorbell

// Command register bits
const CMD_TX_ENABLE: u8 = 1 << 2;
const CMD_RX_ENABLE: u8 = 1 << 3;
const CMD_RESET: u8 = 1 << 4;

// Interrupt bits
const INT_ROK: u32 = 1 << 0;
const INT_TOK: u32 = 1 << 2;
const INT_LINK_CHG: u32 = 1 << 5;
const INT_RDU: u32 = 1 << 4;

const PHY_LINK_STATUS: u32 = 1 << 1;
const DRIVER_NAME: &str = "Realtek RTL8125";

struct Rtl8125 {
    irq: u8,
    mmio_base: u64,
    mac: [u8; 6],
    rings: Rings,
}

static IRQ_MMIO: AtomicU64 = AtomicU64::new(0);
/// Registers stay mapped for the next start.
static MAPPED: AtomicU64 = AtomicU64::new(0);
static RTL8125_STATE: Spinlock<Option<Rtl8125>> = Spinlock::new(None);

#[inline(always)]
unsafe fn rd8(base: u64, reg: u32) -> u8 {
    core::ptr::read_volatile((base + reg as u64) as *const u8)
}
#[inline(always)]
unsafe fn rd16(base: u64, reg: u32) -> u16 {
    core::ptr::read_volatile((base + reg as u64) as *const u16)
}
#[inline(always)]
unsafe fn rd32(base: u64, reg: u32) -> u32 {
    core::ptr::read_volatile((base + reg as u64) as *const u32)
}
#[inline(always)]
unsafe fn wr8(base: u64, reg: u32, v: u8) {
    core::ptr::write_volatile((base + reg as u64) as *mut u8, v);
}
#[inline(always)]
unsafe fn wr16(base: u64, reg: u32, v: u16) {
    core::ptr::write_volatile((base + reg as u64) as *mut u16, v);
}
#[inline(always)]
unsafe fn wr32(base: u64, reg: u32, v: u32) {
    core::ptr::write_volatile((base + reg as u64) as *mut u32, v);
}

pub fn init_and_register(pci: &PciDevice) -> bool {
    let bar2 = (pci.bars[2] & !0xF) as u64;
    let bar0 = (pci.bars[0] & !0xF) as u64;
    let bar_phys = if bar2 != 0 { bar2 } else { bar0 };
    if bar_phys == 0 {
        return false;
    }

    if RTL8125_STATE.lock().is_some() {
        return false;
    }
    let Some(rings) = Rings::allocate() else {
        crate::serial_println!("  RTL8125: insufficient DMA memory");
        return false;
    };

    let cmd = crate::drivers::pci::pci_config_read32(pci.bus, pci.device, pci.function, 0x04);
    crate::drivers::pci::pci_config_write32(pci.bus, pci.device, pci.function, 0x04, cmd | 0x07);

    // RTL8125 needs more MMIO space (extended registers at 0x0800+)
    let mmio_virt = match MAPPED.load(Ordering::Acquire) {
        0 => match virtual_mem::map_mmio(PhysAddr::new(bar_phys), 16) {
            Some(v) => v.as_u64(),
            None => return false,
        },
        known => known,
    };
    MAPPED.store(mmio_virt, Ordering::Release);
    let irq = pci.interrupt_line;

    unsafe {
        wr8(mmio_virt, REG_CMD, CMD_RESET);
        for _ in 0..10_000 {
            if rd8(mmio_virt, REG_CMD) & CMD_RESET == 0 {
                break;
            }
            core::hint::spin_loop();
        }

        wr8(mmio_virt, REG_9346CR, 0xC0); // Unlock

        let mac_lo = rd32(mmio_virt, REG_MAC0);
        let mac_hi = rd16(mmio_virt, REG_MAC4);
        let mac = [
            (mac_lo & 0xFF) as u8,
            ((mac_lo >> 8) & 0xFF) as u8,
            ((mac_lo >> 16) & 0xFF) as u8,
            ((mac_lo >> 24) & 0xFF) as u8,
            (mac_hi & 0xFF) as u8,
            ((mac_hi >> 8) & 0xFF) as u8,
        ];

        crate::serial_println!(
            "  RTL8125: MAC {:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
            mac[0],
            mac[1],
            mac[2],
            mac[3],
            mac[4],
            mac[5]
        );

        wr16(mmio_virt, REG_RMS, RX_BUF_SIZE as u16);
        wr8(mmio_virt, REG_MTPS, 0x3B);

        // A live DMA ring must never be replaced while its device is armed.
        let mut state = RTL8125_STATE.lock();
        if state.is_some() {
            return false;
        }
        let (rx_phys, tx_phys) = rings.bases();
        wr32(mmio_virt, REG_RDSAR_LO, rx_phys as u32);
        wr32(mmio_virt, REG_RDSAR_HI, (rx_phys >> 32) as u32);
        wr32(mmio_virt, REG_TNPDS_LO, tx_phys as u32);
        wr32(mmio_virt, REG_TNPDS_HI, (tx_phys >> 32) as u32);

        wr32(mmio_virt, REG_RX_CONFIG, 0x0000_E70F);
        wr32(mmio_virt, REG_TX_CONFIG, 0x0300_0700);

        let cpcr = rd16(mmio_virt, REG_CPCR);
        wr16(mmio_virt, REG_CPCR, cpcr | (1 << 5) | (1 << 6));

        wr8(mmio_virt, REG_CMD, CMD_TX_ENABLE | CMD_RX_ENABLE);

        // Use legacy interrupt registers (compatible mode)
        wr16(
            mmio_virt,
            0x3C,
            (INT_ROK | INT_TOK | INT_LINK_CHG | INT_RDU) as u16,
        );

        wr8(mmio_virt, REG_9346CR, 0x00); // Lock

        *state = Some(Rtl8125 {
            irq,
            mmio_base: mmio_virt,
            mac,
            rings,
        });
        IRQ_MMIO.store(mmio_virt, Ordering::Release);
        drop(state);

        if irq > 0 && irq < 32 {
            crate::arch::x86::irq::register_irq(irq, rtl8125_irq);
            if crate::arch::x86::apic::is_initialized() {
                crate::arch::x86::ioapic::unmask_irq(irq);
            }
        }

        let link = rd32(mmio_virt, REG_PHY_STATUS) & PHY_LINK_STATUS != 0;
        crate::serial_println!("[OK] RTL8125 2.5GbE (IRQ={}, link={})", irq, link);
    }

    super::register(Box::new(Rtl8125Driver));
    true
}

fn transmit(data: &[u8]) -> bool {
    let mut state = RTL8125_STATE.lock();
    let Some(rtl) = state.as_mut() else {
        return false;
    };
    if !rtl.rings.transmit(data) {
        return false;
    }
    unsafe { wr8(rtl.mmio_base, REG_TPPOLL, 0x40) };
    true
}

fn rtl8125_irq(_irq: u8) {
    // Acknowledge the shared IRQ without acquiring the NIC lock. Only the
    // selected interface may deliver frames, in the same order as polling.
    let base = IRQ_MMIO.load(Ordering::Acquire);
    if base == 0 {
        return;
    }
    let status = unsafe { rd16(base, 0x3E) };
    if status == 0 || status == u16::MAX {
        return;
    }
    unsafe { wr16(base, 0x3E, status) };
    if status & (INT_ROK | INT_RDU) as u16 != 0 && super::serves(DRIVER_NAME) {
        crate::net::poll_primary_rx();
    }
}

struct Rtl8125Driver;
impl super::NetworkDriver for Rtl8125Driver {
    fn name(&self) -> &str {
        DRIVER_NAME
    }
    fn transmit(&mut self, data: &[u8]) -> bool {
        transmit(data)
    }
    fn poll_rx_into(&mut self, out: &mut Vec<Vec<u8>>) {
        if let Some(rtl) = RTL8125_STATE.lock().as_mut() {
            rtl.rings.poll(out);
        }
    }
    fn get_mac(&self) -> [u8; 6] {
        RTL8125_STATE
            .lock()
            .as_ref()
            .map(|r| r.mac)
            .unwrap_or([0; 6])
    }
    fn link_up(&self) -> bool {
        RTL8125_STATE
            .lock()
            .as_ref()
            .map(|r| unsafe { rd32(r.mmio_base, REG_PHY_STATUS) & PHY_LINK_STATUS != 0 })
            .unwrap_or(false)
    }
    fn retire(&mut self) -> bool {
        let Some(old) = RTL8125_STATE.lock().take() else { return false };
        IRQ_MMIO.store(0, Ordering::Release);
        unsafe {
            // No interrupts, then a reset, which ends all memory accesses.
            wr16(old.mmio_base, 0x3C, 0);
            wr8(old.mmio_base, REG_CMD, CMD_RESET);
            crate::arch::x86::pit::delay_ms(10);
            wr16(old.mmio_base, 0x3E, u16::MAX);
        }
        crate::arch::x86::irq::unregister_handler(old.irq, rtl8125_irq);
        true
    }
}

pub fn probe(pci: &PciDevice) -> Option<Box<dyn crate::drivers::hal::Driver>> {
    if init_and_register(pci) {
        super::create_hal_driver("Realtek RTL8125 2.5GbE")
    } else {
        None
    }
}
