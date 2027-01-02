//! Builds distant regions on a thread of its own, so no picture waits.

use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering::*};

use anyos_std::process::Thread;

use crate::block;
use crate::land::kept::Kept;
use crate::mesh::distant::{self, Region, SIDE};
use crate::world::{Made, World};

/// What to build: a region of a world with the changes people made there.
pub struct Order {
    pub of: Made,
    pub key: (i32, i32),
    pub fine: bool,
    pub blooming: bool,
    pub changes: Vec<([i32; 3], block::Id)>,
    /// Chunks without new flowers.
    pub trodden: Vec<[i32; 3]>,
    pub cities: Vec<alloc::sync::Arc<crate::land::city::City>>,
    pub ford: Option<alloc::sync::Arc<crate::land::ford::Ford>>,
}

pub struct Done {
    pub of: Made,
    pub key: (i32, i32),
    pub region: Region,
}

/// A place for one thing on its way to the other side.
struct Shelf<T> {
    full: AtomicBool,
    thing: UnsafeCell<Option<T>>,
}

// Whoever finds it empty may fill it, and there is one of each side.
unsafe impl<T: Send> Sync for Shelf<T> {}

impl<T> Shelf<T> {
    const fn new() -> Self {
        Self { full: AtomicBool::new(false), thing: UnsafeCell::new(None) }
    }

    fn free(&self) -> bool {
        !self.full.load(Acquire)
    }

    fn put(&self, thing: T) {
        // SAFETY: only the giving side touches an empty shelf.
        unsafe { *self.thing.get() = Some(thing) };
        self.full.store(true, Release);
    }

    fn take(&self) -> Option<T> {
        if self.free() {
            return None;
        }
        // SAFETY: only the taking side touches a full shelf.
        let thing = unsafe { (*self.thing.get()).take() };
        self.full.store(false, Release);
        thing
    }
}

static ORDER: Shelf<Order> = Shelf::new();
static DONE: Shelf<Done> = Shelf::new();

const NEVER: u8 = 0;
const RUNS: u8 = 1;
const FAILED: u8 = 2;
static STATE: AtomicU8 = AtomicU8::new(NEVER);

/// Hand over the next order if the thread has room for it.
pub fn ready() -> bool {
    if STATE.load(Relaxed) == NEVER {
        let started = Thread::spawn_with_stack(run, 512 * 1024, "forger-far").map(core::mem::forget).is_ok();
        STATE.store(if started { RUNS } else { FAILED }, Relaxed);
        if !started {
            anyos_std::println!("forger: no thread for the distant land");
        }
    }
    STATE.load(Relaxed) == RUNS && ORDER.free()
}

pub fn order(order: Order) {
    ORDER.put(order);
}

pub fn done() -> Option<Done> {
    DONE.take()
}

fn run() {
    let mut last: Option<(Made, World)> = None;
    loop {
        let Some(order) = ORDER.take() else {
            anyos_std::process::sleep(4);
            continue;
        };
        // Chunks of another world look like those of this one.
        if last.as_ref().is_none_or(|(of, _)| *of != order.of) {
            let mut fresh = order.of.again();
            fresh.shallow = true;
            last = Some((order.of, fresh));
        }
        let Some((_, world)) = &mut last else { continue };
        world.blooming = order.blooming;
        let region = build(world, &order);
        while !DONE.free() {
            anyos_std::process::sleep(2);
        }
        DONE.put(Done { of: order.of, key: order.key, region });
    }
}

fn build(world: &mut World, order: &Order) -> Region {
    let (x0, z0) = (order.key.0 * SIDE - 1, order.key.1 * SIDE - 1);
    let around = |v: i32, from: i32| (from..from + SIDE + 2).contains(&v);
    // Chunks shared with the last region stay, if nobody changed them.
    let differs = |world: &World| {
        let from = [x0 * 16, z0 * 16];
        !world.changes(from, (SIDE + 2) * 16).eq(order.changes.iter().copied())
    };
    let same = world.lines.cities.len() == order.cities.len() && world.lines.cities.iter().zip(&order.cities).all(|(a, b)| alloc::sync::Arc::ptr_eq(a, b));
    let still = match (&world.lines.ford, &order.ford) {
        (Some(a), Some(b)) => alloc::sync::Arc::ptr_eq(a, b),
        (a, b) => a.is_none() && b.is_none(),
    };
    if !same || !still || differs(world) {
        world.chunks.clear();
    }
    world.lines.cities = order.cities.clone();
    world.lines.ford = order.ford.clone();
    world.lines.trodden = Kept::of(&order.trodden);
    world.modifications = order.changes.iter().map(|&([x, y, z], id)| ((x, y, z), id)).collect();
    world.chunks.retain(|&(x, z), _| around(x, x0) && around(z, z0));
    for (z, x) in (z0..z0 + SIDE + 2).flat_map(|z| (x0..x0 + SIDE + 2).map(move |x| (z, x))) {
        world.generate_chunk(x, z);
    }
    distant::region(world, [order.key.0, order.key.1], order.fine)
}
