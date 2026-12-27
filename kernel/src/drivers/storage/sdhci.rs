//! SDHCI (SD Host Controller Interface) driver for SD/SDHC/SDXC card readers.
//!
//! PCI class 08:05 (SD Host Controller), version 2.0/3.0.
//! Found in laptops (built-in card readers), desktops (via USB or PCIe),
//! and embedded systems.
//!
//! Common controllers:
//! - Realtek RTS5209/5229/5249/525A (most common in laptops)
//! - O2 Micro OZ711/OZ776
//! - Ricoh R5C822
//! - GL9750/GL9755 (Genesys Logic)
//! - Intel Bay Trail / Apollo Lake integrated
//!
//! Implements the SD Host Controller Simplified Specification v3.00.
//! Supports SDSC (≤2 GB), SDHC (2-32 GB), and SDXC (32-2048 GB) cards.

use crate::drivers::pci::PciDevice;
use crate::memory::address::{PhysAddr, VirtAddr};
use crate::memory::virtual_mem;
use crate::sync::mutex::Mutex;
use alloc::boxed::Box;
use core::sync::atomic::{AtomicBool, Ordering};

// ── SDHCI Register Offsets ──────────────────────────────────────────────────

const SDHCI_DMA_ADDRESS: u32 = 0x00;
const SDHCI_BLOCK_SIZE: u32 = 0x04; // [15:0] block size, [31:16] block count
const SDHCI_ARGUMENT: u32 = 0x08;
const SDHCI_TRANSFER_MODE: u32 = 0x0C; // [15:0] mode, [31:16] command
const SDHCI_RESPONSE: u32 = 0x10; // 4 x 32-bit response
const SDHCI_BUFFER_DATA: u32 = 0x20;
const SDHCI_PRESENT_STATE: u32 = 0x24;
const SDHCI_HOST_CONTROL: u32 = 0x28; // byte at 0x28
const SDHCI_POWER_CONTROL: u32 = 0x29; // byte at 0x29
const SDHCI_CLOCK_CONTROL: u32 = 0x2C; // 16-bit at 0x2C
const SDHCI_TIMEOUT_CONTROL: u32 = 0x2E; // byte
const SDHCI_SOFTWARE_RESET: u32 = 0x2F; // byte
const SDHCI_INT_STATUS: u32 = 0x30;
const SDHCI_INT_ENABLE: u32 = 0x34;
const SDHCI_SIGNAL_ENABLE: u32 = 0x38;
const SDHCI_CAPABILITIES: u32 = 0x40; // 64-bit
const SDHCI_MAX_CURRENT: u32 = 0x48;
const SDHCI_HOST_VERSION: u32 = 0xFE; // 16-bit

// Present State bits
const STATE_CMD_INHIBIT: u32 = 1 << 0;
const STATE_DAT_INHIBIT: u32 = 1 << 1;
const STATE_CARD_INSERTED: u32 = 1 << 16;
const STATE_CARD_STABLE: u32 = 1 << 17;
/// Position of the switch on the card
const STATE_WRITE_ENABLED: u32 = 1 << 19;

// Interrupt Status bits
const INT_CMD_COMPLETE: u32 = 1 << 0;
const INT_TRANSFER_COMPLETE: u32 = 1 << 1;
const INT_DMA_INT: u32 = 1 << 3;
const INT_BUFFER_WRITE_READY: u32 = 1 << 4;
const INT_BUFFER_READ_READY: u32 = 1 << 5;
const INT_CARD_INSERT: u32 = 1 << 6;
const INT_CARD_REMOVE: u32 = 1 << 7;
const INT_ERROR: u32 = 1 << 15;

// Software Reset bits
const RESET_ALL: u8 = 0x01;
const RESET_CMD: u8 = 0x02;
const RESET_DAT: u8 = 0x04;

// Transfer Mode bits
const TM_DMA: u16 = 1 << 0;
const TM_READ: u16 = 1 << 4; // Data direction: read
const TM_MULTI_BLOCK: u16 = 1 << 5;
const TM_BLOCK_COUNT_EN: u16 = 1 << 1;
const TM_AUTO_CMD12: u16 = 1 << 2;

/// Command register flag, passed together with the command index.
const CMD_HAS_DATA: u16 = 1 << 15;

