// SPDX-License-Identifier: MIT
//! Registry keys that a display driver makes. They last until the computer
//! stops. Every other key shows the settings of the package.
use super::super::{objects::unicode, storport::field, wdf, wdm};
use crate::sync::spinlock::Spinlock;
use alloc::{format, string::String, vec::Vec};
use core::sync::atomic::{AtomicU32, Ordering};

const OK: u32 = 0;
const INVALID: u32 = 0xc000_000d;
const NOT_FOUND: u32 = 0xc000_0034;
const NO_MEMORY: u32 = 0xc000_009a;
const NO_MORE: u32 = 0x8000_001a;
/// Handles of the keys here, far from those of files and of the package
const FIRST: u64 = 0x5e78_0000;
const STEP: u64 = 0x10;
const KEYS: usize = 256;
const VALUES: usize = 512;
/// Bytes of one value, and how often it may have more than 4096 until the restart
const LARGEST: u32 = 1 << 20;
const MOST_LARGE: u32 = 16;

type Values = Vec<(String, String)>;
struct Key {
    /// In small letters
    path: String,
    values: Values,
}
/// A key keeps its place, so its handle stays valid.
static LIST: Spinlock<Vec<Key>> = Spinlock::new(Vec::new());

fn index(handle: u64) -> Option<usize> {
    let at = handle.checked_sub(FIRST)?;
    (at % STEP == 0 && at / STEP < KEYS as u64).then_some((at / STEP) as usize)
}
fn handle(index: usize) -> u64 {
    FIRST + index as u64 * STEP
}
/// Full name of the key in OBJECT_ATTRIBUTES
unsafe fn path(attributes: *const u8) -> Option<String> {
    let name: *const u8 = field(attributes, 0x10);
    let name = if name.is_null() { String::new() } else { unicode(name) };
    let root: u64 = field(attributes, 0x08);
    let above = match index(root) {
        _ if root == 0 => return Some(name.to_ascii_lowercase()),
        Some(i) => LIST.lock().get(i)?.path.clone(),
        None => String::from("package"),
    };
    Some(format!("{}\\{}", above, name.trim_matches('\\')).to_ascii_lowercase())
}

unsafe extern "win64" fn open(out: *mut u64, _access: u32, attributes: *const u8) -> u32 {
    if out.is_null() {
        return INVALID;
    }
    let made = if attributes.is_null() { None } else { path(attributes) };
    let made = made.and_then(|p| LIST.lock().iter().position(|k| k.path == p));
    out.write(made.map_or(wdm::KEY, handle));
    OK
}
#[allow(clippy::too_many_arguments)]
unsafe extern "win64" fn create(
    out: *mut u64, _access: u32, attributes: *const u8, _index: u32, _class: u64, _options: u32, made: *mut u32,
) -> u32 {
    if out.is_null() || attributes.is_null() {
        return INVALID;
    }
    let Some(path) = path(attributes) else { return INVALID };
    let mut list = LIST.lock();
    let old = list.iter().position(|k| k.path == path);
    let at = match old {
        Some(i) => i,
        None if list.len() < KEYS => {
            list.push(Key { path, values: Vec::new() });
            list.len() - 1
        }
        None => return NO_MEMORY,
    };
    // The driver's memory is not touched while the list is taken.
    drop(list);
    out.write(handle(at));
    if !made.is_null() {
        made.write(if old.is_some() { 2 } else { 1 });
    }
    OK
}

/// The values of a key, those of the package for every handle not from here.
unsafe fn with<T>(key: u64, f: impl FnOnce(&mut Values) -> T) -> Option<T> {
    match index(key) {
        Some(i) => LIST.lock().get_mut(i).map(|k| f(&mut k.values)),
        None => Some(f(&mut *wdf::host().values.get())),
    }
}
unsafe extern "win64" fn query(
    key: u64, name: *const u8, class: u32, out: *mut u8, room: u32, used: *mut u32,
) -> u32 {
    let name = unicode(name);
    let find = |v: &mut Values| v.iter().find(|(k, _)| k.eq_ignore_ascii_case(&name)).map(|(_, t)| t.clone());
    match with(key, find).flatten() {
        Some(text) => wdm::show_value(&name, &text, class, out, room, used),
        None => NOT_FOUND,
    }
}
unsafe extern "win64" fn change(
    key: u64, name: *const u8, _index: u32, kind: u32, data: *const u8, bytes: u32,
) -> u32 {
    if bytes > LARGEST || (bytes != 0 && data.is_null()) {
        return INVALID;
    }
    if bytes > 4096 {
        // A driver keeps its record of an error of the card here.
        static LARGE: AtomicU32 = AtomicU32::new(0);
        if LARGE.fetch_add(1, Ordering::Relaxed) >= MOST_LARGE {
            return NO_MEMORY;
        }
        crate::serial_println!("NT display: value {} of kind {} with {} bytes", unicode(name), kind, bytes);
    }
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
    let name = unicode(name);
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
    let name = unicode(name);
    let gone = with(key, |values| {
        let at = values.iter().position(|(k, _)| k.eq_ignore_ascii_case(&name));
        at.map(|i| values.remove(i)).is_some()
    });
    if gone == Some(true) { OK } else { NOT_FOUND }
}
extern "win64" fn no_more() -> u32 {
    NO_MORE
}
extern "win64" fn done() -> u32 {
    OK
}

pub fn find(name: &str) -> Option<u64> {
    Some(match name {
        "ZwOpenKey" => open as *const () as u64,
        "ZwCreateKey" => create as *const () as u64,
        "ZwQueryValueKey" => query as *const () as u64,
        "ZwSetValueKey" => change as *const () as u64,
        "ZwDeleteValueKey" => remove as *const () as u64,
        "ZwEnumerateKey" | "ZwEnumerateValueKey" => no_more as *const () as u64,
        "ZwFlushKey" => done as *const () as u64,
        _ => return None,
    })
}
