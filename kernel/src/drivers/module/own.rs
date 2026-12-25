//! Drivers that the owner of this computer built and installed. They start with
//! the system, after all others, and only on the kernel they were built for.
//! `drivers/module/trial.rs` keeps a faulty one from stopping every start.
//!
//! Files in anyOS may be changed by everyone unless their mode says otherwise.
//! So the kernel writes these itself and trusts them only if they belong to the
//! administrator and nobody else can change them.
use super::{live, services};
use crate::{
    crypto::sha256::sha256_hex,
    fs::{file::{FileFlags, FileType}, vfs},
    sync::{mutex::Mutex, spinlock::Spinlock},
};
use alloc::{format, string::String, vec::Vec};
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use live::{EINVAL, EIO, ENOENT};

#[path = "../../../../drivers/module/trial.rs"]
mod trial;
use trial::{Entry, Outcome, State};

const FOLDER: &str = "/System/Drivers/dev";
const LIST: &str = "/System/Drivers/dev/list";
const SHIPPED: &str = "/System/Drivers/modules";
/// Only the owner, root, may do anything.
const MODE: u16 = 0xf00;
const EEXIST: i32 = -17;
const MOST: usize = 32;
/// The system has to run this long after somebody has signed in, or without.
const PROVED_MS: u32 = 60_000;
const PROVED_ALONE_MS: u32 = 600_000;

struct Driver {
    entry: Entry,
    /// This very file was started with the system.
    started: bool,
    /// Why it was not started, although it is on.
    skipped: String,
    /// The computer cannot sleep while it runs.
    awake: bool,
}
/// None until the list was read.
static DRIVERS: Mutex<Option<Vec<Driver>>> = Mutex::new(None);
/// When somebody signed in, 0 for not yet.
static SIGNED_IN: AtomicU32 = AtomicU32::new(0);

fn now() -> u32 {
    (services::ak_time_ns() / 1_000_000) as u32
}
pub fn signed_in() {
    let _ = SIGNED_IN.compare_exchange(0, now().max(1), Relaxed, Relaxed);
}
fn path(name: &str) -> String {
    format!("{FOLDER}/{name}.mod")
}

fn protected(path: &str, kind: FileType) -> bool {
    let plain = vfs::lstat(path).is_ok_and(|s| !s.is_symlink && s.file_type == kind);
    plain && vfs::get_permissions(path).is_ok_and(|(uid, _, mode)| uid == 0 && mode & 0xff == 0)
}
fn read(path: &str) -> Option<Vec<u8>> {
    if !protected(FOLDER, FileType::Directory) || !protected(path, FileType::Regular) {
        return None;
    }
    vfs::read_file_to_vec(path).ok()
}
/// True once it is on the disk.
fn write(path: &str, data: &[u8]) -> bool {
    let _internal = vfs::enter::Internal::begin();
    if vfs::lstat(FOLDER).is_err() {
        let made = vfs::mkdir(FOLDER).is_ok() && vfs::set_owner(FOLDER, 0, 0).is_ok();
        if !made || vfs::set_mode(FOLDER, MODE).is_err() {
            return false;
        }
    }
    if !protected(FOLDER, FileType::Directory) {
        return false;
    }
    let Ok(fd) = vfs::open(path, FileFlags::CREATE_WRITE) else { return false };
    let mut rest = data;
    while !rest.is_empty() {
        match vfs::write(fd, rest) {
            Ok(n) if n > 0 => rest = &rest[n.min(rest.len())..],
            _ => break,
        }
    }
    let closed = vfs::close(fd).is_ok();
    let owned = vfs::set_owner(path, 0, 0).is_ok() && vfs::set_mode(path, MODE).is_ok();
    if !rest.is_empty() || !closed || !owned {
        return false;
    }
    vfs::sync_all();
    read(path).is_some_and(|found| found == data)
}
fn save(drivers: &[Driver]) -> bool {
    let list: Vec<Entry> = drivers.iter().map(|d| d.entry.clone()).collect();
    write(LIST, trial::text(&list).as_bytes())
}

fn with<T>(run: impl FnOnce(&mut Vec<Driver>) -> T) -> T {
    let mut drivers = DRIVERS.lock();
    let drivers = drivers.get_or_insert_with(|| {
        let mut list = read(LIST).map_or(Vec::new(), |data| trial::parse(&String::from_utf8_lossy(&data)));
        let changed = trial::after_start(&mut list);
        let new = |entry| Driver { entry, started: false, skipped: String::new(), awake: false };
        let drivers: Vec<Driver> = list.into_iter().map(new).collect();
        if changed {
            save(&drivers);
        }
        drivers
    });
    run(drivers)
}

/// Whether there is something to start.
pub(super) fn any() -> bool {
    vfs::lstat(LIST).is_ok() && with(|drivers| drivers.iter().any(|d| d.entry.state == State::On))
}

