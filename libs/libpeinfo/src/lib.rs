//! Icon, product name and version of a Windows program. Reads only the headers and the
//! resources it needs, and trusts none of the sizes in the file.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

const RT_ICON: u32 = 3;
const RT_GROUP_ICON: u32 = 14;
const RT_VERSION: u32 = 16;
/// Marks an entry that leads to another directory.
const DIRECTORY: u32 = 1 << 31;
const MAX_IMAGE: usize = 600 * 1024;
const MAX_IMAGES: usize = 4;

fn u16_at(d: &[u8], at: usize) -> Option<u32> {
    Some(u16::from_le_bytes(d.get(at..at + 2)?.try_into().ok()?) as u32)
}

fn u32_at(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
}

#[derive(Default)]
pub struct Details {
    /// A complete .ico file.
    pub icon: Option<Vec<u8>>,
    pub name: Option<String>,
}

struct Resources<'a> {
    read: &'a mut dyn FnMut(u64, usize) -> Option<Vec<u8>>,
    /// File position and address of the section, and its size.
    base: u64,
    address: u32,
    size: u32,
}

impl Resources<'_> {
    fn part(&mut self, offset: u32, len: usize) -> Option<Vec<u8>> {
        if offset as u64 + len as u64 > self.size as u64 {
            return None;
        }
        (self.read)(self.base + offset as u64, len).filter(|d| d.len() == len)
    }

    /// Entries of one directory: name or number, and where it leads.
    fn list(&mut self, offset: u32) -> Option<Vec<(u32, u32)>> {
        let head = self.part(offset, 16)?;
        let count = (u16_at(&head, 12)? + u16_at(&head, 14)?).min(4096);
        let table = self.part(offset + 16, count as usize * 8)?;
        table.chunks_exact(8).map(|e| Some((u32_at(e, 0)?, u32_at(e, 4)?))).collect()
    }

    fn data(&mut self, kind: u32, id: Option<u32>, limit: usize) -> Option<Vec<u8>> {
        let mut at = self.list(0)?.into_iter().find(|e| e.0 == kind)?.1;
        for level in 0..3 {
            if at & DIRECTORY == 0 {
                break;
            }
            let entries = self.list(at & !DIRECTORY)?;
            at = match id.filter(|_| level == 0) {
                Some(id) => entries.into_iter().find(|e| e.0 == id)?.1,
                None => entries.first()?.1,
            };
        }
        if at & DIRECTORY != 0 {
            return None;
        }
        let entry = self.part(at, 16)?;
        let (address, size) = (u32_at(&entry, 0)?, u32_at(&entry, 4)? as usize);
        if size > limit {
            return None;
        }
        self.part(address.checked_sub(self.address)?, size)
    }

    /// Shortcuts count the icons of a file from zero. A negative number is
    /// the identifier of the resource.
    fn icon(&mut self, index: i32) -> Option<Vec<u8>> {
        let id = if index < 0 {
            index.unsigned_abs()
        } else {
            let groups = self.list(0)?.into_iter().find(|e| e.0 == RT_GROUP_ICON)?.1;
            self.list(groups & !DIRECTORY)?.get(index as usize)?.0
        };
        let group = self.data(RT_GROUP_ICON, Some(id), 4096)?;
        let mut entries: Vec<&[u8]> = group.get(6..)?.chunks_exact(14)
            .take(u16_at(&group, 4)? as usize).collect();
        // Best colours first, then the largest. A width of 0 means 256.
        // Old files give the number of colours instead of the bits.
        let bits = |e: &[u8]| if e[6] != 0 { e[6] } else { e[2].checked_ilog2().unwrap_or(8) as u8 };
        entries.sort_by_key(|e| core::cmp::Reverse((bits(e), e[0].wrapping_sub(1))));
        let mut images: Vec<(&[u8], Vec<u8>)> = Vec::new();
        for entry in entries {
            if images.len() == MAX_IMAGES {
                break;
            }
            if images.iter().any(|(e, _)| e[0] == entry[0]) {
                continue;
            }
            if let Some(image) = self.data(RT_ICON, Some(u16_at(entry, 12)?), MAX_IMAGE) {
                images.push((entry, image));
            }
        }
        if images.is_empty() {
            return None;
        }
        let mut ico = Vec::from([0, 0, 1, 0, images.len() as u8, 0]);
        let mut at = 6 + 16 * images.len() as u32;
        for (entry, image) in &images {
            ico.extend_from_slice(&entry[..8]);
            ico.extend_from_slice(&(image.len() as u32).to_le_bytes());
            ico.extend_from_slice(&at.to_le_bytes());
            at += image.len() as u32;
        }
        for (_, image) in &images {
            ico.extend_from_slice(image);
        }
        Some(ico)
    }

    fn name(&mut self) -> Option<String> {
        let version = self.data(RT_VERSION, None, 64 * 1024)?;
        let words: Vec<u16> = version.chunks_exact(2).map(|w| u16::from_le_bytes([w[0], w[1]])).collect();
        let key: Vec<u16> = "FileDescription\0".encode_utf16().collect();
        let at = words.windows(key.len()).position(|w| w == key)? + key.len();
        // The value starts at the next multiple of four bytes.
        let value = words[at..].iter().copied().skip_while(|c| *c == 0).take_while(|c| *c != 0).take(48);
        let text: String = char::decode_utf16(value).map_while(Result::ok).filter(|c| !c.is_control()).collect();
        let text = text.trim();
        // An empty value would show the key of the next entry instead.
        let empty = words[at..].iter().take_while(|c| **c == 0).count() > 2;
        (!text.is_empty() && !empty).then(|| text.into())
    }
}

