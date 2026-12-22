//! Only change new application directories or verified, unmodified installs.
//! Undo successful steps in reverse order when a write or cancellation fails.
use alloc::{format, vec, vec::Vec};
use anyos_std::fs;

pub(crate) const ROLLBACK: &str =
    "WXE could not fully roll back the file changes. Inspect the application folder.";
pub(crate) const IO: &str =
    "WXE could not update the application folder. Check access and disk space.";
pub(crate) const UNSUPPORTED:&str="WXE cannot install this MSI yet. This package is invalid or requires unsupported Windows Installer features.";
pub(crate) const CHANGED: &str =
    "The installed files differ from this package. No files have been removed.";
pub(crate) const CANCEL: &str = "Cancelled";
pub(super) const RECEIPT: &str = ".wxe-msi";

pub(super) fn check(path: &str, kind: u32) -> Option<usize> {
    let mut st = [0; 7];
    (path.len() < 256 && fs::lstat(path, &mut st) == 0 && st[0] == kind && st[2] & 1 == 0)
        .then_some(st[1] as usize)
}

pub(crate) fn read(path: &str, max: usize) -> Option<Vec<u8>> {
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

#[cfg(test)]
pub(crate) fn transaction(
    dir: &str,
    files: &[(alloc::string::String, Vec<u8>)],
    remove: bool,
    progress: impl FnMut(usize) -> bool,
) -> Result<(), &'static str> {
    transaction_with_publish(dir, files, &[], remove, progress, || true)
}

pub(crate) fn transaction_with_publish(
    dir: &str,
    files: &[(alloc::string::String, Vec<u8>)],
    explicit: &[alloc::string::String],
    remove: bool,
    progress: impl FnMut(usize) -> bool,
    publish: impl FnOnce() -> bool,
) -> Result<(), &'static str> {
    transaction_at(dir, None, files, explicit, remove, progress, publish)
}

/// For packages spanning shared folders, the base is the WXE drive and
/// cache is a new, private directory beneath it. Record ownership only as
/// bits indexed by the sorted, validated package paths, never raw paths.
pub(crate) fn transaction_at(
    dir: &str,
    cache: Option<&str>,
    files: &[(alloc::string::String, Vec<u8>)],
    explicit: &[alloc::string::String],
    remove: bool,
    progress: impl FnMut(usize) -> bool,
    publish: impl FnOnce() -> bool,
) -> Result<(), &'static str> {
    let mode = if remove { Mode::Remove } else { Mode::Install };
    apply_at(dir, cache, files, explicit, mode, progress, publish)
}

pub(crate) enum Mode {
    Install,
    Remove,
    Verify,
}

/// Reuse removal's ownership, parent and byte checks, with no mutation.
pub(crate) fn verify_at(
    dir: &str,
    cache: Option<&str>,
    files: &[(alloc::string::String, Vec<u8>)],
    explicit: &[alloc::string::String],
) -> Result<(), &'static str> {
    apply_at(
        dir,
        cache,
        files,
        explicit,
        Mode::Verify,
        |_| true,
        || false,
    )
}

// Replace only an exact checked image. If the second write fails, put
// the previous contents back before rolling back earlier transaction steps.
fn replace(path: &str, old: &[u8], new: &[u8]) -> bool {
    if read(path, old.len()).as_deref() != Some(old) || fs::unlink(path) != 0 {
        return false;
    }
    if write(path, new) {
        return true;
    }
    let _ = write(path, old);
    false
}

fn apply_at(
    dir: &str,
    cache: Option<&str>,
    files: &[(alloc::string::String, Vec<u8>)],
    explicit: &[alloc::string::String],
    mode: Mode,
    progress: impl FnMut(usize) -> bool,
    publish: impl FnOnce() -> bool,
) -> Result<(), &'static str> {
    let inputs: Vec<_> = files
        .iter()
        .map(|(name, bytes)| (name, Input::Memory(bytes)))
        .collect();
    apply_inputs(dir, cache, &inputs, explicit, mode, progress, publish)
}

/// A staged range is relative to an immutable, private scratch stream.
/// Only in-memory images can replace generated runtime DLLs.
#[derive(Clone, Copy)]
pub(crate) enum Input<'a> {
    Memory(&'a [u8]),
    Staged {
        at: usize,
        len: usize,
        read_at: &'a dyn Fn(usize, &mut [u8]) -> bool,
    },
}

