//! Memory and files that a port stands for, and memory of other processes.
//! macOS shares any memory of a program. Here only a file in memory can be
//! shared, so memory moves into one when a program makes an entry for it.
use super::super::{misc::protection, pages, put};
use super::{codes::*, space, wire, Memory, Thing};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{c_int, c_void};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::sync::{Arc, Mutex};

const READ: c_int = 1;
const WRITE: c_int = 2;
const NEW_MEMORY: c_int = 0x20000;
const ANYWHERE: c_int = 1;
const OVERWRITE: c_int = 0x4000;
const FAILURE: c_int = 5;
const PAGE: usize = pages::SMALL;

/// Shared memory of this process by its address: length, file and offset.
static SHARED: Mutex<BTreeMap<usize, (usize, Arc<OwnedFd>, u64)>> = Mutex::new(BTreeMap::new());

fn new_file(size: usize) -> Option<Arc<OwnedFd>> {
    let file = wire::memory_file(c"memory")?;
    (unsafe { libc::ftruncate(file.as_raw_fd(), size as i64) } == 0).then(|| Arc::new(file))
}
/// How many files are open, with the most frequent kinds, for messages.
fn open_files() -> String {
    let mut kinds = BTreeMap::<String, usize>::new();
    // Without a free descriptor the folder cannot be listed, but every number can be asked.
    for fd in 0..8192 {
        let mut name = [0u8; 256];
        let path = format!("/proc/self/fd/{fd}\0");
        let n = unsafe { libc::readlink(path.as_ptr().cast(), name.as_mut_ptr().cast(), name.len()) };
        if n > 0 {
            let name = String::from_utf8_lossy(&name[..n as usize]).into_owned();
            *kinds.entry(name.split(":[").next().unwrap_or_default().into()).or_default() += 1;
        }
    }
    let mut most: Vec<_> = kinds.iter().map(|(k, n)| (*n, k)).collect();
    most.sort_by(|a, b| b.cmp(a));
    most.truncate(5);
    format!("{} {most:?}", kinds.values().sum::<usize>())
}
/// Another descriptor of the file, with which nobody can write.
fn read_only(file: &OwnedFd) -> Option<Arc<OwnedFd>> {
    let path = std::ffi::CString::new(format!("/proc/self/fd/{}", file.as_raw_fd())).ok()?;
    let fd = unsafe { libc::open(path.as_ptr(), libc::O_RDONLY | libc::O_CLOEXEC) };
    (fd >= 0).then(|| Arc::new(wire::above(unsafe { OwnedFd::from_raw_fd(fd) })))
}
/// The file behind this memory of the program.
unsafe fn file_of(at: usize, size: usize) -> Option<(Arc<OwnedFd>, u64)> {
    if let Some((start, (length, file, offset))) = SHARED.lock().unwrap_or_else(|e| e.into_inner()).range(..=at).next_back() {
        if at + size <= start + length {
            return Some((file.clone(), offset + (at - start) as u64));
        }
    }
    let file = new_file(size)?;
    // Asks about SHARED itself.
    let _leaving = Leaving::begin(at, size);
    let mut shared = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    let old = std::slice::from_raw_parts(at as *const u8, size);
    std::os::unix::fs::FileExt::write_all_at(&std::fs::File::from(file.try_clone().ok()?), old, 0).ok()?;
    let p = crate::sys::areas::mmap(at as *mut c_void, size, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED | libc::MAP_FIXED, file.as_raw_fd(), 0);
    if p == libc::MAP_FAILED {
        return None;
    }
    shared.insert(at, (size, file.clone(), 0));
    Some((file, 0))
}
/// Files of memory that another process may have, by their number.
static ELSEWHERE: Mutex<BTreeSet<u64>> = Mutex::new(BTreeSet::new());
fn number(file: &OwnedFd) -> u64 {
    let mut s: libc::stat = unsafe { std::mem::zeroed() };
    unsafe { libc::fstat(file.as_raw_fd(), &mut s) };
    s.st_ino
}
/// Pages that changed places with those of a graphics card are no part of the
/// file for that time. So they go back before the file gets another user.
fn settle(file: &OwnedFd) {
    let same = number(file);
    let places: Vec<(usize, usize)> = SHARED.lock().unwrap_or_else(|e| e.into_inner()).iter()
        .filter(|(_, m)| number(&m.1) == same).map(|(at, m)| (*at, m.0)).collect();
    for (at, length) in places {
        unsafe { mxe_metal_apart(at, length as u64) };
    }
}
/// This memory goes to another process or comes from one.
pub fn memory_is_elsewhere(file: &OwnedFd) {
    ELSEWHERE.lock().unwrap_or_else(|e| e.into_inner()).insert(number(file));
    settle(file);
}
/// For Metal, see shared.cpp: whether this memory belongs to a file that is
/// mapped only once here, and that no other process has. A surface is such
/// memory.
#[no_mangle]
extern "C" fn mxe_memory_of_file(at: usize, size: u64) -> bool {
    let shared = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    let Some((start, (length, file, offset))) = shared.range(..=at).next_back() else { return false };
    if at + size as usize > start + length {
        return false;
    }
    let from = offset + (at - start) as u64;
    !ELSEWHERE.lock().unwrap_or_else(|e| e.into_inner()).contains(&number(file)) && !shared.iter().any(|(other, m)| other != start && Arc::ptr_eq(&m.1, file) && m.2 < from + size && from < m.2 + m.0 as u64)
}
/// For Metal, see shared.cpp: the memory that was made together with this. False
/// if that is not known, or if it is part of the heap.
#[no_mangle]
unsafe extern "C" fn mxe_memory_around(at: usize, size: usize, start: *mut usize, length: *mut usize) -> bool {
    extern "C" {
        fn mi_is_in_heap_region(p: *const c_void) -> bool;
    }
    let areas = AREAS.lock().unwrap_or_else(|e| e.into_inner());
    let Some((&from, &bytes)) = areas.range(..=at).next_back() else { return false };
    if at + size > from + bytes || mi_is_in_heap_region(at as *const c_void) {
        return false;
    }
    (*start, *length) = (from, bytes);
    true
}
#[cfg(mxe_metal)]
extern "C" {
    fn mxe_metal_leave(at: usize, size: u64);
    fn mxe_metal_left();
    fn mxe_metal_forks() -> bool;
    fn mxe_metal_apart(at: usize, size: u64);
    fn mxe_metal_holds(at: usize, size: u64) -> bool;
}
/// Built without Metal: no memory belongs to it.
#[cfg(not(mxe_metal))]
mod without_metal {
    pub unsafe fn mxe_metal_leave(_at: usize, _size: u64) {}
    pub unsafe fn mxe_metal_left() {}
    pub unsafe fn mxe_metal_forks() -> bool {
        true
    }
    pub unsafe fn mxe_metal_apart(_at: usize, _size: u64) {}
    pub unsafe fn mxe_metal_holds(_at: usize, _size: u64) -> bool {
        false
    }
}
#[cfg(not(mxe_metal))]
use without_metal::*;
pub fn metal_holds(at: usize, size: usize) -> bool {
    unsafe { mxe_metal_holds(at, size as u64) }
}
/// Memory without a file that the program asked for and may write: length by
/// address. The list in /proc is far too slow for each picture of a film.
static AREAS: Mutex<BTreeMap<usize, usize>> = Mutex::new(BTreeMap::new());

