//! KUSER_SHARED_DATA: one page at a fixed address that every Windows program
//! can read and none can write. The runtimes of Go and .NET take the time and
//! the features of the processor from it instead of asking the system.
//!
//! The layout is the same on every processor. What differs, the list of
//! features and the machine, comes from `processor`. A field that is not set
//! here is zero. Only values that are true belong in it.
use super::processor;
use crate::memory::{address::{PhysAddr, VirtAddr}, physical, virtual_mem, vma};
use crate::sync::spinlock::Spinlock;
use core::sync::atomic::{fence, AtomicBool, AtomicU32, AtomicU64, Ordering};

pub(crate) const ADDRESS: u64 = 0x7ffe_0000;
const SIZE: u64 = 4096;
/// Windows hands out addresses in steps of this size.
const GRANULE: u64 = 0x1_0000;

const TICK_COUNT_MULTIPLIER: usize = 0x004;
const INTERRUPT_TIME: usize = 0x008;
const SYSTEM_TIME: usize = 0x014;
const IMAGE_NUMBERS: usize = 0x02c;
const SYSTEM_ROOT: usize = 0x030;
/// The Windows build that programs see unless the launcher selects another.
pub(super) const DEFAULT_BUILD: u32 = 19045;
const BUILD_NUMBER: usize = 0x260;
const PRODUCT_TYPE: usize = 0x264;
const PRODUCT_TYPE_IS_VALID: usize = 0x268;
const NATIVE_ARCHITECTURE: usize = 0x26a;
const MAJOR_VERSION: usize = 0x26c;
const PROCESSOR_FEATURES: usize = 0x274;
const PHYSICAL_PAGES: usize = 0x2e8;
const COUNTER_FREQUENCY: usize = 0x300;
const TICK_COUNT: usize = 0x320;
const PROCESSOR_COUNT: usize = 0x3c0;
const GROUP_COUNT: usize = 0x3c4;

/// Feature numbers below this one have a byte in the page.
const FEATURES: usize = 64;
/// Programs multiply the ticks by this and divide by 2^24: 15.625 ms each.
const MULTIPLIER: u32 = 0x0fa0_0000;
const TICKS_100NS: u64 = 156_250;
/// Between 1601 and 1970 in units of 100 ns.
const EPOCH: u64 = 11_644_473_600 * 10_000_000;

#[repr(C, align(4096))]
struct Page([AtomicU32; SIZE as usize / 4]);
static PAGE: Page = Page([const { AtomicU32::new(0) }; SIZE as usize / 4]);
static READY: AtomicBool = AtomicBool::new(false);
static FIRST: Spinlock<()> = Spinlock::new(());

impl Page {
    /// Set a field that has been zero so far. Twice the same does no harm.
    fn put(&self, at: usize, bytes: &[u8]) {
        for (at, &byte) in (at..).zip(bytes) {
            self.0[at / 4].fetch_or(u32::from(byte) << (at % 4 * 8), Ordering::Relaxed);
        }
    }

    /// KSYSTEM_TIME: low word, high word, high word again. Readers start again
    /// if the high ones differ. Some take the first two words with one load,
    /// so they change together where the address allows it.
    fn time(&self, at: usize, value: u64) {
        let (low, high) = (value as u32, (value >> 32) as u32);
        self.0[at / 4 + 2].store(high, Ordering::Relaxed);
        fence(Ordering::Release);
        if at % 8 == 0 {
            // SAFETY: both words are in the page, and the address is a multiple of 8.
            let both = unsafe { &*(&raw const self.0[at / 4]).cast::<AtomicU64>() };
            both.store(value, Ordering::Release);
        } else {
            self.0[at / 4].store(low, Ordering::Release);
            self.0[at / 4 + 1].store(high, Ordering::Release);
        }
    }

    fn fill(&self) {
        self.put(TICK_COUNT_MULTIPLIER, &MULTIPLIER.to_le_bytes());
        self.put(IMAGE_NUMBERS, &processor::MACHINE.to_le_bytes());
        self.put(IMAGE_NUMBERS + 2, &processor::MACHINE.to_le_bytes());
        for (at, unit) in (SYSTEM_ROOT..).step_by(2).zip("C:\\Windows".encode_utf16()) {
            self.put(at, &unit.to_le_bytes());
        }
        // The same version as in the process environment block.
        self.put(BUILD_NUMBER, &DEFAULT_BUILD.to_le_bytes());
        self.put(MAJOR_VERSION, &10u32.to_le_bytes());
        self.put(PRODUCT_TYPE, &1u32.to_le_bytes()); // a workstation
        self.put(PRODUCT_TYPE_IS_VALID, &[1]);
        self.put(NATIVE_ARCHITECTURE, &processor::ARCHITECTURE.to_le_bytes());
        for feature in processor::features().filter(|&feature| feature < FEATURES) {
            self.put(PROCESSOR_FEATURES + feature, &[1]);
        }
        self.put(PHYSICAL_PAGES, &(physical::total_frames() as u32).to_le_bytes());
        self.put(COUNTER_FREQUENCY, &10_000_000u64.to_le_bytes());
        self.put(PROCESSOR_COUNT, &(crate::arch::hal::cpu_count() as u32).to_le_bytes());
        self.put(GROUP_COUNT, &[1]);
    }

    fn set_times(&self) {
        let running = crate::arch::hal::timer_elapsed_ns() / 100;
        self.time(INTERRUPT_TIME, running);
        self.time(SYSTEM_TIME, crate::time::wall_clock_unix_ns() / 100 + EPOCH);
        self.time(TICK_COUNT, running / TICKS_100NS);
    }
}

