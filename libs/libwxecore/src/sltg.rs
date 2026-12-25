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
    let library = directory(image)?;
    let entry = library.find(iid)?;
    Some(decode(entry, library.names, &mut References::default())?.0)
}

struct Entry<'a> {
    block: &'a [u8],
    offset: u16,
    kind: u16,
    iid: [u8; 16],
}

struct Library<'a> {
    entries: Vec<Entry<'a>>,
    names: &'a [u8],
    identity: ([u8; 16], u16, u16),
    locale: u16,
    flags: u16,
}

/// Return the library GUID in Windows byte order and its major/minor
/// version. A null GUID cannot identify a registered type library.
pub fn library_id(image: &[u8]) -> Option<([u8; 16], u16, u16)> {
    let (id, major, minor, _) = library_summary(image)?;
    Some((id, major, minor))
}

pub(crate) fn library_summary(image: &[u8]) -> Option<([u8; 16], u16, u16, u32)> {
    let library = directory(image)?;
    let (id, major, minor) = library.identity;
    (id != [0; 16]).then_some((id, major, minor, library.entries.len() as u32))
}

/// What a registration needs to know about a library and its interfaces.
pub fn registration(image: &[u8]) -> Option<crate::typelib::Registration> {
    let library = directory(image)?;
    let (id, major, minor) = library.identity;
    let mut interfaces = Vec::new();
    for entry in &library.entries {
        if !matches!(entry.kind, 3 | 4) {
            continue;
        }
        let flags = word(entry.block, 26)? >> 3;
        let label = name(library.names, entry.offset)?;
        interfaces.extend(crate::typelib::marshaled(entry.iid, label, entry.kind, flags));
    }
    (id != [0; 16]).then_some(crate::typelib::Registration {
        id,
        major,
        minor,
        locale: library.locale.into(),
        flags: library.flags.into(),
        interfaces,
    })
}

impl<'a> Library<'a> {
    fn find(&self, iid: &[u8; 16]) -> Option<&Entry<'a>> {
        let mut matches = self.entries.iter().filter(|e| &e.iid == iid);
        let entry = matches.next()?;
        (matches.next().is_none() && entry.kind <= 7 && *iid != [0; 16]).then_some(entry)
    }
}

fn directory(image: &[u8]) -> Option<Library<'_>> {
    if image.get(..4)? != b"SLTG" {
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
    // The fixed library attributes follow three variable-length strings.
    // The version words precede the GUID, followed by 64 reserved bytes.
    let attrs = take(&mut meta, 34 + 64)?;
    if word(attrs, 4)? != 1 || word(take(&mut meta, 2)?, 0)? as usize != blocks.len() {
        return None;
    }
    let mut entries = Vec::with_capacity(blocks.len());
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
        entries.push(Entry {
            block,
            offset: word(info, 2)?,
            kind,
            iid: guid.try_into().ok()?,
        });
    }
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
    Some(Library {
        entries,
        names,
        identity: (
            attrs[18..34].try_into().ok()?,
            word(attrs, 14)?,
            word(attrs, 16)?,
        ),
        locale: word(attrs, 6)?,
        flags: word(attrs, 12)?,
    })
}

// Resolve only the requested edge. In particular an unrelated VT_USERDEFINED
// argument may be a record or enum and must not break retval lookup.
#[derive(Default)]
struct References {
    input: Option<(u8, usize)>,
    matches: Vec<(u16, u16)>,
}

fn decode<'a>(
    entry: &Entry<'a>,
    names: &'a [u8],
    refs: &mut References,
) -> Option<(TypeInfo<'a>, Option<u16>)> {
    let block = entry.block;
    let offset = entry.offset;
    let kind = u8::try_from(entry.kind).ok()?;
    let mut parent = None;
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
        info.methods = methods(body, tail, names, bytes, refs)?;
        // Local proxies require one unambiguous base. Keep plain lookup
        // usable for readers that only require the declared methods.
        if word(tail, 4)? == 1
            && word(tail, 12)? == 0
            && body.len() >= 22
            && word(body, 0)? == 0x4a
            && word(body, 2)? == 0xffff
        {
            parent = word(body, 10);
        }
    }
    Some((info, parent))
}

