//! USB Mass Storage class driver (Bulk-Only and USB Attached SCSI).
//!
//! Supports SCSI transparent command set (subclass 0x06) and ATAPI
//! (subclass 0x02, for CD/DVD-ROM) with bulk-only transport (protocol 0x50).
//!
//! Implements: INQUIRY, TEST_UNIT_READY, READ_CAPACITY, READ_10, WRITE_10,
//! REQUEST_SENSE, START_STOP_UNIT (eject).

use super::{uas, ControllerType, UsbDevice, UsbInterface, UsbSpeed};
#[cfg(target_arch = "aarch64")]
use crate::drivers::storage::sense::{self, Sense};
#[cfg(target_arch = "x86_64")]
use crate::drivers::storage::optical::{sense::{self, Sense}, Answer, Drive};
use crate::memory::{address::PhysAddr, physical, physmap};

/// Controllers consume physical addresses. Kernel threads can be running
/// under a userspace page table without a low-memory identity map.
fn dma_ptr(phys: u64) -> *mut u8 {
    physmap::phys_to_virt_or_identity(PhysAddr::new(phys))
}
use crate::sync::{mutex::Mutex, spinlock::Spinlock};
use alloc::vec::Vec;

/// USB mass storage Command Block Wrapper (31 bytes).
#[repr(C, packed)]
#[derive(Clone, Copy)]
struct Cbw {
    signature: u32, // 0x43425355
    tag: u32,       // matches CSW
    data_transfer_length: u32,
    flags: u8, // bit7: 0=OUT, 1=IN
    lun: u8,
    cb_length: u8, // 1-16
    cb: [u8; 16],  // SCSI command block
}

/// USB mass storage Command Status Wrapper (13 bytes).
#[repr(C, packed)]
#[derive(Clone, Copy)]
struct Csw {
    signature: u32, // 0x53425355
    tag: u32,
    data_residue: u32,
    status: u8, // 0=Passed, 1=Failed, 2=Phase Error
}

const CBW_SIGNATURE: u32 = 0x43425355;
const CSW_SIGNATURE: u32 = 0x53425355;
const CBW_FLAG_IN: u8 = 0x80;
const CBW_FLAG_OUT: u8 = 0x00;

// SCSI commands
const SCSI_TEST_UNIT_READY: u8 = 0x00;
const SCSI_REQUEST_SENSE: u8 = 0x03;
const SCSI_INQUIRY: u8 = 0x12;
const SCSI_START_STOP_UNIT: u8 = 0x1B;
const SCSI_READ_CAPACITY: u8 = 0x25;
const SCSI_READ_10: u8 = 0x28;
const SCSI_WRITE_10: u8 = 0x2A;

/// SCSI device type from INQUIRY byte 0 (bits 4:0).
const SCSI_DEVTYPE_CDROM: u8 = 0x05;

/// Bounce buffer size: 64 KiB (128 sectors).
const BOUNCE_PAGES: usize = 16;
const BOUNCE_SIZE: usize = BOUNCE_PAGES * 4096;

// ── Device State ─────────────────────────────────

/// Per-device state for a USB mass storage device.
struct UsbStorageDevice {
    uas: Option<uas::Pipes>,
    uas_pending: bool,
    usb_addr: u8,
    controller: ControllerType,
    speed: UsbSpeed,
    port: u8,
    ep_in: u8,
    ep_out: u8,
    max_packet_in: u16,
    max_packet_out: u16,
    toggle_in: u8,
    toggle_out: u8,
    tag: u32,
    block_count: u32,
    block_size: u32,
    /// Command and status page shared by BOT and UAS, at offsets 0 and 64.
    cbw_csw_phys: u64,
    /// 64 KiB bounce buffer for sector data (16 contiguous pages).
    bounce_phys: u64,
    /// Assigned disk_id in the block device registry.
    disk_id: u8,
    /// True for CD-ROM/DVD-ROM devices (read-only, 2048-byte sectors).
    is_cdrom: bool,
    /// SCSI device type from INQUIRY byte 0 (0x00=disk, 0x05=CDROM).
    device_type: u8,
    /// CDROM index for /dev/cdrom{N} (only valid if is_cdrom).
    cdrom_index: u64,
}

// Own the command page and the complete 64 KiB staging area together.
// Probe can return early after INQUIRY, READ CAPACITY or slot allocation.
impl Drop for UsbStorageDevice {
    fn drop(&mut self) {
        physical::free_frame(PhysAddr::new(self.cbw_csw_phys));
        for page in 0..BOUNCE_PAGES {
            physical::free_frame(PhysAddr::new(self.bounce_phys + (page * 4096) as u64));
        }
    }
}

impl UsbStorageDevice {
    fn next_tag(&mut self) -> u32 {
        let t = self.tag;
        self.tag = self.tag.wrapping_add(1);
        t
    }
}

/// Global registry of USB storage devices.
// A thread that waits for a slow drive sleeps. Interrupts stay on.
static USB_STORAGE_DEVICES: Mutex<Vec<UsbStorageDevice>> = Mutex::new(Vec::new());

/// A drive may need long for one request, for example when its flash is full
/// or a disk starts up. Other systems wait just as long.
const TRANSFER_LIMIT_MS: u64 = 30_000;

#[allow(clippy::too_many_arguments)]
fn bulk(
    addr: u8, controller: ControllerType, speed: UsbSpeed, endpoint: u8, max_packet: u16,
    toggle: &mut u8, phys: u64, len: usize,
) -> Result<usize, &'static str> {
    if controller == ControllerType::Xhci && len <= 65536 {
        return super::xhci::patient_transfer(addr, endpoint, phys, len, TRANSFER_LIMIT_MS);
    }
    super::bulk_transfer(addr, controller, speed, endpoint, max_packet, toggle, phys, len)
}

