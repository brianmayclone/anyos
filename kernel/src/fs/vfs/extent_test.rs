//! Threads that write one file through descriptors of their own, at the same
//! time and in any order. Whatever one has written must survive the others,
//! also after the volume is mounted again.
use super::*;
use crate::fs::exfat::links_test::{format, Random, DISK, MEDIUM};
use crate::kunit::TestContext;
use crate::sync::spinlock::Spinlock;
use crate::task::scheduler;
use alloc::{format, vec};

pub(crate) const MOUNT: &str = "/Volumes/kunit-extent";
const WRITERS: usize = 4;
const PIECE: usize = 1536;
const PIECES: usize = 480;

struct Job { append: bool, path: String, order: Vec<usize>, next: usize, busy: usize, failed: Option<String>, seed: u64 }
static JOB: Spinlock<Job> = Spinlock::new(Job {
    append: false, path: String::new(), order: Vec::new(), next: 0, busy: 0, failed: None, seed: 0,
});

/// Let the other writers go on between two steps that belong together. Their
/// order would hardly ever change otherwise.
pub(super) fn pause() {
    let turn = {
        let mut job = JOB.lock();
        if job.busy == 0 { return; }
        job.seed = job.seed.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(1);
        job.seed >> 61
    };
    if turn < 2 {
        scheduler::sleep_until(crate::arch::hal::timer_current_ticks().wrapping_add(1 + turn as u32));
    }
}

fn read(_: u8, lba: u32, count: u32, out: &mut [u8]) -> bool {
    let disk = MEDIUM.lock();
    let Some(data) = disk.stored.get(lba as usize * 512..(lba + count) as usize * 512) else { return false };
    out[..data.len()].copy_from_slice(data);
    true
}

fn write(_: u8, lba: u32, count: u32, data: &[u8]) -> bool {
    let mut disk = MEDIUM.lock();
    let Some(to) = disk.stored.get_mut(lba as usize * 512..(lba + count) as usize * 512) else { return false };
    to.copy_from_slice(&data[..to.len()]);
    true
}

fn value(at: usize) -> u8 {
    (at / 256 * 7 + at / PIECE) as u8 % 251 + 1
}

fn mount() -> Result<(), FsError> {
    crate::fs::blockcache::invalidate_disk(DISK);
    let driver = Arc::new(ExFatFsDriver::new(ExFatFs::new(DISK as u32, 0)?));
    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;
    state.mounted_exfat.push((String::from(MOUNT), driver));
    state.mount_points.push(MountPoint { path: String::from(MOUNT), fs_type: FsType::ExFat, device_id: DISK as u32, owner: 0, way: Vec::new() });
    Ok(())
}

fn unmount() -> Result<(), FsError> {
    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;
    state.mount_points.retain(|mount| mount.path != MOUNT);
    if let Some(at) = state.mounted_exfat.iter().position(|(path, _)| path == MOUNT) {
        let (_, driver) = state.mounted_exfat.remove(at);
        // As the real unmount: deleted files give their clusters back first.
        driver.lock_inner().finish()?;
    }
    drop(vfs);
    crate::fs::blockcache::writeback_flush(DISK);
    Ok(())
}

/// Write some pieces with one descriptor after the other. Some take several
/// in a row, so that the append buffer is used as well.
fn write_pieces(random: &mut Random) -> Result<(), String> {
    let fail = |what: &str, e: FsError| format!("{what}: {e:?}");
    loop {
        let (path, pieces) = {
            let mut job = JOB.lock();
            let from = job.next;
            let to = (from + 1 + random.below(24)).min(job.order.len());
            if from == to { return Ok(()); }
            job.next = to;
            (job.path.clone(), job.order[from..to].to_vec())
        };
        let fd = open(&path, FileFlags { write: true, ..FileFlags::READ_ONLY }).map_err(|e| fail("open", e))?;
        for piece in pieces {
            let at = piece * PIECE;
            let data: Vec<u8> = (at..at + PIECE).map(value).collect();
            lseek(fd, at as i64, 0).map_err(|e| fail("seek", e))?;
            if write_back(fd, &data).map_err(|e| fail("write", e))? != PIECE {
                return Err(String::from("short write"));
            }
        }
        if random.below(6) == 0 { fdatasync(fd).map_err(|e| fail("sync", e))?; }
        close(fd).map_err(|e| fail("close", e))?;
    }
}

/// Records of one size. Each has the number of its piece in every byte pair.
const RECORD: usize = 700;

fn append_records(random: &mut Random) -> Result<(), String> {
    let fail = |e: FsError| format!("append: {e:?}");
    let path = JOB.lock().path.clone();
    let mut fd = None;
    loop {
        let piece = {
            let mut job = JOB.lock();
            if job.next == PIECES { break; }
            job.next += 1;
            job.next - 1
        };
        // Some of them open the file again, others keep it.
        let file = match fd {
            Some(file) => file,
            None => open(&path, FileFlags { write: true, append: true, ..FileFlags::READ_ONLY }).map_err(fail)?,
        };
        fd = Some(file);
        let data: Vec<u8> = (0..RECORD).map(|at| (piece >> (at % 2 * 8)) as u8).collect();
        if write_back(file, &data).map_err(fail)? != RECORD { return Err(String::from("short append")); }
        if random.below(5) == 0 { close(file).map_err(fail)?; fd = None; }
    }
    fd.map_or(Ok(()), close).map_err(fail)
}

