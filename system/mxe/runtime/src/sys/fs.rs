//! Files and directories.
use super::{bits, bits_back, errno, get, names, put, place};
use std::ffi::{c_char, c_int, c_long, c_void, CStr};

const OPEN: &[(u32, u32)] = &[
    (0x4, libc::O_NONBLOCK as u32),
    (0x8, libc::O_APPEND as u32),
    (0x40, libc::O_ASYNC as u32),
    (0x80, libc::O_SYNC as u32),
    (0x100, libc::O_NOFOLLOW as u32),
    (0x200, libc::O_CREAT as u32),
    (0x400, libc::O_TRUNC as u32),
    (0x800, libc::O_EXCL as u32),
    (0x20000, libc::O_NOCTTY as u32),
    (0x100000, libc::O_DIRECTORY as u32),
    (0x400000, libc::O_DSYNC as u32),
    (0x1000000, libc::O_CLOEXEC as u32),
];

pub fn open_flags(mac: c_int) -> c_int {
    let mut flags = (mac & 3) | bits(mac as u32, OPEN) as c_int;
    if mac & 0x200000 != 0 {
        flags |= libc::O_PATH | libc::O_NOFOLLOW; // O_SYMLINK
    }
    flags
}

pub fn at_fd(fd: c_int) -> c_int {
    if fd == -2 { libc::AT_FDCWD } else { fd }
}

fn at_flags(mac: c_int) -> c_int {
    bits(mac as u32, &[
        (0x10, libc::AT_EACCESS as u32),
        (0x20, libc::AT_SYMLINK_NOFOLLOW as u32),
        (0x40, libc::AT_SYMLINK_FOLLOW as u32),
        (0x80, libc::AT_REMOVEDIR as u32),
    ]) as c_int
}

// The mode is an int in the same register whether or not it is variadic.
pub unsafe extern "C" fn open(path: *const c_char, flags: c_int, mode: u32) -> c_int {
    openat(-2, path, flags, mode)
}

pub unsafe extern "C" fn openat(dir: c_int, path: *const c_char, flags: c_int, mode: u32) -> c_int {
    const SHLOCK: c_int = 0x10;
    const EXLOCK: c_int = 0x20;
    let fd = place::with(path, |path| libc::openat(at_fd(dir), path, open_flags(flags), mode));
    if fd >= 0 && flags & (SHLOCK | EXLOCK) != 0 {
        let how = if flags & EXLOCK != 0 { libc::LOCK_EX } else { libc::LOCK_SH };
        let wait = if flags & 4 != 0 { libc::LOCK_NB } else { 0 };
        if libc::flock(fd, how | wait) != 0 {
            let error = *libc::__errno_location();
            libc::close(fd);
            return errno::fail(error);
        }
    }
    fd
}