/// Keep USB identifiers separate from the primary disk, AHCI controllers
/// and SD. Rotate across slots so an unplugged volume is not immediately
/// confused with a newly inserted one.
static NEXT_USB_DISK_ID: Spinlock<u8> = Spinlock::new(12);
static NEXT_USB_CDROM_INDEX: Spinlock<u64> = Spinlock::new(1);

fn alloc_disk_id() -> Option<u8> {
    let mut next = NEXT_USB_DISK_ID.lock();
    for _ in 12..26 {
        let id = *next;
        *next = if id == 25 { 12 } else { id + 1 };
        if crate::drivers::storage::blockdev::find_device(id, None).is_none()
            && !USB_STORAGE_DEVICES.lock().iter().any(|d| d.disk_id == id)
        {
            return Some(id);
        }
    }
    None
}

pub fn flush(disk_id: u8) -> Option<bool> {
    let mut devices = USB_STORAGE_DEVICES.lock();
    let dev = devices.iter_mut().find(|d| d.disk_id == disk_id)?;
    if dev.is_cdrom {
        return Some(true);
    }
    let tag = dev.next_tag();
    let mut cb = [0; 16];
    cb[0] = 0x35; // SYNCHRONIZE CACHE (10)
    let command = Cbw {
        signature: CBW_SIGNATURE,
        tag,
        data_transfer_length: 0,
        flags: CBW_FLAG_OUT,
        lun: 0,
        cb_length: 10,
        cb,
    };
    #[cfg(target_arch = "aarch64")]
    return Some(matches!(send_command(dev, &command)
        .and_then(|_| finish_command(dev, tag)), Ok(0)));
    #[cfg(target_arch = "x86_64")]
    Some(
        send_command(dev, &command)
            .and_then(|_| finish_command(dev, tag))
            .is_ok(),
    )
}

fn alloc_cdrom_index() -> u64 {
    let mut idx = NEXT_USB_CDROM_INDEX.lock();
    let i = *idx;
    *idx = idx.wrapping_add(1);
    i
}

// ── SCSI transport     ───────────────────────────

fn uas_reply(dev: &UsbStorageDevice, endpoint: u8) -> Result<uas::Reply, &'static str> {
    let phys = dev.cbw_csw_phys + 64;
    let n = bulk(
        dev.usb_addr,
        dev.controller,
        dev.speed,
        endpoint,
        dev.max_packet_in,
        &mut 0,
        phys,
        512,
    )?;
    if n > 512 {
        return Err("UAS oversized status");
    }
    let bytes = unsafe { core::slice::from_raw_parts(dma_ptr(phys), n) };
    uas::reply(bytes).ok_or("UAS invalid IU or tag")
}

fn send_command(dev: &mut UsbStorageDevice, cbw: &Cbw) -> Result<(), &'static str> {
    if let Some(pipes) = dev.uas {
        // USB_STORAGE_DEVICES serializes I/O. Only reuse tag 1 after
        // consuming the matching completion. A failed transfer remains
        // quarantined until unplug instead of retrying an ambiguous write.
        if dev.uas_pending {
            return Err("UAS previous command incomplete");
        }
        dev.uas_pending = true;
        let command = uas::command(cbw.cb);
        unsafe {
            core::ptr::copy_nonoverlapping(
                command.as_ptr(),
                dma_ptr(dev.cbw_csw_phys),
                command.len(),
            );
        }
        let sent = bulk(
            dev.usb_addr,
            dev.controller,
            dev.speed,
            pipes.command,
            dev.max_packet_out,
            &mut 0,
            dev.cbw_csw_phys,
            command.len(),
        )?;
        if sent != command.len() {
            return Err("UAS short command");
        }
        if dev.speed == UsbSpeed::High && cbw.data_transfer_length != 0 {
            let expected = if cbw.flags == CBW_FLAG_IN {
                uas::Reply::ReadReady
            } else {
                uas::Reply::WriteReady
            };
            match uas_reply(dev, pipes.status)? {
                response if response == expected => (),
                uas::Reply::Complete(_) => {
                    dev.uas_pending = false;
                    return Err("UAS missing data phase");
                }
                _ => return Err("UAS wrong data direction"),
            }
        }
        return Ok(());
    }
    // Copy CBW to DMA buffer at cbw_csw_phys
    unsafe {
        core::ptr::copy_nonoverlapping(
            cbw as *const Cbw as *const u8,
            dma_ptr(dev.cbw_csw_phys),
            31,
        );
    }
    let sent = bulk(
        dev.usb_addr,
        dev.controller,
        dev.speed,
        dev.ep_out,
        dev.max_packet_out,
        &mut dev.toggle_out,
        dev.cbw_csw_phys,
        31,
    )?;
    if sent != 31 {
        return Err("CBW short write");
    }
    Ok(())
}

