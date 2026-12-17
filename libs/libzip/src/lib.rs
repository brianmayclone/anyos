//! libzip — ZIP archive library for anyOS.
//!
//! Provides reading and writing of ZIP archives with DEFLATE support.
//! Built as a `.so` shared library loaded via `dl_open`/`dl_sym`.
//!
//! # Architecture
//! - Supports Stored (no compression) and DEFLATE methods
//! - Full inflate (decompression) with fixed and dynamic Huffman
//! - DEFLATE compression with LZ77 and fixed Huffman encoding
//! - CRC-32 verification on extraction
//!
//! # Export Convention
//! All public functions are `extern "C"` with `#[no_mangle]` for use via `dl_sym()`.

#![cfg_attr(not(feature = "host"), no_std)]
#![cfg_attr(all(not(feature = "host"), not(feature = "embedded")), no_main)]

extern crate alloc;

pub mod crc32;
pub mod deflate;
pub mod gzip;
pub mod inflate;
pub mod syscall;
pub mod tar;
pub mod xz;
pub mod zip;
pub mod zlib;

use alloc::vec::Vec;
use tar::{TarReader, TarWriter};
use zip::{ZipReader, ZipWriter};

// ── Allocator ───────────────────────────────────────────────────────────────

#[cfg(all(not(feature = "host"), not(feature = "embedded")))]
libheap::dll_allocator!(
    crate::syscall::sbrk,
    crate::syscall::mmap,
    crate::syscall::munmap
);

// ── Panic handler ───────────────────────────────────────────────────────────

#[cfg(all(not(feature = "host"), not(feature = "embedded")))]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    syscall::exit(1);
}

// ── Handle table ────────────────────────────────────────────────────────────

const MAX_HANDLES: usize = 8;
const MAX_GZIP_DECOMPRESSED_BYTES: usize = 512 * 1024 * 1024;

enum ZipHandle {
    Reader(ZipReader),
    Writer(ZipWriter),
    TarReader(TarReader),
    TarWriter(TarWriter),
}

static mut HANDLES: [Option<ZipHandle>; MAX_HANDLES] =
    [None, None, None, None, None, None, None, None];

fn alloc_handle(h: ZipHandle) -> u32 {
    unsafe {
        for i in 0..MAX_HANDLES {
            if HANDLES[i].is_none() {
                HANDLES[i] = Some(h);
                return (i + 1) as u32;
            }
        }
    }
    0
}

fn get_reader(handle: u32) -> Option<&'static ZipReader> {
    let idx = handle as usize;
    if idx == 0 || idx > MAX_HANDLES {
        return None;
    }
    unsafe {
        match &HANDLES[idx - 1] {
            Some(ZipHandle::Reader(r)) => Some(r),
            _ => None,
        }
    }
}

fn get_writer(handle: u32) -> Option<&'static mut ZipWriter> {
    let idx = handle as usize;
    if idx == 0 || idx > MAX_HANDLES {
        return None;
    }
    unsafe {
        match &mut HANDLES[idx - 1] {
            Some(ZipHandle::Writer(w)) => Some(w),
            _ => None,
        }
    }
}

fn get_tar_reader(handle: u32) -> Option<&'static TarReader> {
    let idx = handle as usize;
    if idx == 0 || idx > MAX_HANDLES {
        return None;
    }
    unsafe {
        match &HANDLES[idx - 1] {
            Some(ZipHandle::TarReader(r)) => Some(r),
            _ => None,
        }
    }
}

fn get_tar_writer(handle: u32) -> Option<&'static mut TarWriter> {
    let idx = handle as usize;
    if idx == 0 || idx > MAX_HANDLES {
        return None;
    }
    unsafe {
        match &mut HANDLES[idx - 1] {
            Some(ZipHandle::TarWriter(w)) => Some(w),
            _ => None,
        }
    }
}

fn free_handle(handle: u32) {
    let idx = handle as usize;
    if idx > 0 && idx <= MAX_HANDLES {
        unsafe {
            HANDLES[idx - 1] = None;
        }
    }
}

// ── C ABI Exports ───────────────────────────────────────────────────────────