pub unsafe extern "C" fn fcntl(fd: c_int, command: c_int, arg: usize) -> c_int {
    match command {
        0..=2 | 5 | 6 => {
            let command = match command {
                5 => libc::F_GETOWN,
                6 => libc::F_SETOWN,
                same => same,
            };
            let r = libc::fcntl(fd, command, arg);
            if command == libc::F_DUPFD {
                super::kqueue::copied(fd, r);
            }
            r
        }
        3 => {
            let flags = libc::fcntl(fd, libc::F_GETFL);
            if flags < 0 {
                return -1;
            }
            (flags & 3) | bits_back(flags as u32, OPEN) as c_int
        }
        4 => libc::fcntl(fd, libc::F_SETFL, open_flags(arg as c_int)),
        7..=9 | 90..=92 => {
            let p = arg as *mut u8;
            let mut lock: libc::flock = std::mem::zeroed();
            lock.l_start = get(p, 0);
            lock.l_len = get(p, 8);
            lock.l_pid = get(p, 16);
            lock.l_type = match get::<i16>(p, 20) {
                1 => libc::F_RDLCK as _,
                2 => libc::F_UNLCK as _,
                _ => libc::F_WRLCK as _,
            };
            lock.l_whence = get(p, 22);
            let command = match command {
                7 => libc::F_GETLK,
                8 => libc::F_SETLK,
                9 => libc::F_SETLKW,
                90 => libc::F_OFD_SETLK,
                91 => libc::F_OFD_SETLKW,
                _ => libc::F_OFD_GETLK,
            };
            let r = libc::fcntl(fd, command, &mut lock);
            if r == 0 && matches!(command, libc::F_GETLK | libc::F_OFD_GETLK) {
                put(p, 0, lock.l_start);
                put(p, 8, lock.l_len);
                put(p, 16, lock.l_pid);
                put::<i16>(p, 20, match lock.l_type as c_int {
                    libc::F_RDLCK => 1,
                    libc::F_UNLCK => 2,
                    _ => 3,
                });
                put(p, 22, lock.l_whence);
            }
            r
        }
        // Hints: preallocation, read-ahead, caching.
        42 | 44 | 45 | 48 => 0,
        50 => {
            let link = format!("/proc/self/fd/{fd}\0");
            let n = libc::readlink(link.as_ptr() as *const c_char, arg as *mut c_char, 1023);
            if n < 0 {
                return -1;
            }
            *(arg as *mut c_char).add(n as usize) = 0;
            0
        }
        51 | 85 => libc::fsync(fd),
        67 => {
            let r = libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, arg);
            super::kqueue::copied(fd, r);
            r
        }
        _ => errno::fail(libc::EINVAL),
    }
}

/// `struct stat` with 64-bit inode numbers.
unsafe fn put_stat(out: *mut u8, s: &libc::stat) {
    std::ptr::write_bytes(out, 0, 144);
    put(out, 0, s.st_dev as i32);
    put(out, 4, s.st_mode as u16);
    put(out, 6, s.st_nlink as u16);
    put(out, 8, s.st_ino);
    put(out, 16, s.st_uid);
    put(out, 20, s.st_gid);
    put(out, 24, s.st_rdev as i32);
    let mut at = 32;
    // The last pair is the creation time. Linux reports none here.
    for (sec, nsec) in [
        (s.st_atime, s.st_atime_nsec),
        (s.st_mtime, s.st_mtime_nsec),
        (s.st_ctime, s.st_ctime_nsec),
        (s.st_mtime, s.st_mtime_nsec),
    ] {
        put(out, at, sec);
        put(out, at + 8, nsec);
        at += 16;
    }
    put(out, 96, s.st_size);
    put(out, 104, s.st_blocks);
    put(out, 112, s.st_blksize as i32);
}

pub unsafe extern "C" fn fstatat(dir: c_int, path: *const c_char, out: *mut u8, flags: c_int) -> c_int {
    let mut s = std::mem::zeroed();
    let r = place::with(path, |path| libc::fstatat(at_fd(dir), path, &mut s, at_flags(flags)));
    if r == 0 {
        put_stat(out, &s);
    }
    r
}
pub unsafe extern "C" fn stat(path: *const c_char, out: *mut u8) -> c_int {
    fstatat(-2, path, out, 0)
}
pub unsafe extern "C" fn lstat(path: *const c_char, out: *mut u8) -> c_int {
    fstatat(-2, path, out, 0x20)
}
pub unsafe extern "C" fn fstat(fd: c_int, out: *mut u8) -> c_int {
    let mut s = std::mem::zeroed();
    let r = libc::fstat(fd, &mut s);
    if r == 0 {
        put_stat(out, &s);
    }
    r
}