/// Return the BOT data residue. With UAS the caller checks each actual
/// transfer length and the final SCSI status separately.
fn finish_command(dev: &mut UsbStorageDevice, expected_tag: u32) -> Result<u32, &'static str> {
    if let Some(pipes) = dev.uas {
        match uas_reply(dev, pipes.status)? {
            uas::Reply::Complete(status) => {
                dev.uas_pending = false;
                return if status == 0 {
                    Ok(0)
                } else {
                    Err("UAS SCSI status")
                };
            }
            _ => return Err("UAS missing completion"),
        }
    }
    // CSW at cbw_csw_phys + 64 (avoid overlap with CBW)
    let csw_phys = dev.cbw_csw_phys + 64;
    let read = bulk(
        dev.usb_addr,
        dev.controller,
        dev.speed,
        dev.ep_in,
        dev.max_packet_in,
        &mut dev.toggle_in,
        csw_phys,
        13,
    )?;
    if read != 13 {
        return Err("CSW short read");
    }
    let csw: Csw = unsafe { core::ptr::read_unaligned(dma_ptr(csw_phys).cast::<Csw>()) };
    if csw.signature != CSW_SIGNATURE {
        return Err("CSW bad signature");
    }
    if csw.tag != expected_tag {
        return Err("CSW tag mismatch");
    }
    if csw.status != 0 {
        return Err("CSW command failed");
    }
    Ok(csw.data_residue)
}

// ── SCSI Commands ────────────────────────────────

fn scsi_test_unit_ready(dev: &mut UsbStorageDevice) -> Result<(), &'static str> {
    let tag = dev.next_tag();
    let cbw = Cbw {
        signature: CBW_SIGNATURE,
        tag,
        data_transfer_length: 0,
        flags: CBW_FLAG_OUT,
        lun: 0,
        cb_length: 6,
        cb: [
            SCSI_TEST_UNIT_READY,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
        ],
    };
    send_command(dev, &cbw)?;
    finish_command(dev, tag)?;
    Ok(())
}

fn scsi_inquiry(dev: &mut UsbStorageDevice) -> Result<[u8; 36], &'static str> {
    let tag = dev.next_tag();
    let cbw = Cbw {
        signature: CBW_SIGNATURE,
        tag,
        data_transfer_length: 36,
        flags: CBW_FLAG_IN,
        lun: 0,
        cb_length: 6,
        cb: [SCSI_INQUIRY, 0, 0, 0, 36, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    };
    send_command(dev, &cbw)?;
    // Data phase: read 36 bytes into bounce buffer
    let received = bulk(
        dev.usb_addr,
        dev.controller,
        dev.speed,
        dev.ep_in,
        dev.max_packet_in,
        &mut dev.toggle_in,
        dev.bounce_phys,
        36,
    )?;
    let status = finish_command(dev, tag)?;
    if received != 36 || status != 0 {
        return Err("incomplete SCSI inquiry response");
    }
    let mut result = [0u8; 36];
    unsafe {
        core::ptr::copy_nonoverlapping(dma_ptr(dev.bounce_phys), result.as_mut_ptr(), 36);
    }

    Ok(result)
}

fn scsi_read_capacity(dev: &mut UsbStorageDevice) -> Result<(u32, u32), &'static str> {
    let tag = dev.next_tag();
    let cbw = Cbw {
        signature: CBW_SIGNATURE,
        tag,
        data_transfer_length: 8,
        flags: CBW_FLAG_IN,
        lun: 0,
        cb_length: 10,
        cb: [
            SCSI_READ_CAPACITY,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
        ],
    };
    send_command(dev, &cbw)?;
    let received = bulk(
        dev.usb_addr,
        dev.controller,
        dev.speed,
        dev.ep_in,
        dev.max_packet_in,
        &mut dev.toggle_in,
        dev.bounce_phys,
        8,
    )?;
    let status = finish_command(dev, tag)?;
    if received != 8 || status != 0 {
        return Err("incomplete SCSI read capacity response");
    }
    let buf: [u8; 8] = unsafe {
        let mut b = [0u8; 8];
        core::ptr::copy_nonoverlapping(dma_ptr(dev.bounce_phys), b.as_mut_ptr(), 8);
        b
    };

    let last_lba = u32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]);
    let block_size = u32::from_be_bytes([buf[4], buf[5], buf[6], buf[7]]);
    if block_size == 0 || block_size as usize > BOUNCE_SIZE {
        return Err("unsupported logical block size");
    }
    Ok((
        last_lba
            .checked_add(1)
            .ok_or("READ CAPACITY(16) required")?,
        block_size,
    ))
}

fn scsi_read_10(dev: &mut UsbStorageDevice, lba: u32, count: u16) -> Result<(), &'static str> {
    let byte_count = count as u32 * dev.block_size;
    let tag = dev.next_tag();
    let mut cb = [0u8; 16];
    cb[0] = SCSI_READ_10;
    cb[2] = (lba >> 24) as u8;
    cb[3] = (lba >> 16) as u8;
    cb[4] = (lba >> 8) as u8;
    cb[5] = lba as u8;
    cb[7] = (count >> 8) as u8;
    cb[8] = count as u8;
    let cbw = Cbw {
        signature: CBW_SIGNATURE,
        tag,
        data_transfer_length: byte_count,
        flags: CBW_FLAG_IN,
        lun: 0,
        cb_length: 10,
        cb,
    };
    send_command(dev, &cbw)?;

    // Data phase: may need multiple bulk transfers
    let mut received = 0usize;
    while received < byte_count as usize {
        let remaining = byte_count as usize - received;
        let packet = dev.max_packet_in as usize;
        let chunk = remaining.min(match dev.controller {
            ControllerType::Xhci => BOUNCE_SIZE,
            ControllerType::Ohci => 4096,
            ControllerType::Ehci => 64 * packet,
            _ => packet,
        });
        let got = bulk(
            dev.usb_addr,
            dev.controller,
            dev.speed,
            dev.ep_in,
            dev.max_packet_in,
            &mut dev.toggle_in,
            dev.bounce_phys + received as u64,
            chunk,
        )?;
        received += got;
        if got < chunk {
            break;
        } // short packet
    }

    if finish_command(dev, tag)? != 0 || received != byte_count as usize {
        return Err("incomplete SCSI data transfer");
    }
    Ok(())
}

