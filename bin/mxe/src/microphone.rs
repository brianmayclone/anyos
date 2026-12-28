//! Sound for a program that records. A thread asks anyOS for the microphone,
//! once for each recording, and the desktop asks the user. The sound goes
//! through a ring in shared memory, so it does not wait for the windows.
//! Programs often close the microphone only to open it again, for example
//! to go on with a level meter. Within `PAUSE_MS` that is the same recording:
//! nobody hears the sound meanwhile, and the desktop still shows that it runs.
//!
//! Word 0 counts the frames so far, word 1 is the state, the ring begins at
//! word 16. A frame is a word: left and right, 16 bits each, 48 kHz.
//! `system/mxe/appkit/display.c` reads it.
use anyos_std::audio::{self, Asker, Recorded};
use anyos_std::{net::LxeBuffer, process::Thread, sys, Box, String};
use core::cell::RefCell;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering::*};

/// 1.4 seconds. A power of two, so the count of frames may run over.
const FRAMES: usize = 1 << 16;
const RING: usize = 16;
pub const BYTES: usize = (RING + FRAMES) * 4;
const HEARD: u32 = 1;
const ENDED: u32 = 2;
const PAUSE_MS: u32 = 2_000;

/// Where the sound goes next, until the thread takes it.
static BUFFER: AtomicPtr<LxeBuffer> = AtomicPtr::new(core::ptr::null_mut());
static PROGRAM: AtomicU32 = AtomicU32::new(0);
static LISTENS: AtomicBool = AtomicBool::new(false);
static OVER: AtomicBool = AtomicBool::new(false);
static UNAVAILABLE: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
pub struct Microphone {
    thread: Option<Thread>,
    /// For messages of this host. The question of the desktop finds its own name.
    pub name: String,
    /// The process that the user is asked about, 0 if it is not known.
    pub program: u32,
}

impl Microphone {
    pub fn start(&mut self, buffer: LxeBuffer) {
        if buffer.words().len() < BYTES / 4 {
            return;
        }
        put(Box::into_raw(Box::new(buffer)));
        LISTENS.store(true, Release);
        self.tend();
    }

    pub fn pause(&mut self) {
        LISTENS.store(false, Release);
        put(core::ptr::null_mut());
    }

    /// Call it again and again: the thread may have ended just before `start`.
    /// True once after there was no free microphone.
    pub fn tend(&mut self) -> bool {
        if self.thread.as_mut().is_some_and(|t| t.try_join().is_some()) {
            self.thread = None;
        }
        if self.thread.is_none() && !BUFFER.load(Acquire).is_null() {
            self.thread = {
                PROGRAM.store(self.program, Release);
                Thread::spawn(record, "microphone").ok()
            };
        }
        UNAVAILABLE.swap(false, AcqRel)
    }

    pub fn end(&mut self) {
        self.pause();
        OVER.store(true, Release);
        if let Some(thread) = self.thread.take() {
            thread.join(); // It looks every five milliseconds.
        }
        OVER.store(false, Release);
    }
}

fn put(new: *mut LxeBuffer) {
    let old = BUFFER.swap(new, AcqRel);
    if !old.is_null() {
        // From `Box::into_raw` above, and the swap took it for this caller alone.
        drop(unsafe { Box::from_raw(old) });
    }
}

fn take() -> Option<Box<LxeBuffer>> {
    let buffer = BUFFER.swap(core::ptr::null_mut(), AcqRel);
    // As in `put`.
    (!buffer.is_null()).then(|| unsafe { Box::from_raw(buffer) })
}

fn record() {
    // The buffer and the frames in it. The program can write to the memory
    // too, so what counts is kept here.
    let target = RefCell::new((take(), 0u32));
    let paused = RefCell::new(None);
    let wanted = || {
        if let Some(new) = take() {
            *target.borrow_mut() = (Some(new), 0);
        }
        if OVER.load(Acquire) {
            return false;
        }
        let mut paused = paused.borrow_mut();
        if LISTENS.load(Acquire) {
            *paused = None;
            return true;
        }
        target.borrow_mut().0 = None;
        let now = sys::uptime_ms();
        now.wrapping_sub(*paused.get_or_insert(now)) < PAUSE_MS
    };
    let end = audio::record_for(Asker::Process(PROGRAM.load(Acquire)), wanted, |sound| {
        let (buffer, count) = &mut *target.borrow_mut();
        let Some(words) = buffer.as_ref().map(|b| b.words()) else { return };
        for frame in sound.chunks_exact(4) {
            words[RING + *count as usize % FRAMES].store(u32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]), Relaxed);
            *count = count.wrapping_add(1);
        }
        words[1].store(HEARD, Relaxed);
        words[0].store(*count, Release);
    });
    if let Some(buffer) = &target.borrow().0 {
        buffer.words()[1].store(ENDED, Release);
    }
    if end == Recorded::Unavailable {
        UNAVAILABLE.store(true, Release);
    }
}
