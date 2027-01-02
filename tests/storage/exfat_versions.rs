//! The exFAT of the kernel on a disk in memory: file versions, across losses
//! of power at every kind of write. No virtual machine is needed.
//!
//! rustc --edition=2021 -O --test tests/storage/exfat_versions.rs -o /tmp/exfat_versions && /tmp/exfat_versions
//!
//! `FROM` and `SEEDS` choose the runs with losses of power, so that several
//! processes can share a long test.
//!
//! With `--cfg 'feature="kunit"'` the tests that the kernel has for losses of
//! power run here, too: `/tmp/exfat_versions kernel_tests`.
//!
//! Only what lies around the file system is replaced here. The tests are in
//! `kernel/src/fs/exfat/versions/test.rs`, next to what they look into.
#![allow(dead_code, unused_imports, unused_variables, unused_macros, unused_mut)]
extern crate alloc;

#[macro_export]
macro_rules! serial_println { ($($t:tt)*) => { if std::env::var_os("EXFAT_LOG").is_some() { eprintln!($($t)*) } } }
#[macro_export]
macro_rules! serial_verbose_println { ($($t:tt)*) => {{}} }
#[macro_export]
macro_rules! debug_println { ($($t:tt)*) => {{}} }

#[path = "exfat_host/disk.rs"]
pub mod host_disk;
#[path = "../../libs/stdlib/src/posix.rs"]
mod posix;

#[path = "../../kernel/src/fs"]
pub mod fs {
    pub mod exfat;
    pub mod path;
    pub mod timestamps;

    pub mod file {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum FileType { Regular, Directory, Device }
        #[derive(Debug, Clone)]
        pub struct DirEntry {
            pub dos_attrs: u8,
            pub atime: u32,
            pub mtime: u32,
            pub mtime_nsec: u32,
            pub name: String,
            pub file_type: FileType,
            pub size: u64,
            pub is_symlink: bool,
            pub uid: u16,
            pub gid: u16,
            pub mode: u16,
        }
    }

    pub mod permissions {
        pub(crate) use crate::posix;
        pub const PERM_CREATE: u16 = 8;
        pub const DEFAULT_MODE: u16 = 0xFFF;
        pub fn needed_to_delete(_: u16) -> u16 { 4 }
        pub(crate) fn may_override(_: u16, _: u64) -> bool { true }
    }

    pub mod fat {
        mod datetime;
        pub use datetime::{dos_datetime_to_unix, unix_to_dos_datetime};
    }

    pub mod blockcache {
        pub mod order;
        pub const MAX_DISKS: usize = 32;
        pub fn is_ready() -> bool { true }
        pub fn is_late(disk: u8, when: order::When) -> bool { order::is_late(disk, when) }
        pub fn begin(disk: u8) -> u64 { order::begin(disk) }
        pub fn written(disk: u8, number: u64) { order::written(disk, number) }
        pub fn init() {}
        pub fn write_range_allows(_: u8, _: u32, _: u32) -> bool { true }
        pub fn invalidate_disk(disk: u8) { crate::host_disk::invalidate(disk) }
        pub fn writeback_flush(disk: u8) -> u32 { crate::host_disk::pass(disk); 0 }
        pub fn invalidate(_: u8, _: u32, _: u32) {}
        pub fn writeback_flush_checked(disk: u8) -> (u32, bool) { (0, crate::host_disk::pass(disk)) }
        pub mod large_reads {
            pub(crate) fn read<E>(_: u8, _: u32, out: &mut [u8], load: impl FnOnce(&mut [u8]) -> Result<usize, E>) -> Result<usize, E> { load(out) }
        }
    }

    pub mod vfs {
        pub mod versions {
            #[path = "scope.rs"]
            pub(crate) mod scope;
            pub(crate) use scope::wanted;
        }
        mod types;
        pub use types::*;
        use crate::fs::{file::FileType, timestamps::FileTimes};

