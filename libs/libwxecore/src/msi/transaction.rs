//! Only change new application directories or verified, unmodified installs.
//! Undo successful steps in reverse order when a write or cancellation fails.
use alloc::{format, vec, vec::Vec};
use anyos_std::fs;

use super::versioning::{self, Present};

pub(crate) const ROLLBACK: &str =
    "WXE could not fully roll back the file changes. Inspect the application folder.";
pub(crate) const IO: &str =
    "WXE could not update the application folder. Check access and disk space.";
pub(crate) const UNSUPPORTED:&str="WXE cannot install this MSI yet. This package is invalid or requires unsupported Windows Installer features.";
pub(crate) const CHANGED: &str =
    "The installed files differ from this package. No files have been removed.";
pub(crate) const CANCEL: &str = "Cancelled";
pub(super) const RECEIPT: &str = ".wxe-msi";

fn io_failure(step: &str, path: &str) -> &'static str {
    fs::write(2, format!("[wxe-msi] {step} failed at {path:?}\n").as_bytes());
    IO
}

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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Phase {
    BeforeFolders,
    BeforeFiles,
    AfterFiles,
}

// Keep the existing FnOnce publication contract for both input paths.
pub(super) fn publish_only(publish: impl FnOnce() -> bool) -> impl FnMut(Phase) -> bool {
    let mut publish = Some(publish);
    move |phase| phase != Phase::AfterFiles || publish.take().is_some_and(|run| run())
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

/// `name` is a path on drive C:.
fn common_icon(name: &str) -> bool {
    name.get(..18).is_some_and(|start| start.eq_ignore_ascii_case("Windows/Installer/"))
}

// Replace only an exact checked image. If the second write fails, put
// the previous contents back before rolling back earlier transaction steps.
fn replace(path: &str, old: &[u8], new: &[u8]) -> Result<(), &'static str> {
    if !Input::Memory(old).matches(path) || fs::unlink(path) != 0 {
        return Err(IO);
    }
    if let Err(error) = Input::Memory(new).create(path) {
        // This item is not yet in the completed prefix. A failed restore
        // cannot be fixed by unwinding the preceding files.
        Input::Memory(old).create(path).map_err(|_| ROLLBACK)?;
        return Err(error);
    }
    Ok(())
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
    /// A payload outside the package. Known by its digest once installed.
    External {
        id: &'a str,
        len: usize,
        files: &'a dyn super::external::Files,
    },
    /// The digests of all external payloads.
    Manifest(&'a dyn super::external::Files),
    /// A file that the package itself changes later. It has to be there.
    Edited,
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

    pub(super) fn matches(self, path: &str) -> bool {
        match self {
            Self::External { id, files, .. } => files.matches(id, path),
            Self::Edited => check(path, 0).is_some(),
            Self::Manifest(files) => {
                let bytes = files.manifest();
                read(path, bytes.len()).as_deref() == Some(&bytes)
            }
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

    // Media may be gone when a product is removed. Move such files aside
    // instead of deleting them, so that a rollback can bring them back.
    fn external(self) -> bool {
        matches!(self, Self::External { .. })
    }

    pub(super) fn create(self, path: &str) -> Result<(), &'static str> {
        match self {
            Self::External { id, files, .. } => return files.create(id, path),
            Self::Manifest(files) => return Input::Memory(&files.manifest()).create(path),
            _ => (),
        }
        if fs::lstat(path, &mut [0; 7]) == 0 {
            return Err(io_failure("file already present", path));
        }
        let fd = fs::open(path, fs::O_CREATE | fs::O_WRITE);
        if fd == u32::MAX {
            return Err(io_failure("create file", path));
        }
        let ok = match self {
            Self::Memory(bytes) => bytes.is_empty() || fs::write(fd, bytes) as usize == bytes.len(),
            _ => self.transfer(fd, false),
        };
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
    progress: impl FnMut(usize) -> bool,
    publish: impl FnOnce() -> bool,
) -> Result<(), &'static str> {
    apply_versions(dir, cache, files, explicit, &[], mode, progress, publish)
}

/// Like apply_inputs, for files that may already be there in another version.
pub(crate) fn apply_versions(
    dir: &str,
    cache: Option<&str>,
    files: &[(&alloc::string::String, Input<'_>)],
    explicit: &[alloc::string::String],
    versions: &[(alloc::string::String, versioning::Rule)],
    mode: Mode,
    progress: impl FnMut(usize) -> bool,
    publish: impl FnOnce() -> bool,
) -> Result<(), &'static str> {
    apply_inputs_phased(dir, cache, files, explicit, versions, mode, progress, publish_only(publish))
}

/// How a file of the product is found when it is removed.
#[derive(Clone, Copy, PartialEq)]
enum Found {
    Unchanged,
    /// Written to since, by a custom action or the user. It goes as well,
    /// but only the file itself can bring its contents back.
    Changed,
    Missing,
}

fn discard(trash: Option<&super::scratch::Trash>, aside: bool, index: usize, path: &str) -> bool {
    match trash {
        Some(trash) if aside => trash.take(index, path),
        _ => fs::unlink(path) == 0,
    }
}

pub(super) fn apply_inputs_phased(
    dir: &str,
    cache: Option<&str>,
    files: &[(&alloc::string::String, Input<'_>)],
    explicit: &[alloc::string::String],
    versions: &[(alloc::string::String, versioning::Rule)],
    mode: Mode,
    mut progress: impl FnMut(usize) -> bool,
    mut hook: impl FnMut(Phase) -> bool,
) -> Result<(), &'static str> {
    let existing = !matches!(mode, Mode::Install);
    // Build the entire tree before touching disk. Prefix conflicts and
    // case aliases must not create ambiguous paths on exFAT.
    use alloc::collections::BTreeMap;
    let receipt_name = cache
        .map(|c| format!("{c}/{RECEIPT}"))
        .unwrap_or_else(|| RECEIPT.into());
    let owner_name = cache.map(|c| format!("{c}/wxe-ownership.bin"));
    let shared_name = cache.map(|c| format!("{c}/{}", versioning::SHARED));
    let mut folders = BTreeMap::new();
    let mut entries: BTreeMap<_, (alloc::string::String, bool)> = BTreeMap::new();
    folders.insert(alloc::string::String::from(dir), 0usize);
    for (name, directory) in files
        .iter()
        .map(|(name, _)| (*name, false))
        .chain(owner_name.iter().chain(&shared_name).map(|name| (name, false)))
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
    let mut images = BTreeMap::new();
    let mut defaults = BTreeMap::new();
    // Files that another program brought, by their number in `files`.
    let mut present: Vec<Option<Present>> = vec![None; files.len()];
    let mut shared_text = Vec::new();
    if let (Some(cache), Some(owner)) = (cache, owner_name.as_ref()) {
        let private = format!("{dir}/{cache}");
        if !folders.contains_key(&private) || check(dir, 1).is_none() {
            return Err(UNSUPPORTED);
        }
        // Verify all parents before opening a file through them.
        for (i, path) in folders.keys().enumerate() {
            if fs::lstat(path, &mut [0; 7]) == 0 {
                if check(path, 1).is_none() || (!existing && path == &private) {
                    fs::write(2, format!("[wxe-msi] in the way of a folder: {path}\n").as_bytes());
                    return Err(CHANGED);
                }
                ownership[i] = 0;
            } else if existing && !matches!(mode, Mode::Remove) {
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
        // What a product found at its installation stays when it is removed.
        // The same goes for files that other products found.
        if existing {
            let shared = versioning::shared(dir).ok_or(CHANGED)?;
            for (index, (name, _)) in files.iter().enumerate() {
                if shared.contains(&name.to_ascii_lowercase()) {
                    present[index] = Some(Present::Keep);
                }
            }
        }
        // Older versions put the icons of a package for one user there, too.
        // Only administrators change that folder now, so they stay.
        if matches!(mode, Mode::Remove) && !super::sequence::privileged() {
            for (index, _) in files.iter().enumerate().filter(|(_, (name, _))| common_icon(name)) {
                present[index] = Some(Present::Keep);
            }
        }
        // A file that takes the place of a generated DLL is handled in memory,
        // so that both directions can be undone.
        for (index, &(name, data)) in files.iter().enumerate() {
            let Input::External { id, files: store, .. } = data else { continue };
            if present[index].is_some() || !crate::rootfs::generated_runtime(name) {
                continue;
            }
            let bytes = if existing {
                let path = format!("{dir}/{name}");
                if !data.matches(&path) {
                    return Err(CHANGED);
                }
                read(&path, 4 * 1024 * 1024).ok_or(CHANGED)?
            } else {
                store.load(id).ok_or(IO)?
            };
            images.insert(name.as_str(), bytes);
        }
        for (name, data) in &mut files {
            if let Some(bytes) = images.get(name.as_str()) {
                *data = Input::Memory(bytes);
            }
        }
        for (index, &(name, data)) in files.iter().enumerate() {
            let Input::Memory(data) = data else { continue };
            if present[index].is_some() {
                continue;
            }
            if let Some(default) = crate::rootfs::redistributable_fallback(name, data) {
                defaults.insert(name.as_str(), default);
            }
        }
        if let Some(shared) = &shared_name {
            let record = format!("{dir}/{shared}");
            if existing {
                if fs::lstat(&record, &mut [0; 7]) == 0 {
                    shared_text = read(&record, 4 * 1024 * 1024).ok_or(CHANGED)?;
                }
            } else {
                for (index, &(name, data)) in files.iter().enumerate() {
                    let path = format!("{dir}/{name}");
                    let own = name.strip_prefix(cache).is_some_and(|n| n.starts_with('/'));
                    if own || fs::lstat(&path, &mut [0; 7]) != 0 {
                        continue;
                    }
                    if let Some(builtin) = defaults.get(name.as_str()) {
                        if Input::Memory(builtin).matches(&path) {
                            continue;
                        }
                    }
                    // The digest of an unused payload is recorded as well.
                    if let Input::External { id, files: store, .. } = data {
                        store.load(id).ok_or(IO)?;
                    }
                    let found = versioning::decide(dir, name, versions, data);
                    if found.is_none() {
                        fs::write(2, format!("[wxe-msi] conflicting file: {path}\n").as_bytes());
                    }
                    present[index] = Some(found.ok_or(CHANGED)?);
                    defaults.remove(name.as_str());
                    shared_text.extend_from_slice(name.as_bytes());
                    shared_text.push(b'\n');
                }
            }
        }
        files.push((owner, Input::Memory(&ownership)));
        if let Some(shared) = shared_name.as_ref().filter(|_| !shared_text.is_empty()) {
            files.push((shared, Input::Memory(&shared_text)));
        }
    }
    present.resize(files.len(), None);
    let mut found = vec![Found::Unchanged; files.len()];
    if existing {
        for (path, count) in &folders {
            // The user can have moved or removed a folder of the menu.
            if cache.is_some() && matches!(mode, Mode::Remove) && fs::lstat(path, &mut [0; 7]) != 0 {
                continue;
            }
            if check(path, 1).is_none()
                || (cache.is_none() && fs::read_dir(path).map_err(|_| CHANGED)?.count() != *count)
            {
                return Err(CHANGED);
            }
        }
        for (index, &(name, data)) in files.iter().enumerate() {
            let path = format!("{dir}/{name}");
            if present[index].is_some() || data.matches(&path) {
                continue;
            }
            // The installer's own records and the files that replaced one of
            // the system have to be as they were.
            let own = cache.map_or(true, |c| name.strip_prefix(c).is_some_and(|n| n.starts_with('/')));
            if own || !matches!(mode, Mode::Remove) || defaults.contains_key(name.as_str()) {
                return Err(CHANGED);
            }
            found[index] = if check(&path, 0).is_some() {
                Found::Changed
            } else if fs::lstat(&path, &mut [0; 7]) != 0 {
                Found::Missing
            } else {
                return Err(CHANGED);
            };
        }
    } else if cache.is_some() {
        for (index, &(name, _)) in files.iter().enumerate() {
            if present[index].is_some() {
                continue;
            }
            let path = format!("{dir}/{name}");
            if let Some(builtin) = defaults.get(name.as_str()) {
                if read(&path, builtin.len()).as_deref() != Some(builtin.as_slice()) {
                    return Err(CHANGED);
                }
            } else if fs::lstat(&path, &mut [0; 7]) == 0 {
                return Err(CHANGED);
            }
        }
    } else if fs::lstat(dir, &mut [0; 7]) == 0 {
        return Err("Choose a package with a new, writable application directory.");
    }
    if matches!(mode, Mode::Verify) {
        return Ok(());
    }
    let remove = matches!(mode, Mode::Remove);
    let mut done = 0;
    let aside = |index: usize, data: Input| data.external() || found[index] == Found::Changed;
    let replaces = present.contains(&Some(Present::Replace));
    let trash = if replaces || remove && files.iter().enumerate().any(|(index, (_, data))| aside(index, *data)) {
        Some(super::scratch::Trash::new(dir).ok_or(IO)?)
    } else {
        None
    };
    let result = (|| {
        if !remove {
            if !hook(Phase::BeforeFolders) {
                return Err(io_failure("BeforeFolders", dir));
            }
            // Ordered paths put each parent before its descendants.
            for (path, &owned) in folders.keys().zip(&ownership) {
                if owned == 0 {
                    continue;
                }
                if fs::mkdir(path) != 0 {
                    return Err(io_failure("create folder", path));
                }
                changed_dirs.push(path);
                if check(path, 1).is_none() {
                    return Err(io_failure("check new folder", path));
                }
            }
            if !hook(Phase::BeforeFiles) {
                return Err(io_failure("BeforeFiles", dir));
            }
        }
        for &(name, data) in &files {
            if !progress(done) {
                return Err(CANCEL);
            }
            let path = format!("{dir}/{name}");
            if present[done] == Some(Present::Keep) {
                // Stays as it is, in both directions.
            } else if present[done] == Some(Present::Replace) {
                let trash = trash.as_ref().ok_or(IO)?;
                if !trash.take(done, &path) {
                    return Err(IO);
                }
                if let Err(error) = data.create(&path) {
                    // Not part of the completed files yet.
                    return Err(if trash.restore(done, &path) { error } else { ROLLBACK });
                }
            } else if let (Some(builtin), Input::Memory(data)) = (defaults.get(name.as_str()), data) {
                if remove {
                    replace(&path, data, builtin)?;
                } else {
                    replace(&path, builtin, data)?;
                }
            } else if remove {
                if found[done] != Found::Missing && !discard(trash.as_ref(), aside(done, data), done, &path) {
                    return Err(IO);
                }
            } else {
                data.create(&path)?;
            }
            done += 1;
        }
        if remove {
            for (path, &owned) in folders.keys().zip(&ownership).rev() {
                let icons = path.strip_prefix(dir).is_some_and(|name| common_icon(name.trim_start_matches('/')));
                if owned == 0
                    || icons && !super::sequence::privileged()
                    || (cache.is_some() && fs::lstat(path, &mut [0; 7]) != 0)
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
        if !hook(Phase::AfterFiles) {
            return Err(io_failure("AfterFiles", dir));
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
    for (index, (name, data)) in files[..done].iter().enumerate().rev() {
        let path = format!("{dir}/{name}");
        restored &=
            if present[index] == Some(Present::Keep) {
                true
            } else if present[index] == Some(Present::Replace) {
                fs::unlink(&path) == 0 && trash.as_ref().is_some_and(|trash| trash.restore(index, &path))
            } else if let (Some(builtin), Input::Memory(data)) = (defaults.get(name.as_str()), *data) {
                if remove {
                    replace(&path, builtin, data).is_ok()
                } else {
                    replace(&path, data, builtin).is_ok()
                }
            } else if remove {
                match &trash {
                    _ if found[index] == Found::Missing => true,
                    Some(trash) if aside(index, *data) => trash.restore(index, &path),
                    _ => data.create(&path).is_ok(),
                }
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
