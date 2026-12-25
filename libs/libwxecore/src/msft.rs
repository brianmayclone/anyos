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
    resolve(image, iid, None)
}

/// What a user-defined type refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Interface([u8; 16]),
    Record,
    Other,
}

/// References from an interface to other interfaces.
#[derive(Default)]
struct Links {
    base: Option<[u8; 16]>,
    /// Interfaces behind typed results, by vtable slot.
    results: Vec<(u16, [u8; 16])>,
    /// User-defined types by vtable slot and argument.
    targets: Vec<(u16, u8, Target)>,
}

/// The complete table with inherited methods in slot order, and the type
/// behind every user-defined argument by slot and index.
pub fn lookup_apartment<'a>(
    image: &'a [u8],
    iid: &[u8; 16],
) -> Option<(TypeInfo<'a>, Vec<(u16, u8, Target)>)> {
    let mut links = Links::default();
    let mut info = resolve(image, iid, Some(&mut links))?;
    let mut targets = core::mem::take(&mut links.targets);
    for _ in 0..16 {
        let first = (info.vtable_slots as usize).checked_sub(info.methods.len())?;
        // The methods of IUnknown and IDispatch are known to every proxy.
        let dispatch = links.base == Some(IDISPATCH) || info.kind == 4 || info.flags & 0x1040 != 0;
        if first == 3 && links.base == Some(IUNKNOWN) || first == 7 && dispatch {
            info.methods.sort_unstable_by_key(|m| m.slot);
            return Some((info, targets));
        }
        let mut next = Links::default();
        let base = resolve(image, &links.base?, Some(&mut next))?;
        if first <= 3 || base.vtable_slots as usize != first {
            return None;
        }
        info.methods.extend(base.methods);
        info.flags |= base.flags & 0x1040;
        targets.extend(next.targets);
        links.base = next.base;
    }
    None
}

/// The complete table with inherited methods, and the interface behind every
/// typed result by vtable slot. Each base must end where its heir starts.
pub fn lookup_local<'a>(
    image: &'a [u8],
    iid: &[u8; 16],
) -> Option<(TypeInfo<'a>, Vec<(u16, [u8; 16])>)> {
    let mut links = Links::default();
    let mut info = resolve(image, iid, Some(&mut links))?;
    let mut results = links.results;
    for _ in 0..16 {
        let first = (info.vtable_slots as usize).checked_sub(info.methods.len())?;
        // IDispatch and IUnknown are described by their users. A table after
        // three slots needs IUnknown as its base or a contract known in full.
        if first <= 7 {
            let known = first == 7
                || first == 3
                    && (links.base == Some(IUNKNOWN)
                        || crate::automation_abi::service_provider(&info));
            if !known {
                return None;
            }
            info.methods.sort_unstable_by_key(|m| m.slot);
            results.sort_unstable_by_key(|r| r.0);
            return Some((info, results));
        }
        let mut next = Links::default();
        let base = resolve(image, &links.base?, Some(&mut next))?;
        if base.vtable_slots as usize != first {
            return None;
        }
        info.methods.extend(base.methods);
        results.extend(next.results);
        links.base = next.base;
    }
    None
}

fn resolve<'a>(
    image: &'a [u8],
    iid: &[u8; 16],
    links: Option<&mut Links>,
) -> Option<TypeInfo<'a>> {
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
    let refs = References {
        types,
        imports: segments[1],
        guids,
        descs,
    };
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
            let mut typed = Vec::new();
            let mut targets = Vec::new();
            info.methods = methods(
                image.get(start..)?,
                names,
                &refs,
                funcs,
                funcs + vars,
                info.vtable_slots,
                &mut typed,
                &mut targets,
            )?;
            if let Some(links) = links {
                links.targets = targets;
                for (slot, href) in typed {
                    links.results.push((slot, refs.interface(href)?));
                }
                links.base = refs.interface(long(ty, 84)?);
            }
        }
    }
    Some(info)
}

/// Identity, version and number of types, as in `sltg::library_summary`.
pub fn library_summary(image: &[u8]) -> Option<([u8; 16], u16, u16, u32)> {
    identity(image).filter(|&(_, _, _, count)| count != 0)
}