/// The timer of one processor calls this, always the same one.
pub(crate) fn tick() {
    if READY.load(Ordering::Acquire) {
        PAGE.set_times();
    }
}

/// Whether this is the frame of the page, which other processes may read.
pub(crate) fn is_frame(frame: u64) -> bool {
    virtual_mem::virt_to_phys(VirtAddr::new(&raw const PAGE as u64)) == Some(frame)
}

/// Show the page to a new program. The first one fills it, when all
/// processors have reported what they can do.
pub(crate) fn show(pd: PhysAddr) -> Result<(), &'static str> {
    {
        // Only the timer writes once the page is ready.
        let _first = FIRST.lock();
        if !READY.load(Ordering::Acquire) {
            PAGE.fill();
            PAGE.set_times();
            READY.store(true, Ordering::Release);
        }
    }
    if !vma::alloc_fixed_region64(pd, ADDRESS, GRANULE) {
        return Err("wxe: the shared system page is not free");
    }
    let frame = virtual_mem::virt_to_phys(VirtAddr::new(&raw const PAGE as u64))
        .ok_or("wxe: the shared system page has no frame")?;
    // The frame stays with the kernel when the program ends.
    let flags = virtual_mem::PAGE_USER | virtual_mem::page_nx_flag() | virtual_mem::PTE_BORROWED;
    if virtual_mem::map_page_in_pd(pd, VirtAddr::new(ADDRESS), PhysAddr::new(frame), flags) {
        Ok(())
    } else {
        Err("wxe: no memory for the shared system page")
    }
}

/// What VirtualQuery says about it: start, end, first and current protection,
/// and the type. The rest of the granule is reserved and has no pages.
pub(crate) fn region(page: u64) -> Option<(u64, u64, u32, u32, u32)> {
    const PAGE_READONLY: u32 = 2;
    const MEM_PRIVATE: u32 = 0x20000;
    let (end, protection) = match page.checked_sub(ADDRESS)? {
        0..SIZE => (ADDRESS + SIZE, PAGE_READONLY),
        SIZE..GRANULE => (ADDRESS + GRANULE, 0),
        _ => return None,
    };
    Some((ADDRESS, end, PAGE_READONLY, protection, MEM_PRIVATE))
}

#[cfg(feature = "kunit")]
pub(crate) fn test(ctx: &mut crate::kunit::TestContext) {
    use virtual_mem::foreign;
    let Some(pd) = virtual_mem::create_user_page_directory_no_low_identity() else {
        ctx.expect_true(false, "page tables allocated");
        return;
    };
    let before = physical::free_frame_count();
    vma::init_process(pd, 0);
    ctx.expect_true(show(pd).is_ok(), "page shown");
    ctx.expect_true(show(pd).is_err(), "nothing else gets the address");
    let entry = foreign::entry(pd, ADDRESS);
    let rights = virtual_mem::PAGE_USER | virtual_mem::PAGE_WRITABLE | virtual_mem::page_nx_flag();
    ctx.expect_true(entry & rights == rights & !virtual_mem::PAGE_WRITABLE, "readable only");
    let ends = [ADDRESS - 1, ADDRESS, ADDRESS + SIZE, ADDRESS + GRANULE].map(|page| region(page).map(|r| (r.1, r.3)));
    let expected = [None, Some((ADDRESS + SIZE, 2)), Some((ADDRESS + GRANULE, 0)), None];
    ctx.expect_true(ends == expected, "one page to read, the rest reserved");
    let mut seen = [0; 4];
    let mut read = |write| virtual_mem::debug_access::access(pd.as_u64(), ADDRESS + MAJOR_VERSION as u64, &mut seen, write);
    ctx.expect_true(matches!(read(true), virtual_mem::debug_access::Access::Denied), "no other process writes it");
    ctx.expect_true(matches!(read(false), virtual_mem::debug_access::Access::Done), "other processes read it");
    ctx.expect_true(u32::from_le_bytes(seen) == 10, "and find the version");
    let word = |at: usize| PAGE.0[at / 4].load(Ordering::Acquire);
    let time = |at: usize| u64::from(word(at + 4)) << 32 | u64::from(word(at));
    ctx.expect_true(word(MAJOR_VERSION) == 10 && word(BUILD_NUMBER) == DEFAULT_BUILD, "version");
    ctx.expect_true(word(SYSTEM_ROOT) == u32::from(b'C') | u32::from(b':') << 16, "folder of the system");
    let (running, now) = (time(INTERRUPT_TIME), time(SYSTEM_TIME));
    ctx.expect_true(word(INTERRUPT_TIME + 4) == word(INTERRUPT_TIME + 8), "both high words agree");
    let start = crate::arch::hal::timer_elapsed_ns();
    while crate::arch::hal::timer_elapsed_ns() - start < 50_000_000 {
        crate::task::scheduler::sleep_until(crate::arch::hal::timer_current_ticks().wrapping_add(10));
    }
    let (later, then) = (time(INTERRUPT_TIME), time(SYSTEM_TIME));
    ctx.expect_true(later - running >= 400_000, "time goes on");
    ctx.expect_true((later - running).abs_diff(then - now) < 20_000, "both times run alike");
    let milliseconds = time(TICK_COUNT) * u64::from(word(TICK_COUNT_MULTIPLIER)) >> 24;
    ctx.expect_true((later / 10_000).abs_diff(milliseconds) < 40, "ticks give the same time");
    vma::destroy_process(pd);
    virtual_mem::destroy_user_page_directory(pd);
    ctx.expect_true(physical::free_frame_count() >= before, "the page stays with the kernel");
    ctx.expect_true(word(MAJOR_VERSION) == 10, "and keeps its contents");
}
