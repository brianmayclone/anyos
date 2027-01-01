// SPDX-License-Identifier: MIT
//! Volatile device properties and power notifications within one NT driver domain.
//! Driver pointers are opaque identities. Never access caller buffers while locked.
use crate::sync::spinlock::Spinlock;
use alloc::{sync::Arc, vec::Vec};

const INVALID: u32 = 0xc000_000d;
const NOT_FOUND: u32 = 0xc000_0034;
const SMALL: u32 = 0xc000_0023;
const UNSUPPORTED: u32 = 0xc000_00bb;
const RESOURCES: u32 = 0xc000_009a;
const LIMIT: usize = 512;

type Device = (usize, u64);
type Key = [u8; 20]; // GUID and DEVPROPID
struct Value {
    device: Device,
    key: Key,
    locale: u32,
    kind: u32,
    bytes: Arc<[u8]>,
}
static VALUES: Spinlock<Vec<Value>> = Spinlock::new(Vec::new());
static POWER: Spinlock<Vec<(Device, u32)>> = Spinlock::new(Vec::new());

fn identity(device: u64) -> Option<Device> {
    Some((super::owner()?, device)).filter(|_| device != 0)
}
fn valid_locale(locale: u32) -> bool {
    !matches!(locale, 0x400 | 0x800) // LOCALE_USER_DEFAULT, LOCALE_SYSTEM_DEFAULT
}

pub(crate) fn forget(device: u64) {
    if let Some(id) = identity(device) {
        VALUES.lock().retain(|v| v.device != id);
        POWER.lock().retain(|(d, _)| *d != id);
    }
}

/// The driver has ended. It does not delete a device that it got from the system.
pub(crate) fn end(owner: usize) {
    VALUES.lock().retain(|v| v.device.0 != owner);
    POWER.lock().retain(|(d, _)| d.0 != owner);
}

/// PoSetPowerState reports the previous device state. It does not switch the hardware.
pub(crate) extern "win64" fn power_state(device: u64, kind: u32, state: u32) -> u32 {
    let Some(id) = identity(device) else { return 0 };
    if kind != 1 || !(1..=4).contains(&state) {
        return 0; // PowerDeviceUnspecified
    }
    let mut power = POWER.lock();
    if let Some(i) = power.iter().position(|(d, _)| *d == id) {
        return if state == 1 {
            power.swap_remove(i).1
        } else {
            core::mem::replace(&mut power[i].1, state)
        };
    }
    // Our devices start powered (D0). Only departures from D0 need space.
    if state != 1 {
        if power.len() == LIMIT || power.try_reserve(1).is_err() {
            return 0;
        }
        power.push((id, state));
    }
    1
}

#[allow(clippy::too_many_arguments)]
pub(crate) unsafe extern "win64" fn get_property(
    device: u64,
    key: *const Key,
    locale: u32,
    flags: u32,
    room: u32,
    out: *mut u8,
    used: *mut u32,
    kind: *mut u32,
) -> u32 {
    let Some(id) = identity(device) else {
        return INVALID;
    };
    if key.is_null()
        || !valid_locale(locale)
        || flags != 0
        || used.is_null()
        || kind.is_null()
        || (room != 0 && out.is_null())
    {
        return INVALID;
    }
    let key = key.read_unaligned();
    let value = {
        let values = VALUES.lock();
        // Since Windows 8, LOCALE_NEUTRAL has its own entry.
        values
            .iter()
            .find(|v| v.device == id && v.key == key && v.locale == locale)
            .map(|v| (v.kind, v.bytes.clone()))
    };
    let Some((ty, bytes)) = value else {
        return NOT_FOUND;
    };
    used.write_unaligned(bytes.len() as u32);
    if (room as usize) < bytes.len() {
        return SMALL;
    }
    if !bytes.is_empty() {
        out.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
    }
    kind.write_unaligned(ty);
    0
}

pub(crate) unsafe extern "win64" fn set_property(
    device: u64,
    key: *const Key,
    locale: u32,
    flags: u32,
    kind: u32,
    size: u32,
    data: *const u8,
) -> u32 {
    let Some(id) = identity(device) else {
        return INVALID;
    };
    if key.is_null() || !valid_locale(locale) || flags & !1 != 0 {
        return INVALID;
    }
    if flags != 0 {
        return UNSUPPORTED; // No persistent property store.
    }
    let key = key.read_unaligned();
    let matches = |v: &Value| v.device == id && v.key == key && v.locale == locale;
    if data.is_null() {
        if size != 0 {
            return INVALID;
        }
        VALUES.lock().retain(|v| !matches(v));
        return 0;
    }
    // Fixed-width integers, GUID, FILETIME, BOOLEAN, UTF-16 string and binary.
    let width = match kind {
        2 | 3 | 17 => 1,
        4 | 5 => 2,
        6 | 7 | 10 => 4,
        8 | 9 | 11 | 14 | 16 => 8,
        13 => 16,
        18 if size < 2 || size % 2 != 0 => return INVALID,
        18 | 0x1003 => size,
        _ => return UNSUPPORTED,
    };
    if size != width {
        return INVALID;
    }
    if size > 4096 {
        return RESOURCES;
    }
    let bytes: Arc<[u8]> = Arc::from(core::slice::from_raw_parts(data, size as usize));
    if kind == 18 && !bytes.ends_with(&[0, 0]) {
        return INVALID;
    }
    let mut values = VALUES.lock();
    if !values.iter().any(matches) && (values.len() == LIMIT || values.try_reserve(1).is_err()) {
        return RESOURCES;
    }
    values.retain(|v| !matches(v));
    values.push(Value {
        device: id,
        key,
        locale,
        kind,
        bytes,
    });
    0
}
