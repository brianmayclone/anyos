//! The thread that opens the files of the registry and brings changes to the
//! disk, at the latest a second after the first one. All others only read.
//! So the file rights of a program that waits do not matter, and it cannot
//! end in the middle of the work.
use super::{disk::{Disk, Quiet}, frames, import, merge, Owner};
use crate::arch::hal;
use crate::sync::mutex::{Mutex, MutexGuard};
use crate::task::scheduler;
use alloc::{format, string::String, sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

pub(super) const FOLDER: &str = "/System/var/wxe/registry";
pub(super) const FORMER: &str = "/System/var/wxe/drive_c/Windows/WXERegistry";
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
/// Whose file is put aside: that of an account that is about to be made, or a
/// damaged one
static NEW: Mutex<Vec<Owner>> = Mutex::new(Vec::new());
static THREAD: AtomicU32 = AtomicU32::new(0);
/// Rounds of the writer that were asked for, and that ended
static ASKED: AtomicU64 = AtomicU64::new(0);
static ENDED: AtomicU64 = AtomicU64::new(0);
/// The thread that makes a file longer right now. One after the other does it.
static GROWS: AtomicU32 = AtomicU32::new(0);
static GROWTH: Mutex<()> = Mutex::new(());

fn ticks(ms: u64) -> u32 { (ms * hal::timer_frequency_hz().max(1) / 1000).max(1) as u32 }
fn pause(ms: u64) { scheduler::sleep_until(hal::timer_current_ticks().wrapping_add(ticks(ms))) }
pub(super) fn is_writer(tid: u32) -> bool { tid != 0 && THREAD.load(Ordering::Relaxed) == tid }
/// Whether the kernel works on the files for this thread
pub(super) fn may_enter(tid: u32) -> bool { is_writer(tid) || (tid != 0 && GROWS.load(Ordering::Relaxed) == tid) }
/// Changes the size of a file. A change of any program can need that.
pub(super) fn resize(path: &str, size: u64) -> Result<(), crate::fs::vfs::FsError> {
    let _one = GROWTH.lock();
    GROWS.store(scheduler::current_tid(), Ordering::Relaxed);
    let result = crate::fs::vfs::resize_registry(path, size);
    GROWS.store(0, Ordering::Relaxed);
    result
}
/// Runs a test as if it were the thread that writes.
#[cfg(feature = "kunit")]
pub(super) fn as_writer<T>(f: impl FnOnce() -> T) -> T {
    let before = THREAD.swap(scheduler::current_tid(), Ordering::Relaxed);
    let result = f();
    THREAD.store(before, Ordering::Relaxed);
    result
}

/// No program is inside of a change or holds a lock of the registry while this
/// exists. For those who end threads, see `vfs::calm`.
pub(crate) struct Still {
    // Released before the files that they point into.
    _quiet: Vec<Quiet<'static>>,
    _disks: Vec<Arc<Disk>>,
    _new: MutexGuard<'static, Vec<Owner>>,
    _known: MutexGuard<'static, Vec<(Owner, Known)>>,
}
pub(crate) fn still() -> Option<Still> {
    let known = KNOWN.try_lock()?;
    let new = NEW.try_lock()?;
    let disks = open_ones(&known);
    let quiet = disks.iter().map(|disk| {
        // SAFETY: the file lives in its Arc, which `Still` drops after this.
        let disk: &'static Disk = unsafe { &*Arc::as_ptr(disk) };
        disk.quiet()
    }).collect::<Option<Vec<_>>>()?;
    Some(Still { _quiet: quiet, _disks: disks, _new: new, _known: known })
}
/// The program that waits is about to end. It must not wait for a disk then.
fn ends() -> bool { scheduler::user_retirement_requested() }
const ABORTED: u32 = 995;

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
        if ends() {
            return Err(ABORTED);
        }
        scheduler::wake_thread(THREAD.load(Ordering::Relaxed));
        pause(2);
    }
}
/// Whether `disk` would not wait now. Otherwise the file is being opened.
pub(super) fn ready(owner: Owner) -> bool {
    {
        let mut known = KNOWN.lock();
        match known.iter().find(|(o, _)| *o == owner) {
            Some((_, Known::Wanted)) => {}
            None if known.len() < 256 => known.push((owner, Known::Wanted)),
            _ => return true,
        }
    }
    scheduler::wake_thread(THREAD.load(Ordering::Relaxed));
    false
}
/// Whether this user never had a key
pub(super) fn nothing_yet(owner: Owner) -> bool {
    let Owner::User(uid) = owner else { return false };
    crate::fs::vfs::stat(&format!("{FORMER}/80000001-{uid:08x}")).is_err()
}