        pub(crate) struct ResolvedEntry {
            pub(crate) dos_attrs: u8,
            pub(crate) inode: u32,
            pub(crate) file_type: FileType,
            pub(crate) size: u64,
            pub(crate) is_symlink: bool,
            pub(crate) uid: u16,
            pub(crate) gid: u16,
            pub(crate) mode: u16,
            pub(crate) maintained: bool,
            pub(crate) times: FileTimes,
        }
        impl ResolvedEntry {
            pub(crate) fn accepts_change(&self, _: u16) -> bool { true }
            pub(crate) fn entered(self, _: &str) -> Result<Self, FsError> { Ok(self) }
            pub(crate) fn mode_of_new(&self, mode: Option<u16>) -> u16 { mode.unwrap_or(self.mode) }
            pub(crate) fn owner_of_new(&self, _: bool) -> (u16, u16) { (0, 0) }
        }
        pub(crate) fn maintains(_: &str) -> bool { false }
        pub mod extent_test { pub(crate) fn half_done() {} }
        pub mod enter {
            pub(crate) fn enter(_: u16, _: u16, _: u16, _: &str) -> Result<(), super::FsError> { Ok(()) }
        }
        pub mod windows_shared {
            /// As in the kernel, for the owners in its test
            pub(crate) fn closed(owner: u16, uid: u16, mode: u16) -> Option<crate::fs::exfat::adopt::Rights> {
                let real = if uid == 0 { 900 } else { uid };
                (real == owner && mode == 0xFFF).then_some(((owner == 900).then_some((900, 900)), 0xF11))
            }
        }
        pub mod path {
            use crate::fs::{exfat::ExFatFs, vfs::{FsError, ResolvedEntry}};
            pub(crate) fn split_parent_name(path: &str) -> Result<(&str, &str), FsError> {
                let (parent, name) = path.trim_end_matches('/').rsplit_once('/').ok_or(FsError::InvalidPath)?;
                Ok((if parent.is_empty() { "/" } else { parent }, name))
            }
            pub(crate) fn resolve_exfat_path(fs: &ExFatFs, path: &str, _: bool) -> Result<ResolvedEntry, FsError> {
                fs.lookup_with_metadata(path)
            }
        }
    }
}

pub mod drivers {
    pub mod rtc {
        pub struct Time { pub year: u16, pub month: u8, pub day: u8, pub hours: u8, pub minutes: u8, pub seconds: u8 }
        pub fn recent_time() -> Time { Time { year: 2027, month: 1, day: 1, hours: 0, minutes: 0, seconds: 0 } }
    }
    pub mod storage {
        use crate::{fs::blockcache::order::When, host_disk};
        pub fn read_sectors_on_disk(d: u8, lba: u32, n: u32, out: &mut [u8]) -> bool { host_disk::read(d, lba, n, out) }
        pub fn read_swap_sectors(d: u8, lba: u32, n: u32, out: &mut [u8]) -> bool { host_disk::read(d, lba, n, out) }
        pub fn read_only(_: u8) -> bool { false }
        pub fn prefetch_sectors_on_disk(_: u8, _: u32, _: u32) {}
        pub fn write_sectors_on_disk(d: u8, lba: u32, n: u32, data: &[u8]) -> bool { host_disk::write(d, lba, n, data, When::First) }
        pub fn write_sectors_direct_on_disk(d: u8, lba: u32, n: u32, data: &[u8]) -> bool { host_disk::write_direct(d, lba, n, data) }
        pub fn write_entries_on_disk(d: u8, lba: u32, n: u32, data: &[u8], when: When) -> bool { host_disk::write(d, lba, n, data, when) }
        pub fn flush_disk_checked(d: u8) -> bool { host_disk::flush(d) }
        pub fn try_cached_bytes(_: u8, _: u32, _: usize, _: &mut [u8]) -> bool { false }
        pub fn try_resident_bytes(_: u8, _: u32, _: usize, _: usize, _: impl FnOnce(&[u8]) -> bool) -> bool { false }
        pub fn register_device_io(d: u8, read: host_disk::Read, write: host_disk::Write) { host_disk::register(d, read, write) }
        pub fn unregister_device_io(d: u8) { host_disk::detach(d); }
        pub mod live {
            pub fn owns(_: u8) -> bool { false }
            pub fn stats(_: u8, total: u64, free: u64) -> (u64, u64) { (total, free) }
            pub fn cluster_limit(_: u8) -> Option<u32> { None }
            pub fn is_exhausted(_: u8) -> bool { false }
            pub fn discard(_: u8, _: u32, _: u32) {}
        }
        pub mod blockdev { pub fn mark_removable(_: u8) {} }
        pub mod network_block { pub fn owns(_: u8) -> bool { false } }
    }
}

