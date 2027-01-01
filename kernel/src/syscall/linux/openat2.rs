//! Linux open_how has the same layout on i386 and x86-64.
use super::*;

const CREATE: u64 = 0o100;
const DIRECTORY: u64 = 0o200000;
const NOFOLLOW: u64 = 0o400000;
const CLOEXEC: u64 = 0o2000000;
const TMPFILE: u64 = 0o20000000;
// Access mode, create, excl, noctty, trunc, append, nonblock, dsync,
// async, direct, largefile, directory, nofollow, noatime, cloexec, sync.
const FLAGS: u64 = 3 | 0o7777700 | opath::O_PATH | TMPFILE;
const BENEATH: u64 = 8;
const VERSION_ZERO: usize = 24;
const MAX_SIZE: usize = 4096;

pub(super) fn open(dirfd: i32, path: u64, how: u64, size: u64) -> u64 {
    if size < VERSION_ZERO as u64 {
        return linux_err(EINVAL);
    }
    if size > MAX_SIZE as u64 {
        return linux_err(E2BIG);
    }
    let Some(bytes) = handlers::helpers::copy_user_bytes(how, size as usize, MAX_SIZE) else {
        return linux_err(EFAULT);
    };
    if bytes[VERSION_ZERO..].iter().any(|&b| b != 0) {
        return linux_err(E2BIG);
    }
    let word = |i: usize| u64::from_ne_bytes(bytes[i..i + 8].try_into().unwrap());
    let (flags, mode, resolve) = (word(0), word(8), word(16));
    if flags & !FLAGS != 0 || resolve & !0x3f != 0 || resolve & 0x18 == 0x18 {
        return linux_err(EINVAL);
    }
    if flags & opath::O_PATH != 0 && flags & !(opath::O_PATH | DIRECTORY | NOFOLLOW | CLOEXEC) != 0 {
        return linux_err(EINVAL);
    }
    if mode & !0o7777 != 0 || (mode != 0 && flags & (CREATE | TMPFILE) == 0)
        || flags & (CREATE | DIRECTORY) == (CREATE | DIRECTORY)
    {
        return linux_err(EINVAL);
    }
    if flags & TMPFILE != 0 && (flags & DIRECTORY == 0 || flags & 3 == 0) {
        return linux_err(EINVAL);
    }
    if resolve == BENEATH && flags & !CLOEXEC == (opath::O_PATH | DIRECTORY | NOFOLLOW) {
        return beneath(dirfd, path, flags).map_or_else(linux_err, u64::from);
    }
    // Preserve the old ENOSYS fallback for valid but unsupported requests.
    // openat cannot enforce walk constraints, provide an anonymous file here
    // or make an access-mode-3 descriptor that permits neither read nor write.
    if resolve != 0 || flags & TMPFILE != 0 || flags & 3 == 3 {
        return linux_err(ENOSYS);
    }
    linux_openat(dirfd, path, flags, mode)
}

/// One direct child of an open directory. Never pass the original pointer
/// to openat after checking it and never follow a link at the leaf.
fn beneath(dirfd: i32, ptr: u64, flags: u64) -> Result<u32, i32> {
    if dirfd == LINUX_AT_FDCWD { return Err(ENOSYS); }
    let len = handlers::helpers::read_user_str_safe(ptr).ok_or(EFAULT)?.len();
    if len == 4096 { return Err(36); } // ENAMETOOLONG
    let bytes = handlers::helpers::copy_user_bytes(ptr, len + 1, 4096).ok_or(EFAULT)?;
    let bytes = bytes.strip_suffix(&[0]).ok_or(EAGAIN)?;
    let raw = core::str::from_utf8(bytes).map_err(|_| EINVAL)?;
    if raw.is_empty() { return Err(ENOENT); }
    let name = raw.trim_end_matches('/');
    if raw.starts_with('/') || name == ".." || name.starts_with("../") {
        return Err(18); // EXDEV
    }
    if name == "." || name.contains(['/', '\\', '\0']) {
        return Err(ENOSYS);
    }
    opath::child_directory(dirfd as u32, name, flags)
}