fn scsi_write_10(dev: &mut UsbStorageDevice, lba: u32, count: u16) -> Result<(), &'static str> {
    let byte_count = count as u32 * dev.block_size;
    let tag = dev.next_tag();
    let mut cb = [0u8; 16];
    cb[0] = SCSI_WRITE_10;
    cb[2] = (lba >> 24) as u8;
    cb[3] = (lba >> 16) as u8;
    cb[4] = (lba >> 8) as u8;
    cb[5] = lba as u8;
    cb[7] = (count >> 8) as u8;
    cb[8] = count as u8;
    let cbw = Cbw {
        signature: CBW_SIGNATURE,
        tag,
        data_transfer_length: byte_count,
        flags: CBW_FLAG_OUT,
        lun: 0,
        cb_length: 10,
        cb,
    };
    send_command(dev, &cbw)?;

    // Data phase: send data from bounce buffer
    let mut sent = 0usize;
    while sent < byte_count as usize {
        let remaining = byte_count as usize - sent;
        let packet = dev.max_packet_out as usize;
        let chunk = remaining.min(match dev.controller {
            ControllerType::Xhci => BOUNCE_SIZE,
            ControllerType::Ohci => 4096,
            ControllerType::Ehci => 64 * packet,
            _ => packet,
        });
        let wrote = bulk(
            dev.usb_addr,
            dev.controller,
            dev.speed,
            dev.ep_out,
            dev.max_packet_out,
            &mut dev.toggle_out,
            dev.bounce_phys + sent as u64,
            chunk,
        )?;
        sent += wrote;
        if wrote < chunk {
            break;
        }
    }

    if finish_command(dev, tag)? != 0 || sent != byte_count as usize {
        return Err("incomplete SCSI data transfer");
    }
    Ok(())
}

fn scsi_request_sense(dev: &mut UsbStorageDevice) -> Result<[u8; 18], &'static str> {
    let tag = dev.next_tag();
    let cbw = Cbw {
        signature: CBW_SIGNATURE,
        tag,
        data_transfer_length: 18,
        flags: CBW_FLAG_IN,
        lun: 0,
        cb_length: 6,
        cb: [
            SCSI_REQUEST_SENSE,
            0,
            0,
            0,
            18,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
        ],
    };
    send_command(dev, &cbw)?;
    let received = bulk(
        dev.usb_addr,
        dev.controller,
        dev.speed,
        dev.ep_in,
        dev.max_packet_in,
        &mut dev.toggle_in,
        dev.bounce_phys,
        18,
    )?;
    let status = finish_command(dev, tag)?;
    if received != 18 || status != 0 {
        return Err("incomplete SCSI request sense response");
    }
    let mut result = [0u8; 18];
    unsafe {
        core::ptr::copy_nonoverlapping(dma_ptr(dev.bounce_phys), result.as_mut_ptr(), 18);
    }

    Ok(result)
}

/// START STOP UNIT — start/stop the drive motor, or eject media.
/// `start`: 1 = start motor, 0 = stop motor.
/// `loej`: 1 = load/eject (with start=0 → eject, start=1 → load).
fn scsi_start_stop_unit(
    dev: &mut UsbStorageDevice,
    start: bool,
    loej: bool,
) -> Result<(), &'static str> {
    let tag = dev.next_tag();
    let byte4 = (start as u8) | ((loej as u8) << 1);
    let cbw = Cbw {
        signature: CBW_SIGNATURE,
        tag,
        data_transfer_length: 0,
        flags: CBW_FLAG_OUT,
        lun: 0,
        cb_length: 6,
        cb: [
            SCSI_START_STOP_UNIT,
            0,
            0,
            0,
            byte4,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
        ],
    };
    send_command(dev, &cbw)?;
    finish_command(dev, tag)?;
    Ok(())
}

// ── Error Recovery ───────────────────────────────

/// Bulk-Only Mass Storage Reset (class request 0xFF).
/// Resets the BOT state machine without affecting USB address/config.
fn bot_reset(dev: &mut UsbStorageDevice) -> Result<(), &'static str> {
    let setup = super::SetupPacket {
        bm_request_type: 0x21, // Class, Interface, Host-to-Device
        b_request: 0xFF,       // Bulk-Only Mass Storage Reset
        w_value: 0,
        w_index: 0, // interface number
        w_length: 0,
    };
    let _ = super::hid_control_transfer(
        dev.usb_addr,
        dev.controller,
        dev.speed,
        dev.max_packet_in.max(dev.max_packet_out),
        &setup,
        false,
        0,
    )?;
    Ok(())
}

/// CLEAR_FEATURE(ENDPOINT_HALT) — unstall a specific endpoint.
fn clear_halt(dev: &UsbStorageDevice, endpoint: u8) -> Result<(), &'static str> {
    let setup = super::SetupPacket {
        bm_request_type: 0x02, // Standard, Endpoint, Host-to-Device
        b_request: 0x01,       // CLEAR_FEATURE
        w_value: 0,            // ENDPOINT_HALT feature selector
        w_index: endpoint as u16,
        w_length: 0,
    };
    let _ = super::hid_control_transfer(
        dev.usb_addr,
        dev.controller,
        dev.speed,
        dev.max_packet_in.max(dev.max_packet_out),
        &setup,
        false,
        0,
    )?;
    Ok(())
}

