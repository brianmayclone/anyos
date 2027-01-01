// SPDX-License-Identifier: MIT
//! How a display driver registers. It does not import `dxgkrnl.sys`: a small
//! part of the driver kit inside it opens the device `\Device\DxgKrnl` and
//! asks for the registration function with a device control request.
use super::{
    abi::{self, DISPLAY_ONLY_ENTRIES},
    abi_full::{self, Place},
    errorlog, guards, keys, pcilist, tokens,
};
use super::super::{
    context, executive, kernel, memory,
    objects::{self, unicode},
    storport::{field, set},
    wdf::{self, call},
    wdm,
};
use crate::sync::spinlock::Spinlock;
use alloc::{boxed::Box, vec::Vec};
use core::sync::atomic::{AtomicU32, Ordering};

const OK: u32 = 0;
const INVALID: u32 = 0xc000_000d;
const NO_MEMORY: u32 = 0xc000_009a;
const NOT_FOUND: u32 = 0xc000_0034;
const LOADED: u32 = 0xc000_010e; // STATUS_IMAGE_ALREADY_LOADED
const UNSUPPORTED: u32 = 0xc000_00bb;
const DENIED: u32 = 0xc000_0022;
const REVISION: u32 = 0xc000_0059; // STATUS_REVISION_MISMATCH

/// Size of an IRP and of its one stack location
const HEAD: usize = 0xd0;
const STACK: usize = 0x48;

/// Functions of a driver that shows pictures only, or of one with 3D
pub(super) enum Table {
    Display([u64; DISPLAY_ONLY_ENTRIES]),
    Full(Box<abi_full::Table>),
}
impl Table {
    /// One of the first 17 functions, which have the same place in both, or a
    /// function for modes, by its place in the table for pictures only. 0 if
    /// the driver has none.
    pub(super) fn at(&self, i: usize) -> u64 {
        let place = match self {
            // Newer functions have numbers behind this table.
            Self::Display(all) => return all.get(i).copied().unwrap_or(0),
            Self::Full(all) if i <= abi::ddi::ADAPTER_INFO => return all.first(i),
            Self::Full(_) => match i {
                abi::ddi::VIDPN_SUPPORTED => Place::IsSupportedVidPn,
                abi::ddi::VIDPN_MODALITY => Place::EnumVidPnCofuncModality,
                abi::ddi::VIDPN_VISIBILITY => Place::SetVidPnSourceVisibility,
                abi::ddi::VIDPN_COMMIT => Place::CommitVidPn,
                abi::ddi::STOP_AND_RELEASE => Place::StopDeviceAndReleasePostDisplayOwnership,
                // Its pictures come from memory of the card.
                _ => return 0,
            },
        };
        match self {
            Self::Full(all) => all.get(place).unwrap_or(0),
            Self::Display(_) => 0,
        }
    }
    pub(super) fn has(&self, place: Place) -> bool {
        matches!(self, Self::Full(all) if all.get(place).is_some())
    }
    pub(super) fn full(&self) -> bool {
        matches!(self, Self::Full(_))
    }
}
/// Tables of drivers whose device has not started yet, by their domain
static TABLES: Spinlock<Vec<(usize, Table)>> = Spinlock::new(Vec::new());
/// Device object of the display kernel, one for all drivers
static DEVICE: Spinlock<u64> = Spinlock::new(0);

fn domain() -> usize {
    context::domain().map_or(0, |d| d as *const _ as usize)
}
pub(super) fn registered() -> Option<Table> {
    let own = domain();
    let mut all = TABLES.lock();
    let i = all.iter().position(|(d, _)| *d == own)?;
    Some(all.swap_remove(i).1)
}
/// The driver registered and failed after it. Its table must not reach another.
pub fn forget() {
    drop(registered());
}

fn device() -> u64 {
    let mut device = DEVICE.lock();
    if *device == 0 {
        let p = memory::allocate(0x150);
        if !p.is_null() {
            unsafe {
                set(p, 0x00, 3u16);
                set(p, 0x4c, 1u8);
            }
        }
        *device = p as u64;
    }
    *device
}

