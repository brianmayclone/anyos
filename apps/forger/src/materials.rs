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

static SHELVES: [Shelf; LARGE + store::KINDS] = [const { Shelf { state: AtomicU8::new(EMPTY), file: UnsafeCell::new(Vec::new()) } }; LARGE + store::KINDS];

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

/// Which pictures a renderer works with.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pictures {
    /// Only the small atlas, without a graphics card.
    Small,
    /// Large tiles side by side, painted now, for cards without layers.
    Painted,
    /// Finished layers in blocks.
    Layers,
}

impl Pictures {
    /// The best this graphics card and the files of the app offer.
    pub fn choose(card: bool) -> Self {
        if !card {
            return Self::Small;
        }
        let known = ["GL_EXT_texture_array", "GL_EXT_texture_compression_bptc", "GL_EXT_texture_compression_rgtc"];
        if let Some(name) = known.into_iter().find(|name| !libgl_client::has_extension(name)) {
            anyos_std::println!("forger: no {}, painting the materials", name);
            return Self::Painted;
        }
        if !crate::render::takes_layers() {
            anyos_std::println!("forger: the graphics card refused a layer, painting the materials");
            return Self::Painted;
        }
        let whole = store::LAYERS.map(|name| (name, store::layers_bytes(0)));
        for (name, bytes) in whole.into_iter().chain([(store::COARSE, store::KINDS * store::layers_bytes(store::COARSE_LEVEL))]) {
            if !fits(name, bytes) {
                missing(name);
                return Self::Painted;
            }
        }
        Self::Layers
    }
}

/// Looks only at the beginning and the size of a file.
fn fits(name: &str, bytes: usize) -> bool {
    use anyos_std::fs;
    let path = format!("{}/{}", FOLDER, name);
    let mut about = [0; 7];
    if fs::stat(&path, &mut about) != 0 || about[1] as usize != store::HEAD + bytes {
        return false;
    }
    let file = fs::open(&path, 0);
    if file == u32::MAX {
        return false;
    }
    let mut head = [0; store::HEAD];
    let read = fs::read(file, &mut head);
    fs::close(file);
    read as usize == store::HEAD && store::fits(&head)
}

fn read_small() {
    let mut small = file(store::SMALL);
    if store::open(&small, store::SMALL_BYTES).is_none() {
        missing(store::SMALL);
        small = store::pack_small();
    }
    put(SMALL, small);
}

/// What is needed first comes first.
fn read_layers() {
    read_small();
    let mut coarse = file(store::COARSE);
    // The game waits for this one, better grey than never.
    coarse.resize(store::HEAD + store::KINDS * store::layers_bytes(store::COARSE_LEVEL), 0);
    put(COARSE, coarse);
    for (i, name) in store::LAYERS.into_iter().enumerate() {
        let file = file(name);
        if store::open(&file, store::layers_bytes(0)).is_some() {
            put(LARGE + i, file);
        }
    }
}

fn paint_all() {
    read_small();
    let large = store::paint_large();
    put(COARSE, store::pack(&[&store::coarse(&large)]));
    large.iter().enumerate().for_each(|(i, picture)| put(LARGE + i, store::pack(&[picture])));
}

/// Reads the pictures in the background. One at a time may exist.
pub struct Reader {
    thread: Option<Thread>,
    pub pictures: Pictures,
}

impl Reader {
    pub fn start(pictures: Pictures) -> Self {
        SHELVES.iter().for_each(|shelf| shelf.state.store(EMPTY, Release));
        let work = match pictures {
            Pictures::Small => read_small,
            Pictures::Painted => paint_all,
            Pictures::Layers => read_layers,
        };
        let thread = Thread::spawn_with_stack(work, 256 * 1024, "forger-pictures").ok();
        if thread.is_none() {
            anyos_std::println!("forger: no thread for the pictures, waiting for them");
            work();
        }
        Self { thread, pictures }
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

    /// Hands over all kinds of the coarse tiles for graphics cards.
    pub fn coarse(&self, idle: impl FnMut(), mut show: impl FnMut(usize, &[u8])) {
        let file = self.wait(COARSE, idle);
        let kinds = if self.pictures == Pictures::Layers { store::KINDS } else { 2 };
        file[store::HEAD..].chunks_exact((file.len() - store::HEAD) / kinds).enumerate().for_each(|(i, picture)| show(i, picture));
    }

    /// The next finished large picture and its kind, see `store::LAYERS`.
    pub fn next(&mut self) -> Option<(usize, Vec<u8>)> {
        (0..store::KINDS).find_map(|i| Some((i, take(LARGE + i)?)))
    }

    /// Nothing comes any more.
    pub fn done(&mut self) -> bool {
        if self.thread.as_mut().is_some_and(|t| t.try_join().is_some()) {
            self.thread = None;
        }
        self.thread.is_none() && SHELVES[LARGE..].iter().all(|shelf| shelf.state.load(Acquire) == EMPTY)
    }
}
