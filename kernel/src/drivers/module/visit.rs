//! The visit of Remote Driver Assistance: a session of its own that goes on
//! after a restart without a sign-in. `drivers/module/visit.rs` has the rules.
//!
//! Only versions with the feature `driver-visit` have visits. All others
//! remove one that was left and start as usual.
use super::kept;
use crate::fs::vfs;
#[cfg(feature = "driver-visit")]
pub use open::*;

#[cfg(feature = "driver-visit")]
#[path = "../../../../drivers/module/visit.rs"]
mod rules;

/// The kernel has shown why it stopped. During a visit nobody may be there to
/// switch the computer off and on, so it starts again by itself.
pub(crate) fn crashed() {
    #[cfg(feature = "driver-visit")]
    if state().is_some() {
        crate::serial_println!("driver visit: the computer stopped and starts again");
        super::services::ak_spin_us(10_000_000);
        crate::syscall::handlers::reboot_now();
    }
}

const FOLDER: &str = "/System/var/assist";
const FILE: &str = "/System/var/assist/visit";

/// True if there was one. The next start then has nothing to go on with.
fn remove() -> bool {
    let _internal = vfs::enter::Internal::begin();
    if vfs::lstat(FILE).is_err() {
        return false;
    }
    // An empty file is no visit either.
    if vfs::delete(FILE).is_err() && !kept::write(FOLDER, FILE, &[]) {
        crate::serial_println!("driver visit: the file cannot be removed");
    }
    vfs::sync_all();
    true
}

/// Runs before the first process exists and before any own driver.
/// Answers the driver for graphics that the visit wants to test in this start.
pub(super) fn start(goes_on: bool) -> Option<&'static str> {
    #[cfg(feature = "driver-visit")]
    if goes_on {
        return open::resume();
    }
    let _ = goes_on;
    remove();
    None
}

#[cfg(feature = "driver-visit")]
mod open {
    #[cfg(feature = "visit-drivers")]
    use super::super::trying;
    use super::{super::services, kept, remove, FILE, FOLDER};
    use crate::{
        sync::spinlock::Spinlock,
        task::{loader, scheduler, users::driver_visit},
        time::wall_clock_unix_secs,
    };
    use alloc::vec::Vec;
    use core::sync::atomic::{AtomicU8, Ordering};

    pub use super::rules::MOST_DATA;
    use super::rules::Visit;

    const PROGRAM: &str = "/Applications/Remote Driver Assistance.app";
    const EVERY_S: u64 = 60;
    const DISK_MS: u32 = 20_000;

    struct Open {
        visit: Visit,
        /// Seconds since the start of the system when `ran` was last right
        counted: u64,
        program: u32,
    }
    struct Shared {
        open: Option<Open>,
        /// Changes that have to reach the disk, and those that did
        wanted: u32,
        done: u32,
        /// Whether the last one went well
        kept: bool,
        keeper: bool,
    }
    static SHARED: Spinlock<Shared> = Spinlock::new(Shared { open: None, wanted: 0, done: 0, kept: false, keeper: false });
    /// 1 + restarts that are left, 0 without a visit on the disk. The desktop
    /// signs out as soon as it sees one, which ends the program that began it.
    static STATE: AtomicU8 = AtomicU8::new(0);

    /// Whether drivers of a visit that is over are still there. Nobody signs in
    /// before they are gone.
    static LEAVING: AtomicU8 = AtomicU8::new(GONE);
    const GONE: u8 = 0;
    const GOING: u8 = 1;
    const STAYS: u8 = 2;

    fn uptime() -> u64 {
        services::ak_time_ns() / 1_000_000_000
    }

    impl Open {
        fn new(visit: Visit) -> Self {
            Self { visit, counted: uptime(), program: 0 }
        }
        /// For the disk. None if the time is over.
        fn file(&mut self, now: u64) -> Option<Vec<u8>> {
            let uptime = uptime();
            self.visit.ran += uptime - self.counted;
            self.counted = uptime;
            (!self.visit.over(now)).then(|| self.visit.write())
        }
    }

    /// The only thread that writes. The programs that ask for it can end at any
    /// time, and must not take a half-written file or a lock along. It also
    /// ends the visit in time if they hang.
    extern "C" fn keeper() {
        let mut last = uptime();
        loop {
            let now = wall_clock_unix_secs();
            let job = {
                let mut shared = SHARED.lock();
                let due = shared.wanted != shared.done || uptime() - last >= EVERY_S;
                due.then(|| (shared.wanted, shared.open.as_mut().and_then(|o| o.file(now))))
            };
            let Some((wanted, file)) = job else {
                services::ak_sleep_us(20_000);
                continue;
            };
            last = uptime();
            let good = file.is_some_and(|f| kept::write(FOLDER, FILE, &f));
            if !good {
                LEAVING.store(GOING, Ordering::Release);
                STATE.store(0, Ordering::Release);
                remove();
                #[cfg(feature = "visit-drivers")]
                let gone = trying::leave();
                // Without an answer none of them stays.
                #[cfg(all(feature = "visit-drivers", feature = "kept-drivers"))]
                super::super::stay::decline();
                #[cfg(not(feature = "visit-drivers"))]
                let gone = true;
                LEAVING.store(if gone { GONE } else { STAYS }, Ordering::Release);
                crate::serial_println!("driver visit: over");
            }
            let mut shared = SHARED.lock();
            // Somebody may have ended it meanwhile, or begun another one.
            let same = shared.wanted == wanted;
            if !good && same {
                shared.open = None;
            }
            let restarts = shared.open.as_ref().map_or(0, |o| 1 + o.visit.restarts);
            if good && same {
                STATE.store(restarts, Ordering::Release);
            }
            shared.done = wanted;
            shared.kept = good;
            if !good && same {
                shared.keeper = false;
                break;
            }
        }
        scheduler::exit_current(0);
    }

