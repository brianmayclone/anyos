// SPDX-License-Identifier: MIT
//! Registry keys that a display driver makes. They last until the computer
//! stops. Every other key shows the settings of the package.
use super::super::{objects::unicode, parameters::PARAMETERS, registry, storport::field, system, wdf, wdm};
use crate::sync::spinlock::Spinlock;
use alloc::{format, string::String, vec::Vec};
use core::sync::atomic::{AtomicU32, Ordering};

#[path = "keys/operations.rs"]
mod operations;
#[path = "keys/table.rs"]
mod table;

const OK: u32 = 0;
const UNSUPPORTED: u32 = 0xc000_00bb;
const INVALID: u32 = 0xc000_000d;
const NOT_FOUND: u32 = 0xc000_0034;
const NO_MEMORY: u32 = 0xc000_009a;
const NO_MORE: u32 = 0x8000_001a;
/// Handles of the keys here, far from those of files and of the package
const FIRST: u64 = 0x5e78_0000;
const STEP: u64 = 0x10;
const KEYS: usize = 256;
// An internal root, separate from absolute Rtl paths and package keys.
const INTERFACES: &str = "interface";
const HARDWARE: &str = "hardware";
pub(super) const CLASS: &str = "{4d36e968-e325-11ce-bfc1-08002be10318}";
const DISPLAY_PATH: &str = r"\Registry\Machine\System\CurrentControlSet\Control\Class";
const DENIED: u32 = 0xc000_0022;
const VALUES: usize = 512;
/// Bytes of one value, and how often it may have more than 4096 until the restart
const LARGEST: u32 = 1 << 20;
const MOST_LARGE: u32 = 16;

type Values = Vec<(String, String)>;
struct Key {
    /// In small letters
    path: String,
    deleted: bool,
    /// The driver that made it, or 0 when another one may have its handle as well
    owner: usize,
    /// Nobody has its handle any more.
    free: bool,
    values: Values,
}
/// At most KEYS at once, including deleted ones. Handles encode the slot, so a slot is
/// only used again when the driver that had its handle has ended.
static LIST: Spinlock<Vec<Key>> = Spinlock::new(Vec::new());

fn index(handle: u64) -> Option<usize> {
    let at = handle.checked_sub(FIRST)?;
    (at % STEP == 0 && at / STEP < KEYS as u64).then_some((at / STEP) as usize)
}
fn handle(index: usize) -> u64 {
    FIRST + index as u64 * STEP
}
/// Copy the driver's OBJECT_ATTRIBUTES before taking the store lock.
unsafe fn parts(attributes: *const u8) -> (u64, String) {
    let name: *const u8 = field(attributes, 0x10);
    let name = if name.is_null() { String::new() } else { unicode(name) };
    (field(attributes, 0x08), name)
}

fn path(list: &[Key], (root, name): (u64, String)) -> Option<String> {
    let above = match index(root) {
        _ if root == 0 => {
            let path = name.to_ascii_lowercase();
            // Internal roots are only opened by the corresponding device API.
            return (!matches!(path.split('\\').next(), Some(INTERFACES | HARDWARE))).then_some(path);
        }
        Some(i) => list.get(i).filter(|k| !k.deleted)?.path.clone(),
        None => String::from("package"),
    };
    Some(format!("{}\\{}", above, name.trim_matches('\\')).to_ascii_lowercase())
}

/// The rights asked for, with the generic ones as those of a key
fn access_mask(out: *mut u64, access: u32) -> Result<u32, u32> {
    const KEY_ALL_ACCESS: u32 = 0x000f_003f;
    const WOW64_VIEWS: u32 = 0x0300;
    // GENERIC_READ, GENERIC_WRITE, GENERIC_EXECUTE and GENERIC_ALL
    const GENERIC: [(u32, u32); 4] =
        [(1 << 31, 0x0002_0019), (1 << 30, 0x0002_0006), (1 << 29, 0x0002_0019), (1 << 28, KEY_ALL_ACCESS)];
    let access = GENERIC.iter().fold(access, |all, (from, to)| {
        if all & from == 0 { all } else { all & !from | to }
    });
    if out.is_null() || access & !(KEY_ALL_ACCESS | WOW64_VIEWS) != 0
        || access & WOW64_VIEWS == WOW64_VIEWS
    {
        return Err(INVALID);
    }
    if access & WOW64_VIEWS != 0 {
        return Err(UNSUPPORTED);
    }
    Ok(access)
}

