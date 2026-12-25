//! HTTP/1.1 client core for libhttp.
//!
//! Supports GET and POST requests with automatic redirect following,
//! Content-Length and chunked transfer-encoding body reading,
//! gzip/deflate content-encoding decompression, and HTTPS via libtls.

use alloc::string::String;
use alloc::vec::Vec;

use crate::deflate;
use crate::syscall;
use crate::tls;
use crate::url::{clone_url, find_header_value, parse_ip, parse_url, push_u32, resolve_url, Url};

// ── Error codes ─────────────────────────────────────────────────────────────

/// Error codes returned by HTTP operations.
pub const ERR_NONE: u32 = 0;
pub const ERR_INVALID_URL: u32 = 1;
pub const ERR_DNS_FAILURE: u32 = 2;
pub const ERR_CONNECT_FAILURE: u32 = 3;
pub const ERR_SEND_FAILURE: u32 = 4;
pub const ERR_NO_RESPONSE: u32 = 5;
pub const ERR_TOO_MANY_REDIRECTS: u32 = 6;
pub const ERR_TLS_HANDSHAKE_FAILED: u32 = 7;
pub const ERR_BUFFER_TOO_SMALL: u32 = 8;
pub const ERR_FILE_WRITE: u32 = 9;

// ── Constants ───────────────────────────────────────────────────────────────

const MAX_REDIRECTS: usize = 10;
const CONNECT_TIMEOUT_MS: u32 = 10_000;
const MAX_HEADER_SIZE: usize = 16384;
const RECV_BUF_SIZE: usize = 64 * 1024;
const FILE_WRITE_BUF_SIZE: usize = 64 * 1024;
const FILE_PROGRESS_STEP: u32 = FILE_WRITE_BUF_SIZE as u32;
const DRAIN_PROGRESS_STEP: u32 = 256 * 1024;
const FIRST_RESPONSE_RETRIES: u32 = 2;

struct Connection {
    sock: u32,
    tls_handle: Option<tls::TlsHandle>,
}

// The public ABI exposes the last result via separate calls. Preserve one
// result per calling thread, bounding retention when short-lived workers exit.
// The callback and all transport state stay on the requesting thread's stack.
#[derive(Default)]
struct LastResult {
    status: u32,
    error: u32,
    headers: String,
}

struct Results(core::cell::UnsafeCell<Vec<(u32, LastResult)>>);
// SAFETY: with_result guards all accesses. It never calls into the network
// stack or user callbacks while holding the lock.
unsafe impl Sync for Results {}

fn with_result<R>(f: impl FnOnce(&mut LastResult) -> R) -> R {
    use core::sync::atomic::{AtomicBool, Ordering};
    const RETAINED_THREADS: usize = 64;
    static RESULTS: Results = Results(core::cell::UnsafeCell::new(Vec::new()));
    static LOCK: AtomicBool = AtomicBool::new(false);
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            LOCK.store(false, Ordering::Release);
        }
    }

    let tid = syscall::get_tid();
    while LOCK
        .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        core::hint::spin_loop();
    }
    let _guard = Guard;
    let results = unsafe { &mut *RESULTS.0.get() };
    if let Some(i) = results.iter().position(|(id, _)| *id == tid) {
        results[i..].rotate_left(1);
    } else {
        if results.len() == RETAINED_THREADS {
            results.remove(0);
        }
        results.push((tid, LastResult::default()));
    }
    f(&mut results.last_mut().unwrap().1)
}

pub(crate) fn set_error(err: u32) {
    with_result(|r| r.error = err);
}

pub fn last_status() -> u32 {
    with_result(|r| r.status)
}

pub fn last_error() -> u32 {
    with_result(|r| r.error)
}

pub fn last_headers() -> String {
    with_result(|r| r.headers.clone())
}

type Callback = Option<extern "C" fn(u32, u32, u64)>;

struct Progress {
    callback: Callback,
    userdata: u64,
    reported: u32,
    step: u32,
}