/// Every record is there once and in one piece, in any order.
fn records(data: &[u8]) -> Result<(), String> {
    let mut seen = vec![0; PIECES];
    for record in data.chunks(RECORD) {
        let piece = record[0] as usize | (*record.get(1).unwrap_or(&0) as usize) << 8;
        if record.len() == RECORD && piece < PIECES && record.chunks(2).all(|pair| pair == &record[..2]) {
            seen[piece] += 1;
        }
    }
    match seen.iter().filter(|count| **count != 1).count() {
        0 if data.len() == PIECES * RECORD => Ok(()),
        wrong => Err(format!("{wrong} records are lost or damaged, {} bytes", data.len())),
    }
}

fn append_round(seed: u64) -> Result<(), String> {
    let fail = |e: FsError| format!("{e:?}");
    let path = format!("{MOUNT}/log{seed}");
    let fd = open(&path, FileFlags { write: true, create: true, ..FileFlags::READ_ONLY }).map_err(fail)?;
    close(fd).map_err(fail)?;
    start(&path, Vec::new(), true, seed)?;
    records(&content(&path).map_err(fail)?)?;
    unmount().map_err(fail)?;
    mount().map_err(fail)?;
    records(&content(&path).map_err(fail)?)?;
    delete(&path).map_err(fail)
}

/// Run the writers and wait for them.
fn start(path: &str, order: Vec<usize>, append: bool, seed: u64) -> Result<(), String> {
    *JOB.lock() = Job { append, path: String::from(path), order, next: 0, busy: WRITERS, failed: None, seed };
    for _ in 0..WRITERS { scheduler::spawn_worker(writer, 100, "kunit/extent"); }
    let now = crate::arch::hal::timer_current_ticks;
    let start = now();
    while JOB.lock().busy != 0 {
        if now().wrapping_sub(start) > 20_000 { return Err(String::from("the writers hang")); }
        scheduler::sleep_until(now().wrapping_add(1));
        core::hint::spin_loop();
    }
    JOB.lock().failed.take().map_or(Ok(()), Err)
}

extern "C" fn writer() {
    let seed = {
        let mut job = JOB.lock();
        job.seed = job.seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
        job.seed
    };
    let append = JOB.lock().append;
    let mut random = Random(seed);
    let result = if append { append_records(&mut random) } else { write_pieces(&mut random) };
    let mut job = JOB.lock();
    if let Err(e) = result { job.failed = Some(e); }
    job.busy -= 1;
    drop(job);
    scheduler::exit_current(0);
}

fn content(path: &str) -> Result<Vec<u8>, FsError> {
    let fd = open(path, FileFlags::READ_ONLY)?;
    let mut data = Vec::new();
    let mut part = vec![0u8; 64 * 1024];
    loop {
        match super::read(fd, &mut part)? {
            0 => break,
            n => data.extend_from_slice(&part[..n]),
        }
    }
    close(fd)?;
    Ok(data)
}

fn compare(data: &[u8], when: &str) -> Result<(), String> {
    if data.len() != PIECES * PIECE {
        return Err(format!("{when}: {} bytes instead of {}", data.len(), PIECES * PIECE));
    }
    let wrong = data.iter().enumerate().filter(|&(at, &byte)| byte != value(at)).count();
    if wrong != 0 {
        let zeros = data.iter().filter(|byte| **byte == 0).count();
        return Err(format!("{when}: {wrong} wrong bytes, {zeros} of them zero"));
    }
    Ok(())
}

fn round(seed: u64) -> Result<(), String> {
    let fail = |e: FsError| format!("{e:?}");
    let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let path = format!("{MOUNT}/file{seed}");
    // Runs of pieces like those of a download in parts, or single ones.
    let run = [1, 8, 60][random.below(3)];
    let mut parts: Vec<usize> = (0..PIECES / run).collect();
    for i in (1..parts.len()).rev() { parts.swap(i, random.below(i + 1)); }
    let order = parts.iter().flat_map(|part| part * run..(part + 1) * run).collect();
    // One descriptor stays open the whole time and changes the size before.
    let keep = open(&path, FileFlags { write: true, create: true, ..FileFlags::READ_ONLY }).map_err(fail)?;
    write_back(keep, &vec![0xee; random.below(20_000)]).map_err(fail)?;
    truncate_to(&path, random.below(9_000) as u64).map_err(fail)?;
    start(&path, order, false, seed)?;
    if fstat(keep).map_err(fail)?.1 != (PIECES * PIECE) as u64 { return Err(String::from("size of the open file")); }
    close(keep).map_err(fail)?;
    compare(&content(&path).map_err(fail)?, "open volume")?;
    unmount().map_err(fail)?;
    mount().map_err(fail)?;
    compare(&content(&path).map_err(fail)?, "mounted again")?;
    delete(&path).map_err(fail)
}

/// The volume as it is after a power failure that left `image`
pub(crate) fn remount(image: Vec<u8>) -> Result<(), FsError> {
    unmount()?;
    crate::fs::exfat::links_test::restart_with(image);
    mount()
}