unsafe fn put_statfs(out: *mut u8, s: &libc::statfs) {
    std::ptr::write_bytes(out, 0, 2168);
    put(out, 0, s.f_bsize as u32);
    put(out, 4, s.f_bsize as i32);
    put(out, 8, s.f_blocks);
    put(out, 16, s.f_bfree);
    put(out, 24, s.f_bavail);
    put(out, 32, s.f_files);
    put(out, 40, s.f_ffree);
    let name = b"anyos";
    std::ptr::copy_nonoverlapping(name.as_ptr(), out.add(72), name.len());
    *out.add(88) = b'/';
    *out.add(88 + 1024) = b'/';
}
pub unsafe extern "C" fn statfs(path: *const c_char, out: *mut u8) -> c_int {
    let mut s = std::mem::zeroed();
    let r = names::with(path, |path| libc::statfs(path, &mut s));
    if r == 0 {
        put_statfs(out, &s);
    }
    r
}
pub unsafe extern "C" fn fstatfs(fd: c_int, out: *mut u8) -> c_int {
    let mut s = std::mem::zeroed();
    let r = libc::fstatfs(fd, &mut s);
    if r == 0 {
        put_statfs(out, &s);
    }
    r
}

pub unsafe extern "C" fn faccessat(dir: c_int, path: *const c_char, mode: c_int, flags: c_int) -> c_int {
    place::with(path, |path| libc::faccessat(at_fd(dir), path, mode, at_flags(flags)))
}
pub unsafe extern "C" fn access(path: *const c_char, mode: c_int) -> c_int {
    place::with(path, |path| libc::access(path, mode))
}
pub unsafe extern "C" fn fchmodat(dir: c_int, path: *const c_char, mode: u16, flags: c_int) -> c_int {
    names::with(path, |path| libc::fchmodat(at_fd(dir), path, mode as u32, at_flags(flags)))
}
pub unsafe extern "C" fn fchownat(dir: c_int, path: *const c_char, uid: u32, gid: u32, flags: c_int) -> c_int {
    names::with(path, |path| libc::fchownat(at_fd(dir), path, uid, gid, at_flags(flags)))
}
pub unsafe extern "C" fn unlinkat(dir: c_int, path: *const c_char, flags: c_int) -> c_int {
    names::with(path, |path| libc::unlinkat(at_fd(dir), path, at_flags(flags)))
}
pub unsafe extern "C" fn linkat(from: c_int, a: *const c_char, to: c_int, b: *const c_char, flags: c_int) -> c_int {
    names::with(a, |a| names::with(b, |b| libc::linkat(at_fd(from), a, at_fd(to), b, at_flags(flags))))
}
pub unsafe extern "C" fn symlinkat(target: *const c_char, dir: c_int, path: *const c_char) -> c_int {
    names::with(path, |path| libc::symlinkat(target, at_fd(dir), path))
}
pub unsafe extern "C" fn readlinkat(dir: c_int, path: *const c_char, out: *mut c_char, len: usize) -> isize {
    place::with_companion(path, |path| libc::readlinkat(at_fd(dir), path, out, len))
}
pub unsafe extern "C" fn mkdirat(dir: c_int, path: *const c_char, mode: u16) -> c_int {
    names::with(path, |path| libc::mkdirat(at_fd(dir), path, mode as u32))
}
pub unsafe extern "C" fn renameat(from: c_int, a: *const c_char, to: c_int, b: *const c_char) -> c_int {
    names::with(a, |a| names::with(b, |b| libc::renameat(at_fd(from), a, at_fd(to), b)))
}
pub unsafe extern "C" fn renameatx_np(from: c_int, a: *const c_char, to: c_int, b: *const c_char, flags: u32) -> c_int {
    // RENAME_SWAP and RENAME_EXCL
    let flags = bits(flags, &[(2, 2), (4, 1)]);
    names::with(a, |a| names::with(b, |b| libc::syscall(libc::SYS_renameat2, at_fd(from), a, at_fd(to), b, flags) as c_int))
}
pub unsafe extern "C" fn renamex_np(a: *const c_char, b: *const c_char, flags: u32) -> c_int {
    renameatx_np(-2, a, -2, b, flags)
}

