use super::*;
use crate::fs::vfs::mount_generation;
use crate::sync::spinlock::Spinlock;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

mod cache;
type Resolved = cache::Cache<LxeResolveCacheEntry, 32>;
type Negative = cache::Cache<LxeNegativePathEntry, 64>;

#[derive(Clone)]
struct LxeResolveCacheEntry {
    generation: u64,
    rootfs: String,
    path: String,
    follow_last: bool,
    allow_missing_final: bool,
    result: Result<String, i32>,
}

#[derive(Clone)]
struct LxeNegativePathEntry {
    generation: u64,
    rootfs: String,
    path: String,
}

static LXE_RESOLVE_CACHE: Spinlock<Resolved> = Spinlock::new(Resolved::new());
static LXE_NEGATIVE_PATH_CACHE: Spinlock<Negative> = Spinlock::new(Negative::new());

/// Counts removals from the caches. A lookup that began before a change may
/// end after its removal: it notes the count first and stores its result only
/// while the count is the same.
static REMOVALS: AtomicU64 = AtomicU64::new(0);

/// Changes between their start and the return to the program. Others can
/// already see the new name and use it, so no miss may be stored meanwhile.
static CHANGES: AtomicU32 = AtomicU32::new(0);

/// Names that a system call creates, renames or removes. Take it before the
/// change. Only for Linux threads: they always leave the kernel before they
/// end, others would leave their count behind.
#[must_use]
pub(super) struct NameChange(());

impl NameChange {
    /// For a name that did not exist before, the last one. Before it, other
    /// ways to write the same path, or the name that it replaces.
    pub(super) fn creating(paths: &[&str]) -> Result<Self, i32> {
        paths.last().map_or(Ok(()), |path| case_names::creating(path))?;
        Ok(Self::begin(paths))
    }

    pub(super) fn begin(paths: &[&str]) -> Self {
        CHANGES.fetch_add(1, Ordering::SeqCst);
        for (i, path) in paths.iter().enumerate() {
            if !paths[..i].contains(path) {
                linux_resolve_cache_invalidate_path(path);
            }
        }
        Self(())
    }
}

