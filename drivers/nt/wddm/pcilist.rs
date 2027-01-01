// SPDX-License-Identifier: MIT
//! The devices of the PCI bus as a display driver finds them by name:
//! `\Device\NTPNP_PCI0000` and so on. A driver may read the configuration of
//! all of them, but write only that of its own card.
use super::super::{
    system::aliases::{pci_index, PCI_PREFIX as PREFIX},
    memory, objects,
    storport::{field, set},
    wdf,
};
use crate::{
    drivers::pci::{self, PciDevice},
    sync::spinlock::Spinlock,
};
use alloc::{boxed::Box, format, string::String, vec::Vec};

const OK: u32 = 0;
const INVALID: u32 = 0xc000_000d;
const TOO_SMALL: u32 = 0xc000_0023;
const NOT_FOUND: u32 = 0xc000_0034;
const UNSUPPORTED: u32 = 0xc000_00bb;
const NO_REQUEST: u32 = 0xc000_0010; // STATUS_INVALID_DEVICE_REQUEST

struct Entry {
    object: u64,
    /// The device of its driver above it
    top: u64,
    device: PciDevice,
}
/// One entry per device of the bus, in its order. They stay for good, because
/// drivers keep their addresses.
static LIST: Spinlock<Vec<Box<Entry>>> = Spinlock::new(Vec::new());

fn place(p: &PciDevice) -> (u8, u8, u8) {
    (p.bus, p.device, p.function)
}
/// The device object with this name
pub(super) fn open(name: &str) -> Option<u64> {
    let wanted = pci_index(name)?;
    fill();
    LIST.lock().get(wanted).map(|e| e.object)
}
/// The bus object and class instance. PCI order is fixed for the
/// lifetime of the list, including across driver restarts.
pub(super) fn of(p: &PciDevice) -> Option<(u64, usize)> {
    fill();
    let list = LIST.lock();
    list.iter().filter(|e| e.device.class_code == p.class_code).enumerate()
        .find(|(_, e)| place(&e.device) == place(p)).map(|(i, e)| (e.object, i))
}

pub(super) fn own_pdo() -> Option<(u64, usize)> {
    of(&wdf::host().device)
}
fn fill() {
    let mut list = LIST.lock();
    if list.is_empty() {
        let Some(driver) = (unsafe { bus_driver() }) else { return };
        let mut last = driver;
        for device in pci::devices() {
            let (object, top) = (memory::allocate(0x150), memory::allocate(0x150));
            if object.is_null() || top.is_null() {
                break;
            }
            unsafe {
                set(top, 0x00, 3u16);
                set(top, 0x02, 0x150u16);
                set(top, 0x04, 1u32);
                set(top, 0x08, driver);
                set(top, 0x48, 0x22u32);
                set(top, 0x4c, 2u8);
                set(object, 0x18, top as u64); // AttachedDevice
                set(object, 0x00, 3u16);
                set(object, 0x02, 0x150u16);
                set(object, 0x04, 1u32);
                set(object, 0x08, driver);
                set(object, 0x30, 0x1000u32); // DO_BUS_ENUMERATED_DEVICE
                set(object, 0x48, 0x22u32); // FILE_DEVICE_UNKNOWN
                set(object, 0x4c, 1u8);
                // The driver names its first device, each device the next one.
                set(last as *mut u8, if last == driver { 0x08 } else { 0x10 }, object as u64);
            }
            last = object as u64;
            list.push(Box::new(Entry { object: object as u64, top: top as u64, device }));
        }
    }
}
/// DRIVER_OBJECT of the PCI bus. All its entries lead to `dispatch`.
unsafe fn bus_driver() -> Option<u64> {
    let p = memory::allocate(0x150 + 0x50 + 32);
    if p.is_null() {
        return None;
    }
    let (extension, name) = (p.add(0x150), p.add(0x1a0));
    set(p, 0x00, 4u16);
    set(p, 0x02, 0x150u16);
    set(p, 0x30, extension as u64);
    set(extension, 0, p as u64);
    let units = "\\Driver\\pci".encode_utf16();
    let bytes = units.clone().count() * 2;
    units.enumerate().for_each(|(i, u)| set(name, i * 2, u));
    set(p, 0x38, bytes as u16);
    set(p, 0x3a, bytes as u16 + 2);
    set(p, 0x40, name as u64);
    for i in 0..28 {
        set(p, 0x70 + i * 8, dispatch as *const () as usize);
    }
    Some(p as u64)
}
/// A driver that calls the bus itself has already moved to its stack location.
unsafe extern "win64" fn dispatch(object: u64, irp: *mut u8) -> u32 {
    let stack: u64 = field(irp, 0xb8);
    let (status, bytes) = match firmware(object, irp, stack as *const u8) {
        Some(end) => end,
        None => request(object, stack as *const u8).unwrap_or((INVALID, 0)),
    };
    set(irp, 0xb8, stack + 0x48);
    super::port::finish(object, irp, status, bytes)
}
/// Name and device behind an object. Another object is the driver's own card.
fn behind(object: u64) -> (Option<usize>, PciDevice) {
    let list = LIST.lock();
    if let Some(i) = list.iter().position(|e| e.object == object || e.top == object) {
        return (Some(i), list[i].device.clone());
    }
    let own = wdf::host().device.clone();
    (list.iter().position(|e| place(&e.device) == place(&own)), own)
}

