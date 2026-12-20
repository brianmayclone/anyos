//! PCI bus-master IDE, compatibility channels only. The caller
//! serializes the full command, including use of the shared DMA buffer.
use super::{
    ata_delay_400ns, wait_bsy, ATA_COMMAND, ATA_DRIVE_HEAD, ATA_LBA_HI, ATA_LBA_LO, ATA_LBA_MID,
    ATA_SECTOR_COUNT, ATA_STATUS, STATUS_BSY, STATUS_DRQ, STATUS_ERR,
};
use crate::arch::x86::port::{inb, outb, outl};
use crate::drivers::pci;
use crate::memory::{address::PhysAddr, physical, physmap};
use core::sync::atomic::{fence, AtomicBool, AtomicU32, Ordering};

static READY: AtomicBool = AtomicBool::new(false);
static BASE: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static MEMORY: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];

pub(crate) fn active_mode(words: &[u16; 256]) -> bool {
    // Leave mode/timing negotiation to firmware. Only use an active DMA mode.
    let active = words[63] & 0x0700 != 0 || (words[53] & 4 != 0 && words[88] & 0x7f00 != 0);
    words[49] & 0x100 != 0 && active
}
pub(super) fn identify(words: &[u16; 256]) {
    READY.store(active_mode(words), Ordering::Release);
}

pub(crate) fn init(devices: &[pci::PciDevice]) {
    let cd = crate::drivers::storage::atapi::dma_channel();
    for index in 0..2 {
        if cd == Some(index) || (index == 0 && READY.load(Ordering::Acquire)) {
            init_channel(devices, index);
        }
    }
}

fn init_channel(devices: &[pci::PciDevice], index: usize) {
    let mask = if index == 0 { 0x81 } else { 0x84 };
    let mut candidates = devices
        .iter()
        .filter(|d| d.class_code == 1 && d.subclass == 1 && d.prog_if & mask == 0x80);
    let Some(dev) = candidates.next() else { return };
    let bar = dev.bars[4];
    if candidates.next().is_some()
        || bar & 0xf != 1
        || !(0x100..0x10000).contains(&bar)
        || pci::pci_config_read16(dev.bus, dev.device, dev.function, 4) & 1 == 0
    {
        return;
    }
    let base = (bar & !15) as u16 + 8 * index as u16;
    if unsafe { inb(base) & 1 != 0 || inb(base + 2) & 1 != 0 } {
        return;
    }
    // PRD table in page zero. The following 16 pages can span at most
    // two 64 KiB windows, each described by its own PRD.
    let Some(memory) = physical::alloc_contiguous(17) else {
        return;
    };
    let addr = memory.as_u64();
    if addr + 17 * 4096 > 1 << 32 || addr == 0 {
        for i in 0..17 {
            physical::free_frame(PhysAddr::new(addr + i * 4096));
        }
        return;
    }
    pci::enable_bus_master(dev);
    MEMORY[index].store(addr as u32, Ordering::Relaxed);
    BASE[index].store(base as u32, Ordering::Release);
    crate::serial_println!("  IDE: bus-master DMA enabled on channel {}", index);
}

#[path = "prd.rs"]
mod prd;

pub(super) enum Buffer<'a> {
    Read(&'a mut [u8]),
    Write(&'a [u8]),
}

/// None means no DMA command was issued. Never retry a partially
/// completed write through PIO or release the DMA pages on timeout.
pub(super) fn transfer(lba: u32, count: u8, buf: Buffer<'_>) -> Option<bool> {
    channel_transfer(lba, count, buf, None)
}

/// Called under the ATAPI channel lock. Only READ(10) is eligible, and its
/// entire payload must fit in one PRD table and one SCSI command.
pub(crate) fn packet_read(
    index: usize,
    buf: &mut [u8],
    issue: impl FnOnce() -> bool,
) -> Option<bool> {
    if index > 1 || buf.is_empty() || buf.len() > 65536 || buf.len() % 2048 != 0 {
        return None;
    }
    let mut issue = Some(issue);
    let mut send = || issue.take().is_some_and(|f| f());
    channel_transfer(
        0,
        (buf.len() / 512) as u8,
        Buffer::Read(buf),
        Some((index, &mut send)),
    )
}

fn channel_transfer(
    mut lba: u32,
    mut count: u8,
    mut buf: Buffer<'_>,
    mut packet: Option<(usize, &mut dyn FnMut() -> bool)>,
) -> Option<bool> {
    let index = packet.as_ref().map(|p| p.0).unwrap_or(0);
    if packet.is_none() && !READY.load(Ordering::Acquire) {
        return None;
    }
    let base = BASE[index].load(Ordering::Acquire) as u16;
    if base == 0 {
        return None;
    }
    let addr = MEMORY[index].load(Ordering::Relaxed);
    let table = physmap::phys_to_virt_or_identity(PhysAddr::new(addr as u64)) as *mut u32;
    let bounce = unsafe { table.cast::<u8>().add(4096) };
    let read = matches!(buf, Buffer::Read(_));
    let direction = if read { 8 } else { 0 };
    let mut offset = 0;
    while count > 0 {
        let n = count.min(128);
        let bytes = n as usize * 512;
        if packet.is_none() && !wait_bsy() {
            return Some(false);
        }
        unsafe {
            for (i, word) in prd::regions(addr + 4096, bytes).into_iter().enumerate() {
                table.add(i).write_volatile(word);
            }
            if let Buffer::Write(src) = &buf {
                core::ptr::copy_nonoverlapping(src[offset..offset + bytes].as_ptr(), bounce, bytes);
            }
            outb(base, direction);
            outl(base + 4, addr);
            outb(base + 2, (inb(base + 2) & 0x60) | 6);
            fence(Ordering::Release);
            if let Some((_, issue)) = packet.as_mut() {
                if !issue() {
                    return Some(false);
                }
            } else {
                outb(ATA_DRIVE_HEAD, 0xe0 | ((lba >> 24) as u8 & 15));
                ata_delay_400ns();
                outb(ATA_SECTOR_COUNT, n);
                outb(ATA_LBA_LO, lba as u8);
                outb(ATA_LBA_MID, (lba >> 8) as u8);
                outb(ATA_LBA_HI, (lba >> 16) as u8);
                outb(ATA_COMMAND, if read { 0xc8 } else { 0xca });
            }
            outb(base, direction | 1);
            let mut done = false;
            for _ in 0..1_000_000 {
                let status = inb(base + 2);
                if status & 2 != 0 {
                    break;
                }
                if status & 1 == 0 {
                    let drive = inb(if index == 0 { ATA_STATUS } else { 0x177 });
                    if drive & STATUS_BSY == 0 {
                        done = drive & (STATUS_ERR | STATUS_DRQ | 0x20) == 0;
                        break;
                    }
                }
                core::hint::spin_loop();
            }
            outb(base, direction);
            let status = inb(base + 2);
            outb(base + 2, (status & 0x60) | 6);
            fence(Ordering::Acquire);
            if !done || status & 3 != 0 {
                BASE[index].store(0, Ordering::Release);
                crate::serial_println!("  IDE: DMA failed at LBA {}, status {:#x}", lba, status);
                return Some(false);
            }
            if let Buffer::Read(dst) = &mut buf {
                core::ptr::copy_nonoverlapping(
                    bounce,
                    dst[offset..offset + bytes].as_mut_ptr(),
                    bytes,
                );
            }
        }
        offset += bytes;
        count -= n;
        lba += n as u32;
    }
    Some(true)
}
