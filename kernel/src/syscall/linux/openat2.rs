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
    if flags & TMPFILE != 0 {
        if flags & DIRECTORY == 0 || flags & 3 == 0 {
            return linux_err(EINVAL);
        }
        return linux_err(EOPNOTSUPP);
    }
    // A check before openat cannot guarantee constraints during the walk.
    // Refuse the request before any lookup or creation until the walker can.
    // Access mode 3 requests a descriptor that cannot read or write.
    // The openat path would turn it into a readable descriptor.
    if resolve != 0 || flags & 3 == 3 {
        return linux_err(EOPNOTSUPP);
    }
    linux_openat(dirfd, path, flags, mode)
}
