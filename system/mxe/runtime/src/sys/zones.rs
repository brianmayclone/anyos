//! The zones of the allocator. A program may bring an allocator of its own and
//! put it before that of the system, as Firefox does: `malloc` then takes from
//! there, and `free` finds out where a block comes from.
use crate::arm64::call;
use std::ffi::{c_int, c_void};
use std::sync::atomic::{AtomicUsize, Ordering::*};
use std::sync::Mutex;

extern "C" {
    fn mi_is_in_heap_region(p: *const c_void) -> bool;
    fn mi_usable_size(p: *const c_void) -> usize;
}

/// Programs call these functions through the zone, too (SQLite does).
#[repr(C)]
struct Zone {
    reserved: [usize; 2],
    size: unsafe extern "C" fn(usize, *mut c_void) -> usize,
    malloc: unsafe extern "C" fn(usize, usize) -> *mut c_void,
    calloc: unsafe extern "C" fn(usize, usize, usize) -> *mut c_void,
    valloc: unsafe extern "C" fn(usize, usize) -> *mut c_void,
    free: unsafe extern "C" fn(usize, *mut c_void),
    realloc: unsafe extern "C" fn(usize, *mut c_void, usize) -> *mut c_void,
    destroy: unsafe extern "C" fn(usize),
    name: *const std::ffi::c_char,
    batch: [usize; 2],
    introspect: &'static Inspection,
    version: usize,
    memalign: unsafe extern "C" fn(usize, usize, usize) -> *mut c_void,
    free_sized: unsafe extern "C" fn(usize, *mut c_void, usize),
    rest: [usize; 8],
}
unsafe impl Sync for Zone {}
/// What a zone tells about itself. Electron copies these functions when it
/// starts and stops if one of the first is missing.
#[repr(C)]
struct Inspection {
    enumerator: unsafe extern "C" fn(u32, usize, u32, usize, usize, usize) -> c_int,
    good_size: unsafe extern "C" fn(usize, usize) -> usize,
    check: unsafe extern "C" fn(usize) -> u32,
    print: unsafe extern "C" fn(usize, u32),
    log: unsafe extern "C" fn(usize, usize),
    lock: unsafe extern "C" fn(usize),
    unlock: unsafe extern "C" fn(usize),
    statistics: unsafe extern "C" fn(usize, *mut Statistics),
    locked: unsafe extern "C" fn(usize) -> u32,
    rest: [usize; 15],
}
static INSPECTION: Inspection = Inspection {
    enumerator: own_enumerator, good_size: own_good_size, check: own_check, print: own_print, log: own_log, lock: own_lock, unlock: own_lock,
    statistics: malloc_zone_statistics, locked: own_locked, rest: [0; 15],
};
/// The blocks are not listed.
unsafe extern "C" fn own_enumerator(_task: u32, _context: usize, _kinds: u32, _zone: usize, _reader: usize, _recorder: usize) -> c_int {
    5 // KERN_FAILURE
}
unsafe extern "C" fn own_good_size(_zone: usize, size: usize) -> usize {
    super::misc::good_size(size)
}
unsafe extern "C" fn own_check(_zone: usize) -> u32 {
    1
}
unsafe extern "C" fn own_print(_zone: usize, _verbose: u32) {}
unsafe extern "C" fn own_log(_zone: usize, _block: usize) {}
/// The allocator takes care of `fork` itself.
unsafe extern "C" fn own_lock(_zone: usize) {}
unsafe extern "C" fn own_locked(_zone: usize) -> u32 {
    0
}
/// The functions of a zone by their place in it.
const SIZE: usize = 2;
const MALLOC: usize = 3;
const CALLOC: usize = 4;
const VALLOC: usize = 5;
const FREE: usize = 6;
const REALLOC: usize = 7;
const VERSION: usize = 13;
const MEMALIGN: usize = 14;