/// Run something with an empty exFAT volume in memory at `MOUNT`. `None` if it
/// cannot be mounted.
pub(crate) fn on_test_volume<T>(run: impl FnOnce() -> T) -> Option<T> {
    on_test_disk(read, write, run)
}
/// The same with the volume also as the system volume "/". `None` if there is
/// a real one.
pub(crate) fn on_test_root<T>(run: impl FnOnce() -> T) -> Option<T> {
    on_test_volume(|| {
        {
            let mut vfs = vfs_lock();
            let state = vfs.as_mut()?;
            if state.root_fs().is_some() { return None; }
            let driver = state.mounted_exfat.iter().find(|(path, _)| path == MOUNT).map(|(_, driver)| Arc::clone(driver))?;
            state.exfat_fs = Some(driver);
            state.root_fs_type = Some(FsType::ExFat);
            state.mount_points.push(MountPoint { path: String::from("/"), fs_type: FsType::ExFat, device_id: DISK as u32, owner: 0, way: Vec::new() });
        }
        let result = run();
        if let Some(state) = vfs_lock().as_mut() {
            state.exfat_fs = None;
            state.root_fs_type = None;
            state.mount_points.retain(|mount| mount.path != "/");
        }
        Some(result)
    }).flatten()
}
/// The same with other functions for the disk
pub(crate) fn on_test_disk<T>(
    read: fn(u8, u32, u32, &mut [u8]) -> bool, write: fn(u8, u32, u32, &[u8]) -> bool, run: impl FnOnce() -> T,
) -> Option<T> {
    let own = vfs_lock().is_none();
    if own { init(); }
    crate::drivers::storage::register_device_io(DISK, read, write);
    format();
    let result = mount().is_ok().then(run);
    let _ = unmount();
    crate::fs::blockcache::invalidate_disk(DISK);
    crate::drivers::storage::unregister_device_io(DISK);
    MEDIUM.lock().stored = Vec::new();
    if own { *vfs_lock() = None; }
    result
}

/// Steps of an overwriter and of somebody who changes the same file.
static STEP: AtomicU32 = AtomicU32::new(IDLE);
const IDLE: u32 = 0;
const START: u32 = 1;
const PLANNED: u32 = 2;
const CHANGED: u32 = 3;
const REMOVE: u32 = 4;
const REMOVED: u32 = 5;
const CHECK: u32 = 6;
const CHECKED: u32 = 7;
const GONE: u32 = 8;
const READ: u32 = 9;
const READING: u32 = 10;
const KEEP: u32 = 11;
const KEPT: u32 = 12;
const FREED: u32 = 13;

/// The thread that runs the tests cannot sleep, so look at the clock.
pub(super) fn until(limit: u32, done: impl Fn() -> bool) -> bool {
    let now = crate::arch::hal::timer_current_ticks;
    let start = now();
    while !done() {
        if now().wrapping_sub(start) >= limit { return false; }
        scheduler::sleep_until(now().wrapping_add(1));
        core::hint::spin_loop();
    }
    true
}

/// An overwriter knows its clusters. Give the other one time to change them.
/// It has to wait for this one, so the time runs out.
pub(super) fn planned() {
    if STEP.compare_exchange(START, PLANNED, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
        until(30, || STEP.load(Ordering::Acquire) == CHANGED);
    }
}

/// Somebody has read a cluster and is about to write it back.
pub(crate) fn half_done() {
    if STEP.compare_exchange(PLANNED, CHANGED, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
        until(10, || JOB.lock().busy == 0);
    }
}

extern "C" fn overwriter() {
    let path = JOB.lock().path.clone();
    let result = open(&path, FileFlags { write: true, ..FileFlags::READ_ONLY }).and_then(|fd| {
        STEP.store(START, Ordering::Release);
        let written = write_back_at(fd, 0, &[1; 512]);
        close(fd).and(written)
    });
    let mut job = JOB.lock();
    if let Err(e) = result { job.failed = Some(format!("overwriting: {e:?}")); }
    job.busy -= 1;
    drop(job);
    scheduler::exit_current(0);
}

/// Take all clusters that are left, some of them were in use before.
fn fill(path: &str) -> Result<usize, FsError> {
    let fd = open(path, FileFlags { write: true, create: true, ..FileFlags::READ_ONLY })?;
    let mut size = 0;
    loop {
        // Not through the buffer, which would keep what does not fit.
        match write_back_at(fd, size as u64, &[9; 4096]) {
            Ok(_) => size += 4096,
            Err(FsError::NoSpace) => break,
            Err(e) => return Err(e),
        }
    }
    close(fd)?;
    Ok(size)
}

/// One case with an overwriter, which leaves nothing behind.
fn beside(what: &str, seed: u64, change: impl FnOnce(&str, &str) -> Result<(), FsError>, expected: Option<&dyn Fn(usize, u8) -> bool>) -> Result<(), String> {
    let result = beside_overwriter(what, seed, change, expected);
    for name in [format!("{MOUNT}/pair{seed}"), format!("{MOUNT}/new{seed}"), format!("{MOUNT}/rest")] {
        match delete(&name) {
            Ok(()) | Err(FsError::NotFound) => {}
            Err(e) => return result.and(Err(format!("{what}, removing {name}: {e:?}"))),
        }
    }
    result
}

