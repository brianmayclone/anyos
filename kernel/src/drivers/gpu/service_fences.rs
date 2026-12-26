//! Tells a program that waits for many fences at once, such as a virtual
//! machine, how far its instance has come, see docs/graphics-api.md.
//!
//! The kernel writes the numbers itself, on a page that the program can only
//! read. So they stay valid when the worker or the service ends, and a worker
//! that a program has taken over cannot report work that nobody asked for.
use crate::{fs::vfs::shm::Object, ipc::event_bus, memory::physmap};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

pub const TIMELINES: usize = 64;
pub const BOARD_BYTES: u64 = 4096;
/// The word after the timelines: 1 once the worker is gone.
const LOST: usize = TIMELINES;

/// The page. The program's mapping keeps its memory after the kernel's end.
pub struct Board {
    pages: Object,
}

impl Board {
    pub fn new() -> Option<Self> {
        let board = Self { pages: Object::zeroed(BOARD_BYTES).ok()? };
        physmap::phys_to_virt(*board.pages.frames().first()?)?;
        Some(board)
    }
    pub fn pages(&self) -> &Object {
        &self.pages
    }
    fn write(&self, word: usize, value: u64) {
        let Some(at) = self.pages.frames().first().and_then(|&frame| physmap::phys_to_virt(frame)) else { return };
        debug_assert!(word <= LOST);
        // SAFETY: the object owns this page, which holds 512 aligned words.
        // Programs read them at any time, so every access is atomic.
        unsafe { &*(at as *const AtomicU64).add(word) }.store(value, Ordering::Release);
    }
}

/// To send once the caller has let go of its lock.
#[must_use]
pub struct Event {
    channel: u32,
    words: [u32; 5],
}

impl Event {
    /// The page is written before. If the channel is full, the event is lost,
    /// the number on the page is not.
    pub fn send(self) {
        event_bus::channel_emit(self.channel, event_bus::KERNEL, event_bus::EventData { words: self.words });
    }
}

pub struct Watch {
    instance: u32,
    channel: u32,
    board: Board,
    asked: [u64; TIMELINES],
    reached: [u64; TIMELINES],
    lost: bool,
}

impl Watch {
    pub fn new(instance: u32, channel: u32, board: Board) -> Self {
        Self { instance, channel, board, asked: [0; TIMELINES], reached: [0; TIMELINES], lost: false }
    }
    pub fn instance(&self) -> u32 {
        self.instance
    }
    /// Numbers of a timeline have to rise.
    pub fn ask(&mut self, timeline: u32, number: u64) -> bool {
        match self.asked.get_mut(timeline as usize) {
            Some(last) if number > *last && !self.lost => {
                *last = number;
                true
            }
            _ => false,
        }
    }
    /// The worker has done everything up to this number.
    pub fn reach(&mut self, timeline: u32, number: u64) -> Option<Event> {
        let i = timeline as usize;
        if self.lost || number > *self.asked.get(i)? || number <= self.reached[i] {
            return None;
        }
        self.reached[i] = number;
        self.board.write(i, number);
        Some(self.event(timeline, number))
    }
    /// Nothing that is still open will be done.
    pub fn lose(&mut self) -> Option<Event> {
        if core::mem::replace(&mut self.lost, true) {
            return None;
        }
        self.board.write(LOST, 1);
        Some(self.event(u32::MAX, 0))
    }
    fn event(&self, timeline: u32, number: u64) -> Event {
        let words = [event_bus::EVT_GPU_PROGRESS, self.instance, timeline, number as u32, (number >> 32) as u32];
        Event { channel: self.channel, words }
    }
}

pub fn send(events: Vec<Event>) {
    events.into_iter().for_each(Event::send);
}