const fn zone(name: &'static std::ffi::CStr) -> Zone {
    Zone {
        reserved: [0; 2], size: own_size, malloc: own_malloc, calloc: own_calloc, valloc: own_valloc, free: own_free, realloc: own_realloc,
        destroy: own_destroy, name: name.as_ptr(), batch: [0; 2], introspect: &INSPECTION, version: 6, memalign: own_memalign, free_sized: own_free_sized, rest: [0; 8],
    }
}
static ZONE: Zone = zone(c"DefaultMallocZone");
static PURGEABLE: Zone = zone(c"DefaultPurgeableMallocZone");
fn own() -> usize {
    &raw const ZONE as usize
}
fn is_own(zone: usize) -> bool {
    zone == 0 || zone == own() || zone == &raw const PURGEABLE as usize
}

unsafe extern "C" fn own_size(_zone: usize, p: *mut c_void) -> usize {
    if mi_is_in_heap_region(p) { mi_usable_size(p) } else { 0 }
}
unsafe extern "C" fn own_malloc(_zone: usize, size: usize) -> *mut c_void {
    libc::malloc(size)
}
unsafe extern "C" fn own_calloc(_zone: usize, count: usize, size: usize) -> *mut c_void {
    libc::calloc(count, size)
}
unsafe extern "C" fn own_valloc(zone: usize, size: usize) -> *mut c_void {
    own_memalign(zone, super::mach::PAGE_SIZE, size)
}
unsafe extern "C" fn own_realloc(_zone: usize, p: *mut c_void, size: usize) -> *mut c_void {
    libc::realloc(p, size)
}
unsafe extern "C" fn own_free(_zone: usize, p: *mut c_void) {
    libc::free(p)
}
unsafe extern "C" fn own_memalign(_zone: usize, align: usize, size: usize) -> *mut c_void {
    let mut p = std::ptr::null_mut();
    libc::posix_memalign(&mut p, align.max(8), size);
    p
}
unsafe extern "C" fn own_free_sized(_zone: usize, p: *mut c_void, _size: usize) {
    libc::free(p)
}
unsafe extern "C" fn own_destroy(_zone: usize) {}

// ---- the list

const MOST: usize = 64;
/// All zones in their order, the first one serves `malloc`. The program reads
/// the list, too.
static LIST: [AtomicUsize; MOST] = [const { AtomicUsize::new(0) }; MOST];
/// How many there are. Zero: only the own zone.
static COUNT: AtomicUsize = AtomicUsize::new(0);
/// The first zone if it belongs to the program, else zero.
static FIRST: AtomicUsize = AtomicUsize::new(0);
/// Whether blocks of the program's zones may be around.
static OTHERS: AtomicUsize = AtomicUsize::new(0);
static CHANGE: Mutex<()> = Mutex::new(());
/// The locks that a fork holds, see `fork`.
pub fn try_hold(held: &mut Vec<super::fork::Held>) -> Option<()> {
    held.push(super::fork::try_hold(&CHANGE)?);
    Some(())
}

