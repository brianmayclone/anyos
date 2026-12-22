// SPDX-License-Identifier: MIT
//! Native PCI and removable disk binding. Only the worker publishes media.
//! Never enter the VFS, the block cache or partition discovery with SLOT held.
use super::{Bus, Reader};
use crate::arch::x86::pit;
use crate::drivers::{
    hal, pci,
    storage::{self, blockdev},
};
use crate::memory::{address::PhysAddr, virtual_mem};
use crate::sync::mutex::Mutex;
use alloc::boxed::Box;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

const DISK: u8 = 10; // reserved for SD in the SATA and USB disk allocators
static GENERATION: AtomicU64 = AtomicU64::new(0);
static CLAIMED: AtomicBool = AtomicBool::new(false);
static SLOT: Mutex<Option<Reader<Mmio>>> = Mutex::new(None);
static OWNED: AtomicBool = AtomicBool::new(false);

struct Mmio(u64);

impl Bus for Mmio {
    fn read32(&mut self, offset: u32) -> u32 {
        // Only BAR0 offsets 0x10..0x18 are used, all naturally aligned.
        unsafe { core::ptr::read_volatile((self.0 + offset as u64) as *const u32) }
    }
    fn write32(&mut self, offset: u32, value: u32) {
        unsafe { core::ptr::write_volatile((self.0 + offset as u64) as *mut u32, value) }
    }
    fn delay_us(&mut self, us: u32) {
        if us >= 1000 {
            let ticks = (us as u64 * pit::TICK_HZ as u64).div_ceil(1_000_000) as u32;
            crate::task::scheduler::sleep_until(pit::get_ticks().wrapping_add(ticks + 1));
        } else {
            let start = pit::rdtsc();
            let cycles = (pit::tsc_hz() * us as u64).div_ceil(1_000_000);
            while pit::rdtsc().wrapping_sub(start) < cycles {
                core::hint::spin_loop();
            }
        }
    }
}

pub(crate) fn enabled() -> bool {
    CLAIMED.load(Ordering::Acquire)
}
pub(crate) fn read_only(disk: u8) -> bool {
    disk == DISK && OWNED.load(Ordering::Acquire)
}

/// The reader has no power, or has not been set up again.
static RESTING: AtomicBool = AtomicBool::new(false);
pub(crate) fn rest() {
    if let Some(reader) = SLOT.lock().as_mut() {
        RESTING.store(true, Ordering::Release);
        reader.rest();
    }
}
/// The worker then finds the card as if it had just been inserted.
pub(crate) fn wake() {
    if let Some(reader) = SLOT.lock().as_mut() {
        if let Err(e) = reader.initialize() {
            crate::serial_println!("[rts522a] did not come back: {:?}", e);
        }
        RESTING.store(false, Ordering::Release);
    }
}

fn read(disk: u8, lba: u32, count: u32, buf: &mut [u8]) -> bool {
    if !read_only(disk) || count as usize > buf.len() / 512 {
        return false;
    }
    let mut slot = SLOT.lock();
    let Some(reader) = slot.as_mut() else {
        return false;
    };
    if !read_only(disk)
        || reader
            .current
            .is_none_or(|m| m.generation != GENERATION.load(Ordering::Acquire))
    {
        return false;
    }
    reader
        .read(lba as u64, &mut buf[..count as usize * 512])
        .is_ok()
}
fn write(_: u8, _: u32, _: u32, _: &[u8]) -> bool {
    false
}

pub(crate) fn probe(dev: &pci::PciDevice) -> Option<Box<dyn hal::Driver>> {
    if (dev.vendor_id, dev.device_id) != (0x10ec, 0x522a) || enabled() || pit::tsc_hz() == 0 {
        return None;
    }
    let bar = super::bar0(dev.bars[0], dev.bars[1])?;
    let offset = bar & 4095;
    let mut slot = SLOT.lock();
    if slot.is_some() {
        return None;
    }
    let base = virtual_mem::map_mmio(PhysAddr::new(bar & !4095), 1)?.as_u64() + offset;
    let cmd = pci::pci_config_read16(dev.bus, dev.device, dev.function, 4);
    if cmd == u16::MAX {
        return None;
    }
    // Enable memory decode only. Zeroes in the status half preserve W1C bits.
    let config = |v: u16| pci::pci_config_write32(dev.bus, dev.device, dev.function, 4, v as u32);
    config((cmd | 2) & !4);
    let mut reader = Reader::new(Mmio(base));
    if let Err(e) = reader.initialize() {
        config(cmd);
        crate::serial_println!("[rts522a] initialization failed: {:?}", e);
        return None;
    }
    let driver = storage::create_hal_driver("Realtek RTS522A SD Card Reader")?;
    *slot = Some(reader);
    CLAIMED.store(true, Ordering::Release);
    Some(driver)
}

pub(crate) extern "C" fn worker() {
    let mut published = None;
    let mut suppressed = None;
    let mut last_error = None;
    loop {
        crate::task::scheduler::sleep_until(
            pit::get_ticks().wrapping_add((pit::TICK_HZ / 4).max(1)),
        );
        let result = {
            let mut slot = SLOT.lock();
            let Some(reader) = slot.as_mut() else { return };
            if RESTING.load(Ordering::Acquire) {
                continue;
            }
            reader.poll()
        };
        let media = match result {
            Ok(m) => {
                last_error = None;
                m
            }
            Err(e) => {
                if last_error != Some(e) && e != super::Error::Changed {
                    crate::serial_println!("[rts522a] card inactive: {:?}", e);
                }
                last_error = Some(e);
                None
            }
        };
        if let Some(old) = published {
            if blockdev::find_device(DISK, None).is_none() {
                // A manual eject must not immediately reattach the card.
                suppressed = Some(old);
                published = None;
            } else if media != Some(old) {
                if !blockdev::detach(DISK, true) {
                    continue;
                }
                published = None;
            } else {
                continue;
            }
        }
        let Some(card) = media else { continue };
        if suppressed == Some(card)
            || blockdev::find_device(DISK, None).is_some()
            || storage::has_io_override(DISK)
        {
            continue;
        }
        let mut label = [0; 40];
        let name = b"SD Card (read only)";
        label[..name.len()].copy_from_slice(name);
        GENERATION.store(card.generation, Ordering::Release);
        OWNED.store(true, Ordering::Release);
        blockdev::mark_removable(DISK);
        storage::register_device_io(DISK, read, write);
        blockdev::register_device(blockdev::BlockDevice {
            transport: blockdev::Transport::Sd,
            id: 0,
            disk_id: DISK,
            partition: None,
            part_type: crate::fs::partition::PartitionType::Empty,
            start_lba: 0,
            size_sectors: card.sectors,
            label,
        });
        if blockdev::find_device(DISK, None).is_none() {
            storage::unregister_device_io(DISK);
            suppressed = Some(card);
            continue;
        }
        published = Some(card);
        blockdev::scan_and_register_partitions(DISK);
        crate::serial_println!("[rts522a] read-only SD card, {} sectors", card.sectors);
        if !crate::boot::SETUP_MODE.load(Ordering::Relaxed) {
            blockdev::auto_mount_removable(DISK);
        }
    }
}
