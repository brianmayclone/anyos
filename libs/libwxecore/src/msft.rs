// SPDX-License-Identifier: MIT
//! Read-only Win32 MSFT typelib metadata. Offsets in the segment directory
//! and member blocks are file-relative. Names, GUIDs and type descriptors
//! use offsets relative to their own segments.
use crate::sltg::{Method, Param, TypeInfo};
use alloc::vec::Vec;

fn word(data: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        data.get(offset..)?.get(..2)?.try_into().ok()?,
    ))
}

fn long(data: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        data.get(offset..)?.get(..4)?.try_into().ok()?,
    ))
}

fn name(names: &[u8], offset: u32) -> Option<&str> {
    if offset % 4 != 0 {
        return None;
    }
    let entry = names.get(offset as usize..)?;
    let bytes = entry.get(12..12 + *entry.get(8)? as usize)?;
    if bytes.is_empty() || !bytes.iter().all(u8::is_ascii_graphic) {
        return None;
    }
    core::str::from_utf8(bytes).ok()
}

/// Resolve a Windows-order GUID from the raw library or a TYPELIB resource
/// already extracted by the caller. Win64 layouts need different slot sizes.
pub fn lookup<'a>(image: &'a [u8], iid: &[u8; 16]) -> Option<TypeInfo<'a>> {
    if image.len() > 16 * 1024 * 1024
        || image.get(..4)? != b"MSFT"
        || long(image, 4)? != 0x0001_0002
        || *iid == [0; 16]
    {
        return None;
    }
    let format = long(image, 20)?;
    if format & 0xf != 1 {
        return None;
    }
    let count = long(image, 32)? as usize;
    if !(1..=4096).contains(&count) {
        return None;
    }
    // HELPDLL adds a string-table reference just before the type offsets.
    let index = 84 + if format & 0x100 != 0 { 4 } else { 0 };
    let directory = index + count * 4;
    let mut end = directory + 15 * 16;
    image.get(..end)?;
    let mut segments: [&[u8]; 15] = [&[]; 15];
    let mut ranges = [(0, 0); 15];
    for (i, section) in segments.iter_mut().enumerate() {
        let start = long(image, directory + i * 16)? as usize;
        let len = long(image, directory + i * 16 + 4)? as usize;
        if len == 0 {
            continue;
        }
        let stop = start.checked_add(len)?;
        if start < directory + 15 * 16
            || start % 4 != 0
            || ranges[..i].iter().any(|&(a, b)| start < b && a < stop)
        {
            return None;
        }
        *section = image.get(start..stop)?;
        ranges[i] = (start, stop);
        end = end.max(stop);
    }
    let (types, guids, names, descs) = (segments[0], segments[5], segments[7], segments[9]);
    if types.len() != count * 100 || guids.len() % 24 != 0 || descs.len() % 8 != 0 {
        return None;
    }
    let mut seen = alloc::vec![false;count];
    let mut selected = None;
    for i in 0..count {
        let off = long(image, index + i * 4)? as usize;
        if off % 100 != 0 || core::mem::replace(seen.get_mut(off / 100)?, true) {
            return None;
        }
        let ty = types.get(off..off + 100)?;
        let guid = long(ty, 44)?;
        if guid == u32::MAX {
            continue;
        }
        if guid % 24 != 0 {
            return None;
        }
        let record = guids.get(guid as usize..)?.get(..24)?;
        if &record[..16] == iid {
            if selected.is_some() || long(record, 16)? as usize != off {
                return None;
            }
            selected = Some(ty);
        }
    }
    let ty = selected?;
    let kind = (word(ty, 0)? & 15) as u8;
    if kind > 7 {
        return None;
    }
    let flags = word(ty, 48)?;
    let mut info = TypeInfo {
        name: name(names, long(ty, 52)?)?,
        kind: if kind == 3 && flags & 0x40 != 0 {
            4
        } else {
            kind
        },
        flags,
        vtable_slots: 0,
        methods: Vec::new(),
    };
    if matches!(kind, 3 | 4) {
        let size = word(ty, 78)?;
        if size % 4 != 0 {
            return None;
        }
        info.vtable_slots = size / 4;
        let funcs = word(ty, 24)? as usize;
        let vars = word(ty, 26)? as usize;
        if funcs > 2048 || vars > 2048 {
            return None;
        }
        if funcs != 0 {
            let start = long(ty, 4)? as usize;
            if start < end || start % 4 != 0 {
                return None;
            }
            info.methods = methods(
                image.get(start..)?,
                names,
                descs,
                funcs,
                funcs + vars,
                info.vtable_slots,
            )?;
        }
    }
    Some(info)
}