impl Progress {
    fn report(&mut self, n: u32, total: u32, force: bool) {
        if !force && n.saturating_sub(self.reported) < self.step {
            return;
        }
        if let Some(callback) = self.callback {
            callback(n, total, self.userdata);
        }
        self.reported = n;
    }
}

/// Keep response metadata local until completion. This also allows the
/// progress callback to issue another HTTP request on the same thread.
fn perform<T>(
    url: &str,
    fetch: impl FnOnce(&Url) -> Result<Response, u32>,
    consume: impl FnOnce(&mut Response) -> Result<T, u32>,
) -> Option<T> {
    let mut last = LastResult::default();
    let result = parse_url(url)
        .ok_or(ERR_INVALID_URL)
        .and_then(|url| fetch(&url))
        .and_then(|mut response| {
            let result = consume(&mut response);
            last.status = response.status as u32;
            last.headers = response.headers;
            result
        });
    last.error = result.as_ref().err().copied().unwrap_or(ERR_NONE);
    with_result(|r| *r = last);
    result.ok()
}

pub fn get(url: &str) -> Option<Vec<u8>> {
    perform(url, |url| fetch_get(url, false, 0), Response::body)
}

pub fn download(url: &str, path: &str) -> bool {
    download_to_file(url, path, None, 0)
}

/// Download raw bytes with optional progress (received, total, userdata).
pub fn download_to_file(url: &str, path: &str, callback: Callback, userdata: u64) -> bool {
    download_to_file_resume(url, path, callback, userdata, 0)
}

/// Append only a matching 206 range. A server ignoring Range sends a
/// fresh 200 response, in which case we replace the file.
pub fn download_to_file_resume(
    url: &str,
    path: &str,
    callback: Callback,
    userdata: u64,
    resume_from: u32,
) -> bool {
    perform(
        url,
        |url| fetch_get(url, true, resume_from),
        |response| {
            if !(200..300).contains(&response.status) {
                return Ok(false);
            }
            let mut progress = Progress {
                callback,
                userdata,
                reported: 0,
                step: FILE_PROGRESS_STEP,
            };
            response.save(path, resume_from, &mut progress)?;
            Ok(true)
        },
    )
    .unwrap_or(false)
}

/// Consume a GET without retaining the body, e.g. for throughput tests.
pub fn drain_progress(url: &str, callback: Callback, userdata: u64) -> Option<u32> {
    perform(
        url,
        |url| fetch_get(url, true, 0),
        |response| {
            if !(200..300).contains(&response.status) {
                return Ok(None);
            }
            let mut progress = Progress {
                callback,
                userdata,
                reported: 0,
                step: DRAIN_PROGRESS_STEP,
            };
            let framing = response.framing()?;
            let total = framing.length().unwrap_or(0);
            let received = response.read_body(framing, |_, n| {
                progress.report(n, total, false);
                Ok(())
            })?;
            progress.report(received, total, true);
            Ok(Some(received))
        },
    )
    .flatten()
}

pub fn post(url: &str, body: &[u8], content_type: &str) -> Option<Vec<u8>> {
    post_with_headers(url, body, content_type, "")
}

pub fn post_with_headers(
    url: &str,
    body: &[u8],
    content_type: &str,
    extra_headers: &str,
) -> Option<Vec<u8>> {
    perform(
        url,
        |url| {
            fetch_request(url, "POST", body, |url| {
                build_post_request_with_headers(url, body, content_type, extra_headers)
            })
        },
        Response::body,
    )
}

pub fn request_with_headers(
    url: &str,
    method: &str,
    body: &[u8],
    content_type: &str,
    extra_headers: &str,
) -> Option<Vec<u8>> {
    request_with_consumer(
        url,
        method,
        body,
        content_type,
        extra_headers,
        Response::body,
    )
}

fn request_with_consumer<T: Default>(
    url: &str,
    method: &str,
    body: &[u8],
    content_type: &str,
    extra_headers: &str,
    consume: impl FnOnce(&mut Response) -> Result<T, u32>,
) -> Option<T> {
    let method = normalize_method(method);
    perform(
        url,
        |url| {
            fetch_request(url, &method, body, |url| {
                build_request_with_headers(url, &method, body, content_type, extra_headers)
            })
        },
        |response| {
            if method == "HEAD" {
                Ok(T::default())
            } else {
                consume(response)
            }
        },
    )
}