unsafe extern "win64" fn open_driver(
    driver: u64, kind: u32, access: u32, flags: u32, out: *mut u64,
) -> u32 {
    const KEY_READ: u32 = 0x0002_0019;
    if driver == 0 || flags != 0 || kind > 2 { return INVALID; }
    let access = match access_mask(out, access) {
        Ok(access) => access,
        Err(status) => return status,
    };
    if !wdf::host().parameters.owns(driver) {
        return INVALID;
    }
    // PersistentState and SharedPersistentState require storage across boots.
    if kind != 0 { return UNSUPPORTED; }
    if access & !KEY_READ != 0 { return DENIED; }
    // Every parameter handle can query and enumerate values.
    if access & 1 == 0 { return UNSUPPORTED; } // KEY_QUERY_VALUE
    out.write_unaligned(PARAMETERS);
    OK
}

pub(super) fn software_name(instance: usize) -> String {
    format!("{CLASS}\\{instance:04}")
}
pub(super) fn software_path(instance: usize) -> String {
    format!("{DISPLAY_PATH}\\{}", software_name(instance))
}

/// Like interface keys, these slots model one boot and have no per-open ACLs.
unsafe extern "win64" fn open_device(
    device: u64, kind: u32, access: u32, out: *mut u64,
) -> u32 {
    const DEVICE: u32 = 1;
    const DRIVER: u32 = 2;
    const PROFILE: u32 = 4;
    if let Err(status) = access_mask(out, access) { return status; }
    if device == 0 || !matches!(kind & !PROFILE, DEVICE | DRIVER) { return INVALID; }
    let Some((pdo, instance)) = super::pcilist::own_pdo() else { return INVALID };
    if device != pdo { return INVALID; }
    if kind & PROFILE != 0 { return UNSUPPORTED; }
    let path = if kind == DRIVER {
        software_path(instance).to_ascii_lowercase()
    } else {
        format!("{HARDWARE}\\{instance:04}")
    };
    let owner = system::owner();
    let package = &*wdf::host().values.get();
    let result = device_key(&mut LIST.lock(), path, owner, package);
    match result {
        Ok((key, _)) => {
            out.write_unaligned(key);
            OK
        }
        Err(status) => status,
    }
}

/// Both roots used to return the package itself. Seed each from the
/// current settings once, preserving subsequent writes and value deletions.
/// The driver domain serializes access to its package values.
fn device_key(list: &mut Vec<Key>, path: String, owner: usize, package: &Values) -> Result<(u64, bool), u32> {
    let (key, existed) = ensure(list, path, owner)?;
    if !existed {
        let i = index(key).ok_or(INVALID)?;
        list[i].values = package.clone();
    }
    Ok((key, existed))
}

/// Resolve the PCI identity before locking the registry. A relative path
/// can also name the instance. Check its full path with the parent locked.
fn candidate(name: &str) -> Option<String> {
    let leaf = name.trim_end_matches('\\').rsplit('\\').next()?;
    if leaf.len() < 4 || !leaf.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (_, instance) = super::pcilist::own_pdo()?;
    Some(software_path(instance).to_ascii_lowercase())
}

unsafe fn ensure_named(parts: (u64, String)) -> Result<(u64, bool), u32> {
    let owner = system::owner();
    let software = candidate(&parts.1).map(|name| (name, &*wdf::host().values.get()));
    let mut list = LIST.lock();
    let path = path(&list, parts).ok_or(INVALID)?;
    if let Some((_, values)) = software.filter(|(name, _)| *name == path) {
        return device_key(&mut list, path, owner, values);
    }
    ensure(&mut list, path, owner)
}

