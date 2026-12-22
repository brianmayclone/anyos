//! An open executable is pinned by its VFS handle, not a file-sized Vec.
//! Header parsing, the shebang check and all PT_LOAD reads use this handle.
use super::{elf, is_elf};
use crate::fs::{file::FileFlags, vfs};
use alloc::vec::Vec;

pub struct LinuxImage {
    pub(super) fd: u32,
    pub(super) size: u64,
    start: u64,
    prefix: Vec<u8>,
    table: Vec<u8>,
}

impl Drop for LinuxImage {
    fn drop(&mut self) {
        vfs::decref(self.fd);
    }
}

impl LinuxImage {
    /// Same page tags as private file mappings (see file_cow). They only
    /// find candidates: contents are always compared before sharing.
    #[cfg(target_arch = "x86_64")]
    pub(super) fn page_tag(&self) -> Option<impl Fn(u64) -> u32> {
        if !crate::memory::virtual_mem::file_cow::prepare() {
            return None;
        }
        let (path, _, _) = vfs::file_mapping_source(self.fd)?;
        let hash = path.bytes().fold(0x811c_9dc5u32, |hash, b| {
            (hash ^ b as u32).wrapping_mul(0x0100_0193)
        });
        let start = self.start;
        Some(move |offset: u64| {
            let number = (start + offset) >> 12;
            hash.wrapping_add(number as u32) ^ (number >> 32) as u32
        })
    }

    pub fn open(path: &str) -> Result<Self, &'static str> {
        let fd =
            vfs::open(path, FileFlags::READ_ONLY).map_err(|_| "Failed to read program file")?;
        Self::from_owned_fd(fd)
    }

    /// Take one already pinned VFS reference, including on failure. All
    /// reads are positional, so dup'd file descriptions retain their offset.
    pub(crate) fn from_owned_fd(fd: u32) -> Result<Self, &'static str> {
        let mut file = Self {
            fd,
            size: 0,
            start: 0,
            prefix: Vec::new(),
            table: Vec::new(),
        };
        file.size = vfs::fstat(fd).map_err(|_| "Failed to stat program file")?.1;
        Self::with_headers(file)
    }

    /// Keep a pinned, bounded view of a stored ELF in a system APK.
    pub(super) fn region(mut self, start: u64, length: u64) -> Result<Self, &'static str> {
        if start.checked_add(length).is_none_or(|end| end > self.size) {
            return Err("AXE: invalid library bounds");
        }
        self.start += start;
        self.size = length;
        self.prefix.clear();
        self.table.clear();
        Self::with_headers(self)
    }

    fn with_headers(mut file: Self) -> Result<Self, &'static str> {
        let mut prefix = buffer(file.size.min(4096) as usize)?;
        file.read_exact(0, &mut prefix)?;
        if is_elf(&prefix) {
            let layout = elf::Layout::parse(&prefix)?;
            let off = layout.offset as u64;
            let len = layout.table_size();
            if off.checked_add(len as u64).is_none_or(|end| end > file.size) {
                return Err("Invalid ELF program header table");
            }
            if off + len as u64 > prefix.len() as u64 {
                let mut table = buffer(len)?;
                file.read_exact(off, &mut table)?;
                file.table = table;
            }
        }
        file.prefix = prefix;
        Ok(file)
    }

    pub fn prefix(&self) -> &[u8] {
        &self.prefix
    }

    pub(super) fn program_headers(&self, off: usize, len: usize) -> Result<&[u8], &'static str> {
        let data = if self.table.is_empty() {
            self.prefix.get(off..).unwrap_or_default()
        } else {
            &self.table
        };
        data.get(..len).ok_or("Invalid ELF64 program header table")
    }

    pub(super) fn read_exact(&self, offset: u64, buf: &mut [u8]) -> Result<(), &'static str> {
        if offset
            .checked_add(buf.len() as u64)
            .is_none_or(|end| end > self.size)
        {
            return Err("ELF64 read out of bounds");
        }
        let mut done = 0;
        if offset < self.prefix.len() as u64 {
            let cached = &self.prefix[offset as usize..];
            done = buf.len().min(cached.len());
            buf[..done].copy_from_slice(&cached[..done]);
        }
        while done < buf.len() {
            let n = vfs::read_at(self.fd, self.start + offset + done as u64, &mut buf[done..])
                .map_err(|_| "Failed to read ELF64 segment")?;
            if n == 0 || n > buf.len() - done {
                return Err("Short read of ELF64 segment");
            }
            done += n;
        }
        Ok(())
    }
}

pub(super) fn buffer(len: usize) -> Result<Vec<u8>, &'static str> {
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(len)
        .map_err(|_| "ELF64 out of memory")?;
    bytes.resize(len, 0);
    Ok(bytes)
}
