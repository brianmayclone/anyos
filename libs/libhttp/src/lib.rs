//! libhttp — HTTP/HTTPS client library for anyOS.
//!
//! Provides HTTP/1.1 GET, POST, and file download over HTTP and HTTPS (libtls).
//! Built as a `.so` shared library loaded via `dl_open`/`dl_sym`.
//!
//! # Features
//! - HTTP and HTTPS (TLS via libtls, pure Rust, TLS 1.3 + 1.2)
//! - Automatic redirect following (301, 302, 303, 307, 308)
//! - Chunked transfer-encoding support
//! - gzip/deflate content-encoding decompression
//! - Direct file download for memory efficiency
//!
//! # Export Convention
//! All public functions are `extern "C"` with `#[no_mangle]` for use via `dl_sym()`.

#![cfg_attr(not(test), no_std, no_main)]

extern crate alloc;

pub mod deflate {
    extern crate alloc;

    use alloc::vec::Vec;

    const MAX_DECOMPRESSED_BODY_BYTES: usize = 64 * 1024 * 1024;

    pub fn decompress_gzip(data: &[u8]) -> Option<Vec<u8>> {
        libzip::gzip::gzip_decompress_with_limit(data, MAX_DECOMPRESSED_BODY_BYTES).ok()
    }

    pub use libzip::inflate::inflate as decompress_deflate;
    pub use libzip::zlib::zlib_decompress as decompress_zlib;
}
pub mod http;
mod redirect;
#[cfg(not(test))]
pub mod syscall;
#[cfg(test)]
#[path = "host_tests.rs"]
pub mod syscall;
pub mod tls;
pub mod url;

// ── Allocator ───────────────────────────────────────────────────────────────

#[cfg(not(test))]
libheap::dll_allocator!(
    crate::syscall::sbrk,
    crate::syscall::mmap,
    crate::syscall::munmap
);

// ── Panic handler ───────────────────────────────────────────────────────────

#[cfg(not(test))]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    syscall::exit(1);
}

// ── C ABI Exports ───────────────────────────────────────────────────────────

/// Initialize the library. Must be called once before other functions.
/// Returns 1 on success, 0 on failure.
#[no_mangle]
pub extern "C" fn libhttp_init() -> u32 {
    // No runtime initialization needed currently.
    // TLS state is lazily initialized on first HTTPS request.
    1
}

// Fixed-buffer calls are all-or-nothing. A partially copied response can
// look like a valid image or document to a caller checking only the count.
fn copy_response(response: Option<alloc::vec::Vec<u8>>, out: *mut u8, capacity: u32) -> u32 {
    let Some(bytes) = response else {
        return u32::MAX;
    };
    if bytes.len() > capacity as usize {
        http::set_error(http::ERR_BUFFER_TOO_SMALL);
        return u32::MAX;
    }
    if !bytes.is_empty() {
        unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), out, bytes.len()) };
    }
    bytes.len() as u32
}

/// Perform HTTP(S) GET request. Response body written to `out_buf`.
///
/// Returns: bytes written to `out_buf` on success,
///          `u32::MAX` on error (check `libhttp_last_error()` for code).
///
/// Follows redirects automatically (up to 10 hops).
#[no_mangle]
pub extern "C" fn libhttp_get(
    url_ptr: *const u8,
    url_len: u32,
    out_buf: *mut u8,
    out_buf_len: u32,
) -> u32 {
    let url_str = unsafe {
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(url_ptr, url_len as usize))
    };

    copy_response(http::get(url_str), out_buf, out_buf_len)
}

/// Download a URL directly to a file path.
///
/// Returns: 0 on success, `u32::MAX` on error.
#[no_mangle]
pub extern "C" fn libhttp_download(
    url_ptr: *const u8,
    url_len: u32,
    path_ptr: *const u8,
    path_len: u32,
) -> u32 {
    let url_str = unsafe {
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(url_ptr, url_len as usize))
    };
    let path = unsafe {
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(path_ptr, path_len as usize))
    };

    if http::download(url_str, path) {
        0
    } else {
        u32::MAX
    }
}

