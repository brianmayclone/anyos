// SPDX-License-Identifier: MIT
//! `DXGKRNL_INTERFACE`: what a display driver may ask of the system.
//! Handles and addresses come from the driver and are checked.
use super::{
    abi::{self, interface as at},
    adapter::{self, Adapter},
    monitor_modes, post, requests, vidpn,
};
use super::super::{border, calls, context, objects, storport::set, wdf::call};
use crate::drivers::{pci, pci_msi};
use core::sync::atomic::Ordering;

const OK: u32 = 0;
const INVALID: u32 = 0xc000_000d;
const UNSUPPORTED: u32 = 0xc000_00bb;
const DEVICE: u8 = 5;

fn adapter(handle: u64) -> &'static Adapter {
    adapter::own(handle).unwrap_or_else(|| context::abandon("display driver used a wrong handle"))
}

/// Rare calls. The number is the place in the table.
extern "win64" fn unsupported<const PLACE: usize>() -> u32 {
    crate::serial_println!("NT display: driver asked for function {}, which is not there yet", PLACE);
    context::show_callers();
    UNSUPPORTED
}

/// `DXGK_DEVICE_INFO`
unsafe extern "win64" fn device_information(handle: u64, out: *mut u8) -> u32 {
    let a = adapter(handle);
    if out.is_null() {
        return INVALID;
    }
    let path = a.registry.ptr as u64;
    out.write_bytes(0, 0x50);
    set(out, 0x00, a.context.load(Ordering::Acquire));
    set(out, 0x08, a.object);
    out.add(0x10).copy_from_nonoverlapping(path as *const u8, 16);
    set(out, 0x20, a.resources);
    set(out, 0x28, crate::memory::physical::total_frames() as u64 * 4096);
    set(out, 0x30, crate::memory::physmap::limit() - 1);
    OK
}
/// Microsoft's documentation allows only version 1. Another one has to show in the log.
unsafe extern "win64" fn query_vidpn(network: u64, version: u32, out: *mut *const vidpn::Interface) -> u32 {
    let status = vidpn::query(network, version, out);
    if status != OK {
        crate::serial_println!("NT display: modes in version {} are refused with {:#x}", version, status);
    }
    status
}
unsafe extern "win64" fn query_monitor(handle: u64, version: u32, out: *mut *const monitor_modes::Interface) -> u32 {
    adapter(handle);
    let status = monitor_modes::query(version, out);
    if status != OK {
        crate::serial_println!("NT display: monitors in version {} are refused with {:#x}", version, status);
    }
    status
}
/// A monitor was connected or removed.
unsafe extern "win64" fn child_status(handle: u64, status: *const u8) -> u32 {
    let a = adapter(handle);
    if status.is_null() {
        return INVALID;
    }
    a.changed.store(true, Ordering::Release);
    OK
}
#[allow(clippy::too_many_arguments)]
unsafe extern "win64" fn map(
    handle: u64, address: u64, bytes: u32, port: u8, user: u8, caching: u32, out: *mut u64,
) -> u32 {
    let a = adapter(handle);
    let end = address.checked_add(bytes.into());
    let inside = a.bars.iter().any(|b| {
        b.io == (port != 0) && address >= b.base && end.is_some_and(|e| e <= b.base + b.bytes as u64)
    });
    if out.is_null() || bytes == 0 || user != 0 || !inside {
        return INVALID;
    }
    let mapped = if port != 0 { address } else { objects::map_io(address, bytes as usize, caching) };
    out.write(mapped);
    if mapped == 0 { 0xc000_009a } else { OK }
}
unsafe extern "win64" fn unmap(handle: u64, address: u64) -> u32 {
    adapter(handle);
    objects::unmap_io(address, 0);
    OK
}
extern "win64" fn queue_dpc(handle: u64) -> u8 {
    let a = adapter(handle);
    let first = !a.dpc.swap(true, Ordering::AcqRel);
    a.host.domain.line.wake();
    first.into()
}
/// Configuration space only, and beyond 256 bytes only for reading. Other spaces belong to bridges and old chips.
unsafe fn config(handle: u64, space: u32, buffer: *mut u8, offset: u32, bytes: u32, done: *mut u32, write: bool) -> u32 {
    let p = &adapter(handle).host.device;
    if !done.is_null() {
        done.write(0);
    }
    let end = pci_msi::ecam::access_end(offset, bytes, write);
    let Some(end) = end.filter(|_| space == 0 && !buffer.is_null()) else {
        // 0x52696350 is the ROM of the card, where some drivers look for its BIOS.
        crate::serial_println!("NT display: space {:#x} of the card at {:#x}, {} bytes refused", space, offset, bytes);
        return INVALID;
    };
    let mut at = offset;
    while at < end {
        // Whole registers where possible, as some of them act on access.
        let width = [4u32, 2, 1].into_iter().find(|w| at % w == 0 && at + w <= end).unwrap_or(1);
        let place = buffer.add((at - offset) as usize);
        let mut raw = [0; 4];
        if write {
            raw[..width as usize].copy_from_slice(core::slice::from_raw_parts(place, width as usize));
        }
        let written = |v| super::messages::written(p.bus, p.device, p.function, at, width, v);
        let value = write.then(|| written(u32::from_le_bytes(raw)));
        let read = match value {
            Some(_) => pci::config_access(p.bus, p.device, p.function, at as u8, width as u8, value),
            None => pci_msi::pcie_config_read(p.bus, p.device, p.function, at as u16, width as u8),
        };
        let Some(read) = read else {
            // The driver learns how much there is.
            if !done.is_null() {
                done.write(at - offset);
            }
            return if at > offset { OK } else { UNSUPPORTED };
        };
        if !write {
            place.copy_from_nonoverlapping(read.to_le_bytes().as_ptr(), width as usize);
        }
        at += width;
    }
    if !done.is_null() {
        done.write(bytes);
    }
    OK
}
unsafe extern "win64" fn read_space(h: u64, space: u32, buffer: *mut u8, offset: u32, bytes: u32, done: *mut u32) -> u32 {
    config(h, space, buffer, offset, bytes, done, false)
}
unsafe extern "win64" fn write_space(h: u64, space: u32, buffer: *mut u8, offset: u32, bytes: u32, done: *mut u32) -> u32 {
    config(h, space, buffer, offset, bytes, done, true)
}
/// Run a routine while no interrupt of the card is served. The gate of the
/// driver keeps the others out already.
unsafe extern "win64" fn synchronize(handle: u64, routine: u64, argument: u64, _message: u32, out: *mut u8) -> u32 {
    adapter(handle);
    if routine == 0 {
        return INVALID;
    }
    let old = context::raise(DEVICE);
    let result = call!(routine, argument) as u8;
    context::lower(old);
    if !out.is_null() {
        out.write(result);
    }
    OK
}
unsafe extern "win64" fn notify_interrupt(handle: u64, data: *const u8) {
    let a = adapter(handle);
    a.notices.fetch_add(1, Ordering::Relaxed);
    if !data.is_null() {
        a.reports.add(data);
        a.idle.wake();
    }
}
extern "win64" fn notify_dpc(handle: u64) {
    adapter(handle);
}
/// The picture of the firmware, if this card shows it. Otherwise an empty answer tells
/// the driver to choose a mode of its own.
unsafe extern "win64" fn acquire_post_display(handle: u64, out: *mut u8) -> u32 {
    let at = adapter(handle).at();
    if out.is_null() {
        return INVALID;
    }
    out.cast::<post::Information>().write_unaligned(post::firmware(at));
    OK
}
/// Nobody knows more about the state of that picture (zero).
unsafe extern "win64" fn acquire_post_display_2(handle: u64, out: *mut u8, flags: *mut u32) -> u32 {
    if !flags.is_null() {
        flags.write(0);
    }
    acquire_post_display(handle, out)
}

