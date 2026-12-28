//! Semaphores of the kernel. Their state is in shared memory, so they work in
//! every process that has a right to them.
use super::super::time::mach_absolute_time;
use super::{codes::*, space, wire, Space};
use std::ffi::c_int;
use std::os::fd::{AsRawFd, OwnedFd};
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering::*};
use std::sync::{Arc, Mutex};

const ARENA: usize = 64 << 10;
#[repr(C)]
struct State {
    /// The threads sleep on it.
    value: AtomicI32,
    ended: AtomicU32,
}
/// A piece of shared memory with many of them. It stays mapped.
#[derive(Clone)]
struct Arena {
    file: Arc<OwnedFd>,
    address: usize,
}
pub struct Semaphore {
    arena: Arena,
    offset: usize,
}
fn map(file: OwnedFd) -> Option<Arena> {
    let p = unsafe { crate::sys::areas::mmap(std::ptr::null_mut(), ARENA, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, file.as_raw_fd(), 0) };
    (p != libc::MAP_FAILED).then(|| Arena { file: Arc::new(file), address: p as usize })
}
impl Semaphore {
    fn new(value: i32) -> Option<Semaphore> {
        static NEXT: Mutex<Option<(Arena, usize)>> = Mutex::new(None);
        let mut next = NEXT.lock().unwrap_or_else(|e| e.into_inner());
        if next.as_ref().is_none_or(|n| n.1 + 8 > ARENA) {
            let file = wire::memory_file(c"semaphores")?;
            if unsafe { libc::ftruncate(file.as_raw_fd(), ARENA as i64) } != 0 {
                return None;
            }
            *next = Some((map(file)?, 0));
        }
        let (arena, used) = next.as_mut()?;
        let s = Semaphore { arena: arena.clone(), offset: *used };
        *used += 8;
        s.state().value.store(value, Release);
        Some(s)
    }
    fn state(&self) -> &State {
        unsafe { &*((self.arena.address + self.offset) as *const State) }
    }
    pub fn place(&self) -> usize {
        self.offset
    }
    pub fn file(&self) -> Arc<OwnedFd> {
        self.arena.file.clone()
    }
    fn wake(&self, count: c_int) {
        unsafe { libc::syscall(libc::SYS_futex, &self.state().value, libc::FUTEX_WAKE, count) };
    }
}
impl Space {
    pub fn add_semaphore(&mut self, file: OwnedFd, offset: usize) -> u32 {
        if offset % 8 != 0 || offset + 8 > ARENA {
            return 0;
        }
        let Some(arena) = map(file) else { return 0 };
        let name = self.name();
        self.semaphores.insert(name, Arc::new(Semaphore { arena, offset }));
        name
    }
}

pub unsafe extern "C" fn semaphore_create(_task: u32, out: *mut u32, _policy: c_int, value: c_int) -> c_int {
    if value < 0 {
        return INVALID_ARGUMENT;
    }
    let Some(new) = Semaphore::new(value) else { return NO_SPACE };
    let mut s = space();
    *out = s.name();
    s.semaphores.insert(*out, Arc::new(new));
    SUCCESS
}
pub extern "C" fn semaphore_destroy(_task: u32, name: u32) -> c_int {
    let Some(s) = space().semaphores.remove(&name) else { return INVALID_NAME };
    s.state().ended.store(1, Release);
    s.state().value.fetch_add(1, Release); // nobody falls asleep on the old value
    s.wake(c_int::MAX);
    SUCCESS
}
pub extern "C" fn semaphore_signal(name: u32) -> c_int {
    let Some(s) = space().semaphores.get(&name).cloned() else { return INVALID_NAME };
    s.state().value.fetch_add(1, Release);
    s.wake(1);
    SUCCESS
}
fn wait(name: u32, until: Option<u64>) -> c_int {
    let Some(s) = space().semaphores.get(&name).cloned() else { return INVALID_NAME };
    let state = s.state();
    loop {
        if state.ended.load(Acquire) != 0 {
            return TERMINATED;
        }
        let value = state.value.load(Acquire);
        if value > 0 {
            if state.value.compare_exchange(value, value - 1, AcqRel, Relaxed).is_ok() {
                return SUCCESS;
            }
            continue;
        }
        let now = mach_absolute_time();
        if until.is_some_and(|u| u <= now) {
            return TIMED_OUT;
        }
        let time = until.map(|u| super::super::sync::after((u - now) as i64));
        let time = time.as_ref().map_or(std::ptr::null(), |t| t as *const _);
        unsafe { libc::syscall(libc::SYS_futex, &state.value, libc::FUTEX_WAIT, value, time) };
    }
}
pub extern "C" fn semaphore_wait(name: u32) -> c_int {
    wait(name, None)
}
/// `mach_timespec_t` fits into one register: seconds, then nanoseconds.
pub extern "C" fn semaphore_timedwait(name: u32, time: u64) -> c_int {
    wait(name, Some(mach_absolute_time() + (time & 0xffff_ffff) * 1_000_000_000 + (time >> 32)))
}
