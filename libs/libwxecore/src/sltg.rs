//! Bounded metadata reader for classic Win32 SLTG libraries. No COM activation,
//! loading external references, or conversion of metadata into callable code.
use alloc::vec::Vec;

#[derive(Debug)]
pub struct TypeInfo<'a> {
    pub name: &'a str,
    /// Published TYPEKIND. A dual interface publishes TKIND_DISPATCH (4).
    pub kind: u8,
    pub flags: u16,
    pub vtable_slots: u16,
    /// Declared methods only. Inherited slots retain their original indices.
    pub methods: Vec<Method<'a>>,
}

#[derive(Debug)]
pub struct Method<'a> {
    pub name: &'a str,
    pub slot: Option<u16>,
    pub dispid: i32,
    pub invoke: u8,
    pub params: u8,
    pub callconv: u8,
    pub arguments: Vec<Param>,
    pub result: Param,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Param {
    /// Innermost VARTYPE, excluding explicit VT_PTR wrappers.
    pub vt: u16,
    pub pointers: u8,
    /// Automation PARAMFLAG bits. On the result, these are the descriptor
    /// flags from the library, not the direction of an additional argument.
    pub flags: u16,
    /// Win32 argument width, excluding "this". Unknown for by-value UDTs.
    /// On a return descriptor this is the equivalent argument width.
    pub stack_bytes: Option<u8>,
}

fn take<'a>(input: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (a, b) = input.split_at_checked(n)?;
    *input = b;
    Some(a)
}
fn word(data: &[u8], pos: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        data.get(pos..)?.get(..2)?.try_into().ok()?,
    ))
}
fn long(data: &[u8], pos: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        data.get(pos..)?.get(..4)?.try_into().ok()?,
    ))
}
fn string<'a>(input: &mut &'a [u8]) -> Option<&'a [u8]> {
    let n = word(take(input, 2)?, 0)?;
    take(input, if n == 0xffff { 0 } else { n as usize })
}
fn name(names: &[u8], off: u16) -> Option<&str> {
    if off == 0xffff {
        return None;
    }
    let bytes = names.get(off as usize..)?;
    let len = bytes.iter().take(1024).position(|&b| b == 0)?;
    if len == 0 || !bytes[..len].iter().all(|b| b.is_ascii_graphic()) {
        return None;
    }
    core::str::from_utf8(&bytes[..len]).ok()
}

/// Resolve a non-null IID (Windows GUID byte order) from a resource starting
/// with SLTG. Missing, unsupported and malformed entries all return None.
pub fn lookup<'a>(image: &'a [u8], iid: &[u8; 16]) -> Option<TypeInfo<'a>> {
    if image.get(..4)? != b"SLTG" || iid == &[0; 16] {
        return None;
    }
    let count = word(image, 4)?.checked_sub(1)? as usize;
    if !(2..=4096).contains(&count) {
        return None;
    }
    let mut index = word(image, 10)? as usize;
    let mut data = image.get(36..)?;
    let directory = take(&mut data, 8 * count)?;
    let keys = take(&mut data, word(image, 8)? as usize)?;
    if !keys.starts_with(b"\x01CompObj\0dir\0") || keys.len() != 13 + 11 * (count - 1) {
        return None;
    }
    take(&mut data, 9)?;
    // The linked list gives physical order. The directory itself is unsorted.
    let mut seen = alloc::vec![false;count];
    let mut blocks = Vec::with_capacity(count);
    for _ in 0..count {
        let i = index.checked_sub(1)?;
        if core::mem::replace(seen.get_mut(i)?, true) {
            return None;
        }
        let entry = directory.get(i * 8..)?;
        let key = word(entry, 4)? as usize;
        let size = long(entry, 0)? as usize;
        index = word(entry, 6)? as usize;
        let block = take(&mut data, size)?;
        if image.len() - data.len() > 16 * 1024 * 1024 {
            return None;
        }
        if key == 9 && index == 0 {
            blocks.push((&keys[9..12], block));
        } else {
            if key < 13 || (key - 13) % 11 != 0 || *keys.get(key + 10)? != 0 {
                return None;
            }
            blocks.push((&keys[key..key + 10], block));
        }
    }
    let (key, library) = blocks.pop()?;
    if index != 0 || key != b"dir" || word(library, 0)? != 0x51cc {
        return None;
    }
    let mut meta = library.get(6..)?;
    for _ in 0..3 {
        string(&mut meta)?;
    }
    if word(take(&mut meta, 34 + 64)?, 4)? != 1
        || word(take(&mut meta, 2)?, 0)? as usize != blocks.len()
    {
        return None;
    }
    let mut selected = None;
    for (key, block) in blocks {
        if string(&mut meta)? != key {
            return None;
        }
        string(&mut meta)?;
        let info = take(&mut meta, 6)?;
        take(&mut meta, word(info, 4)? as usize)?;
        take(&mut meta, 8)?;
        let guid = take(&mut meta, 16)?;
        let kind = word(take(&mut meta, 2)?, 0)?;
        if guid == iid {
            if selected.is_some() || kind > 7 {
                return None;
            }
            selected = Some((block, word(info, 2)?, kind as u8));
        }
    }
    let (block, offset, kind) = selected?;
    let jump = long(take(&mut meta, 4)?, 0)? as usize;
    if jump < library.len() - meta.len() {
        return None;
    }
    let table = library.get(jump..)?;
    let names = table.get(
        match word(table, 0)? {
            0xffff => 0x218,
            0x200 => 0x238,
            _ => return None,
        }..,
    )?;
    if word(block, 0)? != 0x501 {
        return None;
    }
    let flags = word(block, 26)? >> 3;
    let raw = *block.get(29)?;
    // A dual interface can be indexed by either its interface or dispatch view.
    let dual = raw == 3 && flags & 0x40 != 0;
    if kind != raw && !(kind == 4 && dual) {
        return None;
    }
    let mut info = TypeInfo {
        name: name(names, offset)?,
        kind: if dual { 4 } else { kind },
        flags,
        vtable_slots: 0,
        methods: Vec::new(),
    };
    if matches!(kind, 3 | 4) {
        let start = long(block, 10)? as usize;
        if start < 34 {
            return None;
        }
        let mut tail = block.get(start..)?;
        let len = long(take(&mut tail, 9)?, 5)? as usize;
        let body = take(&mut tail, len)?;
        let bytes = word(tail, 40)?;
        if bytes % 4 != 0 {
            return None;
        }
        info.vtable_slots = bytes / 4;
        info.methods = methods(body, tail, names, bytes)?;
    }
    Some(info)
}

