// SPDX-License-Identifier: MIT
//! Freestanding Win64 support for an isolated, direct Vulkan ICD probe.

use core::{
    alloc::{GlobalAlloc, Layout},
    ffi::c_void,
    mem, ptr,
};

type Handle = *mut c_void;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetProcessHeap() -> Handle;
    fn HeapAlloc(heap: Handle, flags: u32, bytes: usize) -> *mut u8;
    fn HeapFree(heap: Handle, flags: u32, address: *mut u8) -> i32;
    fn ExitProcess(code: u32) -> !;
    fn GetStdHandle(which: u32) -> Handle;
    fn WriteFile(
        file: Handle,
        data: *const u8,
        len: u32,
        written: *mut u32,
        overlapped: Handle,
    ) -> i32;
}

struct Heap;

#[global_allocator]
static ALLOCATOR: Heap = Heap;

// SAFETY: the process heap is serialized. Win64 provides 16-byte alignment.
// Larger alignments store the original pointer just before the aligned block.
unsafe impl GlobalAlloc for Heap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.align() <= 16 {
            return unsafe { HeapAlloc(GetProcessHeap(), 0, layout.size()) };
        }
        let header = mem::size_of::<*mut u8>();
        let Some(size) = layout
            .size()
            .checked_add(layout.align() - 1 + header)
            .filter(|&n| n <= isize::MAX as usize)
        else {
            return ptr::null_mut();
        };
        unsafe {
            let raw = HeapAlloc(GetProcessHeap(), 0, size);
            if raw.is_null() {
                return raw;
            }
            let start = raw.add(header);
            let aligned = start.add(start.align_offset(layout.align()));
            aligned.cast::<*mut u8>().sub(1).write(raw);
            aligned
        }
    }

    unsafe fn dealloc(&self, address: *mut u8, layout: Layout) {
        unsafe {
            let raw = if layout.align() > 16 {
                address.cast::<*mut u8>().sub(1).read()
            } else {
                address
            };
            HeapFree(GetProcessHeap(), 0, raw);
        }
    }
}

pub fn exit(code: u32) -> ! {
    unsafe { ExitProcess(code) }
}

pub fn print(text: &str) {
    write_stdout(text.as_bytes());
}

// Keep the marker and reason together even when kernel diagnostics share
// the serial console. Reporting an allocation failure must not need the heap.
pub fn icd_failure(reason: &str) {
    const PREFIX: &[u8] = b"ICD FAIL ";
    let mut line = [0u8; 256];
    let end = PREFIX.len() + reason.len();
    if end >= line.len() {
        // Preserve the full text if a future error exceeds the stack buffer.
        print("ICD FAIL ");
        print(reason);
        print("\n");
        return;
    }
    line[..PREFIX.len()].copy_from_slice(PREFIX);
    line[PREFIX.len()..end].copy_from_slice(reason.as_bytes());
    line[end] = b'\n';
    write_stdout(&line[..=end]);
}

fn write_stdout(mut bytes: &[u8]) {
    let stdout = unsafe { GetStdHandle(-11i32 as u32) };
    while !bytes.is_empty() {
        let n = bytes.len().min(u32::MAX as usize) as u32;
        let mut written = 0;
        let ok = unsafe { WriteFile(stdout, bytes.as_ptr(), n, &mut written, ptr::null_mut()) };
        if ok == 0 || written == 0 || written > n {
            break;
        }
        bytes = &bytes[written as usize..];
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    print("VIDEO ICD panic\n");
    exit(101)
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn QueryPerformanceCounter(ticks: *mut u64) -> i32;
    fn QueryPerformanceFrequency(hz: *mut u64) -> i32;
}

pub fn counter() -> crate::Result<u64> {
    let mut ticks = 0;
    if unsafe { QueryPerformanceCounter(&mut ticks) } == 0 {
        return Err("performance counter unavailable");
    }
    Ok(ticks)
}

pub fn fps_milli(frames: u64, ticks: u64) -> crate::Result<u64> {
    let mut hz = 0;
    if unsafe { QueryPerformanceFrequency(&mut hz) } == 0 || hz == 0 {
        return Err("performance frequency unavailable");
    }
    hz.checked_mul(frames)
        .and_then(|n| n.checked_mul(1000))
        .and_then(|n| n.checked_div(ticks))
        .ok_or("invalid timing interval")
}