fn device_name(index: usize) -> String {
    format!("{PREFIX}{index:04X}")
}

/// A link must resolve to an actual bus object. Do not use the fallback
/// for unknown objects in behind(), which would name the caller's card.
pub(crate) fn pci_name(object: u64) -> Option<String> {
    let index = LIST.lock().iter().position(|e| e.object == object || e.top == object)?;
    (index <= 0xffff).then(|| device_name(index))
}

fn hardware(p: &PciDevice) -> String {
    let id = format!("PCI\\VEN_{:04X}&DEV_{:04X}", p.vendor_id, p.device_id);
    let exact = p.subsystem.map_or(String::new(), |[vendor, device]| {
        format!("{}&SUBSYS_{:04X}{:04X}&REV_{:02X}\0", id, device, vendor, p.revision_id)
    });
    format!("{}{}&REV_{:02X}\0{}\0\0", exact, id, p.revision_id, id)
}
/// `IoGetDeviceProperty`
pub(super) unsafe extern "win64" fn property(
    object: u64, kind: u32, room: u32, out: *mut u8, used: *mut u32,
) -> u32 {
    use super::keys::{CLASS, software_name};
    let (index, p) = behind(object);
    let own = place(&p) == place(&wdf::host().device);
    let text = match kind {
        5 if own => "Display\0".into(),
        6 if own => format!("{}\0", CLASS),
        7 if own => match own_pdo() {
            Some((_, n)) => format!("{}\0", software_name(n)),
            None => return NOT_FOUND,
        },
        // GUID_BUS_TYPE_PCI
        12 => {
            let mut id = [0; 16];
            id[..4].copy_from_slice(&0xc8eb_dfb0u32.to_le_bytes());
            id[4..6].copy_from_slice(&0xb510u16.to_le_bytes());
            id[6..8].copy_from_slice(&0x11d0u16.to_le_bytes());
            id[8..].copy_from_slice(&[0x80, 0xe5, 0x00, 0xa0, 0xc9, 0x25, 0x42, 0xe3]);
            return answer(&id, room, out, used);
        }
        // Installed
        18 if own => return answer(&0u32.to_le_bytes(), room, out, used),
        1 => hardware(&p),
        // DevicePropertyLocationInformation, in the words of Windows for PCI
        10 => format!("PCI bus {}, device {}, function {}\0", p.bus, p.device, p.function),
        11 => match index {
            Some(i) => device_name(i) + "\0",
            None => return NOT_FOUND,
        },
        15 => "PCI\0".into(),
        13 | 14 | 16 => {
            let value = match kind {
                13 => 5, // PCIBus
                14 => u32::from(p.bus),
                _ => u32::from(p.device) << 16 | u32::from(p.function),
            };
            return answer(&value.to_le_bytes(), room, out, used);
        }
        _ => {
            crate::serial_println!("NT display: device property {} is absent", kind);
            return NOT_FOUND;
        }
    };
    let bytes: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    answer(&bytes, room, out, used)
}
unsafe fn answer(bytes: &[u8], room: u32, out: *mut u8, used: *mut u32) -> u32 {
    if !used.is_null() {
        used.write(bytes.len() as u32);
    }
    if out.is_null() || (room as usize) < bytes.len() {
        return TOO_SMALL;
    }
    out.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
    OK
}

/// `IoEnumerateDeviceObjectList` for the driver of the bus
pub(super) unsafe extern "win64" fn all(driver: u64, out: *mut u64, bytes: u32, count: *mut u32) -> u32 {
    let list = LIST.lock();
    let known = list.first().is_some_and(|e| field::<u64>(e.object as *const u8, 0x08) == driver);
    if !known || count.is_null() {
        return INVALID;
    }
    count.write(list.len() as u32);
    if out.is_null() || (bytes as usize) < list.len() * 8 {
        return TOO_SMALL;
    }
    for (i, e) in list.iter().enumerate() {
        out.add(i).write(e.object);
    }
    OK
}

/// `IoGetAttachedDeviceReference`. References are not counted.
pub(super) extern "win64" fn topmost(object: u64) -> u64 {
    LIST.lock().iter().find(|e| e.object == object).map_or(object, |e| e.top)
}
/// `IoGetDeviceAttachmentBaseRef`
pub(super) extern "win64" fn lowest(object: u64) -> u64 {
    LIST.lock().iter().find(|e| e.top == object).map_or(object, |e| e.object)
}

