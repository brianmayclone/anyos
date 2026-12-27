//! One page on all processors: while one replaces its entry again and again,
//! the others copy from it, look it up, and release the tables beside it.

use super::*;
use crate::arch::hal;
use crate::memory::user_copy;
use crate::task::scheduler;
use core::sync::atomic::AtomicU32;

const PAGE: u64 = 0x5000_0000;
/// In tables of its own, which are released with the page.
const BESIDE: u64 = PAGE + (1 << 30);
const RIGHTS: u64 = PAGE_USER | PAGE_WRITABLE;
const ROUNDS: usize = 4000;

static SPACE: AtomicU64 = AtomicU64::new(0);
static FRAMES: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
static RUNNING: AtomicU32 = AtomicU32::new(0);
static CHANGING: AtomicBool = AtomicBool::new(false);
static WRONG: AtomicU32 = AtomicU32::new(0);
static LOOKS: AtomicU32 = AtomicU32::new(0);

fn space() -> PhysAddr {
    PhysAddr::new(SPACE.load(Ordering::Acquire))
}

/// Runs until the page no longer changes. `look` returns false for a mistake.
fn beside(look: impl Fn() -> bool) {
    let mut looks = 0u32;
    while CHANGING.load(Ordering::Acquire) {
        if !look() {
            WRONG.fetch_add(1, Ordering::Relaxed);
        }
        LOOKS.fetch_add(1, Ordering::Relaxed);
        looks += 1;
        // With a single processor the others need a turn as well.
        if looks % 256 == 0 {
            scheduler::sleep_until(hal::timer_current_ticks().wrapping_add(1));
        }
    }
    RUNNING.fetch_sub(1, Ordering::Release);
    scheduler::exit_current(0);
    loop {
        scheduler::schedule();
    }
}

/// The processor itself uses the page. Each frame holds its number.
extern "C" fn copies() {
    beside(|| {
        let mut got = [0u8; 8];
        // SAFETY: `got` belongs to the kernel, the page to the space.
        let done = foreign::attached(space(), || unsafe {
            user_copy::copy(got.as_mut_ptr(), PAGE as *const u8, got.len())
        });
        done && matches!(u64::from_le_bytes(got), 1 | 2)
    })
}

extern "C" fn looks_up() {
    beside(|| {
        let entry = read_in(space().as_u64(), PAGE);
        is_mapped_in_pd(space(), VirtAddr::new(BESIDE));
        FRAMES.iter().any(|frame| frame.load(Ordering::Relaxed) == entry & ADDR_MASK)
    })
}

extern "C" fn releases() {
    beside(|| {
        let page = VirtAddr::new(BESIDE);
        let Some(frame) = physical::alloc_frame() else { return false };
        let mapped = map_page_in_pd(space(), page, frame, RIGHTS);
        unmap_page_in_pd(space(), page);
        reclaim_in(space().as_u64(), page, FRAME_SIZE as u64);
        physical::free_frame(frame);
        mapped
    })
}

/// Returns how often the others looked, or None after a mistake.
pub(crate) fn one_page_on_all_processors() -> Option<u32> {
    let pd = create_user_page_directory()?;
    let frames = [physical::alloc_frame()?, physical::alloc_frame()?];
    for (i, frame) in frames.into_iter().enumerate() {
        zero_frame(frame);
        // SAFETY: a fresh frame of RAM.
        unsafe { physmap::phys_to_virt(frame)?.cast::<u64>().write_volatile(i as u64 + 1) };
        FRAMES[i].store(frame.as_u64(), Ordering::Release);
    }
    let page = VirtAddr::new(PAGE);
    let mut good = map_page_in_pd(pd, page, frames[0], RIGHTS);
    SPACE.store(pd.as_u64(), Ordering::Release);
    WRONG.store(0, Ordering::Relaxed);
    LOOKS.store(0, Ordering::Relaxed);
    CHANGING.store(true, Ordering::Release);
    let others: [(extern "C" fn(), &str); 3] = [(copies, "copies"), (looks_up, "looks_up"), (releases, "releases")];
    RUNNING.store(others.len() as u32, Ordering::Release);
    for (run, name) in others {
        scheduler::spawn(run, 100, name);
    }
    // At least so many changes, and more until the others were at work.
    let mut round = 0;
    let start = hal::timer_elapsed_ns();
    while round < ROUNDS || (LOOKS.load(Ordering::Relaxed) < 1000 && hal::timer_elapsed_ns() - start < 5_000_000_000) {
        round += 1;
        good &= map_page_in_pd(pd, page, frames[round % 2], RIGHTS);
        if round % 64 == 0 {
            scheduler::schedule();
        }
    }
    CHANGING.store(false, Ordering::Release);
    while RUNNING.load(Ordering::Acquire) != 0 {
        scheduler::schedule();
    }
    unmap_page_in_pd(pd, page);
    destroy_user_page_directory(pd);
    frames.into_iter().for_each(physical::free_frame);
    let (looks, wrong) = (LOOKS.load(Ordering::Relaxed), WRONG.load(Ordering::Relaxed));
    crate::serial_println!("[kunit] {} changes, {} looks beside them, {} wrong", round, looks, wrong);
    (good && wrong == 0).then_some(looks)
}