impl Drop for NameChange {
    fn drop(&mut self) {
        // In this order: whoever sees no change also sees the new count.
        REMOVALS.fetch_add(1, Ordering::SeqCst);
        CHANGES.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Whether a lookup that began at this count may store its result. The caller
/// holds the lock of the cache.
fn still_valid(removals: u64) -> bool {
    CHANGES.load(Ordering::SeqCst) == 0 && REMOVALS.load(Ordering::SeqCst) == removals
}

/// Drop the entries that a change affects, once the change is visible.
/// Misses go first and are counted separately, because a lookup can turn a
/// miss that is about to go into a new resolved entry.
fn forget_paths(kept: impl Fn(&str, &str) -> bool) {
    REMOVALS.fetch_add(1, Ordering::SeqCst);
    LXE_NEGATIVE_PATH_CACHE.lock().retain(|e| kept(&e.rootfs, &e.path));
    REMOVALS.fetch_add(1, Ordering::SeqCst);
    LXE_RESOLVE_CACHE.lock().retain(|e| kept(&e.rootfs, &e.path));
}

pub(super) fn linux_translate_user_path(path_ptr: u64) -> Result<String, i32> {
    let path = super::handlers::helpers::read_user_str_safe(path_ptr).ok_or(EFAULT)?;
    if path.is_empty() {
        return Err(ENOENT);
    }
    Ok(linux_translate_absolute_path(&linux_lookup_path(path)?))
}

pub(super) fn linux_translate_at_path(dirfd: i32, path_ptr: u64) -> Result<String, i32> {
    let path = super::handlers::helpers::read_user_str_safe(path_ptr).ok_or(EFAULT)?;
    linux_translate_at_raw(dirfd, path)
}

pub(super) fn linux_translate_at_raw(dirfd: i32, path: &str) -> Result<String, i32> {
    if path.is_empty() {
        return Err(ENOENT);
    }
    if path.starts_with('/') || dirfd == LINUX_AT_FDCWD {
        return Ok(linux_translate_absolute_path(&linux_lookup_path(path)?));
    }
    let base = match crate::task::scheduler::current_fd_get(dirfd as u32).map(|e| e.kind) {
        Some(crate::fs::fd_table::FdKind::LinuxPath { id }) => opath::directory(id)?,
        _ => linux_fd_path(dirfd as u32)?,
    };
    if mounts::current().is_some() {
        let root = current_linux_rootfs();
        if !linux_path_under_rootfs(&root, &base) {
            return Err(EACCES);
        }
        let absolute = crate::fs::path::normalize(&alloc::format!("{}/{}", linux_strip_rootfs(&base), path));
        return Ok(linux_translate_absolute_path(&absolute));
    }
    Ok(crate::fs::path::normalize(&alloc::format!(
        "{}/{}", base, visible_to_native(&base, path)
    )))
}

/// Part of a path that a program has named, for a place in or below `base`.
pub(super) fn visible_to_native(base: &str, path: &str) -> String {
    let path = String::from(path);
    if case_names::apart(base) { case_names::native(path) } else { path }
}

pub(super) fn linux_translate_path(path: &str) -> String {
    let abs = linux_absolute_path(path);
    linux_translate_absolute_path(&abs)
}

/// Resolve a directory handle before normalizing the remainder. For
/// example /proc/self/fd/N/.. traverses the opened directory's parent.
pub(super) fn linux_lookup_path(path: &str) -> Result<String, i32> {
    if path.starts_with('/') {
        let path = follow_proc_root(path);
        if let Some(resolved) = proc_directory_suffix(path)? {
            return Ok(resolved);
        }
        return Ok(crate::fs::path::normalize(path));
    }
    let absolute = linux_absolute_path(path);
    Ok(proc_directory_suffix(&absolute)?.unwrap_or(absolute))
}

pub(super) fn linux_translate_absolute_path(abs: &str) -> String {
    match mounts::pseudo(abs).as_ref() {
        dev @ ("/dev/null" | "/dev/zero" | "/dev/console") => return String::from(dev),
        "/dev/tty" => return String::from("/dev/console"),
        _ => {}
    }
    let mut buf = [0; 512];
    let root = linux_rootfs_in(&mut buf);
    if abs == "/" {
        return String::from(if root.is_empty() { "/" } else { root });
    }
    let one = user_folders::one_name(root, abs);
    let abs = one.as_deref().unwrap_or(abs);
    let bound = mounts::translate(abs);
    let suffix = bound.as_deref().unwrap_or(abs);
    let mut path = String::with_capacity(root.len() + suffix.len());
    path.push_str(root);
    if suffix.contains(".~") {
        path.push_str(&visible_to_native(root, suffix));
    } else {
        path.push_str(suffix);
    }
    path
}

pub(super) fn linux_absolute_path(path: &str) -> String {
    if path.starts_with('/') {
        crate::fs::path::normalize(follow_proc_root(path))
    } else {
        let mut cwd_buf = [0u8; 512];
        let cwd_len = crate::task::scheduler::current_thread_cwd(&mut cwd_buf);
        let cwd = core::str::from_utf8(&cwd_buf[..cwd_len]).unwrap_or("/");
        if let Some(tail) = cwd.strip_prefix(mounts::UNREACHABLE) {
            let path = crate::fs::path::normalize(&alloc::format!("{tail}/{path}"));
            alloc::format!("{}{}", mounts::STACK, path.trim_end_matches('/'))
        } else if cwd == "/" || cwd.is_empty() {
            crate::fs::path::normalize(&alloc::format!("/{}", path))
        } else {
            crate::fs::path::normalize(&alloc::format!("{}/{}", cwd, path))
        }
    }
}

pub(super) fn linux_fd_path(fd: u32) -> Result<String, i32> {
    let entry = crate::task::scheduler::current_fd_get(fd).ok_or(EBADF)?;
    let global_id = match entry.kind {
        crate::fs::fd_table::FdKind::File { global_id } => global_id,
        _ => return Err(EBADF),
    };
    crate::fs::vfs::get_fd_path(global_id).map_err(fs_errno)
}

pub(super) fn linux_strip_rootfs(path: &str) -> String {
    let rootfs = current_linux_rootfs();
    if path == rootfs {
        String::from("/")
    } else if path.starts_with(&rootfs) && path.as_bytes().get(rootfs.len()) == Some(&b'/') {
        case_names::shown_path(String::from(&path[rootfs.len()..]))
    } else {
        String::from(path)
    }
}

/// Where a program of the calling thread gets with a native path
#[cfg(feature = "kunit")]
pub(crate) fn resolved(path: &str) -> Result<String, i32> {
    linux_resolve_translated_path(path, true, true)
}

pub(super) fn linux_resolve_translated_path(
    path: &str,
    follow_last: bool,
    allow_missing_final: bool,
) -> Result<String, i32> {
    let mut buf = [0; 512];
    let rootfs = linux_rootfs_in(&mut buf);
    let normalized = crate::fs::path::normalize_borrowed(path);
    if !linux_path_under_rootfs(rootfs, &normalized) {
        return Ok(normalized.into_owned());
    }
    // macOS programs share their files with every other program, whose
    // changes do not reach these caches.
    // Namespace-local bindings must not share a resolved symlink result
    // with an unrelated task or leave stale results across unmount.
    if mounts::current().is_some() || rootfs.is_empty() {
        return linux_resolve_translated_path_inner(
            rootfs, &normalized, follow_last, allow_missing_final, 0, &mut false,
        );
    }
    // A lookup racing a mount may still finish after it. Tag results
    // with the generation observed before resolving, never on insertion.
    let generation = mount_generation();
    let removals = REMOVALS.load(Ordering::SeqCst);
    if let Some(result) =
        linux_resolve_cache_get(generation, rootfs, &normalized, follow_last, allow_missing_final)
    {
        return result;
    }
    let mut personal = false;
    let result = linux_resolve_translated_path_inner(
        rootfs,
        &normalized,
        follow_last,
        allow_missing_final,
        0,
        &mut personal,
    );
    if personal || case_names::ambiguous(&normalized) {
        return result;
    }
    linux_resolve_cache_put(
        removals,
        generation,
        String::from(rootfs),
        normalized.into_owned(),
        follow_last,
        allow_missing_final,
        result.clone(),
    );
    result
}

/// Native package managers and file tools have no Linux rootfs. Drop
/// cached paths for affected roots, including misses for parent directories
/// and aliases reached via symlinks. Native exFAT paths can differ in case.
pub(crate) fn invalidate_native_paths(paths: &[&str]) {
    paths.iter().for_each(|path| case_names::changed(path));
    let unaffected = |root: &str| {
        !paths.iter().any(|path| {
            path.get(..root.len()).is_some_and(|s| s.eq_ignore_ascii_case(root))
                && matches!(path.as_bytes().get(root.len()), None | Some(b'/'))
        })
    };
    forget_paths(|root, _| unaffected(root));
}

pub(super) fn linux_resolve_cache_invalidate_path(path: &str) {
    let rootfs = current_linux_rootfs();
    if rootfs.is_empty() {
        return invalidate_native_paths(&[path]); // it may lie in the Linux root
    }
    case_names::changed(path);
    let normalized = crate::fs::path::normalize(path);
    let shown = case_names::shown_path(normalized.clone());
    forget_paths(|root, cached| {
        root != rootfs
            || !linux_cache_path_affected(cached, &normalized)
                && !linux_cache_path_affected(cached, &shown)
    });
}

fn linux_cache_path_affected(cached: &str, changed: &str) -> bool {
    // The volume folds case: a new "Ab" also answers for "ab".
    cached.eq_ignore_ascii_case(changed) || crate::fs::path::below_any_case(cached, changed)
}

fn linux_resolve_cache_get(
    generation: u64,
    rootfs: &str,
    path: &str,
    follow_last: bool,
    allow_missing_final: bool,
) -> Option<Result<String, i32>> {
    let index = Resolved::bucket(path);
    let cache = LXE_RESOLVE_CACHE.lock();
    cache.entries(index)
        .iter()
        .find(|entry| {
            entry.generation == generation && entry.rootfs == rootfs
                && entry.path == path
                && entry.follow_last == follow_last
                && entry.allow_missing_final == allow_missing_final
        })
        .map(|entry| entry.result.clone())
}

fn linux_resolve_cache_put(
    removals: u64,
    generation: u64,
    rootfs: String,
    path: String,
    follow_last: bool,
    allow_missing_final: bool,
    result: Result<String, i32>,
) {
    let index = Resolved::bucket(&path);
    let item = LxeResolveCacheEntry { generation, rootfs, path, follow_last, allow_missing_final, result };
    let mut cache = LXE_RESOLVE_CACHE.lock();
    if !still_valid(removals) { return; }
    cache.insert(index, item, |old, new| {
        old.rootfs == new.rootfs && old.path == new.path
            && old.follow_last == new.follow_last
            && old.allow_missing_final == new.allow_missing_final
    });
}

fn linux_negative_path_cache_contains(generation: u64, rootfs: &str, path: &str) -> bool {
    let index = Negative::bucket(path);
    LXE_NEGATIVE_PATH_CACHE.lock().entries(index)
        .iter()
        .any(|entry| entry.generation == generation && entry.rootfs == rootfs && entry.path == path)
}

fn linux_negative_path_cache_put(removals: u64, generation: u64, rootfs: &str, path: &str) {
    if user_folders::shared(path) { return; }
    let index = Negative::bucket(path);
    let item = LxeNegativePathEntry { generation, rootfs: String::from(rootfs), path: String::from(path) };
    let mut cache = LXE_NEGATIVE_PATH_CACHE.lock();
    if !still_valid(removals) { return; }
    cache.insert(index, item, |old, new| {
        old.rootfs == new.rootfs && old.path == new.path
    });
}

/// `personal` is set if a part of the way lies in the folders of a user. Then
/// the result depends on the caller, and other programs change what is there.
fn linux_resolve_translated_path_inner(
    rootfs: &str,
    path: &str,
    follow_last: bool,
    allow_missing_final: bool,
    depth: u32,
    personal: &mut bool,
) -> Result<String, i32> {
    if depth > 16 {
        return Err(ELOOP);
    }
    // The initial path and each expanded symlink target are normalized by
    // the caller. Grow one candidate in place instead of copying each prefix.
    let rel = linux_rootfs_relative(rootfs, path);
    let components: Vec<&str> = rel
        .split('/')
        .filter(|component| !component.is_empty())
        .collect();
    let mut candidate = String::with_capacity(path.len());
    candidate.push_str(rootfs);
    let cacheable = mounts::current().is_none() && !rootfs.is_empty();
    let generation = mount_generation();
    let removals = REMOVALS.load(Ordering::SeqCst);
    if components.is_empty() {
        if candidate.is_empty() {
            candidate.push('/');
        }
        return Ok(candidate);
    }

    let cases = case_names::of(rootfs);
    let mut marked = false;
    for (idx, component) in components.iter().enumerate() {
        let is_last = idx == components.len() - 1;
        if !candidate.ends_with('/') {
            candidate.push('/');
        }
        let start = candidate.len();
        case_names::push(cases.as_deref(), rootfs, &mut candidate, component, marked);
        // They begin at `/Users` or `/home/lxe-UID/Downloads`.
        *personal |= matches!(idx, 0 | 2) && user_folders::shared(&candidate);
        if cacheable && linux_negative_path_cache_contains(generation, rootfs, &candidate) {
            if is_last && allow_missing_final {
                return Ok(candidate);
            }
            return Err(ENOENT);
        }
        let found = if rootfs.is_empty() {
            crate::fs::vfs::lstat(&candidate)
        } else {
            case_names::exactly(&mut candidate, start, component)
        };
        match found {
            Ok(st) if st.is_symlink && (!is_last || follow_last) => {
                let target = crate::fs::vfs::readlink(&candidate).map_err(fs_errno)?;
                if target.contains('\0') { return Err(EINVAL); }
                let parent = linux_parent_path(&candidate);
                let next = if mounts::current().is_some() {
                    let local = linux_strip_rootfs(&parent);
                    let dest = linux_resolve_link_target("/", &local, &target, &[]);
                    let rest = components[idx + 1..].join("/");
                    let dest = crate::fs::path::normalize(&linux_join_path(&dest, &case_names::shown_path(rest)));
                    let translated = linux_translate_absolute_path(&dest);
                    if !linux_path_under_rootfs(rootfs, &translated) {
                        return Err(EACCES);
                    }
                    crate::fs::path::normalize(&translated)
                } else {
                    let target = visible_to_native(rootfs, &target);
                    linux_resolve_link_target(rootfs, &parent, &target, &components[idx + 1..])
                };
                if user_folders::link_refused(&candidate, st.uid, &next) {
                    return Err(EACCES);
                }
                return linux_resolve_translated_path_inner(
                    rootfs,
                    &next,
                    follow_last,
                    allow_missing_final,
                    depth + 1,
                    personal,
                );
            }
            Ok(st) => marked = st.case_pairs(),
            Err(crate::fs::vfs::FsError::NotFound)
                if fifo::metadata(&candidate).is_some() || socket::unix::metadata(&candidate).is_some() => {
                return if is_last { Ok(candidate) } else { Err(ENOTDIR) };
            }
            Err(crate::fs::vfs::FsError::NotFound) if is_last && allow_missing_final => {
                if cacheable && !case_names::ambiguous(&candidate) { linux_negative_path_cache_put(removals, generation, rootfs, &candidate); }
                return Ok(candidate);
            }
            Err(crate::fs::vfs::FsError::NotFound) => {
                if cacheable && !case_names::ambiguous(&candidate) { linux_negative_path_cache_put(removals, generation, rootfs, &candidate); }
                return Err(ENOENT);
            }
            Err(e) => return Err(fs_errno(e)),
        }
    }
    Ok(candidate)
}

/// The /proc or /dev name behind a symlink on a file system, such as a log file
/// that points to /dev/stderr. These targets do not exist on any file system.
pub(super) fn link_into_proc(path: &str) -> Option<String> {
    let mut path = crate::fs::path::normalize(path);
    for _ in 0..16 {
        let (parent, name) = path.rsplit_once('/')?;
        let parent = linux_resolve_translated_path(parent, true, false).ok()?;
        let link = linux_join_path(&parent, name);
        if !crate::fs::vfs::lstat(&link).ok()?.is_symlink { return None; }
        let target = crate::fs::vfs::readlink(&link).ok()?;
        let next = linux_resolve_link_target("/", &linux_strip_rootfs(&parent), &target, &[]);
        if procfs::linux_proc_node(&next).is_some() { return Some(next); }
        path = linux_translate_absolute_path(&next);
    }
    None
}

pub(super) fn linux_path_under_rootfs(rootfs: &str, path: &str) -> bool {
    path == rootfs || (path.starts_with(rootfs) && path.as_bytes().get(rootfs.len()) == Some(&b'/'))
}

fn linux_rootfs_relative<'a>(rootfs: &str, path: &'a str) -> &'a str {
    if path == rootfs {
        ""
    } else if path.starts_with(rootfs) && path.as_bytes().get(rootfs.len()) == Some(&b'/') {
        &path[rootfs.len() + 1..]
    } else {
        path.trim_start_matches('/')
    }
}

