//! Pictures for an app that uses the camera. As for the microphone, a thread of
//! its own asks anyOS once for each use. The desktop asks the user and shows
//! that the camera is on before the first picture.
use alloc::vec::Vec;
use anyos_std::{camera::{self, Format}, process::{self, Thread}};
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};

struct Slot(UnsafeCell<Vec<u8>>);
// The camera thread owns the picture while FULL is false, the session while it is true.
unsafe impl Sync for Slot {}
static SLOT: Slot = Slot(UnsafeCell::new(Vec::new()));
static FULL: AtomicBool = AtomicBool::new(false);
/// Format of the picture (1 JPEG, 2 YUY2), and width << 16 | height.
static FORMAT: AtomicU32 = AtomicU32::new(0);
static SIZE: AtomicU32 = AtomicU32::new(0);
/// The use that the app wants, 0 for none, and the one the thread was started for.
static WANTED: AtomicU32 = AtomicU32::new(0);
static CURRENT: AtomicU32 = AtomicU32::new(0);
static END: AtomicU32 = AtomicU32::new(0);

pub const REFUSED: u32 = 0;
pub const ENDED: u32 = 1;
pub const UNAVAILABLE: u32 = 2;

fn film() {
    let mine = CURRENT.load(Acquire);
    let end = if camera::request_for(crate::session::asker()).is_err() { UNAVAILABLE } else { pictures(mine) };
    camera::stop();
    END.store(end, Release);
}

fn pictures(mine: u32) -> u32 {
    let mode = loop {
        if WANTED.load(Acquire) != mine {
            return ENDED;
        }
        match camera::mode() {
            Ok(Some(mode)) => break mode,
            Ok(None) => process::sleep(20),
            Err(_) => return REFUSED,
        }
    };
    let mut buffer = Vec::new();
    if buffer.try_reserve_exact(mode.frame_capacity).is_err() {
        return UNAVAILABLE;
    }
    buffer.resize(mode.frame_capacity, 0);
    while WANTED.load(Acquire) == mine {
        match camera::read(&mode, &mut buffer) {
            Err(_) => return ENDED,
            Ok(None) => process::sleep(1),
            // The app gets the next picture if it has not taken the last one.
            Ok(Some(_)) if FULL.load(Acquire) => {}
            Ok(Some(picture)) => {
                let slot = unsafe { &mut *SLOT.0.get() };
                slot.clear();
                slot.extend_from_slice(picture);
                FORMAT.store(if mode.format == Format::Mjpeg { 1 } else { 2 }, Relaxed);
                SIZE.store((mode.width as u32) << 16 | mode.height as u32, Relaxed);
                FULL.store(true, Release);
            }
        }
    }
    ENDED
}

pub enum News<'a> {
    Picture { data: &'a [u8], format: u32, width: u32, height: u32 },
    /// No more pictures for this use, and why.
    Ended(u32),
}

#[derive(Default)]
pub struct Camera {
    thread: Option<Thread>,
    last: u32,
}

impl Camera {
    pub fn want(&mut self, on: bool) {
        if on {
            self.last = self.last.wrapping_add(1).max(1);
        }
        WANTED.store(if on { self.last } else { 0 }, Release);
    }

    /// Called again and again. See `session::asker` for what the user reads.
    pub fn poll(&mut self, take: impl FnOnce(News)) {
        let wanted = WANTED.load(Acquire);
        let current = CURRENT.load(Relaxed);
        if let Some(thread) = &mut self.thread {
            if thread.try_join().is_none() {
                if FULL.load(Acquire) {
                    if wanted == current {
                        let size = SIZE.load(Relaxed);
                        take(News::Picture {
                            data: unsafe { &*SLOT.0.get() },
                            format: FORMAT.load(Relaxed),
                            width: size >> 16,
                            height: size & 0xffff,
                        });
                    }
                    FULL.store(false, Release);
                }
                return;
            }
            self.thread = None;
            // The thread is gone, so nobody else uses the picture.
            unsafe { *SLOT.0.get() = Vec::new() };
            FULL.store(false, Release);
            if wanted == current && wanted != 0 {
                WANTED.store(0, Release);
                return take(News::Ended(END.load(Acquire)));
            }
        }
        if wanted == 0 {
            return;
        }
        CURRENT.store(wanted, Release);
        match Thread::spawn(film, "camera") {
            Ok(thread) => self.thread = Some(thread),
            Err(_) => {
                WANTED.store(0, Release);
                take(News::Ended(UNAVAILABLE));
            }
        }
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        self.want(false); // The thread ends, which its handle waits for.
    }
}