/// Overwrite the first sector while `change` does something with the file.
/// What others have written stays, in this file and in a new one.
fn beside_overwriter(what: &str, seed: u64, change: impl FnOnce(&str, &str) -> Result<(), FsError>, expected: Option<&dyn Fn(usize, u8) -> bool>) -> Result<(), String> {
    let fail = |e: FsError| format!("{what}: {e:?}");
    let (path, other) = (format!("{MOUNT}/pair{seed}"), format!("{MOUNT}/new{seed}"));
    let fd = open(&path, FileFlags { write: true, create: true, ..FileFlags::READ_ONLY }).map_err(fail)?;
    write_back(fd, &[2; 1024]).map_err(fail)?;
    close(fd).map_err(fail)?;
    *JOB.lock() = Job { append: false, path: path.clone(), order: Vec::new(), next: 0, busy: 1, failed: None, seed: 0 };
    scheduler::spawn_worker(overwriter, 100, "kunit/extent");
    if !until(3000, || STEP.load(Ordering::Acquire) == PLANNED) { return Err(format!("{what}: nobody overwrites")); }
    let changed = change(&path, &other);
    let filled = if expected.is_none() { fill(&format!("{MOUNT}/rest")).map_err(fail)? } else { 0 };
    STEP.store(CHANGED, Ordering::Release);
    let ended = until(3000, || JOB.lock().busy == 0);
    STEP.store(IDLE, Ordering::Release);
    if !ended { return Err(format!("{what}: the overwriter hangs")); }
    changed.map_err(fail)?;
    let failed = JOB.lock().failed.take();
    let wrong = match expected {
        Some(right) => {
            let data = content(&path).map_err(fail)?;
            data.iter().enumerate().filter(|&(at, &byte)| !right(at, byte)).count()
        }
        None => {
            // Not from the cache, which may not know about it.
            crate::fs::blockcache::writeback_flush(DISK);
            let data = content(&format!("{MOUNT}/rest")).map_err(fail)?;
            if data.len() != filled || filled < 4096 { return Err(format!("{what}: {} of {filled} bytes", data.len())); }
            data.iter().filter(|&&byte| byte != 9).count()
        }
    };
    if wrong != 0 { return Err(format!("{what}: {wrong} bytes of somebody else are wrong")); }
    failed.map_or(Ok(()), |e| Err(format!("{what}: {e}")))
}

fn write_some(path: &str, at: u64) -> Result<(), FsError> {
    let fd = open(path, FileFlags { write: true, ..FileFlags::READ_ONLY })?;
    let written = write_back_at(fd, at, &[3; 100]);
    close(fd).and(written.map(|_| ()))
}

/// The clusters are free, but the descriptions do not know it yet. Give them
/// to another file before somebody writes.
pub(super) fn removed() {
    if STEP.compare_exchange(KEPT, FREED, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
        until(30, || JOB.lock().busy == 0);
    }
    if STEP.load(Ordering::Acquire) != REMOVE { return; }
    if let Err(e) = fill(&format!("{MOUNT}/rest")) { crate::serial_println!("    filling: {:?}", e); }
    STEP.store(REMOVED, Ordering::Release);
    until(30, || JOB.lock().busy == 0);
}

/// A read has begun and does not know its clusters yet. Let the file go away.
pub(super) fn reads(slot: FileDescriptor) {
    if STEP.load(Ordering::Acquire) != KEEP || JOB.lock().next != slot as usize { return; }
    STEP.store(KEPT, Ordering::Release);
    until(3000, || STEP.load(Ordering::Acquire) != KEPT);
}

extern "C" fn late_writer() {
    until(3000, || STEP.load(Ordering::Acquire) == REMOVED);
    let fd = JOB.lock().next as FileDescriptor;
    let result = write_back_at(fd, 0, &[1; 512]);
    let mut job = JOB.lock();
    if let Err(e) = result { job.failed = Some(format!("{e:?}")); }
    job.busy -= 1;
    drop(job);
    scheduler::exit_current(0);
}

/// A writer saw that its file is on the disk. Now the file goes completely.
pub(super) fn on_disk() {
    if STEP.compare_exchange(CHECK, CHECKED, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
        until(3000, || STEP.load(Ordering::Acquire) == GONE);
    }
}

extern "C" fn early_writer() {
    let fd = JOB.lock().next as FileDescriptor;
    let result = write_back_at(fd, 0, &[1; 512]);
    let mut job = JOB.lock();
    if !matches!(result, Ok(512)) { job.failed = Some(format!("{result:?}")); }
    job.busy -= 1;
    drop(job);
    scheduler::exit_current(0);
}

/// Remove a file between the first look of a writer and its lock.
fn write_across_removal() -> Result<(), String> {
    let fail = |e: FsError| format!("{e:?}");
    let path = format!("{MOUNT}/across");
    let fd = open(&path, FileFlags { read: true, write: true, create: true, ..FileFlags::READ_ONLY }).map_err(fail)?;
    write_back(fd, &[2; 1024]).map_err(fail)?;
    fdatasync(fd).map_err(fail)?;
    *JOB.lock() = Job { append: false, path: path.clone(), order: Vec::new(), next: fd as usize, busy: 1, failed: None, seed: 0 };
    STEP.store(CHECK, Ordering::Release);
    scheduler::spawn_worker(early_writer, 100, "kunit/extent");
    let waits = until(3000, || STEP.load(Ordering::Acquire) == CHECKED);
    let result = shm::unlink(&path);
    STEP.store(GONE, Ordering::Release);
    let ended = until(3000, || JOB.lock().busy == 0);
    STEP.store(IDLE, Ordering::Release);
    let failed = JOB.lock().failed.take();
    let mut data = [0; 1024];
    let size = read_at(fd, 0, &mut data);
    let _ = close(fd);
    result.map_err(fail)?;
    if !waits || !ended { return Err(format!("the writer hangs: {waits} {ended}")); }
    if let Some(e) = failed { return Err(format!("writing: {e}")); }
    if !matches!(size, Ok(1024)) || data[..512] != [1; 512] || data[512..] != [2; 512] {
        return Err(String::from("the removed file lacks the data"));
    }
    Ok(())
}