pub fn try_hold(held: &mut Vec<crate::sys::fork::Held>) -> Option<()> {
    held.push(crate::sys::fork::try_hold(&SHARED)?);
    held.push(crate::sys::fork::try_hold(&ELSEWHERE)?);
    held.push(crate::sys::fork::try_hold(&AREAS)?);
    Some(())
}
pub fn area_begins(at: usize, size: usize) {
    area_ends(at, size);
    AREAS.lock().unwrap_or_else(|e| e.into_inner()).insert(at, size.next_multiple_of(4096));
}
/// These addresses are other memory now, or have other rights.
pub fn area_ends(at: usize, size: usize) {
    let (start, end) = (at & !4095, (at + size).next_multiple_of(4096));
    let mut areas = AREAS.lock().unwrap_or_else(|e| e.into_inner());
    while let Some((from, bytes)) = areas.range(..end).next_back().map(|(a, b)| (*a, *b)).filter(|(a, b)| a + b > start) {
        areas.remove(&from);
        if from + bytes > end {
            areas.insert(end, from + bytes - end);
        }
        if from < start {
            areas.insert(from, start - from);
        }
    }
}
/// While this exists, no thread shares memory with the graphics card.
#[must_use]
pub struct Leaving(());
impl Leaving {
    fn begin(at: usize, size: usize) -> Self {
        unsafe { mxe_metal_leave(at, size as u64) };
        Self(())
    }
}
impl Drop for Leaving {
    fn drop(&mut self) {
        unsafe { mxe_metal_left() };
    }
}
impl crate::sys::fork::Lock for Leaving {}
/// Metal has no memory of the program without a use, and takes no more.
pub fn try_hold_metal() -> Option<crate::sys::fork::Held> {
    unsafe { mxe_metal_forks() }.then(|| Box::new(Leaving(())) as _)
}
/// The program gives this memory back, or puts other memory in its place. Call
/// it before that happens, and drop the result afterwards. The system always
/// takes whole pages. A rest that stayed here would keep the file open.
pub fn memory_leaves(at: usize, size: usize) -> Leaving {
    let size = size.checked_next_multiple_of(PAGE).unwrap_or(size);
    let known = at != 0 && size != 0 && at.checked_add(size).is_some();
    let leaving = if known { Leaving::begin(at, size) } else { Leaving::begin(0, 0) };
    if known {
        forget_shared(at, size);
        area_ends(at, size);
    }
    leaving
}
/// These addresses are no shared memory any more.
pub fn forget_shared(at: usize, size: usize) {
    let mut shared = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    if shared.is_empty() {
        return;
    }
    let gone: Vec<usize> = shared.range(..at + size).filter(|(start, m)| **start + m.0 > at).map(|(start, _)| *start).collect();
    for start in gone {
        let Some((length, file, offset)) = shared.remove(&start) else { continue };
        if start < at {
            shared.insert(start, (at - start, file.clone(), offset));
        }
        if start + length > at + size {
            shared.insert(at + size, (start + length - at - size, file, offset + (at + size - start) as u64));
        }
    }
}