/// The display kernel is always there. The driver must not unload it.
unsafe extern "win64" fn load(service: *const u8) -> u32 {
    let name = unicode(service);
    let known = name.rsplit('\\').next().is_some_and(|n| n.eq_ignore_ascii_case("DXGKrnl"));
    if known { LOADED } else { NOT_FOUND }
}
unsafe extern "win64" fn open(name: *const u8, _access: u32, file: *mut u64, out: *mut u64) -> u32 {
    if file.is_null() || out.is_null() { return INVALID; }
    let name = match super::super::system::resolve_link(name) {
        Ok(name) => name,
        Err(status) => return status,
    };
    if let Some(device) = pcilist::open(&name) {
        let top = super::stack::top_reference(device);
        file.write(top);
        out.write(top);
        return OK;
    }
    if !name.eq_ignore_ascii_case(super::super::system::aliases::DISPLAY) {
        static SHOWN: AtomicU32 = AtomicU32::new(0);
        if SHOWN.fetch_add(1, Ordering::Relaxed) < 8 {
            crate::serial_println!("NT display: driver looked for the device {}", name);
        }
        return NOT_FOUND;
    }
    let device = device();
    if device == 0 {
        return NO_MEMORY;
    }
    // Nothing reads the file object. Its references are not counted.
    file.write(device);
    out.write(device);
    OK
}
#[allow(clippy::too_many_arguments)]
unsafe extern "win64" fn build(
    code: u32, device: u64, input: u64, input_len: u32, output: u64, output_len: u32, internal: u8,
    event: u64, block: u64,
) -> *mut u8 {
    let depth = super::stack::depth(device);
    let bytes = HEAD + STACK * depth;
    let irp = memory::allocate(bytes);
    if irp.is_null() {
        return irp;
    }
    let next = irp.add(bytes - STACK);
    set(irp, 0x00, 6u16);
    set(irp, 0x02, bytes as u16);
    set(irp, 0x42, depth as u8);
    set(irp, 0x43, (depth + 1) as u8);
    set(irp, 0x18, input);
    set(irp, 0x48, block);
    set(irp, 0x50, event);
    set(irp, 0x70, output);
    set(irp, 0xb8, irp as u64 + bytes as u64);
    // IRP_MJ_INTERNAL_DEVICE_CONTROL or IRP_MJ_DEVICE_CONTROL
    set(next, 0x00, if internal != 0 { 0x0fu8 } else { 0x0e });
    set(next, 0x08, output_len);
    set(next, 0x10, input_len);
    set(next, 0x18, code);
    set(next, 0x28, device);
    irp
}
/// Requests to the display kernel come from `build`, those to devices of the
/// bus from there or from the driver. They end at once.
unsafe extern "win64" fn send(device: u64, irp: *mut u8) -> u32 {
    let stack = (field::<u64>(irp, 0xb8) - STACK as u64) as *const u8;
    if let Some((status, bytes)) = pcilist::firmware(device, irp, stack) {
        return finish(device, irp, status, bytes);
    }
    if let Some((status, bytes)) = pcilist::request(device, stack) {
        return finish(device, irp, status, bytes);
    }
    let next = stack;
    let (code, room): (u32, u32) = (field(next, 0x18), field(next, 0x08));
    let output: *mut u64 = field(irp, 0x70);
    let fits = device != 0 && device == self::device() && room as usize >= 8 && !output.is_null();
    let status = match code {
        abi::REGISTER_DISPLAY_ONLY if fits => {
            output.write(register as *const () as u64);
            OK
        }
        code if fits && abi::REGISTER_FULL.contains(&code) => {
            output.write(register_full as *const () as u64);
            OK
        }
        _ => {
            let known = if code == abi::FEATURES { ", as expected" } else { "" };
            crate::serial_println!("NT display: request {:#x} of the driver is not supported{}", code, known);
            UNSUPPORTED
        }
    };
    finish(device, irp, status, if status == OK { 8 } else { 0 })
}
/// End a request with the number of bytes it brought.
pub(super) unsafe fn finish(device: u64, irp: *mut u8, status: u32, bytes: u64) -> u32 {
    set(irp, 0x30, status);
    set(irp, 0x38, bytes);
    // A packet of the driver: it wants a call, and keeps the packet.
    if field::<u8>(irp, 0x47) != 0 {
        let stack = (field::<u64>(irp, 0xb8) - STACK as u64) as *const u8;
        let (run, argument): (u64, u64) = (field(stack, 0x38), field(stack, 0x40));
        if run != 0 {
            call!(run, device, irp, argument);
        }
        return status;
    }
    let (block, event): (*mut u8, *mut u8) = (field(irp, 0x48), field(irp, 0x50));
    if !block.is_null() {
        set(block, 0, status);
        set(block, 8, bytes);
    }
    if !event.is_null() {
        kernel::set_event(event);
    }
    memory::free(irp);
    status
}