/// Edge of the largest image in an .ico file.
pub fn largest(ico: &[u8]) -> u32 {
    let count = ico.get(4).copied().unwrap_or(0) as usize;
    ico.get(6..).unwrap_or(&[]).chunks_exact(16).take(count)
        .map(|e| if e[0] == 0 { 256 } else { e[0] as u32 }).max().unwrap_or(0)
}

/// Icon and name of a program. `read` returns up to the given number of bytes
/// at a position.
pub fn details(read: &mut dyn FnMut(u64, usize) -> Option<Vec<u8>>) -> Option<Details> {
    let mut resources = resources(read)?;
    Some(Details { icon: resources.icon(0), name: resources.name() })
}

/// One icon of a program or library as a complete .ico file. The index has the
/// meaning it has in a shortcut.
pub fn icon(read: &mut dyn FnMut(u64, usize) -> Option<Vec<u8>>, index: i32) -> Option<Vec<u8>> {
    resources(read)?.icon(index)
}

/// One length-delimited block of a VERSIONINFO resource. All offsets are
/// relative to a DWORD boundary. Only text values count UTF-16 units.
struct VersionBlock<'a> {
    key: &'a [u8],
    text: bool,
    value: &'a [u8],
    children: &'a [u8],
}

impl<'a> VersionBlock<'a> {
    fn parse(data: &'a [u8]) -> Option<Self> {
        let block = data.get(..u16_at(data, 0)? as usize)?;
        let text = match u16_at(block, 4)? {
            0 => false,
            1 => true,
            _ => return None,
        };
        let end = 6 + 2 * block.get(6..)?.chunks_exact(2).position(|w| w == [0, 0])?;
        let key = block.get(6..end)?;
        let start = (end + 2).next_multiple_of(4);
        let len = u16_at(block, 2)? as usize * if text { 2 } else { 1 };
        let value = block.get(start..start + len)?;
        let children = block.get((start + len).next_multiple_of(4)..).unwrap_or_default();
        Some(Self { key, text, value, children })
    }

    fn named(&self, key: &str) -> bool {
        self.key.chunks_exact(2).map(|w| u16::from_le_bytes([w[0], w[1]])).eq(key.encode_utf16())
    }