/// Open a ZIP archive for reading.
/// Returns handle (>0) on success, 0 on error.
#[no_mangle]
pub extern "C" fn libzip_open(path_ptr: *const u8, path_len: u32) -> u32 {
    let path = unsafe {
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(path_ptr, path_len as usize))
    };

    let fd = syscall::open(path, 0);
    if fd == u32::MAX {
        return 0;
    }

    let size = syscall::file_size(fd) as usize;
    let mut data = alloc::vec![0u8; size];
    let mut read = 0usize;
    while read < size {
        let chunk = &mut data[read..];
        let n = syscall::read(fd, chunk);
        if n == 0 || n == u32::MAX {
            break;
        }
        read += n as usize;
    }
    syscall::close(fd);

    if read < size {
        data.truncate(read);
    }

    match ZipReader::parse(data) {
        Some(reader) => alloc_handle(ZipHandle::Reader(reader)),
        None => 0,
    }
}

/// Create a new ZIP archive for writing.
/// Returns handle (>0) on success, 0 on error.
#[no_mangle]
pub extern "C" fn libzip_create() -> u32 {
    alloc_handle(ZipHandle::Writer(ZipWriter::new()))
}

/// Close a ZIP handle (reader or writer).
#[no_mangle]
pub extern "C" fn libzip_close(handle: u32) {
    free_handle(handle);
}

/// Get the number of entries in a ZIP archive (reader only).
#[no_mangle]
pub extern "C" fn libzip_entry_count(handle: u32) -> u32 {
    match get_reader(handle) {
        Some(r) => r.entry_count() as u32,
        None => 0,
    }
}

/// Get the name of an entry. Writes to `buf`, returns bytes written.
#[no_mangle]
pub extern "C" fn libzip_entry_name(handle: u32, index: u32, buf: *mut u8, buf_len: u32) -> u32 {
    let reader = match get_reader(handle) {
        Some(r) => r,
        None => return 0,
    };
    let entry = match reader.entries.get(index as usize) {
        Some(e) => e,
        None => return 0,
    };
    let name = entry.name.as_bytes();
    let copy_len = name.len().min(buf_len as usize);
    unsafe {
        core::ptr::copy_nonoverlapping(name.as_ptr(), buf, copy_len);
    }
    copy_len as u32
}

/// Get uncompressed size of an entry.
#[no_mangle]
pub extern "C" fn libzip_entry_size(handle: u32, index: u32) -> u32 {
    match get_reader(handle) {
        Some(r) => r
            .entries
            .get(index as usize)
            .map(|e| e.uncompressed_size)
            .unwrap_or(0),
        None => 0,
    }
}

/// Get compressed size of an entry.
#[no_mangle]
pub extern "C" fn libzip_entry_compressed_size(handle: u32, index: u32) -> u32 {
    match get_reader(handle) {
        Some(r) => r
            .entries
            .get(index as usize)
            .map(|e| e.compressed_size)
            .unwrap_or(0),
        None => 0,
    }
}

/// Get compression method of an entry (0=stored, 8=deflate).
#[no_mangle]
pub extern "C" fn libzip_entry_method(handle: u32, index: u32) -> u32 {
    match get_reader(handle) {
        Some(r) => r
            .entries
            .get(index as usize)
            .map(|e| e.method as u32)
            .unwrap_or(u32::MAX),
        None => u32::MAX,
    }
}

/// Check if entry is a directory (name ends with '/').
#[no_mangle]
pub extern "C" fn libzip_entry_is_dir(handle: u32, index: u32) -> u32 {
    match get_reader(handle) {
        Some(r) => match r.entries.get(index as usize) {
            Some(e) => {
                if e.name.ends_with('/') {
                    1
                } else {
                    0
                }
            }
            None => 0,
        },
        None => 0,
    }
}

/// Extract an entry to a buffer. Returns bytes written, or u32::MAX on error.
#[no_mangle]
pub extern "C" fn libzip_extract(handle: u32, index: u32, buf: *mut u8, buf_len: u32) -> u32 {
    let reader = match get_reader(handle) {
        Some(r) => r,
        None => return u32::MAX,
    };

    let data = match reader.extract(index as usize) {
        Some(d) => d,
        None => return u32::MAX,
    };

    let copy_len = data.len().min(buf_len as usize);
    unsafe {
        core::ptr::copy_nonoverlapping(data.as_ptr(), buf, copy_len);
    }
    copy_len as u32
}