pub unsafe extern "C" fn mach_make_memory_entry_64(_task: u32, size: *mut u64, at: u64, rights: c_int, out: *mut u32, parent: u32) -> c_int {
    let length = (*size as usize).next_multiple_of(PAGE);
    if length == 0 {
        return INVALID_ARGUMENT;
    }
    let from = match space().ports.get(&parent).and_then(|p| p.thing.clone()) {
        Some(Thing::Memory(m)) => Some(m),
        _ => None,
    };
    let found = match from {
        Some(m) if at + length as u64 <= m.size => Some((m.file, m.offset + at)),
        Some(_) => return INVALID_ARGUMENT,
        None if rights & NEW_MEMORY != 0 => new_file(length).map(|f| (f, 0)),
        None => file_of(at as usize & !(PAGE - 1), length),
    };
    let refused = |step: &str| {
        let error = std::io::Error::last_os_error();
        eprintln!("mxe: {length} bytes of shared memory: {step} failed: {error}; open files: {}", open_files());
        FAILURE
    };
    let Some((mut file, offset)) = found else { return refused("making them") };
    if rights & WRITE == 0 {
        let Some(f) = read_only(&file) else { return refused("opening them only to read") };
        file = f;
    }
    *size = length as u64;
    *out = space().add_thing(Thing::Memory(Memory { file, offset, size: length as u64 }));
    SUCCESS
}
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn mach_vm_map(
    _task: u32, address: *mut usize, size: usize, mask: usize, flags: c_int, object: u32, offset: u64, copy: c_int, rights: c_int, _most: c_int, _inherit: c_int,
) -> c_int {
    let size = if object == 0 { pages::whole(size) } else { size.next_multiple_of(PAGE) };
    if size == 0 {
        return INVALID_ARGUMENT;
    }
    let memory = if object == 0 {
        None
    } else {
        match space().ports.get(&object).and_then(|p| p.thing.clone()) {
            Some(Thing::Memory(m)) if offset + size as u64 <= m.size.next_multiple_of(PAGE as u64) => Some(m),
            _ => return INVALID_ARGUMENT,
        }
    };
    if let Some(m) = &memory {
        settle(&m.file);
    }
    let (fd, offset) = memory.as_ref().map_or((-1, 0), |m| (m.file.as_raw_fd(), m.offset + offset));
    let kind = match &memory {
        None => libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE,
        Some(_) if copy != 0 => libc::MAP_PRIVATE,
        Some(_) => libc::MAP_SHARED,
    };
    let place = if flags & ANYWHERE == 0 {
        (*address as *mut c_void, if flags & OVERWRITE != 0 { libc::MAP_FIXED } else { libc::MAP_FIXED_NOREPLACE })
    } else {
        // Room for an address with these bits clear, at the edge of a page.
        let align = (mask | pages::size() - 1) + 1;
        let all = pages::reserve(pages::whole(size), align, libc::PROT_NONE, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE);
        if all == libc::MAP_FAILED {
            return NO_SPACE;
        }
        (all, libc::MAP_FIXED)
    };
    let _leaving = (place.1 & libc::MAP_FIXED != 0).then(|| Leaving::begin(place.0 as usize, size));
    let p = crate::sys::areas::mmap(place.0, size, protection(rights), kind | place.1, fd, offset as i64);
    if p == libc::MAP_FAILED {
        crate::sys::misc::refused("mach_vm_map", *address, size, format_args!("mask {mask:#x}, flags {flags:#x}, object {object}, rights {rights}"));
        // An entry that allows less than the program wants. Chromium looks for just this answer.
        const INVALID_RIGHT: c_int = 17;
        let answer = if *libc::__errno_location() == libc::EACCES { INVALID_RIGHT } else { NO_SPACE };
        if flags & ANYWHERE != 0 {
            pages::unmap(place.0, pages::whole(size));
        }
        return answer;
    }
    if place.1 & libc::MAP_FIXED != 0 {
        forget_shared(p as usize, size);
    }
    if rights & 7 == READ | WRITE {
        area_begins(p as usize, size);
    } else {
        area_ends(p as usize, size);
    }
    if let Some(m) = memory.filter(|_| copy == 0) {
        SHARED.lock().unwrap_or_else(|e| e.into_inner()).insert(p as usize, (size, m.file, offset));
    }
    *address = p as usize;
    SUCCESS
}

