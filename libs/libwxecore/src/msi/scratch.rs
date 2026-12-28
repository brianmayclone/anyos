//! Single-worker MSI scratch. No PE-provided names, reused directories,
//! inherited handles or writable handles after sealing. Files live through
//! publish/rollback and are removed by their owning worker.
use super::{
    transaction::{check, Input},
    Content,
};
use alloc::{format, string::String, vec};
use anyos_std::fs;
use core::cell::Cell;

/// Also the limit for one file in the File table.
pub(crate) const MAX: usize = i32::MAX as usize;
pub(crate) const PULL: u32 = 0x52564737;
const BLOCK: usize = 65536;
const BAD_FD: u32 = u32::MAX;
const CLOEXEC: u32 = 0x10;

#[cfg(not(test))]
fn private(path: &str, _: bool) -> bool {
    // Native anyOS modes use an owner nibble, not POSIX bit positions.
    fs::chmod(path, 0xf00) == 0
}

#[cfg(test)]
fn private(path: &str, dir: bool) -> bool {
    fs::chmod_unix(path, if dir { 0o700 } else { 0o600 }) == 0
}

fn nonce() -> Option<u128> {
    let mut bytes = [0; 16];
    #[cfg(not(test))]
    if !anyos_std::sys::random_strong(&mut bytes) {
        return None;
    }
    #[cfg(test)]
    {
        use std::io::Read;
        std::fs::File::open("/dev/urandom")
            .ok()?
            .read_exact(&mut bytes)
            .ok()?;
    }
    Some(u128::from_le_bytes(bytes))
}

pub(crate) struct Scratch {
    dir: String,
    path: String,
    fd: Cell<u32>,
    created: bool,
    position: Cell<usize>,
    size: Cell<Option<usize>>,
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let fd = self.fd.get();
        if fd != BAD_FD {
            fs::close(fd);
        }
        if self.created {
            fs::unlink(&self.path);
        }
        fs::unlink(&self.dir);
    }
}

/// Files on their way out. Moving within the volume is cheap and keeps the
/// contents until the removal has succeeded. Whatever remains is deleted.
pub(crate) struct Trash {
    dir: String,
    taken: core::cell::RefCell<alloc::collections::BTreeSet<usize>>,
}

impl Drop for Trash {
    fn drop(&mut self) {
        for index in self.taken.borrow().iter() {
            fs::unlink(&format!("{}/{index}", self.dir));
        }
        fs::unlink(&self.dir);
    }
}

impl Trash {
    pub(crate) fn new(drive: &str) -> Option<Self> {
        let parent = format!("{drive}/Windows/Temp");
        check(&parent, 1)?;
        let dir = format!("{parent}/.msi-{:032x}", nonce()?);
        if fs::lstat(&dir, &mut [0; 7]) == 0 || fs::mkdir(&dir) != 0 {
            return None;
        }
        let trash = Self { dir, taken: Default::default() };
        (check(&trash.dir, 1).is_some() && private(&trash.dir, true)).then_some(trash)
    }

    pub(crate) fn take(&self, index: usize, path: &str) -> bool {
        let moved = fs::rename(path, &format!("{}/{index}", self.dir)) == 0;
        moved && self.taken.borrow_mut().insert(index)
    }

    pub(crate) fn restore(&self, index: usize, path: &str) -> bool {
        self.taken.borrow_mut().remove(&index)
            && fs::lstat(path, &mut [0; 7]) != 0
            && fs::rename(&format!("{}/{index}", self.dir), path) == 0
    }
}

/// A cached package that is only looked at. It stays where it is and is locked
/// while it is open, so a removal cannot take it away in between.
pub(crate) struct View {
    fd: u32,
    size: usize,
    position: Cell<usize>,
}

impl Drop for View {
    fn drop(&mut self) {
        fs::close(self.fd);
    }
}

impl View {
    pub(crate) fn open(path: &str) -> Option<Self> {
        let size = check(path, 0)?;
        let fd = fs::open(path, fs::O_EXLOCK | CLOEXEC);
        if fd == BAD_FD {
            return None;
        }
        let view = Self { fd, size, position: Cell::new(0) };
        (check(path, 0)? == size).then_some(view)
    }

    pub(crate) fn len(&self) -> usize {
        self.size
    }

    pub(crate) fn read_at(&self, at: usize, buf: &mut [u8]) -> bool {
        read_part(self.fd, self.size, &self.position, at, buf)
    }
}

/// Reads all of `buf` from a file of `len` bytes that stands at `position`.
fn read_part(fd: u32, len: usize, position: &Cell<usize>, at: usize, mut buf: &mut [u8]) -> bool {
    if at > len
        || buf.len() > len - at
        || (at != position.get() && fs::lseek64(fd, at as i64, 0) != Some(at as u64))
    {
        return false;
    }
    position.set(at);
    while !buf.is_empty() {
        let n = fs::read(fd, buf) as usize;
        if n == 0 || n > buf.len() {
            return false;
        }
        position.set(position.get() + n);
        buf = &mut buf[n..];
    }
    true
}