/// A named interface owns a volatile key in the same store as ZwCreateKey.
/// As with ZwOpenKey, a handle identifies a slot, with no per-open ACLs.
/// There are no separate WOW64 views in this store.
unsafe extern "win64" fn open_interface(link: *const u8, access: u32, out: *mut u64) -> u32 {
    if let Err(status) = access_mask(out, access) { return status; }
    // Resolve in the current domain before taking LIST. No driver buffers
    // are touched while the registry is locked.
    let id = match system::interface_id(link) {
        Ok(id) => id,
        Err(status) => return status,
    };
    let path = format!("{INTERFACES}\\{id:016x}");
    let result = ensure(&mut LIST.lock(), path, system::owner());
    let (key, _) = match result {
        Ok(pair) => pair,
        Err(status) => return status,
    };
    out.write_unaligned(key);
    OK
}

unsafe extern "win64" fn open(out: *mut u64, _access: u32, attributes: *const u8) -> u32 {
    if out.is_null() {
        return INVALID;
    }
    let key = if attributes.is_null() {
        wdm::KEY
    } else {
        let parts = parts(attributes);
        if parts.0 == PARAMETERS { return NOT_FOUND; }
        let owner = system::owner();
        let software = candidate(&parts.1).map(|name| (name, &*wdf::host().values.get()));
        let mut list = LIST.lock();
        let Some(path) = path(&list, parts) else { return INVALID };
        if let Some((_, values)) = software.filter(|(name, _)| *name == path) {
            match device_key(&mut list, path, owner, values) {
                Ok((key, _)) => key,
                Err(status) => return status,
            }
        } else {
            match list.iter().position(|k| !k.deleted && k.path == path) {
                Some(i) => taken(&mut list, i, owner),
                None if list.iter().any(|k| !k.free && k.path == path) => return NOT_FOUND,
                None if matches!(path.split('\\').next(), Some(INTERFACES | HARDWARE))
                    || path.starts_with(&format!("{DISPLAY_PATH}\\{CLASS}\\").to_ascii_lowercase()) => return NOT_FOUND,
                None => wdm::KEY,
            }
        }
    };
    out.write(key);
    OK
}
#[allow(clippy::too_many_arguments)]
unsafe extern "win64" fn create(
    out: *mut u64, _access: u32, attributes: *const u8, _index: u32, _class: u64, _options: u32, made: *mut u32,
) -> u32 {
    if out.is_null() || attributes.is_null() {
        return INVALID;
    }
    let parts = parts(attributes);
    if parts.0 == PARAMETERS { return DENIED; }
    let (key, existed) = match ensure_named(parts) {
        Ok(pair) => pair,
        Err(status) => return status,
    };
    out.write(key);
    if !made.is_null() {
        made.write(if existed { 2 } else { 1 });
    }
    OK
}

fn lookup(path: &str) -> Option<u64> {
    LIST.lock().iter().position(|k| !k.deleted && k.path == path).map(handle)
}

/// The handle of a key for this driver
fn taken(list: &mut [Key], i: usize, owner: usize) -> u64 {
    if list[i].owner != owner {
        list[i].owner = 0;
    }
    handle(i)
}

/// The roots of a device come from its package, which may be another one at the next start.
fn root(path: &str) -> bool {
    let software = || path.strip_prefix(&DISPLAY_PATH.to_ascii_lowercase())?.strip_prefix('\\')?.strip_prefix(CLASS)?.strip_prefix('\\');
    path.split('\\').next() == Some(HARDWARE) || software().is_some_and(|instance| !instance.contains('\\'))
}

/// The driver has ended. Its deleted keys, the roots of its device and the keys of its
/// interfaces, which get new numbers at the next start, make room. Every other key stays
/// until the computer stops.
pub(in super::super) fn end(owner: usize) {
    let mut gone = Vec::new();
    let mut list = LIST.lock();
    for key in list.iter_mut().filter(|k| owner != 0 && k.owner == owner) {
        if key.deleted || root(&key.path) || key.path.split('\\').next() == Some(INTERFACES) {
            (key.deleted, key.free, key.owner) = (true, true, 0);
            gone.push((core::mem::take(&mut key.path), core::mem::take(&mut key.values)));
        }
    }
    drop(list);
    drop(gone);
}

fn ensure(list: &mut Vec<Key>, path: String, owner: usize) -> Result<(u64, bool), u32> {
    let old = list.iter().position(|k| !k.deleted && k.path == path);
    let at = match old {
        Some(i) => i,
        None => {
            let new = Key { path, deleted: false, owner, free: false, values: Vec::new() };
            match list.iter().position(|k| k.free) {
                Some(i) => {
                    list[i] = new;
                    i
                }
                None if list.len() < KEYS => {
                    list.push(new);
                    list.len() - 1
                }
                None => return Err(NO_MEMORY),
            }
        }
    };
    Ok((taken(list, at, owner), old.is_some()))
}

