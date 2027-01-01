// SPDX-License-Identifier: MIT
//! Unpacks an archive piece by piece. Packages of graphics cards hold
//! gigabytes, so neither the archive nor a file is ever in memory as a whole.
use super::{directory, lzx, File, Folder};
use alloc::{vec, vec::Vec};
use libzip::inflate;

/// Largest list of files at the start of an archive
const HEAD: u64 = 16 << 20;
const BLOCK: usize = 32768;
/// History that LZX may refer to at most
const WINDOW: usize = 2 << 20;

/// Read bytes of the archive from this place on.
pub type Read<'a> = &'a mut dyn FnMut(u64, &mut [u8]) -> Option<()>;
/// The next piece of a file. The first piece of each file is empty. Files come
/// one after another, each whole.
pub type Put<'a> = &'a mut dyn FnMut(&File, &[u8]) -> Option<()>;

/// The list of files and the size of all of them
fn list(size: u64, read: Read) -> Option<(Vec<Folder>, Vec<File>)> {
    let mut start = [0; 36];
    read(0, &mut start)?;
    // The data of the first folder stands behind the list.
    let first = u32::from_le_bytes(start[16..20].try_into().ok()?);
    let mut head = vec![0; (u64::from(first) + (1 << 20)).min(size).min(HEAD) as usize];
    loop {
        read(0, &mut head)?;
        if let Some(found) = directory(&head) {
            return Some(found);
        }
        let next = (head.len() as u64 * 4).min(size).min(HEAD) as usize;
        if next == head.len() {
            return None;
        }
        head.resize(next, 0);
    }
}

/// Space that the files of an archive need
pub fn needed(size: u64, read: Read) -> Option<u64> {
    list(size, read)?.1.iter().try_fold(0u64, |sum, f| sum.checked_add(f.bytes as u64))
}

/// Unpack all files. `None` for damaged and unsupported archives, and as soon
/// as `read` or `put` fails. What was written until then is not complete.
pub fn unpack(size: u64, read: Read, put: Put) -> Option<()> {
    let (folders, mut files) = list(size, read)?;
    files.sort_by_key(|f| (f.folder, f.start));
    for (i, folder) in folders.iter().enumerate() {
        let mine: Vec<&File> = files.iter().filter(|f| f.folder == i).collect();
        let apart = |w: &[&File]| w[0].start + w[0].bytes <= w[1].start;
        if !mine.windows(2).all(apart) {
            return None;
        }
        unpack_folder(folder, &mine, read, put)?;
    }
    Some(())
}

fn unpack_folder(folder: &Folder, files: &[&File], read: Read, put: Put) -> Option<()> {
    let mszip = folder.kind & 15 == 1;
    let mut decoder = folder.decoder()?;
    let mut at = folder.data as u64;
    let mut packed = Vec::new();
    // What came before this block and may be referred to
    let mut out: Vec<u8> = Vec::with_capacity(2 * WINDOW + BLOCK);
    let (mut done, mut next, mut open) = (0usize, 0usize, false);
    for i in 0..folder.blocks {
        let mut head = [0; 8];
        read(at, &mut head)?;
        let word = |i: usize| usize::from(u16::from_le_bytes([head[i], head[i + 1]]));
        let (stored, bytes) = (word(4), word(6));
        if bytes == 0 || bytes > BLOCK || i + 1 < folder.blocks && bytes != BLOCK {
            return None;
        }
        at += (8 + folder.extra) as u64;
        packed.resize(stored, 0);
        read(at, &mut packed)?;
        at += stored as u64;
        if out.len() >= 2 * WINDOW {
            out.drain(..out.len() - WINDOW);
        }
        let begin = out.len();
        match &mut decoder {
            None if mszip => {
                inflate::inflate_onto(packed.strip_prefix(b"CK")?, &mut out, begin + bytes)?;
            }
            None if stored == bytes => out.extend_from_slice(&packed),
            None => return None,
            Some(lzx) => lzx.frame(&packed, &mut out, bytes)?,
        }
        if out.len() != begin + bytes {
            return None;
        }
        // The history keeps the bytes as they were stored.
        let mut block = out[begin..].to_vec();
        if let Some(lzx) = &decoder {
            lzx.finish(&mut block, done);
        }
        while let Some(file) = files.get(next).filter(|f| f.start <= done + bytes) {
            if !open {
                put(file, &[])?;
                open = true;
            }
            let end = file.start + file.bytes;
            let (from, to) = (file.start.max(done), end.min(done + bytes));
            if from < to {
                put(file, &block[from - done..to - done])?;
            }
            if end > done + bytes {
                break;
            }
            (next, open) = (next + 1, false);
        }
        done += bytes;
    }
    // A file reaches beyond the data.
    (next == files.len()).then_some(())
}

pub(crate) fn decoder(kind: usize) -> Option<Option<lzx::Decoder>> {
    match kind & 15 {
        0 | 1 => Some(None),
        3 => Some(Some(lzx::Decoder::new((kind >> 8 & 31) as u32)?)),
        _ => None,
    }
}