impl Scratch {
    pub(crate) fn new(drive: &str) -> Option<Self> {
        let windows = format!("{drive}/Windows");
        let parent = format!("{windows}/Temp");
        check(drive, 1)?;
        check(&windows, 1)?;
        check(&parent, 1)?;
        let dir = format!("{parent}/.msi-{:032x}", nonce()?);
        let path = format!("{dir}/data");
        if path.len() > 255 || fs::lstat(&dir, &mut [0; 7]) == 0 || fs::mkdir(&dir) != 0 {
            return None;
        }
        let mut scratch = Self {
            dir,
            path,
            fd: Cell::new(BAD_FD),
            created: false,
            position: Cell::new(0),
            size: Cell::new(None),
        };
        check(&scratch.dir, 1)?;
        if !private(&scratch.dir, true) || fs::lstat(&scratch.path, &mut [0; 7]) == 0 {
            return None;
        }
        let fd = fs::open(&scratch.path, fs::O_CREATE | fs::O_WRITE | CLOEXEC);
        if fd == BAD_FD {
            return None;
        }
        scratch.fd.set(fd);
        scratch.created = true;
        if check(&scratch.path, 0)? != 0 || !private(&scratch.path, false) {
            return None;
        }
        Some(scratch)
    }

    pub(crate) fn append(&self, mut buf: &[u8]) -> Option<()> {
        if self.size.get().is_some() || self.position.get().checked_add(buf.len())? > MAX {
            return None;
        }
        while !buf.is_empty() {
            let n = fs::write(self.fd.get(), buf) as usize;
            if n == 0 || n > buf.len() {
                return None;
            }
            self.position.set(self.position.get() + n);
            buf = &buf[n..];
        }
        Some(())
    }

    pub(crate) fn seal(&self, len: usize) -> Option<()> {
        let fd = self.fd.get();
        if self.size.get().is_some() || self.position.get() != len || !fs::fsync(fd as i32) {
            return None;
        }
        self.fd.set(BAD_FD);
        if fs::close(fd) != 0 || check(&self.path, 0)? != len {
            return None;
        }
        let fd = fs::open(&self.path, fs::O_EXLOCK | CLOEXEC);
        if fd == BAD_FD {
            return None;
        }
        self.fd.set(fd);
        self.position.set(0);
        self.size.set(Some(len));
        Some(())
    }

    pub(crate) fn read_at(&self, at: usize, buf: &mut [u8]) -> bool {
        self.size
            .get()
            .is_some_and(|len| read_part(self.fd.get(), len, &self.position, at, buf))
    }

    pub(crate) fn len(&self) -> Option<usize> {
        self.size.get()
    }

    pub(crate) fn capture(
        drive: &str,
        size: usize,
        mut next: impl FnMut(&mut [u8]) -> bool,
    ) -> Option<Self> {
        if size <= super::compound::MAX_INPUT || size > MAX {
            return None;
        }
        let scratch = Self::new(drive)?;
        let mut buf = vec![0; BLOCK];
        let mut left = size;
        while left > 0 {
            let n = left.min(BLOCK);
            next(&mut buf[..n]).then_some(())?;
            scratch.append(&buf[..n])?;
            left -= n;
        }
        scratch.seal(size)?;
        Some(scratch)
    }

    // Snapshot the cache before removal. Reading the original cache
    // directly would lose the rollback source when uninstall unlinks it.
    pub(crate) fn reopen(drive: &str, path: &str) -> Option<Self> {
        let size = check(path, 0)?;
        let fd = fs::open(path, fs::O_EXLOCK | CLOEXEC);
        if fd == BAD_FD {
            return None;
        }
        let result = Self::capture(drive, size, |mut buf| {
            while !buf.is_empty() {
                let n = fs::read(fd, buf) as usize;
                if n == 0 || n > buf.len() {
                    return false;
                }
                buf = &mut buf[n..];
            }
            true
        });
        if fs::close(fd) != 0 || check(path, 0)? != size {
            return None;
        }
        result
    }

    pub(crate) fn matches(&self, source: Input<'_>) -> bool {
        self.len().is_some_and(|len| equal(source, len, |at, buf| self.read_at(at, buf)))
    }
}

/// Whether `source` has the same bytes as the `len` bytes behind `read_at`.
pub(crate) fn equal(source: Input<'_>, len: usize, read_at: impl Fn(usize, &mut [u8]) -> bool) -> bool {
    if len != source.len() {
        return false;
    }
    let mut a = vec![0; BLOCK];
    let mut b = vec![0; BLOCK];
    (0..len).step_by(BLOCK).all(|at| {
        let n = (len - at).min(BLOCK);
        read_at(at, &mut a[..n]) && source.read_at(at, &mut b[..n]).is_some() && a[..n] == b[..n]
    })
}