/// The other file got all clusters and still has its own content.
fn rest_is_whole() -> Result<(), String> {
    crate::fs::blockcache::writeback_flush(DISK);
    let data = content(&format!("{MOUNT}/rest")).map_err(|e| format!("rest: {e:?}"))?;
    match data.iter().filter(|&&byte| byte != 9).count() {
        0 if data.len() >= 4096 => Ok(()),
        wrong => Err(format!("{wrong} of {} bytes of another file are wrong", data.len())),
    }
}

/// Write through a description whose file is being removed.
#[cfg(target_arch = "x86_64")]
fn write_while_removed() -> Result<(), String> {
    let fail = |e: FsError| format!("{e:?}");
    let path = format!("{MOUNT}/gone");
    let fd = open(&path, FileFlags { read: true, write: true, create: true, ..FileFlags::READ_ONLY }).map_err(fail)?;
    write_back(fd, &[2; 1024]).map_err(fail)?;
    fdatasync(fd).map_err(fail)?;
    *JOB.lock() = Job { append: false, path: path.clone(), order: Vec::new(), next: fd as usize, busy: 1, failed: None, seed: 0 };
    STEP.store(REMOVE, Ordering::Release);
    scheduler::spawn_worker(late_writer, 100, "kunit/extent");
    let result = shm::unlink(&path);
    let ended = until(3000, || JOB.lock().busy == 0);
    STEP.store(IDLE, Ordering::Release);
    let failed = JOB.lock().failed.take();
    let mut data = [0; 1024];
    let size = read_at(fd, 0, &mut data);
    let closed = close(fd);
    result.map_err(fail)?;
    if !ended { return Err(String::from("the writer hangs")); }
    rest_is_whole()?;
    if let Some(e) = failed { return Err(format!("writing: {e}")); }
    closed.map_err(fail)?;
    if !matches!(size, Ok(1024)) || data[..512] != [1; 512] || data[512..] != [2; 512] {
        return Err(String::from("the removed file lacks the data"));
    }
    Ok(())
}

fn write_after_removal() -> Result<(), String> {
    write_to_nothing(|path| delete(path))
}

/// A lookup finds a file by every spelling of its name.
fn write_after_other_spelling() -> Result<(), String> {
    write_to_nothing(|path| delete(&path.replace("again", "AGAIN")))
}

fn write_after_replacement() -> Result<(), String> {
    write_to_nothing(|path| {
        let other = format!("{MOUNT}/other");
        close(open(&other, FileFlags { write: true, create: true, ..FileFlags::READ_ONLY })?)?;
        rename(&other, &path.replace("again", "AGAIN"))
    })
}

/// Only the spelling changes, so the open file is still there.
fn write_after_new_spelling() -> Result<(), String> {
    let fail = |e: FsError| format!("{e:?}");
    let (old, new) = (format!("{MOUNT}/a.txt"), format!("{MOUNT}/A.txt"));
    for shared in [false, true] {
        let fd = open(&old, FileFlags { write: true, create: true, ..FileFlags::READ_ONLY }).map_err(fail)?;
        let result = write_back(fd, &[2; 1024])
            .and_then(|_| if shared { shm::rename(&old, &new) } else { rename(&old, &new) })
            .and_then(|_| write_back(fd, &[3; 5000]));
        let closed = close(fd);
        let data = content(&new);
        let _ = delete(&new);
        result.map_err(fail)?;
        closed.map_err(fail)?;
        let data = data.map_err(fail)?;
        if data.len() != 6024 || data[..1024] != [2; 1024] || data[1024..] != [3; 5000] {
            return Err(format!("wrong content of {} bytes", data.len()));
        }
    }
    Ok(())
}

/// An open file follows its new name, also inside a renamed folder.
fn write_after_rename() -> Result<(), String> {
    let fail = |e: FsError| format!("{e:?}");
    let folder = format!("{MOUNT}/Folder");
    mkdir(&folder).map_err(fail)?;
    let fd = open(&format!("{folder}/Name"), FileFlags { write: true, create: true, ..FileFlags::READ_ONLY }).map_err(fail)?;
    let result = (|| {
        write_back(fd, &[2; 1024])?;
        rename(&format!("{MOUNT}/FOLDER/NAME"), &format!("{MOUNT}/FOLDER/new"))?;
        rename(&format!("{MOUNT}/folder"), &format!("{MOUNT}/moved"))?;
        write_back(fd, &[3; 5000])
    })().map_err(fail);
    let path = vfs_lock().as_ref().and_then(|state| state.open_files.get(fd as usize)?.as_ref().map(|file| file.path.clone()));
    let closed = close(fd).map_err(fail);
    let data = content(&format!("{MOUNT}/moved/new")).map_err(fail);
    for name in ["moved/new", "moved", "Folder/Name", "Folder/new", "Folder"] { let _ = delete(&format!("{MOUNT}/{name}")); }
    result?;
    closed?;
    let data = data?;
    if path.as_deref() != Some(&format!("{MOUNT}/moved/new")) { return Err(format!("the open file is {path:?}")); }
    if data.len() != 6024 || data[..1024] != [2; 1024] || data[1024..] != [3; 5000] {
        return Err(format!("wrong content of {} bytes", data.len()));
    }
    Ok(())
}