/// Send a decoded response to a synchronous sink. A missing method selects
/// the same GET defaults (including User-Agent) as the fixed-buffer API.
pub(crate) fn request_stream(
    url: &str,
    method: Option<&str>,
    body: &[u8],
    content_type: &str,
    extra_headers: &str,
    mut write: impl FnMut(&[u8], u32) -> bool,
) -> Option<u32> {
    let consume = |response: &mut Response| {
        // The decoders need a complete compressed stream. Never use the
        // compressed Content-Length as a hint for the decoded output.
        if find_header_value(&response.headers, "content-encoding")
            .is_some_and(|enc| !enc.eq_ignore_ascii_case("identity"))
        {
            let bytes = response.body()?;
            let n = u32::try_from(bytes.len()).map_err(|_| ERR_BUFFER_TOO_SMALL)?;
            return write(&bytes, n).then_some(n).ok_or(ERR_BUFFER_TOO_SMALL);
        }
        let framing = response.framing()?;
        let total = framing.length().unwrap_or(0);
        response.read_body(framing, |data, _| {
            write(data, total).then_some(()).ok_or(ERR_BUFFER_TOO_SMALL)
        })
    };
    match method {
        Some(method) => {
            request_with_consumer(url, method, body, content_type, extra_headers, consume)
        }
        None => perform(url, |url| fetch_get(url, false, 0), consume),
    }
}

// ── Internal fetch logic ────────────────────────────────────────────────────

fn fetch_get(url: &Url, raw: bool, range_start: u32) -> Result<Response, u32> {
    fetch_request(url, "GET", &[], |url| {
        build_get_request_range(url, raw, range_start)
    })
}

fn fetch_request(
    url: &Url,
    method: &str,
    body: &[u8],
    build: impl Fn(&Url) -> String,
) -> Result<Response, u32> {
    let mut current = clone_url(url);
    let mut see_other = false;
    for hop in 0..=MAX_REDIRECTS {
        let mut request = if see_other {
            build_get_request_range(&current, false, 0)
        } else {
            build(&current)
        }
        .into_bytes();
        let header_len = request.len();
        if !see_other {
            request.extend_from_slice(body);
        }
        let is_https = current.scheme == "https";
        // Only retry safe requests, before consuming the final response
        // headers. A redirect starts a fresh attempt budget.
        let retry = see_other || (matches!(method, "GET" | "HEAD") && body.is_empty());
        let mut retries = if retry { FIRST_RESPONSE_RETRIES } else { 0 };
        let response = loop {
            let conn = connect_to(&current.host, current.port, is_https)?;
            if !send_data(&conn, &request, is_https) {
                return Err(ERR_SEND_FAILURE);
            }
            match Response::receive(conn) {
                Err(ERR_NO_RESPONSE) if retries > 0 => {
                    retries -= 1;
                    syscall::sleep(100);
                }
                result => break result?,
            }
        };
        if !is_redirect(response.status) {
            return Ok(response);
        }
        let Some(location) =
            find_header_value(&response.headers, "location").filter(|s| !s.is_empty())
        else {
            return Ok(response);
        };
        if hop == MAX_REDIRECTS {
            break;
        }
        // Keep POST on 301/302 for existing clients. A 303 explicitly
        // requests retrieval of a separate resource.
        see_other |= response.status == 303 && !matches!(method, "GET" | "HEAD");
        let next = resolve_url(&current, location).ok_or(ERR_INVALID_URL)?;
        let headers = core::str::from_utf8(&request[..header_len])
            .map_err(|_| ERR_INVALID_URL)?;
        if !crate::redirect::allowed(&current, &next, headers) {
            return Err(ERR_INVALID_URL);
        }
        current = next;
    }
    Err(ERR_TOO_MANY_REDIRECTS)
}

// ── Connection management ───────────────────────────────────────────────────