/// Full BOT error recovery sequence:
/// 1. Bulk-Only Mass Storage Reset
/// 2. CLEAR_FEATURE(ENDPOINT_HALT) on bulk IN
/// 3. CLEAR_FEATURE(ENDPOINT_HALT) on bulk OUT
/// 4. Reset data toggles
fn bot_error_recovery(dev: &mut UsbStorageDevice) {
    crate::serial_verbose_println!("  USB Storage: BOT error recovery (disk {})", dev.disk_id);
    let _ = bot_reset(dev);
    let _ = clear_halt(dev, dev.ep_in);
    let _ = clear_halt(dev, dev.ep_out);
    dev.toggle_in = 0;
    dev.toggle_out = 0;
}

// ── Block Device Read/Write Dispatch ─────────────

/// Read sectors from a USB storage device. Registered as I/O override.
pub fn usb_storage_read(disk_id: u8, lba: u32, count: u32, buf: &mut [u8]) -> bool {
    read_attached(disk_id, None, lba, count, buf)
}

// Optical HAL nodes may outlive their rotating block-device slot. Compare
// the attachment ID under the same lock as the SCSI transaction.
fn read_attached(disk_id: u8, optical: Option<u64>, lba: u32, count: u32, buf: &mut [u8]) -> bool {
    let mut devs = USB_STORAGE_DEVICES.lock();
    let dev = match devs.iter_mut().find(|d| {
        d.disk_id == disk_id && optical.is_none_or(|id| d.is_cdrom && d.cdrom_index == id)
    }) {
        Some(d) => d,
        None => return false,
    };

    let bs = dev.block_size as usize;
    if bs == 0
        || (buf.len() / bs) < count as usize
        || lba
            .checked_add(count)
            .is_none_or(|end| end > dev.block_count)
    {
        return false;
    }
    let max_sectors = (BOUNCE_SIZE / bs) as u32;
    let mut offset = 0usize;
    let mut remaining = count;
    let mut cur_lba = lba;

    while remaining > 0 {
        let batch = remaining.min(max_sectors);
        let mut ok = false;
        for _retry in 0..2 {
            if scsi_read_10(dev, cur_lba, batch as u16).is_ok() {
                ok = true;
                break;
            }
            if dev.uas.is_some() {
                return false;
            }
            bot_error_recovery(dev);
            #[cfg(target_arch = "x86_64")]
            if dev.is_cdrom {
                if let Ok(sense) = scsi_request_sense(dev) {
                    Drive::Usb(dev.disk_id, dev.cdrom_index).heard(&sense);
                }
            }
        }
        if !ok {
            return false;
        }
        let bytes = batch as usize * bs;
        unsafe {
            core::ptr::copy_nonoverlapping(
                dma_ptr(dev.bounce_phys),
                buf[offset..].as_mut_ptr(),
                bytes,
            );
        }
        offset += bytes;
        cur_lba += batch;
        remaining -= batch;
    }
    true
}

/// Write noop for read-only devices (CDROM). Always returns false.
fn usb_storage_write_noop(_disk_id: u8, _lba: u32, _count: u32, _buf: &[u8]) -> bool {
    false
}

/// Write sectors to a USB storage device. Registered as I/O override.
pub fn usb_storage_write(disk_id: u8, lba: u32, count: u32, buf: &[u8]) -> bool {
    let mut devs = USB_STORAGE_DEVICES.lock();
    let dev = match devs.iter_mut().find(|d| d.disk_id == disk_id) {
        Some(d) => d,
        None => return false,
    };

    let bs = dev.block_size as usize;
    if bs == 0
        || (buf.len() / bs) < count as usize
        || lba
            .checked_add(count)
            .is_none_or(|end| end > dev.block_count)
    {
        return false;
    }
    let max_sectors = (BOUNCE_SIZE / bs) as u32;
    let mut offset = 0usize;
    let mut remaining = count;
    let mut cur_lba = lba;

    while remaining > 0 {
        let batch = remaining.min(max_sectors);
        let bytes = batch as usize * bs;
        unsafe {
            core::ptr::copy_nonoverlapping(buf[offset..].as_ptr(), dma_ptr(dev.bounce_phys), bytes);
        }
        let mut ok = false;
        for _retry in 0..2 {
            if scsi_write_10(dev, cur_lba, batch as u16).is_ok() {
                ok = true;
                break;
            }
            if dev.uas.is_some() {
                return false;
            }
            // Re-copy data to bounce buffer after recovery (toggles reset)
            unsafe {
                core::ptr::copy_nonoverlapping(
                    buf[offset..].as_ptr(),
                    dma_ptr(dev.bounce_phys),
                    bytes,
                );
            }
            bot_error_recovery(dev);
        }
        if !ok {
            return false;
        }
        offset += bytes;
        cur_lba += batch;
        remaining -= batch;
    }
    true
}

// ── Probe + Initialization ───────────────────────