/// Use a description after its file was removed and a new one has the name.
fn write_to_nothing(remove: impl Fn(&str) -> Result<(), FsError>) -> Result<(), String> {
    let fail = |e: FsError| format!("{e:?}");
    let path = format!("{MOUNT}/again");
    let fd = open(&path, FileFlags { write: true, create: true, ..FileFlags::READ_ONLY }).map_err(fail)?;
    write_back(fd, &[2; 1024]).map_err(fail)?;
    remove(&path).map_err(fail)?;
    let new = open(&path, FileFlags { write: true, create: true, truncate: true, ..FileFlags::READ_ONLY }).map_err(fail)?;
    write_back(new, &[4; 5000]).map_err(fail)?;
    close(new).map_err(fail)?;
    fill(&format!("{MOUNT}/rest")).map_err(fail)?;
    let over = write_back_at(fd, 0, &[1; 512]);
    let append = write_back(fd, &[1; 100]);
    if let Some(Some(file)) = vfs_lock().as_mut().and_then(|state| state.open_files.get_mut(fd as usize)) {
        file.entry_dirty = true;
    }
    let _ = close(fd);
    rest_is_whole()?;
    if content(&path).map_err(fail)? != [4; 5000] { return Err(String::from("the new file has other content")); }
    if !matches!((&over, &append), (Err(FsError::BadFd), Err(FsError::BadFd))) {
        return Err(format!("writing to nothing: {over:?} {append:?}"));
    }
    Ok(())
}

/// Read through a description whose content has nobody any more. Its clusters
/// belong to another file by then.
fn read_from_nothing(remove: impl Fn(&str) -> Result<(), FsError>) -> Result<(), String> {
    let fail = |e: FsError| format!("{e:?}");
    let path = format!("{MOUNT}/unread");
    let fd = open(&path, FileFlags { read: true, write: true, create: true, ..FileFlags::READ_ONLY }).map_err(fail)?;
    write_back(fd, &[2; 20000]).map_err(fail)?;
    fdatasync(fd).map_err(fail)?;
    lseek(fd, 0, 0).map_err(fail)?;
    // One that reads all the time, also at the very moment of the removal.
    *JOB.lock() = Job { append: false, path: String::new(), order: Vec::new(), next: fd as usize, busy: 1, failed: None, seed: 0 };
    STEP.store(READ, Ordering::Release);
    scheduler::spawn_worker(steady_reader, 100, "kunit/extent");
    let began = until(3000, || STEP.load(Ordering::Acquire) != READ);
    let removed = remove(&path);
    let filled = fill(&format!("{MOUNT}/rest"));
    crate::fs::blockcache::writeback_flush(DISK);
    let mut data = vec![0; 20000];
    let results = [read_at(fd, 0, &mut data[..512]), read_at(fd, 4096, &mut data), super::read(fd, &mut data[..512]), super::read(fd, &mut data)];
    STEP.store(IDLE, Ordering::Release);
    let ended = until(3000, || JOB.lock().busy == 0);
    let failed = JOB.lock().failed.take();
    let closed = close(fd);
    removed.map_err(fail)?;
    filled.map_err(fail)?;
    closed.map_err(fail)?;
    if !began || !ended { return Err(format!("the reader hangs: {began} {ended}")); }
    if data.contains(&9) { return Err(format!("reading returns another file: {results:?}")); }
    if let Some(e) = failed { return Err(e); }
    match results.iter().all(|result| matches!(result, Err(FsError::BadFd))) {
        true => Ok(()),
        false => Err(format!("reading from nothing: {results:?}")),
    }
}

/// Reads until the test is over. It may get the old content or an error.
extern "C" fn steady_reader() {
    let fd = JOB.lock().next as FileDescriptor;
    let (mut data, mut failed) = (vec![0; 8192], None);
    while STEP.load(Ordering::Acquire) != IDLE {
        let result = read_at(fd, 0, &mut data);
        if STEP.compare_exchange(READ, READING, Ordering::AcqRel, Ordering::Relaxed).is_ok() && result.is_err() {
            failed = Some(format!("the first read: {result:?}"));
        }
        if matches!(result, Ok(n) if data[..n].iter().any(|&byte| byte != 2)) {
            failed = Some(String::from("a read beside the removal returned another file"));
            break;
        }
        // The others need the processor too.
        scheduler::sleep_until(crate::arch::hal::timer_current_ticks().wrapping_add(1));
    }
    let mut job = JOB.lock();
    job.failed = failed;
    job.busy -= 1;
    drop(job);
    scheduler::exit_current(0);
}