// SD Commands
const CMD_GO_IDLE: u16 = 0;
const CMD_ALL_SEND_CID: u16 = 2;
const CMD_SEND_RELATIVE_ADDR: u16 = 3;
const CMD_SELECT_CARD: u16 = 7;
const CMD_SEND_IF_COND: u16 = 8;
const CMD_SEND_CSD: u16 = 9;
const CMD_STOP: u16 = 12;
const CMD_SET_BLOCKLEN: u16 = 16;
const CMD_READ_SINGLE: u16 = 17;
const CMD_READ_MULTIPLE: u16 = 18;
const CMD_WRITE_SINGLE: u16 = 24;
const CMD_WRITE_MULTIPLE: u16 = 25;
const CMD_APP_CMD: u16 = 55;
const ACMD_SD_SEND_OP_COND: u16 = 41;

// ── Driver State ────────────────────────────────────────────────────────────

struct SdhciController {
    mmio: u64,
    irq: u8,
    card_rca: u16, // Relative Card Address
    /// The card can be used.
    card_inserted: bool,
    card_sdhc: bool, // SDHC/SDXC (block addressing)
    total_sectors: u64,
    base_mhz: u32,
    /// The switch on the card forbids writing.
    locked: bool,
    disk_id: u8,
    /// Buffer below 4 GiB for controller DMA. None = copy through the port.
    bounce: Option<u32>,
}

static SDHCI_STATE: Mutex<Option<SdhciController>> = Mutex::new(None);
static PRESENT: AtomicBool = AtomicBool::new(false);
/// The same slot as other card readers
const DISK: u8 = 10;

// ── MMIO Helpers ────────────────────────────────────────────────────────────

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

// ── Command Execution ───────────────────────────────────────────────────────

fn wait_cmd_ready(mmio: u64) -> bool {
    for _ in 0..100_000 {
        let state = unsafe { rd32(mmio, SDHCI_PRESENT_STATE) };
        if state & STATE_CMD_INHIBIT == 0 {
            return true;
        }
        core::hint::spin_loop();
    }
    false
}

fn wait_dat_ready(mmio: u64) -> bool {
    for _ in 0..100_000 {
        let state = unsafe { rd32(mmio, SDHCI_PRESENT_STATE) };
        if state & STATE_DAT_INHIBIT == 0 {
            return true;
        }
        core::hint::spin_loop();
    }
    false
}

/// Send an SD command and wait for completion. Returns response words.
fn send_cmd(mmio: u64, cmd: u16, arg: u32, resp_type: u8) -> Option<[u32; 4]> {
    if !wait_cmd_ready(mmio) {
        return None;
    }

    // Clear interrupts
    unsafe {
        wr32(mmio, SDHCI_INT_STATUS, !INT_CARD_REMOVE);
    }

    // Set argument
    unsafe {
        wr32(mmio, SDHCI_ARGUMENT, arg);
    }

    // Build command register: [13:8]=cmd_index, [1:0]=resp_type, [5]=data_present
    let cmd_reg = ((cmd & 0x3F) << 8)
        | if cmd & CMD_HAS_DATA != 0 { 0x20 } else { 0 }
        | match resp_type {
            0 => 0x00, // No response
            1 => 0x1A, // R1: 48-bit, check CRC+index
            2 => 0x09, // R2: 136-bit, check CRC
            3 => 0x02, // R3: 48-bit, no CRC check (OCR)
            6 => 0x1A, // R6: 48-bit
            7 => 0x1B, // R1b: 48-bit with busy
            _ => 0x1A,
        };

    unsafe {
        wr16(mmio, SDHCI_TRANSFER_MODE + 2, cmd_reg);
    }

    // Wait for command complete
    for _ in 0..500_000 {
        let status = unsafe { rd32(mmio, SDHCI_INT_STATUS) };
        if status & INT_ERROR != 0 {
            unsafe {
                wr32(mmio, SDHCI_INT_STATUS, status & !INT_CARD_REMOVE);
            }
            return None;
        }
        if status & INT_CMD_COMPLETE != 0 {
            unsafe {
                wr32(mmio, SDHCI_INT_STATUS, INT_CMD_COMPLETE);
            }
            let r = unsafe {
                [
                    rd32(mmio, SDHCI_RESPONSE),
                    rd32(mmio, SDHCI_RESPONSE + 4),
                    rd32(mmio, SDHCI_RESPONSE + 8),
                    rd32(mmio, SDHCI_RESPONSE + 12),
                ]
            };
            return Some(r);
        }
        core::hint::spin_loop();
    }
    None
}

