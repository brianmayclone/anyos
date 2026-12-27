//! A moment in which no thread changes a file system or draws.
//!
//! A native thread ends where it stands. If it is inside a system call and
//! holds the lock of the system disk, that lock stays taken, and every later
//! access to a file waits forever. The same goes for the graphics card: a
//! window that ends while it draws would stop the desktop. Whoever ends
//! threads therefore takes these locks first.

use super::{cache, extent, fat_drive, file_pages, mapped, smb, ExFatFsDriver, SlotGate, SlotWriter, VfsState, NAME_GATES, SLOT_WRITERS, VFS};
use crate::fs::blockcache::{self, WritebackGuard};
use crate::fs::exfat::ExFatFs;
use crate::sync::mutex::MutexGuard;
use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;

/// Longest wait without a new request to a disk. A disk that no longer
/// answers must not keep programs alive, but a busy one can take many seconds
/// to empty its cache. Whoever gives up too early leaves a lock behind.
const SILENCE_MS: u64 = 30_000;
/// Longest wait in total
const LIMIT_MS: u64 = 120_000;
/// Longest wait for one lock while others are held. Then all start again, in
/// case somebody takes them in another order. Each round waits twice as long,
/// or a disk that needs more time would never let anybody pass.
const STEP_MS: u64 = 300;
const LONGEST_STEP_MS: u64 = 5000;

/// The locks between a system call and a disk or the graphics card, released
/// on drop
pub(crate) struct Calm {
    _graphics: Option<MutexGuard<'static, crate::drivers::gpu::adapters::Devices>>,
    _disk: crate::drivers::storage::DiskQuiet,
    _writeback: Vec<WritebackGuard>,
    // Released before the drivers that they point into.
    _volumes: Vec<MutexGuard<'static, ExFatFs>>,
    _drivers: Vec<Arc<ExFatFsDriver>>,
    // Again before the drives that they point into.
    _sticks: Vec<fat_drive::Guard>,
    _drives: Vec<fat_drive::Drive>,
    _shares: Vec<smb::Still>,
    _lists: [Box<dyn Drop>; 3],
    _vfs: MutexGuard<'static, Option<VfsState>>,
    _gates: Vec<SlotWriter>,
    /// A change of a key can make its file longer, so this comes first.
    #[cfg(target_arch = "x86_64")]
    _registry: crate::syscall::windows::hives::Still,
}

/// Wait until no thread is inside a file system or draws. `None` if the caller
/// itself is inside a file system, or if that takes too long.
///
/// Take it before the scheduler lock. Nothing may access a file or draw while
/// it is held. Keep it until the ended threads have left their processors: they
/// often wait for one of these locks, and would still get it.
pub(crate) fn calm() -> Option<Calm> {
    if VFS.is_owned_by_thread(crate::task::scheduler::current_tid()) {
        return None;
    }
    let start = crate::arch::hal::timer_current_ticks();
    let mut requests = crate::drivers::storage::requests();
    let mut moved = start;
    let mut step_ms = STEP_MS;
    // A card that no longer answers must not take the care for files away.
    let mut graphics = !crate::drivers::gpu::is_gpu_locked_by(crate::task::scheduler::current_tid());
    loop {
        let stuck = match in_order(step_ms, graphics) {
            Ok(calm) => return Some(calm),
            Err(stuck) => stuck,
        };
        step_ms = (step_ms * 2).min(LONGEST_STEP_MS);
        let now = crate::drivers::storage::requests();
        if now != requests {
            requests = now;
            moved = crate::arch::hal::timer_current_ticks();
        }
        if passed(moved, SILENCE_MS) || passed(start, LIMIT_MS) {
            crate::serial_println!("vfs: a file access does not end: {}, held by {:?}, T{} waits",
                stuck.0, stuck.1.map(|tid| (tid, crate::task::scheduler::thread_exists(tid))),
                crate::task::scheduler::current_tid());
            if stuck.0 != GRAPHICS {
                return None;
            }
            graphics = false;
        }
    }
}

fn passed(start: u32, ms: u64) -> bool {
    let limit = (ms * crate::arch::hal::timer_frequency_hz() / 1000) as u32;
    crate::arch::hal::timer_current_ticks().wrapping_sub(start) > limit
}