/// Establish a TCP connection (+ TLS handshake for HTTPS).
fn connect_to(host: &str, port: u16, is_https: bool) -> Result<Connection, u32> {
    let ip = resolve_host(host).ok_or(ERR_DNS_FAILURE)?;
    let sock = syscall::tcp_connect(&ip, port, CONNECT_TIMEOUT_MS);
    if sock == u32::MAX {
        return Err(ERR_CONNECT_FAILURE);
    }
    let tls_handle = if is_https {
        let ret = tls::connect(sock, host);
        if ret <= 0 {
            syscall::tcp_close(sock);
            // The system asks. After a yes the same connection works.
            if libtls::may_be_trusted(ret) && libtls::ask_from_app(host) {
                return connect_to(host, port, true);
            }
            return Err(ERR_TLS_HANDSHAKE_FAILED);
        }
        Some(ret as tls::TlsHandle)
    } else {
        None
    };
    Ok(Connection { sock, tls_handle })
}

impl Drop for Connection {
    fn drop(&mut self) {
        if let Some(handle) = self.tls_handle {
            tls::close(handle);
        }
        syscall::tcp_close(self.sock);
    }
}

/// Resolve a hostname to an IPv4 address.
fn resolve_host(host: &str) -> Option<[u8; 4]> {
    if let Some(ip) = parse_ip(host) {
        return Some(ip);
    }
    libdns::resolve_ipv4(host)
}

// ── Data transport ──────────────────────────────────────────────────────────

/// Send data over plain TCP or TLS.
fn send_data(conn: &Connection, data: &[u8], is_https: bool) -> bool {
    if let Some(handle) = conn.tls_handle {
        // Must send ALL data — TLS may do partial writes
        let mut offset = 0;
        while offset < data.len() {
            let n = tls::send(handle, &data[offset..]);
            if n <= 0 {
                return false;
            }
            offset += n as usize;
        }
        true
    } else {
        debug_assert!(!is_https);
        // TCP send — also handle partial writes
        let mut offset = 0;
        while offset < data.len() {
            let n = syscall::tcp_send(conn.sock, &data[offset..]);
            if n == 0 || n == u32::MAX {
                return false;
            }
            offset += n as usize;
        }
        true
    }
}

/// Distinguish an orderly disconnect from a timeout/reset. Retrying a TLS
/// record after a partial read can desynchronize the stream; TCP retries for
/// TLS are handled by the transport callback while the record is in progress.
fn recv_some(conn: &Connection, buf: &mut [u8], attempts: u32) -> Result<usize, u32> {
    if let Some(handle) = conn.tls_handle {
        return usize::try_from(tls::recv(handle, buf)).map_err(|_| ERR_NO_RESPONSE);
    }
    recv_tcp(conn.sock, buf, attempts)
}

pub(crate) fn recv_tcp(sock: u32, buf: &mut [u8], attempts: u32) -> Result<usize, u32> {
    for _ in 0..attempts {
        let n = syscall::tcp_recv(sock, buf);
        if n != u32::MAX {
            return Ok(n as usize);
        }
        match syscall::tcp_recv_available(sock) {
            u32::MAX => return Err(ERR_NO_RESPONSE),
            0xffff_fffe => return Ok(0),
            0 => syscall::sleep(100),
            _ => {}
        }
    }
    Err(ERR_NO_RESPONSE)
}

struct OutputFile(u32);
impl Drop for OutputFile {
    fn drop(&mut self) {
        syscall::close(self.0);
    }
}

#[derive(Clone, Copy)]
enum Framing {
    Length(u32),
    Chunked,
    Close,
}

impl Framing {
    fn length(self) -> Option<u32> {
        match self {
            Self::Length(n) => Some(n),
            _ => None,
        }
    }
}

/// Single fixed receive window shared by headers, body and chunk trailers.
/// A chunk can be much larger than the window and is streamed incrementally.
struct Response {
    conn: Connection,
    status: u16,
    headers: String,
    buf: Vec<u8>,
    start: usize,
    end: usize,
}