fn methods<'a>(
    body: &[u8],
    tail: &[u8],
    names: &'a [u8],
    bytes: u16,
    refs: &mut References,
) -> Option<Vec<Method<'a>>> {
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
            let mut href = None;
            let mut item = if inline {
                parameter(&mut args, &mut href)?
            } else {
                let target = word(take(&mut args, 2)?, 0)?;
                parameter(&mut body.get(target as usize..)?, &mut href)?
            };
            if item.vt == 24 && item.pointers == 0 {
                return None;
            }
            if i >= params - optional {
                item.flags |= 16
            }
            if let Some(slot) = slot {
                let requested = match refs.input {
                    None => item.flags == 10 && item.pointers == 2,
                    Some((method, index)) => {
                        slot == u16::from(method)
                            && usize::from(i) == index
                            && item.flags == 1
                            && item.pointers == 1
                    }
                };
                if item.vt == 29 && requested {
                    refs.matches.push((slot, href?));
                }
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
            result: parameter(&mut ret, &mut None)?,
        });
    }
    if count > 0 && next != 0xffff {
        return None;
    }
    Some(result)
}

fn parameter(input: &mut &[u8], href: &mut Option<u16>) -> Option<Param> {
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
                *href = word(take(input, 2)?, 0);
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

/// A local reference is a directory index. The only external base understood
/// here is IUnknown or IDispatch from stdole32. Never open an imported file.
#[derive(Debug, PartialEq, Eq)]
enum Reference {
    Local(usize),
    Standard(u8),
}

fn reference(block: &[u8], names: &[u8], index: u16) -> Option<Reference> {
    let start = long(block, 2)? as usize;
    let end = long(block, 10)? as usize;
    let table = block.get(start..end)?;
    if start < 34 || *table.first()? != 0xdf {
        return None;
    }
    let bytes = long(table, 68)? as usize;
    if bytes > 4096 * 8 || bytes % 8 != 0 || index as usize >= bytes / 8 {
        return None;
    }
    let mut strings = table.get(79 + bytes..)?;
    let mut selected = None;
    for i in 0..bytes / 8 {
        let value = string(&mut strings)?;
        if i == index as usize {
            selected = Some(value);
        }
    }
    if strings != [0xdf] {
        return None;
    }
    let text = core::str::from_utf8(selected?).ok()?;
    let (a, b) = text.strip_prefix(r"*\R")?.split_once("*#")?;
    let hex = |s: &str| {
        if s.len() > 4 || !s.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        u16::from_str_radix(s, 16).ok()
    };
    let library = hex(a)?;
    let number = hex(b)?;
    if library == 0xffff {
        return Some(Reference::Local(number as usize));
    }
    let expected = br"*\G{00020430-0000-0000-C000-000000000046}#1.0#";
    let import = names.get(library as usize..)?.get(..expected.len())?;
    if !import.eq_ignore_ascii_case(expected) {
        return None;
    }
    match number {
        3 => Some(Reference::Standard(3)),
        4 => Some(Reference::Standard(7)),
        _ => None,
    }
}

pub struct Local<'a> {
    pub info: TypeInfo<'a>,
    pub first: u8,
    pub results: Vec<(u16, [u8; 16])>,
}

impl<'a> Library<'a> {
    fn interface(&self, index: usize) -> Option<&Entry<'a>> {
        let target = self.entries.get(index)?;
        let typ = self.find(&target.iid)?;
        if !matches!(typ.kind, 3 | 4) || word(typ.block, 0)? != 0x501 || *typ.block.get(29)? != 3 {
            return None;
        }
        Some(typ)
    }
}

/// Flatten only the local vtable, leaving process-wire lookup unchanged.
/// Validate every link and slot range before combining declarations.
pub fn lookup_local<'a>(image: &'a [u8], iid: &[u8; 16]) -> Option<Local<'a>> {
    resolve_local(image, iid, None)
}

/// Resolve a required [in] interface pointer by vtable slot and zero-based
/// declaration index. The reference belongs to the declaring interface's
/// block even when the requested slot is inherited.
pub fn parameter_iid(image: &[u8], iid: &[u8; 16], slot: u8, index: usize) -> Option<[u8; 16]> {
    let local = resolve_local(image, iid, Some((slot, index)))?;
    match local.results.as_slice() {
        [(_, target)] => Some(*target),
        _ => None,
    }
}