/// Extract an entry directly to a file. Returns 0 on success, u32::MAX on error.
#[no_mangle]
pub extern "C" fn libzip_extract_to_file(
    handle: u32,
    index: u32,
    path_ptr: *const u8,
    path_len: u32,
) -> u32 {
    let reader = match get_reader(handle) {
        Some(r) => r,
        None => return u32::MAX,
    };

    let data = match reader.extract(index as usize) {
        Some(d) => d,
        None => return u32::MAX,
    };

    let path = unsafe {
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(path_ptr, path_len as usize))
    };

    let fd = syscall::open(
        path,
        syscall::O_WRITE | syscall::O_CREATE | syscall::O_TRUNC,
    );
    if fd == u32::MAX {
        return u32::MAX;
    }

    let mut written = 0usize;
    while written < data.len() {
        let n = syscall::write(fd, &data[written..]);
        if n == u32::MAX {
            break;
        }
        written += n as usize;
    }
    syscall::close(fd);

    if written == data.len() {
        0
    } else {
        u32::MAX
    }
}

/// Add a file to a ZIP writer. `compress`: 0=stored, 1=deflate.
/// Returns 0 on success, u32::MAX on error.
#[no_mangle]
pub extern "C" fn libzip_add_file(
    handle: u32,
    name_ptr: *const u8,
    name_len: u32,
    data_ptr: *const u8,
    data_len: u32,
    compress: u32,
) -> u32 {
    let writer = match get_writer(handle) {
        Some(w) => w,
        None => return u32::MAX,
    };

    let name = unsafe {
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(name_ptr, name_len as usize))
    };
    let data = unsafe { core::slice::from_raw_parts(data_ptr, data_len as usize) };

    writer.add(name, data, compress != 0);
    0
}

/// Add a directory entry to a ZIP writer.
/// Returns 0 on success, u32::MAX on error.
#[no_mangle]
pub extern "C" fn libzip_add_dir(handle: u32, name_ptr: *const u8, name_len: u32) -> u32 {
    let writer = match get_writer(handle) {
        Some(w) => w,
        None => return u32::MAX,
    };

    let name = unsafe {
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(name_ptr, name_len as usize))
    };

    writer.add_directory(name);
    0
}

/// Finalize the ZIP writer and write to a file.
/// The handle is consumed (freed) by this call.
/// Returns 0 on success, u32::MAX on error.
#[no_mangle]
pub extern "C" fn libzip_write_to_file(handle: u32, path_ptr: *const u8, path_len: u32) -> u32 {
    let idx = handle as usize;
    if idx == 0 || idx > MAX_HANDLES {
        return u32::MAX;
    }

    // Take ownership of the writer
    let writer = unsafe {
        match HANDLES[idx - 1].take() {
            Some(ZipHandle::Writer(w)) => w,
            other => {
                HANDLES[idx - 1] = other;
                return u32::MAX;
            }
        }
    };

    let data = writer.finish();

    let path = unsafe {
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(path_ptr, path_len as usize))
    };

    let fd = syscall::open(
        path,
        syscall::O_WRITE | syscall::O_CREATE | syscall::O_TRUNC,
    );
    if fd == u32::MAX {
        return u32::MAX;
    }

    let mut written = 0usize;
    while written < data.len() {
        let n = syscall::write(fd, &data[written..]);
        if n == u32::MAX {
            break;
        }
        written += n as usize;
    }
    syscall::close(fd);

    if written == data.len() {
        0
    } else {
        u32::MAX
    }
}

// ── Helper: file I/O ────────────────────────────────────────────────────────

// SYS_READ and SYS_WRITE reject a single request larger than 256 MiB.
// Keep archive I/O bounded even for very large members, and account for
// partial operations without looping forever when a device stops progressing.
fn transfer_all(len: usize, mut transfer: impl FnMut(core::ops::Range<usize>) -> u32) -> bool {
    const CHUNK: usize = 1024 * 1024;
    let mut at = 0;
    while at < len {
        let size = CHUNK.min(len - at);
        let done = transfer(at..at + size) as usize;
        if done == 0 || done > size {
            return false;
        }
        at += done;
    }
    true
}

fn read_file_to_vec(path: &str) -> Option<Vec<u8>> {
    let fd = syscall::open(path, 0);
    if fd == u32::MAX {
        return None;
    }
    let size = syscall::file_size(fd);
    if size == u32::MAX {
        syscall::close(fd);
        return None;
    }
    let mut data = alloc::vec![0u8; size as usize];
    let ok = transfer_all(data.len(), |range| syscall::read(fd, &mut data[range]));
    syscall::close(fd);
    ok.then_some(data)
}