    fn children(&self) -> impl Iterator<Item = Self> + 'a {
        let mut rest = self.children;
        core::iter::from_fn(move || {
            let len = u16_at(rest, 0)? as usize;
            let child = Self::parse(rest)?;
            rest = rest.get(len.next_multiple_of(4)..).unwrap_or_default();
            Some(child)
        })
    }

    fn product_text(&self) -> Option<String> {
        if !self.text || !self.named("ProductVersion") || self.value.len() > 2 * (64 + 1) {
            return None;
        }
        // This is a single field in Info.conf. Never copy a partial value,
        // internal NUL, whitespace or an assignment from an executable.
        let mut version = String::new();
        for w in self.value.strip_suffix(&[0, 0])?.chunks_exact(2) {
            if w[1] != 0 || !(w[0].is_ascii_alphanumeric() || b".+-_".contains(&w[0])) {
                return None;
            }
            version.push(w[0] as char);
        }
        if version.starts_with(['v', 'V']) && version.as_bytes().get(1).is_some_and(u8::is_ascii_digit) {
            version.remove(0);
        }
        version.bytes().any(|b| b.is_ascii_digit()).then_some(version)
    }
}

/// Product version for display in a launcher. Prefer the publisher's string
/// and fall back to the product fields of VS_FIXEDFILEINFO, never FileVersion.
pub fn product_version(read: &mut dyn FnMut(u64, usize) -> Option<Vec<u8>>) -> Option<String> {
    let data = resources(read)?.data(RT_VERSION, Some(1), 64 * 1024)?;
    let root = VersionBlock::parse(&data)?;
    if root.text || !root.named("VS_VERSION_INFO") {
        return None;
    }
    let fixed = root.value;
    if !fixed.is_empty() && (fixed.len() != 52 || u32_at(fixed, 0)? != 0xfeef_04bd) {
        return None;
    }
    for strings in root.children().filter(|b| b.named("StringFileInfo") && b.value.is_empty()) {
        for table in strings.children() {
            if table.key.len() == 16 && table.value.is_empty()
                && table.key.chunks_exact(2).all(|w| w[1] == 0 && w[0].is_ascii_hexdigit())
            {
                if let Some(version) = table.children().find_map(|s| s.product_text()) {
                    return Some(version);
                }
            }
        }
    }
    let (a, b) = (u32_at(fixed, 16)?, u32_at(fixed, 20)?);
    if a == 0 && b == 0 {
        return None;
    }
    let mut version = alloc::format!("{}.{}.{}.{}", a >> 16, a & 0xffff, b >> 16, b & 0xffff);
    for _ in 0..2 {
        if version.ends_with(".0") {
            version.truncate(version.len() - 2);
        }
    }
    Some(version)
}

fn resources(read: &mut dyn FnMut(u64, usize) -> Option<Vec<u8>>) -> Option<Resources<'_>> {
    let head = read(0, 4096)?;
    let pe = u32_at(&head, 60)? as usize;
    if head.get(..2)? != b"MZ" || head.get(pe..pe.checked_add(4)?)? != b"PE\0\0" {
        return None;
    }
    let sections = u16_at(&head, pe + 6)? as usize;
    let optional = pe + 24;
    let directories = optional + if u16_at(&head, optional)? == 0x20b { 112 } else { 96 };
    let address = u32_at(&head, directories + 16)?;
    let table = optional + u16_at(&head, pe + 20)? as usize;
    let section = (0..sections).filter_map(|i| head.get(table + i * 40..table + i * 40 + 40)).find(|s| {
        let start = u32_at(s, 12).unwrap_or(0);
        address != 0 && address >= start && address - start < u32_at(s, 16).unwrap_or(0)
    })?;
    let inside = address - u32_at(section, 12)?;
    Some(Resources {
        read, address,
        base: u32_at(section, 20)? as u64 + inside as u64,
        size: u32_at(section, 16)? - inside,
    })
}

#[cfg(test)]
mod tests {
    include!("version_tests.rs");
    use super::*;