/// Run the card clock at `khz` or slower.
fn set_clock(mmio: u64, base_mhz: u32, khz: u32) {
    // Every controller supports power-of-two divisors up to 256.
    let mut half = 0u32;
    while base_mhz * 1000 / (half * 2).max(1) > khz && half < 128 {
        half = (half * 2).max(1);
    }
    let divider = (half as u16) << 8;
    unsafe {
        wr16(mmio, SDHCI_CLOCK_CONTROL, 0);
        wr16(mmio, SDHCI_CLOCK_CONTROL, divider | 0x0001);
        for _ in 0..100_000 {
            if rd16(mmio, SDHCI_CLOCK_CONTROL) & 0x0002 != 0 {
                break;
            }
            core::hint::spin_loop();
        }
        wr16(mmio, SDHCI_CLOCK_CONTROL, divider | 0x0005);
    }
}

// ── Card Initialization ─────────────────────────────────────────────────────

fn init_card(mmio: u64) -> Option<(u16, bool, u64)> {
    // CMD0: GO_IDLE_STATE
    send_cmd(mmio, CMD_GO_IDLE, 0, 0)?;

    // CMD8: SEND_IF_COND (voltage check, required for SDHC)
    let is_v2 = send_cmd(mmio, CMD_SEND_IF_COND, 0x000001AA, 1).is_some();
    if !is_v2 {
        reset_lines(mmio);
    }

    // ACMD41: SD_SEND_OP_COND — repeat until card ready
    let mut ready = false;
    let mut is_sdhc = false;
    // A card may take up to one second to leave its power-up state.
    for _ in 0..100 {
        send_cmd(mmio, CMD_APP_CMD, 0, 1)?;
        let hcs = if is_v2 { 1 << 30 } else { 0 }; // Host Capacity Support
        let ocr_arg = 0x00FF8000 | hcs; // 3.2-3.4V
        if let Some(resp) = send_cmd(mmio, ACMD_SD_SEND_OP_COND, ocr_arg, 3) {
            if resp[0] & (1 << 31) != 0 {
                ready = true;
                is_sdhc = resp[0] & (1 << 30) != 0;
                break;
            }
        }
        crate::arch::hal::delay_ms(10);
    }
    if !ready {
        return None;
    }

    // CMD2: ALL_SEND_CID
    send_cmd(mmio, CMD_ALL_SEND_CID, 0, 2)?;

    // CMD3: SEND_RELATIVE_ADDR → get RCA
    let resp = send_cmd(mmio, CMD_SEND_RELATIVE_ADDR, 0, 6)?;
    let rca = (resp[0] >> 16) as u16;

    // The card answers CMD9 only in stand-by state, before it is selected.
    let csd = send_cmd(mmio, CMD_SEND_CSD, (rca as u32) << 16, 2)?;
    let total_sectors = super::sd_csd::sectors(&csd)?;

    // CMD7: SELECT_CARD
    send_cmd(mmio, CMD_SELECT_CARD, (rca as u32) << 16, 7)?;
    if !wait_dat_ready(mmio) {
        return None;
    }
    if !is_sdhc {
        // Standard cards may default to another block length.
        send_cmd(mmio, CMD_SET_BLOCKLEN, 512, 1)?;
    }

    Some((rca, is_sdhc, total_sectors))
}

// ── Block I/O ───────────────────────────────────────────────────────────────

/// Recover the command and data lines after an error or an unanswered command.
fn reset_lines(mmio: u64) {
    unsafe {
        wr8(mmio, SDHCI_SOFTWARE_RESET, RESET_CMD | RESET_DAT);
        for _ in 0..100_000 {
            if rd8(mmio, SDHCI_SOFTWARE_RESET) & (RESET_CMD | RESET_DAT) == 0 {
                break;
            }
            core::hint::spin_loop();
        }
        wr32(mmio, SDHCI_INT_STATUS, !INT_CARD_REMOVE);
    }
}

