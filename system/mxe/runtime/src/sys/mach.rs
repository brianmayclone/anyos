//! The few Mach calls that programs make directly.
use super::put;
use std::ffi::{c_int, c_void};

const FAILURE: c_int = 5;

pub static mut TASK_SELF: u32 = 0x103;
pub static mut PAGE_SIZE: usize = 4096;
pub static mut PAGE_MASK: usize = 4095;
pub static mut PAGE_SHIFT: c_int = 12;

pub extern "C" fn host_self() -> u32 {
    0x203
}
pub extern "C" fn thread_self() -> u32 {
    unsafe { libc::gettid() as u32 }
}
pub unsafe extern "C" fn vm_allocate(_task: u32, address: *mut usize, size: usize, flags: c_int) -> c_int {
    const ANYWHERE: c_int = 1;
    let (hint, fixed) = if flags & ANYWHERE != 0 { (0, 0) } else { (*address, libc::MAP_FIXED_NOREPLACE) };
    let p = libc::mmap(hint as *mut c_void, size, libc::PROT_READ | libc::PROT_WRITE,
        libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | fixed, -1, 0);
    if p == libc::MAP_FAILED {
        return 3; // KERN_NO_SPACE
    }
    *address = p as usize;
    0
}
pub unsafe extern "C" fn vm_deallocate(_task: u32, address: usize, size: usize) -> c_int {
    if libc::munmap(address as *mut c_void, size) == 0 { 0 } else { 1 }
}
pub unsafe extern "C" fn vm_protect(_task: u32, address: usize, size: usize, _max: c_int, prot: c_int) -> c_int {
    let start = address & !4095;
    if libc::mprotect(start as *mut c_void, address + size - start, super::misc::protection(prot)) == 0 { 0 } else { 2 }
}
/// `task_info` with memory use, other kinds are refused.
pub unsafe extern "C" fn task_info(_task: u32, kind: u32, out: *mut u8, count: *mut u32) -> c_int {
    const BASIC: u32 = 20;
    if kind != BASIC || *count < 12 {
        return FAILURE;
    }
    let statm = std::fs::read_to_string("/proc/self/statm").unwrap_or_default();
    let mut pages = statm.split_whitespace().filter_map(|n| n.parse::<u64>().ok());
    std::ptr::write_bytes(out, 0, 48);
    put(out, 0, pages.next().unwrap_or(0) * 4096);
    let resident = pages.next().unwrap_or(0) * 4096;
    put(out, 8, resident);
    put(out, 16, resident);
    *count = 12;
    0
}
pub extern "C" fn unsupported() -> c_int {
    FAILURE
}
pub extern "C" fn success() -> c_int {
    0
}
