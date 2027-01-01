//! Everything the running desktop needs from the disk.
//!
//! The thread that moves the pointer and the one that paints must never wait
//! for a slow disk. They leave their wishes here, and one thread fulfils
//! them, one after the other.
//!
//! A wish belongs to the session in which it was made. `close` ends that
//! session: what waits is dropped, and what is on its way comes to nothing.

use alloc::{collections::VecDeque, string::String};
use anyos_std::timezone::Zone;
use anyos_std::{ipc, println, process, sys, Vec};
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

#[cfg(all(feature = "desktop-proof", not(test)))]
use crate::compositor::photo;
use crate::config::Program;
use crate::desktop::wallpaper::{self, Choice};

/// How long the clock may keep an old time zone
const ZONE_MS: u32 = 3000;
/// How long the end of a session waits for a program that is on its way
pub(super) const PATIENCE_MS: u32 = 2000;
/// How long a session waits for its picture before it appears without it
const PICTURE_MS: u32 = 3000;

struct Wishes {
    session: u32,
    /// No wishes of a session are taken.
    closed: bool,
    /// A program is on its way.
    starting: bool,

    /// Programs for the login screen, which starts after them
    login: Option<Vec<Program>>,
    /// The login screen that has started, `u32::MAX` if that failed
    login_tid: Option<u32>,
    /// The quick search is to open.
    search: bool,
    /// The quick search that has started, `u32::MAX` if that failed
    search_tid: Option<u32>,
    /// Programs that the user asked for. They do not wait for the session.
    asked: VecDeque<Program>,
    /// Those of them that have started and may still run
    asked_tids: Vec<u32>,
    /// Programs of the session
    programs: VecDeque<Program>,
    /// Those of them that have started since the last question
    started: Vec<u32>,

    new_wallpaper: Option<String>,
    saved_wallpaper: Option<String>,
    /// `saved_wallpaper` is not on the screen yet.
    saved_waits: bool,
    refit_wallpaper: bool,
    #[cfg(all(feature = "desktop-proof", not(test)))]
    photo: Option<photo::Image>,
    zone: Zone,
}

struct Shared {
    busy: AtomicBool,
    wishes: UnsafeCell<Wishes>,
}

// `busy` lets one thread at a time at the wishes.
unsafe impl Sync for Shared {}

static SHARED: Shared = Shared {
    busy: AtomicBool::new(false),
    wishes: UnsafeCell::new(Wishes {
        session: 0,
        closed: false,
        starting: false,
        login: None,
        login_tid: None,
        search: false,
        search_tid: None,
        asked: VecDeque::new(),
        asked_tids: Vec::new(),
        programs: VecDeque::new(),
        started: Vec::new(),
        new_wallpaper: None,
        saved_wallpaper: None,
        saved_waits: false,
        refit_wallpaper: false,
        #[cfg(all(feature = "desktop-proof", not(test)))]
        photo: None,
        zone: Zone::UTC,
    }),
};
static CHANNEL: AtomicU32 = AtomicU32::new(0);
/// The thread, 0 without one
static THREAD: AtomicU32 = AtomicU32::new(0);

/// `work` must be short: no files, no lock of the desktop. Whoever has that
/// lock may call this.
fn with<R>(work: impl FnOnce(&mut Wishes) -> R) -> R {
    while SHARED.busy.swap(true, Ordering::Acquire) {
        process::yield_cpu();
    }
    let result = work(unsafe { &mut *SHARED.wishes.get() });
    SHARED.busy.store(false, Ordering::Release);
    result
}

/// Start the thread. Call it before the painter shows a clock.
pub(super) fn start() {
    read_zone();
    CHANNEL.store(ipc::evt_chan_create("compositor.disk"), Ordering::Release);
    match process::Thread::spawn_with_stack(serve, 512 * 1024, "compositor/disk") {
        Ok(thread) => {
            THREAD.store(thread.tid(), Ordering::Release);
            // It never ends, as the programs it starts are its children.
            thread.detach();
        }
        Err(_) => println!("compositor: no thread for the disk, the pointer may stop at times"),
    }
}

fn wake() {
    if THREAD.load(Ordering::Acquire) != 0 {
        ipc::evt_chan_emit(CHANNEL.load(Ordering::Acquire), &[1, 0, 0, 0, 0]);
    }
}

