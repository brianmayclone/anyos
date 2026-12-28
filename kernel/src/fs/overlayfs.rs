// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! OverlayFS — union mount with writable RAM layer over read-only ISO 9660.
//!
//! When anyOS boots from a CD-ROM (ISO 9660 as root), the OverlayFS provides
//! transparent read-write access:
//!   - **Lower layer**: ISO 9660 (read-only, unchanged)
//!   - **Upper layer**: RamFS (in-memory, writable)
//!
//! Lookup order: upper (RamFS) → whiteouts → lower (ISO 9660).
//! All writes, creates, and mkdirs go to the upper layer. A file of the ISO is
//! copied there by the first write. A "whiteout" hides a path of the ISO and
//! everything below it, and stays when the name is used again.
//!
//! Inode encoding for open files:
//!   - Bit 31 set (`OVERLAY_RAM_BIT`): data lives in RamFS (lower 31 bits = ram inode)
//!   - Bit 31 clear: data lives in ISO 9660 (inode = LBA as from ISO lookup)
//!
//! A file that was opened before it was copied still has the inode of the ISO.
//! `copied` leads it to the copy, so that all handles see the same content.

use crate::fs::file::{DirEntry, FileType};
use crate::fs::iso9660::Iso9660Fs;
use crate::fs::ramfs::RamFs;
use crate::fs::vfs::FsError;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

/// Bit flag: when set in an overlay inode, the data lives in RamFS.
pub const OVERLAY_RAM_BIT: u32 = 0x8000_0000;

/// The read-only layer
pub trait Lower {
    fn lookup(&self, path: &str) -> Result<(u32, FileType, u32), FsError>;
    fn read_file(&self, inode: u32, offset: u32, buf: &mut [u8], size: u32) -> Result<usize, FsError>;
    fn read_dir(&self, inode: u32, size: u32) -> Result<Vec<DirEntry>, FsError>;
}

impl Lower for Iso9660Fs {
    fn lookup(&self, path: &str) -> Result<(u32, FileType, u32), FsError> {
        Iso9660Fs::lookup(self, path)
    }
    fn read_file(&self, inode: u32, offset: u32, buf: &mut [u8], size: u32) -> Result<usize, FsError> {
        Iso9660Fs::read_file(self, inode, offset, buf, size)
    }
    fn read_dir(&self, inode: u32, size: u32) -> Result<Vec<DirEntry>, FsError> {
        Iso9660Fs::read_dir(self, inode, size)
    }
}

pub struct OverlayFs {
    /// Writable upper layer (in-memory).
    ram: RamFs,
    /// Paths of the ISO that are hidden, in the form of `key`.
    whiteouts: BTreeSet<String>,
    /// Inode of the ISO and path in the form of `key` → copy in RAM. Different
    /// files can share an inode, for example empty ones.
    copied: BTreeMap<(u32, String), u32>,
}

impl OverlayFs {
    pub fn new(limit: usize) -> Self {
        OverlayFs {
            ram: RamFs::new(limit),
            whiteouts: BTreeSet::new(),
            copied: BTreeMap::new(),
        }
    }

    /// The path with a leading "/", without a trailing or double one.
    fn norm(path: &str) -> String {
        let mut norm = String::new();
        for part in path.split('/').filter(|part| !part.is_empty()) {
            norm.push('/');
            norm.push_str(part);
        }
        if norm.is_empty() {
            norm.push('/');
        }
        norm
    }

    /// The ISO finds names in any case, so its paths are compared like this.
    fn key(norm: &str) -> String {
        norm.to_ascii_lowercase()
    }

    /// The path or a directory on the way to it was deleted from the ISO.
    fn is_hidden(&self, norm: &str) -> bool {
        if self.whiteouts.is_empty() {
            return false;
        }
        let key = Self::key(norm);
        self.whiteouts.contains(&key)
            || key.match_indices('/').any(|(end, _)| end > 0 && self.whiteouts.contains(&key[..end]))
    }

    fn lookup_lower(&self, iso: &dyn Lower, norm: &str) -> Result<(u32, FileType, u32), FsError> {
        if self.is_hidden(norm) {
            return Err(FsError::NotFound);
        }
        iso.lookup(norm)
    }