/// Wait for one status bit and acknowledge it. False on error or timeout.
fn wait_status(mmio: u64, bit: u32) -> bool {
    // Cards may stay busy for 250 ms after a write.
    for _ in 0..5_000_000 {
        let status = unsafe { rd32(mmio, SDHCI_INT_STATUS) };
        if status & (INT_ERROR | INT_CARD_REMOVE) != 0 {
            return false;
        }
        if status & bit != 0 {
            unsafe { wr32(mmio, SDHCI_INT_STATUS, bit) };
            return true;
        }
        core::hint::spin_loop();
    }
    false
}

/// Start a transfer of `blocks` sectors at a card address.
fn start_transfer(mmio: u64, addr: u32, blocks: u16, read: bool, dma: Option<u32>) -> bool {
    if !wait_cmd_ready(mmio) || !wait_dat_ready(mmio) {
        return false;
    }
    let mut mode = if read { TM_READ } else { 0 };
    if blocks > 1 {
        mode |= TM_MULTI_BLOCK | TM_BLOCK_COUNT_EN | TM_AUTO_CMD12;
    }
    let mut block_size = 512;
    if let Some(phys) = dma {
        mode |= TM_DMA;
        // One interrupt boundary covers 512 KiB, more than any transfer here.
        block_size |= 7 << 12;
        unsafe { wr32(mmio, SDHCI_DMA_ADDRESS, phys) };
    }
    unsafe {
        wr16(mmio, SDHCI_BLOCK_SIZE, block_size);
        wr16(mmio, SDHCI_BLOCK_SIZE + 2, blocks);
        wr16(mmio, SDHCI_TRANSFER_MODE, mode);
    }
    let cmd = match (read, blocks > 1) {
        (true, false) => CMD_READ_SINGLE,
        (true, true) => CMD_READ_MULTIPLE,
        (false, false) => CMD_WRITE_SINGLE,
        (false, true) => CMD_WRITE_MULTIPLE,
    };
    // R1 with the data-present bit: without it no data phase follows.
    send_cmd(mmio, cmd | CMD_HAS_DATA, addr, 1).is_some()
}

/// Read whole sectors through the buffer port.
fn read_pio(mmio: u64, addr: u32, buf: &mut [u8]) -> bool {
    let blocks = (buf.len() / 512) as u16;
    let ok = start_transfer(mmio, addr, blocks, true, None)
        && buf.chunks_exact_mut(512).all(|sector| {
            if !wait_status(mmio, INT_BUFFER_READ_READY) {
                return false;
            }
            for word in sector.chunks_exact_mut(4) {
                word.copy_from_slice(&unsafe { rd32(mmio, SDHCI_BUFFER_DATA) }.to_le_bytes());
            }
            true
        })
        && wait_status(mmio, INT_TRANSFER_COMPLETE);
    if !ok {
        reset_lines(mmio);
    }
    ok
}

/// Write whole sectors through the buffer port.
fn write_pio(mmio: u64, addr: u32, buf: &[u8]) -> bool {
    let blocks = (buf.len() / 512) as u16;
    let ok = start_transfer(mmio, addr, blocks, false, None)
        && buf.chunks_exact(512).all(|sector| {
            if !wait_status(mmio, INT_BUFFER_WRITE_READY) {
                return false;
            }
            for word in sector.chunks_exact(4) {
                let word = u32::from_le_bytes([word[0], word[1], word[2], word[3]]);
                unsafe { wr32(mmio, SDHCI_BUFFER_DATA, word) };
            }
            true
        })
        && wait_status(mmio, INT_TRANSFER_COMPLETE);
    if !ok {
        reset_lines(mmio);
    }
    ok
}

/// Move whole sectors between the card and the DMA buffer.
fn transfer_dma(mmio: u64, addr: u32, blocks: u16, read: bool, phys: u32) -> bool {
    core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
    let ok = start_transfer(mmio, addr, blocks, read, Some(phys))
        && wait_status(mmio, INT_TRANSFER_COMPLETE);
    core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
    if !ok {
        reset_lines(mmio);
    }
    ok
}