/// The driver may give up its table when this returns, so it is copied.
unsafe extern "win64" fn register(driver: u64, path: u64, data: *const u8) -> u32 {
    if driver == 0 || path == 0 || data.is_null() {
        return INVALID;
    }
    let version: u32 = field(data, 0);
    let mut table = [0; DISPLAY_ONLY_ENTRIES];
    for (i, entry) in table.iter_mut().enumerate() {
        *entry = field(data, 8 + i * 8);
    }
    if let Err(why) = abi::display_only(version, &table, memory::in_image) {
        crate::serial_println!("NT display: registration with version {:#x} refused, {}", version, why);
        return REVISION;
    }
    keep(version, Table::Display(table))
}
/// The same for a driver with 3D
unsafe extern "win64" fn register_full(driver: u64, path: u64, data: *const u8) -> u32 {
    if driver == 0 || path == 0 || data.is_null() {
        return INVALID;
    }
    let version: u32 = field(data, 0);
    match abi_full::Table::new(version, |i| field(data, 8 + i * 8), memory::in_image) {
        Ok(table) => keep(version, Table::Full(Box::new(table))),
        Err(why) => {
            crate::serial_println!("NT display: 3D registration with version {:#x} refused, {}", version, why);
            REVISION
        }
    }
}
fn keep(version: u32, table: Table) -> u32 {
    let full = table.full();
    let own = domain();
    let mut all = TABLES.lock();
    if own == 0 || all.iter().any(|(d, _)| *d == own) {
        return INVALID;
    }
    all.push((own, table));
    drop(all);
    let kind = if full { "3D driver" } else { "driver" };
    crate::serial_println!("NT display: {} registered with version {:#x}", kind, version);
    OK
}

/// `IoCreateDeviceSecure`. Programs cannot open the device, so its access
/// rules have no effect.
#[allow(clippy::too_many_arguments)]
unsafe extern "win64" fn new_device(
    driver: u64, extra: u32, name: u64, kind: u32, characteristics: u32, exclusive: u8, _rules: u64,
    _class: u64, out: *mut u64,
) -> u32 {
    if out.is_null() || extra > 1 << 20 {
        return INVALID;
    }
    if name != 0 {
        crate::serial_println!("NT display: driver made the device {}", unicode(name as *const u8));
    }
    objects::new_device(driver, extra, name, kind, characteristics, exclusive, out)
}
/// `IoValidateDeviceIoControlAccess`: no request comes from a program.
extern "win64" fn no_access() -> u32 {
    DENIED
}
unsafe extern "win64" fn routine_address(name: *const u8) -> u64 {
    kernel::routine(name, find)
}

pub fn find(name: &str) -> Option<u64> {
    let f = match name {
        "KeQueryPriorityThread" => super::threads::priority as *const () as usize,
        "KeSetPriorityThread" => super::threads::change_priority as *const () as usize,
        "ZwQueryInformationThread" => super::threads::query as *const () as usize,
        "ZwSetInformationThread" => super::threads::set as *const () as usize,
        "IoForwardIrpSynchronously" => super::forward::forward as *const () as usize,
        "ZwLoadDriver" => load as *const () as usize,
        "ZwUnloadDriver" => super::unload::unload as *const () as usize,
        "IoGetDeviceObjectPointer" => open as *const () as usize,
        "IoBuildDeviceIoControlRequest" => build as *const () as usize,
        "IofCallDriver" => send as *const () as usize,
        "MmGetSystemRoutineAddress" => routine_address as *const () as usize,
        "IoCreateDeviceSecure" => new_device as *const () as usize,
        "IoValidateDeviceIoControlAccess" => no_access as *const () as usize,
        "IoEnumerateDeviceObjectList" => pcilist::all as *const () as usize,
        "IoGetAttachedDeviceReference" => super::stack::top_reference as *const () as usize,
        "IoGetAttachedDevice" => super::stack::topmost as *const () as usize,
        "IoGetDeviceAttachmentBaseRef" => super::stack::base_reference as *const () as usize,
        "IoGetLowerDeviceObject" => super::stack::lower_reference as *const () as usize,
        "IoGetDeviceProperty" => pcilist::property as *const () as usize,
        "PoRegisterPowerSettingCallback" => super::settings::register as *const () as usize,
        "PoUnregisterPowerSettingCallback" => super::settings::unregister as *const () as usize,
        "ZwPowerInformation" => super::settings::information as *const () as usize,
        _ => return {
            return executive::events::find(name)
                .or_else(|| keys::find(name))
                .or_else(|| tokens::find(name))
                .or_else(|| errorlog::find(name))
                .or_else(|| super::super::etw::find(name))
                .or_else(|| kernel::find(name))
                .or_else(|| executive::find(name))
                .or_else(|| wdm::find(name))
                .or_else(|| guards::find(name))
        }
    };
    Some(f as u64)
}
