//! Shared file transaction for signed online updates and trusted installer media.
//! Only the caller chooses a volume, validates the manifest and acquires the lock.
use super::{journal::{self, Place}, manifest::FileEntry};
use alloc::string::String;
use anyos_std::fs::{self, File, Read, Write};
use libtls::crypto::sha256::Sha256;

type Result<T> = core::result::Result<T, &'static str>;

pub(super) struct Change<'a> {
    pub(super) file: &'a FileEntry<'a>,
    pub(super) target: &'a str,
    pub(super) temp: String,
    pub(super) backup: String,
    pub(super) existed: bool,
    pub(super) mode: u32,
    pub(super) boot: bool,
    // Offline ESP supports atomic active/backup swaps. Online updates retain
    // the original two-rename protocol on the live boot volume.
    pub(super) atomic_swap: bool,
}

pub(super) fn stat(path: &str) -> Result<Option<[u32; 7]>> {
    let mut st = [0; 7];
    match fs::lstat_result(path, &mut st) {
        Ok(0) => {}
        Err(anyos_std::error::Error::NotFound) => return Ok(None),
        _ => return Err("storage"),
    }
    if st[2] & 1 != 0 {
        return Err("unsupported");
    }
    Ok(Some(st))
}

pub(super) fn parents(path: &str, create: bool, root_len: usize) -> Result<()> {
    for (n, _) in path.match_indices('/').filter(|(i, _)| *i > root_len) {
        let p = &path[..n];
        match stat(p)? {
            Some(st) if st[0] == 1 => {}
            None if !create => return Ok(()),
            None if fs::mkdir(p) == 0 => {}
            _ => return Err("storage"),
        }
    }
    Ok(())
}

pub(super) fn matches(path: &str, file: &FileEntry, buf: &mut [u8]) -> Result<bool> {
    let Some(st) = stat(path)? else {
        return Ok(false);
    };
    if st[0] != 0 {
        return Err("unsupported");
    }
    if st[1] != file.size {
        return Ok(false);
    }
    let mut input = File::open(path).map_err(|_| "storage")?;
    let mut hash = Sha256::new();
    let mut left = file.size as usize;
    while left > 0 {
        let count = left.min(buf.len());
        let n = input.read(&mut buf[..count]).map_err(|_| "storage")?;
        if n == 0 || n > count {
            return Err("storage");
        }
        hash.update(&buf[..n]);
        left -= n;
    }
    Ok(hash.finalize() == file.hash)
}

pub(super) fn prepare(
    change: &Change,
    src: &File,
    buf: &mut [u8],
    offset: u32,
    root_len: usize,
) -> Result<()> {
    let file = change.file;
    parents(change.target, true, root_len)?;
    if fs::lseek(src.fd(), offset as i32, 0) != offset {
        return Err("storage");
    }
    let mut out = File::create(&change.temp).map_err(|_| "storage")?;
    let mut left = file.size as usize;
    let mut hash = Sha256::new();
    while left > 0 {
        let count = left.min(buf.len());
        let n = fs::read(src.fd(), &mut buf[..count]) as usize;
        if n == 0 || n > count {
            return Err("storage");
        }
        hash.update(&buf[..n]);
        out.write_all(&buf[..n]).map_err(|_| "storage")?;
        left -= n;
    }
    if !fs::fsync(out.fd() as i32) {
        return Err("storage");
    }
    drop(out);
    if hash.finalize() != file.hash {
        return Err("signature");
    }
    if !matches(&change.temp, file, buf)? {
        return Err("storage");
    }
    if change.mode != 0 && !change.boot {
        // The stored mode has 16 bits, unlike Unix permissions.
        if stat(&change.temp)?.is_some_and(|s| s[5] != change.mode)
            && fs::chmod(&change.temp, change.mode as u16) != 0
        {
            return Err("storage");
        }
    }
    Ok(())
}

// An ESP rename can fail after writing its directory sector but before
// confirming the hardware flush. Only the two well-defined name sets allow
// us to infer whether the swap happened. A failed stat is never "absent".
fn revert_failed_swap(change: &Change) -> bool {
    let present = |name| match stat(name) {
        Ok(Some(s)) if s[0] == 0 && s[1] > 0 => Some(true),
        Ok(None) => Some(false),
        _ => None,
    };
    match (
        present(change.target),
        present(&change.temp),
        present(&change.backup),
    ) {
        (Some(true), Some(true), Some(false)) => true,
        (Some(true), Some(false), Some(true)) => fs::rename(&change.backup, change.target) == 0,
        _ => false,
    }
}

/// Writes down what is about to be exchanged, before the first copy is made.
pub(super) fn announce(place: Place, changes: &[Change]) -> Result<()> {
    journal::begin(place, changes.iter().map(|c| (c.target, c.temp.as_str(), c.backup.as_str(), c.existed)))
}

pub(super) fn publish(place: Place, changes: &[Change]) -> Result<()> {
    journal::ready(place)?;
    for (i, c) in changes.iter().enumerate() {
        let saved = c.atomic_swap || !c.existed || fs::rename(c.target, &c.backup) == 0;
        if !saved || fs::rename(&c.temp, c.target) != 0 {
            let mut ok = journal::back(place).is_ok();
            ok &= !c.atomic_swap || revert_failed_swap(c);
            if saved && c.existed && !c.atomic_swap {
                ok &= fs::rename(&c.backup, c.target) == 0;
            }
            for old in changes[..i].iter().rev() {
                if !old.atomic_swap {
                    ok &= fs::unlink(old.target) == 0;
                }
                if old.existed {
                    ok &= fs::rename(&old.backup, old.target) == 0;
                }
            }
            fs::sync();
            return Err(if ok { "install" } else { "recovery" });
        }
    }
    fs::sync();
    for c in changes {
        if c.existed && !c.boot {
            fs::unlink(&c.backup);
        }
    }
    fs::sync();
    Ok(())
}