fn set(zones: &[usize]) {
    for (to, from) in LIST.iter().zip(zones) {
        to.store(*from, Release);
    }
    COUNT.store(zones.len(), Release);
    let first = zones.first().copied().unwrap_or(0);
    FIRST.store(if is_own(first) { 0 } else { first }, Release);
}
fn zones() -> Vec<usize> {
    match COUNT.load(Acquire) {
        0 => vec![own()],
        n => LIST[..n].iter().map(|z| z.load(Acquire)).collect(),
    }
}
pub extern "C" fn malloc_zone_register(zone: usize) {
    let _guard = CHANGE.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = zones();
    if zone != 0 && !all.contains(&zone) && all.len() < MOST {
        all.push(zone);
        if !is_own(zone) {
            OTHERS.store(1, Release);
        }
        set(&all);
    }
}
/// The last zone takes the place of this one. That is how programs move
/// theirs to the front.
pub extern "C" fn malloc_zone_unregister(zone: usize) {
    let _guard = CHANGE.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = zones();
    if let Some(i) = all.iter().position(|z| *z == zone).filter(|_| all.len() > 1) {
        all.swap_remove(i);
        set(&all);
    }
}
pub unsafe extern "C" fn malloc_get_all_zones(_task: u32, _read: usize, out: *mut *const AtomicUsize, count: *mut u32) -> c_int {
    let _guard = CHANGE.lock().unwrap_or_else(|e| e.into_inner());
    if COUNT.load(Acquire) == 0 {
        set(&[own()]);
    }
    *out = LIST.as_ptr();
    *count = COUNT.load(Acquire) as u32;
    0
}
pub extern "C" fn malloc_default_zone() -> usize {
    match FIRST.load(Acquire) {
        0 => own(),
        zone => zone,
    }
}
/// For `quick-arm64.c`: where the first zone stands if there is one before the own, and the own.
pub unsafe extern "C" fn mxe_first_zone(to: *mut usize) -> *const AtomicUsize {
    *to = own();
    &raw const FIRST
}
/// Zones that a program asks for share the memory of the own one.
pub extern "C" fn malloc_create_zone(_size: usize, _flags: u32) -> usize {
    own()
}
pub extern "C" fn malloc_default_purgeable_zone() -> usize {
    &raw const PURGEABLE as usize
}

unsafe fn field(zone: usize, place: usize) -> usize {
    *(zone as *const usize).add(place)
}
/// The zone of the program that this block belongs to, and its size.
unsafe fn find(p: *const c_void) -> Option<(usize, usize)> {
    let count = COUNT.load(Acquire);
    LIST[..count].iter().map(|z| z.load(Acquire)).filter(|z| !is_own(*z)).find_map(|z| {
        let size = call(field(z, SIZE), &[z, p as usize]);
        (size != 0).then_some((z, size))
    })
}
/// Whether `malloc` takes from an allocator of the program.
pub fn has_foreign() -> bool {
    first().is_some()
}
/// Whether the block comes from an allocator of the program. Without one this
/// costs a look at one number.
#[inline]
pub fn is_foreign(p: *const c_void) -> bool {
    OTHERS.load(Relaxed) != 0 && !p.is_null() && unsafe { !mi_is_in_heap_region(p) }
}
pub unsafe fn free_foreign(p: *mut c_void) {
    match find(p) {
        Some((z, _)) => {
            call(field(z, FREE), &[z, p as usize]);
        }
        None => unknown(p),
    }
}
pub unsafe fn realloc_foreign(p: *mut c_void, size: usize) -> *mut c_void {
    match find(p) {
        Some((z, _)) => call(field(z, REALLOC), &[z, p as usize, size]) as *mut c_void,
        None => unknown(p),
    }
}
pub unsafe fn size_of_foreign(p: *const c_void) -> usize {
    find(p).map_or(0, |(_, size)| size)
}
fn unknown(p: *mut c_void) -> ! {
    eprintln!("mxe: pointer {p:p} being freed was not allocated");
    unsafe { libc::abort() }
}

// ---- what programs call

