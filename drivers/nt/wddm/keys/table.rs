// SPDX-License-Identifier: MIT
//! Registry table navigation stays relative to the original display key.
use super::*;
use registry::Row;

const SUBKEY: u32 = 1;
const TOPKEY: u32 = 2;
const REQUIRED: u32 = 4;
const NOVALUE: u32 = 8;
const NOEXPAND: u32 = 0x10;
const DIRECT: u32 = 0x20;
const DELETE: u32 = 0x40;
const TYPECHECK: u32 = 0x100;

fn child(root: u64, name: &str) -> Result<Option<u64>, u32> {
    if name.is_empty() || name.starts_with('\\') { return Err(INVALID); }
    let list = LIST.lock();
    let i = operations::live(&list, root)?;
    Ok(list.iter().position(|key| operations::descendant(&list[i].path, key)
        .is_some_and(|part| part.eq_ignore_ascii_case(name))).map(handle))
}

pub(super) unsafe fn read(root: u64, entry: *const u8, context: u64) -> u32 {
    if let Err(status) = operations::live(&LIST.lock(), root) { return status; }
    let mut current = Some(root);
    registry::rows(entry, context, |row| {
        let flags = row.flags;
        if flags & !(SUBKEY | TOPKEY | REQUIRED | NOVALUE | NOEXPAND | DIRECT | DELETE | TYPECHECK) != 0 {
            return UNSUPPORTED;
        }
        if flags & TOPKEY != 0 { current = Some(root); }
        if flags & SUBKEY != 0 {
            if row.name.is_null() || flags & !(SUBKEY | TOPKEY | REQUIRED) != 0 { return INVALID; }
            current = match row.text().and_then(|name| child(root, &name)) {
                Ok(None) if flags & REQUIRED != 0 => return NOT_FOUND,
                Ok(key) => key,
                Err(status) => return status,
            };
            return OK;
        }
        // A missing optional branch must never redirect writes to its parent.
        let Some(key) = current else { return OK };
        if flags & DIRECT != 0 {
            if row.target == 0 || row.routine != 0 || row.name.is_null() { return INVALID; }
        } else if row.routine == 0 || flags & TYPECHECK != 0 {
            return INVALID;
        }
        if flags & NOVALUE != 0 {
            if flags & (DIRECT | DELETE) != 0 { return INVALID; }
            if let Err(status) = operations::live(&LIST.lock(), key) { return status; }
            return callback_status(row.notify(row.name as u64, 0, 0, 0));
        }
        if row.name.is_null() {
            return enumerate(key, row);
        }
        match row.text() { Ok(name) => value(key, &row, &name, false), Err(status) => status }
    })
}

fn callback_status(status: u32) -> u32 {
    if status == TOO_SMALL { OK } else { status }
}

/// Snapshot names only. A callback can change later values and deleting
/// the current value must not skip the next one.
unsafe fn enumerate(key: u64, mut row: Row) -> u32 {
    let names: Vec<_> = {
        let list = LIST.lock();
        let i = match operations::live(&list, key) {
            Ok(i) => i,
            Err(status) => return status,
        };
        list[i].values.iter().map(|(name, _)| name.clone()).collect()
    };
    if names.is_empty() && row.flags & REQUIRED != 0 { return NOT_FOUND; }
    for name in names {
        let wide: Vec<_> = name.encode_utf16().chain([0]).collect();
        row.name = wide.as_ptr();
        let status = value(key, &row, &name, true);
        if status != OK { return status; }
    }
    OK
}

unsafe fn value(key: u64, row: &Row, name: &str, enumerating: bool) -> u32 {
    let known = {
        let list = LIST.lock();
        let i = match operations::live(&list, key) {
            Ok(i) => i,
            Err(status) => return status,
        };
        list[i].values.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.clone())
    };
    if known.is_none() && enumerating { return OK; }
    let status = row.deliver(name, known.as_deref(), true);
    if status != OK && row.flags & DIRECT == 0 { return callback_status(status); }
    if status == OK && known.is_some() && row.flags & DELETE != 0 {
        // The callback may have deleted or replaced the delivered value.
        let mut list = LIST.lock();
        let i = match operations::live(&list, key) {
            Ok(i) => i,
            Err(status) => return status,
        };
        let values = &mut list[i].values;
        if let Some(at) = values.iter().position(|(k, v)| {
            k.eq_ignore_ascii_case(name) && Some(v) == known.as_ref()
        }) {
            values.remove(at);
        }
    }
    status
}