/// Allocate the DMA buffer, aligned so that no transfer meets a boundary.
fn alloc_bounce() -> Option<u32> {
    let phys = crate::memory::physical::alloc_contiguous(BOUNCE_PAGES * 2)?.as_u64();
    let size = (BOUNCE_PAGES * 4096) as u64;
    let phys = (phys + size - 1) & !(size - 1);
    if phys + size > 1 << 32 {
        return None;
    }
    for page in (phys..phys + size).step_by(4096) {
        virtual_mem::map_page(VirtAddr::new(page), PhysAddr::new(page), 0x03);
    }
    Some(phys as u32)
}

/// Card address of a sector: blocks on SDHC/SDXC, bytes on SDSC.
fn card_address(sd: &SdhciController, lba: u64) -> Option<u32> {
    u32::try_from(if sd.card_sdhc { lba } else { lba * 512 }).ok()
}

// ── Public I/O functions (for blockdev override) ────────────────────────────

/// The lock is held during a transfer, so keep one command short.
const MAX_BLOCKS: usize = 128;
const BOUNCE_PAGES: usize = MAX_BLOCKS * 512 / 4096;

fn sdhci_read(disk_id: u8, lba: u32, count: u32, buf: &mut [u8]) -> bool {
    let guard = SDHCI_STATE.lock();
    let sd = match guard.as_ref() {
        Some(s) => s,
        None => return false,
    };
    if disk_id != sd.disk_id || !sd.card_inserted {
        return false;
    }

    let Some(buf) = buf.get_mut(..count as usize * 512) else {
        return false;
    };
    let mut lba = lba as u64;
    for part in buf.chunks_mut(MAX_BLOCKS * 512) {
        let Some(addr) = card_address(sd, lba) else {
            return false;
        };
        let ok = match sd.bounce {
            Some(phys) => {
                let blocks = (part.len() / 512) as u16;
                let ok = transfer_dma(sd.mmio, addr, blocks, true, phys);
                if ok {
                    unsafe {
                        core::ptr::copy_nonoverlapping(
                            crate::memory::physmap::ptr::<u8>(phys as u64),
                            part.as_mut_ptr(),
                            part.len(),
                        );
                    }
                }
                ok
            }
            None => read_pio(sd.mmio, addr, part),
        };
        if !ok {
            return false;
        }
        lba += (part.len() / 512) as u64;
    }
    true
}

fn sdhci_write(disk_id: u8, lba: u32, count: u32, buf: &[u8]) -> bool {
    let guard = SDHCI_STATE.lock();
    let sd = match guard.as_ref() {
        Some(s) => s,
        None => return false,
    };
    if disk_id != sd.disk_id || !sd.card_inserted {
        return false;
    }

    let Some(buf) = buf.get(..count as usize * 512) else {
        return false;
    };
    let mut lba = lba as u64;
    for part in buf.chunks(MAX_BLOCKS * 512) {
        let Some(addr) = card_address(sd, lba) else {
            return false;
        };
        let ok = match sd.bounce {
            Some(phys) => {
                unsafe {
                    core::ptr::copy_nonoverlapping(
                        part.as_ptr(),
                        crate::memory::physmap::ptr::<u8>(phys as u64),
                        part.len(),
                    );
                }
                transfer_dma(sd.mmio, addr, (part.len() / 512) as u16, false, phys)
            }
            None => write_pio(sd.mmio, addr, part),
        };
        if !ok {
            return false;
        }
        lba += (part.len() / 512) as u64;
    }
    true
}

// ── Initialization ──────────────────────────────────────────────────────────

/// Put the controller into its first state, without power for a card.
fn set_up(mmio: u64) {
    unsafe {
        wr8(mmio, SDHCI_SOFTWARE_RESET, RESET_ALL);
        for _ in 0..100_000 {
            if rd8(mmio, SDHCI_SOFTWARE_RESET) == 0 {
                break;
            }
            core::hint::spin_loop();
        }
        wr8(mmio, SDHCI_TIMEOUT_CONTROL, 0x0E); // the longest one
        wr32(mmio, SDHCI_INT_ENABLE, 0x00FF_00FF); // all normal and error states
        wr32(mmio, SDHCI_SIGNAL_ENABLE, 0); // asked for, no interrupts
    }
}