fn write_vec_to_file(path: &str, data: &[u8]) -> bool {
    let fd = syscall::open(
        path,
        syscall::O_WRITE | syscall::O_CREATE | syscall::O_TRUNC,
    );
    if fd == u32::MAX {
        return false;
    }
    let ok = transfer_all(data.len(), |range| syscall::write(fd, &data[range]));
    syscall::close(fd);
    ok
}

#[cfg(test)]
mod transfer_tests {
    use super::transfer_all;

    #[test]
    fn large_members_and_short_writes_are_transferred_without_gaps() {
        let len = 300 * 1024 * 1024 + 29;
        let mut next = 0;
        assert!(transfer_all(len, |range| {
            assert_eq!(next, range.start);
            assert!(range.len() <= 1024 * 1024);
            let n = range.len().min(63001);
            next += n;
            n as u32
        }));
        assert_eq!(next, len);
    }

    #[test]
    fn no_progress_or_invalid_lengths_fail_immediately() {
        assert!(transfer_all(0, |_| unreachable!()));
        for invalid in [0, 4, u32::MAX] {
            let mut attempts = 0;
            assert!(!transfer_all(3, |_| {
                attempts += 1;
                invalid
            }));
            assert_eq!(attempts, 1);
        }
    }
}

fn copy_to_out(data: Vec<u8>, out_buf: *mut u8, out_buf_len: u32) -> u32 {
    let required = data.len();
    let copy_len = required.min(out_buf_len as usize);
    if copy_len > 0 {
        unsafe {
            core::ptr::copy_nonoverlapping(data.as_ptr(), out_buf, copy_len);
        }
    }
    required as u32
}

fn copy_optional_to_out(data: Option<Vec<u8>>, out_buf: *mut u8, out_buf_len: u32) -> u32 {
    match data {
        Some(data) => copy_to_out(data, out_buf, out_buf_len),
        None => u32::MAX,
    }
}

// Unlike the size-query ABI, these reject oversized streams during decoding.
#[no_mangle]
pub extern "C" fn libzip_xz_decompress_bounded(
    data: *const u8, len: u32, out: *mut u8, limit: u32,
) -> u32 {
    let input = unsafe { core::slice::from_raw_parts(data, len as usize) };
    copy_optional_to_out(xz::xz_decompress_with_limit(input, limit as usize), out, limit)
}

#[no_mangle]
pub extern "C" fn libzip_zlib_decompress_bounded(
    data: *const u8, len: u32, out: *mut u8, limit: u32,
) -> u32 {
    let input = unsafe { core::slice::from_raw_parts(data, len as usize) };
    copy_optional_to_out(zlib::zlib_decompress_with_limit(input, limit as usize), out, limit)
}

// ── Gzip C ABI Exports ─────────────────────────────────────────────────────

#[no_mangle]
pub extern "C" fn libzip_gzip_compress(
    data_ptr: *const u8,
    data_len: u32,
    out_buf: *mut u8,
    out_buf_len: u32,
) -> u32 {
    let data = unsafe { core::slice::from_raw_parts(data_ptr, data_len as usize) };
    copy_to_out(gzip::gzip_compress(data), out_buf, out_buf_len)
}

#[no_mangle]
pub extern "C" fn libzip_gzip_decompress(
    data_ptr: *const u8,
    data_len: u32,
    out_buf: *mut u8,
    out_buf_len: u32,
) -> u32 {
    let data = unsafe { core::slice::from_raw_parts(data_ptr, data_len as usize) };
    copy_optional_to_out(
        gzip::gzip_decompress_with_limit(data, MAX_GZIP_DECOMPRESSED_BYTES).ok(),
        out_buf,
        out_buf_len,
    )
}

#[no_mangle]
pub extern "C" fn libzip_zlib_compress(
    data_ptr: *const u8,
    data_len: u32,
    out_buf: *mut u8,
    out_buf_len: u32,
) -> u32 {
    let data = unsafe { core::slice::from_raw_parts(data_ptr, data_len as usize) };
    copy_to_out(zlib::zlib_compress(data), out_buf, out_buf_len)
}

#[no_mangle]
pub extern "C" fn libzip_zlib_decompress(
    data_ptr: *const u8,
    data_len: u32,
    out_buf: *mut u8,
    out_buf_len: u32,
) -> u32 {
    let data = unsafe { core::slice::from_raw_parts(data_ptr, data_len as usize) };
    copy_optional_to_out(zlib::zlib_decompress(data), out_buf, out_buf_len)
}

