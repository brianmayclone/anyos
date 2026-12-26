//! Files of anyOS with positions beyond 4 GB and errors that say why
use super::{Error, Result, Stop};
use crate::iso::Disk;
use alloc::{vec, vec::Vec};
use anyos_std::fs;
use libtls::crypto::sha256::Sha256;

pub struct File(u32);
impl Drop for File {
    fn drop(&mut self) {
        fs::close(self.0);
    }
}
impl File {
    fn with(path: &str, flags: u32) -> Result<Self> {
        match fs::open(path, flags) {
            u32::MAX => Err(Error::Disk),
            fd => Ok(Self(fd)),
        }
    }
    pub fn open(path: &str) -> Result<Self> {
        Self::with(path, 0)
    }
    pub fn create(path: &str) -> Result<Self> {
        Self::with(path, fs::O_WRITE | fs::O_CREATE | fs::O_TRUNC)
    }
    /// Write into a file that is there.
    pub fn change(path: &str) -> Result<Self> {
        Self::with(path, fs::O_WRITE)
    }
    /// Read the next bytes, 0 at the end.
    pub fn read(&mut self, b: &mut [u8]) -> Result<usize> {
        match fs::read(self.0, b) {
            u32::MAX => Err(Error::Disk),
            n => Ok(n as usize),
        }
    }
    pub fn write(&mut self, mut b: &[u8]) -> Result<()> {
        while !b.is_empty() {
            match fs::write(self.0, b) {
                0 => return Err(Error::Full),
                u32::MAX => return Err(Error::Disk),
                n => b = &b[n as usize..],
            }
        }
        Ok(())
    }
    pub fn finish(self) -> Result<()> {
        if fs::fsync(self.0 as i32) { Ok(()) } else { Err(Error::Disk) }
    }
    pub fn write_at(&mut self, at: u64, b: &[u8]) -> Result<()> {
        self.seek(at)?;
        self.write(b)
    }
    /// Fill the buffer from a place.
    pub fn read_at(&mut self, at: u64, mut b: &mut [u8]) -> Result<()> {
        self.seek(at)?;
        while !b.is_empty() {
            match self.read(b)? {
                0 => return Err(Error::Disk),
                n => b = &mut b[n..],
            }
        }
        Ok(())
    }
    fn seek(&mut self, at: u64) -> Result<()> {
        match fs::lseek64(self.0, at as i64, fs::SEEK_SET) {
            Some(n) if n == at => Ok(()),
            _ => Err(Error::Disk),
        }
    }
}
/// An image that gets more files. Reading and writing have their own handles.
pub struct Image {
    pub read: File,
    pub write: File,
}
impl Disk for Image {
    type Error = Error;
    fn size(&mut self) -> Result<u64> {
        fs::lseek64(self.read.0, 0, fs::SEEK_END).ok_or(Error::Disk)
    }
    fn read_at(&mut self, at: u64, b: &mut [u8]) -> Result<()> {
        self.read.read_at(at, b)
    }
    fn write_at(&mut self, at: u64, b: &[u8]) -> Result<()> {
        self.write.write_at(at, b)
    }
    fn flush(&mut self) -> Result<()> {
        Ok(())
    }
    fn bad(_: &'static str) -> Error {
        Error::Damaged
    }
}

pub fn load(path: &str) -> Result<Vec<u8>> {
    let mut file = File::open(path)?;
    let mut all = vec![0; size(path) as usize];
    let mut at = 0;
    while at < all.len() {
        match file.read(&mut all[at..])? {
            0 => return Err(Error::Disk),
            n => at += n,
        }
    }
    Ok(all)
}
pub fn exists(path: &str) -> bool {
    fs::stat(path, &mut [0; 7]) == 0
}
pub fn size(path: &str) -> u64 {
    let mut info = [0; 7];
    if fs::stat(path, &mut info) != 0 { 0 } else { fs::full_size(path, info[1]) }
}
/// Make a folder and those above it.
pub fn folder(path: &str) -> Result<()> {
    for (i, _) in path.match_indices('/').skip(1).chain([(path.len(), "")]) {
        if !exists(&path[..i]) {
            fs::mkdir(&path[..i]);
        }
    }
    if exists(path) { Ok(()) } else { Err(Error::Disk) }
}
/// Give a complete file its name, in place of an older one.
pub fn rename(from: &str, to: &str) -> Result<()> {
    if fs::rename(from, to) == 0 {
        return Ok(());
    }
    fs::unlink(to);
    if fs::rename(from, to) == 0 { Ok(()) } else { Err(Error::Disk) }
}
pub fn digest(path: &str, stop: &Stop, progress: &mut dyn FnMut(u64, u64)) -> Result<[u8; 32]> {
    let (mut file, all) = (File::open(path)?, size(path));
    let (mut hash, mut b, mut done) = (Sha256::new(), vec![0; 1 << 20], 0);
    loop {
        stop.check()?;
        match file.read(&mut b)? {
            0 => return Ok(hash.finalize()),
            n => {
                hash.update(&b[..n]);
                done += n as u64;
                progress(done, all);
            }
        }
    }
}
/// Free bytes where a path lies, if known
#[cfg(not(feature = "host"))]
pub fn space(path: &str) -> Option<u64> {
    let mut b = vec![0; 16 << 10];
    let n = fs::list_mounts(&mut b) as usize;
    let text = core::str::from_utf8(b.get(..n)?).ok()?;
    let above = |m: &&str| *m == "/" || path.strip_prefix(*m).is_some_and(|r| r.starts_with('/'));
    let mount = text.lines().filter_map(|l| l.split('\t').next()).filter(above).max_by_key(|m| m.len())?;
    fs::statfs(mount).map(|s| s.free_bytes)
}
#[cfg(feature = "host")]
pub fn space(_: &str) -> Option<u64> {
    None
}