unsafe fn times(times: *const libc::timespec) -> Option<[libc::timespec; 2]> {
    if times.is_null() {
        return None;
    }
    let mut pair = [*times, *times.add(1)];
    for t in &mut pair {
        match t.tv_nsec {
            -1 => t.tv_nsec = libc::UTIME_NOW,
            -2 => t.tv_nsec = libc::UTIME_OMIT,
            _ => {}
        }
    }
    Some(pair)
}
pub unsafe extern "C" fn utimensat(dir: c_int, path: *const c_char, t: *const libc::timespec, flags: c_int) -> c_int {
    let t = times(t);
    names::with(path, |path| libc::utimensat(at_fd(dir), path, t.as_ref().map_or(std::ptr::null(), |t| t.as_ptr()), at_flags(flags)))
}
pub unsafe extern "C" fn futimens(fd: c_int, t: *const libc::timespec) -> c_int {
    let t = times(t);
    libc::futimens(fd, t.as_ref().map_or(std::ptr::null(), |t| t.as_ptr()))
}
unsafe fn timevals(t: *const u8) -> Option<[libc::timeval; 2]> {
    let read = |at| super::time::timeval(t.add(at));
    (!t.is_null()).then(|| [read(0), read(16)])
}
pub unsafe extern "C" fn utimes(path: *const c_char, t: *const u8) -> c_int {
    let t = timevals(t);
    names::with(path, |path| libc::utimes(path, t.as_ref().map_or(std::ptr::null(), |t| t.as_ptr())))
}
/// Two times in seconds, the same on both systems.
pub unsafe extern "C" fn utime(path: *const c_char, t: *const libc::utimbuf) -> c_int {
    names::with(path, |path| libc::utime(path, t))
}
pub unsafe extern "C" fn futimes(fd: c_int, t: *const u8) -> c_int {
    let t = timevals(t);
    libc::futimes(fd, t.as_ref().map_or(std::ptr::null(), |t| t.as_ptr()))
}

const PATH_MAX: usize = 1024;
pub unsafe extern "C" fn realpath(path: *const c_char, out: *mut c_char) -> *mut c_char {
    if out.is_null() {
        return super::given::realpath(path);
    }
    // The buffer of the program is only 1024 bytes long.
    let full = place::with_companion(path, |path| libc::realpath(path, std::ptr::null_mut()));
    if full.is_null() {
        return full;
    }
    let len = libc::strlen(full) + 1;
    let result = if len > PATH_MAX {
        errno::fail(libc::ENAMETOOLONG);
        std::ptr::null_mut()
    } else {
        std::ptr::copy_nonoverlapping(full, out, len);
        out
    };
    libc::free(full as *mut c_void);
    result
}

pub unsafe extern "C" fn pathconf(path: *const c_char, name: c_int) -> c_long {
    // The first nine names are the same with a different base.
    if (1..=9).contains(&name) { names::with(path, |path| libc::pathconf(path, name - 1)) } else { errno::fail(libc::EINVAL) as c_long }
}
pub unsafe extern "C" fn fpathconf(fd: c_int, name: c_int) -> c_long {
    if (1..=9).contains(&name) { libc::fpathconf(fd, name - 1) } else { errno::fail(libc::EINVAL) as c_long }
}

/// Stream returned by `opendir` with room for one macOS entry.
#[repr(C)]
pub struct Dir {
    native: *mut libc::DIR,
    entry: [u8; 1048],
}

