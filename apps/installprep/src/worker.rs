//! One thread for the slow work. `NEWS` belongs to it while `STATE` is `BUSY`
//! and to the user interface while it is `READY`.
use anyos_std::{process::Thread, String, Vec};
use core::ptr::addr_of_mut;
use core::sync::atomic::{AtomicU32, Ordering::*};
use libprep::{
    release::Release as Version,
    system::{self, Error, Outcome, Plan, Stage, Stop},
};

/// Checking signatures and unpacking archives needs room.
const STACK: usize = 2 << 20;

pub enum Order {
    /// Folder for downloads
    List(String),
    Make(Plan),
}
pub enum News {
    Releases(Result<(Vec<Version>, bool), Error>),
    Made(Result<Outcome, Error>),
}

const IDLE: u32 = 0;
const BUSY: u32 = 1;
const READY: u32 = 2;
static STATE: AtomicU32 = AtomicU32::new(IDLE);
static STAGE: AtomicU32 = AtomicU32::new(0);
/// Thousandths of the whole
static PART: AtomicU32 = AtomicU32::new(0);
static STOP: Stop = Stop::new();
static mut ORDER: Option<Order> = None;
static mut NEWS: Option<News> = None;
/// Owns the stack of the running thread.
static mut THREAD: Option<Thread> = None;

fn work() {
    let news = match unsafe { (*addr_of_mut!(ORDER)).take() } {
        Some(Order::List(cache)) => News::Releases(system::releases(&cache, &STOP)),
        Some(Order::Make(plan)) => News::Made(system::run(&plan, &STOP, &|stage, part| {
            STAGE.store(stage as u32, Relaxed);
            PART.store((part * 1000.0) as u32, Relaxed);
        })),
        None => return,
    };
    unsafe { *addr_of_mut!(NEWS) = Some(news) };
    STATE.store(READY, Release);
}

/// Only while nothing else runs. False if there is no memory for the thread.
pub fn start(order: Order) -> bool {
    if STATE.load(Acquire) != IDLE {
        return false;
    }
    STOP.set(false);
    STAGE.store(0, Relaxed);
    PART.store(0, Relaxed);
    unsafe { *addr_of_mut!(ORDER) = Some(order) };
    STATE.store(BUSY, Release);
    let thread = Thread::spawn_with_stack(work, STACK, "install-preparation").ok();
    let runs = thread.is_some();
    if !runs {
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
pub fn progress() -> (Stage, u32) {
    let stage = match STAGE.load(Relaxed) {
        0 => Stage::Installer,
        1 => Stage::Drivers,
        2 => Stage::Building,
        3 => Stage::Writing,
        _ => Stage::Checking,
    };
    (stage, PART.load(Relaxed).min(1000))
}
pub fn cancel() {
    STOP.set(true);
}
/// Before the program ends. The thread removes what is incomplete.
pub fn finish() {
    cancel();
    while !ended() {
        anyos_std::process::sleep(20);
    }
}
