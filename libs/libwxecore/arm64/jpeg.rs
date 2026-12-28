// SPDX-License-Identifier: MIT
//! JPEG adapter for GDI+. Use the DLL's CRT heap for both scratch and pixels.
#![no_std]
#![allow(dead_code)]
extern crate alloc;
#[allow(unused_assignments)]
mod jpeg;
mod jpeg_tables;
mod types;

use core::{alloc::{GlobalAlloc, Layout}, ptr, slice};

extern "C" {
    fn malloc(size: usize) -> *mut u8;
    fn free(p: *mut u8);
}

struct Heap;
#[global_allocator]
static HEAP: Heap = Heap;

unsafe impl GlobalAlloc for Heap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.align() > 16 { return ptr::null_mut(); }
        malloc(layout.size())
    }

    unsafe fn dealloc(&self, p: *mut u8, _: Layout) {
        free(p)
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    unsafe { core::arch::asm!("brk #0", options(noreturn)) }
}

const BAD: i32 = 13;
const OOM: i32 = 3;

/// The caller supplies the complete stream and three writable output slots.
/// On success the bitmap owns the ARGB buffer and releases it with free().
#[no_mangle]
pub unsafe extern "C" fn wxe_jpeg(
    bytes: *const u8, size: u32, limit: u32,
    width: *mut u32, height: *mut u32, pixels: *mut *mut u32,
) -> i32 {
    let data = slice::from_raw_parts(bytes, size as usize);
    let Some(info) = jpeg::probe(data) else { return BAD };
    let count = info.width as usize * info.height as usize;
    if info.width > limit || info.height > limit || count > 1 << 24 || info.scratch_needed > 128 << 20 {
        return OOM;
    }
    let scratch_len = info.scratch_needed as usize;
    let scratch = malloc(scratch_len);
    if scratch.is_null() { return OOM; }
    let out = malloc(count * 4).cast::<u32>();
    if out.is_null() {
        free(scratch);
        return OOM;
    }
    ptr::write_bytes(out, 0, count);
    ptr::write_bytes(scratch, 0, scratch_len);
    let rc = jpeg::decode(data, slice::from_raw_parts_mut(out, count),
                          slice::from_raw_parts_mut(scratch, scratch_len));
    free(scratch);
    if rc != types::ERR_OK {
        free(out.cast());
        return BAD;
    }
    *width = info.width;
    *height = info.height;
    *pixels = out;
    0
}
