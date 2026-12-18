//! Read regular files and directory entries from SquashFS 4.0 by position.
//! No path traversal through links, extraction, mounting or code execution.
//! Format reference: https://docs.kernel.org/filesystems/squashfs.html

use alloc::{vec, vec::Vec};
#[path = "squashfs/lzo.rs"]
mod lzo;

const META: usize = 8192;
const INVALID: &str = "invalid or truncated SquashFS";
const MISSING: &str = "file not found in SquashFS";
type Result<T> = core::result::Result<T, &'static str>;

fn bytes<const N: usize>(data: &[u8], at: usize) -> Result<[u8; N]> {
    data.get(at..)
        .and_then(|b| b.get(..N))
        .and_then(|b| b.try_into().ok())
        .ok_or(INVALID)
}
fn word(data: &[u8], at: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(bytes(data, at)?))
}
fn dword(data: &[u8], at: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(bytes(data, at)?))
}
fn qword(data: &[u8], at: usize) -> Result<u64> {
    Ok(u64::from_le_bytes(bytes(data, at)?))
}

struct Image<F> {
    read: F,
    used: u64,
    block: usize,
    codec: u16,
    inodes: u64,
    directories: u64,
    fragments: u64,
    fragment_count: u32,
    metadata_budget: usize,
    // Traversing a directory often reads hundreds of inodes in the same
    // compressed block. Keep one block per region, never the whole table.
    cache: [Option<(u64, u64, Vec<u8>)>; 2],
}

/// Read a relative path into memory, up to limit bytes. The callback must fill
/// the entire slice from the given position, returning false on a short read.
pub fn read_file(
    read: impl FnMut(u64, &mut [u8]) -> bool,
    size: u64,
    path: &str,
    limit: usize,
) -> Result<Vec<u8>> {
    let (mut image, inode) = lookup(read, size, path)?;
    image.file(inode, limit)
}

/// Directory records describe the link itself, never its target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Directory,
    File,
    Link,
    Special,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: Vec<u8>,
    pub kind: Kind,
}

/// List one directory. An empty path denotes the root. Reject an oversized
/// listing instead of silently returning a truncated set of package files.
pub fn read_dir(
    read: impl FnMut(u64, &mut [u8]) -> bool,
    size: u64,
    path: &str,
    limit: usize,
) -> Result<Vec<Entry>> {
    let (mut image, inode) = lookup(read, size, path)?;
    let mut entries = Vec::new();
    image.visit(inode, |name, kind, _| {
        if entries.len() >= limit {
            return Err("too many SquashFS directory entries");
        }
        entries.push(Entry {
            name: name.to_vec(),
            kind,
        });
        Ok(false)
    })?;
    Ok(entries)
}

fn lookup<F: FnMut(u64, &mut [u8]) -> bool>(
    mut read: F,
    size: u64,
    path: &str,
) -> Result<(Image<F>, u64)> {
    let mut sb = [0; 96];
    if size < 96 || !read(0, &mut sb) || &sb[..4] != b"hsqs" || dword(&sb, 28)? != 4 {
        return Err("expected SquashFS 4.0");
    }
    let used = qword(&sb, 40)?;
    let inodes = qword(&sb, 64)?;
    let directories = qword(&sb, 72)?;
    let block = dword(&sb, 12)? as usize;
    if !(4096..=1048576).contains(&block)
        || !block.is_power_of_two()
        || block.trailing_zeros() != word(&sb, 22)? as u32
        || used > size
        || inodes < 96
        || inodes >= directories
        || directories >= used
    {
        return Err(INVALID);
    }
    let mut image = Image {
        read,
        used,
        block,
        codec: word(&sb, 20)?,
        inodes,
        directories,
        fragments: qword(&sb, 80)?,
        fragment_count: dword(&sb, 16)?,
        metadata_budget: 1024,
        cache: [None, None],
    };
    let mut inode = qword(&sb, 32)?;
    if path.is_empty() {
        return Ok((image, inode));
    }
    for (depth, part) in path.split('/').enumerate() {
        if depth >= 32 || part.len() > 256 || matches!(part, "" | "." | "..") || part.contains('\0')
        {
            return Err("invalid SquashFS path");
        }
        inode = image
            .visit(inode, |name, _, _| Ok(name == part.as_bytes()))?
            .ok_or(MISSING)?;
    }
    Ok((image, inode))
}