/// Reads once from the position of the file, beside its removal.
#[cfg(target_arch = "x86_64")]
extern "C" fn keeping_reader() {
    let fd = JOB.lock().next as FileDescriptor;
    let mut data = vec![0; 8192];
    let result = super::read(fd, &mut data);
    let mut job = JOB.lock();
    if !matches!(result, Ok(n) if n > 0 && data[..n].iter().all(|&byte| byte == 2)) {
        job.failed = Some(format!("a read beside the removal: {result:?}"));
    }
    job.busy -= 1;
    drop(job);
    scheduler::exit_current(0);
}

/// Programs that have a file open keep its content, also while it goes away.
#[cfg(target_arch = "x86_64")]
fn read_what_is_kept(remove: impl Fn(&str) -> Result<(), FsError>) -> Result<(), String> {
    let fail = |e: FsError| format!("{e:?}");
    let path = format!("{MOUNT}/unread");
    let fd = open(&path, FileFlags { read: true, write: true, create: true, ..FileFlags::READ_ONLY }).map_err(fail)?;
    write_back(fd, &[2; 20000]).map_err(fail)?;
    fdatasync(fd).map_err(fail)?;
    lseek(fd, 0, 0).map_err(fail)?;
    *JOB.lock() = Job { append: false, path: String::new(), order: Vec::new(), next: fd as usize, busy: 1, failed: None, seed: 0 };
    STEP.store(KEEP, Ordering::Release);
    scheduler::spawn_worker(keeping_reader, 100, "kunit/extent");
    let began = until(3000, || STEP.load(Ordering::Acquire) == KEPT);
    let removed = remove(&path);
    let between = STEP.swap(IDLE, Ordering::AcqRel) == FREED;
    let ended = until(3000, || JOB.lock().busy == 0);
    let failed = JOB.lock().failed.take();
    let closed = close(fd);
    removed.map_err(fail)?;
    closed.map_err(fail)?;
    if !began || !between || !ended { return Err(format!("no read beside the removal: {began} {between} {ended}")); }
    failed.map_or(Ok(()), Err)
}

#[cfg(target_arch = "x86_64")]
fn read_beside_unlink() -> Result<(), String> {
    read_what_is_kept(|path| shm::unlink(path))
}

#[cfg(target_arch = "x86_64")]
fn read_beside_replacement() -> Result<(), String> {
    read_what_is_kept(|path| {
        let other = format!("{MOUNT}/other");
        close(open(&other, FileFlags { write: true, create: true, ..FileFlags::READ_ONLY })?)?;
        shm::rename(&other, path)
    })
}

fn read_after_removal() -> Result<(), String> {
    read_from_nothing(|path| delete(path))
}

fn read_after_replacement() -> Result<(), String> {
    read_from_nothing(|path| {
        let other = format!("{MOUNT}/other");
        close(open(&other, FileFlags { write: true, create: true, ..FileFlags::READ_ONLY })?)?;
        rename(&other, &path.replace("unread", "UNREAD"))
    })
}

/// Returns the number of cases that went wrong.
fn overwriting(seed: u64) -> usize {
    let mut wrong = 0;
    let mut look = |result: Result<(), String>| if let Err(e) = result {
        crate::serial_println!("    overwriting, round {}: {}", seed, e);
        wrong += 1;
    };
    let around = |at: usize, i: usize, byte: u8| match i {
        // Both wrote here, either one can be the last.
        _ if (at..at + 100).contains(&i) => byte == 3 || i < 512 && byte == 1,
        _ => byte == if i < 512 { 1 } else { 2 },
    };
    look(beside("longer", seed * 10 + 1, |path, _| write_some(path, 1024), Some(&|i, byte| around(1024, i, byte))));
    look(beside("next sector", seed * 10 + 2, |path, _| write_some(path, 700), Some(&|i, byte| around(700, i, byte))));
    look(beside("same sector", seed * 10 + 3, |path, _| write_some(path, 300), Some(&|i, byte| around(300, i, byte))));
    look(beside("shorter", seed * 10 + 4, |path, _| truncate_to(path, 0), None));
    look(beside("opened empty", seed * 10 + 5, |path, _| {
        close(open(path, FileFlags { write: true, truncate: true, ..FileFlags::READ_ONLY })?)
    }, None));
    look(beside("moved and shorter", seed * 10 + 6, |path, other| {
        rename(path, other)?;
        truncate_to(other, 0)
    }, None));
    look(beside("linked and shorter", seed * 10 + 9, |path, other| {
        links::create(path, other)?;
        truncate_to(other, 0)
    }, None));
    look(beside("replaced", seed * 10 + 7, |path, other| {
        close(open(other, FileFlags { write: true, create: true, ..FileFlags::READ_ONLY })?)?;
        rename(other, path)
    }, None));
    #[cfg(target_arch = "x86_64")]
    look(beside("removed", seed * 10 + 8, |path, _| shm::unlink(path), None));
    for (case, name) in [
        #[cfg(target_arch = "x86_64")]
        (write_while_removed as fn() -> Result<(), String>, "gone"),
        (write_after_removal, "again"),
        (write_after_other_spelling, "again"),
        (write_after_replacement, "again"),
        #[cfg(target_arch = "x86_64")]
        (read_beside_unlink, "unread"),
        #[cfg(target_arch = "x86_64")]
        (read_beside_replacement, "unread"),
        (read_after_removal, "unread"),
        (read_after_replacement, "unread"),
        (write_after_rename, "moved"),
        (write_after_new_spelling, "a.txt"),
        (write_across_removal, "across"),
    ] {
        look(case().map_err(|e| format!("{name}: {e}")));
        for name in [name, "rest"] { let _ = delete(&format!("{MOUNT}/{name}")); }
    }
    wrong
}

