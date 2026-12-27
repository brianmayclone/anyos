use super::*;

pub(super) fn write_linux_uts_field(base: u64, index: u64, value: &[u8]) {
    let len = value.len().min(64);
    unsafe {
        core::ptr::copy_nonoverlapping(value.as_ptr(), (base + index * 65) as *mut u8, len);
    }
}

pub(super) fn compat32() -> bool {
    crate::task::scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::LinuxI386
}

pub(super) fn stat_size() -> u64 {
    #[cfg(target_arch = "aarch64")]
    return layout::stat::SIZE as u64;
    #[cfg(not(target_arch = "aarch64"))]
    if compat32() { 96 } else { 144 }
}

/// The records of i386 and ARM64 have the count of names as 32 bits at 20 and
/// the device number at 32, that of x86-64 has 64 bits at 16 and it at 40.
#[inline(always)]
pub(super) fn short_stat() -> bool {
    cfg!(target_arch = "aarch64") || compat32()
}

pub(super) fn write_linux_stat(
    stat_ptr: u64,
    dev: u64,
    ino: u64,
    anyos_type: u32,
    size: u64,
    uid: u32,
    gid: u32,
    mode: u32,
    times: impl Into<crate::fs::timestamps::FileTimes>,
) {
    let (uid, gid) = (namespace::shown_owner(uid, true), namespace::shown_owner(gid, false));
    let crate::fs::timestamps::FileTimes { atime, mtime, mtime_nsec } = times.into();
    let file_type_bits = match anyos_type {
        1 => 0o040000,
        2 => 0o020000,
        3 => 0o120000,
        4 => 0o010000,
        5 => 0o140000,
        6 => 0o060000, // block device
        _ => 0o100000,
    };
    let full_mode = file_type_bits | (mode & 0o7777);
    unsafe {
        // i386 stat64 uses 4-byte alignment and keeps a legacy low inode
        // before st_mode in addition to the complete 64-bit inode at the end.
        if compat32() {
            core::ptr::write_bytes(stat_ptr as *mut u8, 0, 96);
            write_u64(stat_ptr, 0, dev);
            write_u32(stat_ptr, 12, ino.max(1) as u32);
            write_u32(stat_ptr, 16, full_mode);
            write_u32(stat_ptr, 20, 1);
            write_u32(stat_ptr, 24, uid);
            write_u32(stat_ptr, 28, gid);
            write_u64(stat_ptr, 44, size);
            write_u32(stat_ptr, 52, 4096);
            write_u64(stat_ptr, 56, size.div_ceil(512));
            write_u32(stat_ptr, 64, atime);
            write_u32(stat_ptr, 72, mtime);
            write_u32(stat_ptr, 76, mtime_nsec);
            write_u32(stat_ptr, 80, mtime);
            write_u64(stat_ptr, 88, ino.max(1));
            return;
        }
        #[cfg(target_arch = "aarch64")]
        let (program, mut record) = (stat_ptr, [0u8; layout::stat::X86_64_SIZE]);
        #[cfg(target_arch = "aarch64")]
        let stat_ptr = record.as_mut_ptr() as u64;
        #[cfg(not(target_arch = "aarch64"))]
        core::ptr::write_bytes(stat_ptr as *mut u8, 0, 144);
        write_u64(stat_ptr, 0, dev);
        write_u64(stat_ptr, 8, ino.max(1));
        write_u64(stat_ptr, 16, 1);
        write_u32(stat_ptr, 24, full_mode);
        write_u32(stat_ptr, 28, uid);
        write_u32(stat_ptr, 32, gid);
        write_u64(stat_ptr, 40, 0);
        write_u64(stat_ptr, 48, size);
        write_u64(stat_ptr, 56, 4096);
        write_u64(stat_ptr, 64, (size + 511) / 512);
        write_u64(stat_ptr, 72, atime as u64);
        write_u64(stat_ptr, 88, mtime as u64);
        write_u64(stat_ptr, 96, mtime_nsec as u64);
        write_u64(stat_ptr, 104, mtime as u64);
        #[cfg(target_arch = "aarch64")]
        if let Some(stat) = layout::stat::Stat::from_x86_64(&record) {
            let bytes = stat.to_bytes();
            core::ptr::copy_nonoverlapping(bytes.as_ptr(), program as *mut u8, bytes.len());
        }
    }
}

/// Replace the default count of one name in a finished stat or statx buffer.
pub(super) fn write_link_count(ptr: u64, names: u32, statx: bool) {
    // SAFETY: the caller has just written the complete buffer.
    unsafe {
        match (statx, short_stat()) {
            (true, _) => write_u32(ptr, 16, names),
            (false, true) => write_u32(ptr, 20, names),
            (false, false) => write_u64(ptr, 16, names as u64),
        }
    }
}