/// Called when a mass storage interface is detected during USB enumeration.
pub fn probe(dev: &UsbDevice, iface: &UsbInterface) -> bool {
    let subclass_desc = match iface.subclass {
        0x01 => "RBC",
        0x02 => "ATAPI",
        0x03 => "QIC-157",
        0x04 => "UFI (floppy)",
        0x05 => "SFF-8070i",
        0x06 => "SCSI transparent",
        _ => "Unknown",
    };

    let protocol_desc = match iface.protocol {
        0x00 => "CBI with interrupt",
        0x01 => "CBI without interrupt",
        0x50 => "Bulk-Only",
        0x62 => "UAS",
        _ => "Unknown",
    };

    crate::serial_verbose_println!(
        "  USB Storage: detected (subclass={:#04x} [{}], protocol={:#04x} [{}], addr={})",
        iface.subclass,
        subclass_desc,
        iface.protocol,
        protocol_desc,
        dev.address,
    );

    let uas: Option<uas::Pipes> = match (iface.subclass, iface.protocol) {
        (0x06 | 0x02, 0x50) => None,
        #[cfg(target_arch = "x86_64")]
        (0x06, 0x62)
            if dev.controller == ControllerType::Xhci
                && matches!(dev.speed, UsbSpeed::High | UsbSpeed::Super) =>
        {
            let superspeed = dev.speed == UsbSpeed::Super;
            let Some(pipes) = uas::layout(&dev.config_raw, superspeed) else {
                crate::serial_verbose_println!("  UAS: unsupported pipe layout");
                return false;
            };
            if superspeed && !super::xhci::uas_streams_ready(dev.address, pipes) {
                crate::serial_verbose_println!("  UAS: no xHCI stream support");
                return false;
            }
            Some(pipes)
        }
        _ => return false,
    };

    // Find bulk IN and bulk OUT endpoints
    let bulk_in = iface.endpoints.iter().find(|ep| {
        (ep.attributes & 0x03) == 2    // Bulk transfer type
            && (ep.address & 0x80) != 0 && uas.is_none_or(|p| p.input == ep.address)
    });

    let bulk_out = iface.endpoints.iter().find(|ep| {
        (ep.attributes & 0x03) == 2    // Bulk transfer type
            && (ep.address & 0x80) == 0 && uas.is_none_or(|p| p.output == ep.address)
    });

    let (ep_in, ep_out) = match (bulk_in, bulk_out) {
        (Some(i), Some(o)) => {
            crate::serial_verbose_println!(
                "  USB Storage: bulk IN ep={:#04x} (max={}), bulk OUT ep={:#04x} (max={})",
                i.address,
                i.max_packet_size,
                o.address,
                o.max_packet_size,
            );
            (i, o)
        }
        _ => {
            crate::serial_verbose_println!("  USB Storage: missing bulk endpoints");
            return false;
        }
    };

    if [ep_in, ep_out].iter().any(|ep| {
        !(1..=1024).contains(&ep.max_packet_size) || ep.address & 15 == 0 || ep.address & 0x70 != 0
    }) {
        return false;
    }
    let is_atapi_subclass = iface.subclass == 0x02;

    // Allocate DMA memory for CBW/CSW (1 page)
    let cbw_csw_phys = match physical::alloc_frame_low() {
        Some(f) => f.as_u64(),
        None => {
            crate::serial_verbose_println!("  USB Storage: failed to allocate CBW/CSW page");
            return false;
        }
    };
    // Zero the page
    unsafe {
        core::ptr::write_bytes(dma_ptr(cbw_csw_phys), 0, 4096);
    }

    // Allocate bounce buffer (16 contiguous pages = 64 KiB)
    let bounce_phys = match physical::alloc_contiguous(BOUNCE_PAGES) {
        Some(p) => p.as_u64(),
        None => {
            physical::free_frame(PhysAddr::new(cbw_csw_phys));
            crate::serial_verbose_println!("  USB Storage: failed to allocate bounce buffer");
            return false;
        }
    };
    unsafe {
        core::ptr::write_bytes(dma_ptr(bounce_phys), 0, BOUNCE_SIZE);
    }

    let mut stor_dev = UsbStorageDevice {
        uas,
        uas_pending: false,
        usb_addr: dev.address,
        controller: dev.controller,
        speed: dev.speed,
        port: dev.port,
        ep_in: ep_in.address,
        ep_out: ep_out.address,
        max_packet_in: ep_in.max_packet_size,
        max_packet_out: ep_out.max_packet_size,
        toggle_in: 0,
        toggle_out: 0,
        tag: 1,
        block_count: 0,
        block_size: 512,
        cbw_csw_phys,
        bounce_phys,
        disk_id: 0,
        is_cdrom: is_atapi_subclass,
        device_type: 0,
        cdrom_index: 0,
    };

    // TEST_UNIT_READY with retry (CDROMs may need longer spin-up)
    let max_retries = if stor_dev.is_cdrom { 20 } else { 10 };
    let delay_ms = if stor_dev.is_cdrom { 500 } else { 200 };
    let mut ready = false;
    let mut empty = false;
    for attempt in 0..max_retries {
        if scsi_test_unit_ready(&mut stor_dev).is_ok() {
            ready = true;
            break;
        }
        if stor_dev.uas_pending {
            // No valid completion, so retrying the same tag is unsafe.
            return false;
        }
        // Ask for the reason. A drive without a disc needs no more attempts.
        if uas.is_none() {
            if let Ok(sense) = scsi_request_sense(&mut stor_dev) {
                if sense::judge(&sense) == Sense::Empty {
                    empty = true;
                    break;
                }
            }
        }
        crate::serial_verbose_println!("  USB Storage: not ready (attempt {})", attempt + 1);
        #[cfg(target_arch = "x86_64")]
        crate::arch::x86::pit::delay_ms(delay_ms);
        #[cfg(target_arch = "aarch64")]
        crate::arch::hal::delay_ms(delay_ms);
    }
    // An optical drive without a disc is kept, a disc may follow. An empty
    // card reader is not. Most drives only say in INQUIRY what they are.
    if !ready && uas.is_none() {
        empty = scsi_inquiry(&mut stor_dev).is_ok_and(|i| i[0] & 0x1F == SCSI_DEVTYPE_CDROM);
    }
    if !ready && !empty {
        crate::serial_verbose_println!("  USB Storage: device not ready after retries");
        return false;
    }

    // INQUIRY — detect device type (disk vs CDROM)
    let mut usb_label = [0u8; 40];
    match scsi_inquiry(&mut stor_dev) {
        Ok(inquiry) => {
            let vendor = core::str::from_utf8(&inquiry[8..16]).unwrap_or("?").trim();
            let product = core::str::from_utf8(&inquiry[16..32]).unwrap_or("?").trim();
            stor_dev.device_type = inquiry[0] & 0x1F;
            if uas.is_some() && (inquiry[0] != 0 || inquiry[4] < 31) {
                return false;
            }
            if stor_dev.device_type == SCSI_DEVTYPE_CDROM {
                stor_dev.is_cdrom = true;
            }
            let type_str = if stor_dev.is_cdrom {
                "CD/DVD-ROM"
            } else {
                "Disk"
            };
            crate::serial_verbose_println!("  USB Storage: {} {} [{}]", vendor, product, type_str);
            // Store vendor+product as label (trimmed INQUIRY fields)
            let label_str = alloc::format!("{} {}", vendor, product);
            let copy_len = label_str.len().min(40);
            usb_label[..copy_len].copy_from_slice(&label_str.as_bytes()[..copy_len]);
        }
        Err(e) => {
            crate::serial_verbose_println!("  USB Storage: INQUIRY failed: {}", e);
            if uas.is_some() {
                return false;
            }
        }
    }

    // ARM has no optical media manager yet.
    #[cfg(target_arch = "aarch64")]
    if stor_dev.is_cdrom || empty {
        return false;
    }

    // READ_CAPACITY
    let capacity = if empty { Ok((0, 2048)) } else { scsi_read_capacity(&mut stor_dev) };
    match capacity {
        Ok((blocks, block_size)) => {
            stor_dev.block_count = blocks;
            stor_dev.block_size = block_size;
            let size_mib = blocks as u64 * block_size as u64 / (1024 * 1024);
            crate::serial_verbose_println!(
                "  USB Storage: {} sectors x {} bytes = {} MiB",
                blocks,
                block_size,
                size_mib
            );
        }
        Err(e) => {
            crate::serial_verbose_println!("  USB Storage: READ_CAPACITY failed: {}", e);
            return false;
        }
    }

    // Register as block device
    if !stor_dev.is_cdrom && stor_dev.block_size != 512 {
        crate::serial_println!(
            "  USB Storage: unsupported sector size {}",
            stor_dev.block_size
        );
        return false;
    }
    let Some(disk_id) = alloc_disk_id() else {
        crate::serial_println!("  USB Storage: no free disk ID");
        return false;
    };
    blockdev::mark_removable(disk_id);
    stor_dev.disk_id = disk_id;

    use crate::drivers::storage::blockdev;
    blockdev::register_device(blockdev::BlockDevice {
        transport: blockdev::Transport::Usb,
        id: 0,
        disk_id,
        partition: None,
        part_type: crate::fs::partition::PartitionType::Empty,
        start_lba: 0,
        size_sectors: stor_dev.block_count as u64,
        label: usb_label,
    });

    if stor_dev.is_cdrom {
        // CDROM: register read-only I/O override
        crate::drivers::storage::register_device_io(
            disk_id,
            usb_storage_read,
            usb_storage_write_noop,
        );

        let cdrom_idx = alloc_cdrom_index();
        stor_dev.cdrom_index = cdrom_idx;

        // Store device before HAL registration (read dispatch needs it)
        USB_STORAGE_DEVICES.lock().push(stor_dev);

        // Register HAL device at /dev/cdrom{N}
        let path = alloc::format!("/dev/cdrom{}", cdrom_idx);
        crate::drivers::hal::register_device(
            &path,
            alloc::boxed::Box::new(UsbCdromHalDriver {
                disk_id,
                attachment: cdrom_idx,
            }),
            None,
        );

        crate::serial_verbose_println!(
            "  USB Storage: registered as /dev/cdrom{} (USB CD/DVD-ROM, disk {})",
            cdrom_idx,
            disk_id
        );
    } else {
        // Regular disk: read+write I/O override + partition scan
        crate::drivers::storage::register_device_io(disk_id, usb_storage_read, usb_storage_write);

        // Store device before partition scanning (read dispatch needs it)
        USB_STORAGE_DEVICES.lock().push(stor_dev);

        // Scan for partitions (CDROMs don't have MBR/GPT)
        blockdev::scan_and_register_partitions(disk_id);

        // Auto-mount partitions under /Volumes/ (for removable media)
        blockdev::auto_mount_removable(disk_id);
        #[cfg(target_arch = "aarch64")]
        crate::serial_println!("[ARM64] USB disk {} flush={}", disk_id,
            crate::drivers::storage::flush_disk_checked(disk_id));

        crate::serial_verbose_println!(
            "  USB Storage: registered as disk {} (hd{})",
            disk_id,
            disk_id
        );
    }
    true
}