pub unsafe extern "C" fn fileport_makeport(fd: c_int, out: *mut u32) -> c_int {
    let own = libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 0);
    if own < 0 {
        return -1;
    }
    *out = space().add_thing(Thing::File(Arc::new(OwnedFd::from_raw_fd(own))));
    0
}
pub extern "C" fn fileport_makefd(name: u32) -> c_int {
    match space().ports.get(&name).and_then(|p| p.thing.clone()) {
        Some(Thing::File(f)) => unsafe { libc::fcntl(f.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 0) },
        _ => {
            unsafe { *libc::__errno_location() = libc::EINVAL };
            -1
        }
    }
}

/// The process that a task port stands for.
pub fn process(task: u32) -> Option<c_int> {
    if task == unsafe { super::super::mach::TASK_SELF } {
        return Some(unsafe { libc::getpid() });
    }
    match space().ports.get(&task)?.thing {
        Some(Thing::Task(pid, _)) => Some(pid),
        _ => None,
    }
}
/// A port that only names a process. This one names itself; others are not told about.
pub unsafe extern "C" fn task_name_for_pid(_task: u32, pid: c_int, out: *mut u32) -> c_int {
    let own = pid == libc::getpid();
    *out = if own { super::super::mach::TASK_SELF } else { 0 };
    if own { SUCCESS } else { FAILURE }
}
pub unsafe extern "C" fn pid_for_task(task: u32, out: *mut c_int) -> c_int {
    match process(task) {
        Some(pid) => {
            *out = pid;
            SUCCESS
        }
        None => FAILURE,
    }
}
pub unsafe extern "C" fn mach_vm_read_overwrite(task: u32, at: usize, size: usize, to: usize, done: *mut u64) -> c_int {
    let Some(pid) = process(task) else { return INVALID_ARGUMENT };
    let own = libc::iovec { iov_base: to as *mut c_void, iov_len: size };
    let other = libc::iovec { iov_base: at as *mut c_void, iov_len: size };
    if libc::process_vm_readv(pid, &own, 1, &other, 1, 0) != size as isize {
        return 1; // no such memory
    }
    if !done.is_null() {
        *done = size as u64;
    }
    SUCCESS
}
pub unsafe extern "C" fn mach_vm_read(task: u32, at: usize, size: usize, out: *mut usize, count: *mut u32) -> c_int {
    let p = crate::sys::pages::fresh(size.max(1));
    if p == libc::MAP_FAILED {
        return NO_SPACE;
    }
    let result = mach_vm_read_overwrite(task, at, size, p as usize, std::ptr::null_mut());
    if result != SUCCESS {
        crate::sys::pages::unmap(p, size.max(1));
        return result;
    }
    *out = p as usize;
    *count = size as u32;
    SUCCESS
}
pub unsafe extern "C" fn vm_copy(task: u32, from: usize, size: usize, to: usize) -> c_int {
    mach_vm_read_overwrite(task, from, size, to, std::ptr::null_mut())
}

