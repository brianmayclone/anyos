// SPDX-License-Identifier: MIT
//! Cabinet archives (CAB) as driver packages use them: one volume, stored or
//! compressed with LZX or MSZIP.
#![no_std]
extern crate alloc;
use alloc::{string::String, vec::Vec};
use libzip::inflate;

mod lzx;
pub mod stream;
pub mod szdd;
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
/// Where the compressed data of some files is
struct Folder {
    data: usize,
    blocks: usize,
    kind: usize,
    /// Bytes between the head of a block and its data
    extra: usize,
}
impl Folder {
    fn decoder(&self) -> Option<Option<lzx::Decoder>> {
        stream::decoder(self.kind)
    }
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

/// The lists at the start of an archive, which is all that `b` has to hold
fn directory(b: &[u8]) -> Option<(Vec<Folder>, Vec<File>)> {
    if b.get(..4)? != b"MSCF" {
        return None;
    }
    let first = u32_at(b, 16)?;
    let (count, files, flags) = (u16_at(b, 26)?, u16_at(b, 28)?, u16_at(b, 30)?);
    // Parts of a larger set are not complete by themselves.
    if flags & 3 != 0 || count == 0 {
        return None;
    }
    let (mut at, mut folder_extra, mut extra) = (36, 0, 0);
    if flags & 4 != 0 {
        let header_extra = u16_at(b, 36)?;
        (folder_extra, extra) = (usize::from(*b.get(38)?), usize::from(*b.get(39)?));
        at = 40 + header_extra;
    }
    let mut folders = Vec::new();
    for _ in 0..count {
        let (data, blocks, kind) = (u32_at(b, at)?, u16_at(b, at + 4)?, u16_at(b, at + 6)?);
        folders.push(Folder { data, blocks, kind, extra });
        at += 8 + folder_extra;
    }
    let mut list = Vec::new();
    let mut at = first;
    for _ in 0..files {
        let (bytes, start) = (u32_at(b, at)?, u32_at(b, at + 4)?);
        let (folder, attributes) = (u16_at(b, at + 8)?, u16_at(b, at + 14)?);
        let (name, next) = text(b, at + 16)?;
        at = next;
        let name = safe(name, attributes & 0x80 != 0)?;
        start.checked_add(bytes)?;
        folders.get(folder)?;
        list.push(File { name, folder, start, bytes });
    }
    Some((folders, list))
}

impl Cabinet {
    /// Unpack everything. `None` for damaged and unsupported archives.
    pub fn open(b: &[u8]) -> Option<Self> {
        let (places, files) = directory(b)?;
        let mut total = 0;
        let mut folders = Vec::new();
        for place in &places {
            let folder = unpack(b, place, LIMIT - total)?;
            total += folder.len();
            folders.push(folder);
        }
        for f in &files {
            folders[f.folder].get(f.start..f.start + f.bytes)?;
        }
        Some(Self { files, folders })
    }
    pub fn data(&self, file: &File) -> &[u8] {
        &self.folders[file.folder][file.start..file.start + file.bytes]
    }
}

fn unpack(b: &[u8], folder: &Folder, limit: usize) -> Option<Vec<u8>> {
    let (mut at, blocks, extra) = (folder.data, folder.blocks, folder.extra);
    let mut out = Vec::new();
    let mszip = folder.kind & 15 == 1;
    let mut decoder = folder.decoder()?;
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
        lzx.finish(&mut out, 0);
    }
    Some(out)
}