    /// Look up a path. Returns (overlay_inode, file_type, size).
    pub fn lookup(&self, iso: &dyn Lower, path: &str) -> Result<(u32, FileType, u64), FsError> {
        let norm = Self::norm(path);
        // Root directory always exists
        if norm == "/" {
            return Ok((OVERLAY_RAM_BIT, FileType::Directory, 0));
        }
        if let Ok((inode, ft, size)) = self.ram.lookup(&norm) {
            return Ok((inode | OVERLAY_RAM_BIT, ft, size));
        }
        let (inode, ft, size) = self.lookup_lower(iso, &norm)?;
        Ok((inode, ft, size as u64))
    }

    /// Where the content of an open file is now, and how long it is.
    pub fn current(&self, inode: u32, path: &str, size: u64) -> (u32, u64) {
        let ram = if inode & OVERLAY_RAM_BIT != 0 {
            Some(inode & !OVERLAY_RAM_BIT)
        } else if self.copied.is_empty() {
            None
        } else {
            self.copied.get(&(inode, Self::key(&Self::norm(path)))).copied()
        };
        match ram.and_then(|ram| Some((ram, self.ram.file_size(ram).ok()?))) {
            Some((ram, size)) => (ram | OVERLAY_RAM_BIT, size),
            None => (inode, size),
        }
    }

    /// Read bytes from a file. The inode and the size come from `current`.
    pub fn read_file(
        &self,
        iso: &dyn Lower,
        inode: u32,
        offset: u64,
        buf: &mut [u8],
        file_size: u64,
    ) -> Result<usize, FsError> {
        if inode & OVERLAY_RAM_BIT != 0 {
            self.ram.read_file(inode & !OVERLAY_RAM_BIT, offset, buf)
        } else {
            // On-disk sizes are 32-bit — offsets at or past 4 GiB saturate and
            // read 0 bytes past EOF.
            iso.read_file(
                inode,
                offset.min(u32::MAX as u64) as u32,
                buf,
                file_size.min(u32::MAX as u64) as u32,
            )
        }
    }

    /// Copy a file of the ISO to RAM, without a name.
    fn copy(&mut self, iso: &dyn Lower, inode: u32, size: u32) -> Result<u32, FsError> {
        self.ram.new_file(size as usize, |data| {
            // A copy with a gap must never replace the file.
            if iso.read_file(inode, 0, data, size)? != data.len() {
                return Err(FsError::IoError);
            }
            Ok(())
        })
    }

    /// Put a copy in the place of the file on the ISO.
    fn publish(&mut self, norm: &str, inode: u32, ram: u32) -> Result<(), FsError> {
        let (parent, name) = split(norm)?;
        let parent = self.ram.ensure_dir_path(parent)?;
        self.ram.attach(parent, name, ram)?;
        self.copied.insert((inode, Self::key(norm)), ram);
        Ok(())
    }

    /// Write bytes to a file, after copying it to RAM if it is on the ISO.
    /// Returns (new_overlay_inode, new_size).
    pub fn write_file(
        &mut self,
        iso: &dyn Lower,
        inode: u32,
        offset: u64,
        buf: &[u8],
        file_size: u64,
        path: &str,
    ) -> Result<(u32, u64), FsError> {
        let (inode, size) = self.current(inode, path, file_size);
        if inode & OVERLAY_RAM_BIT != 0 {
            return Ok((inode, self.ram.write_file(inode & !OVERLAY_RAM_BIT, offset, buf)?));
        }
        let norm = Self::norm(path);
        let ram = self.copy(iso, inode, size as u32)?;
        let new_size = self.ram.write_file(ram, offset, buf)?;
        if self.lookup(iso, &norm).is_ok_and(|(now, ..)| now == inode) {
            self.publish(&norm, inode, ram)?;
        } else {
            // Deleted since. The name may belong to another file by now.
            self.copied.insert((inode, Self::key(&norm)), ram);
        }
        Ok((ram | OVERLAY_RAM_BIT, new_size))
    }

    /// Create a new file. Always in the upper layer.
    /// Returns the overlay inode.
    pub fn create_file(&mut self, path: &str) -> Result<u32, FsError> {
        let norm = Self::norm(path);
        let (parent, name) = split(&norm)?;
        let parent = self.ram.ensure_dir_path(parent)?;
        Ok(self.ram.create(parent, name, FileType::Regular)? | OVERLAY_RAM_BIT)
    }