    /// One section at 0x400, loaded at 0x1000, with icon 7 and a version.
    fn program(description: &str) -> Vec<u8> {
        let mut r = vec![0u8; 0x1000];
        let put = |r: &mut Vec<u8>, at: usize, words: &[u32]| {
            for (i, w) in words.iter().enumerate() { r[at + i * 4..at + i * 4 + 4].copy_from_slice(&w.to_le_bytes()); }
        };
        let dir = |r: &mut Vec<u8>, at: usize, entries: &[(u32, u32)]| {
            r[at + 14..at + 16].copy_from_slice(&(entries.len() as u16).to_le_bytes());
            for (i, e) in entries.iter().enumerate() { put(r, at + 16 + i * 8, &[e.0, e.1]); }
        };
        let sub = 1 << 31;
        dir(&mut r, 0, &[(3, sub | 0x100), (14, sub | 0x200), (16, sub | 0x300)]);
        dir(&mut r, 0x100, &[(6, sub | 0x140), (7, sub | 0x180)]);
        dir(&mut r, 0x140, &[(1033, 0x400)]);
        dir(&mut r, 0x180, &[(1033, 0x410)]);
        dir(&mut r, 0x200, &[(1, sub | 0x240)]);
        dir(&mut r, 0x240, &[(1033, 0x420)]);
        dir(&mut r, 0x300, &[(1, sub | 0x340)]);
        dir(&mut r, 0x340, &[(1033, 0x430)]);
        put(&mut r, 0x400, &[0x1500, 4]);
        put(&mut r, 0x410, &[0x1510, 8]);
        put(&mut r, 0x420, &[0x1600, 34]);
        put(&mut r, 0x430, &[0x1700, 256]);
        r[0x500..0x504].copy_from_slice(b"tiny");
        r[0x510..0x518].copy_from_slice(b"largest!");
        r[0x602] = 1;
        r[0x604] = 2;
        r[0x606..0x614].copy_from_slice(&[16, 16, 0, 0, 1, 0, 32, 0, 4, 0, 0, 0, 6, 0]);
        r[0x614..0x622].copy_from_slice(&[0, 0, 0, 0, 1, 0, 32, 0, 8, 0, 0, 0, 7, 0]);
        let text = format!("FileDescription\0{description}\0");
        for (i, c) in text.encode_utf16().enumerate() {
            r[0x706 + i * 2..0x708 + i * 2].copy_from_slice(&c.to_le_bytes());
        }
        let mut f = vec![0u8; 0x400];
        f[..2].copy_from_slice(b"MZ");
        put(&mut f, 60, &[0x80]);
        f[0x80..0x84].copy_from_slice(b"PE\0\0");
        f[0x86] = 1;
        f[0x94] = 240;
        f[0x98..0x9a].copy_from_slice(&[0x0b, 2]);
        put(&mut f, 0x98 + 128, &[0x1000]);
        put(&mut f, 0x98 + 240 + 12, &[0x1000, 0x1000, 0x400]);
        f.extend(r);
        f
    }

    fn read(file: &[u8]) -> Option<Details> {
        details(&mut |at, len| {
            let at = at as usize;
            file.get(at..(at + len).min(file.len())).map(Vec::from)
        })
    }

    #[test]
    fn a_program_shows_its_largest_icon_and_its_name() {
        let got = read(&program("Größe Editor")).unwrap();
        assert_eq!(got.name.as_deref(), Some("Größe Editor"));
        let ico = got.icon.unwrap();
        assert_eq!(largest(&ico), 256);
        assert_eq!(&ico[..7], &[0, 0, 1, 0, 2, 0, 0]);
        assert_eq!(&ico[14..22], &[8, 0, 0, 0, 38, 0, 0, 0]);
        assert_eq!(&ico[38..], b"largest!tiny");
    }

    #[test]
    fn damaged_files_never_read_outside_their_resources() {
        let good = program("x");
        assert!(read(b"MZ").is_none() && read(&[]).is_none());
        for at in (0..good.len()).step_by(2) {
            let mut bad = good.clone();
            bad[at] = 0xff;
            bad[at + 1] = 0xff;
            let _ = read(&bad);
            let _ = read(&good[..at]);
        }
    }
}
