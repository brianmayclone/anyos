//! Bounded, read-only firmware I/O. Open the file once so validation and
//! reading cannot accidentally use different paths or file descriptors.
use crate::fs::{file::FileFlags, vfs};
use alloc::vec::Vec;

pub(crate) struct File {
    fd: u32,
    pub size: usize,
}

impl Drop for File {
    fn drop(&mut self) {
        vfs::decref(self.fd);
    }
}

impl File {
    pub fn open(path: &str) -> Option<Self> {
        let fd = vfs::open(path, FileFlags::READ_ONLY).ok()?;
        let mut file = File { fd, size: 0 };
        file.size = usize::try_from(vfs::fstat(fd).ok()?.1).ok()?;
        Some(file)
    }

    pub fn contents(&self, limit: usize) -> Option<Vec<u8>> {
        if self.size == 0 || self.size > limit {
            return None;
        }
        let mut buf = Vec::new();
        buf.try_reserve_exact(self.size).ok()?;
        buf.resize(self.size, 0);
        self.read_exact(0, &mut buf)?;
        Some(buf)
    }

    pub fn read_exact(&self, mut offset: usize, mut dst: &mut [u8]) -> Option<()> {
        if offset.checked_add(dst.len())? > self.size {
            return None;
        }
        while !dst.is_empty() {
            let n = vfs::read_at(self.fd, offset as u64, dst).ok()?;
            if n == 0 || n > dst.len() {
                return None;
            }
            offset += n;
            dst = &mut dst[n..];
        }
        Some(())
    }
}