fn methods<'a>(
    data: &[u8],
    names: &'a [u8],
    descs: &[u8],
    funcs: usize,
    total: usize,
    slots: u16,
) -> Option<Vec<Method<'a>>> {
    let len = long(data, 0)? as usize;
    let (records, tables) = data.get(4..)?.split_at_checked(len)?;
    // Parallel arrays contain DISPIDs, name offsets and record offsets.
    let tables = tables.get(..total * 12)?;
    let mut out = Vec::with_capacity(funcs);
    let mut used = alloc::vec![false;slots as usize];
    let mut previous_end = 0;
    for i in 0..funcs {
        let offset = long(tables, (total * 2 + i) * 4)? as usize;
        if offset < previous_end || offset % 4 != 0 {
            return None;
        }
        let f = records.get(offset..)?;
        let length = word(f, 0)? as usize;
        if length % 4 != 0 || length < 24 || word(f, 2)? as usize != i {
            return None;
        }
        let f = f.get(..length)?;
        previous_end = offset + length;
        let fkccic = long(f, 16)?;
        let invoke = ((fkccic >> 3) & 15) as u8;
        if !matches!(invoke, 1 | 2 | 4 | 8) {
            return None;
        }
        let slot = match fkccic & 7 {
            0 | 1 => {
                // Bit zero marks a supplied offset. Validate alignment and
                // uniqueness after removing the marker.
                let pos = word(f, 12)? & !1;
                if pos % 4 != 0 || core::mem::replace(used.get_mut((pos / 4) as usize)?, true) {
                    return None;
                }
                Some(pos / 4)
            }
            4 => None, // FUNC_DISPATCH has no callable vtable entry.
            _ => return None,
        };
        let params = word(f, 20)? as usize;
        let optional = word(f, 22)? as usize;
        if params > 64 || optional > params {
            return None;
        }
        // Optional record fields and default-value offsets precede the
        // parameter triples, which always terminate the function record.
        let defaults = if fkccic & 0x1000 != 0 { params * 4 } else { 0 };
        let args = length.checked_sub(params * 12)?;
        if args < 24 + defaults {
            return None;
        }
        let mut arguments = Vec::with_capacity(params);
        for (index, p) in f[args..].chunks_exact(12).enumerate() {
            let mut flags = u16::try_from(long(p, 8)?).ok()?;
            if index >= params - optional {
                flags |= 16;
            }
            let arg = parameter(descs, long(p, 0)?, flags)?;
            if arg.vt == 24 && arg.pointers == 0 {
                return None;
            }
            arguments.push(arg);
        }
        let dispid = long(tables, i * 4)? as i32;
        let label = long(tables, (total + i) * 4)?;
        let method_name = if label == u32::MAX && matches!(invoke, 2 | 4 | 8) {
            let prev: &Method<'_> = out.last()?;
            if prev.dispid != dispid || !matches!(prev.invoke, 2 | 4 | 8) || prev.invoke == invoke {
                return None;
            }
            prev.name
        } else {
            name(names, label)?
        };
        out.push(Method {
            name: method_name,
            slot,
            dispid,
            invoke,
            params: params as u8,
            callconv: ((fkccic >> 8) & 15) as u8,
            arguments,
            result: parameter(descs, long(f, 4)?, 0)?,
        });
    }
    Some(out)
}

fn parameter(descs: &[u8], mut code: u32, flags: u16) -> Option<Param> {
    // The high bit selects an immediate VARTYPE. Otherwise follow a bounded
    // chain of VT_PTR descriptors. Cyclic chains exhaust the same budget.
    for pointers in 0..=8 {
        let vt = if code & 0x8000_0000 != 0 {
            code as u16
        } else {
            if code % 8 != 0 {
                return None;
            }
            let desc = descs.get(code as usize..)?.get(..8)?;
            let vt = word(desc, 0)?;
            if vt == 26 {
                code = long(desc, 4)?;
                continue;
            }
            vt
        };
        let width = match vt {
            24 => Some(0),
            5..=7 | 20 | 21 => Some(8),
            12 | 14 => Some(16),
            2..=4 | 8..=11 | 13 | 16..=19 | 22 | 23 | 25 | 30 | 31 => Some(4),
            29 if code & 0x8000_0000 == 0 => None,
            _ => return None,
        };
        return Some(Param {
            vt,
            pointers,
            flags,
            stack_bytes: if pointers > 0 { Some(4) } else { width },
        });
    }
    None
}