    /// Create a directory. Always in the upper layer.
    pub fn mkdir(&mut self, iso: &dyn Lower, path: &str) -> Result<(), FsError> {
        let norm = Self::norm(path);
        if self.lookup(iso, &norm).is_ok() {
            return Err(FsError::AlreadyExists);
        }
        let (parent, name) = split(&norm)?;
        let parent = self.ram.ensure_dir_path(parent)?;
        self.ram.create(parent, name, FileType::Directory)?;
        Ok(())
    }

    /// Take the name in the upper layer away and hide the one on the ISO.
    fn remove(&mut self, iso: &dyn Lower, norm: &str) -> Result<Option<u32>, FsError> {
        let hide = self.lookup_lower(iso, norm).is_ok();
        let mut gone = None;
        if self.ram.lookup(norm).is_ok() {
            let (parent, name) = split(norm)?;
            let (parent, ..) = self.ram.lookup(parent)?;
            gone = Some(self.ram.detach(parent, name)?);
        }
        if hide {
            self.whiteouts.insert(Self::key(norm));
        }
        Ok(gone)
    }

    /// Delete a file or an empty directory.
    pub fn delete(&mut self, iso: &dyn Lower, path: &str) -> Result<(), FsError> {
        let norm = Self::norm(path);
        let (_, file_type, _) = self.lookup(iso, &norm)?;
        if file_type == FileType::Directory && !self.read_dir(iso, &norm)?.is_empty() {
            return Err(FsError::DirectoryNotEmpty);
        }
        self.remove(iso, &norm)?;
        Ok(())
    }

    /// Whether deleted files still take memory.
    pub fn has_unlinked(&self) -> bool {
        self.ram.has_unlinked()
    }