impl<F: FnMut(u64, &mut [u8]) -> bool> Image<F> {
    fn raw(&mut self, pos: u64, n: usize) -> Result<Vec<u8>> {
        if pos < 96 || pos.checked_add(n as u64).ok_or(INVALID)? > self.used {
            return Err(INVALID);
        }
        let mut data = vec![0; n];
        if !(self.read)(pos, &mut data) {
            return Err(INVALID);
        }
        Ok(data)
    }

    fn decode(&mut self, pos: u64, n: usize, plain: bool, max: usize) -> Result<Vec<u8>> {
        if n == 0 || n > max {
            return Err(INVALID);
        }
        let data = self.raw(pos, n)?;
        if plain {
            return Ok(data);
        }
        match self.codec {
            1 => super::inflate_bounded(&data, max),
            3 => lzo::decode(&data, max),
            4 => super::unxz_bounded(&data, max),
            _ => return Err("unsupported SquashFS compressor"),
        }
        .filter(|v| !v.is_empty())
        .ok_or("invalid compressed SquashFS block")
    }

    // Metadata references name the compressed block and the byte offset
    // inside its decoded payload. Records may cross several such blocks.
    fn metadata(&mut self, mut pos: u64, mut off: usize, len: usize, end: u64) -> Result<Vec<u8>> {
        if len > 1024 * 1024 || off >= META {
            return Err(INVALID);
        }
        let mut out = Vec::with_capacity(len);
        while out.len() < len {
            let region = usize::from(pos >= self.directories);
            if !self.cache[region]
                .as_ref()
                .is_some_and(|(key, _, _)| *key == pos)
            {
                self.metadata_budget = self.metadata_budget.checked_sub(1).ok_or(INVALID)?;
                let header = word(&self.raw(pos, 2)?, 0)?;
                let n = (header & 0x7fff) as usize;
                let start = pos.checked_add(2).ok_or(INVALID)?;
                let next = start.checked_add(n as u64).ok_or(INVALID)?;
                if next > end {
                    return Err(INVALID);
                }
                let block = self.decode(start, n, header & 0x8000 != 0, META)?;
                self.cache[region] = Some((pos, next, block));
            }
            let (_, next, block) = self.cache[region].as_ref().ok_or(INVALID)?;
            if *next > end {
                return Err(INVALID);
            }
            if off >= block.len() {
                return Err(INVALID);
            }
            let take = (len - out.len()).min(block.len() - off);
            out.extend_from_slice(&block[off..off + take]);
            off = 0;
            pos = *next;
        }
        Ok(out)
    }

    fn inode(&mut self, inode: u64, length: usize) -> Result<Vec<u8>> {
        let start = self.inodes.checked_add(inode >> 16).ok_or(INVALID)?;
        self.metadata(start, (inode & 65535) as usize, length, self.directories)
    }