/// A request to one of these devices, or `None` for another object. `stack` is
/// the stack location with the parameters.
pub(super) unsafe fn request(object: u64, stack: *const u8) -> Option<(u32, u64)> {
    let entry = {
        let list = LIST.lock();
        let entry = list.iter().find(|e| e.object == object || e.top == object)?;
        &**entry as *const Entry as u64
    };
    let kind: u16 = field(stack, 0);
    let status = match kind {
        // IRP_MJ_PNP with IRP_MN_QUERY_INTERFACE
        0x081b => interface(entry, field(stack, 0x08), field(stack, 0x18), field(stack, 0x10), field(stack, 0x12)),
        // IRP_MN_READ_CONFIG
        0x0f1b => {
            let (space, out): (u32, *mut u8) = (field(stack, 0x08), field(stack, 0x10));
            let (at, bytes): (u32, u32) = (field(stack, 0x18), field(stack, 0x20));
            if space != 0 || out.is_null() || at >= 256 || bytes == 0 {
                INVALID
            } else {
                let read = get(entry, 0, out, at, bytes);
                return Some((OK, u64::from(read)));
            }
        }
        // IRP_MN_QUERY_CAPABILITIES
        0x091b => capabilities(entry, field(stack, 0x08)),
        0x000e => control(field(stack, 0x18)),
        _ => {
            crate::serial_println!("NT display: request {:#x} to a PCI device is not supported", kind);
            UNSUPPORTED
        }
    };
    Some((status, 0))
}
/// Unlike a direct call, a forwarded IRP must name a bus device. Firmware
/// dispatch alone would treat unknown targets as the driver's own card.
pub(super) fn known_target(object: u64) -> bool {
    LIST.lock().iter().any(|e| e.object == object || e.top == object)
}
/// Requests with a number. Those for ACPI go to `firmware`.
fn control(code: u32) -> u32 {
    crate::serial_println!("NT display: request {:#x} to a device is not supported", code);
    UNSUPPORTED
}
/// A request for a method of the firmware: its status and the bytes of the result.
/// Only for the driver's own card, others are as if the firmware did not name them.
pub(super) unsafe fn firmware(object: u64, irp: *mut u8, stack: *const u8) -> Option<(u32, u64)> {
    // IRP_MJ_DEVICE_CONTROL
    if field::<u8>(stack, 0) != 0x0e || field::<u32>(stack, 0x18) >> 16 != 0x32 {
        return None;
    }
    let (_, p) = behind(object);
    if place(&p) != place(&wdf::host().device) {
        return Some((NO_REQUEST, 0));
    }
    // `build` leaves this byte empty.
    Some(super::acpi::request(&p, irp, stack, field::<u8>(irp, 0x47) == 0))
}
/// DEVICE_CAPABILITIES: on while the system runs, off in every other state.
unsafe fn capabilities(entry: u64, out: *mut u8) -> u32 {
    if out.is_null() || field::<u16>(out, 0) < 0x40 {
        return INVALID;
    }
    let p = &(*(entry as *const Entry)).device;
    let flags = super::relations::fixed_capabilities(field(out, 0x04));
    set(out, 0x04, flags);
    set(out, 0x08, u32::from(p.device) << 16 | u32::from(p.function));
    for state in 0..7 {
        // Working is the state 1 of the system and of the device.
        set(out, 0x10 + state * 4, [0u32, 1, 4, 4, 4, 4, 4][state]);
    }
    OK
}
/// BUS_INTERFACE_STANDARD of the PCI bus
unsafe fn interface(entry: u64, guid: *const u8, out: *mut u8, size: u16, version: u16) -> u32 {
    if guid.is_null() || out.is_null() {
        return INVALID;
    }
    // The common function checks the kind and fills in the rest.
    let status = wdf::bus_interface(guid, out, size, version);
    if status == OK {
        set(out, 0x08, entry);
        set(out, 0x30, put as *const () as usize);
        set(out, 0x38, get as *const () as usize);
    } else {
        let id: [u8; 16] = field(guid, 0);
        crate::serial_println!("NT display: interface {:02x?} is not there ({:#x})", id, status);
    }
    status
}
unsafe extern "win64" fn get(entry: u64, kind: u32, out: *mut u8, at: u32, bytes: u32) -> u32 {
    if kind != 0 {
        return 0;
    }
    objects::read_config(&(*(entry as *const Entry)).device, at, out, bytes)
}
unsafe extern "win64" fn put(entry: u64, kind: u32, from: *const u8, at: u32, bytes: u32) -> u32 {
    let p = &(*(entry as *const Entry)).device;
    if kind != 0 || place(p) != place(&wdf::host().device) {
        return 0;
    }
    objects::write_config(p, at, from, bytes)
}
