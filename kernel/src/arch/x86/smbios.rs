//! The firmware's SMBIOS structure table, copied once at boot.
use alloc::vec::Vec;
use core::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};
#[path = "smbios/system.rs"]
mod system;

/// `RawSMBIOSData`: calling method, major, minor and DMI revision, a 32-bit
/// length and then the unchanged structures.
const HEADER: usize = 8;
static DATA: AtomicPtr<u8> = AtomicPtr::new(core::ptr::null_mut());
static SIZE: AtomicUsize = AtomicUsize::new(0);

/// Needs the heap and runs on the boot processor before other users of the
/// firmware mapping window start.
pub(crate) fn init() {
    let Some((address, length, version)) = crate::boot_info::smbios_location() else { return };
    let mut data = Vec::with_capacity(HEADER + length);
    data.push(0);
    data.extend_from_slice(&version.to_le_bytes()[..3]);
    data.extend_from_slice(&(length as u32).to_le_bytes());
    data.resize(HEADER + length, 0);
    if super::acpi_pm::read_physical(address, &mut data[HEADER..]).is_none() {
        return;
    }
    let data = data.leak();
    SIZE.store(data.len(), Ordering::Relaxed);
    DATA.store(data.as_mut_ptr(), Ordering::Release);
    crate::serial_println!("SMBIOS: {} bytes, version {}.{}", length, version & 255, version >> 8 & 255);
}

pub fn raw() -> Option<&'static [u8]> {
    let data = DATA.load(Ordering::Acquire);
    // SAFETY: published once with its size, never changed or freed.
    (!data.is_null()).then(|| unsafe { core::slice::from_raw_parts(data, SIZE.load(Ordering::Relaxed)) })
}

/// Maker and model of the computer
pub(crate) fn computer() -> Option<(&'static [u8], &'static [u8])> {
    system::names(raw()?.get(HEADER..)?)
}

/// The size of the raw data, copied when `room` suffices. 0 without a table,
/// u32::MAX for a bad buffer.
pub(crate) fn copy_raw(buffer: u64, room: u32) -> u32 {
    let Some(data) = raw() else { return 0 };
    if data.len() <= room as usize
        && !crate::syscall::handlers::helpers::copy_to_user_bytes(buffer, data, data.len()) {
        return u32::MAX;
    }
    data.len() as u32
}