pub(super) fn linux_join_path(base: &str, component: &str) -> String {
    if base == "/" {
        alloc::format!("/{}", component)
    } else if base.ends_with('/') {
        alloc::format!("{}{}", base, component)
    } else {
        alloc::format!("{}/{}", base, component)
    }
}

pub(super) fn linux_parent_path(path: &str) -> String {
    let normalized = crate::fs::path::normalize(path);
    match normalized.rfind('/') {
        Some(0) | None => String::from("/"),
        Some(idx) => String::from(&normalized[..idx]),
    }
}

pub(super) fn linux_resolve_link_target(
    rootfs: &str,
    parent: &str,
    target: &str,
    remaining: &[&str],
) -> String {
    let mut path = if target.starts_with('/') {
        if target == "/" {
            String::from(rootfs)
        } else {
            alloc::format!("{}{}", rootfs, target)
        }
    } else {
        linux_join_path(parent, target)
    };
    for component in remaining {
        path = linux_join_path(&path, component);
    }
    let path = crate::fs::path::normalize(&path);
    let one = path.strip_prefix(rootfs).and_then(|local| user_folders::one_name(rootfs, local));
    one.map_or(path, |name| if rootfs == "/" { name } else { alloc::format!("{rootfs}{name}") })
}

pub(super) fn linux_log_path_error(
    op: &str,
    linux_path: &str,
    translated_path: &str,
    resolved_path: &str,
    errno: i32,
) {
    if super::trace::enabled() {
        crate::serial_verbose_println!(
            "lxe linux {}: failed errno={} linux='{}' translated='{}' resolved='{}'",
            op,
            errno,
            linux_path,
            translated_path,
            resolved_path
        );
    }
}