unsafe fn wrap(native: *mut libc::DIR) -> *mut Dir {
    if native.is_null() {
        return std::ptr::null_mut();
    }
    Box::into_raw(Box::new(Dir { native, entry: [0; 1048] }))
}
pub unsafe extern "C" fn opendir(path: *const c_char) -> *mut Dir {
    wrap(place::with(path, |path| libc::opendir(path)))
}
/// Two of the flags have changed places.
pub unsafe extern "C" fn fnmatch(pattern: *const c_char, text: *const c_char, flags: c_int) -> c_int {
    libc::fnmatch(pattern, text, flags & !3 | (flags & 1) << 1 | (flags & 2) >> 1)
}
pub unsafe extern "C" fn chdir(path: *const c_char) -> c_int {
    place::with(path, |path| libc::chdir(path))
}
pub unsafe extern "C" fn fdopendir(fd: c_int) -> *mut Dir {
    wrap(libc::fdopendir(fd))
}
pub unsafe extern "C" fn closedir(dir: *mut Dir) -> c_int {
    let dir = Box::from_raw(dir);
    libc::closedir(dir.native)
}
pub unsafe extern "C" fn dirfd(dir: *mut Dir) -> c_int {
    libc::dirfd((*dir).native)
}
pub unsafe extern "C" fn rewinddir(dir: *mut Dir) {
    libc::rewinddir((*dir).native)
}
pub unsafe extern "C" fn telldir(dir: *mut Dir) -> c_long {
    libc::telldir((*dir).native)
}
pub unsafe extern "C" fn seekdir(dir: *mut Dir, at: c_long) {
    libc::seekdir((*dir).native, at)
}

unsafe fn next(native: *mut libc::DIR, out: *mut u8) -> bool {
    let e = libc::readdir(native);
    if e.is_null() {
        return false;
    }
    let name = CStr::from_ptr((*e).d_name.as_ptr()).to_bytes_with_nul();
    put(out, 0, (*e).d_ino);
    put(out, 8, (*e).d_off);
    put(out, 16, ((21 + name.len() + 7) & !7) as u16);
    put(out, 18, (name.len() - 1) as u16);
    put(out, 20, (*e).d_type);
    std::ptr::copy_nonoverlapping(name.as_ptr(), out.add(21), name.len());
    true
}
pub unsafe extern "C" fn readdir(dir: *mut Dir) -> *mut u8 {
    let entry = (&raw mut (*dir).entry) as *mut u8;
    if next((*dir).native, entry) { entry } else { std::ptr::null_mut() }
}
pub unsafe extern "C" fn readdir_r(dir: *mut Dir, entry: *mut u8, result: *mut *mut u8) -> c_int {
    let error = libc::__errno_location();
    *error = 0;
    *result = if next((*dir).native, entry) { entry } else { std::ptr::null_mut() };
    errno::returned(std::mem::take(&mut *error))
}

/// `sendfile(file, socket, offset, &length, headers, flags)`
pub unsafe extern "C" fn sendfile(fd: c_int, socket: c_int, offset: i64, len: *mut i64, headers: *const c_void, _flags: c_int) -> c_int {
    if !headers.is_null() {
        return errno::fail(libc::EINVAL);
    }
    let (mut position, mut sent) = (offset, 0i64);
    let wanted = if *len == 0 { i64::MAX } else { *len };
    let mut result = 0;
    while sent < wanted {
        let n = libc::sendfile(socket, fd, &mut position, (wanted - sent).min(1 << 30) as usize);
        match n {
            0 => break,
            n if n < 0 => {
                result = -1;
                break;
            }
            n => sent += n as i64,
        }
    }
    *len = sent;
    result
}

// Extended attributes: names pass through, macOS adds a position argument.

unsafe fn put_statvfs(out: *mut u8, s: &libc::statvfs) {
    // The block counts have 32 bits here. Larger file systems report the
    // largest number.
    let count = |n: u64| n.min(u32::MAX as u64) as u32;
    put(out, 0, s.f_bsize);
    put(out, 8, s.f_frsize);
    for (i, n) in [s.f_blocks, s.f_bfree, s.f_bavail, s.f_files, s.f_ffree, s.f_favail].into_iter().enumerate() {
        put(out, 16 + i * 4, count(n));
    }
    put(out, 40, s.f_fsid);
    put(out, 48, s.f_flag & 3);
    put(out, 56, s.f_namemax);
}
pub unsafe extern "C" fn statvfs(path: *const c_char, out: *mut u8) -> c_int {
    let mut s = std::mem::zeroed();
    let r = libc::statvfs(path, &mut s);
    if r == 0 {
        put_statvfs(out, &s);
    }
    r
}
pub unsafe extern "C" fn fstatvfs(fd: c_int, out: *mut u8) -> c_int {
    let mut s = std::mem::zeroed();
    let r = libc::fstatvfs(fd, &mut s);
    if r == 0 {
        put_statvfs(out, &s);
    }
    r
}

