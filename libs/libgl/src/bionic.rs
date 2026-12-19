//! Process-local memory, time and diagnostics for the Android CPU renderer.
use core::alloc::{GlobalAlloc, Layout};
struct Bionic;
extern "C" {
    fn posix_memalign(slot: *mut *mut u8, alignment: usize, size: usize) -> i32;
    fn free(ptr: *mut u8);
    fn _exit(code: i32) -> !;
    fn write(fd: i32, p: *const u8, n: usize) -> isize;
    fn clock_gettime(clock: i32, t: *mut i64) -> i32;
}
unsafe impl GlobalAlloc for Bionic {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let mut out = core::ptr::null_mut();
        if posix_memalign(&mut out, l.align().max(8), l.size().max(1)) != 0 {
            return core::ptr::null_mut();
        }
        out
    }
    unsafe fn dealloc(&self, p: *mut u8, _: Layout) {
        free(p);
    }
}
#[global_allocator]
static HEAP: Bionic = Bionic;
pub fn exit(code: u32) -> ! {
    unsafe { _exit(code as i32) }
}
pub fn write_bytes(b: &[u8]) {
    unsafe {
        write(2, b.as_ptr(), b.len());
    }
}
pub fn serial_print(args: core::fmt::Arguments) {
    struct Console;
    impl core::fmt::Write for Console {
        fn write_str(&mut self, s: &str) -> core::fmt::Result {
            write_bytes(s.as_bytes());
            Ok(())
        }
    }
    let _ = core::fmt::write(&mut Console, args);
}
pub fn uptime_ms() -> u32 {
    let mut t = [0i64; 2];
    unsafe {
        clock_gettime(1, t.as_mut_ptr());
    }
    (t[0] * 1000 + t[1] / 1000000) as u32
}
