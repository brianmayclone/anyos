//! Kernel services for modules, see `drivers/module/include/anyos_module.h`.
use super::{device::*, live::{Kind, Use}, window};
use crate::{
    arch::x86::{pit, smp},
    drivers::{
        pci::{self, config_access, PciDevice},
        pci_msi,
    },
    memory::{
        address::{PhysAddr, VirtAddr},
        physical, physmap, virtual_mem, FRAME_SIZE,
    },
    sync::spinlock::Spinlock,
    syscall::handlers::helpers,
    task::scheduler,
};
use alloc::{boxed::Box, collections::VecDeque, vec::Vec};
use core::{
    alloc::Layout,
    ffi::{c_char, c_void, CStr},
    ptr::null_mut,
    sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicUsize, Ordering},
};

struct Export(&'static str, *const ());
unsafe impl Sync for Export {}

macro_rules! exports {
    ($($name:ident)*) => {
        static EXPORTS: &[Export] = &[$(Export(stringify!($name), $name as *const ())),*];
    };
}
exports! {
    ak_log ak_log_from ak_alloc ak_free ak_pages_alloc ak_pages_free ak_ram ak_physical
    ak_map_pages ak_map_range ak_unmap ak_time_ns ak_calendar_us ak_spin_us
    ak_relax ak_screen
    ak_sleep_us ak_thread ak_thread_id ak_cpu ak_cpus ak_cpu_hz
    ak_semaphore_new ak_semaphore_free ak_down ak_try_down ak_up
    ak_pci_at ak_pci_bars ak_pci_read ak_pci_write ak_irq_open ak_irq_close
    ak_device_new ak_device_free ak_fd_new ak_fd_file ak_fd_close ak_area_page ak_area_revoke
    ak_interrupted ak_privileged ak_process ak_user_present
    ak_file ak_random ak_user_hold ak_user_release ak_user_same ak_from_user ak_to_user ak_memory ak_acpi ak_backlight ak_gpu_temperature ak_power ak_program_32bit
    ak_display ak_display_begin ak_display_copy ak_display_modes
}

pub fn lookup(name: &str) -> Option<u64> {
    EXPORTS.iter().find(|e| e.0 == name).map(|e| e.1 as u64)
}
/// The same for a driver that the owner of the computer installed. It gets its
/// own way to devices, whatever thread it asks from.
pub fn lookup_own(name: &str) -> Option<u64> {
    match name {
        "ak_pci_at" => Some(own_pci_at as *const () as u64),
        "ak_pci_bars" => Some(own_pci_bars as *const () as u64),
        "ak_pci_write" => Some(own_pci_write as *const () as u64),
        _ => lookup(name),
    }
}

/// The only devices that drivers of a visit find, each with its windows once a
/// driver asked for them.
#[cfg(feature = "signed-drivers")]
pub(super) static VISITED: Spinlock<Vec<Visited>> = Spinlock::new(Vec::new());
#[cfg(feature = "signed-drivers")]
pub(super) struct Visited {
    pub name: alloc::string::String,
    pub at: (u8, u8, u8),
    pub bars: [Bar; 6],
}

/// For drivers that came from outside, each for one device. Whatever it asks for
/// by mistake is refused. It could still do everything on purpose, that is why
/// it needs a signature.
#[cfg(feature = "signed-drivers")]
pub fn lookup_visit(name: &str) -> Option<u64> {
    match name {
        "ak_pci_at" => Some(anyos_visit_pci_at as *const () as u64),
        "ak_pci_bars" => Some(visit_pci_bars as *const () as u64),
        "ak_pci_read" => Some(visit_pci_read as *const () as u64),
        "ak_pci_write" => Some(visit_pci_write as *const () as u64),
        "ak_irq_open" => Some(visit_irq_open as *const () as u64),
        "ak_map_range" => Some(visit_map_range as *const () as u64),
        _ if super::signed::service(name) => lookup(name),
        _ => None,
    }
}
// Tells `visit_pci_at` which code has called.
#[cfg(feature = "signed-drivers")]
core::arch::global_asm!(
    ".globl anyos_visit_pci_at",
    "anyos_visit_pci_at:",
    "mov rdx, [rsp]",
    "jmp {}",
    sym visit_pci_at,
);
#[cfg(feature = "signed-drivers")]
extern "C" {
    fn anyos_visit_pci_at(index: u32, out: *mut Pci) -> i32;
}
#[cfg(feature = "signed-drivers")]
unsafe fn visited(p: *const Pci) -> bool {
    VISITED.lock().iter().any(|v| v.at == ((*p).bus, (*p).slot, (*p).function))
}
#[cfg(feature = "signed-drivers")]
unsafe extern "C" fn visit_pci_at(index: u32, out: *mut Pci, caller: u64) -> i32 {
    // Several drivers run, and each may ask at any time and in any thread.
    let mine = super::live::name_at(caller).and_then(|name| super::signed::device_of(&name));
    pci_at(index, out, |d| mine == Some((d.bus, d.device, d.function)))
}
#[cfg(feature = "signed-drivers")]
unsafe extern "C" fn visit_pci_bars(p: *mut Pci) {
    (*p).bar = [Bar::default(); 6];
    if visited(p) {
        own_pci_bars(p);
        let at = ((*p).bus, (*p).slot, (*p).function);
        if let Some(visited) = VISITED.lock().iter_mut().find(|v| v.at == at) {
            visited.bars = (*p).bar;
        }
    }
}
#[cfg(feature = "signed-drivers")]
unsafe extern "C" fn visit_pci_read(p: *const Pci, offset: u32, width: u32, out: *mut u32) -> i32 {
    out.write(u32::MAX);
    if visited(p) { ak_pci_read(p, offset, width, out) } else { 0 }
}
/// Where the windows of the device are stays as it is.
#[cfg(feature = "signed-drivers")]
unsafe extern "C" fn visit_pci_write(p: *const Pci, offset: u32, width: u32, value: u32) -> i32 {
    let windows = offset < 0x28 && offset.saturating_add(width) > 0x10 || offset < 0x34 && offset.saturating_add(width) > 0x30;
    if visited(p) && !windows { own_pci_write(p, offset, width, value) } else { 0 }
}
#[cfg(feature = "signed-drivers")]
unsafe extern "C" fn visit_irq_open(p: *const Pci, handler: Entry, arg: *mut c_void) -> i32 {
    if visited(p) { ak_irq_open(p, handler, arg) } else { 0 }
}
#[cfg(feature = "signed-drivers")]
extern "C" fn visit_map_range(address: u64, bytes: u64, caching: i32) -> *mut u8 {
    let inside = |b: &Bar| address.checked_sub(b.address).and_then(|at| at.checked_add(bytes)).is_some_and(|end| end <= b.bytes);
    let known = VISITED.lock().iter().any(|v| v.bars.iter().any(inside));
    if known { ak_map_range(address, bytes, caching) } else { null_mut() }
}

unsafe extern "C" fn own_pci_at(index: u32, out: *mut Pci) -> i32 {
    pci_at(index, out, |d| !super::live::occupied(d))
}
unsafe extern "C" fn own_pci_bars(p: *mut Pci) {
    power::touch_own(((*p).bus, (*p).slot, (*p).function));
    ak_pci_bars(p);
}
unsafe extern "C" fn own_pci_write(p: *const Pci, offset: u32, width: u32, value: u32) -> i32 {
    power::touch_own(((*p).bus, (*p).slot, (*p).function));
    ak_pci_write(p, offset, width, value)
}

/// What modules hold at the moment, all together.
pub(super) const HELD: [&str; 4] = ["memory blocks", "pages", "mappings", "semaphores"];
const BLOCKS: usize = 0;
const PAGES: usize = 1;
const MAPPINGS: usize = 2;
const SEMAPHORES: usize = 3;
static COUNTS: [AtomicI64; HELD.len()] = [const { AtomicI64::new(0) }; HELD.len()];
fn count(what: usize, n: i64) {
    COUNTS[what].fetch_add(n, Ordering::Relaxed);
}
pub(super) fn held() -> [i64; HELD.len()] {
    core::array::from_fn(|i| COUNTS[i].load(Ordering::Relaxed))
}

// ---- text and memory ----

unsafe fn text<'a>(p: *const c_char) -> &'a str {
    CStr::from_ptr(p).to_str().unwrap_or("(invalid text)")
}
unsafe extern "C" fn ak_log(line: *const c_char) {
    crate::serial_println!("{}", text(line));
}
unsafe extern "C" fn ak_log_from(module: *const c_char, line: *const c_char) {
    crate::serial_println!("[module {}] {}", text(module), text(line));
    super::own::record(text(module), text(line));
}

const HEADER: usize = 16;
extern "C" fn ak_alloc(bytes: usize) -> *mut u8 {
    let layout = bytes.checked_add(HEADER).and_then(|n| Layout::from_size_align(n, 16).ok());
    let Some(layout) = layout.filter(|l| l.size() <= 256 << 20) else { return null_mut() };
    unsafe {
        let p = alloc::alloc::alloc_zeroed(layout);
        if p.is_null() {
            return p;
        }
        p.cast::<usize>().write(layout.size());
        count(BLOCKS, 1);
        p.add(HEADER)
    }
}
unsafe extern "C" fn ak_free(p: *mut u8) {
    if !p.is_null() {
        count(BLOCKS, -1);
        let base = p.sub(HEADER);
        let size = base.cast::<usize>().read();
        alloc::alloc::dealloc(base, Layout::from_size_align_unchecked(size, 16));
    }
}

fn clear(frame: PhysAddr, pages: usize) -> bool {
    let last = PhysAddr::new(frame.as_u64() + ((pages - 1) * FRAME_SIZE) as u64);
    match physmap::phys_to_virt(last).and_then(|_| physmap::phys_to_virt(frame)) {
        Some(p) => unsafe {
            p.write_bytes(0, pages * FRAME_SIZE);
            true
        },
        None => false,
    }
}
fn free_run(base: u64, pages: usize) {
    for i in 0..pages {
        physical::free_frame(PhysAddr::new(base + (i * FRAME_SIZE) as u64));
    }
}
unsafe extern "C" fn ak_pages_alloc(pages: usize, flags: u32, out: *mut u64) -> i32 {
    if pages == 0 {
        return 0;
    }
    if flags & 1 != 0 {
        let policy = physical::FrameAllocPolicy::Any;
        let Some(base) = physical::alloc_contiguous_with(pages, policy) else { return 0 };
        if !clear(base, pages) {
            free_run(base.as_u64(), pages);
            return 0;
        }
        out.write(base.as_u64());
        count(PAGES, pages as i64);
        return 1;
    }
    for i in 0..pages {
        let frame = physical::alloc_frame();
        if let Some(frame) = frame.filter(|&f| clear(f, 1)) {
            out.add(i).write(frame.as_u64());
            continue;
        }
        frame.map(physical::free_frame);
        count(PAGES, i as i64);
        ak_pages_free(i, 0, out);
        return 0;
    }
    count(PAGES, pages as i64);
    1
}
unsafe extern "C" fn ak_pages_free(pages: usize, flags: u32, list: *const u64) {
    count(PAGES, -(pages as i64));
    if flags & 1 != 0 {
        return free_run(list.read(), pages);
    }
    for i in 0..pages {
        physical::free_frame(PhysAddr::new(list.add(i).read()));
    }
}
extern "C" fn ak_ram(address: u64) -> *mut u8 {
    physmap::phys_to_virt(PhysAddr::new(address)).unwrap_or(null_mut())
}
extern "C" fn ak_physical(p: *const u8) -> u64 {
    let offset = (p as u64).wrapping_sub(physmap::PHYSMAP_BASE);
    if offset < physmap::limit() {
        return offset;
    }
    virtual_mem::virt_to_phys(VirtAddr::new(p as u64)).unwrap_or(0)
}

unsafe extern "C" fn ak_map_pages(list: *const u64, pages: usize, caching: i32) -> *mut u8 {
    let at = window::map(pages, caching, |i| list.add(i).read());
    count(MAPPINGS, at.is_some().into());
    at.unwrap_or(0) as *mut u8
}
extern "C" fn ak_map_range(address: u64, bytes: u64, caching: i32) -> *mut u8 {
    let page = FRAME_SIZE as u64;
    let start = address & !(page - 1);
    let Some(end) = address.checked_add(bytes).filter(|_| bytes != 0) else { return null_mut() };
    let pages = (end - start).div_ceil(page) as usize;
    match window::map(pages, caching, |i| start + i as u64 * page) {
        Some(at) => {
            count(MAPPINGS, 1);
            (at + address - start) as *mut u8
        }
        None => null_mut(),
    }
}
extern "C" fn ak_unmap(p: *mut u8, bytes: u64) {
    count(MAPPINGS, -i64::from(!p.is_null()));
    window::unmap(p as u64, bytes);
}

// ---- time and threads ----

pub(super) extern "C" fn ak_time_ns() -> u64 {
    pit::elapsed_100ns() * 100
}
extern "C" fn ak_calendar_us() -> u64 {
    crate::time::wall_clock_unix_ms() * 1000
}
fn spin_until(end: u64) {
    while pit::elapsed_100ns() < end {
        ak_relax();
    }
}
/// The owner of a lock may wait for this processor to drop translations.
extern "C" fn ak_relax() {
    if !crate::arch::hal::interrupts_enabled() {
        smp::poll_tlb_shootdown();
    }
    core::hint::spin_loop();
}
pub(super) extern "C" fn ak_spin_us(us: u32) {
    // The first unit has partly passed already.
    spin_until(pit::elapsed_100ns() + u64::from(us) * 10 + 1);
}
pub(super) extern "C" fn ak_sleep_us(us: u64) {
    if us == 0 {
        return scheduler::schedule();
    }
    let end = pit::elapsed_100ns().saturating_add(us.saturating_mul(10)).saturating_add(1);
    loop {
        let left = end.saturating_sub(pit::elapsed_100ns()) / 10;
        if left < 1000 {
            return spin_until(end);
        }
        scheduler::sleep_until(pit::get_ticks().wrapping_add((left / 1000).min(60_000) as u32));
    }
}

pub(super) type Entry = extern "C" fn(*mut c_void);
static STARTS: Spinlock<VecDeque<(Entry, usize, Use)>> = Spinlock::new(VecDeque::new());

/// All module threads are alike, so any new one may take any entry.
extern "C" fn thread_main() {
    // The context switch starts kernel threads with interrupts off.
    crate::arch::hal::enable_interrupts();
    let next = STARTS.lock().pop_front();
    if let Some((entry, arg, code)) = next {
        entry(arg as *mut c_void);
        // Only now is the thread out of the module's code.
        drop(code);
    }
    scheduler::exit_current(0);
}
pub(super) extern "C" fn ak_thread(entry: Entry, arg: *mut c_void) -> i32 {
    let code = Use::of(entry as u64, Kind::Thread);
    let mut starts = STARTS.lock();
    if starts.try_reserve(1).is_err() {
        return 0;
    }
    starts.push_back((entry, arg as usize, code));
    drop(starts);
    if scheduler::spawn(thread_main, 100, "driver-module") != 0 {
        return 1;
    }
    STARTS.lock().retain(|s| s.1 != arg as usize || s.0 as usize != entry as usize);
    0
}
/// Run a function of the kernel in such a thread.
pub(super) fn thread<T: Sync>(entry: fn(usize), arg: &'static T) -> bool {
    extern "C" fn first(job: *mut c_void) {
        let (entry, arg) = *unsafe { Box::from_raw(job as *mut (fn(usize), usize)) };
        entry(arg);
    }
    let job = Box::into_raw(Box::new((entry, arg as *const T as usize)));
    let started = ak_thread(first, job as *mut c_void) != 0;
    if !started {
        drop(unsafe { Box::from_raw(job) });
    }
    started
}
/// Process and its name, 0 for a kernel thread.
unsafe extern "C" fn ak_process(name: *mut [u8; 32]) -> u32 {
    if scheduler::current_thread_page_directory().is_none() {
        return 0;
    }
    if !name.is_null() {
        name.write(scheduler::current_thread_name());
        (*name)[31] = 0;
    }
    scheduler::process_leader_tid()
}
extern "C" fn ak_thread_id() -> u32 {
    scheduler::current_tid()
}
extern "C" fn ak_cpu() -> u32 {
    smp::current_cpu_id().into()
}
extern "C" fn ak_cpus() -> u32 {
    smp::cpu_count().into()
}
extern "C" fn ak_cpu_hz() -> u64 {
    pit::tsc_hz()
}

// ---- semaphores ----

pub(super) struct Count {
    free: u32,
    waiting: Vec<u32>,
}
pub(super) type Semaphore = Spinlock<Count>;

extern "C" fn ak_semaphore_new(free: u32) -> *mut Semaphore {
    count(SEMAPHORES, 1);
    semaphore(free)
}
pub(super) fn semaphore(free: u32) -> *mut Semaphore {
    Box::into_raw(Box::new(Spinlock::new(Count { free, waiting: Vec::new() })))
}
unsafe extern "C" fn ak_semaphore_free(s: *mut Semaphore) {
    if !s.is_null() {
        count(SEMAPHORES, -1);
        drop(Box::from_raw(s));
    }
}
unsafe extern "C" fn ak_try_down(s: *const Semaphore) -> i32 {
    let mut count = (*s).lock();
    let taken = count.free > 0;
    count.free -= u32::from(taken);
    taken.into()
}
pub(super) unsafe extern "C" fn ak_down(s: *const Semaphore, timeout_us: u64) -> i32 {
    let tid = scheduler::current_tid();
    let end = pit::get_ticks64().saturating_add(timeout_us.div_ceil(1000));
    loop {
        let mut count = (*s).lock();
        count.waiting.retain(|&t| t != tid);
        if count.free > 0 {
            count.free -= 1;
            return 1;
        }
        let left = end.saturating_sub(pit::get_ticks64());
        if left == 0 {
            return 0;
        }
        count.waiting.push(tid);
        // Blocked before the lock is released, so ak_up cannot be missed.
        scheduler::prepare_to_block_until(pit::get_ticks().wrapping_add(left.min(1000) as u32));
        drop(count);
        scheduler::schedule();
    }
}
pub(super) unsafe extern "C" fn ak_up(s: *const Semaphore) {
    let next = {
        let mut count = (*s).lock();
        count.free += 1;
        if count.waiting.is_empty() { None } else { Some(count.waiting.remove(0)) }
    };
    if let Some(tid) = next {
        if !scheduler::try_wake_thread(tid) {
            scheduler::deferred_wake(tid);
        }
    }
}

// ---- PCI ----

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Bar {
    address: u64,
    bytes: u64,
}
/// `struct ak_pci`
#[derive(Clone)]
#[repr(C)]
pub struct Pci {
    pub bus: u8,
    pub slot: u8,
    pub function: u8,
    pub revision: u8,
    pub vendor: u16,
    pub device: u16,
    pub subsystem_vendor: u16,
    pub subsystem_device: u16,
    pub class_code: u32,
    bar: [Bar; 6],
}
const _: () = assert!(core::mem::size_of::<Pci>() == 112);

impl Pci {
    fn find(&self) -> Option<PciDevice> {
        let same = |d: &PciDevice| {
            (d.bus, d.device, d.function) == (self.bus, self.slot, self.function)
                && (d.vendor_id, d.device_id) == (self.vendor, self.device)
        };
        pci::devices().into_iter().find(same)
    }
    fn access(&self, offset: u8, width: u8, value: Option<u32>) -> Option<u32> {
        config_access(self.bus, self.slot, self.function, offset, width, value)
    }
}

unsafe extern "C" fn ak_pci_at(index: u32, out: *mut Pci) -> i32 {
    pci_at(index, out, |_| true)
}
unsafe fn pci_at(index: u32, out: *mut Pci, visible: impl Fn(&pci::PciDevice) -> bool) -> i32 {
    let devices = pci::devices();
    let Some(d) = devices.iter().filter(|d| visible(d)).nth(index as usize) else { return 0 };
    let mut p = Pci {
        bus: d.bus,
        slot: d.device,
        function: d.function,
        revision: d.revision_id,
        vendor: d.vendor_id,
        device: d.device_id,
        subsystem_vendor: 0,
        subsystem_device: 0,
        class_code: u32::from_be_bytes([0, d.class_code, d.subclass, d.prog_if]),
        bar: [Bar::default(); 6],
    };
    let both = p.access(0x2c, 4, None).unwrap_or(0);
    p.subsystem_vendor = both as u16;
    p.subsystem_device = (both >> 16) as u16;
    out.write(p);
    1
}
/// Unlike `pci::bar` this measures windows above 256 MiB.
unsafe extern "C" fn ak_pci_bars(p: *mut Pci) {
    let p = &mut *p;
    power::touch((p.bus, p.slot, p.function));
    let Some(command) = p.access(4, 2, None) else { return };
    p.access(4, 2, Some(command & !7));
    let mut i = 0;
    while i < 6 {
        let at = 0x10 + i as u8 * 4;
        let measure = |at| {
            let old = p.access(at, 4, None).unwrap_or(0);
            p.access(at, 4, Some(u32::MAX));
            let mask = p.access(at, 4, None).unwrap_or(0);
            p.access(at, 4, Some(old));
            (u64::from(old), u64::from(mask))
        };
        let (low, mask) = measure(at);
        let wide = low & 7 == 4 && i < 5;
        let (high, high_mask) = if wide { measure(at + 4) } else { (0, 0xffff_ffff) };
        let mask = high_mask << 32 | mask & !15;
        if low & 1 == 0 && mask & 0xffff_ffff_ffff_fff0 != 0xffff_ffff_0000_0000 {
            let bytes = mask.wrapping_neg();
            if bytes.is_power_of_two() {
                p.bar[i] = Bar { address: high << 32 | low & !15, bytes };
            }
        }
        i += if wide { 2 } else { 1 };
    }
    p.access(4, 2, Some(command));
}

unsafe extern "C" fn ak_pci_read(p: *const Pci, offset: u32, width: u32, out: *mut u32) -> i32 {
    let p = &*p;
    let value = if offset < 256 {
        p.access(offset as u8, width as u8, None)
    } else if offset < 4096 && matches!(width, 1 | 2 | 4) && offset % width == 0 {
        let word = pci_msi::pcie_config_read32(p.bus, p.slot, p.function, offset as u16 & !3);
        Some((word >> (offset % 4 * 8)) & (u32::MAX >> (32 - width * 8)))
    } else {
        None
    };
    out.write(value.unwrap_or(u32::MAX));
    value.is_some().into()
}
unsafe extern "C" fn ak_pci_write(p: *const Pci, offset: u32, width: u32, value: u32) -> i32 {
    let p = &*p;
    power::touch((p.bus, p.slot, p.function));
    if offset < 256 {
        return p.access(offset as u8, width as u8, Some(value)).is_some().into();
    }
    // Narrow writes could clear neighbouring status bits.
    if offset >= 4096 || width != 4 || offset % 4 != 0 {
        return 0;
    }
    pci_msi::pcie_config_write32(p.bus, p.slot, p.function, offset as u16, value);
    1
}

struct Line {
    /// Processors that run the handler now.
    busy: AtomicU32,
    handler: AtomicUsize,
    arg: AtomicUsize,
}
static LINES: [Line; 256] =
    [const { Line { busy: AtomicU32::new(0), handler: AtomicUsize::new(0), arg: AtomicUsize::new(0) } }; 256];

fn interrupt(vector: u8) {
    let line = &LINES[vector as usize];
    line.busy.fetch_add(1, Ordering::SeqCst);
    let handler = line.handler.load(Ordering::SeqCst);
    if handler != 0 {
        let handler: Entry = unsafe { core::mem::transmute(handler) };
        handler(line.arg.load(Ordering::Relaxed) as *mut c_void);
    }
    line.busy.fetch_sub(1, Ordering::SeqCst);
}
/// Interrupts whose handler lies in this range or that are being handled.
pub(super) fn lines_in(range: core::ops::Range<u64>) -> u64 {
    let used = |l: &&Line| {
        range.contains(&(l.handler.load(Ordering::SeqCst) as u64)) || l.busy.load(Ordering::SeqCst) != 0
    };
    LINES.iter().filter(used).count() as u64
}
unsafe extern "C" fn ak_irq_open(p: *const Pci, handler: Entry, arg: *mut c_void) -> i32 {
    power::touch(((*p).bus, (*p).slot, (*p).function));
    let Some(vector) = (*p).find().and_then(|d| pci_msi::enable_msi(&d)) else { return 0 };
    let line = &LINES[vector as usize];
    line.arg.store(arg as usize, Ordering::Relaxed);
    line.handler.store(handler as usize, Ordering::Release);
    pci_msi::register_msi_handler(vector, interrupt);
    vector.into()
}
unsafe extern "C" fn ak_irq_close(p: *const Pci, irq: i32) {
    let Some(line) = usize::try_from(irq).ok().and_then(|i| LINES.get(i)) else { return };
    line.handler.store(0, Ordering::SeqCst);
    // Afterwards the caller may free what the handler uses.
    while crate::arch::hal::interrupts_enabled() && line.busy.load(Ordering::SeqCst) != 0 {
        ak_relax();
    }
    if let Some(d) = (*p).find() {
        pci_msi::disable_msi(&d, irq as u8);
    }
}

#[repr(C)]
struct Screen {
    address: u64,
    width: u32,
    height: u32,
    pitch: u32,
    depth: u32,
}
unsafe extern "C" fn ak_screen(out: *mut Screen) -> i32 {
    let Some(fb) = crate::drivers::framebuffer::info() else { return 0 };
    out.write(Screen {
        address: fb.addr,
        width: fb.width,
        height: fb.height,
        pitch: fb.pitch,
        depth: fb.bpp.into(),
    });
    1
}

// ---- files, random numbers, user memory ----

unsafe extern "C" fn ak_file(path: *const c_char, bytes: *mut usize) -> *mut u8 {
    let Ok(path) = CStr::from_ptr(path).to_str() else { return null_mut() };
    let Ok(data) = crate::fs::vfs::read_file_to_vec(path) else { return null_mut() };
    let p = ak_alloc(data.len());
    if !p.is_null() {
        p.copy_from_nonoverlapping(data.as_ptr(), data.len());
        bytes.write(data.len());
    }
    p
}
unsafe extern "C" fn ak_random(p: *mut u8, bytes: usize) {
    crate::random::fill_random(core::slice::from_raw_parts_mut(p, bytes));
}
extern "C" fn ak_program_32bit() -> i32 {
    (scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::LinuxI386).into()
}
unsafe extern "C" fn ak_from_user(to: *mut u8, user: u64, bytes: usize) -> i32 {
    let valid = bytes == 0 || helpers::is_user_range_accessible(user, bytes as u64);
    if valid {
        to.copy_from_nonoverlapping(user as *const u8, bytes);
    }
    valid.into()
}
extern "C" fn ak_user_present(user: u64, bytes: usize, write: i32) -> i32 {
    let Some(end) = user.checked_add(bytes as u64).filter(|&end| end <= 1 << 47 && user != 0) else { return 0 };
    ((user & !4095)..end).step_by(4096).all(|page| virtual_mem::user_page_present(page, write != 0)).into()
}
/// The frames stay allocated until they are released, whatever the program does.
unsafe extern "C" fn ak_user_hold(user: u64, pages: usize, frames: *mut u64) -> usize {
    let Some(pd) = scheduler::current_thread_page_directory() else { return 0 };
    let mut held = 0;
    while held < pages {
        // Large ranges must not take the last memory, and they take time.
        if held % 256 == 0 && (physical::free_frame_count() < 16384 || ak_interrupted() == 2) {
            break;
        }
        let Some(at) = (held as u64).checked_mul(FRAME_SIZE as u64).and_then(|n| user.checked_add(n)) else { break };
        let Some(frame) = virtual_mem::pin_guest_page(pd, at) else { break };
        frames.add(held).write(frame.as_u64());
        held += 1;
    }
    count(PAGES, held as i64);
    held
}
unsafe extern "C" fn ak_user_release(pages: usize, frames: *const u64) {
    count(PAGES, -(pages as i64));
    (0..pages).for_each(|i| virtual_mem::release_shared_frame(PhysAddr::new(frames.add(i).read())));
}
unsafe extern "C" fn ak_user_same(user: u64, pages: usize, frames: *const u64) -> i32 {
    let same = |i: usize| virtual_mem::is_guest_page(user.wrapping_add((i * FRAME_SIZE) as u64), frames.add(i).read());
    (0..pages).all(same).into()
}
unsafe extern "C" fn ak_to_user(user: u64, from: *const u8, bytes: usize) -> i32 {
    let valid = bytes == 0 || helpers::is_user_range_writable(user, bytes as u64);
    if valid {
        (user as *mut u8).copy_from_nonoverlapping(from, bytes);
    }
    valid.into()
}
unsafe extern "C" fn ak_memory(total: *mut u64, unused: *mut u64) {
    let bytes = |frames: usize| frames as u64 * crate::memory::FRAME_SIZE as u64;
    total.write(bytes(crate::memory::physical::total_frames()));
    unused.write(bytes(crate::memory::physical::free_frames()));
}
unsafe extern "C" fn ak_acpi(signature: *const [u8; 4], n: u32, bytes: *mut usize) -> *mut u8 {
    let Some(table) = crate::arch::x86::acpi_pm::table(&*signature, n as usize) else {
        return null_mut();
    };
    let p = ak_alloc(table.len());
    if !p.is_null() {
        p.copy_from_nonoverlapping(table.as_ptr(), table.len());
        bytes.write(table.len());
    }
    p
}

// ---- sleep without power ----

/// Cards of modules in a sleep that switches the devices off.
pub(crate) mod power {
    use super::*;

    type Suspend = extern "C" fn(*mut c_void) -> i32;
    type Resume = extern "C" fn(*mut c_void);
    #[derive(Clone)]
    struct Card {
        at: (u8, u8, u8),
        suspend: Suspend,
        resume: Resume,
        context: usize,
        _code: Use,
    }
    static CARDS: Spinlock<Vec<Card>> = Spinlock::new(Vec::new());
    /// Those that were told to suspend, and whether all of them did
    static ASLEEP: Spinlock<(Vec<Card>, bool)> = Spinlock::new((Vec::new(), true));

    pub(super) unsafe extern "C" fn ak_power(
        p: *const Pci, suspend: Option<Suspend>, resume: Option<Resume>, context: *mut c_void,
    ) -> i32 {
        let at = ((*p).bus, (*p).slot, (*p).function);
        let code = Use::of(suspend.map_or(0, |f| f as u64), Kind::Power);
        let mut cards = CARDS.lock();
        cards.retain(|c| c.at != at);
        if let Some((suspend, resume)) = suspend.zip(resume) {
            if cards.try_reserve(1).is_err() {
                return 0;
            }
            cards.push(Card { at, suspend, resume, context: context as usize, _code: code });
        }
        1
    }

    /// Functions that a module has set up, whether it can bring them back or not
    static TOUCHED: Spinlock<Vec<(u8, u8, u8)>> = Spinlock::new(Vec::new());
    pub(super) fn touch(at: (u8, u8, u8)) {
        let mut touched = TOUCHED.lock();
        if !touched.contains(&at) {
            touched.push(at);
        }
    }
    pub(crate) fn touched(at: (u8, u8, u8)) -> bool {
        TOUCHED.lock().contains(&at)
    }

    /// Those that a driver of the owner has set up. They stay until the next
    /// start, like these drivers.
    static OWN: Spinlock<Vec<(u8, u8, u8)>> = Spinlock::new(Vec::new());
    pub(super) fn touch_own(at: (u8, u8, u8)) {
        let mut own = OWN.lock();
        if !own.contains(&at) {
            own.push(at);
        }
    }
    pub(in crate::drivers::module) fn touched_by_own(at: (u8, u8, u8)) -> bool {
        OWN.lock().contains(&at)
    }

    pub(in crate::drivers::module) fn all_touched() -> Vec<(u8, u8, u8)> {
        TOUCHED.lock().clone()
    }
    /// Keep only these.
    pub(in crate::drivers::module) fn forget(keep: &[(u8, u8, u8)]) {
        TOUCHED.lock().retain(|at| keep.contains(at));
    }

    pub(crate) fn covers(at: (u8, u8, u8)) -> bool {
        CARDS.lock().iter().any(|c| c.at == at)
    }

    pub(crate) fn early() {
        let cards = CARDS.lock().clone();
        let mut told = Vec::new();
        let mut ready = true;
        for card in cards {
            let code = (card.suspend)(card.context as *mut c_void);
            let (bus, slot, function) = card.at;
            told.push(card);
            if code != 0 {
                crate::serial_println!("[sleep] {:02x}:{:02x}.{} did not suspend: {}", bus, slot, function, code);
                ready = false;
                break;
            }
        }
        *ASLEEP.lock() = (told, ready);
    }

    /// Runs on the last processor, so nobody holds the lock.
    pub(crate) fn ready() -> bool {
        ASLEEP.lock().1
    }

    pub(crate) fn late() {
        let (cards, _) = core::mem::replace(&mut *ASLEEP.lock(), (Vec::new(), true));
        for card in cards.iter().rev() {
            (card.resume)(card.context as *mut c_void);
        }
    }
}
use power::ak_power;

// ---- brightness ----

type GetLevel = extern "C" fn() -> u32;
type SetLevel = extern "C" fn(u32) -> i32;
static LEVEL: Spinlock<Option<(GetLevel, SetLevel, Use)>> = Spinlock::new(None);

/// Tell the power management who sets the brightness of the built-in display.
extern "C" fn ak_backlight(get: Option<GetLevel>, set: Option<SetLevel>) {
    use crate::arch::x86::acpi_pm::backlight::{register, Driver};
    fn read() -> Option<u32> {
        let (get, _, _code) = LEVEL.lock().clone()?;
        Some(get()).filter(|l| *l <= 100)
    }
    fn write(percent: u32) -> bool {
        let level = LEVEL.lock().clone();
        level.is_some_and(|(_, set, _code)| set(percent) != 0)
    }
    let level = get.zip(set).map(|(get, set)| (get, set, Use::of(get as u64, Kind::Backlight)));
    let present = level.is_some();
    *LEVEL.lock() = level;
    register(present.then_some(Driver { get: read, set: write }));
}

// ---- temperature ----

extern "C" fn ak_gpu_temperature(pci: u32, decicelsius: i32) {
    crate::drivers::thermal::cards::report(pci, decicelsius);
}

// ---- picture for the desktop ----

#[repr(C)]
struct Display {
    name: *const c_char,
    picture: *const u8,
    width: u32,
    height: u32,
    pitch: u32,
    card: *const Pci,
}
/// Whether the desktop takes a picture. The start of the system waits for it.
pub(super) mod display {
    pub const NOT_ASKED: u8 = 0;
    pub const WANTED: u8 = 1;
    /// A module is about to change the screen.
    pub const COMING: u8 = 2;
    /// It has one, or no longer waits.
    pub const CLOSED: u8 = 3;
    pub static STATE: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(NOT_ASKED);
}

/// Before a module changes the screen: 1 the desktop will take the picture, 0
/// nobody asked for one, -1 the desktop already uses the screen as it is.
extern "C" fn ak_display_begin() -> i32 {
    use display::*;
    match STATE.compare_exchange(WANTED, COMING, Ordering::SeqCst, Ordering::SeqCst) {
        Ok(_) => 1,
        Err(NOT_ASKED) => 0,
        Err(_) => -1,
    }
}

unsafe extern "C" fn ak_display(display: *const Display) -> i32 {
    let d = &*display;
    if display::STATE.compare_exchange(display::COMING, display::CLOSED, Ordering::SeqCst, Ordering::SeqCst).is_err() {
        return 0;
    }
    let name = CStr::from_ptr(d.name).to_string_lossy().into_owned();
    let card = ((*d.card).bus, (*d.card).slot, (*d.card).function);
    let hold = Use::of(d.name as u64, Kind::Mapping);
    let copier = COPY.lock().take().map(|c| Box::new(c) as Box<dyn Copier>);
    let modes = MODES.lock().take();
    crate::drivers::gpu::picture::show(name, d.picture as u64, (d.width, d.height), d.pitch, card, copier, modes, hold).into()
}

use crate::drivers::gpu::{displayport::Edid, picture::{Copier, Modes}};

#[repr(C)]
struct DisplayModes {
    sizes: *const [u32; 2],
    count: usize,
    edid: *const u8,
    edid_size: usize,
    set: extern "C" fn(*mut c_void, u32, u32) -> i32,
    context: *mut c_void,
}
/// Waits for the picture that it belongs to.
static MODES: Spinlock<Option<Modes>> = Spinlock::new(None);
unsafe extern "C" fn ak_display_modes(modes: *const DisplayModes) {
    let modes = modes.as_ref().filter(|m| !m.sizes.is_null()).map(|m| {
        let (set, context) = (m.set, m.context as usize);
        let sizes = core::slice::from_raw_parts(m.sizes, m.count).iter().map(|s| (s[0], s[1])).collect();
        let edid = if m.edid.is_null() { &[][..] } else { core::slice::from_raw_parts(m.edid, m.edid_size) };
        Modes { sizes, edid: Edid::from_bytes(edid), set: Box::new(move |width, height| set(context as *mut c_void, width, height) != 0) }
    });
    match modes {
        // The desktop already has the picture, only the monitor is another one.
        Some(modes) if crate::drivers::gpu::picture::showing() => {
            let Some((true, before, now)) = crate::drivers::gpu::with_gpu(|g| {
                let before = g.get_mode();
                (g.new_modes(modes), before, g.get_mode())
            }) else {
                return;
            };
            if (before.0, before.1) != (now.0, now.1) {
                crate::syscall::handlers::notify_resolution_changed(now.0, now.1, false);
            }
            crate::drivers::gpu::push_display_event(crate::drivers::gpu::output::DisplayEvent::HotplugChanged);
        }
        modes => *MODES.lock() = modes,
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Copy {
    source: extern "C" fn(*mut c_void, *const u64, usize, u32, u32) -> i32,
    copy: extern "C" fn(*mut c_void, u32, u32, u32, u32) -> i32,
    context: *mut c_void,
}
unsafe impl Send for Copy {}
/// Waits for the picture that it belongs to.
static COPY: Spinlock<Option<Copy>> = Spinlock::new(None);
unsafe extern "C" fn ak_display_copy(copy: *const Copy) {
    *COPY.lock() = copy.as_ref().copied();
}
impl Copier for Copy {
    fn source(&mut self, pages: Option<&[u64]>, offset: u32, pitch: u32) -> bool {
        let (list, count) = pages.map_or((core::ptr::null(), 0), |p| (p.as_ptr(), p.len()));
        (self.source)(self.context, list, count, offset, pitch) != 0
    }
    fn copy(&mut self, x: u32, y: u32, width: u32, height: u32) -> bool {
        (self.copy)(self.context, x, y, width, height) != 0
    }
    fn map(&self, pages: &[u64]) -> Option<u64> {
        window::map(pages.len(), 0, |i| pages[i])
    }
    fn unmap(&self, at: u64, pages: usize) {
        window::unmap(at, (pages * FRAME_SIZE) as u64);
    }
}