/// Zw names in this model are ASCII. Reject other names instead of
/// substituting '?' and looking up a different key or value.
unsafe fn terminated(text: *const u16) -> Result<String, u32> {
    if text.is_null() {
        return Err(INVALID);
    }
    let mut name = String::new();
    for i in 0..32768 {
        match text.add(i).read_unaligned() {
            0 => return Ok(name),
            c @ 1..=127 => name.push(c as u8 as char),
            _ => return Err(UNSUPPORTED),
        }
    }
    Err(INVALID)
}

/// The display driver runs as the system. Keep the same flat, private key
/// space as ZwCreateKey. A package fallback from ZwOpenKey is not evidence
/// that a named key exists.
unsafe fn registry_path(relative: u32, text: *const u16) -> Result<String, u32> {
    let root = match relative {
        0 => "",
        1 => r"\registry\machine\system\currentcontrolset\services",
        2 => r"\registry\machine\system\currentcontrolset\control",
        3 => r"\registry\machine\software\microsoft\windows nt\currentversion",
        4 => r"\registry\machine\hardware\devicemap",
        5 => r"\registry\user\.default",
        _ => return Err(INVALID),
    };
    let mut name = terminated(text)?;
    name.make_ascii_lowercase();
    if relative == 0 {
        return if name.starts_with("\\registry\\") && name.len() > 10 { Ok(name) } else { Err(INVALID) };
    }
    let part = name.trim_start_matches('\\');
    if part.is_empty() { Ok(root.into()) } else { Ok(format!("{}\\{}", root, part)) }
}

unsafe extern "win64" fn rtl_create(relative: u32, text: *const u16) -> u32 {
    let path = match registry_path(relative, text) {
        Ok(path) => path,
        Err(status) => return status,
    };
    ensure_named((0, path)).map_or_else(|status| status, |_| OK)
}

unsafe fn existing(relative: u32, text: *const u16) -> Result<u64, u32> {
    let path = registry_path(relative, text)?;
    lookup(&path).ok_or(NOT_FOUND)
}

unsafe extern "win64" fn rtl_check(relative: u32, text: *const u16) -> u32 {
    existing(relative, text).map_or_else(|status| status, |_| OK)
}

unsafe extern "win64" fn rtl_delete(relative: u32, text: *const u16, value: *const u16) -> u32 {
    let key = match operations::target(relative, text) {
        Ok(key) => key,
        Err(status) => return status,
    };
    match terminated(value) {
        Ok(name) => remove_value(key, &name),
        Err(status) => status,
    }
}

/// The values of a key, those of the package for every handle not from here.
unsafe fn with<T>(key: u64, f: impl FnOnce(&mut Values) -> T) -> Option<T> {
    if key == PARAMETERS { return None; }
    match index(key) {
        Some(i) => LIST.lock().get_mut(i).filter(|k| !k.deleted).map(|k| f(&mut k.values)),
        None => Some(f(&mut *wdf::host().values.get())),
    }
}

/// Only the exact software root of this PDO shadows package settings.
/// Seed on first access just as ZwOpenKey does, including type checks.
unsafe fn software_handle(relative: u32, text: *const u16) -> Option<Result<u64, u32>> {
    const OPTIONAL: u32 = 0x8000_0000;
    let root = relative & !OPTIONAL;
    if !matches!(root, 0 | 2) { return None; }
    let path = registry_path(root, text).ok()?;
    if candidate(&path)? != path { return None; }
    let owner = system::owner();
    let package = &*wdf::host().values.get();
    Some(device_key(&mut LIST.lock(), path, owner, package).map(|(key, _)| key))
}