impl Input<'_> {
    fn transfer(self, fd: u32, compare: bool) -> bool {
        let Self::Staged { at, len, read_at } = self else {
            return false;
        };
        if at.checked_add(len).is_none() {
            return false;
        }
        let mut chunk = vec![0; len.min(32768)];
        let mut actual = if compare {
            vec![0; chunk.len()]
        } else {
            Vec::new()
        };
        let mut done = 0;
        while done < len {
            let count = chunk.len().min(len - done);
            if !read_at(at + done, &mut chunk[..count]) {
                return false;
            }
            let mut off = 0;
            while off < count {
                let n = if compare {
                    fs::read(fd, &mut actual[off..count])
                } else {
                    fs::write(fd, &chunk[off..count])
                } as usize;
                if n == 0 || n > count - off {
                    return false;
                }
                off += n;
            }
            if compare && actual[..count] != chunk[..count] {
                return false;
            }
            done += count;
        }
        true
    }

    fn matches(self, path: &str) -> bool {
        match self {
            Self::Memory(bytes) => read(path, bytes.len()).as_deref() == Some(bytes),
            Self::Staged { len, .. } => {
                if check(path, 0) != Some(len) {
                    return false;
                }
                let fd = fs::open(path, 0);
                if fd == u32::MAX {
                    return false;
                }
                let ok = self.transfer(fd, true);
                fs::close(fd) == 0 && ok
            }
        }
    }

    fn create(self, path: &str) -> Result<(), &'static str> {
        if let Self::Memory(bytes) = self {
            return write(path, bytes).then_some(()).ok_or(IO);
        }
        if fs::lstat(path, &mut [0; 7]) == 0 {
            return Err(IO);
        }
        let fd = fs::open(path, fs::O_CREATE | fs::O_WRITE);
        if fd == u32::MAX {
            return Err(IO);
        }
        let ok = self.transfer(fd, false);
        if fs::close(fd) == 0 && ok && self.matches(path) {
            return Ok(());
        }
        // This partially written file is not in the caller's completed
        // prefix yet. Its parent may be shared and survive rollback.
        Err(if fs::unlink(path) == 0 { IO } else { ROLLBACK })
    }
}

