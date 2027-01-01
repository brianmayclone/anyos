// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Host-mode syscall shims for libfont — uses std::fs.

use std::io::Write;

pub fn sbrk(_increment: u32) -> u64 {
    u64::MAX // Not used on host (system allocator)
}

pub fn mmap(_size: u32) -> u64 {
    u64::MAX
}

pub fn munmap(_addr: u64, _size: u32) -> u64 {
    0
}

pub fn exit(code: u32) -> ! {
    std::process::exit(code as i32);
}

pub fn close(_fd: u32) {}

pub fn gpu_has_accel() -> u32 {
    0 // No GPU accel on host — use greyscale AA
}

pub fn open(_path: &[u8], _flags: u32) -> u32 {
    u32::MAX // Not used directly; read_file handles everything
}

pub fn read(_fd: u32, _buf: *mut u8, _count: u32) -> u32 {
    0
}

pub fn fstat(_fd: u32, _stat_buf: *mut u8) -> u32 {
    u32::MAX
}

pub fn log(msg: &[u8]) {
    let _ = std::io::stderr().write_all(msg);
}

pub fn log_str(msg: &str) {
    log(msg.as_bytes());
    log(b"\n");
}

/// Read an entire file into a Vec<u8>. Uses std::fs on host.
pub fn read_file(path: &[u8]) -> Option<alloc::vec::Vec<u8>> {
    let path_str = core::str::from_utf8(path).ok()?;
    // Strip null terminator if present
    let path_str = path_str.trim_end_matches('\0');
    // Keep the host renderer's built-in font slots in sync with the guest.
    // An ordinary Linux host has no /System mount.
    if let Some(name) = path_str.strip_prefix("/System/fonts/") {
        if !name.contains('/') && name.ends_with(".ttf") {
            let fonts = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../sysroot/System/fonts");
            if let Ok(bytes) = std::fs::read(fonts.join(name)) {
                return Some(bytes);
            }
        }
    }
    if path_str == "/System/fonts/DroidSansFallbackFull.ttf" {
        let staged = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../build/sysroot/System/fonts/DroidSansFallbackFull.ttf");
        return std::fs::read(std::env::var_os("ANYOS_CJK_FONT_FILE").map_or(staged, Into::into)).ok();
    }
    std::fs::read(path_str).ok()
}