    /// Free the memory of deleted files. `open` has inode and path of all open
    /// files, and their content stays.
    pub fn reclaim<'a>(&mut self, open: impl Iterator<Item = (u32, &'a str)>) {
        let used: BTreeSet<u32> = open
            .map(|(inode, path)| self.current(inode, path, 0).0)
            .filter(|inode| inode & OVERLAY_RAM_BIT != 0)
            .map(|inode| inode & !OVERLAY_RAM_BIT)
            .collect();
        self.ram.reclaim(|inode| used.contains(&inode));
        let ram = &self.ram;
        self.copied.retain(|_, inode| ram.file_size(*inode).is_ok());
    }

    /// Copy a directory of the ISO with everything in it that is not yet in
    /// RAM. The ISO has only a few levels.
    fn copy_dir(&mut self, iso: &dyn Lower, norm: &str) -> Result<(), FsError> {
        self.ram.ensure_dir_path(norm)?;
        let Ok((inode, FileType::Directory, size)) = self.lookup_lower(iso, norm) else {
            return Ok(());
        };
        for entry in iso.read_dir(inode, size)? {
            let path = join(norm, &entry.name);
            let ram = self.ram.lookup(&path);
            let Ok((inode, file_type, size)) = self.lookup_lower(iso, &path) else { continue };
            match (file_type, ram) {
                (FileType::Directory, Err(_) | Ok((_, FileType::Directory, _))) => self.copy_dir(iso, &path)?,
                (FileType::Directory, _) | (_, Ok(_)) => {}
                _ => {
                    let ram = self.copy(iso, inode, size)?;
                    self.publish(&path, inode, ram)?;
                }
            }
        }
        Ok(())
    }

    /// Rename a file or directory within the overlay.
    pub fn rename(&mut self, iso: &dyn Lower, old_path: &str, new_path: &str) -> Result<(), FsError> {
        let old = Self::norm(old_path);
        let new = Self::norm(new_path);
        let (inode, file_type, size) = self.lookup(iso, &old)?;
        let (old_key, new_key) = (Self::key(&old), Self::key(&new));
        let below = |key: &str, dir: &str| key.strip_prefix(dir).is_some_and(|rest| rest.starts_with('/'));
        if old == "/" || new == "/" || below(&new_key, &old_key) {
            return Err(FsError::InvalidPath);
        }
        if old == new {
            return Ok(());
        }
        let same = old_key == new_key; // only another case
        if !same {
            match (file_type == FileType::Directory, self.lookup(iso, &new)) {
                (true, Ok((_, FileType::Directory, _))) if !self.read_dir(iso, &new)?.is_empty() => {
                    return Err(FsError::DirectoryNotEmpty);
                }
                (true, Ok((_, other, _))) if other != FileType::Directory => return Err(FsError::NotADirectory),
                (false, Ok((_, FileType::Directory, _))) => return Err(FsError::IsADirectory),
                _ => {}
            }
        }
        // All that can run out of memory comes before the first change.
        if file_type == FileType::Directory {
            self.copy_dir(iso, &old)?;
        } else if inode & OVERLAY_RAM_BIT == 0 {
            let ram = self.copy(iso, inode, size as u32)?;
            self.publish(&old, inode, ram)?;
        }
        let (new_parent, new_name) = split(&new)?;
        let new_parent = self.ram.ensure_dir_path(new_parent)?;
        if !same {
            self.remove(iso, &new)?;
        }
        let ram = self.remove(iso, &old)?.ok_or(FsError::IoError)?;
        if let Err(e) = self.ram.attach(new_parent, new_name, ram) {
            // Back to the old name, which has just been given up.
            let (parent, name) = split(&old)?;
            let (parent, ..) = self.ram.lookup(parent)?;
            self.ram.attach(parent, name, ram)?;
            return Err(e);
        }
        // Open files follow to the new name.
        let moved: Vec<(u32, String)> = self
            .copied
            .keys()
            .filter(|(_, key)| *key == old_key || below(key, &old_key))
            .cloned()
            .collect();
        for key in moved {
            if let Some(ram) = self.copied.remove(&key) {
                let mut path = new_key.clone();
                path.push_str(&key.1[old_key.len()..]);
                self.copied.insert((key.0, path), ram);
            }
        }
        Ok(())
    }

    /// Read merged directory listing (upper + lower, minus whiteouts).
    pub fn read_dir(&self, iso: &dyn Lower, path: &str) -> Result<Vec<DirEntry>, FsError> {
        let norm = Self::norm(path);
        if self.lookup(iso, &norm)?.1 != FileType::Directory {
            return Err(FsError::NotADirectory);
        }
        let mut entries = match self.ram.lookup(&norm) {
            Ok((inode, ..)) => self.ram.read_dir(inode)?,
            Err(_) => Vec::new(),
        };
        if let Ok((inode, FileType::Directory, size)) = self.lookup_lower(iso, &norm) {
            let upper: BTreeSet<String> = entries.iter().map(|e| e.name.to_ascii_lowercase()).collect();
            for entry in iso.read_dir(inode, size)? {
                if !upper.contains(&entry.name.to_ascii_lowercase())
                    && !self.is_hidden(&join(&norm, &entry.name))
                {
                    entries.push(entry);
                }
            }
        }
        Ok(entries)
    }

    /// Stat a path through the overlay.
    pub fn stat(&self, iso: &dyn Lower, path: &str) -> Result<(FileType, u64), FsError> {
        let (_, ft, sz) = self.lookup(iso, path)?;
        Ok((ft, sz))
    }

    /// Truncate a file. If on ISO, an empty file in RAM takes its place.
    pub fn truncate(&mut self, iso: &dyn Lower, path: &str) -> Result<(), FsError> {
        let norm = Self::norm(path);
        let (inode, file_type, _) = self.lookup(iso, &norm)?;
        if file_type == FileType::Directory {
            return Err(FsError::IsADirectory);
        }
        if inode & OVERLAY_RAM_BIT != 0 {
            return self.ram.truncate_file(inode & !OVERLAY_RAM_BIT);
        }
        let ram = self.ram.new_file(0, |_| Ok(()))?;
        self.publish(&norm, inode, ram)
    }

    /// Bytes that the upper layer takes
    pub fn used(&self) -> usize {
        self.ram.used()
    }
}

fn join(dir: &str, name: &str) -> String {
    let mut path = String::from(dir.trim_end_matches('/'));
    path.push('/');
    path.push_str(name);
    path
}

/// Split "/System/hello.txt" into ("/System", "hello.txt").
fn split(norm: &str) -> Result<(&str, &str), FsError> {
    norm.rsplit_once('/').filter(|(_, name)| !name.is_empty()).ok_or(FsError::InvalidPath)
}

#[cfg(feature = "kunit")]
#[path = "overlayfs_test.rs"]
pub(crate) mod overlayfs_test;
