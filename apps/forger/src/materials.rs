//! Loads the finished pictures of the materials from the app. The large ones
//! are read by a thread of their own, so nobody waits for them.

use alloc::format;
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicU8, Ordering::*};

use anyos_std::process::Thread;

use crate::textures::{self, store, Atlas};
use crate::logo;

const FOLDER: &str = "/Applications/Forger.app/textures";

fn file(name: &str) -> Vec<u8> {
    let begin = anyos_std::sys::uptime_ms();
    let file = anyos_std::fs::read_to_vec(&format!("{}/{}", FOLDER, name)).unwrap_or_default();
    anyos_std::println!("forger: {} read in {} ms", name, anyos_std::sys::uptime_ms().wrapping_sub(begin));
    file
}

fn missing(name: &str) {
    anyos_std::println!("forger: {} is missing or of another version, painting instead", name);
}

/// The name of the game in both sizes.
pub fn logos() -> [Vec<u32>; 2] {
    logo::open(&file(logo::FILE)).unwrap_or_else(|| {
        missing(logo::FILE);
        logo::both(&textures::generate_atlas())
    })
}

const SMALL: usize = 0;
const COARSE: usize = 1;
/// The large colours, the large slopes follow.
const LARGE: usize = 2;

const EMPTY: u8 = 0;
const FULL: u8 = 1;

/// Where the thread leaves a picture for the game.
struct Shelf {
    state: AtomicU8,
    file: UnsafeCell<Vec<u8>>,
}

// The file belongs to the thread while the shelf is empty, then to the game.
unsafe impl Sync for Shelf {}

static SHELVES: [Shelf; 4] = [const { Shelf { state: AtomicU8::new(EMPTY), file: UnsafeCell::new(Vec::new()) } }; 4];

fn put(i: usize, file: Vec<u8>) {
    let shelf = &SHELVES[i];
    if shelf.state.load(Acquire) == EMPTY {
        // SAFETY: only the thread touches an empty shelf.
        unsafe { *shelf.file.get() = file };
        shelf.state.store(FULL, Release);
    }
}

fn take(i: usize) -> Option<Vec<u8>> {
    let shelf = &SHELVES[i];
    (shelf.state.load(Acquire) == FULL).then(|| {
        // SAFETY: a full shelf belongs to the game.
        let file = core::mem::take(unsafe { &mut *shelf.file.get() });
        shelf.state.store(EMPTY, Release);
        file
    })
}

/// A file that fits, or else what `paint` makes.
fn sure(name: &str, bytes: usize, paint: impl FnOnce() -> Vec<u8>) -> Vec<u8> {
    let file = file(name);
    if store::open(&file, bytes).is_some() {
        return file;
    }
    missing(name);
    paint()
}

fn read_small() {
    put(SMALL, sure(store::SMALL, store::SMALL_BYTES, store::pack_small));
}

/// What is needed first comes first.
fn read_all() {
    read_small();
    put(COARSE, sure(store::COARSE, store::COARSE_BYTES, || store::pack_coarse(&store::paint_large())));
    for (i, name) in store::LARGE.into_iter().enumerate() {
        let file = file(name);
        if store::open(&file, store::LARGE_BYTES).is_none() {
            missing(name);
            store::paint_large().iter().enumerate().for_each(|(i, picture)| put(LARGE + i, store::pack(&[picture])));
            return;
        }
        put(LARGE + i, file);
    }
}

/// Reads the pictures in the background. One at a time may exist.
pub struct Reader {
    thread: Option<Thread>,
}

impl Reader {
    /// `card`: also the pictures for graphics cards.
    pub fn start(card: bool) -> Self {
        SHELVES.iter().for_each(|shelf| shelf.state.store(EMPTY, Release));
        let work = if card { read_all } else { read_small };
        let thread = Thread::spawn_with_stack(work, 256 * 1024, "forger-pictures").ok();
        if thread.is_none() {
            anyos_std::println!("forger: no thread for the pictures, waiting for them");
            work();
        }
        Self { thread }
    }

    fn wait(&self, i: usize, mut idle: impl FnMut()) -> Vec<u8> {
        loop {
            if let Some(file) = take(i) {
                return file;
            }
            idle();
        }
    }

    /// The small atlas for menus, reflections and the processor.
    pub fn small(&self, idle: impl FnMut()) -> Atlas {
        store::small(&self.wait(SMALL, idle)).unwrap_or_else(textures::generate_atlas)
    }

    /// Hands over colours and slopes of the coarse tiles for graphics cards.
    pub fn coarse(&self, idle: impl FnMut(), mut show: impl FnMut(usize, &[u8])) {
        let file = self.wait(COARSE, idle);
        file[store::HEAD..].chunks_exact(store::COARSE_BYTES / 2).enumerate().for_each(|(i, picture)| show(i, picture));
    }

    /// The next finished large picture: 0 are the colours, 1 the slopes.
    pub fn next(&mut self) -> Option<(usize, Vec<u8>)> {
        (0..2).find_map(|i| Some((i, take(LARGE + i)?)))
    }

    /// Nothing comes any more.
    pub fn done(&mut self) -> bool {
        if self.thread.as_mut().is_some_and(|t| t.try_join().is_some()) {
            self.thread = None;
        }
        self.thread.is_none() && SHELVES[LARGE..].iter().all(|shelf| shelf.state.load(Acquire) == EMPTY)
    }
}