/// A link of a Linux base would take the VFS to a native path outside of it.
/// Links are resolved here before the VFS gets a name. If it still meets one,
/// the program has put it there in between, and must not get past its root.
/// The same is true for the folders of users, which lie beside that root.
/// `link` has no slash in front.
pub(crate) fn link_leads_out(link: &str, target: &str) -> bool {
    if !crate::task::scheduler::current_thread_abi().is_linux() {
        return false;
    }
    let mut buf = [0; 512];
    let root = linux_rootfs_in(&mut buf);
    let Some(inside) = root.strip_prefix('/').filter(|root| !root.is_empty()) else { return false };
    (linux_path_under_rootfs(inside, link) || linux_path_under_rootfs("Users", link))
        && !linux_path_under_rootfs(root, target)
}

pub(super) fn current_linux_rootfs() -> String {
    String::from(linux_rootfs_in(&mut [0; 512]))
}

fn linux_rootfs_in(buf: &mut [u8; 512]) -> &str {
    let len = crate::task::scheduler::current_thread_linux_rootfs(buf);
    if len == 0 {
        // macOS programs see the native tree.
        let mac = crate::task::scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::MacX86_64;
        return if mac { "" } else { LXE_ROOTFS };
    }
    core::str::from_utf8(&buf[..len]).unwrap_or(LXE_ROOTFS)
}