/// Runs before the first process exists, so nobody changes the files.
pub(super) fn start(shipped: &[&str]) {
    let trying = with(|drivers| {
        let mut files = Vec::new();
        for driver in drivers.iter_mut() {
            let content = read(&path(&driver.entry.name));
            driver.awake = content.as_ref().is_some_and(|f| !sleeps(f));
            if driver.entry.state != State::On {
                continue;
            }
            let name = &driver.entry.name;
            let file = content.filter(|f| sha256_hex(f)[..] == *driver.entry.sum.as_bytes());
            let why = match file {
                _ if taken(name) || shipped.contains(&name.as_str()) => "A driver of anyOS has the same name".into(),
                None => "Its file was changed or is missing. Install it again".into(),
                Some(file) => match check(&file) {
                    Ok(()) => {
                        files.push((name.clone(), file));
                        driver.entry.state = State::Trial;
                        continue;
                    }
                    Err(why) => why,
                },
            };
            crate::serial_println!("Module {}: not loaded, {}", name, why);
            driver.skipped = why;
        }
        // Without the mark on the disk a crash would repeat at every start.
        if !files.is_empty() && !save(drivers) {
            crate::serial_println!("Module: own drivers are not loaded, the disk cannot be written");
            for driver in drivers.iter_mut().filter(|d| d.entry.state == State::Trial) {
                driver.entry.state = State::On;
                driver.skipped = "The disk could not be written".into();
            }
            files.clear();
        }
        for (name, _) in &files {
            drivers.iter_mut().filter(|d| d.entry.name == *name).for_each(|d| d.started = true);
        }
        files
    });
    if trying.is_empty() {
        return;
    }
    for (name, file) in &trying {
        crate::serial_println!("Module {}: starting, installed by the owner of this computer", name);
        live::start_own(name, file);
    }
    static NOTHING: () = ();
    if !services::thread(watch, &NOTHING) {
        crate::serial_println!("Module: no thread to watch own drivers");
    }
}

/// The kernel commit in the driver has to be the running one. A kernel built
/// from changed sources names a checksum of them, too.
fn check(file: &[u8]) -> Result<(), String> {
    let source = crate::boot::SOURCE;
    let kernel = super::kernel_of(file)?;
    match kernel.as_str() {
        _ if source.is_empty() => Err("The sources of this anyOS are unknown".into()),
        "" => Err("It does not name the anyOS it was built for".into()),
        kernel if kernel != source => Err("It was built for another version of anyOS. Build and install it again".into()),
        _ => Ok(()),
    }
}
/// A module names every service that it uses.
fn sleeps(file: &[u8]) -> bool {
    file.windows(10).any(|w| w == b"\0ak_power\0")
}
fn taken(name: &str) -> bool {
    vfs::lstat(&format!("{SHIPPED}/{name}.mod")).is_ok()
}

fn outcome(name: &str) -> Outcome {
    match live::outcome(name) {
        Some(("running", _)) => Outcome::Running,
        Some(("starting", _)) => Outcome::Starting,
        Some((_, why)) => Outcome::Failed(why),
        None => Outcome::Failed("It could not be loaded".into()),
    }
}
/// A driver of the owner has set up this device. Not every such driver names
/// its card for the sleep of the computer. Which of several drivers did it is
/// not known, so all of them have to run.
pub(crate) fn serves(at: (u8, u8, u8)) -> bool {
    services::power::touched_by_own(at)
        && with(|drivers| {
            let mut started = drivers.iter().filter(|d| d.started);
            started.all(|d| !matches!(outcome(&d.entry.name), Outcome::Failed(_)))
        })
}
fn finish(drivers: &mut [Driver], leaving: bool) {
    let mut changed = false;
    for driver in drivers.iter_mut().filter(|d| d.entry.state == State::Trial) {
        let outcome = outcome(&driver.entry.name);
        trial::finish(&mut driver.entry, outcome, leaving);
        changed = true;
        if driver.entry.state == State::Blocked {
            crate::serial_println!("Module {}: blocked, {}", driver.entry.name, driver.entry.why);
        }
    }
    if changed {
        save(drivers);
    }
}

/// Ends the trial once the system has proved to work.
fn watch(_: usize) {
    loop {
        services::ak_sleep_us(1_000_000);
        let since = SIGNED_IN.load(Relaxed);
        let proved = since != 0 && now().wrapping_sub(since) >= PROVED_MS;
        if proved || now() >= PROVED_ALONE_MS {
            break;
        }
    }
    with(|drivers| finish(drivers, false));
    crate::serial_println!("Module: the system runs with its own drivers");
}

/// An orderly shutdown is no crash. Runs while the other processors do.
pub fn leaving() {
    if let Some(Some(drivers)) = DRIVERS.try_lock().as_deref_mut() {
        finish(drivers, true);
    }
}

// ---- what own drivers print ----

