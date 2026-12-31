//! ATA disk driver for the primary IDE controller.
//!
//! Supports 28-bit LBA sector read/write via I/O ports 0x1F0-0x1F7.
//! Detects the primary master drive via IDENTIFY and provides sector-level access.

use crate::arch::x86::port::{inb, inw, outb};
use core::sync::atomic::{AtomicBool, Ordering};
static DIRTY: AtomicBool = AtomicBool::new(false);

// Both devices on an IDE channel share the command registers. The VFS
// deliberately drops its lock around I/O, so serialize whole transactions.
pub(super) static PRIMARY_IO: crate::sync::mutex::Mutex<()> = crate::sync::mutex::Mutex::new(());

#[path = "../../../../drivers/storage/ide/dma.rs"]
pub(crate) mod dma;

// ATA PIO ports (primary controller)
/// ATA data register (16-bit read/write).
const ATA_DATA: u16 = 0x1F0;
const ATA_ERROR: u16 = 0x1F1;
const ATA_SECTOR_COUNT: u16 = 0x1F2;
const ATA_LBA_LO: u16 = 0x1F3;
const ATA_LBA_MID: u16 = 0x1F4;
const ATA_LBA_HI: u16 = 0x1F5;
const ATA_DRIVE_HEAD: u16 = 0x1F6;
const ATA_STATUS: u16 = 0x1F7;
const ATA_COMMAND: u16 = 0x1F7;
/// Device Control Register / Alternate Status (write: control, read: alt status).
/// Bit 1 = nIEN: when set, the device does not assert INTRQ after transfers.
/// This is mandatory for pure PIO-polling drivers — without it, VirtualBox
/// stalls subsequent commands on a single CPU because no IRQ handler clears
/// the pending interrupt line.
const ATA_DEV_CTRL: u16 = 0x3F6;

// Status bits
const STATUS_BSY: u8 = 0x80;
const STATUS_DRDY: u8 = 0x40;
const STATUS_DRQ: u8 = 0x08;
const STATUS_ERR: u8 = 0x01;

// Commands
const CMD_READ_SECTORS: u8 = 0x20;
const CMD_WRITE_SECTORS: u8 = 0x30;
const CMD_WRITE_MULTIPLE: u8 = 0xc5;
const CMD_SET_MULTIPLE: u8 = 0xc6;
static WRITE_BLOCK: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(1);

const CMD_IDENTIFY: u8 = 0xEC;

/// Detected ATA drive information (model, sector count, master/slave).
pub struct AtaDrive {
    pub present: bool,
    pub slave: bool,
    pub sectors: u32,
    pub model: [u8; 40],
}

static mut PRIMARY_DRIVE: AtaDrive = AtaDrive {
    present: false,
    slave: false,
    sectors: 0,
    model: [0; 40],
};

fn wait_bsy() -> bool {
    unsafe {
        for _ in 0..1_000_000u32 {
            let s = inb(ATA_STATUS);
            if s == 0xFF {
                return false; // floating bus — no controller
            }
            if s & STATUS_BSY == 0 {
                return true;
            }
            core::hint::spin_loop();
        }
        false // timeout
    }
}

fn wait_drq() -> bool {
    unsafe {
        for _ in 0..1_000_000u32 {
            let s = inb(ATA_STATUS);
            if s == 0xFF {
                return false; // floating bus
            }
            if s & STATUS_ERR != 0 {
                return false;
            }
            if s & STATUS_DRQ != 0 {
                return true;
            }
            core::hint::spin_loop();
        }
        false // timeout
    }
}

/// 400 ns delay required by ATA spec after writing the Command register.
/// Reading the Alternate Status register 4 times costs ≈ 4×100 ns = 400 ns
/// and does NOT clear the interrupt flag (that is only done by reading 0x1F7).
#[inline]
fn ata_delay_400ns() {
    unsafe {
        inb(ATA_DEV_CTRL);
        inb(ATA_DEV_CTRL);
        inb(ATA_DEV_CTRL);
        inb(ATA_DEV_CTRL);
    }
}

/// Return the total sector count of the primary master drive (0 if not present).
pub fn disk_total_sectors() -> u64 {
    unsafe {
        if PRIMARY_DRIVE.present {
            PRIMARY_DRIVE.sectors as u64
        } else {
            0
        }
    }
}

/// Return the model string of the primary master drive.
pub fn disk_model() -> [u8; 40] {
    unsafe { PRIMARY_DRIVE.model }
}