pub fn init_and_register(pci: &PciDevice) -> bool {
    let bar0 = (pci.bars[0] & !0xF) as u64;
    if bar0 == 0 {
        return false;
    }

    let cmd = crate::drivers::pci::pci_config_read32(pci.bus, pci.device, pci.function, 0x04);
    crate::drivers::pci::pci_config_write32(pci.bus, pci.device, pci.function, 0x04, cmd | 0x07);

    let mmio = match virtual_mem::map_mmio(PhysAddr::new(bar0), 1) {
        Some(v) => v.as_u64(),
        None => return false,
    };

    let irq = pci.interrupt_line;
    let version = unsafe { rd16(mmio, SDHCI_HOST_VERSION) };
    let caps = unsafe { rd32(mmio, SDHCI_CAPABILITIES) };

    crate::serial_println!("  SDHCI: version={:#06x} caps={:#010x}", version, caps);

    set_up(mmio);
    let field = (caps >> 8) & if version & 0xFF >= 2 { 0xFF } else { 0x3F };
    let base_mhz = if field == 0 { 50 } else { field };
    let mut sd = SdhciController {
        mmio,
        irq,
        card_rca: 0,
        card_inserted: false,
        card_sdhc: false,
        total_sectors: 0,
        base_mhz,
        locked: false,
        disk_id: DISK,
        // Capability bit 22: single-buffer DMA.
        bounce: if caps & (1 << 22) != 0 { alloc_bounce() } else { None },
    };
    let ready = inserted(mmio) && start_card(&mut sd);
    *SDHCI_STATE.lock() = Some(sd);
    PRESENT.store(true, Ordering::Release);
    if ready {
        publish();
    } else {
        crate::serial_println!("[OK] SDHCI controller ready (no card)");
    }
    true
}

fn inserted(mmio: u64) -> bool {
    let wanted = STATE_CARD_INSERTED | STATE_CARD_STABLE;
    unsafe { rd32(mmio, SDHCI_PRESENT_STATE) & wanted == wanted }
}

/// Power up a card and make it ready. The controller cuts the power itself
/// when a card is pulled out.
fn start_card(sd: &mut SdhciController) -> bool {
    let mmio = sd.mmio;
    unsafe {
        wr32(mmio, SDHCI_INT_STATUS, 0xFFFF_FFFF);
        wr8(mmio, SDHCI_POWER_CONTROL, 0x0F); // SD Bus Power + 3.3V
    }
    reset_lines(mmio);
    // Identification runs at 400 kHz or less.
    set_clock(mmio, sd.base_mhz, 400);
    // The card needs 74 clock cycles after power-up.
    crate::arch::hal::delay_ms(2);
    let Some((rca, is_sdhc, sectors)) = init_card(mmio) else {
        crate::serial_println!("  SDHCI: card initialization failed");
        return false;
    };
    set_clock(mmio, sd.base_mhz, 25_000);
    sd.card_rca = rca;
    sd.card_sdhc = is_sdhc;
    sd.total_sectors = sectors;
    sd.locked = unsafe { rd32(mmio, SDHCI_PRESENT_STATE) } & STATE_WRITE_ENABLED == 0;
    sd.card_inserted = true;
    true
}

/// Announce the card that is ready, and mount what is on it. The state must
/// not be locked, looking for partitions reads through it.
fn publish() -> bool {
    use super::blockdev;
    let Some((is_sdhc, sectors, rca)) =
        SDHCI_STATE.lock().as_ref().filter(|sd| sd.card_inserted).map(|sd| (sd.card_sdhc, sd.total_sectors, sd.card_rca))
    else {
        return false;
    };
    let mut label = [0u8; 40];
    let name: &[u8] = if is_sdhc { b"SD/SDHC Card" } else { b"SD Card" };
    label[..name.len()].copy_from_slice(name);
    blockdev::mark_removable(DISK);
    super::register_device_io(DISK, sdhci_read, sdhci_write);
    blockdev::register_device(blockdev::BlockDevice {
        transport: blockdev::Transport::Sd,
        id: 0,
        disk_id: DISK,
        partition: None,
        part_type: crate::fs::partition::PartitionType::Empty,
        start_lba: 0,
        size_sectors: sectors,
        label,
    });
    blockdev::scan_and_register_partitions(DISK);
    if !crate::boot::SETUP_MODE.load(Ordering::Relaxed) {
        blockdev::auto_mount_removable(DISK);
    }
    crate::serial_println!(
        "[OK] SDHCI: SD{} card ({} sectors, RCA={:#06x})",
        if is_sdhc { "HC" } else { "SC" },
        sectors,
        rca
    );
    crate::ipc::event_bus::system_emit(crate::ipc::event_bus::EventData::new(
        crate::ipc::event_bus::EVT_DEVICE_ATTACHED,
        DISK as u32,
        0,
        0,
        0,
    ));
    true
}