#[inline]
fn first() -> Option<usize> {
    let zone = FIRST.load(Acquire);
    (zone != 0).then_some(zone)
}
fn no_memory(p: usize) -> *mut c_void {
    if p == 0 {
        unsafe { *libc::__errno_location() = libc::ENOMEM };
    }
    p as *mut c_void
}
pub unsafe extern "C" fn malloc(size: usize) -> *mut c_void {
    match first() {
        None => libc::malloc(size),
        Some(z) => no_memory(call(field(z, MALLOC), &[z, size])),
    }
}
pub unsafe extern "C" fn calloc(count: usize, size: usize) -> *mut c_void {
    match first() {
        None => libc::calloc(count, size),
        Some(z) => no_memory(call(field(z, CALLOC), &[z, count, size])),
    }
}
pub unsafe extern "C" fn realloc(p: *mut c_void, size: usize) -> *mut c_void {
    if p.is_null() { malloc(size) } else { libc::realloc(p, size) }
}
pub unsafe extern "C" fn reallocf(p: *mut c_void, size: usize) -> *mut c_void {
    let new = realloc(p, size);
    if new.is_null() && size != 0 {
        libc::free(p);
    }
    new
}
pub unsafe extern "C" fn valloc(size: usize) -> *mut c_void {
    malloc_zone_valloc(first().unwrap_or(0), size)
}
pub unsafe extern "C" fn aligned_alloc(align: usize, size: usize) -> *mut c_void {
    malloc_zone_memalign(first().unwrap_or(0), align, size)
}
pub unsafe extern "C" fn posix_memalign(out: *mut *mut c_void, align: usize, size: usize) -> c_int {
    let Some(z) = first() else { return libc::posix_memalign(out, align, size) };
    if !align.is_power_of_two() || align < 8 {
        return libc::EINVAL;
    }
    let p = malloc_zone_memalign(z, align, size);
    if p.is_null() {
        return libc::ENOMEM;
    }
    *out = p;
    0
}
pub unsafe extern "C" fn malloc_size(p: *mut c_void) -> usize {
    if p.is_null() {
        0
    } else if is_foreign(p) {
        size_of_foreign(p)
    } else {
        own_size(0, p)
    }
}
pub unsafe extern "C" fn malloc_zone_from_ptr(p: *mut c_void) -> usize {
    if p.is_null() {
        0
    } else if mi_is_in_heap_region(p) {
        own()
    } else {
        find(p).map_or(0, |(z, _)| z)
    }
}
pub unsafe extern "C" fn malloc_zone_malloc(zone: usize, size: usize) -> *mut c_void {
    if is_own(zone) { libc::malloc(size) } else { call(field(zone, MALLOC), &[zone, size]) as *mut c_void }
}
pub unsafe extern "C" fn malloc_zone_calloc(zone: usize, count: usize, size: usize) -> *mut c_void {
    if is_own(zone) { libc::calloc(count, size) } else { call(field(zone, CALLOC), &[zone, count, size]) as *mut c_void }
}
pub unsafe extern "C" fn malloc_zone_valloc(zone: usize, size: usize) -> *mut c_void {
    if is_own(zone) { own_valloc(zone, size) } else { call(field(zone, VALLOC), &[zone, size]) as *mut c_void }
}
pub unsafe extern "C" fn malloc_zone_realloc(zone: usize, p: *mut c_void, size: usize) -> *mut c_void {
    if is_own(zone) { libc::realloc(p, size) } else { call(field(zone, REALLOC), &[zone, p as usize, size]) as *mut c_void }
}
pub unsafe extern "C" fn malloc_zone_free(zone: usize, p: *mut c_void) {
    if is_own(zone) {
        libc::free(p)
    } else {
        call(field(zone, FREE), &[zone, p as usize]);
    }
}
pub unsafe extern "C" fn malloc_zone_memalign(zone: usize, align: usize, size: usize) -> *mut c_void {
    if is_own(zone) || (field(zone, VERSION) as u32) < 5 || field(zone, MEMALIGN) == 0 {
        return own_memalign(zone, align, size);
    }
    call(field(zone, MEMALIGN), &[zone, align, size]) as *mut c_void
}

#[repr(C)]
pub struct Statistics {
    blocks: u32,
    in_use: usize,
    most_in_use: usize,
    allocated: usize,
}
/// `malloc_zone_statistics`: the memory of the whole program, as zones share
/// it. Blocks are not counted.
pub unsafe extern "C" fn malloc_zone_statistics(_zone: usize, out: *mut Statistics) {
    let mut use_of: libc::rusage = std::mem::zeroed();
    libc::getrusage(libc::RUSAGE_SELF, &mut use_of);
    let most = use_of.ru_maxrss as usize * 1024;
    let pages = std::fs::read_to_string("/proc/self/statm").ok();
    let now = pages.and_then(|t| t.split(' ').nth(1)?.parse::<usize>().ok()).map_or(most, |n| n * 4096);
    *out = Statistics { blocks: 0, in_use: now, most_in_use: most.max(now), allocated: now };
}
