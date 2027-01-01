//! Starts the graphics service when the first program wants Vulkan, see
//! docs/graphics-api.md. After an error the next program starts it again. It
//! needs memory, so it ends when no program has used it for a while.
//!
//! A thread of the kernel starts it. So it has the rights of the system and not
//! those of the program that asked, and does not end with that program.
use super::{
    adapters,
    routing::choice::{listed, rank, Card},
    service,
};
use crate::{
    arch::hal,
    fs::vfs::tmpfs::native_path,
    memory::{heap, physical, FRAME_SIZE},
    sync::spinlock::Spinlock,
    task::{loader, scheduler},
};
use alloc::{string::String, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

const FILE: &str = "/System/bin/graphics-service";
/// The same for Vulkan drivers that are made for Windows.
const FOR_WINDOWS: &str = "/System/bin/graphics-service.exe";
/// What the running Windows graphics drivers bring along, written by the driver
/// manager at every start. `card=` begins each card, the line `vulkan=` names the
/// description of its Vulkan driver.
const RUNNING: &str = "/System/Drivers/nt.running";
/// How long a program waits for the start.
const PATIENCE_MS: u32 = 15_000;
/// After a failure programs get their answer at once for this long.
const PAUSE_MS: u32 = 10_000;
/// Loading a card driver may take longer than one caller waits.
const DRIVER_START_MS: u32 = 30_000;
const UNUSED_MS: u32 = 120_000;
const STILL_RUNS: [u32; 2] = [u32::MAX - 1, u32::MAX - 2];

/// From the decision to start it until its process is gone.
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Time of the last failure, zero for none.
static FAILED: AtomicU32 = AtomicU32::new(0);
/// A card and the description of its Vulkan driver. Two cards may share a driver.
type Choice = (Option<Card>, String);
/// Those with which the service did not work. Until the next start another card
/// draws, or else the processor.
static BROKEN: Spinlock<Vec<Choice>> = Spinlock::new(Vec::new());
/// The card of the service that runs now
static CARD: Spinlock<Option<Card>> = Spinlock::new(None);
/// First thread of the service that runs now.
static STARTED: AtomicU32 = AtomicU32::new(0);

// While termination is pending keep STARTED for only_card() and for
// detecting calls from the service itself. Block just its registration.
static CANCELLED: AtomicBool = AtomicBool::new(false);

/// Whether this service may still register its first thread.
pub fn is_ours(tid: u32) -> bool {
    tid != 0 && STARTED.load(Ordering::Acquire) == tid && !CANCELLED.load(Ordering::Acquire)
}

/// Bus, device and function of the only card that the calling program may see: the
/// service gets the one that was chosen for it. None for every other program.
#[cfg(target_arch = "x86_64")]
pub fn only_card() -> Option<(u8, u8, u8)> {
    if !is_part_of_it() {
        return None;
    }
    let bdf = (*CARD.lock())?.bdf;
    Some(((bdf >> 8) as u8, (bdf >> 3) as u8 & 31, bdf as u8 & 7))
}

/// Called under the service lock, paired with the registration check.
pub(super) fn stop_registration(tid: u32) {
    if STARTED.load(Ordering::Acquire) == tid {
        CANCELLED.store(true, Ordering::Release);
    }
}

fn ticks(ms: u32) -> u32 {
    (ms as u64 * hal::timer_frequency_hz() / 1000) as u32
}
fn since(start: u32) -> u32 {
    hal::timer_current_ticks().wrapping_sub(start)
}
fn pause(ms: u32) {
    scheduler::sleep_until(hal::timer_current_ticks().wrapping_add(ticks(ms).max(1)));
}

/// Whether one more worker fits. Each has threads for all processors, and their
/// stacks are kernel memory, which everything else needs as well.
pub fn room() -> bool {
    const FREE: usize = 256 << 20;
    heap::heap_stats().0 <= heap::HEAP_MAX_SIZE / 2 && physical::free_frame_count() >= FREE / FRAME_SIZE
}

/// Whether the calling program is the service for a card or one that it has
/// started. Its driver may look for a card, and would wait for itself.
fn is_part_of_it() -> bool {
    #[cfg(target_arch = "x86_64")]
    return match STARTED.load(Ordering::Acquire) {
        0 => false,
        first => crate::syscall::windows::is_or_was_started_by(first),
    };
    #[cfg(not(target_arch = "x86_64"))]
    false
}

/// Whether the service works, after starting it if necessary.
pub fn ready() -> bool {
    if is_part_of_it() {
        return false;
    }
    let start = hal::timer_current_ticks();
    loop {
        if service::caps().is_some() {
            return true;
        }
        let failed = FAILED.load(Ordering::Acquire);
        if (failed != 0 && since(failed) < ticks(PAUSE_MS))
            || since(start) >= ticks(PATIENCE_MS)
            || scheduler::user_retirement_requested()
        {
            return false;
        }
        if !ACTIVE.swap(true, Ordering::AcqRel) {
            if !native_path(FILE) || scheduler::spawn(watch, 100, "graphics-start") == 0 {
                fail();
                return false;
            }
        }
        pause(5);
    }
}

/// Whether the service works on a graphics card. Starts it only for a card, so
/// without one nobody waits.
pub fn on_a_card() -> bool {
    // Set only while the one for a card runs. If that fails, `ready` may be the
    // answer of the one for the processor.
    windows_driver().is_some() && ready() && STARTED.load(Ordering::Acquire) != 0
}

fn fail() {
    FAILED.store(hal::timer_current_ticks().max(1), Ordering::Release);
    ACTIVE.store(false, Ordering::Release);
}

/// Description of the Vulkan driver of the card that draws for programs, with the
/// name that it has for Windows programs. In a notebook that is the faster card,
/// while the other one shows the picture.
fn windows_driver() -> Option<Choice> {
    use crate::fs::{permissions::PERM_MODIFY, vfs};
    if !native_path(FOR_WINDOWS) || !native_path(RUNNING) {
        return None;
    }
    // Only the system may say which file runs with its rights.
    let (owner, _, mode) = vfs::get_permissions(RUNNING).ok()?;
    let others = PERM_MODIFY | PERM_MODIFY << 4;
    if owner != 0 || mode & others != 0 {
        // Programs ask often, and without this the processor would draw unnoticed.
        static TOLD: AtomicBool = AtomicBool::new(false);
        if !TOLD.swap(true, Ordering::Relaxed) {
            crate::serial_println!("[WARN] Graphics service: others may change {}, so the card is not used", RUNNING);
        }
        return None;
    }
    let text = String::from_utf8(vfs::read_file_to_vec(RUNNING).ok()?).ok()?;
    let wanted = adapters::preferred();
    let mut cards = listed(&text);
    cards.retain(|(_, path)| !path.is_empty() && !path.contains('"'));
    // The order of the file decides between equal cards.
    cards.sort_by_key(|(card, _)| core::cmp::Reverse(rank(*card, wanted)));
    cards.into_iter().map(|(card, path)| (card, for_windows(path))).find(|choice| !BROKEN.lock().contains(choice))
}
fn for_windows(path: &str) -> String {
    // The service finds the driver beside it, with a backslash between them. In a
    // path of anyOS that is a letter like any other.
    #[cfg(target_arch = "x86_64")]
    if path.starts_with('/') {
        return crate::syscall::windows::native_to_dos_path(path);
    }
    String::from(path)
}

/// Start the service for a card, or else the one for the processor.
fn launch() -> Result<u32, &'static str> {
    while let Some(choice) = windows_driver() {
        let driver = &choice.1;
        *CARD.lock() = choice.0;
        crate::serial_println!("[OK] Graphics service: starts with the Windows driver {}", driver);
        // Nobody asks before it has loaded its driver, which takes longer than this.
        match loader::load_and_run_windows_with_args(FOR_WINDOWS, "graphics-service", driver) {
            Ok(tid) => {
                CANCELLED.store(false, Ordering::Release);
                STARTED.store(tid, Ordering::Release);
                let worked = follow(tid, Some(&choice));
                STARTED.store(0, Ordering::Release);
                if worked {
                    return Ok(0);
                }
            }
            Err(why) => crate::serial_println!("[WARN] Graphics service: cannot be started, {}", why),
        }
        crate::serial_println!("[WARN] Graphics service: the Windows driver does not work: {}", driver);
        BROKEN.lock().push(choice);
    }
    crate::serial_println!("[OK] Graphics service: the processor draws");
    loader::load_and_run_linux_with_args(FILE, "graphics-service", "")
}