pub(super) fn linux_fs_err(e: crate::fs::vfs::FsError) -> u64 {
    linux_err(fs_errno(e))
}

pub(super) fn fs_errno(e: crate::fs::vfs::FsError) -> i32 {
    use crate::fs::vfs::FsError;
    match e {
        FsError::NotFound => 2,
        FsError::PermissionDenied => 13,
        FsError::ReadOnly => 30, // EROFS
        FsError::Sealed => EPERM,
        FsError::Busy => EBUSY,
        FsError::AlreadyExists => 17,
        FsError::NotADirectory => 20,
        FsError::IsADirectory => 21,
        FsError::NoSpace => 28,
        FsError::IoError | FsError::HardLink(_) => 5,
        FsError::InvalidPath => 22,
        FsError::TooManyOpenFiles => 24,
        FsError::BadFd => 9,
        FsError::DirectoryNotEmpty => 39,
        FsError::NotSupported => 95,
    }
}

pub(super) fn linux_fd_identity(global_id: u32) -> (u64, u64) {
    #[cfg(target_arch = "x86_64")]
    if let Some((file, _)) = crate::fs::vfs::shm::get(global_id) {
        return (crate::fs::vfs::shm::DEVICE as u64, file.ino);
    }
    if let Some(file) = crate::fs::vfs::tmpfs::get(global_id) {
        return file.node.identity();
    }
    if let Some((id, _)) = crate::fs::vfs::links::fd_info(global_id) {
        let name = crate::fs::vfs::get_fd_path(global_id);
        let device = named_identity(name.as_deref().unwrap_or(LXE_ROOTFS)).0;
        return (device, linked_inode(id));
    }
    match crate::fs::vfs::get_fd_path(global_id) {
        Ok(path) => linux_stat_identity(&path),
        Err(_) => (1, global_id as u64 + 2),
    }
}