impl Response {
    fn receive(conn: Connection) -> Result<Self, u32> {
        let mut response = Self {
            conn,
            status: 0,
            headers: String::new(),
            buf: alloc::vec![0; RECV_BUF_SIZE],
            start: 0,
            end: 0,
        };
        let mut headers = Vec::new();
        // Informational responses (100 Continue, 103 Early Hints) can share
        // a packet with the final headers. Retain all unread bytes.
        for _ in 0..16 {
            headers.clear();
            while response.append_line(&mut headers)? != 0 {}
            let text = String::from_utf8_lossy(&headers);
            let mut fields = text
                .lines()
                .next()
                .ok_or(ERR_NO_RESPONSE)?
                .split_ascii_whitespace();
            let version = fields.next().ok_or(ERR_NO_RESPONSE)?;
            let code = fields.next().ok_or(ERR_NO_RESPONSE)?;
            if !matches!(version, "HTTP/1.0" | "HTTP/1.1") || code.len() != 3 {
                return Err(ERR_NO_RESPONSE);
            }
            let status = crate::url::parse_u16(code).ok_or(ERR_NO_RESPONSE)?;
            match status {
                101 => return Err(ERR_NO_RESPONSE), // No protocol upgrade support.
                100..=199 => continue,
                200..=599 => {
                    response.status = status;
                    response.headers = text.into_owned();
                    return Ok(response);
                }
                _ => return Err(ERR_NO_RESPONSE),
            }
        }
        Err(ERR_NO_RESPONSE)
    }

    fn fill(&mut self) -> Result<bool, u32> {
        if self.start == self.end {
            self.start = 0;
            // Each anyOS TCP read waits up to three seconds. Allow slow
            // transfers to recover for roughly 30 seconds between packets.
            let attempts = if self.status == 0 { 3 } else { 10 };
            self.end = recv_some(&self.conn, &mut self.buf, attempts)?;
        }
        Ok(self.start != self.end)
    }

    /// Append exactly one CRLF-terminated line. Return its payload size.
    fn append_line(&mut self, out: &mut Vec<u8>) -> Result<usize, u32> {
        let before = out.len();
        while self.fill()? {
            let bytes = &self.buf[self.start..self.end];
            let newline = bytes.iter().position(|b| *b == b'\n');
            let n = newline.map_or(bytes.len(), |pos| pos + 1);
            if out.len() + n > MAX_HEADER_SIZE {
                return Err(ERR_NO_RESPONSE);
            }
            out.extend_from_slice(&bytes[..n]);
            self.start += n;
            if newline.is_some() {
                if !out[before..].ends_with(b"\r\n") {
                    return Err(ERR_NO_RESPONSE);
                }
                return Ok(out.len() - before - 2);
            }
        }
        Err(ERR_NO_RESPONSE)
    }

    fn framing(&self) -> Result<Framing, u32> {
        if matches!(self.status, 204 | 304) {
            return Ok(Framing::Length(0));
        }
        if let Some(value) = find_header_value(&self.headers, "transfer-encoding") {
            if value.eq_ignore_ascii_case("chunked") {
                return Ok(Framing::Chunked);
            }
            if !value.eq_ignore_ascii_case("identity") {
                return Err(ERR_NO_RESPONSE);
            }
        }
        let mut length = None;
        for (name, value) in self.headers.lines().filter_map(|line| line.split_once(':')) {
            if name.eq_ignore_ascii_case("content-length") {
                for part in value.split(',') {
                    let part = part.trim();
                    if !part.bytes().all(|b| b.is_ascii_digit()) {
                        return Err(ERR_NO_RESPONSE);
                    }
                    let n = part.parse::<u32>().map_err(|_| ERR_NO_RESPONSE)?;
                    if length.is_some_and(|prev| prev != n) {
                        return Err(ERR_NO_RESPONSE);
                    }
                    length = Some(n);
                }
            }
        }
        Ok(length.map(Framing::Length).unwrap_or(Framing::Close))
    }