// A library may be empty, so that it only has a name.
fn identity(image: &[u8]) -> Option<([u8; 16], u16, u16, u32)> {
    if image.get(..4)? != b"MSFT" || long(image, 4)? != 0x0001_0002 {
        return None;
    }
    let count = long(image, 32)?;
    let index = 84 + if long(image, 20)? & 0x100 != 0 { 4 } else { 0 };
    if count > 4096 {
        return None;
    }
    let guids = index + count as usize * 4 + 5 * 16;
    let (start, len) = (long(image, guids)? as usize, long(image, guids + 4)? as usize);
    let segment = image.get(start..start.checked_add(len)?)?;
    let id: [u8; 16] = segment
        .get(long(image, 8)? as usize..)?
        .get(..16)?
        .try_into()
        .ok()?;
    (id != [0; 16]).then_some((id, word(image, 24)?, word(image, 26)?, count))
}

/// What a registration needs to know about a library and its interfaces.
pub fn registration(image: &[u8]) -> Option<crate::typelib::Registration> {
    let (id, major, minor, count) = identity(image)?;
    let index = 84 + if long(image, 20)? & 0x100 != 0 { 4 } else { 0 };
    let directory = index + count as usize * 4;
    let segment = |i: usize| {
        if count == 0 {
            return Some(&[][..]);
        }
        let start = long(image, directory + i * 16)? as usize;
        image.get(start..start.checked_add(long(image, directory + i * 16 + 4)? as usize)?)
    };
    let (types, guids, names) = (segment(0)?, segment(5)?, segment(7)?);
    let mut interfaces = Vec::new();
    for i in 0..count as usize {
        let ty = types.get(long(image, index + i * 4)? as usize..)?.get(..100)?;
        let (guid, kind, flags) = (long(ty, 44)?, word(ty, 0)? & 15, word(ty, 48)?);
        if guid == u32::MAX || !matches!(kind, 3 | 4) {
            continue;
        }
        let iid = guids.get(guid as usize..)?.get(..16)?.try_into().ok()?;
        interfaces.extend(crate::typelib::marshaled(iid, name(names, long(ty, 52)?)?, kind, flags));
    }
    Some(crate::typelib::Registration {
        id,
        major,
        minor,
        locale: long(image, 16)?,
        flags: long(image, 28)?,
        interfaces,
    })
}

fn methods<'a>(
    data: &[u8],
    names: &'a [u8],
    refs: &References<'_>,
    funcs: usize,
    total: usize,
    slots: u16,
    typed: &mut Vec<(u16, u32)>,
    targets: &mut Vec<(u16, u8, Target)>,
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
            let (arg, href) = refs.parameter(long(p, 0)?, flags)?;
            if let (29, Some(slot), Some(href)) = (arg.vt, slot, href) {
                targets.push((slot, index as u8, refs.target(href)));
            }
            // [out, retval] with a pointer to an interface pointer.
            if let (29, 2, 10, Some(slot), Some(href)) =
                (arg.vt, arg.pointers, arg.flags, slot, href)
            {
                typed.push((slot, href));
            }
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
            result: refs.parameter(long(f, 4)?, 0)?.0,
        });
    }
    Some(out)
}

/// The segments needed to follow a type reference.
struct References<'a> {
    types: &'a [u8],
    imports: &'a [u8],
    guids: &'a [u8],
    descs: &'a [u8],
}

const IUNKNOWN: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46];
const IDISPATCH: [u8; 16] = [0, 4, 2, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46];

/// OLE_COLOR of the standard library, an alias for a DWORD.
const OLE_COLOR: [u8; 16] = [
    0x01, 0x43, 0x50, 0x66, 0x0f, 0xbe, 0x1a, 0x10, 0x8b, 0xbb, 0x00, 0xaa, 0x00, 0x30, 0x0c, 0xab,
];

