//! The page at a fixed address where macOS describes the processor. Programs
//! read it directly, for example to find out whether AVX-512 can be used.
use super::put;
use std::ffi::c_void;

const PAGE: usize = 0x7fff_ffe0_0000;
const SIZE: usize = 4096;
const VERSION: u16 = 14;

fn capabilities(count: usize) -> u64 {
    let mut c = 0x20 | 0x80 | 0x200 | (count.min(255) as u64) << 16; // 64-byte lines, TLS register, 64 bit
    if count == 1 {
        c |= 0x8000;
    }
    macro_rules! has {
        ($($name:tt => $bit:expr,)*) => { $( if std::is_x86_feature_detected!($name) { c |= $bit; } )* };
    }
    has! {
        "mmx" => 1, "sse" => 2, "sse2" => 4, "sse3" => 8, "ssse3" => 0x100, "sse4.1" => 0x400,
        "sse4.2" => 0x800, "aes" => 0x1000, "avx" => 1 << 24, "rdrand" => 1 << 25, "f16c" => 1 << 26,
        "fma" => 1 << 28, "avx2" => 1 << 29, "bmi1" => 1 << 30, "bmi2" => 1 << 31, "adx" => 1 << 34,
        "rdseed" => 1 << 35, "avx512f" => 1 << 38, "avx512cd" => 1 << 39, "avx512dq" => 1 << 40,
        "avx512bw" => 1 << 41, "avx512ifma" => 1 << 42, "avx512vbmi" => 1 << 43, "avx512vl" => 1 << 44,
        "vaes" => 1 << 45, "vpclmulqdq" => 1 << 46, "avx512vnni" => 1 << 47, "avx512bitalg" => 1 << 48,
        "avx512vpopcntdq" => 1 << 49,
    }
    c
}

/// `stack` is an address in the stack that the process started with. Its
/// unused part may cover the page and is given up, as the program has its own.
pub unsafe fn map(stack: usize) {
    let fixed = if stack > PAGE + 2 * SIZE { libc::MAP_FIXED } else { libc::MAP_FIXED_NOREPLACE };
    let page = crate::sys::areas::mmap(
        PAGE as *mut c_void,
        SIZE,
        libc::PROT_READ | libc::PROT_WRITE,
        libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | fixed,
        -1,
        0,
    );
    // anyOS keeps the range of the first stack for itself. All of it is there
    // from the beginning, so the page can be used as it is. The kernel tells
    // whether it can be written.
    let own = page == libc::MAP_FAILED
        && stack > PAGE + 2 * SIZE
        && libc::syscall(libc::SYS_clock_gettime, libc::CLOCK_MONOTONIC, PAGE) == 0;
    if page as usize != PAGE && !own {
        if page != libc::MAP_FAILED {
            crate::sys::areas::munmap(page, SIZE);
        }
        crate::debug!("no page for the description of the processor");
        return;
    }
    let page = PAGE as *mut c_void;
    let count = libc::sysconf(libc::_SC_NPROCESSORS_ONLN).max(1) as usize;
    let memory = libc::sysconf(libc::_SC_PHYS_PAGES).max(0) as u64 * SIZE as u64;
    let c = capabilities(count);
    let p = page as *mut u8;
    std::ptr::write_bytes(p, 0, SIZE);
    std::ptr::copy_nonoverlapping(c"commpage 64-bit".as_ptr() as *const u8, p, 16);
    put(p, 0x10, c);
    put(p, 0x1e, VERSION);
    put(p, 0x20, c as u32); // the number of processors is its third byte
    put(p, 0x26, 64u16);
    for at in 0x34..0x37 {
        put(p, at, count.min(255) as u8); // active, physical, logical
    }
    put(p, 0x37, 1u8);
    put(p, 0x38, memory);
    put(p, 0x4d, 12u8); // pages of 4096 bytes
    put(p, 0x4e, 12u8);
    crate::sys::areas::mprotect(page, SIZE, libc::PROT_READ);
}