#[no_mangle]
pub extern "C" fn libzip_deflate_raw(
    data_ptr: *const u8,
    data_len: u32,
    out_buf: *mut u8,
    out_buf_len: u32,
) -> u32 {
    let data = unsafe { core::slice::from_raw_parts(data_ptr, data_len as usize) };
    copy_to_out(deflate::deflate(data), out_buf, out_buf_len)
}

#[no_mangle]
pub extern "C" fn libzip_inflate_raw(
    data_ptr: *const u8,
    data_len: u32,
    out_buf: *mut u8,
    out_buf_len: u32,
) -> u32 {
    let data = unsafe { core::slice::from_raw_parts(data_ptr, data_len as usize) };
    copy_optional_to_out(inflate::inflate(data), out_buf, out_buf_len)
}

#[no_mangle]
pub extern "C" fn libzip_unzip(
    data_ptr: *const u8,
    data_len: u32,
    out_buf: *mut u8,
    out_buf_len: u32,
) -> u32 {
    let data = unsafe { core::slice::from_raw_parts(data_ptr, data_len as usize) };
    let result = if gzip::is_gzip(data) {
        gzip::gzip_decompress(data)
    } else {
        zlib::zlib_decompress(data).or_else(|| inflate::inflate(data))
    };
    copy_optional_to_out(result, out_buf, out_buf_len)
}

#[no_mangle]
pub extern "C" fn libzip_xz_decompress(
    data_ptr: *const u8,
    data_len: u32,
    out_buf: *mut u8,
    out_buf_len: u32,
) -> u32 {
    let data = unsafe { core::slice::from_raw_parts(data_ptr, data_len as usize) };
    copy_optional_to_out(xz::xz_decompress(data), out_buf, out_buf_len)
}

/// Decompress an XZ file. Returns 0 on success, u32::MAX on error.
#[no_mangle]
pub extern "C" fn libzip_xz_decompress_file(
    in_path_ptr: *const u8,
    in_path_len: u32,
    out_path_ptr: *const u8,
    out_path_len: u32,
) -> u32 {
    let in_path = unsafe {
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(
            in_path_ptr,
            in_path_len as usize,
        ))
    };
    let out_path = unsafe {
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(
            out_path_ptr,
            out_path_len as usize,
        ))
    };

    let data = match read_file_to_vec(in_path) {
        Some(d) => d,
        None => return u32::MAX,
    };
    let decompressed = match xz::xz_decompress(&data) {
        Some(d) => d,
        None => return u32::MAX,
    };
    if write_vec_to_file(out_path, &decompressed) {
        0
    } else {
        u32::MAX
    }
}

/// Compress a file with gzip. Returns 0 on success, u32::MAX on error.
#[no_mangle]
pub extern "C" fn libzip_gzip_compress_file(
    in_path_ptr: *const u8,
    in_path_len: u32,
    out_path_ptr: *const u8,
    out_path_len: u32,
) -> u32 {
    let in_path = unsafe {
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(
            in_path_ptr,
            in_path_len as usize,
        ))
    };
    let out_path = unsafe {
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(
            out_path_ptr,
            out_path_len as usize,
        ))
    };

    let data = match read_file_to_vec(in_path) {
        Some(d) => d,
        None => return u32::MAX,
    };

    let compressed = gzip::gzip_compress(&data);
    if write_vec_to_file(out_path, &compressed) {
        0
    } else {
        u32::MAX
    }
}

/// Decompress a gzip file. Returns 0 on success, u32::MAX on error.
#[no_mangle]
pub extern "C" fn libzip_gzip_decompress_file(
    in_path_ptr: *const u8,
    in_path_len: u32,
    out_path_ptr: *const u8,
    out_path_len: u32,
) -> u32 {
    let in_path = unsafe {
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(
            in_path_ptr,
            in_path_len as usize,
        ))
    };
    let out_path = unsafe {
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(
            out_path_ptr,
            out_path_len as usize,
        ))
    };

    let data = match read_file_to_vec(in_path) {
        Some(d) => d,
        None => return gzip::GZIP_ERR_READ_FILE,
    };

    let decompressed = match gzip::gzip_decompress_with_limit(&data, MAX_GZIP_DECOMPRESSED_BYTES) {
        Ok(d) => d,
        Err(status) => return status,
    };

    if write_vec_to_file(out_path, &decompressed) {
        gzip::GZIP_STATUS_OK
    } else {
        gzip::GZIP_ERR_WRITE_FILE
    }
}

