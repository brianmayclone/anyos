// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! RamFS — in-memory filesystem with inode-based storage.
//!
//! Used as the writable upper layer for OverlayFS when booting from CD-ROM.
//! All data lives in kernel heap memory and is lost on reboot. The layer has a
//! limit, and a full one answers NoSpace instead of taking the kernel's memory.
//! Names are compared without regard to case, as in the ISO below it.

use crate::fs::file::{DirEntry, FileType};
use crate::fs::vfs::FsError;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

/// What a node costs besides its name and its content
const NODE_COST: usize = 256;
/// A growing file gets at most this much in advance.
const MAX_AHEAD: usize = 16 << 20;

/// A single node (file or directory) in the RamFS.
struct RamNode {
    file_type: FileType,
    /// File content bytes (empty for directories).
    data: Vec<u8>,
    /// Directory children: (name, inode_index).
    children: Vec<(String, u32)>,
    /// No name leads here any more. Open files may still use the content.
    unlinked: bool,
    /// The memory is given back. The number is never used again, because caches
    /// may still know the file by it.
    free: bool,
}

/// In-memory filesystem. Inode 0 is always the root directory.
pub struct RamFs {
    nodes: Vec<RamNode>,
    /// Nodes that `reclaim` has to look at
    unlinked: usize,
    used: usize,
    limit: usize,
}

impl RamFs {
    /// An empty root directory that may grow to `limit` bytes.
    pub fn new(limit: usize) -> Self {
        let root = RamNode {
            file_type: FileType::Directory,
            data: Vec::new(),
            children: Vec::new(),
            unlinked: false,
            free: false,
        };
        RamFs { nodes: vec![root], unlinked: 0, used: 0, limit }
    }

    pub fn used(&self) -> usize {
        self.used
    }

    /// Whether `reclaim` may find something.
    pub fn has_unlinked(&self) -> bool {
        self.unlinked != 0
    }

    fn node(&self, inode: u32) -> Result<&RamNode, FsError> {
        self.nodes.get(inode as usize).filter(|node| !node.free).ok_or(FsError::NotFound)
    }

    fn node_mut(&mut self, inode: u32) -> Result<&mut RamNode, FsError> {
        self.nodes.get_mut(inode as usize).filter(|node| !node.free).ok_or(FsError::NotFound)
    }

    fn directory(&self, inode: u32) -> Result<&RamNode, FsError> {
        let node = self.node(inode)?;
        if node.file_type != FileType::Directory {
            return Err(FsError::NotADirectory);
        }
        Ok(node)
    }

    fn file_mut(&mut self, inode: u32) -> Result<&mut RamNode, FsError> {
        let node = self.node_mut(inode)?;
        if node.file_type == FileType::Directory {
            return Err(FsError::IsADirectory);
        }
        Ok(node)
    }

    /// A new node without a name
    fn alloc_node(&mut self, file_type: FileType) -> Result<u32, FsError> {
        if self.used + NODE_COST > self.limit {
            return Err(FsError::NoSpace);
        }
        self.nodes.try_reserve(1).map_err(|_| FsError::NoSpace)?;
        self.nodes.push(RamNode {
            file_type,
            data: Vec::new(),
            children: Vec::new(),
            unlinked: true,
            free: false,
        });
        self.used += NODE_COST;
        self.unlinked += 1;
        Ok((self.nodes.len() - 1) as u32)
    }

    fn child(node: &RamNode, name: &str) -> Option<usize> {
        node.children.iter().position(|(n, _)| n.eq_ignore_ascii_case(name))
    }

    /// Give a node without a name one.
    pub fn attach(&mut self, parent_inode: u32, name: &str, inode: u32) -> Result<(), FsError> {
        if Self::child(self.directory(parent_inode)?, name).is_some() {
            return Err(FsError::AlreadyExists);
        }
        if self.used + name.len() > self.limit {
            return Err(FsError::NoSpace);
        }
        let mut own = String::new();
        own.try_reserve_exact(name.len()).map_err(|_| FsError::NoSpace)?;
        own.push_str(name);
        let parent = &mut self.nodes[parent_inode as usize];
        parent.children.try_reserve(1).map_err(|_| FsError::NoSpace)?;
        parent.children.push((own, inode));
        self.used += name.len();
        self.nodes[inode as usize].unlinked = false;
        self.unlinked -= 1;
        Ok(())
    }

    /// Take the name away from a file or directory, which stays usable.
    pub fn detach(&mut self, parent_inode: u32, name: &str) -> Result<u32, FsError> {
        let pos = Self::child(self.directory(parent_inode)?, name).ok_or(FsError::NotFound)?;
        let (old, inode) = self.nodes[parent_inode as usize].children.remove(pos);
        self.used -= old.len();
        self.nodes[inode as usize].unlinked = true;
        self.unlinked += 1;
        Ok(inode)
    }

    /// Free everything without a name that `in_use` does not claim.
    pub fn reclaim(&mut self, in_use: impl Fn(u32) -> bool) {
        if self.unlinked == 0 {
            return;
        }
        let mut waiting: Vec<u32> = (0..self.nodes.len() as u32)
            .filter(|&i| self.nodes[i as usize].unlinked && !self.nodes[i as usize].free)
            .collect();
        while let Some(inode) = waiting.pop() {
            // What was in a deleted directory has lost its name, too.
            let children = core::mem::take(&mut self.nodes[inode as usize].children);
            for (name, child) in children {
                self.used -= name.len();
                self.nodes[child as usize].unlinked = true;
                self.unlinked += 1;
                waiting.push(child);
            }
            if in_use(inode) {
                continue;
            }
            let node = &mut self.nodes[inode as usize];
            self.used -= NODE_COST - core::mem::size_of::<RamNode>() + node.data.capacity();
            node.data = Vec::new();
            node.free = true;
            self.unlinked -= 1;
        }
    }