pub(super) fn write_linux_statx(
    statx_ptr: u64,
    dev: u64,
    ino: u64,
    anyos_type: u32,
    size: u64,
    uid: u32,
    gid: u32,
    mode: u32,
    times: impl Into<crate::fs::timestamps::FileTimes>,
) {
    let (uid, gid) = (namespace::shown_owner(uid, true), namespace::shown_owner(gid, false));
    let crate::fs::timestamps::FileTimes { atime, mtime, mtime_nsec } = times.into();
    const STATX_TYPE: u32 = 0x0001;
    const STATX_MODE: u32 = 0x0002;
    const STATX_NLINK: u32 = 0x0004;
    const STATX_UID: u32 = 0x0008;
    const STATX_GID: u32 = 0x0010;
    const STATX_ATIME: u32 = 0x0020;
    const STATX_MTIME: u32 = 0x0040;
    const STATX_CTIME: u32 = 0x0080;
    const STATX_INO: u32 = 0x0100;
    const STATX_SIZE: u32 = 0x0200;
    const STATX_BLOCKS: u32 = 0x0400;
    const STATX_BASIC_STATS: u32 = STATX_TYPE
        | STATX_MODE
        | STATX_NLINK
        | STATX_UID
        | STATX_GID
        | STATX_ATIME
        | STATX_MTIME
        | STATX_CTIME
        | STATX_INO
        | STATX_SIZE
        | STATX_BLOCKS;

    let file_type_bits = match anyos_type {
        1 => 0o040000,
        2 => 0o020000,
        3 => 0o120000,
        4 => 0o010000,
        5 => 0o140000,
        6 => 0o060000, // block device
        _ => 0o100000,
    };
    let full_mode = file_type_bits | (mode & 0o7777);
    let blocks = (size + 511) / 512;

    unsafe {
        core::ptr::write_bytes(statx_ptr as *mut u8, 0, 256);
        write_u32(statx_ptr, 0, STATX_BASIC_STATS);
        write_u32(statx_ptr, 4, 4096);
        write_u64(statx_ptr, 8, 0);
        write_u32(statx_ptr, 16, 1);
        write_u32(statx_ptr, 20, uid);
        write_u32(statx_ptr, 24, gid);
        write_u16(statx_ptr, 28, full_mode as u16);
        write_u64(statx_ptr, 32, ino.max(1));
        write_u64(statx_ptr, 40, size);
        write_u64(statx_ptr, 48, blocks);
        write_u64(statx_ptr, 56, 0);
        write_linux_statx_timestamp(statx_ptr + 64, atime);
        write_linux_statx_timestamp(statx_ptr + 96, mtime);
        write_linux_statx_timestamp(statx_ptr + 112, mtime);
        write_u32(statx_ptr, 120, mtime_nsec);
        write_u32(statx_ptr, 136, (dev >> 32) as u32);
        write_u32(statx_ptr, 140, dev as u32);
    }
}

unsafe fn write_linux_statx_timestamp(ptr: u64, sec: u32) {
    write_u64(ptr, 0, sec as u64);
    write_u32(ptr, 8, 0);
    write_u32(ptr, 12, 0);
}

pub(super) fn anyos_file_type(file_type: crate::fs::file::FileType) -> u32 {
    match file_type {
        crate::fs::file::FileType::Regular => 0,
        crate::fs::file::FileType::Directory => 1,
        crate::fs::file::FileType::Device => 2,
    }
}

pub(super) unsafe fn write_u32(base: u64, offset: u64, value: u32) {
    ((base + offset) as *mut u32).write_unaligned(value);
}

pub(super) unsafe fn write_u16(base: u64, offset: u64, value: u16) {
    ((base + offset) as *mut u16).write_unaligned(value);
}

pub(super) unsafe fn write_u64(base: u64, offset: u64, value: u64) {
    ((base + offset) as *mut u64).write_unaligned(value);
}

pub(super) unsafe fn read_u64(base: u64, offset: u64) -> u64 {
    ((base + offset) as *const u64).read_unaligned()
}

pub(super) fn linux_dir_type(entry: &crate::fs::file::DirEntry) -> u8 {
    // The VFS stores symlinks separately from FileType. Reporting DT_REG
    // makes glibc ldconfig scan a link and its target as separate libraries.
    if entry.is_symlink {
        return 10; // DT_LNK
    }
    match entry.file_type {
        crate::fs::file::FileType::Regular => 8,   // DT_REG
        crate::fs::file::FileType::Directory => 4, // DT_DIR
        crate::fs::file::FileType::Device => 2,    // DT_CHR
    }
}

pub(super) fn align_up(value: usize, alignment: usize) -> usize {
    (value + alignment - 1) & !(alignment - 1)
}

pub(super) fn map_open_flags(flags: u64) -> u32 {
    let mut out = 0u32;
    let accmode = flags & 0x3;
    if accmode == 1 || accmode == 2 {
        out |= 1;
    }
    if (flags & 0x40) != 0 {
        out |= 4;
    }
    if (flags & 0x200) != 0 {
        out |= 8;
    }
    if (flags & 0x400) != 0 {
        out |= 2;
    }
    if (flags & 0x80000) != 0 {
        out |= 0x10;
    }
    // O_SYNC (0o4010000) / O_DSYNC (0o10000) -> anyOS sync flag (0x20), so
    // Linux programs that ask for synchronous writes actually get them.
    if (flags & 0o4010000) != 0 || (flags & 0o10000) != 0 {
        out |= 0x20;
    }
    out
}

pub(super) fn anyos_u32_ret(ret: u32) -> u64 {
    if (ret as i32) < 0 {
        (ret as i32 as i64) as u64
    } else {
        ret as u64
    }
}

pub(super) fn linux_err(errno: i32) -> u64 {
    (-(errno as i64)) as u64
}