fn methods<'a>(body: &[u8], tail: &[u8], names: &'a [u8], bytes: u16) -> Option<Vec<Method<'a>>> {
    let count = word(tail, 0)? as usize;
    if count > 2048 || count * 22 > body.len() {
        return None;
    }
    let mut next = word(tail, 8)?;
    let mut result = Vec::with_capacity(count);
    let mut slots = alloc::vec![false; bytes as usize / 4];
    let mut used = alloc::vec![false;body.len().min(65536)];
    for _ in 0..count {
        if next == 0xffff {
            return None;
        }
        let offset = next as usize;
        let f = body.get(offset..)?.get(..22)?;
        let size = if f[0] & 0x20 != 0 { 24 } else { 22 };
        let range = used.get_mut(offset..offset + size)?;
        if range.contains(&true) {
            return None;
        }
        range.fill(true);
        next = word(f, 2)?;
        let slot = match f[0] & !0x20 {
            0x4c => {
                let pos = word(f, 20)? & !1;
                if pos % 4 != 0
                    || pos >= bytes
                    || core::mem::replace(&mut slots[pos as usize / 4], true)
                {
                    return None;
                }
                Some(pos / 4)
            }
            0xcb | 0x8b => None,
            _ => return None,
        };
        let invoke = f[1] >> 4;
        if !matches!(invoke, 1 | 2 | 4 | 8) {
            return None;
        }
        let params = f[16] >> 3;
        let optional = (f[17] >> 1) & 63;
        if optional > params {
            return None;
        }
        let mut ret = if f[17] & 128 != 0 {
            &f[18..20]
        } else {
            body.get(word(f, 18)? as usize..)?
        };
        let mut args = if params == 0 {
            &[][..]
        } else {
            body.get(word(f, 14)? as usize..)?
        };
        let mut arguments = Vec::with_capacity(params as usize);
        for i in 0..params {
            // The low bit of each name reference selects inline vs offset type.
            let inline = word(take(&mut args, 2)?, 0)? & 1 != 0;
            let mut item = if inline {
                parameter(&mut args)?
            } else {
                let target = word(take(&mut args, 2)?, 0)?;
                parameter(&mut body.get(target as usize..)?)?
            };
            if item.vt == 24 && item.pointers == 0 {
                return None;
            }
            if i >= params - optional {
                item.flags |= 16
            }
            arguments.push(item);
        }
        result.push(Method {
            name: name(names, word(f, 4)?)?,
            slot,
            dispid: long(f, 6)? as i32,
            invoke,
            params,
            callconv: f[16] & 7,
            arguments,
            result: parameter(&mut ret)?,
        });
    }
    if count > 0 && next != 0xffff {
        return None;
    }
    Some(result)
}

fn parameter(input: &mut &[u8]) -> Option<Param> {
    let first = word(input, 0)?;
    let mut flags = match first >> 14 {
        0 => 1,
        1 => 2,
        2 => 3,
        _ => 0,
    };
    if first & 0x2000 != 0 {
        flags |= 4
    }
    if first & 128 != 0 {
        flags |= 8
    }
    let mut pointers = 0;
    for _ in 0..8 {
        let value = word(take(input, 2)?, 0)?;
        if value & 0xe00 == 0xe00 {
            pointers += 1
        }
        let vt = value & 63;
        let width = match vt {
            26 => {
                pointers += 1;
                continue;
            }
            29 => {
                take(input, 2)?;
                None
            }
            24 => Some(0),
            5..=7 | 20 | 21 => Some(8),
            12 | 14 => Some(16),
            2..=4 | 8..=11 | 13 | 16..=19 | 22 | 23 | 25 | 30 | 31 => Some(4),
            // Arrays need shape and element descriptors outside this subset.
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