    fn visit(
        &mut self,
        parent: u64,
        mut select: impl FnMut(&[u8], Kind, u64) -> Result<bool>,
    ) -> Result<Option<u64>> {
        let node = self.inode(parent, 32)?;
        let (start, offset, length) = match word(&node, 0)? {
            1 => (dword(&node, 16)?, word(&node, 26)?, word(&node, 24)? as u32),
            8 => (
                dword(&node, 24)?,
                word(&self.inode(parent, 40)?, 34)?,
                dword(&node, 20)?,
            ),
            _ => return Err("expected a directory, links are not followed"),
        };
        // The filesystem reserves three virtual bytes for dot and dot-dot.
        let len = length.checked_sub(3).ok_or(INVALID)? as usize;
        let pos = self.directories.checked_add(start as u64).ok_or(INVALID)?;
        let entries = self.metadata(pos, offset as usize, len, self.used)?;
        let mut at = 0;
        while at < entries.len() {
            let count = dword(&entries, at)?;
            if count > 255 {
                return Err(INVALID);
            }
            let block = dword(&entries, at + 4)? as u64;
            at += 12;
            for _ in 0..=count {
                let offset = word(&entries, at)? as u64;
                let kind = match word(&entries, at + 4)? {
                    1 | 8 => Kind::Directory,
                    2 | 9 => Kind::File,
                    3 | 10 => Kind::Link,
                    4..=7 | 11..=14 => Kind::Special,
                    _ => return Err(INVALID),
                };
                let n = word(&entries, at + 6)? as usize + 1;
                at += 8;
                if n > 256 {
                    return Err(INVALID);
                }
                let name = entries.get(at..at + n).ok_or(INVALID)?;
                if offset >= META as u64
                    || name == b"."
                    || name == b".."
                    || name.contains(&b'/')
                    || name.contains(&0)
                {
                    return Err(INVALID);
                }
                if select(name, kind, (block << 16) | offset)? {
                    return Ok(Some((block << 16) | offset));
                }
                at += n;
            }
        }
        Ok(None)
    }

    fn data(&mut self, pos: u64, desc: u32) -> Result<Vec<u8>> {
        let n = (desc & 0x00ff_ffff) as usize;
        if desc >> 25 != 0 || pos.checked_add(n as u64).ok_or(INVALID)? > self.inodes {
            return Err(INVALID);
        }
        self.decode(pos, n, desc & (1 << 24) != 0, self.block)
    }

    fn file(&mut self, inode: u64, limit: usize) -> Result<Vec<u8>> {
        self.window(inode, limit, 0, limit)
    }

    fn window(&mut self, inode: u64, limit: usize, begin: usize, count: usize) -> Result<Vec<u8>> {
        let node = self.inode(inode, 32)?;
        let (header, mut pos, size, frag, off) = match word(&node, 0)? {
            2 => (
                32,
                dword(&node, 16)? as u64,
                dword(&node, 28)? as u64,
                dword(&node, 20)?,
                dword(&node, 24)?,
            ),
            9 => {
                let ext = self.inode(inode, 56)?;
                (
                    56,
                    qword(&ext, 16)?,
                    qword(&ext, 24)?,
                    dword(&ext, 44)?,
                    dword(&ext, 48)?,
                )
            }
            _ => return Err("expected a regular file, links are not followed"),
        };
        if size > limit as u64 {
            return Err("SquashFS file exceeds requested size limit");
        }
        let size = size as usize;
        let blocks = if frag == u32::MAX {
            size.div_ceil(self.block)
        } else {
            size / self.block
        };
        let node = self.inode(inode, header + blocks * 4)?;
        let end = begin.saturating_add(count).min(size);
        let mut out = Vec::new();
        if begin >= end {
            return Ok(out);
        }
        out.try_reserve_exact(end - begin)
            .map_err(|_| "insufficient memory for file")?;
        for i in 0..blocks {
            let at = i * self.block;
            if at >= end {
                break;
            }
            let desc = dword(&node, header + 4 * i)?;
            let expected = (size - at).min(self.block);
            if begin < at + expected {
                let first = begin.saturating_sub(at);
                let last = (end - at).min(expected);
                if desc == 0 {
                    out.resize(out.len() + last - first, 0);
                } else {
                    let block = self.data(pos, desc)?;
                    if block.len() != expected {
                        return Err(INVALID);
                    }
                    out.extend_from_slice(&block[first..last]);
                }
            }
            pos = pos
                .checked_add((desc & 0x00ff_ffff) as u64)
                .ok_or(INVALID)?;
            if desc >> 25 != 0 || pos > self.inodes {
                return Err(INVALID);
            }
        }
        let at = blocks * self.block;
        if at < end {
            if frag >= self.fragment_count {
                return Err(INVALID);
            }
            // Each 8 KiB table block holds 512 sixteen-byte descriptors.
            let index = self
                .fragments
                .checked_add((frag as u64 / 512) * 8)
                .ok_or(INVALID)?;
            let start = qword(&self.raw(index, 8)?, 0)?;
            let entry = self.metadata(start, frag as usize % 512 * 16, 16, index)?;
            let block = self.data(qword(&entry, 0)?, dword(&entry, 8)?)?;
            let tail = block
                .get(off as usize..)
                .and_then(|b| b.get(..size - at))
                .ok_or(INVALID)?;
            out.extend_from_slice(&tail[begin.saturating_sub(at)..end - at]);
        }
        Ok(out)
    }
}