/// Perform HTTP(S) GET and discard the body while reporting progress.
///
/// Returns: received byte count on success, `u32::MAX` on error.
#[no_mangle]
pub extern "C" fn libhttp_drain_progress(
    url_ptr: *const u8,
    url_len: u32,
    callback: Option<extern "C" fn(u32, u32, u64)>,
    userdata: u64,
) -> u32 {
    let url_str = unsafe {
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(url_ptr, url_len as usize))
    };

    match http::drain_progress(url_str, callback, userdata) {
        Some(received) => received,
        None => u32::MAX,
    }
}

/// Perform HTTP(S) POST request with body.
///
/// Returns: bytes written to `out_buf`, or `u32::MAX` on error.
#[no_mangle]
pub extern "C" fn libhttp_post(
    url_ptr: *const u8,
    url_len: u32,
    body_ptr: *const u8,
    body_len: u32,
    content_type_ptr: *const u8,
    content_type_len: u32,
    out_buf: *mut u8,
    out_buf_len: u32,
) -> u32 {
    let url_str = unsafe {
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(url_ptr, url_len as usize))
    };
    let body = unsafe { core::slice::from_raw_parts(body_ptr, body_len as usize) };
    let content_type = unsafe {
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(
            content_type_ptr,
            content_type_len as usize,
        ))
    };

    copy_response(
        http::post(url_str, body, content_type),
        out_buf,
        out_buf_len,
    )
}

/// Perform HTTP(S) POST request with custom headers.
///
/// `extra_headers` must be pre-formatted: `"Authorization: Bearer KEY\r\nX-Custom: val\r\n"`
///
/// Returns: bytes written to `out_buf`, or `u32::MAX` on error.
#[no_mangle]
pub extern "C" fn libhttp_post_with_headers(
    url_ptr: *const u8,
    url_len: u32,
    body_ptr: *const u8,
    body_len: u32,
    content_type_ptr: *const u8,
    content_type_len: u32,
    headers_ptr: *const u8,
    headers_len: u32,
    out_buf: *mut u8,
    out_buf_len: u32,
) -> u32 {
    let url_str = unsafe {
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(url_ptr, url_len as usize))
    };
    let body = unsafe { core::slice::from_raw_parts(body_ptr, body_len as usize) };
    let content_type = unsafe {
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(
            content_type_ptr,
            content_type_len as usize,
        ))
    };
    let extra_headers = unsafe {
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(
            headers_ptr,
            headers_len as usize,
        ))
    };

    copy_response(
        http::post_with_headers(url_str, body, content_type, extra_headers),
        out_buf,
        out_buf_len,
    )
}

/// Perform HTTP(S) request with custom method and headers.
///
/// `extra_headers` must be pre-formatted: `"Authorization: Bearer KEY\r\nX-Custom: val\r\n"`
#[no_mangle]
pub extern "C" fn libhttp_request_with_headers(
    url_ptr: *const u8,
    url_len: u32,
    method_ptr: *const u8,
    method_len: u32,
    body_ptr: *const u8,
    body_len: u32,
    content_type_ptr: *const u8,
    content_type_len: u32,
    headers_ptr: *const u8,
    headers_len: u32,
    out_buf: *mut u8,
    out_buf_len: u32,
) -> u32 {
    let url_str = unsafe {
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(url_ptr, url_len as usize))
    };
    let method = unsafe {
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(method_ptr, method_len as usize))
    };
    let body = unsafe { core::slice::from_raw_parts(body_ptr, body_len as usize) };
    let content_type = unsafe {
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(
            content_type_ptr,
            content_type_len as usize,
        ))
    };
    let extra_headers = unsafe {
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(
            headers_ptr,
            headers_len as usize,
        ))
    };

    copy_response(
        http::request_with_headers(url_str, method, body, content_type, extra_headers),
        out_buf,
        out_buf_len,
    )
}