unsafe extern "win64" fn query_values(
    relative: u32, key: u64, entry: *const u8, context: u64, environment: u64,
) -> u32 {
    const HANDLE: u32 = 0x4000_0000;
    let selected = if relative & HANDLE != 0 {
        (key != wdm::KEY && key != PARAMETERS).then_some(Ok(key))
    } else {
        software_handle(relative, key as *const u16)
    };
    let key = match selected {
        Some(Ok(key)) => key,
        Some(Err(status)) => return status,
        None => return registry::query_values(relative, key, entry, context, environment),
    };
    table::read(key, entry, context)
}

unsafe extern "win64" fn query(
    key: u64, name: *const u8, class: u32, out: *mut u8, room: u32, used: *mut u32,
) -> u32 {
    let name = unicode(name);
    let find = |v: &Values| v.iter().find(|(k, _)| k.eq_ignore_ascii_case(&name)).map(|(_, t)| t.clone());
    let value = if key == PARAMETERS {
        wdf::host().parameters.read(find)
    } else {
        with(key, |v| find(v)).flatten()
    };
    match value {
        Some(text) => wdm::show_value(&name, &text, class, out, room, used),
        None => NOT_FOUND,
    }
}
unsafe extern "win64" fn change(
    key: u64, name: *const u8, _index: u32, kind: u32, data: *const u8, bytes: u32,
) -> u32 {
    if key == PARAMETERS { return DENIED; }
    change_value(key, unicode(name), kind, data, bytes)
}
unsafe fn change_value(key: u64, name: String, kind: u32, data: *const u8, bytes: u32) -> u32 {
    if bytes > LARGEST || (bytes != 0 && data.is_null()) {
        return INVALID;
    }
    if let Err(status) = reserve(&name, kind, bytes) { return status; }
    let raw: &[u8] = if bytes == 0 { &[] } else { core::slice::from_raw_parts(data, bytes as usize) };
    let text = match (kind, raw.len()) {
        (4, 4) => format!("{}", u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]])),
        (1 | 2, _) => {
            let units: Vec<u16> = raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            String::from_utf16_lossy(&units).trim_end_matches('\0').into()
        }
        _ => {
            let mut text = String::with_capacity(4 + raw.len() * 2);
            text.push_str("hex:");
            let digit = |n: u8| char::from(b"0123456789abcdef"[n as usize & 15]);
            raw.iter().for_each(|b| text.extend([digit(b >> 4), digit(*b)]));
            text
        }
    };
    put_value(key, name, text)
}

fn reserve(name: &str, kind: u32, bytes: u32) -> Result<(), u32> {
    if bytes > 4096 {
        // A driver keeps its record of an error of the card here.
        static LARGE: AtomicU32 = AtomicU32::new(0);
        if LARGE.fetch_add(1, Ordering::Relaxed) >= MOST_LARGE {
            return Err(NO_MEMORY);
        }
        crate::serial_println!("NT display: value {} of kind {} with {} bytes", name, kind, bytes);
    }
    Ok(())
}

unsafe fn put_value(key: u64, name: String, text: String) -> u32 {
    let put = |values: &mut Values| {
        match values.iter().position(|(k, _)| k.eq_ignore_ascii_case(&name)) {
            Some(i) => values[i].1 = text,
            None if values.len() < VALUES => values.push((name, text)),
            None => return NO_MEMORY,
        }
        OK
    };
    with(key, put).unwrap_or(INVALID)
}
unsafe extern "win64" fn remove(key: u64, name: *const u8) -> u32 {
    if key == PARAMETERS { return DENIED; }
    remove_value(key, &unicode(name))
}
unsafe fn remove_value(key: u64, name: &str) -> u32 {
    let gone = with(key, |values| {
        let at = values.iter().position(|(k, _)| k.eq_ignore_ascii_case(name));
        at.map(|i| values.remove(i)).is_some()
    });
    if gone == Some(true) { OK } else { NOT_FOUND }
}
const TOO_SMALL: u32 = 0xc000_0023;
const OVERFLOW: u32 = 0x8000_0005;

// A short buffer receives either no bytes or a complete header followed
// by as much of the name and data as fits. Never write into a driver's
// memory with the key list locked.
unsafe fn output(
    out: *mut u8, room: u32, used: *mut u32, header: &[u32], name: &[u8], pad: usize, data: &[u8],
) -> u32 {
    let size = core::mem::size_of_val(header);
    let total = size + name.len() + pad + data.len();
    used.write_unaligned(total as u32);
    if (room as usize) < size {
        return TOO_SMALL;
    }
    out.copy_from_nonoverlapping(header.as_ptr().cast(), size);
    let mut at = size;
    for part in [name, &[0u8; 8][..pad], data] {
        let n = part.len().min(room as usize - at);
        out.add(at).copy_from_nonoverlapping(part.as_ptr(), n);
        at += n;
    }
    if at == total { OK } else { OVERFLOW }
}

