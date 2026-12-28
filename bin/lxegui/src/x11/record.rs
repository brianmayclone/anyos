// SPDX-License-Identifier: MIT
//! The picture of the whole screen for programs that read the root window.
//! A thread of its own asks the user and copies the screen, so the windows of
//! the program never wait. It carries the name of the program, which the
//! question shows. The picture stays apart from all drawables, so only
//! GetImage on the root reaches it, and it is black without a consent.
use super::{
    protocol::{coord, error, id, put16, put32, word},
    transport,
};
use alloc::{string::String, vec::Vec};
use anyos_std::{
    audio::Asker,
    process::{self, Thread},
    screen_record::{self, Picture},
    sys,
};
use core::{
    cell::UnsafeCell,
    mem,
    sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering::*},
};

/// A program that has not read for so long has ended its recording.
const IDLE_MS: u32 = 2_000;
/// Nobody is asked again before a refused program has paused for so long.
const REFUSED_MS: u32 = 10_000;
const OFF: u8 = 0;
const RUNNING: u8 = 1;
const REFUSED: u8 = 2;

struct Frame {
    pixels: Vec<u32>,
    width: u32,
    height: u32,
}

impl Frame {
    const NONE: Self = Self { pixels: Vec::new(), width: 0, height: 0 };
}

static STATE: AtomicU8 = AtomicU8::new(OFF);
static LAST_USE: AtomicU32 = AtomicU32::new(0);
/// The recorder fills the slot while this is false, the server takes the
/// picture out while it is true.
static FULL: AtomicBool = AtomicBool::new(false);
struct Slot<T>(UnsafeCell<T>);
// SAFETY: see SLOT, SHOWN and THREAD for who may use them.
unsafe impl<T> Sync for Slot<T> {}
static SLOT: Slot<Frame> = Slot(UnsafeCell::new(Frame::NONE));
/// What programs get. All connections share it, so that nothing is left in
/// one of them after the end. Only the thread of the server uses it.
static SHOWN: Slot<Frame> = Slot(UnsafeCell::new(Frame::NONE));

/// The recorder of the last recording. Only the server uses this, and drops it
/// after its end, because that waits for the thread and frees its stack.
static THREAD: Slot<Option<Thread>> = Slot(UnsafeCell::new(None));
/// The path of the program that the user is asked about
static ASKER: Slot<String> = Slot(UnsafeCell::new(String::new()));

fn unused_for(ms: u32) -> bool {
    sys::uptime_ms().wrapping_sub(LAST_USE.load(Relaxed)) > ms
}

fn recorder() {
    // SAFETY: written before this thread starts, and not again while it runs.
    let asker = unsafe { &*ASKER.0.get() };
    if !screen_record::request_for(Asker::Named(asker)) {
        STATE.store(REFUSED, Release);
        return;
    }
    let mut allowed = false;
    let end = loop {
        if allowed && unused_for(IDLE_MS) {
            screen_record::stop();
            break OFF;
        }
        if FULL.load(Acquire) {
            process::sleep(3);
            continue;
        }
        // SAFETY: the slot belongs to this thread while FULL is false.
        let slot = unsafe { &mut *SLOT.0.get() };
        match screen_record::read(&mut slot.pixels) {
            None => break REFUSED,
            Some(Picture::Waiting) => process::sleep(50),
            Some(Picture::TooSmall { width, height }) => {
                slot.pixels.resize(width as usize * height as usize, 0)
            }
            Some(Picture::Ready { width, height }) => {
                allowed = true;
                (slot.width, slot.height) = (width, height);
                FULL.store(true, Release);
            }
        }
    };
    STATE.store(end, Release);
}

/// Called for each picture that a program wants.
fn refresh(shown: &mut Frame, program: &str) {
    let paused = unused_for(REFUSED_MS);
    let state = STATE.load(Acquire);
    LAST_USE.store(sys::uptime_ms(), Relaxed);
    if state == RUNNING {
        if FULL.load(Acquire) {
            // SAFETY: the slot belongs to the server while FULL is true.
            mem::swap(shown, unsafe { &mut *SLOT.0.get() });
            FULL.store(false, Release);
        }
        return;
    }
    // No thread runs now, so everything belongs to the server.
    *shown = Frame::NONE;
    // SAFETY: as above.
    unsafe { *SLOT.0.get() = Frame::NONE };
    FULL.store(false, Release);
    // A program that goes on reading after a refusal is not asked about
    // again, only when it begins anew.
    if state == OFF || paused {
        // SAFETY: only the server uses the handle.
        let thread = unsafe { &mut *THREAD.0.get() };
        *thread = None;
        // SAFETY: the old recorder has ended, the new one does not run yet.
        unsafe { *ASKER.0.get() = String::from(program) };
        STATE.store(RUNNING, Release);
        *thread = Thread::spawn(recorder, "recorder").ok();
        if thread.is_none() {
            STATE.store(REFUSED, Release);
        }
    }
}

/// The whole answer to a core GetImage on the root window
/// for the client `fd`. Others than the program get a black picture and cause
/// no question, because the consent is not for them.
pub(super) fn image(fd: u32, seq: u16, b: &[u8], screen: (u32, u32), program: &str, out: &mut Vec<u8>) {
    out.clear();
    if b.len() != 20 {
        return out.extend_from_slice(&error(seq, 16, 73, 0));
    }
    if b[1] != 2 {
        return out.extend_from_slice(&error(seq, if b[1] == 1 { 8 } else { 2 }, 73, b[1] as u32));
    }
    let (x, y) = (coord(b, 8), coord(b, 10));
    let (w, h) = (word(b, 12) as usize, word(b, 14) as usize);
    if x < 0 || y < 0 || w == 0 || h == 0 || x as usize + w > screen.0 as usize || y as usize + h > screen.1 as usize {
        return out.extend_from_slice(&error(seq, 8, 73, id(b, 4)));
    }
    // SAFETY: only the thread of the server calls this.
    let frame = unsafe { &mut *SHOWN.0.get() };
    let own = transport::is_own_program(fd);
    if own {
        refresh(frame, program);
    }
    out.resize(32 + 4 * w * h, 0);
    out[..32].fill(0);
    out[0] = 1;
    out[1] = 24;
    put16(out, 2, seq);
    put32(out, 4, (w * h) as u32);
    put32(out, 8, super::VISUAL);
    let mask = id(b, 16) & 0xffffff;
    let fits = own && (frame.width, frame.height) == screen;
    for (row, line) in out[32..].chunks_exact_mut(4 * w).enumerate() {
        if !fits {
            line.fill(0);
            continue;
        }
        let start = (y as usize + row) * frame.width as usize + x as usize;
        for (to, pixel) in line.chunks_exact_mut(4).zip(&frame.pixels[start..start + w]) {
            to.copy_from_slice(&(pixel & mask).to_le_bytes());
        }
    }
}