/// Fulfil the wishes here if the thread could not start. Do not hold the
/// lock of the desktop.
pub(super) fn catch_up() {
    if THREAD.load(Ordering::Acquire) == 0 {
        while fulfil() {}
        read_zone();
    }
}

fn serve() {
    let channel = CHANNEL.load(Ordering::Acquire);
    let sub = ipc::evt_chan_subscribe(channel, 1);
    let mut read_at = sys::uptime_ms();
    loop {
        // Take the messages first. A wish that comes later ends the wait.
        while ipc::evt_chan_poll(channel, sub, &mut [0; 5]) {}
        while fulfil() {}
        #[cfg(all(feature = "desktop-proof", not(test)))]
        if let Some((image, session)) = with(|w| w.photo.take().map(|image| (image, w.session))) {
            photo::save(image, session);
        }
        if sys::uptime_ms().wrapping_sub(read_at) >= ZONE_MS {
            read_zone();
            read_at = sys::uptime_ms();
        }
        ipc::evt_chan_wait(channel, sub, ZONE_MS);
    }
}

#[cfg(all(feature = "desktop-proof", not(test)))]
pub(crate) fn queue_photo(image: photo::Image) -> bool {
    if THREAD.load(Ordering::Acquire) == 0 {
        return false;
    }
    let queued = with(|w| {
        if w.closed || w.photo.is_some() {
            return false;
        }
        w.photo = Some(image);
        true
    });
    if queued {
        wake();
    }
    queued
}

enum Job {
    Login(Vec<Program>),
    Search,
    Ask(Program),
    Open(Program),
    New(String),
    Saved(String),
    Refit,
}

impl Wishes {
    fn next(&mut self) -> Option<Job> {
        let job = if let Some(programs) = self.login.take() {
            Job::Login(programs)
        } else if core::mem::take(&mut self.search) {
            Job::Search
        } else if let Some(program) = self.asked.pop_front() {
            Job::Ask(program)
        } else if let Some(path) = self.saved_wallpaper.take() {
            Job::Saved(path)
        } else if let Some(path) = self.new_wallpaper.take() {
            Job::New(path)
        } else if core::mem::take(&mut self.refit_wallpaper) {
            Job::Refit
        } else {
            Job::Open(self.programs.pop_front()?)
        };
        self.starting = matches!(job, Job::Login(_) | Job::Search | Job::Ask(_) | Job::Open(_));
        Some(job)
    }
}

/// Fulfil one wish. False if there was none.
fn fulfil() -> bool {
    let Some((job, session)) = with(|w| w.next().map(|job| (job, w.session))) else { return false };
    match job {
        Job::Login(programs) => {
            let tid = super::bootstrap::spawn_initial_login(programs);
            with(|w| {
                w.login_tid = Some(tid);
                w.starting = false;
            });
        }
        Job::Search => {
            let tid = process::spawn("/System/Runner.app", "");
            let tid = (tid != 0 && tid != u32::MAX).then_some(tid);
            finish_start(tid, session, |w, tid| {
                // Nobody waits for the search. Allow the reaper to reclaim its
                // kernel stack after exit even while the desktop stays alive.
                process::detach(tid);
                w.search_tid = Some(tid);
            });
            if tid.is_none() {
                with(|w| w.search_tid = Some(u32::MAX));
            }
        }
        Job::Ask(program) => {
            let known = children(&with(|w| w.asked_tids.clone()));
            finish_start(program.launch(), session, |w, tid| {
                w.asked_tids = known;
                w.asked_tids.push(tid);
            });
        }
        Job::Open(program) => finish_start(program.launch(), session, |w, tid| w.started.push(tid)),
        Job::New(path) => wallpaper::load(Choice::New(&path), session),
        Job::Saved(path) => {
            wallpaper::load(Choice::Saved(&path), session);
            with(|w| w.saved_waits = false);
        }
        Job::Refit => wallpaper::load(Choice::Current, session),
    }
    true
}

/// Note a program that has started. If its session is over, it has to go.
fn finish_start(tid: Option<u32>, session: u32, note: impl FnOnce(&mut Wishes, u32)) {
    let late = with(|w| {
        w.starting = false;
        let tid = tid?;
        if w.session != session {
            return Some(tid);
        }
        note(w, tid);
        None
    });
    if let Some(tid) = late {
        println!("compositor: ending program {}, its session is over", tid);
        process::kill(tid);
    }
}