/// Disk number and attachment of all optical drives, also without a disc.
pub(crate) fn optical_drives() -> Vec<(u8, u64)> {
    USB_STORAGE_DEVICES.lock().iter().filter(|d| d.is_cdrom).map(|d| (d.disk_id, d.cdrom_index)).collect()
}

fn with_disc<T>(disk: u8, index: u64, f: impl FnOnce(&mut UsbStorageDevice) -> T) -> Option<T> {
    let mut devs = USB_STORAGE_DEVICES.lock();
    devs.iter_mut().find(|d| d.is_cdrom && d.disk_id == disk && d.cdrom_index == index).map(f)
}

/// Send a command without data to an optical drive.
#[cfg(target_arch = "x86_64")]
pub(crate) fn disc_command(disk: u8, index: u64, command: &[u8; 6]) -> Answer {
    with_disc(disk, index, |dev| {
        let tag = dev.next_tag();
        let mut cb = [0; 16];
        cb[..6].copy_from_slice(command);
        let cbw = Cbw {
            signature: CBW_SIGNATURE,
            tag,
            data_transfer_length: 0,
            flags: CBW_FLAG_OUT,
            lun: 0,
            cb_length: 6,
            cb,
        };
        if send_command(dev, &cbw).and_then(|_| finish_command(dev, tag)).is_ok() {
            return Some(Ok(()));
        }
        match scsi_request_sense(dev) {
            Ok(sense) => Some(Err(sense)),
            Err(_) => {
                bot_error_recovery(dev);
                None
            }
        }
    })?
}