/// The first memory at or after `at`: start, length, rights, whether shared.
fn region(task: u32, at: usize) -> Option<(usize, usize, c_int, bool)> {
    let text = std::fs::read_to_string(format!("/proc/{}/maps", process(task)?)).ok()?;
    text.lines().find_map(|l| {
        let mut words = l.split_whitespace();
        let (start, end) = words.next()?.split_once('-')?;
        let (start, end) = (usize::from_str_radix(start, 16).ok()?, usize::from_str_radix(end, 16).ok()?);
        let bits = words.next()?.as_bytes();
        let rights = (bits[0] == b'r') as c_int | ((bits[1] == b'w') as c_int) << 1 | ((bits[2] == b'x') as c_int) << 2;
        (end > at).then_some((start, end - start, rights, bits[3] == b's'))
    })
}
pub unsafe extern "C" fn mach_vm_region(task: u32, at: *mut usize, size: *mut usize, _kind: c_int, info: *mut u8, count: *mut u32, name: *mut u32) -> c_int {
    const WORDS: u32 = 9;
    let Some((start, length, rights, shared)) = region(task, *at) else { return 1 };
    if *count < WORDS {
        return INVALID_ARGUMENT;
    }
    (*at, *size, *count) = (start, length, WORDS);
    std::ptr::write_bytes(info, 0, WORDS as usize * 4);
    put(info, 0, rights);
    put(info, 4, READ | WRITE | 4);
    put(info, 8, 1u32); // copied to children
    put(info, 12, shared as u32);
    if !name.is_null() {
        *name = 0;
    }
    SUCCESS
}
pub unsafe extern "C" fn mach_vm_region_recurse(task: u32, at: *mut usize, size: *mut usize, depth: *mut u32, info: *mut u8, count: *mut u32) -> c_int {
    let Some((start, length, rights, shared)) = region(task, *at) else { return 1 };
    let words = (*count).min(19);
    if words < 9 {
        return INVALID_ARGUMENT;
    }
    (*at, *size, *depth, *count) = (start, length, 0, words);
    std::ptr::write_bytes(info, 0, words as usize * 4);
    put(info, 0, rights);
    put(info, 4, READ | WRITE | 4);
    put(info, 8, 1u32);
    if words > 10 {
        put(info, 41, if shared { 4u8 } else { 2 }); // shared, private
    }
    SUCCESS
}
pub unsafe extern "C" fn host_page_size(_host: u32, out: *mut usize) -> c_int {
    *out = super::super::mach::PAGE_SIZE;
    SUCCESS
}
/// Only the port for services is known.
pub unsafe extern "C" fn task_get_special_port(_task: u32, which: c_int, out: *mut u32) -> c_int {
    const BOOTSTRAP: c_int = 4;
    *out = if which == BOOTSTRAP { super::BOOTSTRAP } else { 0 };
    SUCCESS
}
