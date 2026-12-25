//! ZIP archives and compressed TAR archives as a [`Volume`] of their files.
//! Many macOS programs come as one of these instead of a disk image.
use crate::pkg::{unpack, Scratch};
use crate::read::{load, Error, Result, Source};
use crate::tree::{parts, Tree};
use crate::volume::{Data, Extent, Kind, Volume};
use alloc::{boxed::Box, string::String, vec, vec::Vec};
use libzip::{crc32::crc32, inflate::inflate_with_output_capacity, tar::TarEntry};

const BAD: Error = Error::Damaged("the list of the archive");
/// A file has to be in memory as a whole.
const FILE: u64 = 1 << 30;
const LINK: u64 = 4096;

fn zip(file: &dyn Source) -> bool {
    load(file, 0, 4, 4).is_ok_and(|m| m == b"PK\x03\x04")
}

/// Whether a file is one of these archives. A disk image can begin with
/// compressed data as well, only its end tells what it is.
pub fn is(file: &dyn Source) -> bool {
    let image = file.len() >= 512 && load(file, file.len() - 512, 4, 4).is_ok_and(|m| m == b"koly");
    !image && (zip(file) || load(file, 0, 3, 3).is_ok_and(|m| m == b"BZh" || m[..2] == [0x1f, 0x8b]))
}

/// `step` hears how many bytes of the archive were read, and may end it.
pub fn open<S: Scratch + 'static>(file: &dyn Source, mut scratch: S, step: &mut dyn FnMut(u64) -> Result<()>) -> Result<Volume> {
    if !is(file) {
        return Err(Error::Unsupported("this kind of file"));
    }
    let mut tree = Tree::default();
    if zip(file) {
        read_zip(file, &mut tree, &mut scratch, step)?;
    } else {
        unpack(file, &mut scratch, step)?;
        read_tar(&scratch, &mut tree)?;
    }
    Volume::build(String::new(), Box::new(scratch), 0, tree.records)
}

fn kind(mode: u32) -> Result<Kind> {
    match mode & 0o170000 {
        0o040000 => Ok(Kind::Folder),
        0 | 0o100000 => Ok(Kind::File),
        0o120000 => Ok(Kind::Link),
        _ => Err(Error::Unsupported("a device file in the archive")),
    }
}

fn u16_at(data: &[u8], at: usize) -> u64 {
    u16::from_le_bytes([data[at], data[at + 1]]) as u64
}

fn u32_at(data: &[u8], at: usize) -> u64 {
    u16_at(data, at) | u16_at(data, at + 2) << 16
}

fn read_zip(file: &dyn Source, tree: &mut Tree, out: &mut dyn Scratch, step: &mut dyn FnMut(u64) -> Result<()>) -> Result<()> {
    // The end of the list is the last thing in the file, before a comment.
    let len = file.len().min(22 + 65535);
    let tail = load(file, file.len() - len, len, len)?;
    let end = (0..=tail.len().checked_sub(22).ok_or(BAD)?).rev().find(|&i| tail[i..].starts_with(b"PK\x05\x06")).ok_or(Error::Truncated)?;
    let end = &tail[end..];
    let (count, size, start) = (u16_at(end, 10), u32_at(end, 12), u32_at(end, 16));
    if count == 0xffff || start == 0xffff_ffff {
        return Err(Error::Unsupported("an archive of this size"));
    }
    let list = load(file, start, size, 64 << 20)?;
    let mut at = 0;
    for _ in 0..count {
        let head = list.get(at..at + 46).filter(|h| h.starts_with(b"PK\x01\x02")).ok_or(BAD)?;
        let name_end = at + 46 + u16_at(head, 28) as usize;
        let name = core::str::from_utf8(list.get(at + 46..name_end).ok_or(BAD)?).map_err(|_| BAD)?;
        at = name_end + (u16_at(head, 30) + u16_at(head, 32)) as usize;
        let (packed, size, place) = (u32_at(head, 20), u32_at(head, 24), u32_at(head, 42));
        if u16_at(head, 8) & 1 != 0 {
            return Err(Error::Unsupported("an archive with a password"));
        }
        // Only Unix systems write permissions there.
        let mode = if head[5] == 3 { (u32_at(head, 38) >> 16) as u32 } else { 0o644 };
        let kind = if name.ends_with('/') { Kind::Folder } else { kind(mode)? };
        let Some(index) = tree.put(&parts(name)?, kind)? else { continue };
        if kind != Kind::Folder {
            if packed > FILE || size > FILE || kind == Kind::Link && size > LINK {
                return Err(Error::Unsupported("a file of this size"));
            }
            let local = load(file, place, 30, 30)?;
            if !local.starts_with(b"PK\x03\x04") {
                return Err(BAD);
            }
            let data = load(file, place + 30 + u16_at(&local, 26) + u16_at(&local, 28), packed, FILE)?;
            let data = match u16_at(head, 10) {
                0 => data,
                8 => inflate_with_output_capacity(&data, size as usize, size as usize).ok_or(Error::Damaged("a file of the archive"))?,
                _ => return Err(Error::Unsupported("the compression of this archive")),
            };
            if data.len() as u64 != size || crc32(&data) as u64 != u32_at(head, 16) {
                return Err(Error::Damaged("a file of the archive"));
            }
            let disk = out.len();
            out.append(&data)?;
            let node = &mut tree.records[index].node;
            (node.size, node.data) = (size, Data::Extents(vec![Extent { at: 0, disk, len: size }]));
            step(packed)?;
        }
        tree.records[index].node.mode = mode as u16 & 0o777;
    }
    Ok(())
}