/// Overwriting whole sectors in place changes neither size nor place of a
/// file, but its time. A time that somebody sets afterwards stays.
fn time_of_overwritten() -> Result<(), String> {
    let path = format!("{MOUNT}/time");
    let step = |what: &'static str| move |e: FsError| format!("{what}: {e:?}");
    let write = |fd, at, byte: u8| write_back_at(fd, at, &[byte; 512]).map_err(step("writing")).map(|_| ());
    let now = |path: &str| stat(path).map(|s| (s.times.mtime, s.size)).map_err(step("stat"));
    const OLD: u32 = 1_000_000_000;
    let age = |path: &str| {
        let found = stat(path).map_err(step("stat"))?;
        let change = crate::fs::timestamps::TimeUpdate { atime: None, mtime: Some((OLD, 0)) };
        set_times(path, change, (found.uid, found.gid, found.mode)).map_err(step("setting the time")).map(|_| ())
    };
    let options = FileFlags { write: true, create: true, ..FileFlags::READ_ONLY };
    let fd = open(&path, options).map_err(step("open"))?;
    (0..8).try_for_each(|at| write(fd, at * 512, 5))?;
    close(fd).map_err(step("close"))?;
    age(&path)?;
    if now(&path)? != (OLD, 4096) { return Err(format!("the old time was not set: {:?}", now(&path)?)); }

    let fd = open(&path, FileFlags { write: true, ..FileFlags::READ_ONLY }).map_err(step("open again"))?;
    write(fd, 512, 6)?;
    // While it is still open, and in the entry on the disk.
    let (open_time, size) = now(&path)?;
    if open_time <= OLD || size != 4096 { return Err(format!("time {open_time}, size {size} after overwriting")); }
    age(&path)?;
    write(fd, 1024, 7)?;
    fdatasync(fd).map_err(step("fdatasync"))?;
    close(fd).map_err(step("close"))?;
    if now(&path)?.0 <= OLD { return Err(String::from("closing lost the time after fdatasync")); }

    let fd = open(&path, FileFlags { write: true, ..FileFlags::READ_ONLY }).map_err(step("open again"))?;
    write(fd, 1536, 8)?;
    age(&path)?;
    close(fd).map_err(step("close"))?;
    if now(&path)?.0 != OLD { return Err(String::from("closing replaced the time that was set")); }
    let data = content(&path).map_err(step("reading"))?;
    let expected = [5, 6, 7, 8, 5, 5, 5, 5];
    if data.len() != 4096 || data.chunks(512).zip(expected).any(|(part, byte)| part.iter().any(|&b| b != byte)) {
        return Err(String::from("wrong content"));
    }
    delete(&path).map_err(step("delete"))?;

    // Overwriting and growing a file shortly after the last change is seen.
    let mut last = (0, 0);
    for round in 0..6 {
        let fd = open(&path, FileFlags { write: true, create: true, ..FileFlags::READ_ONLY }).map_err(step("open"))?;
        write(fd, if round % 2 == 0 { round * 512 } else { 0 }, round as u8)?;
        close(fd).map_err(step("close"))?;
        let times = stat(&path).map_err(step("stat"))?.times;
        if (times.mtime, times.mtime_nsec) <= last { return Err(format!("change {round}: {times:?} after {last:?}")); }
        last = (times.mtime, times.mtime_nsec);
        let listed = read_dir(MOUNT).map_err(step("listing"))?;
        if !listed.iter().any(|e| e.name == "time" && (e.mtime, e.mtime_nsec) == last) {
            return Err(format!("change {round}: the list of the folder has another time than {last:?}"));
        }
        let start = crate::time::wall_clock_unix_ms();
        while crate::time::wall_clock_unix_ms() < start + 20 { core::hint::spin_loop(); }
    }
    // The entry on the disk has the same time, and its checksum is right.
    unmount().map_err(step("unmount"))?;
    crate::fs::blockcache::invalidate_disk(DISK);
    mount().map_err(step("mount again"))?;
    let times = stat(&path).map_err(step("stat after mounting"))?.times;
    if (times.mtime, times.mtime_nsec) != last { return Err(format!("{times:?} after mounting again, before {last:?}")); }
    delete(&path).map_err(step("delete"))
}

pub(crate) fn test(ctx: &mut TestContext) {
    let time = on_test_volume(time_of_overwritten);
    if let Some(Err(e)) = &time { crate::serial_println!("    time of an overwritten file: {}", e); }
    ctx.expect_true(matches!(time, Some(Ok(()))), "overwriting in place updates the time of a file");
    let wrong = on_test_volume(|| {
        let mut wrong: usize = (1..=4).map(overwriting).sum();
        if wrong != 0 { return wrong; }
        for seed in 1..=60 {
            if let Err(e) = round(seed).and_then(|_| append_round(seed)) {
                crate::serial_println!("    several writers, round {}: {}", seed, e);
                wrong += 1;
                if wrong == 6 { break; }
            }
        }
        wrong
    });
    ctx.expect_true(wrong.is_some(), "the test volume is mounted");
    ctx.expect_eq(wrong.unwrap_or(0), 0, "no writer changes what another one has written");
}