const COPY_STAT: u32 = 2;
const COPY_DATA: u32 = 8;

/// What a program can ask about a copy.
#[repr(C)]
pub struct CopyState {
    copied: i64,
}

/// Copies contents, and mode and times if asked to. Access lists and extended
/// attributes stay behind.
pub unsafe extern "C" fn fcopyfile(from: c_int, to: c_int, state: *mut CopyState, flags: u32) -> c_int {
    if let Some(state) = state.as_mut() {
        state.copied = 0;
    }
    if flags & COPY_DATA != 0 {
        let mut buffer = vec![0u8; 128 * 1024];
        loop {
            let n = libc::read(from, buffer.as_mut_ptr().cast(), buffer.len());
            if n == 0 {
                break;
            }
            if n < 0 {
                if *libc::__errno_location() == libc::EINTR {
                    continue;
                }
                return -1;
            }
            let mut left = &buffer[..n as usize];
            while !left.is_empty() {
                let n = libc::write(to, left.as_ptr().cast(), left.len());
                if n < 0 && *libc::__errno_location() != libc::EINTR {
                    return -1;
                }
                left = &left[n.max(0) as usize..];
            }
            if let Some(state) = state.as_mut() {
                state.copied += n as i64;
            }
        }
    }
    if flags & COPY_STAT != 0 {
        let mut s: libc::stat = std::mem::zeroed();
        if libc::fstat(from, &mut s) != 0 || libc::fchmod(to, s.st_mode & 0o7777) != 0 {
            return -1;
        }
        let time = |tv_sec, tv_nsec| libc::timespec { tv_sec, tv_nsec };
        libc::futimens(to, [time(s.st_atime, s.st_atime_nsec), time(s.st_mtime, s.st_mtime_nsec)].as_ptr());
    }
    0
}
pub unsafe extern "C" fn copyfile_state_alloc() -> *mut CopyState {
    libc::calloc(1, std::mem::size_of::<CopyState>()).cast()
}
pub unsafe extern "C" fn copyfile_state_free(state: *mut CopyState) -> c_int {
    libc::free(state.cast());
    0
}
pub unsafe extern "C" fn copyfile_state_get(state: *mut CopyState, what: u32, value: *mut c_void) -> c_int {
    const COPIED: u32 = 8;
    const WAS_CLONED: u32 = 10;
    if state.is_null() || value.is_null() {
        return super::errno::fail(libc::EINVAL);
    }
    match what {
        COPIED => *value.cast() = (*state).copied,
        // Files cannot share their contents, so each copy is one of its own.
        WAS_CLONED => *value.cast() = false,
        _ => return super::errno::fail(libc::EINVAL),
    }
    0
}
/// Rights of a symbolic link have no meaning here.
pub unsafe extern "C" fn lchmod(path: *const c_char, mode: u16) -> c_int {
    let mut s: libc::stat = std::mem::zeroed();
    if libc::lstat(path, &mut s) != 0 {
        return -1;
    }
    if s.st_mode & libc::S_IFMT == libc::S_IFLNK { 0 } else { libc::chmod(path, mode as u32) }
}
/// anyOS shows all volumes in one tree.
pub unsafe extern "C" fn getmntinfo(out: *mut *mut u8, _flags: c_int) -> c_int {
    static VOLUME: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let volume = *VOLUME.get_or_init(|| {
        let p = libc::calloc(1, 2168) as *mut u8;
        if !p.is_null() && statfs(c"/".as_ptr(), p) != 0 {
            libc::free(p as *mut c_void);
            return 0;
        }
        p as usize
    });
    *out = volume as *mut u8;
    (volume != 0) as c_int
}
