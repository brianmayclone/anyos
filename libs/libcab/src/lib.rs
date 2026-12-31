// SPDX-License-Identifier: MIT
//! Cabinet archives (CAB) as driver packages use them: one volume, stored or
//! compressed with LZX or MSZIP.
#![no_std]
extern crate alloc;
use alloc::{string::String, vec::Vec};

// The file needs nothing but memory. The library around it needs anyOS.
#[allow(dead_code)]
#[path = "../../libzip/src/inflate.rs"]
mod inflate;
mod lzx;
#[cfg(test)]
extern crate std;
#[cfg(test)]
mod tests;

/// Largest size of all files in a folder of the archive
pub const LIMIT: usize = 256 << 20;

pub struct File {
    /// Path with `/` between folders. It never leaves the archive.
    pub name: String,
    folder: usize,
    start: usize,
    bytes: usize,
}
pub struct Cabinet {
    pub files: Vec<File>,
    folders: Vec<Vec<u8>>,
}

fn u16_at(b: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(at..at.checked_add(2)?)?.try_into().ok()?).into())
}
fn u32_at(b: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?) as usize)
}
/// Zero-terminated text and the position behind it
fn text(b: &[u8], at: usize) -> Option<(&[u8], usize)> {
    let tail = b.get(at..)?;
    let n = tail.iter().take(256).position(|c| *c == 0)?;
    Some((&tail[..n], at + n + 1))
}
fn safe(name: &[u8], utf8: bool) -> Option<String> {
    let name: String = if utf8 {
        core::str::from_utf8(name).ok()?.into()
    } else {
        name.iter().map(|b| *b as char).collect()
    };
    let name = name.replace('\\', "/");
    let bad = |part: &str| part.is_empty() || part == "." || part == ".." || part.contains(':');
    (!name.split('/').any(bad) && !name.contains(char::is_control)).then_some(name)
}

impl Cabinet {
    /// Unpack everything. `None` for damaged and unsupported archives.
    pub fn open(b: &[u8]) -> Option<Self> {
        if b.get(..4)? != b"MSCF" {
            return None;
        }
        let first = u32_at(b, 16)?;
        let (count, files, flags) = (u16_at(b, 26)?, u16_at(b, 28)?, u16_at(b, 30)?);
        // Parts of a larger set are not complete by themselves.
        if flags & 3 != 0 || count == 0 {
            return None;
        }
        let (mut at, mut folder_extra, mut data_extra) = (36, 0, 0);
        if flags & 4 != 0 {
            let header_extra = u16_at(b, 36)?;
            (folder_extra, data_extra) = (usize::from(*b.get(38)?), usize::from(*b.get(39)?));
            at = 40 + header_extra;
        }
        let mut total = 0;
        let mut folders = Vec::new();
        for _ in 0..count {
            let (data, blocks, kind) = (u32_at(b, at)?, u16_at(b, at + 4)?, u16_at(b, at + 6)?);
            at += 8 + folder_extra;
            let folder = unpack(b, data, blocks, kind, data_extra, LIMIT - total)?;
            total += folder.len();
            folders.push(folder);
        }
        let mut list = Vec::new();
        let mut at = first;
        for _ in 0..files {
            let (bytes, start) = (u32_at(b, at)?, u32_at(b, at + 4)?);
            let (folder, attributes) = (u16_at(b, at + 8)?, u16_at(b, at + 14)?);
            let (name, next) = text(b, at + 16)?;
            at = next;
            let name = safe(name, attributes & 0x80 != 0)?;
            folders.get(folder)?.get(start..start.checked_add(bytes)?)?;
            list.push(File { name, folder, start, bytes });
        }
        Some(Self { files: list, folders })
    }
    pub fn data(&self, file: &File) -> &[u8] {
        &self.folders[file.folder][file.start..file.start + file.bytes]
    }
}

fn unpack(
    b: &[u8], mut at: usize, blocks: usize, kind: usize, extra: usize, limit: usize,
) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mszip = kind & 15 == 1;
    let mut decoder = match kind & 15 {
        0 | 1 => None,
        3 => Some(lzx::Decoder::new((kind >> 8 & 31) as u32)?),
        _ => return None,
    };
    for i in 0..blocks {
        let (packed, bytes) = (u16_at(b, at + 4)?, u16_at(b, at + 6)?);
        let start = at + 8 + extra;
        let data = b.get(start..start.checked_add(packed)?)?;
        at = start + packed;
        // All blocks but the last are full.
        if bytes == 0 || bytes > 32768 || i + 1 < blocks && bytes != 32768 {
            return None;
        }
        if out.len() + bytes > limit {
            return None;
        }
        match &mut decoder {
            None if mszip => {
                let end = out.len() + bytes;
                inflate::inflate_onto(data.strip_prefix(b"CK")?, &mut out, end)?;
                if out.len() != end {
                    return None;
                }
            }
            None if packed == bytes => out.extend_from_slice(data),
            None => return None,
            Some(lzx) => lzx.frame(data, &mut out, bytes)?,
        }
    }
    if let Some(lzx) = decoder {
        lzx.finish(&mut out);
    }
    Some(out)
}