    fn body(&mut self) -> Result<Vec<u8>, u32> {
        let framing = self.framing()?;
        let mut bytes = Vec::with_capacity(framing.length().unwrap_or(65536).min(1 << 20) as usize);
        self.read_body(framing, |data, _| {
            bytes
                .try_reserve(data.len())
                .map_err(|_| ERR_BUFFER_TOO_SMALL)?;
            bytes.extend_from_slice(data);
            Ok(())
        })?;
        if matches!(self.status, 204 | 304) {
            return Ok(bytes);
        }
        let encoding = find_header_value(&self.headers, "content-encoding");
        decompress_body(bytes, encoding)
    }

    fn save(&mut self, path: &str, offset: u32, progress: &mut Progress) -> Result<(), u32> {
        let framing = self.framing()?;
        let (start, total, flags) = if self.status == 206 {
            let range = find_header_value(&self.headers, "content-range").ok_or(ERR_NO_RESPONSE)?;
            let (unit, bytes) = range.split_once(' ').ok_or(ERR_NO_RESPONSE)?;
            let (bounds, size) = bytes.split_once('/').ok_or(ERR_NO_RESPONSE)?;
            let (first, last) = bounds.split_once('-').ok_or(ERR_NO_RESPONSE)?;
            let first = first.parse::<u32>().map_err(|_| ERR_NO_RESPONSE)?;
            let last = last.parse::<u32>().map_err(|_| ERR_NO_RESPONSE)?;
            let size = size.parse::<u32>().map_err(|_| ERR_NO_RESPONSE)?;
            if !unit.eq_ignore_ascii_case("bytes")
                || offset == 0
                || first != offset
                || first > last
                || last.checked_add(1) != Some(size)
                || framing.length().is_some_and(|n| n != size - first)
            {
                return Err(ERR_NO_RESPONSE);
            }
            (offset, size, syscall::O_WRITE | syscall::O_APPEND)
        } else {
            (
                0,
                framing.length().unwrap_or(0),
                syscall::O_WRITE | syscall::O_CREATE | syscall::O_TRUNC,
            )
        };

        let fd = syscall::open(path, flags);
        if fd == u32::MAX {
            return Err(ERR_FILE_WRITE);
        }
        let _file = OutputFile(fd);
        if start > 0 && syscall::file_size(fd) != start {
            return Err(ERR_FILE_WRITE);
        }
        let mut file_buf = Vec::with_capacity(FILE_WRITE_BUF_SIZE);
        progress.reported = start;
        let n = self.read_body(framing, |data, received| {
            let received = start.checked_add(received).ok_or(ERR_FILE_WRITE)?;
            if start > 0 && received > total {
                return Err(ERR_NO_RESPONSE);
            }
            if !buffer_file_write(fd, &mut file_buf, data) {
                return Err(ERR_FILE_WRITE);
            }
            if received != total {
                progress.report(received, total, false);
            }
            Ok(())
        })?;
        let size = start + n;
        if start > 0 && size != total {
            return Err(ERR_NO_RESPONSE);
        }
        if !flush_file_buffer(fd, &mut file_buf)
            || syscall::fsync(fd) == u32::MAX
            || syscall::file_size(fd) != size
        {
            return Err(ERR_FILE_WRITE);
        }
        progress.report(size, total, true);
        Ok(())
    }