// ── Tar C ABI Exports ──────────────────────────────────────────────────────

/// Open a tar (or tar.gz) archive for reading.
#[no_mangle]
pub extern "C" fn libzip_tar_open(path_ptr: *const u8, path_len: u32) -> u32 {
    let path = unsafe {
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(path_ptr, path_len as usize))
    };

    let data = match read_file_to_vec(path) {
        Some(d) => d,
        None => return 0,
    };

    match TarReader::parse(data) {
        Some(reader) => alloc_handle(ZipHandle::TarReader(reader)),
        None => 0,
    }
}

/// Open a tar (or tar.gz) archive from an in-memory byte buffer.
#[no_mangle]
pub extern "C" fn libzip_tar_open_bytes(data_ptr: *const u8, data_len: u32) -> u32 {
    if data_ptr.is_null() {
        return 0;
    }
    let data = unsafe { core::slice::from_raw_parts(data_ptr, data_len as usize) }.to_vec();
    match TarReader::parse(data) {
        Some(reader) => alloc_handle(ZipHandle::TarReader(reader)),
        None => 0,
    }
}

/// Create a new tar archive for writing.
#[no_mangle]
pub extern "C" fn libzip_tar_create() -> u32 {
    alloc_handle(ZipHandle::TarWriter(TarWriter::new()))
}

/// Close a tar handle.
#[no_mangle]
pub extern "C" fn libzip_tar_close(handle: u32) {
    free_handle(handle);
}

/// Get the number of entries in a tar archive.
#[no_mangle]
pub extern "C" fn libzip_tar_entry_count(handle: u32) -> u32 {
    match get_tar_reader(handle) {
        Some(r) => r.entry_count() as u32,
        None => 0,
    }
}

/// Get the name of a tar entry.
#[no_mangle]
pub extern "C" fn libzip_tar_entry_name(
    handle: u32,
    index: u32,
    buf: *mut u8,
    buf_len: u32,
) -> u32 {
    let reader = match get_tar_reader(handle) {
        Some(r) => r,
        None => return 0,
    };
    let entry = match reader.entries.get(index as usize) {
        Some(e) => e,
        None => return 0,
    };
    let name = entry.name.as_bytes();
    let copy_len = name.len().min(buf_len as usize);
    unsafe {
        core::ptr::copy_nonoverlapping(name.as_ptr(), buf, copy_len);
    }
    copy_len as u32
}

/// Get size of a tar entry.
#[no_mangle]
pub extern "C" fn libzip_tar_entry_size(handle: u32, index: u32) -> u32 {
    match get_tar_reader(handle) {
        Some(r) => r
            .entries
            .get(index as usize)
            .map(|e| e.size as u32)
            .unwrap_or(0),
        None => 0,
    }
}

/// Check if tar entry is a directory.
#[no_mangle]
pub extern "C" fn libzip_tar_entry_is_dir(handle: u32, index: u32) -> u32 {
    match get_tar_reader(handle) {
        Some(r) => match r.entries.get(index as usize) {
            Some(e) => {
                if e.is_dir {
                    1
                } else {
                    0
                }
            }
            None => 0,
        },
        None => 0,
    }
}

/// Get tar entry typeflag.
#[no_mangle]
pub extern "C" fn libzip_tar_entry_typeflag(handle: u32, index: u32) -> u32 {
    match get_tar_reader(handle) {
        Some(r) => r
            .entries
            .get(index as usize)
            .map(|e| e.typeflag as u32)
            .unwrap_or(0),
        None => 0,
    }
}

/// Get tar entry POSIX mode bits.
#[no_mangle]
pub extern "C" fn libzip_tar_entry_mode(handle: u32, index: u32) -> u32 {
    match get_tar_reader(handle) {
        Some(r) => r.entries.get(index as usize).map(|e| e.mode).unwrap_or(0),
        None => 0,
    }
}

/// Get tar entry uid.
#[no_mangle]
pub extern "C" fn libzip_tar_entry_uid(handle: u32, index: u32) -> u32 {
    match get_tar_reader(handle) {
        Some(r) => r.entries.get(index as usize).map(|e| e.uid).unwrap_or(0),
        None => 0,
    }
}