/// A validated directory record. Parent indices refer to earlier callbacks.
pub struct Record<'a> {
    pub parent: usize,
    pub name: &'a str,
    pub mode: u16,
    pub mtime: u32,
    pub inode: u64,
    pub kind: Kind,
    pub size: usize,
    pub link: Option<&'a str>,
}

/// Read only data blocks that intersect the requested interval. The inode
/// reference is from walk() on the same immutable image.
pub fn read_range(
    read: impl FnMut(u64, &mut [u8]) -> bool,
    size: u64,
    inode: u64,
    limit: usize,
    begin: usize,
    count: usize,
) -> Result<Vec<u8>> {
    let (mut image, _) = lookup(read, size, "")?;
    image.window(inode, limit, begin, count)
}

/// Visit a bounded filesystem in parent-first order. The root has index
/// zero. Link values are metadata only. Never traverse them here.
pub fn walk_index(
    read: impl FnMut(u64, &mut [u8]) -> bool,
    size: u64,
    nodes: usize,
    file_limit: usize,
    mut emit: impl FnMut(Record<'_>) -> Result<()>,
) -> Result<()> {
    let (mut image, root) = lookup(read, size, "")?;
    if nodes == 0 || !matches!(image.codec, 1 | 3 | 4) {
        return Err(INVALID);
    }
    image.metadata_budget = nodes.min(65536);
    let mut queue = vec![(0, Vec::new(), root, Kind::Directory, 0)];
    let mut index = 0;
    let mut strings = 4 << 20;
    while index < queue.len() {
        let (parent, name, inode, kind, depth) = &queue[index];
        let (inode, depth) = (*inode, *depth);
        let header = image.inode(inode, 16)?;
        let mut target = None;
        let size = match (*kind, word(&header, 0)?) {
            (Kind::Directory, 1 | 8) | (Kind::Special, 4 | 5 | 11 | 12) => 0,
            (Kind::File, 2) => dword(&image.inode(inode, 32)?, 28)? as u64,
            (Kind::File, 9) => qword(&image.inode(inode, 32)?, 24)?,
            (Kind::Link, 3 | 10) => {
                let n = dword(&image.inode(inode, 24)?, 20)? as usize;
                if !(1..=4095).contains(&n) || n > strings {
                    return Err(INVALID);
                }
                strings -= n;
                let link = image.inode(inode, 24 + n)?;
                if link[24..].contains(&0) {
                    return Err(INVALID);
                }
                target = Some(link);
                n as u64
            }
            _ => return Err("unsupported SquashFS inode type"),
        };
        if size > file_limit as u64 {
            return Err(INVALID);
        }
        emit(Record {
            parent: *parent,
            name: core::str::from_utf8(name).map_err(|_| INVALID)?,
            mode: word(&header, 2)?,
            mtime: dword(&header, 8)?,
            kind: *kind,
            inode,
            size: size as usize,
            link: target
                .as_ref()
                .map(|b| core::str::from_utf8(&b[24..]))
                .transpose()
                .map_err(|_| INVALID)?,
        })?;
        if *kind == Kind::Directory {
            image.visit(inode, |name, kind, child| {
                if queue.len() >= nodes || depth >= 32 || name.len() > 255 || name.len() > strings {
                    return Err(INVALID);
                }
                strings -= name.len();
                queue.push((index, name.to_vec(), child, kind, depth + 1));
                Ok(false)
            })?;
        }
        index += 1;
    }
    Ok(())
}