/// Detect and identify the primary master ATA drive.
pub fn init() {
    // Try to identify the primary master drive
    unsafe {
        // Quick floating-bus check before touching any controller registers.
        // If there's no IDE controller (e.g. VirtualBox in AHCI mode), all
        // I/O ports return 0xFF. Detect this early to avoid sending commands
        // into the void and then hanging in wait_bsy().
        let probe = inb(ATA_STATUS);
        if probe == 0xFF {
            crate::serial_verbose_println!("  ATA: No IDE controller (floating bus)");
            return;
        }

        // Disable IRQ generation for PIO mode (nIEN = 1).
        // Without this, the ATA controller asserts INTRQ after every transfer.
        // On a single CPU with no IRQ 14 handler registered, VirtualBox refuses
        // to assert DRQ for the next command because the previous IRQ is still
        // pending — causing wait_drq() to spin forever on the 2nd+ read.
        outb(ATA_DEV_CTRL, 0x02); // nIEN = 1

        outb(ATA_DRIVE_HEAD, 0xA0); // Select master
        outb(ATA_SECTOR_COUNT, 0);
        outb(ATA_LBA_LO, 0);
        outb(ATA_LBA_MID, 0);
        outb(ATA_LBA_HI, 0);
        outb(ATA_COMMAND, CMD_IDENTIFY);

        // Check if drive exists
        let status = inb(ATA_STATUS);
        if status == 0 || status == 0xFF {
            crate::serial_verbose_println!("  ATA: No primary master drive detected");
            return;
        }

        if !wait_bsy() {
            crate::serial_verbose_println!("  ATA: IDENTIFY timed out (BSY stuck)");
            return;
        }

        // Check for non-ATA drives
        if inb(ATA_LBA_MID) != 0 || inb(ATA_LBA_HI) != 0 {
            crate::serial_verbose_println!("  ATA: Non-ATA device on primary master");
            return;
        }

        if !wait_drq() {
            crate::serial_verbose_println!("  ATA: IDENTIFY failed (no DRQ)");
            return;
        }

        // Read 256 words of identify data
        let mut identify = [0u16; 256];
        for word in identify.iter_mut() {
            *word = inw(ATA_DATA);
        }

        dma::identify(&identify);

        // Parse model string (words 27-46, swapped byte order)
        let mut model = [0u8; 40];
        for i in 0..20 {
            model[i * 2] = (identify[27 + i] >> 8) as u8;
            model[i * 2 + 1] = identify[27 + i] as u8;
        }

        // Get sector count (LBA28: word 60-61)
        let sectors = (identify[61] as u32) << 16 | identify[60] as u32;

        // ATA IDENTIFY word 47 reports the maximum sectors per DRQ.
        // Never issue WRITE MULTIPLE unless mode selection succeeded.
        let max = identify[47] as u8;
        let mut block = 1;
        if max >= 2 && max.is_power_of_two() && max <= 128 && wait_bsy() {
            let requested = max.min(16);
            outb(ATA_SECTOR_COUNT, requested);
            outb(ATA_COMMAND, CMD_SET_MULTIPLE);
            ata_delay_400ns();
            if wait_bsy() && inb(ATA_STATUS) & (STATUS_ERR | STATUS_DRQ | 0x20) == 0 {
                block = requested;
            }
        }
        WRITE_BLOCK.store(block, core::sync::atomic::Ordering::Release);
        crate::serial_println!("  ATA: {} sector(s) per write phase", block);

        PRIMARY_DRIVE = AtaDrive {
            present: true,
            slave: false,
            sectors,
            model,
        };

        let model_str = core::str::from_utf8(&model).unwrap_or("???").trim();
        crate::serial_verbose_println!(
            "[OK] ATA drive: '{}', {} sectors ({} MiB)",
            model_str,
            sectors,
            sectors / 2048
        );
    }
}