extern "C" fn watch() {
    match launch() {
        // It has worked and ended.
        Ok(0) => {
            FAILED.store(0, Ordering::Release);
            ACTIVE.store(false, Ordering::Release);
        }
        Ok(tid) if follow(tid, None) => {
            FAILED.store(0, Ordering::Release);
            ACTIVE.store(false, Ordering::Release);
        }
        Ok(_) => fail(),
        Err(why) => {
            crate::serial_println!("[WARN] Graphics service: cannot be started, {}", why);
            fail();
        }
    }
    scheduler::exit_current(0);
}

/// Returns when its process has ended, with whether it had worked. Then the
/// next program may start it at once, otherwise only after a pause. An unused
/// one makes room for another card that is `driver` no longer.
fn follow(tid: u32, driver: Option<&Choice>) -> bool {
    let windows = driver.and_then(|_| scheduler::thread_page_directory(tid).map(|p| p.as_u64()));
    let mut used = hal::timer_current_ticks();
    let mut done = false;
    let mut worked = false;
    loop {
        if !STILL_RUNS.contains(&scheduler::try_waitpid(tid)) {
            return worked;
        }
        let busy = service::in_use(windows.map(|_| tid));
        worked |= busy.is_some();
        if busy == Some(true) {
            used = hal::timer_current_ticks();
        } else if !done {
            let starting = windows.is_some() && !worked;
            let limit = if starting { DRIVER_START_MS } else { UNUSED_MS };
            if since(used) >= ticks(limit) || (worked && windows_driver().as_ref() != driver) {
                done = service::retire(tid, windows, starting);
            }
        }
        pause(if done || !worked { 10 } else { 500 });
    }
}
