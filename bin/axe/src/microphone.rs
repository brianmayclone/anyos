//! Sound for an app that records. A thread of its own asks anyOS for the
//! microphone, once for each recording. The desktop shows the user who asks,
//! and there is no sound before the user has allowed it.
use anyos_std::{audio, process::{self, Thread}};
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::*};

/// 0.7 seconds. If the app does not read, the newest sound is lost.
const SIZE: usize = 1 << 17;
struct Ring(UnsafeCell<[u8; SIZE]>);
// One thread writes behind HEAD, the other one reads between TAIL and HEAD.
unsafe impl Sync for Ring {}
static RING: Ring = Ring(UnsafeCell::new([0; SIZE]));
static HEAD: AtomicUsize = AtomicUsize::new(0);
static TAIL: AtomicUsize = AtomicUsize::new(0);
/// The recording that the app wants, 0 for none.
static WANTED: AtomicU32 = AtomicU32::new(0);
/// The one that the thread was started for.
static CURRENT: AtomicU32 = AtomicU32::new(0);
static UNAVAILABLE: AtomicBool = AtomicBool::new(false);

fn record() {
    let mine = CURRENT.load(Acquire);
    if !audio::request_capture_for(crate::session::asker()) {
        UNAVAILABLE.store(true, Release);
        return;
    }
    let mut sound = [0; 4096];
    while WANTED.load(Acquire) == mine {
        match audio::read_capture(&mut sound) {
            None => return, // Refused, or ended by the user.
            Some(0) => process::sleep(5),
            Some(n) => {
                let head = HEAD.load(Relaxed);
                if SIZE - (head - TAIL.load(Acquire)) < n {
                    continue;
                }
                for (i, byte) in sound[..n].iter().enumerate() {
                    unsafe { (RING.0.get() as *mut u8).add((head + i) % SIZE).write(*byte) };
                }
                HEAD.store(head + n, Release);
            }
        }
    }
    audio::stop_capture();
}

pub enum News {
    Sound(usize),
    /// No more sound for this recording. True if there is no free microphone.
    Ended(bool),
}

#[derive(Default)]
pub struct Microphone {
    thread: Option<Thread>,
    last: u32,
}

impl Microphone {
    pub fn want(&mut self, on: bool) {
        if on {
            self.last = self.last.wrapping_add(1).max(1);
        }
        WANTED.store(if on { self.last } else { 0 }, Release);
    }

    /// Called again and again. See `session::asker` for what the user reads.
    pub fn poll(&mut self, out: &mut [u8]) -> Option<News> {
        let wanted = WANTED.load(Acquire);
        let current = CURRENT.load(Relaxed);
        if let Some(thread) = &mut self.thread {
            if thread.try_join().is_none() {
                return (wanted == current).then(|| take(out)).flatten();
            }
            self.thread = None;
            let unavailable = UNAVAILABLE.swap(false, AcqRel);
            if wanted == current && wanted != 0 {
                WANTED.store(0, Release);
                return Some(News::Ended(unavailable));
            }
        }
        if wanted == 0 {
            return None;
        }
        // No sound of an earlier recording gets into this one.
        TAIL.store(HEAD.load(Acquire), Release);
        CURRENT.store(wanted, Release);
        match Thread::spawn(record, "microphone") {
            Ok(thread) => self.thread = Some(thread),
            Err(_) => {
                WANTED.store(0, Release);
                return Some(News::Ended(true));
            }
        }
        None
    }
}

fn take(out: &mut [u8]) -> Option<News> {
    let tail = TAIL.load(Relaxed);
    let n = (HEAD.load(Acquire) - tail).min(out.len()) & !3;
    for (i, byte) in out[..n].iter_mut().enumerate() {
        *byte = unsafe { (RING.0.get() as *const u8).add((tail + i) % SIZE).read() };
    }
    TAIL.store(tail + n, Release);
    (n > 0).then_some(News::Sound(n))
}

impl Drop for Microphone {
    fn drop(&mut self) {
        self.want(false); // The thread ends, which its handle waits for.
    }
}