/// Those of these programs that still are what this thread started. Numbers
/// of ended programs are used again.
fn children(tids: &[u32]) -> Vec<u32> {
    const PARENT: usize = 60;
    let word = |record: &[u8], at: usize| {
        u32::from_le_bytes([record[at], record[at + 1], record[at + 2], record[at + 3]])
    };
    let parent = THREAD.load(Ordering::Acquire);
    if tids.is_empty() || parent == 0 {
        return Vec::new();
    }
    sys::threads().unwrap_or_default().chunks_exact(sys::THREAD_RECORD)
        .filter(|record| word(record, PARENT) == parent)
        .map(|record| word(record, 0))
        .filter(|tid| tids.contains(tid))
        .collect()
}

fn read_zone() {
    let zone = anyos_std::timezone::system();
    with(|w| w.zone = zone);
}

/// The time zone, at most a few seconds old
pub(crate) fn zone() -> Zone {
    with(|w| w.zone)
}

/// Show the login screen after these programs. `login` tells when.
pub(super) fn open_login(programs: Vec<Program>) {
    with(|w| w.login = Some(programs));
    wake();
}

/// The login screen, once after it has started. `u32::MAX` if that failed.
pub(super) fn login() -> Option<u32> {
    with(|w| w.login_tid.take())
}

/// Do something with the wishes of a session that is not over.
fn wish(work: impl FnOnce(&mut Wishes)) {
    with(|w| if !w.closed { work(w) });
    wake();
}

/// Open the quick search. `search` tells when it has started.
pub(crate) fn open_search() {
    wish(|w| w.search = true);
}

/// The quick search, once after it has started. `u32::MAX` if that failed.
pub(crate) fn search() -> Option<u32> {
    with(|w| w.search_tid.take())
}

/// Start a program that the user asked for.
pub(crate) fn ask(path: &str, args: &'static str) {
    let program = Program::new(path, args);
    wish(|w| w.asked.push_back(program));
}

/// Start a program of the session after those that wait already.
pub(super) fn open(program: Program) {
    wish(|w| w.programs.push_back(program));
}

/// The programs of the session that have started since the last call
pub(super) fn started() -> Vec<u32> {
    with(|w| core::mem::take(&mut w.started))
}

/// Show another picture behind the windows and save the choice.
pub(crate) fn new_wallpaper(path: String) {
    wish(|w| w.new_wallpaper = Some(path));
}

/// Show the picture from the settings of the user who signs in. Waits for it,
/// so that the session does not appear with another one. Not for the thread
/// that moves the pointer.
pub(super) fn saved_wallpaper(path: &str) {
    wish(|w| {
        w.saved_wallpaper = Some(path.into());
        w.saved_waits = true;
    });
    let since = sys::uptime_ms();
    while THREAD.load(Ordering::Acquire) != 0 && with(|w| w.saved_waits)
        && sys::uptime_ms().wrapping_sub(since) < PICTURE_MS
    {
        process::sleep(5);
    }
}

/// Load the picture behind the windows again for a new size of the screen.
pub(super) fn refit_wallpaper() {
    with(|w| w.refit_wallpaper = true);
    wake();
}

/// Whether this session goes on. Ask with the lock of the desktop, under
/// which it ends.
pub(crate) fn is_current(session: u32) -> bool {
    with(|w| w.session == session)
}

/// End the session: drop its wishes and take no more until `reopen`. True
/// once no program is on its way.
pub(super) fn close() -> bool {
    with(|w| {
        if !w.closed {
            w.closed = true;
            w.session = w.session.wrapping_add(1);
        }
        #[cfg(all(feature = "desktop-proof", not(test)))]
        {
            w.photo = None;
        }
        w.search = false;
        w.search_tid = None;
        w.asked.clear();
        w.programs.clear();
        w.new_wallpaper = None;
        w.saved_wallpaper = None;
        w.saved_waits = false;
        !w.starting
    })
}

/// All programs that this session has started and that may still run
pub(super) fn leftovers() -> Vec<u32> {
    let mut tids = children(&with(|w| core::mem::take(&mut w.asked_tids)));
    tids.extend(started());
    tids
}

/// Take wishes for the next session.
pub(super) fn reopen() {
    with(|w| w.closed = false);
}
