//! An open executable is pinned by its VFS handle, not a file-sized Vec.
//! Header parsing, the shebang check and all PT_LOAD reads use this handle.
use super::{elf_class, is_elf, Elf64Header, Elf64Phdr, ELFCLASS64};
use crate::fs::{file::FileFlags, vfs};
use alloc::vec::Vec;

pub struct LinuxImage {
    fd: u32,
    pub(super) size: u64,
    prefix: Vec<u8>,
    table: Vec<u8>,
}

impl Drop for LinuxImage {
    fn drop(&mut self) {
        vfs::decref(self.fd);
    }
}

impl LinuxImage {
    pub fn open(path: &str) -> Result<Self, &'static str> {
        let fd =
            vfs::open(path, FileFlags::READ_ONLY).map_err(|_| "Failed to read program file")?;
        let mut file = Self {
            fd,
            size: 0,
            prefix: Vec::new(),
            table: Vec::new(),
        };
        file.size = vfs::fstat(fd).map_err(|_| "Failed to stat program file")?.1;
        let mut prefix = buffer(file.size.min(4096) as usize)?;
        file.read_exact(0, &mut prefix)?;
        if prefix.len() >= core::mem::size_of::<Elf64Header>()
            && is_elf(&prefix)
            && elf_class(&prefix) == ELFCLASS64
        {
            // This packed header has no alignment requirement. ELF fields are
            // integers, validated before they are used for allocation or I/O.
            let hdr = unsafe { &*prefix.as_ptr().cast::<Elf64Header>() };
            let off = hdr.e_phoff;
            let stride = hdr.e_phentsize as usize;
            let count = hdr.e_phnum as usize;
            let len = stride.checked_mul(count).ok_or("ELF64 table overflow")?;
            // Linux's ELF loader also bounds the program header table to 64 KiB.
            if stride < core::mem::size_of::<Elf64Phdr>()
                || len == 0
                || len > 65536
                || off
                    .checked_add(len as u64)
                    .is_none_or(|end| end > file.size)
            {
                return Err("Invalid ELF64 program header table");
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
            let n = vfs::read_at(self.fd, offset + done as u64, &mut buf[done..])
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
