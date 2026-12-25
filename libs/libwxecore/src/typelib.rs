//! Read-only Automation metadata. Resolve a PE32 registration without loading
//! its executable or running any registration callbacks.
use alloc::{format, string::String, vec::Vec};

pub fn iid_text(b: &[u8; 16]) -> String {
    format!(
        "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        u16::from_le_bytes([b[4], b[5]]),
        u16::from_le_bytes([b[6], b[7]]),
        b[8],
        b[9],
        b[10],
        b[11],
        b[12],
        b[13],
        b[14],
        b[15]
    )
}

/// The registered part of a type library.
pub struct Registration {
    pub id: [u8; 16],
    pub major: u16,
    pub minor: u16,
    pub locale: u32,
    pub flags: u32,
    pub interfaces: Vec<Interface>,
}

/// An interface that a marshaler of type libraries serves.
pub struct Interface {
    pub iid: [u8; 16],
    pub name: String,
    /// Callable through IDispatch only.
    pub dispatch: bool,
}

/// Interfaces without automation types bring their own proxy.
pub(crate) fn marshaled(iid: [u8; 16], name: &str, kind: u16, flags: u16) -> Option<Interface> {
    let dual = flags & 0x40 != 0;
    let served = kind == 4 || dual || flags & 0x100 != 0;
    (served && iid != [0; 16]).then(|| Interface { iid, name: name.into(), dispatch: kind == 4 && !dual })
}

/// Read a library, or the first one inside a program file.
pub fn registration(file: &[u8]) -> Option<Registration> {
    let image = if file.starts_with(b"MZ") { resource(file)? } else { file };
    crate::msft::registration(image).or_else(|| crate::sltg::registration(image))
}

fn guid(s: &str) -> bool {
    s.len() == 38
        && s.bytes().enumerate().all(|(i, b)| match i {
            0 => b == b'{',
            37 => b == b'}',
            9 | 14 | 19 | 24 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

/// The caller supplies the merged 32-bit HKCR view and owns path resolution.
/// Restrict lookup to the universal Automation marshaler and neutral locale.
pub fn registered_path(
    iid: &str,
    mut query: impl FnMut(&str, &str) -> Option<String>,
) -> Option<String> {
    if !guid(iid) {
        return None;
    }
    let base = format!(r"Interface\{iid}");
    let proxy = query(&format!(r"{base}\ProxyStubClsid32"), "")?;
    if !proxy.eq_ignore_ascii_case("{00020424-0000-0000-C000-000000000046}") {
        return None;
    }
    let link = format!(r"{base}\TypeLib");
    let id = query(&link, "")?;
    let version = query(&link, "Version")?;
    let (a, b) = version.split_once('.')?;
    if !guid(&id)
        || ![a, b]
            .iter()
            .all(|s| !s.is_empty() && s.len() <= 4 && s.bytes().all(|c| c.is_ascii_hexdigit()))
    {
        return None;
    }
    let path = query(&format!(r"TypeLib\{id}\{version}\0\win32"), "")?;
    (!path.is_empty() && !path.contains('\0')).then_some(path)
}

fn word(b: &[u8], i: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(i..)?.get(..2)?.try_into().ok()?) as usize)
}
fn long(b: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(i..)?.get(..4)?.try_into().ok()?) as usize)
}

fn section<'a>(image: &'a [u8], sections: &[u8], rva: usize, len: usize) -> Option<&'a [u8]> {
    for s in sections.chunks_exact(40) {
        let Some(delta) = rva.checked_sub(long(s, 12)?) else {
            continue;
        };
        if delta.checked_add(len)? > long(s, 16)? {
            continue;
        }
        let offset = long(s, 20)?.checked_add(delta)?;
        return image.get(offset..)?.get(..len);
    }
    None
}

fn entries(root: &[u8], off: usize) -> Option<core::slice::ChunksExact<'_, u8>> {
    let dir = root.get(off..)?;
    let count = word(dir, 12)? + word(dir, 14)?;
    Some(dir.get(16..16 + count * 8)?.chunks_exact(8))
}

