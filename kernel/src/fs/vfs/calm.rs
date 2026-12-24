//! A moment in which no thread changes a file system.
//!
//! A native thread ends where it stands. If it is inside a system call and
//! holds the lock of the system disk, that lock stays taken, and every later
//! access to a file waits forever. Whoever ends threads therefore takes these
//! locks first.

use super::{cache, file_pages, mapped, ExFatFsDriver, SlotWriter, VfsState, SLOT_WRITERS, VFS};
use crate::fs::blockcache::{self, WritebackGuard};
use crate::fs::exfat::ExFatFs;
use crate::sync::mutex::MutexGuard;
use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;

/// Longest wait. A disk that no longer answers must not keep programs alive.
const LIMIT_MS: u64 = 3000;
/// Longest wait for one lock while others are held. Then all start again, in
/// case somebody takes them in another order.
const STEP_MS: u64 = 300;

/// The locks between a system call and a disk, released on drop
pub(crate) struct Calm {
    _disk: crate::drivers::storage::DiskQuiet,
    _writeback: Vec<WritebackGuard>,
    // Released before the drivers that they point into.
    _volumes: Vec<MutexGuard<'static, ExFatFs>>,
    _drivers: Vec<Arc<ExFatFsDriver>>,
    _lists: [Box<dyn Drop>; 3],
    _vfs: MutexGuard<'static, Option<VfsState>>,
    _open_files: Vec<SlotWriter>,
}

/// Wait until no thread is inside a file system. `None` if the caller itself
/// is, or if that takes too long.
///
/// Take it before the scheduler lock. Nothing may access a file while it is
/// held.
pub(crate) fn calm() -> Option<Calm> {
    if VFS.is_owned_by_thread(crate::task::scheduler::current_tid()) {
        return None;
    }
    let start = crate::arch::hal::timer_current_ticks();
    while !passed(start, LIMIT_MS) {
        if let Some(calm) = in_order() {
            return Some(calm);
        }
    }
    crate::serial_println!("vfs: a file access does not end");
    None
}

fn passed(start: u32, ms: u64) -> bool {
    let limit = (ms * crate::arch::hal::timer_frequency_hz() / 1000) as u32;
    crate::arch::hal::timer_current_ticks().wrapping_sub(start) > limit
}

fn step<T>(mut take: impl FnMut() -> Option<T>) -> Option<T> {
    let start = crate::arch::hal::timer_current_ticks();
    let mut attempts = 0;
    loop {
        if let Some(lock) = take() {
            return Some(lock);
        }
        if passed(start, STEP_MS) {
            return None;
        }
        crate::task::scheduler::contention_backoff(&mut attempts);
    }
}

/// The order in which a system call takes them
fn in_order() -> Option<Calm> {
    let mut open_files = Vec::with_capacity(SLOT_WRITERS.len());
    for gate in &SLOT_WRITERS {
        open_files.push(step(|| gate.try_lock())?);
    }
    let vfs = step(|| VFS.try_lock())?;
    let lists: [Box<dyn Drop>; 3] = [
        Box::new(step(mapped::try_files)?),
        Box::new(step(file_pages::try_files)?),
        Box::new(step(cache::try_directories)?),
    ];
    let drivers: Vec<Arc<ExFatFsDriver>> = vfs.as_ref().map_or(Vec::new(), |state| {
        state.exfat_fs.iter().chain(state.mounted_exfat.iter().map(|(_, driver)| driver)).cloned().collect()
    });
    let mut volumes = Vec::with_capacity(drivers.len());
    for driver in &drivers {
        // SAFETY: the driver lives in its Arc, which `Calm` drops after the guard.
        let driver: &'static ExFatFsDriver = unsafe { &*Arc::as_ptr(driver) };
        volumes.push(step(|| driver.try_lock_inner())?);
    }
    let mut writeback = Vec::with_capacity(blockcache::MAX_DISKS);
    for disk in 0..blockcache::MAX_DISKS {
        writeback.push(step(|| blockcache::try_enter_writeback(disk))?);
    }
    let disk = step(crate::drivers::storage::try_quiet)?;
    Some(Calm {
        _disk: disk,
        _writeback: writeback,
        _volumes: volumes,
        _drivers: drivers,
        _lists: lists,
        _vfs: vfs,
        _open_files: open_files,
    })
}