/// The value of a line `LENGTH KEY=VALUE` in an extended header.
fn extended(data: &[u8], key: &str) -> Option<String> {
    let text = core::str::from_utf8(data).ok()?;
    text.lines().filter_map(|line| line.split_once(' ')?.1.split_once('=')).find(|(k, _)| *k == key).map(|(_, v)| v.into())
}

fn read_tar(data: &dyn Source, tree: &mut Tree) -> Result<()> {
    let (mut at, mut long_name, mut long_link) = (0, None, None);
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).map(|s| s.trim_end_matches('\0').into()).map_err(|_| BAD);
    while at < data.len() {
        let head = load(data, at, 512, 512)?;
        if head.iter().all(|&b| b == 0) {
            return Ok(());
        }
        let entry = TarEntry::from_header(&head, 0).ok_or(BAD)?;
        let from = at + 512;
        if from.checked_add(entry.size).is_none_or(|end| end > data.len()) {
            return Err(Error::Truncated);
        }
        at = (from + entry.size).next_multiple_of(512);
        match entry.typeflag {
            b'L' => { long_name = Some(text(load(data, from, entry.size, LINK)?)?); continue }
            b'K' => { long_link = Some(text(load(data, from, entry.size, LINK)?)?); continue }
            b'x' => {
                let more = load(data, from, entry.size, 1 << 20)?;
                long_name = extended(&more, "path").or(long_name);
                long_link = extended(&more, "linkpath").or(long_link);
                continue
            }
            b'g' => continue,
            _ => {}
        }
        let name: String = long_name.take().unwrap_or(entry.name);
        let target: String = long_link.take().unwrap_or(entry.link_name);
        let own = parts(&name)?;
        let kind = match entry.typeflag {
            b'5' => Kind::Folder,
            b'2' => Kind::Link,
            _ if entry.is_dir => Kind::Folder,
            0 | b'0' | b'1' => Kind::File,
            _ => return Err(Error::Unsupported("a device file in the archive")),
        };
        // Extended attributes travel beside the file, in a file of their own.
        if kind == Kind::File && own.last().is_some_and(|n| n.starts_with("._")) && entry.size >= 4 && load(data, from, 4, 4)? == [0, 5, 0x16, 7] {
            continue;
        }
        let (size, content) = match entry.typeflag {
            b'2' => (target.len() as u64, Data::Bytes(target.into_bytes())),
            // Another name of an earlier file.
            b'1' => match tree.find(&parts(&target)?).map(|n| (n.size, &n.data)) {
                Some((size, Data::Extents(e))) => (size, Data::Extents(e.clone())),
                _ => return Err(BAD),
            },
            _ => (entry.size, Data::Extents(vec![Extent { at: 0, disk: from, len: entry.size }])),
        };
        let Some(index) = tree.put(&own, kind)? else { continue };
        let node = &mut tree.records[index].node;
        node.mode = entry.mode as u16 & 0o777;
        if kind != Kind::Folder {
            (node.size, node.data) = (size, content);
        }
    }
    Ok(())
}
