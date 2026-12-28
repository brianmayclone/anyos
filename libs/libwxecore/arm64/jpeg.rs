// SPDX-License-Identifier: MIT
//! JPEG, GIF and TIFF adapter for GDI+. Use the DLL's CRT heap for both scratch and pixels.
#![no_std]
#![allow(dead_code)]
extern crate alloc;
#[allow(unused_assignments)]
mod jpeg;
mod jpeg_tables;
mod types;
mod ttf;
mod cff;
mod glyphs;
mod gif;
mod lzw;
mod tiff;
mod deflate;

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
pub unsafe extern "C" fn wxe_libimage(
    format: u32,
    bytes: *const u8, size: u32, limit: u32,
    width: *mut u32, height: *mut u32, pixels: *mut *mut u32,
) -> i32 {
    let data = slice::from_raw_parts(bytes, size as usize);
    let (info, decode): (_, fn(&[u8], &mut [u32], &mut [u8]) -> i32) = match format {
        0xae => (jpeg::probe(data), jpeg::decode),
        0xb0 => (gif::probe(data), gif::decode),
        0xb1 => (tiff::probe(data), tiff::decode),
        _ => return BAD,
    };
    let Some(info) = info else { return BAD };
    let count = info.width as usize * info.height as usize;
    if info.width > limit || info.height > limit || count > 1 << 24 || info.scratch_needed > 128 << 20 {
        return OOM;
    }
    let scratch_len = info.scratch_needed as usize;
    let scratch = malloc(scratch_len.max(1));
    if scratch.is_null() { return OOM; }
    let out = malloc(count * 4).cast::<u32>();
    if out.is_null() {
        free(scratch);
        return OOM;
    }
    ptr::write_bytes(out, 0, count);
    ptr::write_bytes(scratch, 0, scratch_len);
    let rc = decode(data, slice::from_raw_parts_mut(out, count),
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

// Windows ARM64 stack probe for the decoder's large frames. X15 holds
// the size in 16-byte units and is reused by the caller to adjust SP.
core::arch::global_asm!(
    ".text",
    ".p2align 2",
    ".globl __chkstk",
    "__chkstk:",
    "mov x16, sp",
    "sub x17, x16, x15, lsl #4",
    "2:",
    "sub x16, x16, #4096",
    "cmp x16, x17",
    "b.ls 3f",
    "ldr wzr, [x16]",
    "b 2b",
    "3:",
    "ldr wzr, [x17]",
    "ret",
);