    /// Waits until a change is on the disk. False if there is no visit then.
    fn change(with: impl FnOnce(&mut Shared) -> bool) -> bool {
        let (wanted, starts) = {
            let mut shared = SHARED.lock();
            if !with(&mut shared) {
                return false;
            }
            shared.wanted = shared.wanted.wrapping_add(1);
            (shared.wanted, !core::mem::replace(&mut shared.keeper, true))
        };
        if starts && scheduler::spawn(keeper, 100, "driver-visit") == 0 {
            let mut shared = SHARED.lock();
            shared.open = None;
            shared.keeper = false;
            return false;
        }
        for _ in 0..DISK_MS / 10 {
            {
                let shared = SHARED.lock();
                if shared.done.wrapping_sub(wanted) as i32 >= 0 {
                    return shared.kept;
                }
            }
            services::ak_sleep_us(10_000);
        }
        false
    }

    pub(super) fn resume() -> Option<&'static str> {
        let visit = kept::read(FOLDER, FILE).filter(|_| driver_visit::available()).and_then(|file| Visit::read(&file));
        let visit = visit.and_then(|mut v| v.started(wall_clock_unix_secs()).then_some(v));
        let Some(mut visit) = visit else {
            if remove() {
                crate::serial_println!("driver visit: does not go on after this start");
            }
            return None;
        };
        let (test, before) = visit.tests();
        if let Some(name) = before {
            crate::serial_println!("driver visit: the last start with {} did not reach the developer", name);
        }
        crate::serial_println!("driver visit: goes on, {} more restarts", visit.restarts);
        // Counted on the disk before anything can crash.
        begin(visit).then_some(test).flatten()
    }

    fn begin(visit: Visit) -> bool {
        change(|shared| {
            let free = shared.open.is_none() && LEAVING.load(Ordering::Acquire) == GONE;
            if free {
                shared.open = Some(Open::new(visit));
                #[cfg(feature = "visit-drivers")]
                trying::begins();
            }
            free
        })
    }

    /// How many restarts are left, if the computer is in a visit.
    pub fn state() -> Option<u8> {
        STATE.load(Ordering::Acquire).checked_sub(1)
    }

    /// The caller has the approval of an administrator.
    pub fn open(data: Vec<u8>) -> bool {
        driver_visit::available() && Visit::new(wall_clock_unix_secs(), data).is_some_and(begin)
    }

    /// Only for the program of the visit.
    fn own() -> bool {
        driver_visit::is_current()
    }

    pub fn data() -> Option<Vec<u8>> {
        SHARED.lock().open.as_ref().filter(|_| own()).map(|o| o.visit.data.clone())
    }

    pub fn keep(data: Vec<u8>) -> bool {
        own() && data.len() <= MOST_DATA && change(|shared| {
            shared.open.as_mut().map(|o| o.visit.data = data).is_some()
        })
    }

    /// The next start tests this driver for graphics, once.
    #[cfg(feature = "visit-drivers")]
    pub fn test(name: &str) -> bool {
        let there = super::rules::GRAPHICS.contains(&name) && super::super::read(name).is_ok();
        there && own() && change(|shared| shared.open.as_mut().is_some_and(|o| o.visit.test(name)))
    }

    /// The program has reached the developer, so the restarts count anew.
    pub fn connected() -> bool {
        // Most connections are new ones without a restart, they change nothing.
        own() && (state() == Some(super::rules::RESTARTS) || change(|shared| {
            shared.open.as_mut().map(|o| o.visit.connected()).is_some()
        }))
    }

    /// By the person in front of the computer or by the desktop. Afterwards
    /// the next start is an ordinary one.
    pub fn close() {
        change(|shared| {
            let open = shared.open.take().is_some();
            if open {
                // The keeper unloads the drivers, because this thread can be killed.
                LEAVING.store(GOING, Ordering::Release);
                STATE.store(0, Ordering::Release);
            }
            open
        });
    }

    /// For the desktop before it shows the sign-in. False if a driver of the
    /// visit does not go, then the computer has to restart first.
    pub fn left() -> bool {
        for _ in 0..DISK_MS / 10 {
            if LEAVING.load(Ordering::Acquire) != GOING {
                break;
            }
            services::ak_sleep_us(10_000);
        }
        LEAVING.load(Ordering::Acquire) == GONE
    }

    /// The program may restart the computer as long as the visit has restarts,
    /// and once more after the visit has ended.
    pub fn may_restart() -> bool {
        own() && state() != Some(0)
    }

    /// The restart that follows is no crash.
    pub fn restarts() {
        change(|shared| shared.open.as_mut().map(|o| o.visit.planned()).is_some());
    }

    /// Starts the program of the visit, once at a time. Only the desktop calls it.
    pub fn program() -> u32 {
        let Some(running) = SHARED.lock().open.as_ref().map(|o| o.program) else { return 0 };
        if running != 0 && scheduler::thread_page_directory(running).is_some() {
            return running;
        }
        match loader::load_for_visit(PROGRAM) {
            Ok(tid) => {
                if let Some(open) = SHARED.lock().open.as_mut() {
                    open.program = tid;
                }
                tid
            }
            Err(why) => {
                crate::serial_println!("driver visit: the program does not start, {}", why);
                0
            }
        }
    }
}