/// Before an account with this number is made: it does not get the keys that an
/// earlier account with the same number left. They stay in a file of their own.
pub(crate) fn renew(uid: u16) -> bool { renew_owner(Owner::User(uid)) }
pub(super) fn renew_owner(owner: Owner) -> bool {
    if THREAD.load(Ordering::Relaxed) == 0 {
        return true;
    }
    NEW.lock().push(owner);
    for _ in 0..5000 {
        if !NEW.lock().contains(&owner) {
            return true;
        }
        if ends() {
            break;
        }
        scheduler::wake_thread(THREAD.load(Ordering::Relaxed));
        pause(2);
    }
    NEW.lock().retain(|o| *o != owner);
    false
}
fn set_aside(owner: Owner) -> Result<(), u32> {
    let name = name(owner);
    let (part, old) = match owner {
        Owner::User(uid) => (format!("{uid:08x}"), format!("{FORMER}/80000001-{uid:08x}")),
        Owner::Machine => (String::from("machine"), String::from(FORMER)),
    };
    let there = |path: &str| crate::fs::vfs::stat(path).is_ok();
    if let Owner::User(uid) = owner {
        crate::syscall::windows::registry::forget(uid);
    }
    let mut known = KNOWN.lock();
    let former = known.iter().position(|(o, _)| *o == owner).map(|i| known.remove(i));
    drop(known);
    if let Some((_, Known::Open(disk))) = former {
        match disk.commit() {
            Err(e) if !disk.damaged() => return Err(e),
            _ => {}
        }
    }
    let present = there(&name);
    if !present && !there(&old) {
        return Ok(());
    }
    if present {
        let free = (1..10000).map(|n| format!("{FOLDER}/former-{part}-{n}")).find(|p| !there(p)).ok_or(1016u32)?;
        crate::fs::vfs::rename(&name, &free).map_err(|_| 1016u32)?;
    }
    folder()?;
    // Complete, so the folders of older versions are not taken over again.
    Disk::open(&name, USER)?.0.complete()?;
    // Somebody may have asked for it meanwhile, and got the former state.
    KNOWN.lock().retain(|(o, _)| *o != owner);
    Ok(())
}

/// Everything changed in this file before the call is on the disk when it
/// returns. Trouble with the file of another user does not matter.
pub(super) fn flush(disk: &Disk) -> Result<(), u32> {
    let round = ASKED.fetch_add(1, Ordering::AcqRel) + 1;
    while ENDED.load(Ordering::Acquire) < round {
        if ends() {
            return Err(ABORTED);
        }
        scheduler::wake_thread(THREAD.load(Ordering::Relaxed));
        pause(1);
    }
    disk.result()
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

fn open_ones(known: &[(Owner, Known)]) -> Vec<Arc<Disk>> {
    known.iter().filter_map(|(_, k)| if let Known::Open(d) = k { Some(d.clone()) } else { None }).collect()
}
fn disks() -> Vec<Arc<Disk>> { open_ones(&KNOWN.lock()) }
/// Gives memory back that reading can fill again.
fn shrink(disks: &[Arc<Disk>], most: usize) { disks.iter().for_each(|d| d.shrink(most)) }

fn name(owner: Owner) -> String {
    match owner {
        Owner::Machine => format!("{FOLDER}/machine"),
        Owner::User(uid) => format!("{FOLDER}/user-{uid:08x}"),
    }
}
/// A system without Windows programs has not even the folder above.
fn folder() -> Result<(), u32> {
    for (end, _) in FOLDER.match_indices('/').skip(1).chain([(FOLDER.len(), "")]) {
        if crate::fs::vfs::stat(&FOLDER[..end]).is_err() {
            crate::fs::vfs::mkdir(&FOLDER[..end]).map_err(|_| 1016u32)?;
            if end == FOLDER.len() {
                private(FOLDER, true)?;
            }
        }
    }
    Ok(())
}

/// For root alone, should somebody get past `hidden` one day
pub(super) fn private(path: &str, folder: bool) -> Result<(), u32> {
    let mode = crate::fs::vfs::tmpfs::encode_mode(if folder { 0o700 } else { 0o600 }, folder);
    crate::fs::vfs::set_mode(path, mode).map_err(|_| 1016)
}

fn open(owner: Owner) -> Result<Disk, u32> {
    let small = crate::memory::physical::total_frames() / 64;
    let limit = if owner == Owner::Machine { MACHINE.min(small).max(USER) } else { USER };
    folder()?;
    let (disk, empty) = Disk::open(&name(owner), limit)?;
    if empty {
        let begin = hal::timer_current_ticks();
        let [keys, values, left] = import::import(&disk, FORMER, |hive| Owner::of(hive) == Some(owner))?;
        disk.complete()?;
        if keys + values + left > 0 {
            let ms = u64::from(hal::timer_current_ticks().wrapping_sub(begin)) * 1000 / hal::timer_frequency_hz().max(1);
            crate::serial_println!("wxe registry: {} keys and {} values taken over in {} ms, {} stay behind", keys, values, ms, left);
        }
    }
    if owner == Owner::Machine && !disk.merged() {
        // Without this step programs still work, so the next start tries again.
        match merge::merge(&disk).and_then(|count| disk.set_merged().map(|_| count)) {
            Ok([0, 0]) => {}
            Ok([keys, values]) => crate::serial_println!("wxe registry: {} keys and {} values of HKLM\\SYSTEM joined", keys, values),
            Err(e) => crate::serial_println!("wxe registry: HKLM\\SYSTEM not joined, error {}", e),
        }
    }
    Ok(disk)
}

pub(crate) extern "C" fn thread() {
    THREAD.store(scheduler::current_tid(), Ordering::Release);
    let mut noted = false;
    loop {
        loop {
            let new = NEW.lock().first().copied();
            let Some(owner) = new else { break };
            if let Err(e) = set_aside(owner) {
                crate::serial_println!("wxe registry: former keys of {:?} stay, error {}", owner, e);
                pause(PERIOD_MS);
                break;
            }
            NEW.lock().retain(|o| *o != owner);
        }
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
        ENDED.store(round, Ordering::Release);
        let share = frames::share();
        if share != usize::MAX {
            shrink(&disks, share);
        } else if disks.iter().map(|d| d.pages()).sum::<usize>() > ALL {
            shrink(&disks, 0);
        }
        if ASKED.load(Ordering::Acquire) == round {
            pause(PERIOD_MS);
        }
    }
}
