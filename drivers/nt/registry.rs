// SPDX-License-Identifier: MIT
//! RTL registry table queries shared by NT drivers.
use super::{memory, storport::{field, set}, wdf::{self, call, host}};
use alloc::string::String;

const OK: u32 = 0;
const NOT_FOUND: u32 = 0xc000_0034;
const SMALL: u32 = 0xc000_0023;

unsafe fn wide_len(p: *const u16) -> usize {
    (0..1024).find(|i| p.add(*i).read_unaligned() == 0).unwrap_or(1024)
}
/// Several settings at once, into variables or through a routine
pub(super) unsafe extern "win64" fn query_values(
    relative: u32, path: u64, entry: *const u8, context: u64, _environment: u64,
) -> u32 {
    let snapshot = match host().parameters.rtl(relative, path) {
        Ok(values) => values,
        Err(status) => return status,
    };
    rows(entry, context, |row| {
        if row.name.is_null() || row.flags & 3 != 0 { return OK; }
        let wanted = match row.text() { Ok(name) => name, Err(status) => return status };
        let values = snapshot.as_ref().unwrap_or_else(|| &*host().values.get());
        let known = values.iter().find(|(k, _)| k.eq_ignore_ascii_case(&wanted)).map(|(_, v)| v.clone());
        row.deliver(&wanted, known.as_deref(), false)
    })
}

pub(super) struct Row {
    pub(super) routine: u64,
    pub(super) name: *const u16,
    pub(super) flags: u32,
    pub(super) target: u64,
    context: u64,
    default_kind: u32,
    default: *const u8,
    default_len: u32,
}

const INVALID: u32 = 0xc000_000d;
const TYPECHECK: u32 = 0x100;
const REQUIRED: u32 = 4;
const DIRECT: u32 = 0x20;

/// Copy each Win64 entry before invoking code that may change the table.
pub(super) unsafe fn rows(mut entry: *const u8, context: u64, mut visit: impl FnMut(Row) -> u32) -> u32 {
    if entry.is_null() { return INVALID; }
    loop {
        let (routine, name): (u64, *const u16) = (field(entry, 0), field(entry, 0x10));
        if routine == 0 && name.is_null() { return OK; }
        let row = Row {
            routine, name, context, flags: field(entry, 8), target: field(entry, 0x18),
            default_kind: field(entry, 0x20), default: field(entry, 0x28), default_len: field(entry, 0x30),
        };
        let status = visit(row);
        if status != OK { return status; }
        entry = entry.add(0x38);
    }
}

impl Row {
    /// Never select or delete a different value by truncating the name.
    pub(super) unsafe fn text(&self) -> Result<String, u32> {
        let mut units = alloc::vec::Vec::new();
        for i in 0..32768 {
            let unit = self.name.add(i).read_unaligned();
            if unit == 0 { return String::from_utf16(&units).map_err(|_| INVALID); }
            units.push(unit);
        }
        Err(INVALID)
    }

    pub(super) unsafe fn notify(&self, name: u64, kind: u32, data: u64, len: u32) -> u32 {
        let status = call!(self.routine, name, kind, data, len, self.context, self.target) as u32;
        if (status as i32) >= 0 { OK } else { status }
    }

    pub(super) unsafe fn deliver(&self, wanted: &str, known: Option<&str>, private: bool) -> u32 {
        let Self { routine, name, flags, target, default_kind, default, default_len, .. } = *self;
        if super::trace::on() {
            crate::serial_println!("NT driver: setting {:?}: {:?}", wanted, known);
        }
        let expected = default_kind >> 24;
        let default_kind = default_kind & 0xff_ffff;
        let (kind, data) = match known {
            Some(text) => wdf::setting(text),
            None if default_kind != 0 && !default.is_null() => {
                let len = match (default_len, default_kind) {
                    (0, 1 | 2) => {
                        let n = wide_len(default.cast());
                        if n == 1024 { return INVALID; }
                        (n + 1) * 2
                    }
                    (0, 4) => 4,
                    (len, _) => len as usize,
                };
                (default_kind, core::slice::from_raw_parts(default, len).to_vec())
            }
            None if flags & REQUIRED != 0 => return NOT_FOUND,
            None => return OK,
        };
        if private && flags & TYPECHECK != 0 && expected != kind {
            return 0xc000_0024; // STATUS_OBJECT_TYPE_MISMATCH
        }
        if flags & DIRECT == 0 {
            if routine == 0 { return OK; }
            return self.notify(name as u64, kind, data.as_ptr() as u64, data.len() as u32);
        }
        let out = target as *mut u8;
        if matches!(kind, 1 | 2) {
            // A counted text, whose memory the caller may leave to us
            let mut room = usize::from(field::<u16>(out, 2));
            let allocate = field::<u64>(out, 8) == 0;
            if private {
                if data.len() > u16::MAX as usize || (!allocate && data.len() > room) {
                    return SMALL;
                }
                if data.len() % 2 != 0 || !data.ends_with(&[0, 0]) { return INVALID; }
            }
            if allocate {
                let p = memory::allocate(data.len());
                if p.is_null() {
                    return 0xc000_009a;
                }
                room = data.len();
                set(out, 2, room as u16);
                set(out, 8, p as u64);
            }
            let len = data.len().min(room);
            field::<*mut u8>(out, 8).copy_from_nonoverlapping(data.as_ptr(), len);
            set(out, 0, len.saturating_sub(2) as u16);
        } else if data.len() <= 4 {
            out.copy_from_nonoverlapping(data.as_ptr(), data.len());
        } else {
            // A negative number at the target is the size of its memory.
            let room = field::<i32>(out, 0);
            if room < 0 && data.len() <= room.unsigned_abs() as usize {
                out.copy_from_nonoverlapping(data.as_ptr(), data.len());
            } else {
                return SMALL;
            }
        }
        OK
    }
}