impl References<'_> {
    fn guid(&self, offset: u32) -> Option<[u8; 16]> {
        if offset % 24 != 0 {
            return None;
        }
        self.guids
            .get(offset as usize..)?
            .get(..16)?
            .try_into()
            .ok()
    }

    /// A type of this library, named by its offset.
    fn local(&self, href: u32) -> Option<&[u8]> {
        if href % 100 != 0 {
            return None;
        }
        self.types.get(href as usize..)?.get(..100)
    }

    /// The low bits mark a type of another library. Only a record with a GUID
    /// tells which one it is. Returns the kind and that GUID.
    fn imported(&self, href: u32) -> Option<(u32, [u8; 16])> {
        let offset = href as usize & !3;
        if offset % 12 != 0 {
            return None;
        }
        let import = self.imports.get(offset..)?.get(..12)?;
        let info = long(import, 0)?;
        if info & 0x1_0000 == 0 {
            return None;
        }
        Some((info >> 24 & 15, self.guid(long(import, 8)?)?))
    }

    fn target(&self, mut href: u32) -> Target {
        if let Some(iid) = self.interface(href) {
            return Target::Interface(iid);
        }
        for _ in 0..8 {
            let kind = if href & 3 == 0 {
                self.local(href).and_then(|ty| long(ty, 0))
            } else {
                // A record needs no GUID to be told from an interface.
                self.imports.get(href as usize & !3..).and_then(|i| long(i, 0)).map(|i| i >> 24)
            };
            match kind.map(|k| k & 15) {
                Some(1 | 7) => return Target::Record,
                // An alias: continue with the type it stands for.
                Some(6) if href & 3 == 0 => {
                    let code = self.local(href).and_then(|ty| long(ty, 84)).unwrap_or(u32::MAX);
                    let next = self.descs.get(code as usize..).and_then(|d| Some((word(d, 0)?, long(d, 4)?)));
                    match next {
                        Some((29, h)) => href = h,
                        _ => return Target::Other,
                    }
                }
                _ => return Target::Other,
            }
        }
        Target::Other
    }

    fn interface(&self, href: u32) -> Option<[u8; 16]> {
        let (kind, iid) = if href & 3 == 0 {
            let ty = self.local(href)?;
            (long(ty, 0)? & 15, self.guid(long(ty, 44)?)?)
        } else {
            self.imported(href)?
        };
        (matches!(kind, 3 | 4) && iid != [0; 16]).then_some(iid)
    }

    /// The VARTYPE that carries an enumeration or an alias of a simple type.
    fn simple(&self, mut href: u32) -> Option<u16> {
        for _ in 0..8 {
            if href & 3 != 0 {
                return match self.imported(href)? {
                    (0, _) => Some(3),
                    (6, OLE_COLOR) => Some(19),
                    _ => None,
                };
            }
            let ty = self.local(href)?;
            match long(ty, 0)? & 15 {
                0 => return Some(3),
                6 => {}
                _ => return None,
            }
            let code = long(ty, 84)?;
            if code & 0x8000_0000 != 0 {
                return Some(code as u16);
            }
            if code % 8 != 0 {
                return None;
            }
            let desc = self.descs.get(code as usize..)?.get(..8)?;
            if word(desc, 0)? != 29 {
                return None;
            }
            href = long(desc, 4)?;
        }
        None
    }

    /// The VARTYPE of an array: VT_ARRAY with the type of its elements, or
    /// without one if they have no simple type.
    fn array(&self, code: u32) -> u16 {
        let element = if code & 0x8000_0000 != 0 {
            Some(code as u16 & 0xfff)
        } else {
            self.descs
                .get(code as usize..)
                .and_then(|d| Some((word(d, 0)?, long(d, 4)?)))
                .and_then(|(vt, href)| if vt == 29 { self.simple(href) } else { None })
        };
        0x2000 | element.unwrap_or(0)
    }

    /// The second value is the reference of a user-defined type.
    fn parameter(&self, mut code: u32, flags: u16) -> Option<(Param, Option<u32>)> {
        // The high bit selects an immediate VARTYPE. Otherwise follow a bounded
        // chain of VT_PTR descriptors. Cyclic chains exhaust the same budget.
        let mut href = None;
        for pointers in 0..=8 {
            let vt = if code & 0x8000_0000 != 0 {
                code as u16
            } else {
                if code % 8 != 0 {
                    return None;
                }
                let desc = self.descs.get(code as usize..)?.get(..8)?;
                let vt = word(desc, 0)?;
                if vt == 26 {
                    code = long(desc, 4)?;
                    continue;
                }
                if vt == 29 {
                    href = Some(long(desc, 4)?);
                }
                if vt == 27 {
                    self.array(long(desc, 4)?)
                } else {
                    href.and_then(|h| self.simple(h)).unwrap_or(vt)
                }
            };
            let width = match vt {
                24 => Some(0),
                5..=7 | 20 | 21 => Some(8),
                12 | 14 => Some(16),
                0x2000..=0x2fff => Some(4),
                2..=4 | 8..=11 | 13 | 16..=19 | 22 | 23 | 25 | 30 | 31 => Some(4),
                29 if code & 0x8000_0000 == 0 => None,
                _ => return None,
            };
            let stack_bytes = if pointers > 0 { Some(4) } else { width };
            return Some((
                Param {
                    vt,
                    pointers,
                    flags,
                    stack_bytes,
                },
                href,
            ));
        }
        None
    }
}