    fn read_body(
        &mut self,
        framing: Framing,
        mut write: impl FnMut(&[u8], u32) -> Result<(), u32>,
    ) -> Result<u32, u32> {
        let mut received = 0u32;
        let mut line = Vec::new();
        loop {
            let mut remaining = match framing {
                Framing::Close => u32::MAX,
                Framing::Length(n) => n,
                Framing::Chunked => {
                    line.clear();
                    self.append_line(&mut line)?;
                    let digits = line[..line.len() - 2].split(|b| *b == b';').next().unwrap();
                    let text = core::str::from_utf8(digits)
                        .map_err(|_| ERR_NO_RESPONSE)?
                        .trim();
                    if !text.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return Err(ERR_NO_RESPONSE);
                    }
                    let size = u32::from_str_radix(text, 16).map_err(|_| ERR_NO_RESPONSE)?;
                    if size == 0 {
                        line.clear();
                        while self.append_line(&mut line)? != 0 {}
                        return Ok(received);
                    }
                    size
                }
            };
            while remaining != 0 {
                if !self.fill()? {
                    return if matches!(framing, Framing::Close) {
                        Ok(received)
                    } else {
                        Err(ERR_NO_RESPONSE)
                    };
                }
                let n = (self.end - self.start).min(remaining as usize);
                received = received.checked_add(n as u32).ok_or(ERR_BUFFER_TOO_SMALL)?;
                write(&self.buf[self.start..self.start + n], received)?;
                self.start += n;
                remaining -= n as u32;
            }
            if !matches!(framing, Framing::Chunked) {
                return Ok(received);
            }
            line.clear();
            if self.append_line(&mut line)? != 0 {
                return Err(ERR_NO_RESPONSE);
            }
        }
    }
}

fn is_redirect(status: u16) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308)
}

// ── Request building ────────────────────────────────────────────────────────

fn build_get_request_range(url: &Url, raw: bool, range_start: u32) -> String {
    let mut req = String::new();
    req.push_str("GET ");
    req.push_str(&url.path);
    req.push_str(" HTTP/1.1\r\nHost: ");
    req.push_str(&url.host);
    if (url.scheme == "http" && url.port != 80) || (url.scheme == "https" && url.port != 443) {
        req.push(':');
        push_u32(&mut req, url.port as u32);
    }
    req.push_str("\r\nUser-Agent: libhttp/1.0 (anyOS)");
    req.push_str("\r\nAccept: */*");
    if raw {
        req.push_str("\r\nAccept-Encoding: identity");
    } else {
        req.push_str("\r\nAccept-Encoding: gzip, deflate");
    }
    if range_start > 0 {
        req.push_str("\r\nRange: bytes=");
        push_u32(&mut req, range_start);
        req.push('-');
    }
    req.push_str("\r\nConnection: close");
    req.push_str("\r\n\r\n");
    req
}

/// Build a POST request with extra headers inserted before Connection header.
fn build_post_request_with_headers(
    url: &Url,
    body: &[u8],
    content_type: &str,
    extra_headers: &str,
) -> String {
    let mut req = String::new();
    req.push_str("POST ");
    req.push_str(&url.path);
    req.push_str(" HTTP/1.1\r\nHost: ");
    req.push_str(&url.host);
    if (url.scheme == "http" && url.port != 80) || (url.scheme == "https" && url.port != 443) {
        req.push(':');
        push_u32(&mut req, url.port as u32);
    }
    req.push_str("\r\nUser-Agent: libhttp/1.0 (anyOS)");
    req.push_str("\r\nAccept: */*");
    req.push_str("\r\nContent-Type: ");
    req.push_str(content_type);
    req.push_str("\r\nContent-Length: ");
    push_u32(&mut req, body.len() as u32);
    // Insert extra headers
    if !extra_headers.is_empty() {
        req.push_str("\r\n");
        req.push_str(extra_headers);
        // Ensure no trailing \r\n duplication
        if !extra_headers.ends_with("\r\n") {
            req.push_str("\r\n");
        }
        req.push_str("Connection: close");
    } else {
        req.push_str("\r\nConnection: close");
    }
    req.push_str("\r\n\r\n");
    req
}