pub(crate) fn apply_inputs(
    dir: &str,
    cache: Option<&str>,
    files: &[(&alloc::string::String, Input<'_>)],
    explicit: &[alloc::string::String],
    mode: Mode,
    mut progress: impl FnMut(usize) -> bool,
    publish: impl FnOnce() -> bool,
) -> Result<(), &'static str> {
    let existing = !matches!(mode, Mode::Install);
    // Build the entire tree before touching disk. Prefix conflicts and
    // case aliases must not create ambiguous paths on exFAT.
    use alloc::collections::BTreeMap;
    let receipt_name = cache
        .map(|c| format!("{c}/{RECEIPT}"))
        .unwrap_or_else(|| RECEIPT.into());
    let owner_name = cache.map(|c| format!("{c}/wxe-ownership.bin"));
    let mut folders = BTreeMap::new();
    let mut entries: BTreeMap<_, (alloc::string::String, bool)> = BTreeMap::new();
    folders.insert(alloc::string::String::from(dir), 0usize);
    for (name, directory) in files
        .iter()
        .map(|(name, _)| (*name, false))
        .chain(owner_name.iter().map(|name| (name, false)))
        .chain(explicit.iter().map(|name| (name, true)))
    {
        if dir.len() + 1 + name.len() > 255 {
            return Err(UNSUPPORTED);
        }
        let mut parent = alloc::string::String::from(dir);
        let mut parts = name.split('/').peekable();
        while let Some(part) = parts.next() {
            let folder = directory || parts.peek().is_some();
            if !super::safe_leaf(part) && !(!folder && *name == receipt_name && part == RECEIPT) {
                return Err(UNSUPPORTED);
            }
            let path = format!("{parent}/{part}");
            let key = path.to_ascii_lowercase();
            if let Some((existing, is_dir)) = entries.get(&key) {
                if !folder || !*is_dir || existing != &path {
                    return Err(UNSUPPORTED);
                }
            } else {
                entries.insert(key, (path.clone(), folder));
                *folders.get_mut(&parent).ok_or(UNSUPPORTED)? += 1;
                if folder {
                    folders.insert(path.clone(), 0);
                }
            }
            parent = path;
        }
    }
    let mut changed_dirs = Vec::new();
    let mut ownership = vec![1u8; folders.len()];
    let mut files = files.to_vec();
    let mut defaults = BTreeMap::new();
    if let (Some(cache), Some(owner)) = (cache, owner_name.as_ref()) {
        let private = format!("{dir}/{cache}");
        if !folders.contains_key(&private) || check(dir, 1).is_none() {
            return Err(UNSUPPORTED);
        }
        // Verify all parents before opening a file through them.
        for (i, path) in folders.keys().enumerate() {
            if fs::lstat(path, &mut [0; 7]) == 0 {
                if check(path, 1).is_none() || (!existing && path == &private) {
                    return Err(CHANGED);
                }
                ownership[i] = 0;
            } else if existing {
                return Err(CHANGED);
            }
        }
        if existing {
            let saved = read(&format!("{dir}/{owner}"), folders.len()).ok_or(CHANGED)?;
            if saved.len() != folders.len()
                || saved[0] != 0
                || saved.iter().any(|&v| v > 1)
                || folders
                    .keys()
                    .zip(&saved)
                    .any(|(path, &v)| path == &private && v != 1)
            {
                return Err(CHANGED);
            }
            ownership = saved;
        }
        for &(name, data) in &files {
            let Input::Memory(data) = data else { continue };
            if let Some(default) = crate::rootfs::redistributable_fallback(name, data) {
                defaults.insert(name.as_str(), default);
            }
        }
        files.push((owner, Input::Memory(&ownership)));
    }
    if existing {
        for (path, count) in &folders {
            if check(path, 1).is_none()
                || (cache.is_none() && fs::read_dir(path).map_err(|_| CHANGED)?.count() != *count)
            {
                return Err(CHANGED);
            }
        }
        for &(name, data) in &files {
            if !data.matches(&format!("{dir}/{name}")) {
                return Err(CHANGED);
            }
        }
    } else if cache.is_some() {
        for &(name, _) in &files {
            let path = format!("{dir}/{name}");
            if let Some(builtin) = defaults.get(name.as_str()) {
                if read(&path, builtin.len()).as_deref() != Some(builtin.as_slice()) {
                    return Err(CHANGED);
                }
            } else if fs::lstat(&path, &mut [0; 7]) == 0 {
                return Err(CHANGED);
            }
        }
    } else if check(dir, 1).is_some() {
        return Err("Choose a package with a new, writable application directory.");
    }
    if matches!(mode, Mode::Verify) {
        return Ok(());
    }
    let remove = matches!(mode, Mode::Remove);
    let mut done = 0;
    let result = (|| {
        if !remove {
            // Ordered paths put each parent before its descendants.
            for (path, &owned) in folders.keys().zip(&ownership) {
                if owned == 0 {
                    continue;
                }
                if fs::mkdir(path) != 0 {
                    return Err(IO);
                }
                changed_dirs.push(path);
                if check(path, 1).is_none() {
                    return Err(IO);
                }
            }
        }
        for &(name, data) in &files {
            if !progress(done) {
                return Err(CANCEL);
            }
            let path = format!("{dir}/{name}");
            let ok =
                if let (Some(builtin), Input::Memory(data)) = (defaults.get(name.as_str()), data) {
                    if remove {
                        replace(&path, data, builtin)
                    } else {
                        replace(&path, builtin, data)
                    }
                } else if remove {
                    fs::unlink(&path) == 0
                } else {
                    data.create(&path)?;
                    true
                };
            if !ok {
                return Err(IO);
            }
            done += 1;
        }
        if remove {
            for (path, &owned) in folders.keys().zip(&ownership).rev() {
                if owned == 0
                    || (cache.is_some() && fs::read_dir(path).map_err(|_| IO)?.next().is_some())
                {
                    continue;
                }
                if fs::unlink(path) != 0 {
                    return Err(IO);
                }
                changed_dirs.push(path);
            }
        }
        if !publish() {
            return Err(IO);
        }
        Ok(())
    })();
    if result.is_ok() {
        return result;
    }
    let mut restored = true;
    if remove {
        for path in changed_dirs.iter().rev() {
            restored &= fs::mkdir(path) == 0;
        }
    }
    for (name, data) in files[..done].iter().rev() {
        let path = format!("{dir}/{name}");
        restored &=
            if let (Some(builtin), Input::Memory(data)) = (defaults.get(name.as_str()), *data) {
                if remove {
                    replace(&path, builtin, data)
                } else {
                    replace(&path, data, builtin)
                }
            } else if remove {
                data.create(&path).is_ok()
            } else {
                fs::unlink(&path) == 0
            };
    }
    if !remove {
        for path in changed_dirs.iter().rev() {
            restored &= fs::unlink(path) == 0;
        }
    }
    if restored {
        result
    } else {
        Err(ROLLBACK)
    }
}