const LOG: usize = 64 << 10;
/// "NAME, tab, milliseconds, tab, text" in every line. The kernel log is short
/// and also holds everything else.
struct Log {
    bytes: [u8; LOG],
    /// Since the start of the system, the end wraps around.
    written: usize,
}
static PRINTED: Spinlock<Log> = Spinlock::new(Log { bytes: [0; LOG], written: 0 });
/// Own drivers are loaded last, so they lie behind this address.
static BEHIND: AtomicU64 = AtomicU64::new(u64::MAX);

pub(super) fn loaded_at(base: u64) {
    BEHIND.fetch_min(base, Relaxed);
}
/// `name` is the text in the driver itself. Also runs in interrupts.
pub(super) fn record(name: &str, text: &str) {
    if (name.as_ptr() as u64) < BEHIND.load(Relaxed) {
        return;
    }
    let mut line = Line(PRINTED.lock());
    let _ = core::fmt::write(&mut line, format_args!("{}\t{}\t", name, now()));
    for part in text.trim_end().split('\n') {
        let _ = core::fmt::write(&mut line, format_args!("{} ", part));
    }
    let _ = core::fmt::write(&mut line, format_args!("\n"));
}
struct Line<'a>(crate::sync::spinlock::SpinlockGuard<'a, Log>);
impl core::fmt::Write for Line<'_> {
    fn write_str(&mut self, text: &str) -> core::fmt::Result {
        for &byte in text.as_bytes() {
            let at = self.0.written % LOG;
            self.0.bytes[at] = byte;
            self.0.written = self.0.written.wrapping_add(1);
        }
        Ok(())
    }
}
/// The last lines of one driver that fit: milliseconds, tab, text.
pub fn printed(name: &str, room: usize) -> String {
    let mut bytes = alloc::vec![0u8; LOG];
    let written = {
        let log = PRINTED.lock();
        bytes.copy_from_slice(&log.bytes);
        log.written
    };
    if written > LOG {
        bytes.rotate_left(written % LOG);
    } else {
        bytes.truncate(written);
    }
    let all = String::from_utf8_lossy(&bytes);
    let own = |line: &str| line.split_once('\t').filter(|(n, _)| *n == name).map(|(_, rest)| format!("{}\n", rest.trim_end()));
    let mut lines: Vec<String> = Vec::new();
    let mut size = 0;
    for line in all.lines().rev().filter_map(own) {
        size += line.len();
        if size > room {
            break;
        }
        lines.push(line);
    }
    lines.reverse();
    lines.concat()
}

// ---- requests of the administrator ----

/// It starts with the next start of the system.
pub fn install(name: &str, file: &[u8]) -> Result<(), (i32, String)> {
    if !trial::valid(name) {
        return Err((EINVAL, "The name may only have letters, digits and hyphens".into()));
    }
    if taken(name) || super::shipped().iter().any(|n| n == name) {
        return Err((EEXIST, "A driver of anyOS has the same name".into()));
    }
    check(file).map_err(|why| (EINVAL, why))?;
    let sum = String::from_utf8_lossy(&sha256_hex(file)).into_owned();
    let disk = || (EIO, String::from("The disk could not be written"));
    with(|drivers| {
        let known = drivers.iter().any(|d| d.entry.name == name);
        if !known && drivers.len() >= MOST {
            return Err((EINVAL, "Too many drivers are installed".into()));
        }
        if !write(&path(name), file) {
            return Err(disk());
        }
        let before = drivers.iter().position(|d| d.entry.name == name).map(|i| drivers.remove(i));
        let entry = Entry { name: name.into(), sum, state: State::On, why: String::new() };
        drivers.push(Driver { entry, started: false, skipped: String::new(), awake: !sleeps(file) });
        if save(drivers) {
            return Ok(());
        }
        // As on the disk. The start notices that the file is another one.
        drivers.pop();
        drivers.extend(before);
        Err(disk())
    })
}

/// One that runs stays until the next start of the system.
pub fn remove(name: &str) -> i32 {
    with(|drivers| {
        let Some(at) = drivers.iter().position(|d| d.entry.name == name) else { return ENOENT };
        let driver = drivers.remove(at);
        if !save(drivers) {
            drivers.insert(at, driver);
            return EIO;
        }
        let _internal = vfs::enter::Internal::begin();
        let _ = vfs::delete(&path(name));
        vfs::sync_all();
        0
    })
}

/// Name, state and reason of each, separated by tabs.
pub fn list() -> String {
    let line = |d: &Driver| {
        let (state, why) = match d.entry.state {
            State::Blocked => ("blocked", d.entry.why.clone()),
            _ if d.started => live::outcome(&d.entry.name).unwrap_or(("waiting", String::new())),
            _ if !d.skipped.is_empty() => ("skipped", d.skipped.clone()),
            _ => ("waiting", String::new()),
        };
        format!("{}\t{}\t{}\t{}\n", d.entry.name, state, why, if d.awake { "awake" } else { "" })
    };
    with(|drivers| drivers.iter().map(line).collect())
}