fn build_request_with_headers(
    url: &Url,
    method: &str,
    body: &[u8],
    content_type: &str,
    extra_headers: &str,
) -> String {
    let mut req = String::new();
    req.push_str(method);
    req.push(' ');
    req.push_str(&url.path);
    req.push_str(" HTTP/1.1\r\nHost: ");
    req.push_str(&url.host);
    if (url.scheme == "http" && url.port != 80) || (url.scheme == "https" && url.port != 443) {
        req.push(':');
        push_u32(&mut req, url.port as u32);
    }
    req.push_str("\r\nUser-Agent: node/anyos");
    if !header_block_has(extra_headers, "accept") {
        req.push_str("\r\nAccept: */*");
    }
    if !header_block_has(extra_headers, "accept-encoding") {
        req.push_str("\r\nAccept-Encoding: gzip, deflate");
    }
    if !content_type.is_empty() && !header_block_has(extra_headers, "content-type") {
        req.push_str("\r\nContent-Type: ");
        req.push_str(content_type);
    }
    if method_allows_body(method) || !body.is_empty() {
        req.push_str("\r\nContent-Length: ");
        push_u32(&mut req, body.len() as u32);
    }
    if !extra_headers.is_empty() {
        req.push_str("\r\n");
        req.push_str(extra_headers);
        if !extra_headers.ends_with("\r\n") {
            req.push_str("\r\n");
        }
        if !header_block_has(extra_headers, "connection") {
            req.push_str("Connection: close\r\n");
        }
    } else {
        req.push_str("\r\nConnection: close\r\n");
    }
    req.push_str("\r\n");
    req
}

fn normalize_method(method: &str) -> String {
    let trimmed = method.trim();
    if trimmed.is_empty() {
        return String::from("GET");
    }
    let mut out = String::new();
    for ch in trimmed.chars() {
        out.push(ch.to_ascii_uppercase());
    }
    out
}

fn method_allows_body(method: &str) -> bool {
    !(method == "GET" || method == "HEAD")
}

fn header_block_has(headers: &str, name: &str) -> bool {
    for line in headers.split('\n') {
        let line = line.trim();
        let Some(idx) = line.find(':') else {
            continue;
        };
        if eq_ignore_ascii_case(&line[..idx], name) {
            return true;
        }
    }
    false
}

fn eq_ignore_ascii_case(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.bytes()
        .zip(b.bytes())
        .all(|(x, y)| crate::url::ascii_lower(x) == crate::url::ascii_lower(y))
}

/// A malformed compressed response must not be reported as successfully
/// decoded. Raw file downloads bypass this in-memory decoding path.
fn decompress_body(raw: Vec<u8>, encoding: Option<&str>) -> Result<Vec<u8>, u32> {
    match encoding {
        Some(enc) if enc.eq_ignore_ascii_case("gzip") || enc.eq_ignore_ascii_case("x-gzip") => {
            deflate::decompress_gzip(&raw).ok_or(ERR_NO_RESPONSE)
        }
        Some(enc) if enc.eq_ignore_ascii_case("deflate") => deflate::decompress_zlib(&raw)
            .or_else(|| deflate::decompress_deflate(&raw))
            .ok_or(ERR_NO_RESPONSE),
        _ => Ok(raw),
    }
}

// ── File I/O helpers ────────────────────────────────────────────────────────

/// Write all bytes to an open file descriptor. Returns false on error.
fn write_all(fd: u32, data: &[u8]) -> bool {
    let mut written = 0usize;
    while written < data.len() {
        let end = (written + FILE_WRITE_BUF_SIZE).min(data.len());
        let n = syscall::write(fd, &data[written..end]);
        if n == u32::MAX {
            return false;
        }
        if n == 0 {
            return false;
        }
        written += n as usize;
        syscall::yield_cpu();
    }
    true
}

fn buffer_file_write(fd: u32, file_buf: &mut Vec<u8>, data: &[u8]) -> bool {
    let mut offset = 0usize;
    while offset < data.len() {
        if file_buf.len() >= FILE_WRITE_BUF_SIZE && !flush_file_buffer(fd, file_buf) {
            return false;
        }

        let space = FILE_WRITE_BUF_SIZE.saturating_sub(file_buf.len());
        if space == 0 {
            continue;
        }
        let end = (offset + space).min(data.len());
        file_buf.extend_from_slice(&data[offset..end]);
        offset = end;

        if file_buf.len() >= FILE_WRITE_BUF_SIZE && !flush_file_buffer(fd, file_buf) {
            return false;
        }
    }
    true
}

fn flush_file_buffer(fd: u32, file_buf: &mut Vec<u8>) -> bool {
    if file_buf.is_empty() {
        return true;
    }
    let ok = write_all(fd, file_buf);
    file_buf.clear();
    ok
}