pub(crate) fn present() -> bool {
    PRESENT.load(Ordering::Acquire)
}

/// Whether another card may take the place of this disk
pub(crate) fn owns(disk: u8) -> bool {
    disk == DISK && present()
}

/// Whether the switch on this card forbids writing
pub(crate) fn read_only(disk: u8) -> bool {
    disk == DISK && present() && SDHCI_STATE.lock().as_ref().is_some_and(|sd| sd.card_inserted && sd.locked)
}

/// Does a file system on the card belong to the running system?
pub(crate) fn mounted() -> bool {
    let ids: alloc::vec::Vec<u32> =
        super::blockdev::list_devices().iter().filter(|d| owns(d.disk_id)).map(|d| d.id as u32).collect();
    crate::fs::vfs::mounted(&ids)
}

/// The reader has no power, or has not been set up again.
static RESTING: AtomicBool = AtomicBool::new(false);
pub(crate) fn rest() {
    if let Some(sd) = SDHCI_STATE.lock().as_mut() {
        RESTING.store(true, Ordering::Release);
        sd.card_inserted = false;
        set_up(sd.mmio);
    }
}
/// The worker then finds the card as if it had just been inserted.
pub(crate) fn wake() {
    if let Some(sd) = SDHCI_STATE.lock().as_ref() {
        set_up(sd.mmio);
        RESTING.store(false, Ordering::Release);
    }
}

/// Notices cards that are inserted and pulled out.
pub(crate) extern "C" fn worker() {
    use super::blockdev;
    use crate::arch::hal;
    let mut published = blockdev::find_device(DISK, None).is_some();
    // Ejected by the user or not usable: leave the card alone until it changes.
    let mut leave = false;
    loop {
        crate::task::scheduler::sleep_until(hal::timer_current_ticks().wrapping_add((hal::timer_frequency_hz() as u32 / 4).max(1)));
        let Some((mmio, usable)) = SDHCI_STATE.lock().as_ref().map(|sd| (sd.mmio, sd.card_inserted)) else { return };
        if RESTING.load(Ordering::Acquire) {
            continue;
        }
        let gone = published && !usable || !inserted(mmio) || unsafe { rd32(mmio, SDHCI_INT_STATUS) } & INT_CARD_REMOVE != 0;
        let ejected = published && blockdev::find_device(DISK, None).is_none();
        if gone || ejected {
            if let Some(sd) = SDHCI_STATE.lock().as_mut() {
                sd.card_inserted = false;
            }
            if published && !ejected && !blockdev::detach(DISK, true) {
                continue;
            }
            published = false;
            leave = !gone;
            // Some controllers report the next card only after this.
            unsafe { wr32(mmio, SDHCI_INT_STATUS, INT_CARD_REMOVE | INT_CARD_INSERT) };
            if !gone || !inserted(mmio) {
                continue;
            }
        }
        if published || leave || blockdev::find_device(DISK, None).is_some() || super::has_io_override(DISK) {
            continue;
        }
        // Contacts bounce while a card slides in.
        crate::task::scheduler::sleep_until(hal::timer_current_ticks().wrapping_add((hal::timer_frequency_hz() as u32 / 10).max(1)));
        if !inserted(mmio) {
            continue;
        }
        let ready = SDHCI_STATE.lock().as_mut().is_some_and(start_card);
        published = ready && publish();
        leave = !published;
    }
}

pub fn probe(pci: &PciDevice) -> Option<Box<dyn crate::drivers::hal::Driver>> {
    if init_and_register(pci) {
        super::create_hal_driver("SDHCI SD Card Reader")
    } else {
        None
    }
}