/// Read LBA28 sectors using bus-master DMA or the PIO fallback.
pub fn read_sectors(lba: u32, count: u8, buf: &mut [u8]) -> bool {
    if count == 0 || lba as u64 + count as u64 > disk_total_sectors().min(1 << 28) {
        return false;
    }
    let _channel = PRIMARY_IO.lock();
    if buf.len() < (count as usize) * 512 {
        return false;
    }

    if let Some(ok) = dma::transfer(lba, count, dma::Buffer::Read(buf)) {
        return ok;
    }
    unsafe {
        if !wait_bsy() {
            return false;
        }

        outb(ATA_DRIVE_HEAD, 0xE0 | ((lba >> 24) & 0x0F) as u8); // LBA mode, master
        outb(ATA_SECTOR_COUNT, count);
        outb(ATA_LBA_LO, (lba & 0xFF) as u8);
        outb(ATA_LBA_MID, ((lba >> 8) & 0xFF) as u8);
        outb(ATA_LBA_HI, ((lba >> 16) & 0xFF) as u8);
        outb(ATA_COMMAND, CMD_READ_SECTORS);

        // ATA spec: wait ≥ 400 ns after writing the Command register
        // before polling the Status register for the first time.
        ata_delay_400ns();

        for sector in 0..count as usize {
            if !wait_bsy() {
                return false;
            }
            if !wait_drq() {
                return false;
            }

            if inb(ATA_STATUS) & STATUS_ERR != 0 {
                return false;
            }

            let offset = sector * 512;
            // One PIO transfer per DRQ, including on virtual controllers.
            core::arch::asm!(
                "rep insw",
                in("dx") ATA_DATA,
                inout("rdi") buf.as_mut_ptr().add(offset) => _,
                inout("rcx") 256usize => _,
                options(nostack, preserves_flags)
            );

            // Reading the Status register (0x1F7) after the data clears the
            // interrupt condition inside the device, allowing it to assert DRQ
            // for the next sector even with nIEN=1.
            let _ = inb(ATA_STATUS);
        }
    }

    true
}

/// Write LBA28 sectors using bus-master DMA or the PIO fallback.
pub fn write_sectors(lba: u32, count: u8, buf: &[u8]) -> bool {
    if count == 0 || lba as u64 + count as u64 > disk_total_sectors().min(1 << 28) {
        return false;
    }
    let _channel = PRIMARY_IO.lock();
    if buf.len() < (count as usize) * 512 {
        return false;
    }

    // Mark before issuing the command. Even a failed command may have
    // partially updated the drive cache. PRIMARY_IO orders this with sync.
    DIRTY.store(true, Ordering::Release);
    if let Some(ok) = dma::transfer(lba, count, dma::Buffer::Write(buf)) {
        return ok;
    }
    unsafe {
        if !wait_bsy() {
            return false;
        }

        outb(ATA_DRIVE_HEAD, 0xE0 | ((lba >> 24) & 0x0F) as u8);
        outb(ATA_SECTOR_COUNT, count);
        outb(ATA_LBA_LO, (lba & 0xFF) as u8);
        outb(ATA_LBA_MID, ((lba >> 8) & 0xFF) as u8);
        outb(ATA_LBA_HI, ((lba >> 16) & 0xFF) as u8);
        let block = WRITE_BLOCK.load(core::sync::atomic::Ordering::Acquire) as usize;
        outb(
            ATA_COMMAND,
            if block > 1 {
                CMD_WRITE_MULTIPLE
            } else {
                CMD_WRITE_SECTORS
            },
        );

        ata_delay_400ns();

        for sector in (0..count as usize).step_by(block) {
            if !wait_bsy() {
                return false;
            }
            if !wait_drq() {
                return false;
            }

            let offset = sector * 512;
            core::arch::asm!(
                "rep outsw",
                in("dx") ATA_DATA,
                inout("rsi") buf.as_ptr().add(offset) => _,
                inout("rcx") 256 * block.min(count as usize - sector) => _,
                options(nostack, preserves_flags, readonly)
            );

            let _ = inb(ATA_STATUS);
        }

        // Complete the command before another caller can use the task file.
        if !wait_bsy() || inb(ATA_STATUS) & STATUS_ERR != 0 {
            return false;
        }
    }
    true
}

/// Persist writes at the same explicit barriers as the AHCI backend.
/// Avoid a synchronous cache drain for every 255-sector subrequest.
pub(super) fn flush() -> bool {
    let _channel = PRIMARY_IO.lock();
    if !DIRTY.load(Ordering::Acquire) {
        return true;
    }
    unsafe {
        if !wait_bsy() {
            return false;
        }
        outb(ATA_DRIVE_HEAD, 0xe0);
        ata_delay_400ns();
        outb(ATA_COMMAND, 0xe7);
        ata_delay_400ns();
        if !wait_bsy() || inb(ATA_STATUS) & (STATUS_ERR | STATUS_DRQ | 0x20) != 0 {
            return false;
        }
    }
    DIRTY.store(false, Ordering::Release);
    super::answered(true)
}