pub(super) unsafe fn fill(p: *mut u8, handle: u64) {
    set(p, 0, at::BYTES as u32);
    set(p, 4, abi::INTERFACE);
    set(p, at::HANDLE, handle);
    let place = |i: usize, f: *const ()| {
        // Notices of interrupts come too often to be listed.
        let quiet = matches!(i, at::NOTIFY_INTERRUPT | at::NOTIFY_DPC | at::QUEUE_DPC | at::SYNCHRONIZE);
        let name = alloc::format!("DxgkCb {}", i);
        let f = border::through(&name, f as u64);
        set(p, at::FUNCTIONS + i * 8, if quiet { f } else { calls::follow_found(&name, f) });
    };
    macro_rules! missing { ($($i:literal,)*) => { [$(unsupported::<$i> as *const ()),*] } }
    #[rustfmt::skip]
    let missing: [*const (); at::ENTRIES] = missing![
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13,
        14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27,
        28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41,
        42, 43, 44, 45, 46, 47, 48, 49, 50, 51, 52, 53, 54, 55,
        56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69,
    ];
    for (i, f) in missing.into_iter().enumerate() {
        place(i, f);
    }
    place(at::EVAL_ACPI_METHOD, super::acpi::callback as *const ());
    place(at::GET_DEVICE_INFORMATION, device_information as *const ());
    place(at::INDICATE_CHILD_STATUS, child_status as *const ());
    place(at::MAP_MEMORY, map as *const ());
    place(at::QUEUE_DPC, queue_dpc as *const ());
    place(at::READ_DEVICE_SPACE, read_space as *const ());
    place(at::SYNCHRONIZE, synchronize as *const ());
    place(at::UNMAP_MEMORY, unmap as *const ());
    place(at::WRITE_DEVICE_SPACE, write_space as *const ());
    place(at::NOTIFY_INTERRUPT, notify_interrupt as *const ());
    place(at::NOTIFY_DPC, notify_dpc as *const ());
    place(at::QUERY_VIDPN, query_vidpn as *const ());
    place(at::QUERY_MONITOR, query_monitor as *const ());
    place(at::ACQUIRE_POST_DISPLAY_2, acquire_post_display_2 as *const ());
    place(at::ACQUIRE_POST_DISPLAY, acquire_post_display as *const ());
    super::services::fill(&place);
    requests::fill(&place);
}
