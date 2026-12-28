//! One thread for the slow part of installing, so that the window stays alive.
//! `NEWS` belongs to it while `STATE` is `BUSY` and to the window while it is `READY`.
use crate::apps::{self, Checked, Prepared};
use anyos_std::{fs, process, process::Thread, String, Vec};
use core::ptr::addr_of_mut;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};

/// Checking signatures and unpacking archives needs room.
const STACK: usize = 4 << 20;
const PIECE: usize = 1 << 20;

pub enum Order {
    /// Path of a package
    Check(String),
    Finish(Prepared),
}
pub enum News {
    New(Prepared),
    /// Name of the app: this very package is installed.
    Same(String),
    Installed(String),
    Failed(String),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Stage {
    /// Percent of the file
    Reading(u32),
    Checking,
    Preparing,
    Installing,
}

const IDLE: u32 = 0;
const BUSY: u32 = 1;
const READY: u32 = 2;
static STATE: AtomicU32 = AtomicU32::new(IDLE);
/// Up to 100 while the file is read
static STAGE: AtomicU32 = AtomicU32::new(0);
const CHECKING: u32 = 101;
const PREPARING: u32 = 102;
const INSTALLING: u32 = 103;
static STOP: AtomicBool = AtomicBool::new(false);
static mut ORDER: Option<Order> = None;
static mut NEWS: Option<News> = None;
/// Owns the stack of the running thread.
static mut THREAD: Option<Thread> = None;

fn read(path: &str) -> Result<Vec<u8>, String> {
    use fs::Read;
    const FAILED: &str = "The file could not be read.";
    let mut info = [0; 7];
    if fs::stat(path, &mut info) != 0 || info[0] != 0 {
        return Err(FAILED.into());
    }
    let size = info[1] as usize;
    if size > apps::LIMIT {
        return Err("This file is too large.".into());
    }
    let mut file = fs::File::open(path).map_err(|_| FAILED)?;
    let mut data = Vec::new();
    data.try_reserve_exact(size).map_err(|_| "There is not enough memory for this app.")?;
    while data.len() < size {
        if STOP.load(Relaxed) {
            return Err(FAILED.into());
        }
        let start = data.len();
        data.resize(size.min(start + PIECE), 0);
        let n = file.read(&mut data[start..]).map_err(|_| FAILED)?;
        data.truncate(start + n);
        if n == 0 {
            return Err(FAILED.into());
        }
        STAGE.store((data.len() as u64 * 100 / size as u64) as u32, Relaxed);
    }
    Ok(data)
}

fn check(path: &str) -> Result<News, String> {
    if !apps::available() {
        return Err(apps::NO_RUNTIME.into());
    }
    let bytes = read(path)?;
    STAGE.store(CHECKING, Relaxed);
    let app = Checked::from_bytes(bytes)?;
    let id = &app.manifest.package;
    if apps::find(id).is_some_and(|old| old.digest == app.digest) && apps::verified(id).is_ok() {
        return Ok(News::Same(id.clone()));
    }
    STAGE.store(PREPARING, Relaxed);
    apps::prepare(app).map(News::New)
}

fn finish(app: Prepared) -> Result<News, String> {
    let id = String::from(app.id());
    apps::finish(app).map(|()| News::Installed(id))
}

fn work() {
    let news = match unsafe { (*addr_of_mut!(ORDER)).take() } {
        Some(Order::Check(path)) => check(&path),
        Some(Order::Finish(app)) => {
            STAGE.store(INSTALLING, Relaxed);
            finish(app)
        }
        None => return,
    };
    unsafe { *addr_of_mut!(NEWS) = Some(news.unwrap_or_else(News::Failed)) };
    STATE.store(READY, Release);
}

/// Only while nothing else runs. False if there is no memory for the thread.
pub fn start(order: Order) -> bool {
    if STATE.load(Acquire) != IDLE {
        return false;
    }
    STAGE.store(0, Relaxed);
    unsafe { *addr_of_mut!(ORDER) = Some(order) };
    STATE.store(BUSY, Release);
    let thread = Thread::spawn_with_stack(work, STACK, "axe-installer").ok();
    let runs = thread.is_some();
    if !runs {
        unsafe { (*addr_of_mut!(ORDER)).take() };
        STATE.store(IDLE, Release);
    }
    unsafe { *addr_of_mut!(THREAD) = thread };
    runs
}

pub fn news() -> Option<News> {
    if STATE.load(Acquire) != READY || !ended() {
        return None;
    }
    let news = unsafe { (*addr_of_mut!(NEWS)).take() };
    STATE.store(IDLE, Release);
    news
}

/// Whether the thread is gone, so that its stack may go too
fn ended() -> bool {
    let thread = unsafe { &mut *addr_of_mut!(THREAD) };
    if thread.as_mut().is_some_and(|t| t.try_join().is_none()) {
        return false;
    }
    *thread = None;
    true
}

/// What happens now. None while nothing runs.
pub fn stage() -> Option<Stage> {
    (STATE.load(Acquire) == BUSY).then(|| match STAGE.load(Relaxed) {
        CHECKING => Stage::Checking,
        PREPARING => Stage::Preparing,
        INSTALLING => Stage::Installing,
        part => Stage::Reading(part),
    })
}

/// Before the program ends. A started installation is completed, a package
/// that was only checked is discarded.
pub fn close() {
    STOP.store(true, Relaxed);
    while !ended() {
        process::sleep(20);
    }
    unsafe { (*addr_of_mut!(NEWS)).take() };
}