/// Stream a decoded body into caller-owned storage. The callback receives
/// (bytes, count, total or zero if unknown, userdata) and returns nonzero
/// to continue. Only a successful return count commits the result. Discard
/// all preceding chunks if the call returns u32::MAX.
///
/// # Safety
/// All input pointers identify valid slices for the duration of the request.
/// Text fields are UTF-8. A null method selects the ordinary GET defaults.
/// The callback must consume each borrowed chunk before it returns.
#[no_mangle]
pub unsafe extern "C" fn libhttp_request_stream(
    url_ptr: *const u8,
    url_len: u32,
    method_ptr: *const u8,
    method_len: u32,
    body_ptr: *const u8,
    body_len: u32,
    content_type_ptr: *const u8,
    content_type_len: u32,
    headers_ptr: *const u8,
    headers_len: u32,
    write: unsafe extern "C" fn(*const u8, u32, u32, *mut u8) -> u32,
    userdata: *mut u8,
) -> u32 {
    let text =
        |p, n: u32| core::str::from_utf8_unchecked(core::slice::from_raw_parts(p, n as usize));
    http::request_stream(
        text(url_ptr, url_len),
        (!method_ptr.is_null()).then(|| text(method_ptr, method_len)),
        core::slice::from_raw_parts(body_ptr, body_len as usize),
        text(content_type_ptr, content_type_len),
        text(headers_ptr, headers_len),
        |data, total| write(data.as_ptr(), data.len() as u32, total, userdata) != 0,
    )
    .unwrap_or(u32::MAX)
}

/// Download a URL directly to a file path with progress reporting.
///
/// The `callback` is called after each received chunk with
/// `(received_bytes, total_bytes, userdata)`. `total_bytes` is 0 if
/// the server did not provide a Content-Length header.
///
/// Returns: 0 on success, `u32::MAX` on error.
#[no_mangle]
pub extern "C" fn libhttp_download_progress(
    url_ptr: *const u8,
    url_len: u32,
    path_ptr: *const u8,
    path_len: u32,
    callback: Option<extern "C" fn(u32, u32, u64)>,
    userdata: u64,
) -> u32 {
    let url_str = unsafe {
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(url_ptr, url_len as usize))
    };
    let path = unsafe {
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(path_ptr, path_len as usize))
    };

    if http::download_to_file(url_str, path, callback, userdata) {
        0
    } else {
        u32::MAX
    }
}

/// Download a URL directly to a file path with progress reporting and resume.
///
/// `resume_from` requests `Range: bytes=<resume_from>-`. If the server
/// answers with 200 instead of 206, the target file is replaced.
///
/// Returns: 0 on success, `u32::MAX` on error.
#[no_mangle]
pub extern "C" fn libhttp_download_progress_resume(
    url_ptr: *const u8,
    url_len: u32,
    path_ptr: *const u8,
    path_len: u32,
    callback: Option<extern "C" fn(u32, u32, u64)>,
    userdata: u64,
    resume_from: u32,
) -> u32 {
    let url_str = unsafe {
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(url_ptr, url_len as usize))
    };
    let path = unsafe {
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(path_ptr, path_len as usize))
    };

    if http::download_to_file_resume(url_str, path, callback, userdata, resume_from) {
        0
    } else {
        u32::MAX
    }
}

/// Returns the HTTP status code of the last request (e.g. 200, 404).
#[no_mangle]
pub extern "C" fn libhttp_last_status() -> u32 {
    http::last_status()
}

/// Copy headers of the last HTTP response into `out_buf`.
///
/// Returns the full header byte length. If the buffer is smaller, the prefix is copied.
#[no_mangle]
pub extern "C" fn libhttp_last_headers(out_buf: *mut u8, out_buf_len: u32) -> u32 {
    let headers = http::last_headers();
    let copy_len = headers.len().min(out_buf_len as usize);
    if copy_len > 0 {
        unsafe {
            core::ptr::copy_nonoverlapping(headers.as_ptr(), out_buf, copy_len);
        }
    }
    headers.len() as u32
}

/// Returns the last error code (0 = no error).
///
/// Error codes:
/// - 0: No error
/// - 1: Invalid URL
/// - 2: DNS resolution failure
/// - 3: TCP connection failure
/// - 4: Send failure
/// - 5: No response / timeout
/// - 6: Too many redirects
/// - 7: TLS handshake failed
/// - 8: Output buffer too small
/// - 9: File write error
#[no_mangle]
pub extern "C" fn libhttp_last_error() -> u32 {
    http::last_error()
}
