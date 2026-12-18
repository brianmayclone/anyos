//! Only change new application directories or verified, unmodified installs.
//! Undo successful steps in reverse order when a write or cancellation fails.
use alloc::{format, vec, vec::Vec};
use anyos_std::fs;

pub(super) const IO: &str =
    "WXE could not update the application folder. Check access and disk space.";
pub(super) const UNSUPPORTED:&str="WXE cannot install this MSI yet. This package is invalid or requires unsupported Windows Installer features.";
pub(crate) const CHANGED: &str =
    "The installed files differ from this package. No files have been removed.";
pub(crate) const CANCEL: &str = "Cancelled";
pub(super) const RECEIPT: &str = ".wxe-msi";

pub(super) fn check(path: &str, kind: u32) -> Option<usize> {
    let mut st = [0; 7];
    (path.len() < 256 && fs::lstat(path, &mut st) == 0 && st[0] == kind && st[2] & 1 == 0)
        .then_some(st[1] as usize)
}

pub(super) fn read(path: &str, max: usize) -> Option<Vec<u8>> {
    let n = check(path, 0)?;
    if n > max {
        return None;
    }
    let fd = fs::open(path, 0);
    if fd == u32::MAX {
        return None;
    }
    let mut buf = vec![0; n];
    let mut i = 0;
    while i < n {
        let take = fs::read(fd, &mut buf[i..]) as usize;
        if take == 0 || take > n - i {
            break;
        }
        i += take;
    }
    fs::close(fd);
    (i == n).then_some(buf)
}

fn write(path: &str, bytes: &[u8]) -> bool {
    let mut stat = [0; 7];
    if fs::lstat(path, &mut stat) == 0 {
        return false;
    }
    let fd = fs::open(path, fs::O_CREATE | fs::O_WRITE);
    if fd == u32::MAX {
        return false;
    }
    let ok = bytes.is_empty() || fs::write(fd, bytes) == bytes.len() as u32;
    let closed = fs::close(fd) == 0;
    if ok && closed && read(path, bytes.len()).as_deref() == Some(bytes) {
        return true;
    }
    fs::unlink(path);
    false
}

pub(crate) fn transaction(
    dir: &str,
    files: &[(alloc::string::String, Vec<u8>)],
    remove: bool,
    mut progress: impl FnMut(usize) -> bool,
) -> Result<(), &'static str> {
    if remove {
        if check(dir, 1).is_none() || fs::read_dir(dir).map_err(|_| CHANGED)?.count() != files.len()
        {
            return Err(CHANGED);
        }
        for (name, data) in files {
            if read(&format!("{dir}/{name}"), data.len()).as_deref() != Some(data) {
                return Err(CHANGED);
            }
        }
    } else if check(dir, 1).is_some() || fs::mkdir(dir) != 0 {
        return Err("Choose a package with a new, writable application directory.");
    }
    let mut error = IO;
    let mut done = 0;
    for (name, data) in files {
        if !progress(done) {
            error = CANCEL;
            break;
        }
        let path = format!("{dir}/{name}");
        let ok = if remove {
            fs::unlink(&path) == 0
        } else {
            write(&path, data)
        };
        if !ok {
            break;
        }
        done += 1;
    }
    if done == files.len() && (!remove || fs::unlink(dir) == 0) {
        return Ok(());
    }
    let mut restored = true;
    for (name, data) in files[..done].iter().rev() {
        let path = format!("{dir}/{name}");
        restored &= if remove {
            write(&path, data)
        } else {
            fs::unlink(&path) == 0
        };
    }
    if !remove {
        restored &= fs::unlink(dir) == 0
    }
    Err(if restored {
        error
    } else {
        "WXE could not fully roll back the file changes. Inspect the application folder."
    })
}
