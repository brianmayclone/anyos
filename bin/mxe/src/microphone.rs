//! Sound for a program that records. A thread asks anyOS for the microphone,
//! once for each recording, and the desktop asks the user. The sound goes
//! through a ring in shared memory, so it does not wait for the windows.
//!
//! Word 0 counts the frames so far, word 1 is the state, the ring begins at
//! word 16. A frame is a word: left and right, 16 bits each, 48 kHz.
//! `system/mxe/appkit/display.c` reads it.
use anyos_std::audio::{self, Recorded};
use anyos_std::{net::LxeBuffer, process::Thread, Box};
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering::*};

/// 1.4 seconds. A power of two, so the count of frames may run over.
const FRAMES: usize = 1 << 16;
const RING: usize = 16;
pub const BYTES: usize = (RING + FRAMES) * 4;
const HEARD: u32 = 1;
const ENDED: u32 = 2;

static BUFFER: AtomicPtr<LxeBuffer> = AtomicPtr::new(core::ptr::null_mut());
/// Number of the recording that is wanted, 0 for none.
static WANTED: AtomicU32 = AtomicU32::new(0);
static UNAVAILABLE: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
pub struct Microphone {
    thread: Option<Thread>,
    last: u32,
}

impl Microphone {
    /// The new recording replaces a former one. `name` is what the user sees.
    pub fn start(&mut self, buffer: LxeBuffer, name: &str) {
        self.stop();
        if buffer.words().len() < BYTES / 4 {
            return;
        }
        self.last = self.last.wrapping_add(1).max(1);
        BUFFER.store(Box::into_raw(Box::new(buffer)), Release);
        WANTED.store(self.last, Release);
        self.thread = Thread::spawn(record, name).ok();
        if self.thread.is_none() {
            drop(take());
        }
    }

    pub fn stop(&mut self) {
        WANTED.store(0, Release);
        if let Some(thread) = self.thread.take() {
            thread.join(); // It looks every five milliseconds.
        }
    }
}

/// True once after there was no free microphone.
pub fn missed() -> bool {
    UNAVAILABLE.swap(false, AcqRel)
}

fn take() -> Option<Box<LxeBuffer>> {
    let buffer = BUFFER.swap(core::ptr::null_mut(), AcqRel);
    // From `Box::into_raw` above, and the swap took it for this caller alone.
    (!buffer.is_null()).then(|| unsafe { Box::from_raw(buffer) })
}

fn record() {
    let Some(buffer) = take() else { return };
    let mine = WANTED.load(Acquire);
    if mine == 0 {
        return;
    }
    let words = buffer.words();
    // The program can write to the memory too. What counts is kept here.
    let mut count = 0u32;
    let end = audio::record(|| WANTED.load(Acquire) == mine, |sound| {
        for frame in sound.chunks_exact(4) {
            words[RING + count as usize % FRAMES].store(u32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]), Relaxed);
            count = count.wrapping_add(1);
        }
        words[1].store(HEARD, Relaxed);
        words[0].store(count, Release);
    });
    words[1].store(ENDED, Release);
    if end == Recorded::Unavailable {
        UNAVAILABLE.store(true, Release);
    }
}