fn child(key: u64, nth: u32) -> Result<String, u32> {
    let list = LIST.lock();
    if key == PARAMETERS { return Err(NO_MORE); }
    let parent = if key == wdm::KEY {
        "package"
    } else {
        &list[operations::live(&list, key)?].path
    };
    list.iter().filter_map(|k| operations::descendant(parent, k))
        .filter(|name| !name.contains('\\'))
        .nth(nth as usize).map(String::from).ok_or(NO_MORE)
}

unsafe extern "win64" fn enumerate_key(
    key: u64, nth: u32, class: u32, out: *mut u8, room: u32, used: *mut u32,
) -> u32 {
    if used.is_null() || (room != 0 && out.is_null()) || class != 0 {
        return INVALID;
    }
    let name = match child(key, nth) {
        Ok(name) => name,
        Err(status) => return status,
    };
    let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
    // KEY_BASIC_INFORMATION. Volatile keys have no recorded write time.
    output(out, room, used, &[0, 0, 0, units.len() as u32], &units, 0, &[])
}

unsafe extern "win64" fn enumerate_value(
    key: u64, nth: u32, class: u32, out: *mut u8, room: u32, used: *mut u32,
) -> u32 {
    if used.is_null() || (room != 0 && out.is_null()) || class > 2 {
        return INVALID;
    }
    let item = if key == PARAMETERS {
        wdf::host().parameters.read(|v| v.get(nth as usize).cloned())
    } else if key == wdm::KEY {
        with(key, |v| v.get(nth as usize).cloned()).flatten()
    } else {
        let list = LIST.lock();
        let i = match operations::live(&list, key) {
            Ok(i) => i,
            Err(status) => return status,
        };
        list[i].values.get(nth as usize).cloned()
    };
    let Some((name, text)) = item else { return NO_MORE };
    let (kind, data) = wdf::setting(&text);
    let bytes = data.len() as u32;
    if class == 2 {
        return output(out, room, used, &[0, kind, bytes], &[], 0, &data);
    }
    let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let len = units.len() as u32;
    if class == 0 {
        return output(out, room, used, &[0, kind, len], &units, 0, &[]);
    }
    let head = 20 + units.len();
    let offset = head.next_multiple_of(8);
    output(out, room, used, &[0, kind, offset as u32, bytes, len], &units, offset - head, &data)
}

extern "win64" fn done() -> u32 {
    OK
}

pub fn find(name: &str) -> Option<u64> {
    Some(match name {
        "RtlQueryRegistryValues" | "RtlQueryRegistryValuesEx" => query_values as *const () as u64,
        "IoOpenDeviceRegistryKey" => open_device as *const () as u64,
        "IoOpenDriverRegistryKey" => open_driver as *const () as u64,
        "IoOpenDeviceInterfaceRegistryKey" => open_interface as *const () as u64,
        "ZwQueryKey" => operations::query_key as *const () as u64,
        "ZwDeleteKey" => operations::delete_key as *const () as u64,
        "RtlWriteRegistryValue" => operations::write as *const () as u64,
        "RtlCreateRegistryKey" => rtl_create as *const () as u64,
        "RtlCheckRegistryKey" => rtl_check as *const () as u64,
        "RtlDeleteRegistryValue" => rtl_delete as *const () as u64,
        "ZwOpenKey" => open as *const () as u64,
        "ZwCreateKey" => create as *const () as u64,
        "ZwQueryValueKey" => query as *const () as u64,
        "ZwSetValueKey" => change as *const () as u64,
        "ZwDeleteValueKey" => remove as *const () as u64,
        "ZwEnumerateKey" => enumerate_key as *const () as u64,
        "ZwEnumerateValueKey" => enumerate_value as *const () as u64,
        "ZwFlushKey" => done as *const () as u64,
        _ => return None,
    })
}
