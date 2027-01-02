// SPDX-License-Identifier: MIT
//! What becomes of the image of a driver of a graphics card once the driver has ended.
//! `places` keeps the book, this is the memory.
//!
//! An image that nothing can run in any more is taken out of the address space. Its
//! memory stays with the card and the file: an address that somebody has kept, the card
//! included, then never leads to memory of others. The next start of the same file fills
//! it anew and gets the same address.
use super::{
    context::{self, Domain},
    executive, image::Image, interrupt, memory,
    cellar::{Cellar, LARGE},
    places::{Card, Hash, Places, Refused, Rest},
};
use crate::{
    drivers::pci::{self, PciDevice},
    memory::address::PhysAddr,
    sync::spinlock::Spinlock,
};
use alloc::{string::String, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

static BOOK: Spinlock<Places> = Spinlock::new(Places::new());

struct Kept {
    at: u64,
    bytes: usize,
    card: Card,
    name: String,
    /// The memory of the image, in order
    frames: Vec<PhysAddr>,
}
static KEPT: Spinlock<Vec<Kept>> = Spinlock::new(Vec::new());

/// How far the driver of a domain has come. The start of a driver sets it.
pub(super) struct Mark {
    /// Where its image lies, until that has been decided. Zero for all other drivers.
    at: AtomicU64,
    unloaded: AtomicBool,
    stopped: AtomicBool,
    broken: AtomicBool,
}
impl Mark {
    pub(super) const fn new() -> Self {
        Self {
            at: AtomicU64::new(0),
            // Before the first call into it
            unloaded: AtomicBool::new(true),
            stopped: AtomicBool::new(true),
            broken: AtomicBool::new(false),
        }
    }
    pub(super) fn lies(&self, at: u64) {
        self.at.store(at, Ordering::Release);
    }
    /// The driver is loaded from now on, or has unloaded itself.
    pub(super) fn loaded(&self, now: bool) {
        self.unloaded.store(!now, Ordering::Release);
    }
    /// The card works from now on, or the driver has stopped it.
    pub(super) fn works(&self, now: bool) {
        self.stopped.store(!now, Ordering::Release);
    }
    /// It crashed or was cut off. That stays.
    pub(super) fn breaks(&self) {
        self.broken.store(true, Ordering::Release);
    }
}

/// The address for an image, which `install` fills next
pub(super) fn place(card: Card, hash: &Hash, bytes: usize, name: &str) -> Result<u64, String> {
    let taken = BOOK.lock().take(card, hash, bytes, || memory::reserve(bytes));
    match taken {
        Ok((at, again)) => {
            if !again {
                KEPT.lock().push(Kept { at, bytes, card, name: name.into(), frames: Vec::new() });
            }
            crate::serial_println!("NT driver {}: {} place for its image", name, if again { "the former" } else { "a new" });
            Ok(at)
        }
        Err(Refused::Full) => Err("driver address space is full".into()),
        Err(Refused::Left) => {
            Err("this driver did not end properly several times, restart the computer".into())
        }
    }
}
/// Every page comes from the file, also those for data.
pub(super) fn install(image: &Image, at: u64) -> Result<(), String> {
    let mut frames = frames(at);
    let result = memory::install(image, at, &mut frames);
    keep(at, frames);
    result
}
fn frames(at: u64) -> Vec<PhysAddr> {
    KEPT.lock().iter_mut().find(|k| k.at == at).map(|k| core::mem::take(&mut k.frames)).unwrap_or_default()
}
fn keep(at: u64, frames: Vec<PhysAddr>) {
    if let Some(k) = KEPT.lock().iter_mut().find(|k| k.at == at) {
        k.frames = frames;
    }
}
/// No code of the image has run, and it is not in the address space.
pub(super) fn unused(at: u64) {
    let rest = Rest { unloaded: true, quiet: true, ..Rest::default() };
    let mut book = BOOK.lock();
    if book.end(at, &rest).is_some() {
        book.free(at);
    }
}

/// So long threads of a driver that has unloaded itself may take to end.
const PATIENCE_MS: u32 = 1000;

/// The driver of this domain has ended, and its card has been reset if it can be. Decides
/// once what becomes of the image. The calling thread does not go back into it.
pub(super) fn ended(domain: &'static Domain, p: &PciDevice, reset: bool) {
    let mark = &domain.mark;
    let at = mark.at.swap(0, Ordering::AcqRel);
    if at == 0 {
        return;
    }
    let (unloaded, broken) = (mark.unloaded.load(Ordering::Acquire), || mark.broken.load(Ordering::Acquire));
    // From then on no new one starts either.
    let empty = context::within(PATIENCE_MS, || context::close(domain));
    // The card may know addresses in the image. It reaches no memory any more, and will
    // not after the next start: it was reset, or its driver had stopped it.
    let silent = pci::bus_master(p, false) && (reset || mark.stopped.load(Ordering::Acquire));
    let rest = Rest {
        unloaded, broken: broken(), threads: if empty { 0 } else { context::threads(domain).max(1) }, quiet: silent, reset,
    };
    crate::serial_println!("NT driver: image at {:#x}: {:?}", at, rest);
    let Some(bytes) = BOOK.lock().end(at, &rest) else {
        crate::serial_println!("NT driver: its image stays, {} of this card so far", BOOK.lock().left(super::place(p)));
        return;
    };
    // All of this is for threads of the domain, and there are none.
    let (calls, timers, work) = (domain.forget_calls(), domain.forget_timers(), domain.work.forget());
    let mut locks = executive::forget_range(at, bytes as u64);
    let blocks = CELLAR.lock().ended(at);
    for (block, size) in &blocks {
        locks += executive::forget_range(*block as u64, *size as u64);
    }
    super::objects::deferred::end(domain);
    let events = executive::events::end(domain);
    let vectors = interrupt::end(p, &domain.line);
    memory::hide(at, bytes);
    BOOK.lock().free(at);
    crate::serial_println!(
        "NT driver: its image is out of use, left over: {} calls, {} timers, {} work items, {} locks, {} events, {} interrupts, {} blocks with {} KiB",
        calls, timers, work, locks, events, vectors, blocks.len(), blocks.iter().map(|b| b.1).sum::<usize>() >> 10
    );
}

static CELLAR: Spinlock<Cellar> = Spinlock::new(Cellar::new());
/// Pool memory for the driver of the present thread, see `cellar`
pub(super) fn allocate(bytes: usize) -> *mut u8 {
    let at = (bytes >= LARGE).then(context::domain).flatten().map_or(0, |d| d.mark.at.load(Ordering::Acquire));
    if at == 0 {
        return memory::allocate(bytes);
    }
    let former = CELLAR.lock().take(at, bytes);
    if let Some(block) = former {
        // SAFETY: a block of this size that nobody else has
        unsafe { core::ptr::write_bytes(block as *mut u8, 0, bytes) };
        return block as *mut u8;
    }
    let block = memory::allocate(bytes);
    if !block.is_null() {
        CELLAR.lock().given(at, block as usize, bytes);
    }
    block
}
/// Whether this block can go back to the heap. Asked for every one, as there are several
/// ways to free what came from the pool, such as `RtlFreeUnicodeString`.
pub(super) fn can_go(block: *mut u8) -> bool {
    // Only large ones start at a page.
    block as usize % LARGE != 0 || CELLAR.lock().freed(block as usize)
}

/// The name of the service whose image lies there, for drivers of graphics cards
pub(super) fn name(at: u64) -> Option<String> {
    KEPT.lock().iter().find(|k| k.at == at).map(|k| k.name.clone())
}

/// Which driver an address belongs or belonged to. For a thread that runs there without
/// one: the system stops, and nobody would find the place otherwise.
pub(super) fn tell(address: u64) {
    let Some(all) = KEPT.try_lock() else { return };
    if let Some(k) = all.iter().find(|k| address.wrapping_sub(k.at) < k.bytes as u64) {
        crate::serial_println!(
            "NT driver: {:#x} is {:#x} in the image of {}, card {:02x}:{:02x}.{}",
            address, address - k.at, k.name, k.card.0, k.card.1, k.card.2
        );
    }
}