    /// Resolve a path to (inode, file_type, size). Path must start with "/".
    pub fn lookup(&self, path: &str) -> Result<(u32, FileType, u64), FsError> {
        let mut inode = 0u32;
        for component in path.split('/').filter(|s| !s.is_empty()) {
            let node = self.directory(inode)?;
            inode = node.children[Self::child(node, component).ok_or(FsError::NotFound)?].1;
        }
        let node = self.node(inode)?;
        Ok((inode, node.file_type, node.data.len() as u64))
    }

    /// Read bytes from a file at the given offset.
    pub fn read_file(&self, inode: u32, offset: u64, buf: &mut [u8]) -> Result<usize, FsError> {
        let node = self.node(inode)?;
        if node.file_type == FileType::Directory {
            return Err(FsError::IsADirectory);
        }
        if offset >= node.data.len() as u64 {
            return Ok(0); // EOF
        }
        let data = &node.data[offset as usize..];
        let count = buf.len().min(data.len());
        buf[..count].copy_from_slice(&data[..count]);
        Ok(count)
    }

    /// Make room for `len` bytes, with some in advance if the limit allows it.
    fn grow(&mut self, inode: u32, len: usize) -> Result<(), FsError> {
        let left = self.limit.saturating_sub(self.used);
        let data = &mut self.file_mut(inode)?.data;
        let before = data.capacity();
        if len <= before {
            return Ok(());
        }
        let ahead = len.max((before * 2).min(len.saturating_add(MAX_AHEAD)));
        let enough = [ahead, len].into_iter().any(|want| {
            want - before <= left && data.try_reserve_exact(want - data.len()).is_ok()
        });
        let after = data.capacity();
        self.used += after - before;
        if enough { Ok(()) } else { Err(FsError::NoSpace) }
    }

    /// Write bytes to a file at the given offset, extending the file if needed.
    /// Returns new size.
    pub fn write_file(&mut self, inode: u32, offset: u64, buf: &[u8]) -> Result<u64, FsError> {
        let start = usize::try_from(offset).map_err(|_| FsError::NoSpace)?;
        let end = start.checked_add(buf.len()).ok_or(FsError::NoSpace)?;
        self.grow(inode, end)?;
        let data = &mut self.file_mut(inode)?.data;
        if end > data.len() {
            data.resize(end, 0);
        }
        data[start..end].copy_from_slice(buf);
        Ok(data.len() as u64)
    }

    /// A new file without a name, `size` bytes long and filled by `fill`.
    pub fn new_file(
        &mut self,
        size: usize,
        fill: impl FnOnce(&mut [u8]) -> Result<(), FsError>,
    ) -> Result<u32, FsError> {
        let inode = self.alloc_node(FileType::Regular)?;
        self.grow(inode, size)?;
        let data = &mut self.file_mut(inode)?.data;
        data.resize(size, 0);
        fill(data)?;
        Ok(inode)
    }

    /// Create a file or directory in a directory. Returns its inode.
    pub fn create(&mut self, parent_inode: u32, name: &str, file_type: FileType) -> Result<u32, FsError> {
        if Self::child(self.directory(parent_inode)?, name).is_some() {
            return Err(FsError::AlreadyExists);
        }
        let inode = self.alloc_node(file_type)?;
        self.attach(parent_inode, name, inode)?;
        Ok(inode)
    }

    /// Ensure a full directory path exists, creating intermediate dirs as needed.
    /// Returns the inode of the deepest directory.
    pub fn ensure_dir_path(&mut self, path: &str) -> Result<u32, FsError> {
        let mut current = 0u32;
        for component in path.split('/').filter(|s| !s.is_empty()) {
            let node = self.directory(current)?;
            current = match Self::child(node, component) {
                Some(pos) => node.children[pos].1,
                None => self.create(current, component, FileType::Directory)?,
            };
        }
        self.directory(current)?;
        Ok(current)
    }

    /// List directory entries.
    pub fn read_dir(&self, inode: u32) -> Result<Vec<DirEntry>, FsError> {
        let node = self.directory(inode)?;
        let mut entries = Vec::new();
        for (name, child_idx) in &node.children {
            let child = self.node(*child_idx)?;
            entries.push(DirEntry {
                atime: 0,
                mtime_nsec: 0,
                mtime: 0,
                dos_attrs: 0,
                name: name.clone(),
                file_type: child.file_type,
                size: child.data.len() as u64,
                is_symlink: false,
                uid: 0,
                gid: 0,
                mode: 0xFFF,
            });
        }
        Ok(entries)
    }

    /// Truncate a file to zero length.
    pub fn truncate_file(&mut self, inode: u32) -> Result<(), FsError> {
        let data = core::mem::take(&mut self.file_mut(inode)?.data);
        self.used -= data.capacity();
        Ok(())
    }

    /// Get file size.
    pub fn file_size(&self, inode: u32) -> Result<u64, FsError> {
        Ok(self.node(inode)?.data.len() as u64)
    }
}
