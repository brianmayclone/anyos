//! The thread that opens the files of the registry and brings changes to the
//! disk, at the latest a second after the first one. All others only read.
//! So the file rights of a program that waits do not matter, and it cannot
//! end in the middle of the work.
use super::{disk::Disk, import, Owner};
use crate::arch::hal;
use crate::sync::mutex::Mutex;
use crate::task::scheduler;
use alloc::{format, sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

pub(super) const FOLDER: &str = "/System/var/wxe/registry";
const FORMER: &str = "/System/var/wxe/drive_c/Windows/WXERegistry";
/// Changes wait half of this on average, and this at most.
const PERIOD_MS: u64 = 500;
const RETRY_MS: u64 = 5000;
/// Most pages in memory: 16 MiB for the machine, 4 MiB for each user, but at
/// most 1/64 of the memory, and 32 MiB for all.
const MACHINE: usize = 4096;
const USER: usize = 1024;
const ALL: usize = 8192;

enum Known {
    Wanted,
    Open(Arc<Disk>),
    /// Error, and when. Later calls try again.
    Failed(u32, u32),
}
static KNOWN: Mutex<Vec<(Owner, Known)>> = Mutex::new(Vec::new());
static THREAD: AtomicU32 = AtomicU32::new(0);
/// Rounds of the writer that were asked for, and that ended
static ASKED: AtomicU64 = AtomicU64::new(0);
static ENDED: AtomicU64 = AtomicU64::new(0);
/// Error of the last round, 0 if there was none
static RESULT: AtomicU32 = AtomicU32::new(0);

fn ticks(ms: u64) -> u32 { (ms * hal::timer_frequency_hz().max(1) / 1000).max(1) as u32 }
fn pause(ms: u64) { scheduler::sleep_until(hal::timer_current_ticks().wrapping_add(ticks(ms))) }
pub(crate) fn is_writer(tid: u32) -> bool { tid != 0 && THREAD.load(Ordering::Relaxed) == tid }

/// The keys of the machine or of a user. The first call waits until the file
/// is open, and until old keys are taken over.
pub(super) fn disk(owner: Owner) -> Result<Arc<Disk>, u32> {
    loop {
        {
            let mut known = KNOWN.lock();
            let full = known.len() >= 256;
            match known.iter_mut().find(|(o, _)| *o == owner) {
                Some((_, Known::Open(disk))) => return Ok(disk.clone()),
                Some((_, Known::Failed(e, at))) if hal::timer_current_ticks().wrapping_sub(*at) < ticks(RETRY_MS) => return Err(*e),
                Some((_, failed @ Known::Failed(..))) => *failed = Known::Wanted,
                Some((_, Known::Wanted)) => {}
                None if full => return Err(1450),
                None => known.push((owner, Known::Wanted)),
            }
        }
        scheduler::wake_thread(THREAD.load(Ordering::Relaxed));
        pause(2);
    }
}

/// Everything changed before this call is on the disk when it returns.
pub(super) fn flush() -> Result<(), u32> {
    let round = ASKED.fetch_add(1, Ordering::AcqRel) + 1;
    while ENDED.load(Ordering::Acquire) < round {
        scheduler::wake_thread(THREAD.load(Ordering::Relaxed));
        pause(1);
    }
    match RESULT.load(Ordering::Acquire) {
        0 => Ok(()),
        e => Err(e),
    }
}
/// The same before the computer sleeps or ends. Gives up when a disk no longer
/// answers.
pub(crate) fn settle() {
    let tid = THREAD.load(Ordering::Relaxed);
    if tid == 0 || tid == scheduler::current_tid() || !disks().iter().any(|d| d.waits()) {
        return;
    }
    let round = ASKED.fetch_add(1, Ordering::AcqRel) + 1;
    for _ in 0..5000 {
        if ENDED.load(Ordering::Acquire) >= round {
            return;
        }
        scheduler::wake_thread(tid);
        pause(2);
    }
    crate::serial_println!("wxe registry: changes cannot be written");
}

fn disks() -> Vec<Arc<Disk>> {
    KNOWN.lock().iter().filter_map(|(_, k)| if let Known::Open(d) = k { Some(d.clone()) } else { None }).collect()
}
/// Gives memory back that reading can fill again.
pub(super) fn shrink() { disks().iter().for_each(|d| d.shrink()) }

fn open(owner: Owner) -> Result<Disk, u32> {
    let small = crate::memory::physical::total_frames() / 64;
    let (name, limit) = match owner {
        Owner::Machine => (format!("{FOLDER}/machine"), MACHINE.min(small).max(USER)),
        Owner::User(uid) => (format!("{FOLDER}/user-{uid:08x}"), USER),
    };
    // A system without Windows programs has not even the folder above.
    for (end, _) in FOLDER.match_indices('/').skip(1).chain([(FOLDER.len(), "")]) {
        if crate::fs::vfs::stat(&FOLDER[..end]).is_err() {
            crate::fs::vfs::mkdir(&FOLDER[..end]).map_err(|_| 1016u32)?;
        }
    }
    let (disk, empty) = Disk::open(&name, limit)?;
    if empty {
        let begin = hal::timer_current_ticks();
        let [keys, values, left] = import::import(&disk, FORMER, |hive| Owner::of(hive) == Some(owner))?;
        disk.complete()?;
        if keys + values + left > 0 {
            let ms = u64::from(hal::timer_current_ticks().wrapping_sub(begin)) * 1000 / hal::timer_frequency_hz().max(1);
            crate::serial_println!("wxe registry: {} keys and {} values taken over in {} ms, {} stay behind", keys, values, ms, left);
        }
    }
    Ok(disk)
}

pub(crate) extern "C" fn thread() {
    THREAD.store(scheduler::current_tid(), Ordering::Release);
    let mut noted = false;
    loop {
        loop {
            let wanted = KNOWN.lock().iter().find(|(_, k)| matches!(k, Known::Wanted)).map(|(o, _)| *o);
            let Some(owner) = wanted else { break };
            let result = match open(owner) {
                Ok(disk) => Known::Open(Arc::new(disk)),
                Err(e) => {
                    crate::serial_println!("wxe registry: {:?} cannot be opened, error {}", owner, e);
                    Known::Failed(e, hal::timer_current_ticks())
                }
            };
            if let Some(entry) = KNOWN.lock().iter_mut().find(|(o, _)| *o == owner) {
                entry.1 = result;
            }
        }
        let round = ASKED.load(Ordering::Acquire);
        let disks = disks();
        let mut result = 0;
        for disk in disks.iter().filter(|d| d.waits()) {
            if let Err(e) = disk.commit() {
                result = e;
            }
        }
        if result != 0 && !noted {
            crate::serial_println!("wxe registry: changes cannot be written, error {}", result);
        }
        noted = result != 0;
        RESULT.store(result, Ordering::Release);
        ENDED.store(round, Ordering::Release);
        if disks.iter().map(|d| d.pages()).sum::<usize>() > ALL {
            shrink();
        }
        if ASKED.load(Ordering::Acquire) == round {
            pause(PERIOD_MS);
        }
    }
}