/// Get tar entry gid.
#[no_mangle]
pub extern "C" fn libzip_tar_entry_gid(handle: u32, index: u32) -> u32 {
    match get_tar_reader(handle) {
        Some(r) => r.entries.get(index as usize).map(|e| e.gid).unwrap_or(0),
        None => 0,
    }
}

/// Get tar link target for symlink/hardlink entries.
#[no_mangle]
pub extern "C" fn libzip_tar_entry_link_name(
    handle: u32,
    index: u32,
    buf: *mut u8,
    buf_len: u32,
) -> u32 {
    let reader = match get_tar_reader(handle) {
        Some(r) => r,
        None => return 0,
    };
    let entry = match reader.entries.get(index as usize) {
        Some(e) => e,
        None => return 0,
    };
    let link = entry.link_name.as_bytes();
    let copy_len = link.len().min(buf_len as usize);
    unsafe {
        core::ptr::copy_nonoverlapping(link.as_ptr(), buf, copy_len);
    }
    copy_len as u32
}

/// Extract a tar entry to a buffer.
#[no_mangle]
pub extern "C" fn libzip_tar_extract(handle: u32, index: u32, buf: *mut u8, buf_len: u32) -> u32 {
    let reader = match get_tar_reader(handle) {
        Some(r) => r,
        None => return u32::MAX,
    };
    let data = match reader.extract(index as usize) {
        Some(d) => d,
        None => return u32::MAX,
    };
    let copy_len = data.len().min(buf_len as usize);
    unsafe {
        core::ptr::copy_nonoverlapping(data.as_ptr(), buf, copy_len);
    }
    copy_len as u32
}

/// Extract a tar entry directly to a file.
#[no_mangle]
pub extern "C" fn libzip_tar_extract_to_file(
    handle: u32,
    index: u32,
    path_ptr: *const u8,
    path_len: u32,
) -> u32 {
    let reader = match get_tar_reader(handle) {
        Some(r) => r,
        None => return u32::MAX,
    };
    let data = match reader.entry_data(index as usize) {
        Some(d) => d,
        None => return u32::MAX,
    };
    let path = unsafe {
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(path_ptr, path_len as usize))
    };
    if write_vec_to_file(path, &data) {
        0
    } else {
        u32::MAX
    }
}

/// Add a file to a tar writer.
#[no_mangle]
pub extern "C" fn libzip_tar_add_file(
    handle: u32,
    name_ptr: *const u8,
    name_len: u32,
    data_ptr: *const u8,
    data_len: u32,
) -> u32 {
    let writer = match get_tar_writer(handle) {
        Some(w) => w,
        None => return u32::MAX,
    };
    let name = unsafe {
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(name_ptr, name_len as usize))
    };
    let data = unsafe { core::slice::from_raw_parts(data_ptr, data_len as usize) };
    writer.add_file(name, data);
    0
}

/// Add a directory entry to a tar writer.
#[no_mangle]
pub extern "C" fn libzip_tar_add_dir(handle: u32, name_ptr: *const u8, name_len: u32) -> u32 {
    let writer = match get_tar_writer(handle) {
        Some(w) => w,
        None => return u32::MAX,
    };
    let name = unsafe {
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(name_ptr, name_len as usize))
    };
    writer.add_directory(name);
    0
}

/// Finalize tar writer and write to file. compress!=0 → .tar.gz.
/// Handle is consumed by this call.
#[no_mangle]
pub extern "C" fn libzip_tar_write_to_file(
    handle: u32,
    path_ptr: *const u8,
    path_len: u32,
    compress: u32,
) -> u32 {
    let idx = handle as usize;
    if idx == 0 || idx > MAX_HANDLES {
        return u32::MAX;
    }

    let writer = unsafe {
        match HANDLES[idx - 1].take() {
            Some(ZipHandle::TarWriter(w)) => w,
            other => {
                HANDLES[idx - 1] = other;
                return u32::MAX;
            }
        }
    };

    let tar_data = writer.finish();
    let output = if compress != 0 {
        gzip::gzip_compress(&tar_data)
    } else {
        tar_data
    };

    let path = unsafe {
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(path_ptr, path_len as usize))
    };

    if write_vec_to_file(path, &output) {
        0
    } else {
        u32::MAX
    }
}