/// Ask for the size of a disc that has just been put in.
pub(crate) fn disc_size(disk: u8, index: u64) -> Option<(u32, u32)> {
    with_disc(disk, index, |dev| {
        (dev.block_count, dev.block_size) = scsi_read_capacity(dev).unwrap_or((0, 2048));
        (dev.block_count as u32, dev.block_size as u32)
    })
}

pub(crate) fn disc_read(disk: u8, index: u64, lba: u32, count: u32, buf: &mut [u8]) -> bool {
    read_attached(disk, Some(index), lba, count, buf)
}

/// Return the disk_id of the first USB optical drive that has a disc.
pub fn first_cdrom_disk_id() -> Option<u8> {
    let devs = USB_STORAGE_DEVICES.lock();
    devs.iter().find(|d| d.is_cdrom && d.block_count != 0).map(|d| d.disk_id)
}

/// The disks of one device
pub(super) fn disks(port: u8, controller: ControllerType) -> Vec<u8> {
    let devices = USB_STORAGE_DEVICES.lock();
    devices.iter().filter(|d| d.port == port && d.controller == controller).map(|d| d.disk_id).collect()
}

/// Does a file system on one of these disks belong to the running system?
pub(crate) fn mounted() -> bool {
    use crate::drivers::storage::blockdev;
    let disks: Vec<u8> = USB_STORAGE_DEVICES.lock().iter().map(|d| d.disk_id).collect();
    let volumes = blockdev::list_devices();
    let ids: Vec<u32> =
        volumes.iter().filter(|d| disks.contains(&d.disk_id)).map(|d| d.id as u32).collect();
    crate::fs::vfs::mounted(&ids)
}

/// Eject a USB CDROM by disk_id.
pub fn eject_cdrom(disk_id: u8) -> Result<(), &'static str> {
    eject_attached(disk_id, None)
}

fn eject_attached(disk_id: u8, optical: Option<u64>) -> Result<(), &'static str> {
    let mut devs = USB_STORAGE_DEVICES.lock();
    let dev = devs
        .iter_mut()
        .find(|d| {
            d.disk_id == disk_id && d.is_cdrom && optical.is_none_or(|id| id == d.cdrom_index)
        })
        .ok_or("CDROM not found")?;
    scsi_start_stop_unit(dev, false, true) // start=0, loej=1 → eject
}

/// Called when a USB device is disconnected. Cleans up storage state.
pub fn disconnect(port: u8, controller: ControllerType) {
    let mut devs = USB_STORAGE_DEVICES.lock();
    loop {
        let Some(idx) = devs
            .iter()
            .position(|d| d.port == port && d.controller == controller)
        else {
            break;
        };
        let dev = devs.remove(idx);
        let disk_id = dev.disk_id;
        let is_cdrom = dev.is_cdrom;
        let cdrom_index = dev.cdrom_index;
        drop(devs);

        crate::drivers::storage::blockdev::detach(disk_id, true);
        drop(dev);
        devs = USB_STORAGE_DEVICES.lock();

        if is_cdrom {
            crate::serial_verbose_println!(
                "  USB Storage: /dev/cdrom{} removed (disk {})",
                cdrom_index,
                disk_id
            );
        } else {
            crate::serial_verbose_println!(
                "  USB Storage: disk {} (hd{}) removed",
                disk_id,
                disk_id
            );
        }
    }
}

// ── HAL CDROM Driver ────────────────────────────

use crate::drivers::hal::{Driver, DriverError, DriverType};

struct UsbCdromHalDriver {
    disk_id: u8,
    attachment: u64,
}

impl Driver for UsbCdromHalDriver {
    fn name(&self) -> &str {
        "USB CD/DVD-ROM"
    }
    fn driver_type(&self) -> DriverType {
        DriverType::Block
    }
    fn init(&mut self) -> Result<(), DriverError> {
        Ok(())
    }

    fn read(&self, offset: usize, buf: &mut [u8]) -> Result<usize, DriverError> {
        if offset % 2048 != 0 || buf.len() % 2048 != 0 {
            return Err(DriverError::IoError);
        }
        let lba = u32::try_from(offset / 2048).map_err(|_| DriverError::IoError)?;
        let blocks = u32::try_from(buf.len() / 2048).map_err(|_| DriverError::IoError)?;
        if read_attached(self.disk_id, Some(self.attachment), lba, blocks, buf) {
            Ok(blocks as usize * 2048)
        } else {
            Err(DriverError::IoError)
        }
    }

    fn write(&self, _offset: usize, _buf: &[u8]) -> Result<usize, DriverError> {
        Err(DriverError::NotSupported) // CDROMs are read-only
    }

    fn ioctl(&mut self, cmd: u32, _arg: u32) -> Result<u32, DriverError> {
        match cmd {
            1 => {
                // Eject
                eject_attached(self.disk_id, Some(self.attachment))
                    .map_err(|_| DriverError::IoError)?;
                Ok(0)
            }
            _ => Err(DriverError::NotSupported),
        }
    }
}
