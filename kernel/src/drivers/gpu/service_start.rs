//! Starts the graphics service when the first program wants Vulkan, see
//! docs/graphics-api.md. After an error the next program starts it again. It
//! needs memory, so it ends when no program has used it for a while.
//!
//! Each card has a service of its own, so in a notebook the desktop draws on the
//! card with the screen while a game uses the faster one.
//!
//! A thread of the kernel starts it. So it has the rights of the system and not
//! those of the program that asked, and does not end with that program.
use super::{
    adapters,
    routing::choice::{listed, rank, Card, Wish},
    service, wishes,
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

/// A card and the description of its Vulkan driver. Two cards may share a driver.
type Choice = (Option<Card>, String);
/// What a service works for: a card, or `None` for the processor.
type Target = Option<Choice>;
/// Time of the last failure of the one for the processor, zero for none.
static FAILED: AtomicU32 = AtomicU32::new(0);
/// Those with which the service did not work. Until the next start another card
/// draws, or else the processor.
static BROKEN: Spinlock<Vec<Choice>> = Spinlock::new(Vec::new());

/// From the decision to start a service until its process is gone
struct Start {
    target: Target,
    /// A thread takes care of it.
    watched: bool,
    /// First thread of a service for a card, zero until it runs
    tid: u32,
    /// Its end is decided. Until then it stays here for `only_card` and for
    /// calls from the service itself, but it may not register any more.
    cancelled: bool,
}
static STARTS: Spinlock<Vec<Start>> = Spinlock::new(Vec::new());
/// Programs and the service that has told them about its card. `None` is the processor.
static ASKED: Spinlock<Vec<(u64, Option<u32>)>> = Spinlock::new(Vec::new());

/// Whether this service may still register its first thread.
pub fn is_ours(tid: u32) -> bool {
    tid != 0 && STARTS.lock().iter().any(|s| s.tid == tid && !s.cancelled)
}

/// Bus, device and function of the only card that the calling program may see: each
/// service gets the one that was chosen for it. None for every other program.
#[cfg(target_arch = "x86_64")]
pub fn only_card() -> Option<(u8, u8, u8)> {
    let first = part_of()?;
    let bdf = STARTS.lock().iter().find(|s| s.tid == first)?.target.as_ref()?.0?.bdf;
    Some(((bdf >> 8) as u8, (bdf >> 3) as u8 & 31, bdf as u8 & 7))
}

/// Called under the lock of the services, paired with the registration check.
pub(super) fn stop_registration(tid: u32) {
    if let Some(start) = STARTS.lock().iter_mut().find(|s| tid != 0 && s.tid == tid) {
        start.cancelled = true;
    }
}

/// The program has ended.
pub(super) fn forget(owner: u64) {
    ASKED.lock().retain(|(o, _)| *o != owner);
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

/// First thread of the service for a card that the calling program is, or that has
/// started it. Its driver may look for a card, and would wait for itself.
fn part_of() -> Option<u32> {
    #[cfg(target_arch = "x86_64")]
    {
        let all: Vec<u32> = STARTS.lock().iter().map(|s| s.tid).filter(|tid| *tid != 0).collect();
        return all.into_iter().find(|first| crate::syscall::windows::is_or_was_started_by(*first));
    }
    #[cfg(not(target_arch = "x86_64"))]
    None
}

/// The service for the calling program, after starting it if necessary. A program
/// that uses one stays with it. Otherwise the card is chosen now.
pub fn ready() -> Option<Option<u32>> {
    if part_of().is_some() {
        return None;
    }
    let owner = adapters::owner();
    if let Some(program) = service::used_by(owner) {
        return Some(program);
    }
    let start = hal::timer_current_ticks();
    loop {
        let target = target(owner);
        // While this one starts there is nothing new to choose.
        loop {
            if let Some(program) = running(&target) {
                asked(owner, program, &target);
                return Some(program);
            }
            let failed = FAILED.load(Ordering::Acquire);
            if (target.is_none() && failed != 0 && since(failed) < ticks(PAUSE_MS))
                || since(start) >= ticks(PATIENCE_MS)
                || scheduler::user_retirement_requested()
            {
                return None;
            }
            if !STARTS.lock().iter().any(|s| s.target == target) {
                break;
            }
            pause(5);
        }
        // It may have failed in between, then it is another one now.
        if self::target(owner) == target && !begin(target) {
            FAILED.store(hal::timer_current_ticks().max(1), Ordering::Release);
            return None;
        }
    }
}

/// The service that has told the calling program about its card, so that it opens an
/// instance there even if the user chooses another one in between.
pub fn told() -> Option<Option<u32>> {
    let owner = adapters::owner();
    let program = ASKED.lock().iter().find(|(o, _)| *o == owner).map(|(_, program)| *program);
    program.filter(|p| service::caps(*p).is_some()).or_else(ready)
}

fn asked(owner: u64, program: Option<u32>, target: &Target) {
    let new = {
        let mut all = ASKED.lock();
        let new = !all.contains(&(owner, program));
        all.retain(|(o, _)| *o != owner);
        all.push((owner, program));
        new
    };
    super::register_3d_owner(owner);
    if let Some(Card { bdf, .. }) = target.as_ref().and_then(|t| t.0).filter(|_| new) {
        let (tid, slot) = (scheduler::current_tid(), bdf >> 3 & 31);
        crate::serial_println!("[OK] Graphics service: T{} uses the card {:02x}:{:02x}.{}", tid, bdf >> 8, slot, bdf & 7);
    }
}

/// Whether the service works on a graphics card. Starts it only for a card, so
/// without one nobody waits.
pub fn on_a_card() -> Option<Option<u32>> {
    // If that one fails, `ready` may give the one for the processor.
    target(adapters::owner())?;
    ready().filter(Option::is_some)
}

/// See `service::card_generation`, for the card of the calling program. Starts nothing.
pub fn generation() -> u64 {
    let owner = adapters::owner();
    let asked = ASKED.lock().iter().find(|(o, _)| *o == owner).map(|(_, program)| *program);
    let program = service::used_by(owner).or(asked).or_else(|| running(&target(owner)));
    service::card_generation(program.flatten())
}

/// The service for this target if it works
fn running(target: &Target) -> Option<Option<u32>> {
    let program = match target {
        None => None,
        Some(_) => Some(STARTS.lock().iter().find(|s| s.target == *target && s.tid != 0 && !s.cancelled)?.tid),
    };
    service::caps(program).map(|_| program)
}

/// Start a service unless somebody has done so. False: not possible.
fn begin(target: Target) -> bool {
    if target.is_none() && !native_path(FILE) {
        return false;
    }
    {
        let mut all = STARTS.lock();
        if all.iter().any(|s| s.target == target) {
            return true;
        }
        all.push(Start { target: target.clone(), watched: false, tid: 0, cancelled: false });
    }
    let started = scheduler::spawn(watch, 100, "graphics-start") != 0;
    if !started {
        STARTS.lock().retain(|s| s.target != target);
    }
    started
}

/// What draws for the program with this address space: the card of the desktop is the
/// one with the screen, and that of other programs the one that the user wants.
fn target(owner: u64) -> Target {
    let screen = adapters::is_desktop().then(adapters::screen).flatten().map(Wish::Card);
    cards(screen.unwrap_or_else(|| wishes::of(owner))).into_iter().next()
}

/// The cards with the driver of their maker that work, the one to use first, each with
/// the description of its Vulkan driver. That has the name for Windows programs.
fn cards(wish: Wish) -> Vec<Choice> {
    use crate::fs::{permissions::PERM_MODIFY, vfs};
    if !native_path(FOR_WINDOWS) || !native_path(RUNNING) {
        return Vec::new();
    }
    // Only the system may say which file runs with its rights.
    let Ok((owner, _, mode)) = vfs::get_permissions(RUNNING) else { return Vec::new() };
    let others = PERM_MODIFY | PERM_MODIFY << 4;
    if owner != 0 || mode & others != 0 {
        // Programs ask often, and without this the processor would draw unnoticed.
        static TOLD: AtomicBool = AtomicBool::new(false);
        if !TOLD.swap(true, Ordering::Relaxed) {
            crate::serial_println!("[WARN] Graphics service: others may change {}, so the card is not used", RUNNING);
        }
        return Vec::new();
    }
    let text = vfs::read_file_to_vec(RUNNING).ok().and_then(|data| String::from_utf8(data).ok()).unwrap_or_default();
    let mut cards = listed(&text);
    cards.retain(|(_, path)| !path.is_empty() && !path.contains('"'));
    // The order of the file decides between equal cards.
    cards.sort_by_key(|(card, _)| core::cmp::Reverse(rank(*card, wish)));
    cards.into_iter().map(|(card, path)| (card, for_windows(path))).filter(|choice| !BROKEN.lock().contains(choice)).collect()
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

/// Run one service until it ends. True if it has worked.
fn run(target: &Target) -> bool {
    let started = if let Some((_, driver)) = target {
        crate::serial_println!("[OK] Graphics service: starts with the Windows driver {}", driver);
        loader::load_windows_suspended(FOR_WINDOWS, "graphics-service", driver)
    } else {
        crate::serial_println!("[OK] Graphics service: the processor draws");
        loader::load_and_run_linux_with_args(FILE, "graphics-service", "")
    };
    let worked = match started {
        Ok(tid) => {
            // It may see only its card, so that is settled before its first instruction.
            if target.is_some() {
                STARTS.lock().iter_mut().filter(|s| s.target == *target).for_each(|s| s.tid = tid);
                scheduler::frost::suspend(scheduler::frost::Scope::Thread(tid), false);
            }
            follow(tid, target.as_ref())
        }
        Err(why) => {
            crate::serial_println!("[WARN] Graphics service: cannot be started, {}", why);
            false
        }
    };
    if let Some(choice) = target.as_ref().filter(|_| !worked) {
        crate::serial_println!("[WARN] Graphics service: the Windows driver does not work: {}", choice.1);
        BROKEN.lock().push(choice.clone());
    }
    worked
}

extern "C" fn watch() {
    // Each thread takes one of those that wait for it.
    let target = STARTS.lock().iter_mut().find(|s| !s.watched).map(|s| {
        s.watched = true;
        s.target.clone()
    });
    if let Some(target) = target {
        let worked = run(&target);
        if target.is_none() {
            let now = if worked { 0 } else { hal::timer_current_ticks().max(1) };
            FAILED.store(now, Ordering::Release);
        }
        STARTS.lock().retain(|s| s.target != target);
    }
    scheduler::exit_current(0);
}

/// Returns when its process has ended, with whether it had worked. Then the
/// next program may start it at once, otherwise only after a pause. An unused
/// one ends at once if its card has no driver any more.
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
            let gone = || driver.is_some_and(|d| !cards(Wish::Performance).contains(d));
            if since(used) >= ticks(limit) || (worked && gone()) {
                done = service::retire(tid, windows, starting);
            }
        }
        pause(if done || !worked { 10 } else { 500 });
    }
}