const FLAG: usize = 1 << 31;
/// Read the default TYPELIB/1 resource. Prefer neutral language, otherwise
/// use the first numeric language in the resource directory.
pub fn resource(image: &[u8]) -> Option<&[u8]> {
    if !image.starts_with(b"MZ") {
        return None;
    }
    let pe = image.get(long(image, 0x3c)?..)?;
    if !pe.starts_with(b"PE\0\0") {
        return None;
    }
    let count = word(pe, 6)?;
    if !(1..=96).contains(&count) {
        return None;
    }
    let size = word(pe, 20)?;
    let opt = pe.get(24..24 + size)?;
    let dirs = match word(opt, 0)? {
        0x10b => 96,
        0x20b => 112,
        _ => return None,
    };
    if long(opt, dirs - 4)? < 3 {
        return None;
    }
    let sections = pe.get(24 + size..)?.get(..count * 40)?;
    let root = section(
        image,
        sections,
        long(opt, dirs + 16)?,
        long(opt, dirs + 20)?,
    )?;
    let kind = entries(root, 0)?.find_map(|e| {
        let name = root.get(long(e, 0)?.checked_sub(FLAG)?..)?;
        if word(name, 0)? != 7
            || !b"TYPELIB"
                .iter()
                .enumerate()
                .all(|(i, c)| word(name, 2 + i * 2) == Some(*c as usize))
        {
            return None;
        }
        long(e, 4)?.checked_sub(FLAG)
    })?;
    let id = entries(root, kind)?.find(|e| long(e, 0) == Some(1))?;
    let lang = entries(root, long(id, 4)?.checked_sub(FLAG)?)?
        .filter(|e| matches!(long(e, 0), Some(0..=65535)))
        .min_by_key(|e| long(e, 0))?;
    let data = root.get(long(lang, 4)?..)?.get(..16)?;
    let n = long(data, 4)?;
    if n == 0 {
        return None;
    }
    section(image, sections, long(data, 0)?, n)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_non_automation_and_malformed_links() {
        let id = "{00000000-0000-0000-0000-000000000000}";
        assert_eq!(registered_path("..", |_, _| panic!()), None);
        for (proxy, version) in [
            (id, "1.0"),
            ("{00020424-0000-0000-C000-000000000046}", r"1.0\other"),
        ] {
            assert_eq!(
                registered_path(id, |key, name| {
                    assert!(key.starts_with("Interface"));
                    Some(
                        if key.ends_with("32") {
                            proxy
                        } else if name == "Version" {
                            version
                        } else {
                            id
                        }
                        .into(),
                    )
                }),
                None
            );
        }
    }

    #[test]
    fn resource_offsets_are_relative_to_the_declared_directory() {
        let mut pe = [0u8; 660];
        pe[..2].copy_from_slice(b"MZ");
        pe[64..66].copy_from_slice(b"PE");
        let opt = 88;
        let section = opt + 224;
        let r = 544;
        for (offset, n) in [
            (60, 64u32),
            (70, 1),
            (84, 224),
            (opt, 0x10b),
            (opt + 92, 16),
            (opt + 112, 0x1020),
            (opt + 116, 104),
            (section + 12, 0x1000),
            (section + 16, 148),
            (section + 20, 512),
            (r + 12, 1),
            (r + 16, 0x80000058),
            (r + 20, 0x80000018),
            (r + 24 + 12, 65536),
            (r + 24 + 16, 1),
            (r + 24 + 20, 0x80000030),
            (r + 48 + 12, 65536),
            (r + 48 + 16, 0x409),
            (r + 48 + 20, 72),
            (r + 72, 0x1090),
            (r + 76, 4),
            (r + 88, 7),
        ] {
            pe[offset..offset + 4].copy_from_slice(&n.to_le_bytes());
        }
        for (i, c) in b"TYPELIB".iter().enumerate() {
            pe[r + 90 + 2 * i] = *c;
        }
        pe[656..].copy_from_slice(b"SLTG");
        assert_eq!(resource(&pe), Some(&b"SLTG"[..]));
        for end in 0..pe.len() {
            assert_eq!(resource(&pe[..end]), None);
        }
        for offset in [
            60,
            opt + 116,
            section + 20,
            r + 16,
            r + 20,
            r + 44,
            r + 68,
            r + 72,
            r + 76,
        ] {
            let mut bad = pe;
            bad[offset..offset + 4].fill(0xff);
            assert_eq!(resource(&bad), None);
        }
    }
}
