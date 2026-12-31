//! Starts the graphics service when the first program wants Vulkan, see
//! docs/graphics-api.md. After an error the next program starts it again. It
//! needs memory, so it ends when no program has used it for a while.
//!
//! A thread of the kernel starts it. So it has the rights of the system and not
//! those of the program that asked, and does not end with that program.
use super::service;
use crate::{
    arch::hal,
    fs::vfs::tmpfs::native_path,
    memory::{heap, physical, FRAME_SIZE},
    task::{loader, scheduler},
};
use alloc::string::String;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

const FILE: &str = "/System/bin/graphics-service";
/// The same for Vulkan drivers that are made for Windows.
const FOR_WINDOWS: &str = "/System/bin/graphics-service.exe";
/// What the running Windows graphics driver brings along, written by the
/// driver manager at every start. The line `vulkan=` names the description of
/// its Vulkan driver.
const RUNNING: &str = "/System/Drivers/nt.running";
/// How long a program waits for the start.
const PATIENCE_MS: u32 = 15_000;
/// After a failure programs get their answer at once for this long.
const PAUSE_MS: u32 = 10_000;
const UNUSED_MS: u32 = 120_000;
const STILL_RUNS: [u32; 2] = [u32::MAX - 1, u32::MAX - 2];

/// From the decision to start it until its process is gone.
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Time of the last failure, zero for none.
static FAILED: AtomicU32 = AtomicU32::new(0);
/// The one for Windows did not work. Then the processor draws until the next start.
static WITHOUT_WINDOWS: AtomicBool = AtomicBool::new(false);
/// First thread of the service that runs now.
static STARTED: AtomicU32 = AtomicU32::new(0);

/// Whether this thread is the first one of the service that was started here.
#[cfg(target_arch = "x86_64")]
pub fn is_ours(tid: u32) -> bool {
    tid != 0 && STARTED.load(Ordering::Acquire) == tid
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

/// Description of the Vulkan driver of a card with a Windows driver.
fn windows_driver() -> Option<String> {
    use crate::fs::{permissions::PERM_MODIFY, vfs};
    if WITHOUT_WINDOWS.load(Ordering::Acquire) || !native_path(FOR_WINDOWS) || !native_path(RUNNING) {
        return None;
    }
    // Only the system may say which file runs with its rights.
    let (owner, _, mode) = vfs::get_permissions(RUNNING).ok()?;
    let others = PERM_MODIFY | PERM_MODIFY << 4;
    if owner != 0 || mode & others != 0 {
        return None;
    }
    let text = String::from_utf8(vfs::read_file_to_vec(RUNNING).ok()?).ok()?;
    let path = text.lines().find_map(|l| l.strip_prefix("vulkan="))?.trim();
    (!path.is_empty() && !path.contains('"')).then(|| String::from(path))
}

/// Start the service for the card, or else the one for the processor.
fn launch() -> Result<u32, &'static str> {
    if let Some(driver) = windows_driver() {
        crate::serial_println!("[OK] Graphics service: starts with the Windows driver {}", driver);
        // Nobody asks before it has loaded its driver, which takes longer than this.
        match loader::load_and_run_windows_with_args(FOR_WINDOWS, "graphics-service", &driver) {
            Ok(tid) => {
                STARTED.store(tid, Ordering::Release);
                let worked = follow(tid);
                STARTED.store(0, Ordering::Release);
                if worked {
                    return Ok(0);
                }
            }
            Err(why) => crate::serial_println!("[WARN] Graphics service: cannot be started, {}", why),
        }
        WITHOUT_WINDOWS.store(true, Ordering::Release);
        crate::serial_println!("[WARN] Graphics service: the Windows driver does not work, the processor draws");
    }
    loader::load_and_run_linux_with_args(FILE, "graphics-service", "")
}

extern "C" fn watch() {
    match launch() {
        // It has worked and ended.
        Ok(0) => {
            FAILED.store(0, Ordering::Release);
            ACTIVE.store(false, Ordering::Release);
        }
        Ok(tid) if follow(tid) => {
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
/// next program may start it at once, otherwise only after a pause.
fn follow(tid: u32) -> bool {
    let mut used = hal::timer_current_ticks();
    let mut done = false;
    let mut worked = false;
    loop {
        if !STILL_RUNS.contains(&scheduler::try_waitpid(tid)) {
            return worked;
        }
        worked |= service::caps().is_some();
        if service::in_use() {
            used = hal::timer_current_ticks();
        } else if !done && since(used) >= ticks(UNUSED_MS) && service::retire() {
            done = true;
            scheduler::kill_linux_process(tid);
        }
        pause(if done || !worked { 10 } else { 500 });
    }
}
