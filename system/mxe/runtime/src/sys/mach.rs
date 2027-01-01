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
    let p = super::pages::map(hint as *mut c_void, size, libc::PROT_READ | libc::PROT_WRITE,
        libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE | fixed, -1, 0);
    if p == libc::MAP_FAILED {
        super::misc::refused("vm_allocate", hint, size, format_args!("flags {flags:#x}"));
        return 3; // KERN_NO_SPACE
    }
    super::port::area_begins(p as usize, size);
    *address = p as usize;
    0
}
pub unsafe extern "C" fn vm_deallocate(_task: u32, address: usize, size: usize) -> c_int {
    let _leaving = super::port::memory_leaves(address, super::pages::leaving(address, size));
    if super::pages::unmap(address as *mut c_void, size) == 0 { 0 } else { 1 }
}
pub unsafe extern "C" fn vm_protect(_task: u32, address: usize, size: usize, _max: c_int, prot: c_int) -> c_int {
    let start = address & !4095;
    if super::misc::mprotect(start as *mut c_void, address + size - start, prot) == 0 { 0 } else { 2 }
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
/// The numbers behind a name in a file such as `/proc/meminfo`.
fn numbers(text: &str, name: &str) -> Vec<u64> {
    text.lines().find_map(|l| l.strip_prefix(name)).map(|l| l.split_whitespace().filter_map(|n| n.parse().ok()).collect()).unwrap_or_default()
}
/// Free, active, inactive and wired pages, and those with contents of files.
unsafe fn memory() -> [u32; 5] {
    let text = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let of = |name| numbers(&text, name).first().copied().unwrap_or(0) * 1024;
    let (all, free, active, inactive) = (of("MemTotal:"), of("MemFree:"), of("Active:"), of("Inactive:"));
    let page = PAGE_SIZE as u64;
    [free, active, inactive, all.saturating_sub(free + active + inactive), of("Cached:")].map(|n| (n / page) as u32)
}
/// `host_statistics` and `host_statistics64`: load, memory and time of the
/// processors. Events that nobody counts here are zero.
pub unsafe extern "C" fn host_statistics(_host: u32, kind: u32, out: *mut u8, count: *mut u32) -> c_int {
    const LOAD: u32 = 1;
    const MEMORY: u32 = 2;
    const TIME: u32 = 3;
    const MEMORY_64: u32 = 4;
    let need = match kind { LOAD => 6, MEMORY => 12, TIME => 4, MEMORY_64 => 38, _ => return 4 };
    if *count < need {
        return FAILURE;
    }
    std::ptr::write_bytes(out, 0, need as usize * 4);
    match kind {
        LOAD => {
            let mut load = [0f64; 3];
            libc::getloadavg(load.as_mut_ptr(), 3);
            for (i, l) in load.iter().enumerate() {
                put(out, i * 4, (l * 1000.0) as u32);
                put(out, 12 + i * 4, (l * 1000.0) as u32);
            }
        }
        TIME => {
            // Linux: user, nice, system, idle, waiting. Both count 100 a second.
            let t = numbers(&std::fs::read_to_string("/proc/stat").unwrap_or_default(), "cpu ");
            let at = |i: usize| t.get(i).copied().unwrap_or(0) as u32;
            for (i, v) in [at(0), at(2), at(3).wrapping_add(at(4)), at(1)].into_iter().enumerate() {
                put(out, i * 4, v);
            }
        }
        _ => {
            let pages = memory();
            for (i, v) in pages[..4].iter().enumerate() {
                put(out, i * 4, *v);
            }
            if kind == MEMORY_64 {
                put(out, 136, pages[4]); // pages of files
            }
        }
    }
    *count = need;
    0
}
/// `thread_info`: time used, state and number of a thread.
pub unsafe extern "C" fn thread_info(thread: u32, kind: u32, out: *mut u8, count: *mut u32) -> c_int {
    const BASIC: u32 = 3;
    const IDENTIFIER: u32 = 4;
    let need = match kind { BASIC => 10, IDENTIFIER => 6, _ => return 4 };
    if *count < need {
        return FAILURE;
    }
    let Ok(stat) = std::fs::read_to_string(format!("/proc/self/task/{thread}/stat")) else { return 4 };
    std::ptr::write_bytes(out, 0, need as usize * 4);
    if kind == IDENTIFIER {
        put(out, 0, thread as u64);
    } else {
        // After the name, which may contain anything: state, then numbers.
        let rest: Vec<&str> = stat.rsplit(')').next().unwrap_or("").split_whitespace().collect();
        let ticks = libc::sysconf(libc::_SC_CLK_TCK).max(1) as u64;
        for (i, field) in [11, 12].into_iter().enumerate() {
            let t: u64 = rest.get(field).and_then(|n| n.parse().ok()).unwrap_or(0);
            put(out, i * 8, (t / ticks) as u32);
            put(out, i * 8 + 4, (t % ticks * 1_000_000 / ticks) as u32);
        }
        put(out, 20, 1u32); // shares time with others
        put(out, 24, match rest.first() { Some(&"R") => 1u32, Some(&"T") => 2, Some(&"D") => 4, _ => 3 });
    }
    *count = need;
    0
}
pub extern "C" fn unsupported() -> c_int {
    FAILURE
}
pub extern "C" fn success() -> c_int {
    0
}