fn linked_inode(id: u32) -> u64 {
    u64::from(id).max(1) | if compat32() { 0 } else { 1 << 40 }
}

/// All names of one file report the same inode, on the device of their
/// directories. Otherwise tools that stay on one file system skip them.
pub(super) fn linux_stat_identity(path: &str) -> (u64, u64) {
    let (device, inode) = named_identity(path);
    match crate::fs::vfs::links::info(path) {
        Some((id, _)) => (device, linked_inode(id)),
        None => (device, inode),
    }
}

fn named_identity(path: &str) -> (u64, u64) {
    if let Some(node) = crate::fs::vfs::tmpfs::node(path) {
        return node.identity();
    }
    if let Some(crate::fs::vfs::tmpfs::Route::Disk { backing, .. }) = mounts::private_mount(path) {
        // Programs that look for the trash or move files expect the disk of
        // the home folder in all of it.
        let dev = if backing.starts_with(LXE_ROOTFS) || user_folders::shared(path) { 0x1cf } else { 1 };
        return (dev, linux_path_inode(&backing));
    }
    let dev = if path.starts_with(LXE_ROOTFS) {
        0x1cf
    } else {
        1
    };
    (dev, linux_path_inode(path))
}

pub(super) fn linux_path_inode(path: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    // "Ab" and "ab" are one file on the volume. Programs have to see that:
    // `cp Ab ab` would empty the file before reading it.
    for &b in path.as_bytes() {
        hash ^= b.to_ascii_lowercase() as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    // Both directory enumeration and stat* use these synthetic identities.
    // i386 glibc's default ino_t is 32 bits and rejects a wider inode with
    // EOVERFLOW, even on an empty file. Fold the path hash here so stat64,
    // statx and getdents64 also agree. Keep actual file sizes full width.
    if compat32() {
        (hash as u32 ^ (hash >> 32) as u32).max(1) as u64
    } else {
        hash & 0x7fff_ffff_ffff_ffff
    }
}
