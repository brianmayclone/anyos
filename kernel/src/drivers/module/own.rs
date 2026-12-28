//! Drivers that the owner of this computer built and installed. They start with
//! the system, after all others, and only on the kernel they were built for.
//! `store` keeps a faulty one from stopping every start.
use super::{live, services, store::{self, trial, Kept, Refused, Rules, State, Store}};
use crate::{
    fs::vfs,
    sync::spinlock::Spinlock,
};
use alloc::{format, string::String, vec::Vec};
use core::sync::atomic::{AtomicU64, Ordering::Relaxed};
use live::{EINVAL, EIO};
use store::now;

const SHIPPED: &str = "/System/Drivers/modules";
const EEXIST: i32 = -17;

static OWN: Store = Store::new(Rules {
    folder: "/System/Drivers/dev",
    list: "/System/Drivers/dev/list",
    parse: |text| {
        let mut list = trial::parse(text);
        list.retain(|e| e.state != State::Offered);
        Kept { list, stops: 0 }
    },
    text: |kept| trial::text(&kept.list),
    judge: |kept| trial::after_start(&mut kept.list),
    check: |_, file| check(file),
    begin: live::start_own,
    from: "installed by the owner of this computer",
    proved: "its own drivers",
});

pub fn signed_in() {
    store::signed_in();
}

/// Whether there is something to start.
pub(super) fn any() -> bool {
    OWN.any()
}

/// Runs before the first process exists, so nobody changes the files.
pub(super) fn start(shipped: &[&str]) {
    OWN.start(|name| taken(name) || shipped.contains(&name));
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
/// A driver of anyOS has this name.
pub(super) fn taken(name: &str) -> bool {
    vfs::lstat(&format!("{SHIPPED}/{name}.mod")).is_ok()
}

/// A driver that anyOS did not bring has set up this device. Not every such
/// driver names its card for the sleep of the computer. Which of several drivers
/// did it is not known, so all of them have to run.
pub(crate) fn serves(at: (u8, u8, u8)) -> bool {
    #[cfg(feature = "kept-drivers")]
    let sound = || super::stay::sound() && OWN.sound();
    #[cfg(not(feature = "kept-drivers"))]
    let sound = || OWN.sound();
    if services::power::touched_by_own(at) && sound() {
        return true;
    }
    // One with a permission has exactly this device.
    #[cfg(feature = "signed-drivers")]
    return super::signed::user(at).is_some_and(|name| matches!(live::outcome(&name), Some(("running", _))));
    #[cfg(not(feature = "signed-drivers"))]
    false
}

pub fn leaving() {
    OWN.leaving();
    #[cfg(feature = "kept-drivers")]
    super::stay::leaving();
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
    OWN.add(name, file, State::On).map_err(|refused| match refused {
        Refused::Full => (EINVAL, "Too many drivers are installed".into()),
        Refused::Disk => (EIO, "The disk could not be written".into()),
        Refused::Unreadable => (EIO, "The list of installed drivers cannot be read".into()),
    })
}

/// One that runs stays until the next start of the system.
pub fn remove(name: &str) -> i32 {
    OWN.remove(name)
}

/// A driver with this name belongs to anyOS or to the owner.
#[cfg(feature = "signed-drivers")]
pub(super) fn known(name: &str) -> bool {
    taken(name) || super::shipped().iter().any(|n| n == name) || OWN.has(name)
}

/// Name, state and reason of each, separated by tabs.
pub fn list() -> String {
    let line = |(name, state, why, awake): store::Line| format!("{name}\t{state}\t{why}\t{}\n", if awake { "awake" } else { "" });
    OWN.lines().into_iter().map(line).collect()
}