pub mod sync {
    pub mod spinlock {
        pub struct Spinlock<T>(std::sync::Mutex<T>);
        impl<T> Spinlock<T> {
            pub const fn new(value: T) -> Self { Self(std::sync::Mutex::new(value)) }
            pub fn lock(&self) -> std::sync::MutexGuard<'_, T> { self.0.lock().unwrap_or_else(|e| e.into_inner()) }
        }
    }
    pub mod mutex {
        pub type MutexGuard<'a, T> = std::sync::MutexGuard<'a, T>;
        pub struct Mutex<T>(std::sync::Mutex<T>);
        impl<T> Mutex<T> {
            pub const fn new(value: T) -> Self { Self(std::sync::Mutex::new(value)) }
            pub fn lock(&self) -> MutexGuard<'_, T> { self.0.lock().unwrap() }
            pub fn try_lock(&self) -> Option<MutexGuard<'_, T>> { self.0.try_lock().ok() }
            pub fn owner(&self) -> Option<u32> { None }
        }
    }
}

pub mod random {
    pub fn next_u64() -> u64 {
        use std::hash::{BuildHasher, Hasher};
        std::collections::hash_map::RandomState::new().build_hasher().finish()
    }
}

/// Every test has its own clock.
pub mod time {
    thread_local! { pub static NOW: std::cell::Cell<u64> = const { std::cell::Cell::new(1_800_000_000) }; }
    pub fn wall_clock_unix_ns() -> u64 { NOW.get() * 1_000_000_000 }
}

pub mod task {
    pub mod scheduler { pub fn schedule() {}
        pub fn current_thread_uid() -> u16 { 0 }
        pub fn current_thread_gid() -> u16 { 0 }
        pub fn current_tid() -> u32 { 1 }
    }
    pub mod linux_identity { pub const CAP_FOWNER: u64 = 3; }
}

pub mod syscall {
    pub mod windows { pub mod hives { pub(crate) fn hidden_on(_: &crate::fs::exfat::ExFatFs, _: &str) -> bool { false } } }
}

#[cfg(feature = "kunit")]
pub mod kunit {
    #[derive(Default)]
    pub struct TestContext { failed: Vec<String> }
    impl TestContext {
        pub fn expect_true(&mut self, ok: bool, what: &str) { if !ok { self.failed.push(what.into()); } }
        pub fn expect_false(&mut self, ok: bool, what: &str) { self.expect_true(!ok, what) }
        pub fn expect_eq<T: PartialEq + std::fmt::Debug>(&mut self, a: T, b: T, what: &str) {
            if a != b { self.failed.push(format!("{what}: {a:?} and {b:?}")); }
        }
        pub fn finish(self) { assert!(self.failed.is_empty(), "{:#?}", self.failed); }
    }
}

/// All of them use one disk.
#[cfg(all(test, feature = "kunit"))]
mod kernel_tests {
    use crate::{fs::exfat::*, kunit::TestContext};
    static DISK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn run(test: fn(&mut TestContext)) {
        let _one = DISK.lock().unwrap_or_else(|e| e.into_inner());
        let mut ctx = TestContext::default();
        test(&mut ctx);
        ctx.finish();
    }

    #[test] fn links() { run(links_test::test) }
    #[test] fn links_change_case() { run(links_test::test_change_case) }
    #[test] fn order() { run(order_test::test) }
    #[test] fn rename() { run(rename_test::test) }
    #[test] fn give() { run(give_test::test) }
    #[test] fn adopt() { run(adopt_test::test) }
    #[test] fn dir_size() { run(dir_size_test::test) }
}
