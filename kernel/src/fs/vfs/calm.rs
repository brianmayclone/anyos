//! A moment in which no thread changes a file system.
//!
//! A native thread ends where it stands. If it is inside a system call and
//! holds the lock of the system disk, that lock stays taken, and every later
//! access to a file waits forever. Whoever ends threads therefore takes these
//! locks first.

use super::{cache, extent, fat_drive, file_pages, mapped, ExFatFsDriver, SlotGate, SlotWriter, VfsState, NAME_GATES, SLOT_WRITERS, VFS};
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
    // Again before the drives that they point into.
    _sticks: Vec<fat_drive::Guard>,
    _drives: Vec<fat_drive::Drive>,
    _lists: [Box<dyn Drop>; 3],
    _vfs: MutexGuard<'static, Option<VfsState>>,
    _gates: Vec<SlotWriter>,
}

/// Wait until no thread is inside a file system. `None` if the caller itself
/// is, or if that takes too long.
///
/// Take it before the scheduler lock. Nothing may access a file while it is
/// held. Keep it until the ended threads have left their processors: they
/// often wait for one of these locks, and would still get it.
pub(crate) fn calm() -> Option<Calm> {
    if VFS.is_owned_by_thread(crate::task::scheduler::current_tid()) {
        return None;
    }
    let start = crate::arch::hal::timer_current_ticks();
    loop {
        let stuck = match in_order() {
            Ok(calm) => return Some(calm),
            Err(stuck) => stuck,
        };
        if passed(start, LIMIT_MS) {
            crate::serial_println!("vfs: a file access does not end: {}, held by {:?}, T{} waits",
                stuck.0, stuck.1.map(|tid| (tid, crate::task::scheduler::thread_exists(tid))),
                crate::task::scheduler::current_tid());
            return None;
        }
    }
}

fn passed(start: u32, ms: u64) -> bool {
    let limit = (ms * crate::arch::hal::timer_frequency_hz() / 1000) as u32;
    crate::arch::hal::timer_current_ticks().wrapping_sub(start) > limit
}

/// Name of a lock and the thread that holds it, if that is known
type Stuck = (&'static str, Option<u32>);

fn gate(name: &'static str, gate: &'static SlotGate) -> Result<SlotWriter, Stuck> {
    step(|| gate.try_lock())
        .or_else(|| gate.inherit())
        .ok_or_else(|| (name, gate.owner.load(core::sync::atomic::Ordering::Relaxed).checked_sub(1)))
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
fn in_order() -> Result<Calm, Stuck> {
    let mut gates = Vec::with_capacity(NAME_GATES.len() + SLOT_WRITERS.len() + extent::GATES.len());
    for name in &NAME_GATES {
        gates.push(gate("name", name)?);
    }
    for slot in &SLOT_WRITERS {
        gates.push(gate("open file", slot)?);
    }
    for file in &extent::GATES {
        gates.push(gate("file", file)?);
    }
    let vfs = step(|| VFS.try_lock()).ok_or_else(|| ("VFS", VFS.owner()))?;
    let lists: [Box<dyn Drop>; 3] = [
        Box::new(step(mapped::try_files).ok_or(("mapped files", None))?),
        Box::new(step(file_pages::try_files).ok_or(("file pages", None))?),
        Box::new(step(cache::try_directories).ok_or(("directory cache", None))?),
    ];
    let drivers: Vec<Arc<ExFatFsDriver>> = vfs.as_ref().map_or(Vec::new(), |state| {
        state.exfat_fs.iter().chain(state.mounted_exfat.iter().map(|(_, driver)| driver)).cloned().collect()
    });
    let mut volumes = Vec::with_capacity(drivers.len());
    for driver in &drivers {
        // SAFETY: the driver lives in its Arc, which `Calm` drops after the guard.
        let driver: &'static ExFatFsDriver = unsafe { &*Arc::as_ptr(driver) };
        volumes.push(step(|| driver.try_lock_inner()).ok_or_else(|| ("volume", driver.inner_owner()))?);
    }
    let drives: Vec<fat_drive::Drive> = vfs.as_ref().map_or(Vec::new(), |state| {
        state.fat_drives.iter().map(|(_, drive)| drive.clone()).collect()
    });
    let mut sticks = Vec::with_capacity(drives.len());
    for drive in &drives {
        // SAFETY: as above, the drive outlives its guard.
        let drive = unsafe { fat_drive::outlived(drive) };
        sticks.push(step(|| drive.try_lock()).ok_or_else(|| ("USB stick", drive.owner()))?);
    }
    let mut writeback = Vec::with_capacity(blockcache::MAX_DISKS);
    for disk in 0..blockcache::MAX_DISKS {
        writeback.push(step(|| blockcache::try_enter_writeback(disk)).ok_or(("writeback", None))?);
    }
    let disk = step(crate::drivers::storage::try_quiet)
        .ok_or_else(|| ("disk", Some(crate::drivers::storage::io_lock_owner())))?;
    Ok(Calm {
        _disk: disk,
        _writeback: writeback,
        _volumes: volumes,
        _drivers: drivers,
        _sticks: sticks,
        _drives: drives,
        _lists: lists,
        _vfs: vfs,
        _gates: gates,
    })
}