/// Name of a lock and the thread that holds it, if that is known
type Stuck = (&'static str, Option<u32>);

fn gate(name: &'static str, gate: &'static SlotGate, ms: u64) -> Result<SlotWriter, Stuck> {
    step(ms, || gate.try_lock())
        .or_else(|| gate.inherit())
        .ok_or_else(|| (name, gate.owner.load(core::sync::atomic::Ordering::Relaxed).checked_sub(1)))
}

fn step<T>(ms: u64, mut take: impl FnMut() -> Option<T>) -> Option<T> {
    let start = crate::arch::hal::timer_current_ticks();
    let mut attempts = 0;
    loop {
        if let Some(lock) = take() {
            return Some(lock);
        }
        if passed(start, ms) {
            return None;
        }
        crate::task::scheduler::contention_backoff(&mut attempts);
    }
}

const GRAPHICS: &str = "graphics";

/// The order in which a system call takes them
fn in_order(ms: u64, graphics: bool) -> Result<Calm, Stuck> {
    #[cfg(target_arch = "x86_64")]
    let registry = step(ms, crate::syscall::windows::hives::still).ok_or(("registry", None))?;
    let mut gates = Vec::with_capacity(NAME_GATES.len() + SLOT_WRITERS.len() + extent::GATES.len());
    for name in &NAME_GATES {
        gates.push(gate("name", name, ms)?);
    }
    for slot in &SLOT_WRITERS {
        gates.push(gate("open file", slot, ms)?);
    }
    for file in &extent::GATES {
        gates.push(gate("file", file, ms)?);
    }
    // A thread that maps a file has this list already when it wants the VFS.
    let mapped = step(ms, mapped::try_files).ok_or(("mapped files", None))?;
    let vfs = step(ms, || VFS.try_lock()).ok_or_else(|| ("VFS", VFS.owner()))?;
    let lists: [Box<dyn Drop>; 3] = [
        Box::new(mapped),
        Box::new(step(ms, file_pages::try_files).ok_or(("file pages", None))?),
        Box::new(step(ms, cache::try_directories).ok_or(("directory cache", None))?),
    ];
    let drivers: Vec<Arc<ExFatFsDriver>> = vfs.as_ref().map_or(Vec::new(), |state| {
        state.exfat_fs.iter().chain(state.mounted_exfat.iter().map(|(_, driver)| driver)).cloned().collect()
    });
    let mut volumes = Vec::with_capacity(drivers.len());
    for driver in &drivers {
        // SAFETY: the driver lives in its Arc, which `Calm` drops after the guard.
        let driver: &'static ExFatFsDriver = unsafe { &*Arc::as_ptr(driver) };
        volumes.push(step(ms, || driver.try_lock_inner()).ok_or_else(|| ("volume", driver.inner_owner()))?);
    }
    let drives: Vec<fat_drive::Drive> = vfs.as_ref().map_or(Vec::new(), |state| {
        state.fat_drives.iter().map(|(_, drive)| drive.clone()).collect()
    });
    let mut sticks = Vec::with_capacity(drives.len());
    for drive in &drives {
        // SAFETY: as above, the drive outlives its guard.
        let drive = unsafe { fat_drive::outlived(drive) };
        sticks.push(step(ms, || drive.try_lock()).ok_or_else(|| ("USB stick", drive.owner()))?);
    }
    // Whoever waits for a server may end there, see `smbfs::Turn`.
    let mut shares = Vec::new();
    for (_, share) in vfs.iter().flat_map(|state| &state.shares) {
        shares.push(step(ms, || smb::Still::try_new(share)).ok_or_else(|| ("network folder", smb::owner(share)))?);
    }
    let mut writeback = Vec::with_capacity(blockcache::MAX_DISKS);
    for disk in 0..blockcache::MAX_DISKS {
        writeback.push(step(ms, || blockcache::try_enter_writeback(disk)).ok_or(("writeback", None))?);
    }
    let disk = step(ms, crate::drivers::storage::try_quiet)
        .ok_or_else(|| ("disk", Some(crate::drivers::storage::io_lock_owner())))?;
    // Drawing never waits for a disk, but reading a picture may.
    let graphics = match graphics && !crate::drivers::gpu::is_gpu_poisoned() {
        true => Some(step(ms, crate::drivers::gpu::try_lock_gpu).ok_or_else(|| (GRAPHICS, crate::drivers::gpu::lock_owner()))?),
        false => None,
    };
    Ok(Calm {
        _graphics: graphics,
        _disk: disk,
        _writeback: writeback,
        _volumes: volumes,
        _drivers: drivers,
        _sticks: sticks,
        _drives: drives,
        _shares: shares,
        _lists: lists,
        _vfs: vfs,
        _gates: gates,
        #[cfg(target_arch = "x86_64")]
        _registry: registry,
    })
}