fn resolve_local<'a>(
    image: &'a [u8],
    iid: &[u8; 16],
    input: Option<(u8, usize)>,
) -> Option<Local<'a>> {
    let library = directory(image)?;
    let mut entry = library.find(iid)?;
    let mut seen = Vec::new();
    let mut results = Vec::new();
    let mut combined: Option<TypeInfo<'a>> = None;
    let mut expected = None;
    loop {
        if seen.len() >= 16 || seen.contains(&entry.iid) {
            return None;
        }
        seen.push(entry.iid);
        let mut refs = References {
            input,
            matches: Vec::new(),
        };
        let (info, base) = decode(entry, library.names, &mut refs)?;
        let slots = info.vtable_slots;
        let first = (slots as usize).checked_sub(info.methods.len())?;
        if slots > 64
            || first < 3
            || expected.is_some_and(|x| x != slots as usize)
            || info
                .methods
                .iter()
                .any(|m| m.slot.is_none_or(|s| (s as usize) < first))
        {
            return None;
        }
        for (slot, href) in refs.matches {
            if href % 4 != 0 {
                return None;
            }
            let Reference::Local(index) = reference(entry.block, library.names, href / 4)? else {
                return None;
            };
            results.push((slot, library.interface(index)?.iid));
        }
        if let Some(shape) = combined.as_mut() {
            shape.methods.extend(info.methods);
        } else {
            combined = Some(info);
        }
        match reference(entry.block, library.names, base?)? {
            Reference::Standard(start) => {
                if first != start as usize {
                    return None;
                }
                let mut info = combined?;
                info.methods.sort_unstable_by_key(|m| m.slot);
                results.sort_unstable_by_key(|p| p.0);
                return Some(Local {
                    info,
                    first: start,
                    results,
                });
            }
            Reference::Local(index) => {
                entry = library.interface(index)?;
                expected = Some(first);
            }
        }
    }
}

#[cfg(test)]
mod reference_tests {
    use super::*;

    fn block(value: &[u8]) -> Vec<u8> {
        let mut b = alloc::vec![0; 34 + 79 + 8];
        b[2..6].copy_from_slice(&34u32.to_le_bytes());
        b[34] = 0xdf;
        b[34 + 68] = 8;
        b.extend_from_slice(&(value.len() as u16).to_le_bytes());
        b.extend_from_slice(value);
        b.push(0xdf);
        let n = b.len() as u32;
        b[10..14].copy_from_slice(&n.to_le_bytes());
        b
    }

    #[test]
    fn bounded_local_reference_table() {
        let b = block(br"*\Rffff*#6f");
        assert_eq!(reference(&b, &[], 0), Some(Reference::Local(111)));
        assert_eq!(reference(&b, &[], 1), None);
        for n in 0..b.len() {
            assert_eq!(reference(&b[..n], &[], 0), None);
        }
        let mut malformed = b.clone();
        malformed[34 + 68] = 9;
        assert_eq!(reference(&malformed, &[], 0), None);
        *malformed.last_mut().unwrap() = 0;
        malformed[34 + 68] = 8;
        assert_eq!(reference(&malformed, &[], 0), None);
        assert_eq!(reference(&block(br"*\Rffff*#-1"), &[], 0), None);
        assert_eq!(reference(&block(br"*\Rffff*#6f!"), &[], 0), None);
    }

    #[test]
    fn imports_require_a_recognized_standard_base() {
        let names = br"*\G{00020430-0000-0000-C000-000000000046}#1.0#";
        assert_eq!(
            reference(&block(br"*\R0*#3"), names, 0),
            Some(Reference::Standard(3))
        );
        assert_eq!(
            reference(&block(br"*\R0*#4"), names, 0),
            Some(Reference::Standard(7))
        );
        assert_eq!(reference(&block(br"*\R0*#2"), names, 0), None);
        assert_eq!(reference(&block(br"*\R1*#4"), names, 0), None);
        let mut foreign = *names;
        foreign[9] = b'9';
        assert_eq!(reference(&block(br"*\R0*#4"), &foreign, 0), None);
    }
}
