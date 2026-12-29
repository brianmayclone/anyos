//! HTTP/1.1 client for the Surf web browser.
//!
//! Built on `anyos_std::net` (tcp_connect, tcp_send, tcp_recv, tcp_close, dns).
//! Supports GET requests with automatic redirect following (up to 20 hops),
//! Content-Length and chunked transfer-encoding body reading, gzip/deflate
//! content-encoding decompression, and cookie persistence.

use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::net;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::deflate;
use libwebview::js::Destination;

#[path = "http/target.rs"]
mod target;
#[path = "http/download.rs"]
pub(crate) mod download;
#[path = "http/partial.rs"]
mod partial;
#[path = "http/event_stream.rs"]
mod event_stream;
pub(crate) use event_stream::{event_stream, same_origin};
#[path = "http/web_socket.rs"]
mod web_socket;
pub(crate) use web_socket::web_socket;
pub(crate) use target::form_get_url;
#[path = "http/keepers.rs"]
pub(crate) mod keepers;
#[path = "http/script_cache.rs"]
mod script_cache;
pub(crate) use script_cache::days_from_civil;

// ---------------------------------------------------------------------------
// Public types
// ---------------------------------------------------------------------------

#[derive(Clone, PartialEq, Eq)]
pub struct Url {
    pub scheme: String, // "http"
    pub host: String,
    pub port: u16,
    pub path: String,
}

pub struct Response {
    pub status: u16,
    pub headers: String,
    pub body: Vec<u8>,
    /// The final URL after all redirects.
    pub final_url: Option<Url>,
    /// The body is a file that is still on its way.
    pub transfer: Option<Transfer>,
    pub timing: RequestTiming,
}

/// An open connection that delivers a file. Closed when dropped.
pub struct Transfer {
    sock: u32,
    tls: Option<crate::tls::TlsHandle>,
    /// Body bytes that came together with the headers.
    pub(crate) first: Vec<u8>,
}

/// Open `Transfer`s. The system closes the connections of a thread when it
/// ends, so the network workers stay while there are any.
static TRANSFERS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

pub(crate) fn transfers_open() -> bool {
    TRANSFERS.load(core::sync::atomic::Ordering::SeqCst) != 0
}

impl Transfer {
    /// The next bytes, 0 at the end or after a long silence.
    pub(crate) fn read(&mut self, buf: &mut [u8]) -> usize {
        let start = anyos_std::sys::uptime_ms();
        // Encrypted connections wait in the same way inside `tls`.
        while self.tls.is_none() && net::tcp_recv_available(self.sock) == 0 {
            if anyos_std::sys::uptime_ms().wrapping_sub(start) >= crate::tls::PATIENCE_MS {
                return 0;
            }
            anyos_std::process::sleep(RECV_POLL_MS);
        }
        recv_some(self.sock, self.tls, buf)
    }
}

impl Drop for Transfer {
    fn drop(&mut self) {
        crate::tls::be_patient(self.sock, false);
        close_conn(self.sock, self.tls);
        TRANSFERS.fetch_sub(1, core::sync::atomic::Ordering::SeqCst);
    }
}

/// What to do with responses that are files rather than documents.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Files {
    /// Read them like everything else.
    Read,
    /// Leave the connection open in `Response::transfer`.
    HandOver,
    /// The same for every successful response.
    HandOverAll,
}

/// Decide from the headers and, where they do not tell, the first bytes.
fn hand_over(
    files: Files,
    status: u16,
    headers: &str,
    body: &mut Vec<u8>,
    sock: u32,
    tls: Option<crate::tls::TlsHandle>,
) -> Option<Transfer> {
    use download::Verdict;
    let save = match (files, download::verdict(status, headers)) {
        (Files::Read, _) => false,
        (Files::HandOverAll, _) => (200..300).contains(&status),
        (_, Verdict::Look) => {
            let chunked = find_header_value(headers, "transfer-encoding").is_some();
            // The length of the first chunk may arrive ahead of its bytes.
            let start = |body: &[u8]| if chunked { find_crlf(body).map_or(body.len(), |n| n + 2) } else { 0 };
            while body.len() <= start(body) && parse_content_length(headers) != Some(0) {
                let mut buf = [0u8; RECV_BUF_SIZE];
                let n = recv_some(sock, tls, &mut buf);
                if n == 0 {
                    break;
                }
                body.extend_from_slice(&buf[..n]);
            }
            let start = start(body);
            let known = download::media_type(headers).is_empty() && known_media(&body[start..]);
            !known && download::binary(&body[start..])
        }
        (_, verdict) => verdict == Verdict::Save,
    };
    save.then(|| {
        crate::tls::be_patient(sock, true);
        TRANSFERS.fetch_add(1, core::sync::atomic::Ordering::SeqCst);
        Transfer { sock, tls, first: core::mem::take(body) }
    })
}

/// Pictures and videos without a type are recognised by their first bytes.
fn known_media(data: &[u8]) -> bool {
    [&b"\x89PNG"[..], b"\xFF\xD8\xFF", b"GIF8", b"BM", b"\x1A\x45\xDF\xA3"].iter().any(|m| data.starts_with(m))
        || data.get(8..12) == Some(b"WEBP")
}

#[derive(Clone, Copy, Default)]
pub struct RequestTiming {
    /// Final network status. Zero for transport errors or local cache hits.
    pub response_status: u16,
    /// Exact pre-decompression size, only on strict decoding success.
    pub(crate) cacheable_bytes: Option<usize>,
    pub request_id: u32,
    pub submitted_ms: u32,
    pub dequeued_ms: u32,
    /// Absolute timestamp when the worker started this HTTP transaction.
    pub start_ms: u32,
    pub fetch_done_ms: u32,
    pub result_enqueued_ms: u32,
    pub ui_done_ms: u32,
    pub dns_ms: u32,
    pub connect_ms: u32,
    pub tls_ms: u32,
    pub send_ms: u32,
    /// Time from request sent until response headers were complete.
    pub wait_ms: u32,
    pub body_ms: u32,
    pub decode_ms: u32,
    pub reused_connection: bool,
    pub redirects: u32,
    /// A redirect led to another origin, even if a later one led back.
    pub left_origin: bool,
}

pub enum FetchError {
    InvalidUrl,
    DnsFailure,
    ConnectFailure,
    SendFailure,
    NoResponse,
    TooManyRedirects,
    TlsHandshakeFailed,
    /// The certificate of this server was refused.
    Untrusted { host: String, code: i32 },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FetchDestination {
    Document,
    Video,
    Style,
    Image,
    Font,
    Script,
    SameOriginGet,
}

impl FetchDestination {
    fn accept_header(self) -> &'static str {
        match self {
            FetchDestination::Document => {
                "text/html,application/xhtml+xml,application/xml;q=0.9,image/png,image/webp,image/jpeg,image/gif,image/svg+xml,*/*;q=0.8"
            }
            FetchDestination::Video => "video/webm,video/mp4,*/*;q=0.1",
            FetchDestination::Style => "text/css,*/*;q=0.1",
            FetchDestination::Image => {
                "image/png,image/webp,image/jpeg,image/gif,image/svg+xml,image/bmp,image/x-icon,image/vnd.microsoft.icon,*/*;q=0.5"
            }
            FetchDestination::Font => {
                "font/ttf,font/otf,font/woff,application/font-woff,application/octet-stream;q=0.8,*/*;q=0.5"
            }
            FetchDestination::Script | FetchDestination::SameOriginGet => "*/*",
        }
    }

    fn sec_fetch_dest(self) -> &'static str {
        match self {
            FetchDestination::Document => "document",
            FetchDestination::Video => "video",
            FetchDestination::Style => "style",
            FetchDestination::Image => "image",
            FetchDestination::Font => "font",
            FetchDestination::Script => "script",
            FetchDestination::SameOriginGet => "empty",
        }
    }

    fn sec_fetch_mode(self) -> &'static str {
        match self {
            FetchDestination::Document => "navigate",
            FetchDestination::SameOriginGet => "cors",
            FetchDestination::Style
            | FetchDestination::Video
            | FetchDestination::Image
            | FetchDestination::Font
            | FetchDestination::Script => "no-cors",
        }
    }
}

// ---------------------------------------------------------------------------
// Cookie jar
// ---------------------------------------------------------------------------

#[path = "http/cookies.rs"]
mod cookies;
#[path = "http/cookie_date.rs"]
mod cookie_date;
pub use cookies::CookieJar;

fn eq_ignore_case(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    starts_with_ignore_case(a, b)
}

// Helper for to_ascii_lowercase without std
trait AsciiLowerStr {
    fn to_ascii_lowercase(&self) -> String;
}

impl AsciiLowerStr for str {
    fn to_ascii_lowercase(&self) -> String {
        let mut s = String::with_capacity(self.len());
        for b in self.bytes() {
            s.push(ascii_lower(b) as char);
        }
        s
    }
}

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

const MAX_REDIRECTS: usize = 20;
const CONNECT_TIMEOUT_MS: u32 = 10_000;
const HEADER_RECV_TIMEOUT_MS: u32 = 5_000;
const RECV_POLL_MS: u32 = 10;
const MAX_HEADER_SIZE: usize = 16384;
const RECV_BUF_SIZE: usize = 32768;

fn should_log_body_details(url: &Url) -> bool {
    url.path.ends_with(".js")
        || url.path.contains(".js?")
        || url.path.ends_with(".mjs")
        || url.path.contains(".mjs?")
        || url.path.ends_with(".css")
        || url.path.contains(".css?")
}

// ---------------------------------------------------------------------------
// Connection pool — reuses TCP (and TLS) connections across requests
// ---------------------------------------------------------------------------

const MAX_POOL_SIZE: usize = 6;
const MAX_GLOBAL_POOL_SIZE: usize = 32;
const MAX_GLOBAL_POOL_PER_HOST: usize = 8;
/// How long an unused connection stays open. The next page of a site then
/// starts without connecting again.
const MAX_POOL_IDLE_MS: u32 = 60_000;
/// The same for requests that must not be sent twice. A server may end an
/// older connection just when such a request is on its way.
const MAX_POOL_IDLE_ONCE_MS: u32 = 2_000;

struct PoolEntry {
    host: String,
    port: u16,
    sock: u32,
    is_https: bool,
    tls_handle: Option<crate::tls::TlsHandle>,
    idle_since_ms: u32,
}

impl PoolEntry {
    /// Nothing arrives on an unused connection, unless the server ends it.
    fn is_quiet(&self) -> bool {
        net::tcp_recv_available(self.sock) == 0
    }
}

/// The connection used last is the least likely to have ended.
fn take_newest(entries: &mut Vec<PoolEntry>, host: &str, port: u16, is_https: bool, max_idle: u32) -> Option<PoolEntry> {
    let now = anyos_std::sys::uptime_ms();
    let at = entries.iter().rposition(|e| {
        e.host == host && e.port == port && e.is_https == is_https && now.wrapping_sub(e.idle_since_ms) <= max_idle
    })?;
    Some(entries.remove(at))
}

/// Cached DNS resolution entry (hostname → IPv4 address).
struct DnsCacheEntry {
    host: String,
    ip: [u8; 4],
}

static GLOBAL_POOL_LOCK: AtomicBool = AtomicBool::new(false);
static mut GLOBAL_CONN_POOL: Option<Vec<PoolEntry>> = None;
static mut GLOBAL_DNS_CACHE: Option<Vec<DnsCacheEntry>> = None;
// Protected by GLOBAL_POOL_LOCK. Only reference-counted text is cloned
// under the lock. Header parsing, clocks and text copies run outside.
static mut CLASSIC_CACHE: script_cache::Cache =
    script_cache::Cache::new(script_cache::CLASSIC_ENTRIES, script_cache::CLASSIC_BYTES);
static mut SCRIPT_CACHE: script_cache::Cache =
    script_cache::Cache::new(script_cache::MAX_ENTRIES, script_cache::MAX_BYTES);
static mut FETCH_CACHE: script_cache::Cache =
    script_cache::Cache::new(script_cache::MAX_ENTRIES, script_cache::MAX_BYTES);

/// Maximum number of cached DNS entries.
const MAX_DNS_CACHE: usize = 64;

pub struct ConnPool {
    entries: Vec<PoolEntry>,
    /// Per-pool DNS cache — avoids repeated syscalls for the same hostname.
    dns_cache: Vec<DnsCacheEntry>,
    /// The document the current request belongs to.
    pub(crate) referrer: libwebview::js::Referrer,
    /// How the current request treats files.
    pub(crate) files: Files,
    /// How far the current request is: 1 connected, 2 answered.
    pub(crate) step: Option<alloc::sync::Arc<core::sync::atomic::AtomicU32>>,
}

impl ConnPool {
    fn reached(&self, step: u32) {
        if let Some(shared) = &self.step {
            shared.fetch_max(step, core::sync::atomic::Ordering::Relaxed);
        }
    }

    pub fn new() -> Self {
        ConnPool {
            entries: Vec::new(),
            dns_cache: Vec::new(),
            referrer: Default::default(),
            files: Files::Read,
            step: None,
        }
    }

    /// Look up a hostname in the DNS cache, falling back to a syscall.
    /// Caches the result on success.
    fn resolve_cached(&mut self, host: &str) -> Option<[u8; 4]> {
        // Check cache first.
        if let Some(entry) = self.dns_cache.iter().find(|e| e.host == host) {
            return Some(entry.ip);
        }
        if let Some(ip) = global_dns_get(host) {
            self.remember_dns(host, ip);
            return Some(ip);
        }
        // Syscall fallback.
        let ip = resolve_host(host)?;
        // Cache the result.
        self.remember_dns(host, ip);
        global_dns_put(host, ip);
        Some(ip)
    }

    fn remember_dns(&mut self, host: &str, ip: [u8; 4]) {
        if self.dns_cache.iter().any(|e| e.host == host) {
            return;
        }
        if self.dns_cache.len() >= MAX_DNS_CACHE {
            self.dns_cache.remove(0);
        }
        self.dns_cache.push(DnsCacheEntry {
            host: String::from(host),
            ip,
        });
    }

    /// Take a reusable connection for the given host/port/scheme. `once` is
    /// for requests that must not be sent a second time.
    fn take(&mut self, host: &str, port: u16, is_https: bool, once: bool) -> Option<PoolEntry> {
        self.prune_stale();
        let max_idle = if once { MAX_POOL_IDLE_ONCE_MS } else { MAX_POOL_IDLE_MS };
        loop {
            let entry = match take_newest(&mut self.entries, host, port, is_https, max_idle) {
                Some(entry) => entry,
                None => global_pool_take(host, port, is_https, max_idle)?,
            };
            if entry.is_quiet() {
                return Some(entry);
            }
            close_tls_handle(entry.tls_handle);
            net::tcp_close(entry.sock);
        }
    }

    fn prune_stale(&mut self) {
        let now = anyos_std::sys::uptime_ms();
        let mut idx = 0usize;
        while idx < self.entries.len() {
            if now.wrapping_sub(self.entries[idx].idle_since_ms) > MAX_POOL_IDLE_MS {
                let old = self.entries.remove(idx);
                close_tls_handle(old.tls_handle);
                net::tcp_close(old.sock);
            } else {
                idx += 1;
            }
        }
    }

    /// Return a connection to the pool for reuse.
    fn put(
        &mut self,
        host: String,
        port: u16,
        sock: u32,
        is_https: bool,
        tls_handle: Option<crate::tls::TlsHandle>,
    ) {
        if global_pool_put(host.clone(), port, sock, is_https, tls_handle) {
            return;
        }
        while self.entries.len() >= MAX_POOL_SIZE {
            let old = self.entries.remove(0);
            close_tls_handle(old.tls_handle);
            net::tcp_close(old.sock);
        }
        self.entries.push(PoolEntry {
            host,
            port,
            sock,
            is_https,
            tls_handle,
            idle_since_ms: anyos_std::sys::uptime_ms(),
        });
    }

    fn close_all(&mut self) {
        while let Some(entry) = self.entries.pop() {
            close_tls_handle(entry.tls_handle);
            net::tcp_close(entry.sock);
        }
    }
}

fn acquire_global_pool() {
    while GLOBAL_POOL_LOCK
        .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        core::hint::spin_loop();
    }
}

fn release_global_pool() {
    GLOBAL_POOL_LOCK.store(false, Ordering::Release);
}

fn global_dns_get(host: &str) -> Option<[u8; 4]> {
    acquire_global_pool();
    let ip = unsafe {
        GLOBAL_DNS_CACHE
            .as_ref()
            .and_then(|cache| cache.iter().find(|e| e.host == host).map(|e| e.ip))
    };
    release_global_pool();
    ip
}

fn global_dns_put(host: &str, ip: [u8; 4]) {
    acquire_global_pool();
    unsafe {
        let cache = GLOBAL_DNS_CACHE.get_or_insert_with(Vec::new);
        if !cache.iter().any(|e| e.host == host) {
            if cache.len() >= MAX_DNS_CACHE {
                cache.remove(0);
            }
            cache.push(DnsCacheEntry {
                host: String::from(host),
                ip,
            });
        }
    }
    release_global_pool();
}

fn global_pool_take(host: &str, port: u16, is_https: bool, max_idle: u32) -> Option<PoolEntry> {
    acquire_global_pool();
    let now = anyos_std::sys::uptime_ms();
    let mut evicted: Vec<PoolEntry> = Vec::new();
    let entry = unsafe {
        let pool = GLOBAL_CONN_POOL.get_or_insert_with(Vec::new);
        let mut idx = 0usize;
        while idx < pool.len() {
            if now.wrapping_sub(pool[idx].idle_since_ms) > MAX_POOL_IDLE_MS {
                evicted.push(pool.remove(idx));
            } else {
                idx += 1;
            }
        }
        take_newest(pool, host, port, is_https, max_idle)
    };
    release_global_pool();
    for entry in evicted {
        close_tls_handle(entry.tls_handle);
        net::tcp_close(entry.sock);
    }
    entry
}

fn global_pool_put(
    host: String,
    port: u16,
    sock: u32,
    is_https: bool,
    tls_handle: Option<crate::tls::TlsHandle>,
) -> bool {
    acquire_global_pool();
    // SAFETY: the lock is held.
    if !unsafe { keepers::is_kept(sock) } {
        release_global_pool();
        close_conn(sock, tls_handle);
        return true;
    }
    let mut evicted: Vec<PoolEntry> = Vec::new();
    unsafe {
        let pool = GLOBAL_CONN_POOL.get_or_insert_with(Vec::new);
        while pool
            .iter()
            .filter(|e| e.host == host && e.port == port && e.is_https == is_https)
            .count()
            >= MAX_GLOBAL_POOL_PER_HOST
        {
            if let Some(pos) = pool
                .iter()
                .position(|e| e.host == host && e.port == port && e.is_https == is_https)
            {
                evicted.push(pool.remove(pos));
            } else {
                break;
            }
        }
        while pool.len() >= MAX_GLOBAL_POOL_SIZE {
            evicted.push(pool.remove(0));
        }
        pool.push(PoolEntry {
            host,
            port,
            sock,
            is_https,
            tls_handle,
            idle_since_ms: anyos_std::sys::uptime_ms(),
        });
    }
    release_global_pool();

    for entry in evicted {
        close_tls_handle(entry.tls_handle);
        net::tcp_close(entry.sock);
    }
    true
}

/// Open a fresh TCP connection (+ TLS handshake for HTTPS).
///
/// Uses the pool's DNS cache to avoid redundant DNS syscalls.
fn connect_fresh(
    pool: &mut ConnPool,
    host: &str,
    port: u16,
    is_https: bool,
    timing: &mut RequestTiming,
) -> Result<(u32, Option<crate::tls::TlsHandle>), FetchError> {
    let dns_start = anyos_std::sys::uptime_ms();
    let ip = match pool.resolve_cached(host) {
        Some(ip) => ip,
        None => {
            anyos_std::println!("[http] DNS failed");
            timing.dns_ms = timing
                .dns_ms
                .wrapping_add(anyos_std::sys::uptime_ms().wrapping_sub(dns_start));
            return Err(FetchError::DnsFailure);
        }
    };
    timing.dns_ms = timing
        .dns_ms
        .wrapping_add(anyos_std::sys::uptime_ms().wrapping_sub(dns_start));
    let attempts = if is_https { 2 } else { 1 };
    for attempt in 0..attempts {
        anyos_std::println!("[http] connect attempt {}/{}", attempt + 1, attempts);
        let connect_start = anyos_std::sys::uptime_ms();
        let sock = net::tcp_connect(&ip, port, CONNECT_TIMEOUT_MS);
        timing.connect_ms = timing
            .connect_ms
            .wrapping_add(anyos_std::sys::uptime_ms().wrapping_sub(connect_start));
        if sock == u32::MAX {
            anyos_std::println!("[http] TCP connect failed");
            return Err(FetchError::ConnectFailure);
        }
        keepers::opened(sock);
        if !is_https {
            if attempt > 0 {
                anyos_std::println!("[http] retry succeeded");
            }
            return Ok((sock, None));
        }
        let tls_start = anyos_std::sys::uptime_ms();
        let ret = crate::tls::connect(sock, host);
        timing.tls_ms = timing
            .tls_ms
            .wrapping_add(anyos_std::sys::uptime_ms().wrapping_sub(tls_start));
        if ret > 0 {
            let tls_handle = ret as crate::tls::TlsHandle;
            if attempt > 0 {
                anyos_std::println!("[http] TLS retry succeeded");
            } else {
                anyos_std::println!("[http] TLS handshake OK");
            }
            return Ok((sock, Some(tls_handle)));
        }

        anyos_std::println!(
            "[http] TLS handshake FAILED (err={}, attempt {}/{})",
            ret,
            attempt + 1,
            attempts
        );
        // Reset the global BearSSL wrapper state even on failed handshakes
        // before trying the next connection.
        net::tcp_close(sock);
        if crate::tls::refused(ret) {
            return Err(FetchError::Untrusted { host: String::from(host), code: ret });
        }

        if attempt + 1 < attempts {
            anyos_std::println!("[http] retrying TLS connection");
            anyos_std::process::sleep(20);
        }
    }

    anyos_std::println!("[http] giving up TLS connection");
    Err(FetchError::TlsHandshakeFailed)
}

fn close_tls_handle(tls_handle: Option<crate::tls::TlsHandle>) {
    if let Some(handle) = tls_handle {
        crate::tls::close(handle);
    }
}

fn close_conn(sock: u32, tls_handle: Option<crate::tls::TlsHandle>) {
    close_tls_handle(tls_handle);
    net::tcp_close(sock);
}

fn send_data(sock: u32, tls_handle: Option<crate::tls::TlsHandle>, data: &[u8]) -> bool {
    if let Some(handle) = tls_handle {
        crate::tls::send(handle, data) >= 0
    } else {
        net::tcp_send_all(sock, data)
    }
}

fn recv_some(sock: u32, tls_handle: Option<crate::tls::TlsHandle>, buf: &mut [u8]) -> usize {
    if let Some(handle) = tls_handle {
        let n = crate::tls::recv(handle, buf);
        if n <= 0 {
            0
        } else {
            n as usize
        }
    } else {
        let start = anyos_std::sys::uptime_ms();
        loop {
            let avail = net::tcp_recv_available(sock);
            match avail {
                u32::MAX => return 0,
                0xFFFF_FFFE => return 0,
                n if n > 0 => {
                    let read_len = (n as usize).min(buf.len());
                    let n = net::tcp_recv(sock, &mut buf[..read_len]);
                    if n == 0 || n == u32::MAX {
                        return 0;
                    }
                    return n as usize;
                }
                _ => {}
            }
            if anyos_std::sys::uptime_ms().wrapping_sub(start) >= HEADER_RECV_TIMEOUT_MS {
                return 0;
            }
            anyos_std::process::sleep(RECV_POLL_MS);
        }
    }
}

/// Check if the response says "Connection: close".
fn response_says_close(headers: &str) -> bool {
    if let Some(val) = find_header_value(headers, "connection") {
        let lower = val.to_ascii_lowercase();
        lower.contains("close")
    } else {
        false
    }
}

/// Reject failed compressed transfers before returning the socket to the pool.
/// Preserve compatibility with servers that mislabel plain text.
fn decompress_body(raw: Vec<u8>, encoding: Option<&str>, timing: &mut RequestTiming) -> Option<Vec<u8>> {
    timing.cacheable_bytes = Some(raw.len());
    let Some(encoding) = encoding else { return Some(raw) };
    if encoding.eq_ignore_ascii_case("gzip") {
        if let Some(decoded) = deflate::decompress_gzip(&raw) {
            return Some(decoded);
        }
    } else if encoding.eq_ignore_ascii_case("deflate") {
        if let Some(decoded) =
            deflate::decompress_zlib(&raw).or_else(|| deflate::decompress_deflate(&raw))
        {
            return Some(decoded);
        }
    } else {
        return Some(raw);
    }
    timing.cacheable_bytes = None;
    anyos_std::println!("[http] decompression failed ({}B)", raw.len());
    (!raw.is_empty() && !raw.starts_with(&[0x1f, 0x8b]) && looks_like_text(&raw)).then_some(raw)
}

/// Undo the content coding of a whole file.
pub(crate) fn unpack(raw: Vec<u8>, headers: &str) -> Option<Vec<u8>> {
    decompress_body(raw, find_header_value(headers, "content-encoding"), &mut RequestTiming::default())
}

/// Heuristic: check if the first bytes look like valid text (ASCII/UTF-8)
/// rather than compressed binary data.
fn looks_like_text(data: &[u8]) -> bool {
    if data.is_empty() {
        return true;
    }
    let check_len = data.len().min(256);
    let mut non_text_count = 0u32;
    for &b in &data[..check_len] {
        // Allow printable ASCII, whitespace (tab, newline, carriage return)
        if b < 0x20 && b != b'\t' && b != b'\n' && b != b'\r' {
            non_text_count += 1;
        }
    }
    // If more than 10% of bytes are non-text control characters, it's binary.
    non_text_count * 10 < check_len as u32
}

// ---------------------------------------------------------------------------
// URL parsing
// ---------------------------------------------------------------------------

pub fn parse_url(s: &str) -> Result<Url, FetchError> {
    let (scheme, rest) = if starts_with_ignore_case(s, "https://") {
        ("https", &s[8..])
    } else if starts_with_ignore_case(s, "http://") {
        ("http", &s[7..])
    } else {
        ("http", s)
    };

    let (host_port, path) = target::split_authority(rest);

    let default_port: u16 = if scheme == "https" { 443 } else { 80 };

    let (host, port) = match host_port.find(':') {
        Some(idx) => {
            let port_str = &host_port[idx + 1..];
            let port = parse_u16(port_str).ok_or(FetchError::InvalidUrl)?;
            (&host_port[..idx], port)
        }
        None => (host_port, default_port),
    };

    if host.is_empty() {
        return Err(FetchError::InvalidUrl);
    }

    Ok(Url {
        scheme: String::from(scheme),
        host: String::from(host),
        port,
        path,
    })
}

/// Relative addresses of a document start from its `<base>`. Decisions about
/// its origin still use the address of the document itself.
pub fn document_base(page: &Url, dom: &libwebview::dom::Dom) -> Url {
    dom.base_url(&crate::ui::format_url(page)).and_then(|url| parse_url(&url).ok()).unwrap_or_else(|| clone_url(page))
}

pub fn resolve_url(base: &Url, relative: &str) -> Url {
    if relative.trim().is_empty() {
        let mut resolved = clone_url(base);
        if let Some(hash) = resolved.path.find('#') {
            resolved.path.truncate(hash);
        }
        return resolved;
    }

    if starts_with_ignore_case(relative, "http://") || starts_with_ignore_case(relative, "https://")
    {
        match parse_url(relative) {
            Ok(u) => return u,
            Err(_) => return clone_url(base),
        }
    }

    // Protocol-relative URL: //host/path → inherit scheme from base
    if relative.starts_with("//") {
        let rest = &relative[2..];
        let (host, path) = match rest.find('/') {
            Some(i) => (&rest[..i], &rest[i..]),
            None => (rest, "/"),
        };
        let port = if base.scheme == "https" { 443 } else { 80 };
        return Url {
            scheme: base.scheme.clone(),
            host: String::from(host),
            port,
            path: String::from(path),
        };
    }

    if relative.starts_with('#') {
        let mut path = base.path.clone();
        if let Some(hash) = path.find('#') {
            path.truncate(hash);
        }
        path.push_str(relative);
        return Url {
            scheme: base.scheme.clone(),
            host: base.host.clone(),
            port: base.port,
            path,
        };
    }

    if relative.starts_with('/') {
        return Url {
            scheme: base.scheme.clone(),
            host: base.host.clone(),
            port: base.port,
            path: String::from(relative),
        };
    }

    // Query strings and client-side routes (e.g. #/home) may contain
    // slashes, but they are never part of a resource's base directory.
    let path_only = base.path.split(['?', '#']).next().unwrap_or("/");
    if relative.starts_with('?') {
        let mut resolved = clone_url(base);
        resolved.path = alloc::format!("{}{}", path_only, relative);
        return resolved;
    }
    let base_dir = match path_only.rfind('/') {
        Some(i) => &path_only[..i + 1],
        None => "/",
    };
    let suffix_start = relative.find(['?', '#']).unwrap_or(relative.len());
    let (relative, suffix) = relative.split_at(suffix_start);

    let mut segments: Vec<&str> = Vec::new();
    for seg in base_dir.split('/') {
        if !seg.is_empty() {
            segments.push(seg);
        }
    }

    for seg in relative.split('/') {
        if seg == "." || seg.is_empty() {
            continue;
        } else if seg == ".." {
            segments.pop();
        } else {
            segments.push(seg);
        }
    }

    let mut path = String::from("/");
    for (i, seg) in segments.iter().enumerate() {
        path.push_str(seg);
        if i + 1 < segments.len() {
            path.push('/');
        }
    }

    if relative.ends_with('/') && !path.ends_with('/') {
        path.push('/');
    }

    path.push_str(suffix);
    Url {
        scheme: base.scheme.clone(),
        host: base.host.clone(),
        port: base.port,
        path,
    }
}

// ---------------------------------------------------------------------------
// HTTP fetch
// ---------------------------------------------------------------------------

pub fn fetch(
    url: &Url,
    cookies: &mut CookieJar,
    pool: &mut ConnPool,
) -> Result<Response, FetchError> {
    fetch_with_destination(url, cookies, pool, FetchDestination::Document)
}

/// XHR and fetch in document scripts use a separate credential-free jar.
/// Defer text conversion until the caller selects a response reader.
pub(crate) fn script_get(address: &str) -> Option<(u16, Vec<u8>)> {
    script_get_inner(address, false)
}

pub(crate) fn cached_script_get(address: &str) -> Option<(u16, Vec<u8>)> {
    script_get_inner(address, true)
}

fn script_key(url: &Url) -> String {
    let mut key = crate::ui::format_url(url);
    if let Some(fragment) = key.find('#') {
        key.truncate(fragment);
    }
    key
}

fn invalidate_script(key: &str) {
    acquire_global_pool();
    unsafe {
        SCRIPT_CACHE.invalidate(key);
        CLASSIC_CACHE.invalidate(key);
        FETCH_CACHE.invalidate(key);
    }
    release_global_pool();
}

fn script_get_inner(address: &str, allow_cache: bool) -> Option<(u16, Vec<u8>)> {
    let url = parse_url(address).ok()?;
    let key = script_key(&url);
    let mut epoch = 0;
    if allow_cache {
        let now = crate::net_worker::current_unix_secs();
        let now_ms = anyos_std::sys::uptime_ms();
        acquire_global_pool();
        epoch = unsafe { SCRIPT_CACHE.epoch() };
        let hit = unsafe { SCRIPT_CACHE.get(&key, now, now_ms) };
        release_global_pool();
        if let Some(text) = hit {
            return Some((200, text.as_bytes().to_vec()));
        }
    } else {
        invalidate_script(&key);
    }
    let mut pool = ConnPool::new();
    let result = fetch_with_destination(
        &url, &mut CookieJar::new(), &mut pool, FetchDestination::SameOriginGet,
    );
    pool.close_all();
    let response = result.ok()?;
    // The existing text cache can store a body only if the byte round-trip
    // is lossless. Keep binary responses out of the string cache.
    if allow_cache && response.status == 200 && response.timing.redirects == 0 {
        let now_ms = anyos_std::sys::uptime_ms();
        if let Some(entry) = core::str::from_utf8(&response.body).ok().and_then(|text|
            script_cache::Entry::new(
                &key, text, &response.headers, response.body.len(),
                crate::net_worker::current_unix_secs(), now_ms,
                now_ms.wrapping_sub(response.timing.start_ms),
            )
        ) {
            acquire_global_pool();
            unsafe { SCRIPT_CACHE.put_if_current(epoch, entry) };
            release_global_pool();
        }
    }
    Some((response.status, response.body))
}

pub fn fetch_with_destination(
    url: &Url,
    cookies: &mut CookieJar,
    pool: &mut ConnPool,
    destination: FetchDestination,
) -> Result<Response, FetchError> {
    fetch_inner(url, cookies, pool, destination, None, None)
}

/// One credential-free network hop for the shared Fetch/XHR bridge.
/// Never replay POST on a stale connection or forward script requests through a redirect.
pub(crate) fn script_request(
    request: &libwebview::js::ScriptRequest,
) -> Option<libwebview::js::ScriptResponse> {
    script_load(request, None)
}

pub(crate) fn stream_request(
    request: &libwebview::js::ScriptRequest,
    progress: &mut dyn FnMut(libwebview::js::ScriptResponse, &[u8]) -> bool,
) -> Option<libwebview::js::ScriptResponse> {
    script_load(request, Some(progress))
}

fn script_load(
    request: &libwebview::js::ScriptRequest,
    progress: Option<&mut dyn FnMut(libwebview::js::ScriptResponse, &[u8]) -> bool>,
) -> Option<libwebview::js::ScriptResponse> {
    let url = parse_url(&request.url).ok()?;
    // Only the engine marks classic script fetches. An author-specified
    // Accept header on fetch/XHR cannot opt in or reuse this response.
    let classic = request.destination == Destination::Script && request.method == "GET"
        && request.body.is_empty()
        && (request.cross_origin && !request.no_cors) == request.origin.is_some()
        && matches!(request.headers.as_slice(), [(name, value)]
            if name.eq_ignore_ascii_case("accept") && value == "text/javascript, application/javascript");
    let origin = request.origin.as_deref().unwrap_or(if request.cross_origin { script_cache::NO_CORS } else { "" });
    let key = script_key(&url);
    let mut epoch = 0;
    // Without cookies everyone gets the same answer.
    let personal = request.first_party.is_some() && from_same_site(request, &url);
    let fetched = request.allow_cache && request.destination == Destination::Page && !personal
        && request.method == "GET" && request.cross_origin && request.headers.is_empty();
    let cache = if fetched { core::ptr::addr_of_mut!(FETCH_CACHE) } else { core::ptr::addr_of_mut!(CLASSIC_CACHE) };
    if classic || fetched {
        let now = crate::net_worker::current_unix_secs();
        let now_ms = anyos_std::sys::uptime_ms();
        acquire_global_pool();
        epoch = unsafe { (*cache).epoch() };
        let hit = unsafe { (*cache).get_classic(&key, origin, now, now_ms) };
        release_global_pool();
        if let Some((text, headers)) = hit {
            return Some(script_response(200, &headers, text.as_bytes().to_vec()));
        }
    } else if request.method == "GET" && !request.cross_origin {
        // Explicit request headers bypass the default GET cache.
        invalidate_script(&key);
    }
    let mut pool = ConnPool::new();
    let result = fetch_inner(
        &url,
        &mut CookieJar::new(),
        &mut pool,
        FetchDestination::SameOriginGet,
        Some(request),
        progress,
    );
    pool.close_all();
    crate::problems::request(&request.method, result.as_ref().map(|response| response.status));
    if let Ok(response) = &result {
        crate::other_browser::answered(&request.referrer.document, &url, response.status);
    }
    let response = result.ok()?;
    if !matches!(request.method.as_str(), "GET" | "HEAD" | "OPTIONS") && (200..400).contains(&response.status) {
        invalidate_script(&key);
    }
    if (classic || fetched) && response.status == 200 {
        let now_ms = anyos_std::sys::uptime_ms();
        if let Some(entry) = response.timing.cacheable_bytes.and_then(|size| {
            let make = if fetched { script_cache::Entry::fetched } else { script_cache::Entry::classic };
            make(
                &key, origin, &response.body, &response.headers, size,
                crate::net_worker::current_unix_secs(), now_ms,
                now_ms.wrapping_sub(response.timing.start_ms),
            )
        }) {
            acquire_global_pool();
            unsafe { (*cache).put_if_current(epoch, entry) };
            release_global_pool();
        }
    }
    Some(script_response(response.status, &response.headers, response.body))
}

/// Whether the page that asks belongs to the site of `url`. Ports don't matter.
fn from_same_site(request: &libwebview::js::ScriptRequest, url: &Url) -> bool {
    request.origin.as_deref().and_then(|origin| parse_url(origin).ok()).is_some_and(|source| {
        source.scheme == url.scheme && libpublicsuffix::same_site(&source.host, &url.host)
    })
}

fn script_response(status: u16, raw: &str, body: Vec<u8>) -> libwebview::js::ScriptResponse {
    let status_text = String::from(parse_status_line(raw).1);
    let headers = raw.lines()
        .skip(1)
        .filter_map(|line| {
            let (key, value) = line.split_once(':')?;
            Some((key.trim().to_ascii_lowercase(), String::from(value.trim())))
        })
        .collect();
    libwebview::js::ScriptResponse { status, status_text, headers, body }
}

/// How long a failed attempt may have taken to be worth a second one.
const RETRY_WITHIN_MS: u32 = 3_000;
/// The same if the server took the request and stayed silent until
/// `HEADER_RECV_TIMEOUT_MS`. A new connection often works at once.
const RETRY_SILENT_WITHIN_MS: u32 = 8_000;

/// Fetch, once more if the connection failed before there was an answer. A
/// page never asks again for a script or a style sheet it did not get.
fn fetch_inner(
    url: &Url,
    cookies: &mut CookieJar,
    pool: &mut ConnPool,
    destination: FetchDestination,
    script: Option<&libwebview::js::ScriptRequest>,
    mut progress: Option<&mut dyn FnMut(libwebview::js::ScriptResponse, &[u8]) -> bool>,
) -> Result<Response, FetchError> {
    let _active = keepers::Active::new();
    let start = anyos_std::sys::uptime_ms();
    let mut answered = false;
    let streams = progress.is_some();
    let mut watch = |response: libwebview::js::ScriptResponse, body: &[u8]| {
        answered = true;
        progress.as_mut().is_none_or(|progress| progress(response, body))
    };
    let first = fetch_once(url, cookies, pool, destination, script, if streams { Some(&mut watch) } else { None });
    let lost = matches!(
        first,
        Err(FetchError::DnsFailure | FetchError::ConnectFailure | FetchError::SendFailure | FetchError::NoResponse)
    );
    let safe = script.is_none_or(|script| matches!(script.method.as_str(), "GET" | "HEAD" | "OPTIONS"));
    let limit = if matches!(first, Err(FetchError::NoResponse)) { RETRY_SILENT_WITHIN_MS } else { RETRY_WITHIN_MS };
    if !lost || !safe || answered || anyos_std::sys::uptime_ms().wrapping_sub(start) > limit {
        return first;
    }
    anyos_std::process::sleep(250);
    anyos_std::println!("[http] trying the request again");
    fetch_once(url, cookies, pool, destination, script, progress)
}

fn fetch_once(
    url: &Url,
    cookies: &mut CookieJar,
    pool: &mut ConnPool,
    destination: FetchDestination,
    script: Option<&libwebview::js::ScriptRequest>,
    mut progress: Option<&mut dyn FnMut(libwebview::js::ScriptResponse, &[u8]) -> bool>,
) -> Result<Response, FetchError> {
    let method = script.map_or("GET", |s| s.method.as_str());
    let mut current = clone_url(url);
    let mut timing = RequestTiming {
        start_ms: anyos_std::sys::uptime_ms(),
        ..RequestTiming::default()
    };

    let mut redirect_n = 0;
    let mut retry_body = false;
    while redirect_n < MAX_REDIRECTS {
        timing.redirects = redirect_n as u32;
        let is_https = current.scheme == "https";
        anyos_std::println!(
            "[http] {} {} hop={}",
            if is_https { "HTTPS" } else { "HTTP" },
            method,
            redirect_n
        );

        // 1. Get connection from pool or create fresh.
        let pooled = if retry_body {
            None
        } else {
            pool.take(&current.host, current.port, is_https, !matches!(method, "GET" | "HEAD" | "OPTIONS"))
        };
        let (mut sock, mut tls_handle, from_pool) =
            match pooled {
                Some(entry) => {
                    anyos_std::println!("[http] reusing connection");
                    (entry.sock, entry.tls_handle, true)
                }
                None => {
                    let (sock, tls_handle) =
                        connect_fresh(pool, &current.host, current.port, is_https, &mut timing)?;
                    (sock, tls_handle, false)
                }
            };
        timing.reused_connection = timing.reused_connection || from_pool;
        pool.reached(1);

        // 2. Build and send the request.
        let body = script.filter(|_| !matches!(method, "GET" | "HEAD" | "OPTIONS")).map(|s| (s.body.as_slice(), None));
        let request = build_request_with_method(
            &current, method, body, cookies, destination, script, retry_body,
            script.map_or(&pool.referrer, |script| &script.referrer),
        );
        let send_start = anyos_std::sys::uptime_ms();
        let mut send_ok = send_data(sock, tls_handle, &request);
        timing.send_ms = timing
            .send_ms
            .wrapping_add(anyos_std::sys::uptime_ms().wrapping_sub(send_start));
        let mut retried_stale_pool = false;

        // Retry on stale pooled connection.
        if !send_ok && from_pool && matches!(method, "GET" | "HEAD" | "OPTIONS") {
            close_conn(sock, tls_handle);
            let (new_sock, new_tls_handle) =
                connect_fresh(pool, &current.host, current.port, is_https, &mut timing)?;
            sock = new_sock;
            tls_handle = new_tls_handle;
            let retry_send_start = anyos_std::sys::uptime_ms();
            send_ok = send_data(sock, tls_handle, &request);
            timing.send_ms = timing
                .send_ms
                .wrapping_add(anyos_std::sys::uptime_ms().wrapping_sub(retry_send_start));
        }
        if !send_ok {
            anyos_std::println!("[http] send failed");
            close_conn(sock, tls_handle);
            return Err(FetchError::SendFailure);
        }

        // 3. Receive headers.
        let mut response_buf: Vec<u8> = Vec::new();
        let mut recv_buf = [0u8; RECV_BUF_SIZE];
        let header_end;
        let header_wait_start = anyos_std::sys::uptime_ms();

        loop {
            let n = recv_some(sock, tls_handle, &mut recv_buf);
            if n == 0 {
                if from_pool && !retried_stale_pool && response_buf.is_empty() && matches!(method, "GET" | "HEAD" | "OPTIONS") {
                    anyos_std::println!("[http] pooled connection stale while waiting");
                    close_conn(sock, tls_handle);
                    let (new_sock, new_tls_handle) =
                        connect_fresh(pool, &current.host, current.port, is_https, &mut timing)?;
                    sock = new_sock;
                    tls_handle = new_tls_handle;
                    retried_stale_pool = true;
                    let retry_send_start = anyos_std::sys::uptime_ms();
                    if !send_data(sock, tls_handle, &request) {
                        close_conn(sock, tls_handle);
                        return Err(FetchError::SendFailure);
                    }
                    timing.send_ms = timing
                        .send_ms
                        .wrapping_add(anyos_std::sys::uptime_ms().wrapping_sub(retry_send_start));
                    continue;
                }
                anyos_std::println!("[http] recv failed (buf={}B)", response_buf.len());
                close_conn(sock, tls_handle);
                return Err(FetchError::NoResponse);
            }
            response_buf.extend_from_slice(&recv_buf[..n]);

            if let Some(end) = find_header_end(&response_buf) {
                header_end = end;
                break;
            }
            if response_buf.len() > MAX_HEADER_SIZE {
                anyos_std::println!("[http] headers too large ({}B)", response_buf.len());
                close_conn(sock, tls_handle);
                return Err(FetchError::NoResponse);
            }
        }
        timing.wait_ms = timing
            .wait_ms
            .wrapping_add(anyos_std::sys::uptime_ms().wrapping_sub(header_wait_start));
        pool.reached(2);

        // 4. Parse status + headers.
        let header_str = core::str::from_utf8(&response_buf[..header_end]).unwrap_or("");
        let (status, _reason) = parse_status_line(header_str);
        let headers = String::from(header_str);
        anyos_std::println!("[http] HTTP {}", status);

        if destination != FetchDestination::SameOriginGet {
            cookies.store_from_headers(header_str, &current);
        } else if let Some(request) = script.filter(|r| r.destination == Destination::Page) {
            if let Some(first_party) = &request.first_party {
                first_party.response(&request.url, header_str);
            }
        }

        // 5. Handle redirects — close connection, don't pool.
        if is_redirect(status) {
            close_conn(sock, tls_handle);
            if script.is_some() {
                // The engine decides whether a script may follow.
                timing.fetch_done_ms = anyos_std::sys::uptime_ms();
                return Ok(Response {
                    status,
                    headers,
                    body: Vec::new(),
                    final_url: Some(clone_url(&current)),
                    transfer: None,
                    timing: RequestTiming { response_status: status, ..timing },
                });
            }
            if let Some(location) = find_header_value(header_str, "location") {
                current = resolve_url(&current, location);
                timing.left_origin |= !same_origin(&current, url);
                if destination == FetchDestination::SameOriginGet
                    && (url.scheme != current.scheme
                        || !url.host.eq_ignore_ascii_case(&current.host)
                        || url.port != current.port
                        || current.path.bytes().any(|b| b.is_ascii_control() || matches!(b, b' ' | b'\\')))
                {
                    return Err(FetchError::InvalidUrl);
                }
                redirect_n += 1;
                continue;
            }
            timing.fetch_done_ms = anyos_std::sys::uptime_ms();
            return Ok(Response {
                status,
                headers,
                body: Vec::new(),
                final_url: Some(clone_url(&current)),
                transfer: None,
                timing: RequestTiming { response_status: status, ..timing },
            });
        }

        let mut rest = response_buf.split_off(header_end);
        if destination == FetchDestination::Document && script.is_none() {
            if let Some(file) = hand_over(pool.files, status, &headers, &mut rest, sock, tls_handle) {
                timing.fetch_done_ms = anyos_std::sys::uptime_ms();
                return Ok(Response {
                    status,
                    headers,
                    body: Vec::new(),
                    final_url: Some(clone_url(&current)),
                    transfer: Some(file),
                    timing: RequestTiming { response_status: status, ..timing },
                });
            }
        }
        let header_str = headers.as_str();

        // Only publish validated prefixes of unencoded successful responses.
        // Never retry after publishing a prefix, even if the tail fails.
        let streamable = progress.is_some()
            && find_header_value(header_str, "content-encoding").is_none()
            && (find_header_value(header_str, "transfer-encoding").is_some()
                || find_header_value(header_str, "content-length").is_some());
        let mut partial_len = None;
        if streamable && status == 206 && method == "GET" {
            if let Some((_, range)) = script.and_then(|s| s.headers.iter()
                .find(|(k, v)| k == "range" && v.starts_with("bytes=")
                    && !v.starts_with("bytes=-") && !v.contains(',')))
            {
                partial_len = partial::length(range, header_str);
                if partial_len.is_none() {
                    close_conn(sock, tls_handle);
                    return Err(FetchError::NoResponse);
                }
            }
        }
        let report_prefix = streamable && (status == 200 || partial_len.is_some());
        // Coalesce small reads while delivering the first prefix immediately.
        let mut reported = 0;
        let mut last_report = 0;
        let mut report = |bytes: &[u8]| {
            let now = anyos_std::sys::uptime_ms();
            if reported != 0 && bytes.len() - reported < 16384 && now.wrapping_sub(last_report) < 16 {
                return true;
            }
            last_report = now;
            reported = bytes.len();
            if let Some(callback) = progress.as_mut() {
                return callback(script_response(status, header_str, Vec::new()), bytes);
            }
            true
        };
        // 6. Read body (chunked or content-length or until close).
        let Some((body, reusable)) = read_response_body(
            sock, tls_handle, &current, header_str, &rest,
            matches!(status, 204 | 304) || method == "HEAD", &mut timing,
            if report_prefix { Some(&mut report) } else { None }, partial_len,
        ) else {
            close_conn(sock, tls_handle);
            // Recover truncated dependencies on a fresh socket too. Only
            // retry a full GET once. A POST may already have taken effect.
            let range = script.is_some_and(|s| s.headers.iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("range")));
            if !report_prefix && !retry_body && method == "GET" && status == 200
                && !range && matches!(destination, FetchDestination::Document
                    | FetchDestination::Script | FetchDestination::Style
                    | FetchDestination::SameOriginGet)
            {
                retry_body = true;
                anyos_std::println!("[http] incomplete GET, retrying without compression");
                continue;
            }
            anyos_std::println!("[http] rejecting incomplete {} response (status {})", method, status);
            return Err(FetchError::NoResponse);
        };
        if partial_len.is_some_and(|len| body.len() != len) {
            close_conn(sock, tls_handle);
            return Err(FetchError::NoResponse);
        }
        if reusable {
            pool.put(
                current.host.clone(),
                current.port,
                sock,
                is_https,
                tls_handle,
            );
        } else {
            close_conn(sock, tls_handle);
        }

        timing.fetch_done_ms = anyos_std::sys::uptime_ms();
        if retry_body {
            // The retry negotiated identity rather than the original encoding.
            timing.cacheable_bytes = None;
        }

        return Ok(Response {
            status,
            headers,
            body,
            final_url: Some(clone_url(&current)),
            transfer: None,
            timing: RequestTiming { response_status: status, ..timing },
        });
    }

    anyos_std::println!("[http] too many redirects");
    Err(FetchError::TooManyRedirects)
}

/// What a form sends.
#[derive(Clone)]
pub struct Posted {
    pub body: Vec<u8>,
    pub content_type: String,
}

/// Send a form and fetch the page that answers it.
pub fn fetch_post(
    url: &Url,
    posted: &Posted,
    cookies: &mut CookieJar,
    pool: &mut ConnPool,
) -> Result<Response, FetchError> {
    let _active = keepers::Active::new();
    let mut current = clone_url(url);
    let mut timing = RequestTiming {
        start_ms: anyos_std::sys::uptime_ms(),
        ..RequestTiming::default()
    };

    for redirect_n in 0..MAX_REDIRECTS {
        timing.redirects = redirect_n as u32;
        let is_https = current.scheme == "https";
        anyos_std::println!(
            "[http] {} {} hop={}",
            if is_https { "HTTPS" } else { "HTTP" },
            if redirect_n == 0 { "POST" } else { "GET" },
            redirect_n
        );

        // 1. Get connection from pool or create fresh.
        let (mut sock, mut tls_handle, from_pool) =
            match pool.take(&current.host, current.port, is_https, redirect_n == 0) {
                Some(entry) => {
                    anyos_std::println!("[http] reusing connection");
                    (entry.sock, entry.tls_handle, true)
                }
                None => {
                    let (sock, tls_handle) =
                        connect_fresh(pool, &current.host, current.port, is_https, &mut timing)?;
                    (sock, tls_handle, false)
                }
            };
        timing.reused_connection = timing.reused_connection || from_pool;
        pool.reached(1);

        // Use POST on first request, but follow redirects as GET.
        let request = if redirect_n == 0 {
            build_post_request(&current, posted, cookies)
        } else {
            build_request(&current, cookies, FetchDestination::Document)
        };

        let send_start = anyos_std::sys::uptime_ms();
        let mut send_ok = send_data(sock, tls_handle, &request);
        timing.send_ms = timing
            .send_ms
            .wrapping_add(anyos_std::sys::uptime_ms().wrapping_sub(send_start));

        // Only a redirected GET can be replayed after an ambiguous send failure.
        if !send_ok && from_pool && redirect_n != 0 {
            close_conn(sock, tls_handle);
            let (new_sock, new_tls_handle) =
                connect_fresh(pool, &current.host, current.port, is_https, &mut timing)?;
            sock = new_sock;
            tls_handle = new_tls_handle;
            let retry_send_start = anyos_std::sys::uptime_ms();
            send_ok = send_data(sock, tls_handle, &request);
            timing.send_ms = timing
                .send_ms
                .wrapping_add(anyos_std::sys::uptime_ms().wrapping_sub(retry_send_start));
        }
        if !send_ok {
            close_conn(sock, tls_handle);
            return Err(FetchError::SendFailure);
        }

        let mut response_buf: Vec<u8> = Vec::new();
        let mut recv_buf = [0u8; RECV_BUF_SIZE];
        let header_end;
        let header_wait_start = anyos_std::sys::uptime_ms();

        loop {
            let n = recv_some(sock, tls_handle, &mut recv_buf);
            if n == 0 {
                close_conn(sock, tls_handle);
                return Err(FetchError::NoResponse);
            }
            response_buf.extend_from_slice(&recv_buf[..n]);
            if let Some(end) = find_header_end(&response_buf) {
                header_end = end;
                break;
            }
            if response_buf.len() > MAX_HEADER_SIZE {
                close_conn(sock, tls_handle);
                return Err(FetchError::NoResponse);
            }
        }
        timing.wait_ms = timing
            .wait_ms
            .wrapping_add(anyos_std::sys::uptime_ms().wrapping_sub(header_wait_start));
        pool.reached(2);

        let header_str = core::str::from_utf8(&response_buf[..header_end]).unwrap_or("");
        let (status, _reason) = parse_status_line(header_str);
        let headers = String::from(header_str);
        anyos_std::println!("[http] HTTP {}", status);

        cookies.store_from_headers(header_str, &current);

        if (200..400).contains(&status) {
            invalidate_script(&script_key(&current));
        }
        if is_redirect(status) {
            close_conn(sock, tls_handle);
            if let Some(location) = find_header_value(header_str, "location") {
                current = resolve_url(&current, location);
                continue;
            }
            timing.fetch_done_ms = anyos_std::sys::uptime_ms();
            return Ok(Response {
                status,
                headers,
                body: Vec::new(),
                final_url: Some(clone_url(&current)),
                transfer: None,
                timing: RequestTiming { response_status: status, ..timing },
            });
        }

        let mut rest = response_buf.split_off(header_end);
        if let Some(file) = hand_over(pool.files, status, &headers, &mut rest, sock, tls_handle) {
            timing.fetch_done_ms = anyos_std::sys::uptime_ms();
            return Ok(Response {
                status,
                headers,
                body: Vec::new(),
                final_url: Some(clone_url(&current)),
                transfer: Some(file),
                timing: RequestTiming { response_status: status, ..timing },
            });
        }
        let Some((body, reusable)) = read_response_body(
            sock, tls_handle, &current, &headers, &rest,
            matches!(status, 204 | 304), &mut timing, None, None,
        ) else {
            close_conn(sock, tls_handle);
            anyos_std::println!("[http] rejecting incomplete form response");
            return Err(FetchError::NoResponse);
        };
        if reusable {
            pool.put(
                current.host.clone(),
                current.port,
                sock,
                is_https,
                tls_handle,
            );
        } else {
            close_conn(sock, tls_handle);
        }

        timing.fetch_done_ms = anyos_std::sys::uptime_ms();
        return Ok(Response {
            status,
            headers,
            body,
            final_url: Some(clone_url(&current)),
            transfer: None,
            timing: RequestTiming { response_status: status, ..timing },
        });
    }

    Err(FetchError::TooManyRedirects)
}

// ---------------------------------------------------------------------------
// Body reading
// ---------------------------------------------------------------------------

/// Read and validate a complete message before releasing its socket to the pool.
/// The returned flag is true only for self-delimited, persistent responses.
fn read_response_body(
    sock: u32,
    tls_handle: Option<crate::tls::TlsHandle>,
    url: &Url,
    headers: &str,
    trailing: &[u8],
    no_body: bool,
    timing: &mut RequestTiming,
    progress: Option<&mut dyn FnMut(&[u8]) -> bool>,
    partial_len: Option<usize>,
) -> Option<(Vec<u8>, bool)> {
    if no_body {
        return Some((Vec::new(), trailing.is_empty() && !response_says_close(headers)));
    }
    // This decoder only supports a single chunked coding. Do not ignore
    // other codings specified on additional Transfer-Encoding lines.
    let mut chunked = false;
    for (name, value) in headers.lines().filter_map(|line| line.split_once(':')) {
        if name.eq_ignore_ascii_case("transfer-encoding") {
            if chunked || !value.trim().eq_ignore_ascii_case("chunked") {
                return None;
            }
            chunked = true;
        }
    }
    let length = if progress.is_some() {
        // Do not publish bytes with conflicting or malformed framing.
        let mut declared = None;
        for (name, value) in headers.lines().filter_map(|line| line.split_once(':')) {
            if name.eq_ignore_ascii_case("content-length") {
                if chunked {
                    return None;
                }
                for n in value.split(',').map(str::trim) {
                    if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
                        return None;
                    }
                    let n = n.parse::<u32>().ok()?;
                    if declared.is_some_and(|other| other != n) || n as usize > MAX_STREAM_BODY {
                        return None;
                    }
                    declared = Some(n);
                }
            }
        }
        declared
    } else {
        parse_content_length(headers)
    };
    let start = anyos_std::sys::uptime_ms();
    let raw = if chunked {
        read_chunked_body(sock, tls_handle, trailing, progress, partial_len.unwrap_or(MAX_STREAM_BODY))
    } else if let Some(report) = progress {
        read_fixed_stream(sock, tls_handle, trailing, length? as usize, report)
    } else {
        let bytes = if let Some(handle) = tls_handle {
            read_body_tls(handle, trailing, length)
        } else {
            read_body(sock, trailing, length)
        };
        length.map_or(true, |n| n as usize == bytes.len()).then_some(bytes)
    };
    let decode_start = anyos_std::sys::uptime_ms();
    timing.body_ms = timing.body_ms.wrapping_add(decode_start.wrapping_sub(start));
    let raw = raw.or_else(|| {
        anyos_std::println!("[http] incomplete body: chunked={} declared={:?}", chunked, length);
        None
    })?;
    if should_log_body_details(url) {
        anyos_std::println!("[http] body read done: raw={}B", raw.len());
    }
    let body = decompress_body(raw, find_header_value(headers, "content-encoding"), timing);
    timing.decode_ms = timing
        .decode_ms
        .wrapping_add(anyos_std::sys::uptime_ms().wrapping_sub(decode_start));
    Some((body?, (chunked || length.is_some()) && !response_says_close(headers)))
}

const MAX_STREAM_BODY: usize = 64 << 20;

/// The server may send the first bytes together with the headers. Pass them
/// on before blocking for more, and require the entire body for completion.
fn read_fixed_stream(
    sock: u32,
    tls_handle: Option<crate::tls::TlsHandle>,
    initial: &[u8],
    length: usize,
    report: &mut dyn FnMut(&[u8]) -> bool,
) -> Option<Vec<u8>> {
    if initial.len() > length {
        return None;
    }
    let mut body = Vec::with_capacity(length.min(65536));
    body.extend_from_slice(initial);
    let mut buf = [0; RECV_BUF_SIZE];
    let mut retries = 0;
    loop {
        if !body.is_empty() && !report(&body) {
            return None;
        }
        if body.len() == length {
            return Some(body);
        }
        loop {
            let n = recv_some(sock, tls_handle, &mut buf);
            if n > 0 {
                if n > length - body.len() {
                    return None;
                }
                body.extend_from_slice(&buf[..n]);
                retries = 0;
                break;
            }
            // Match the transient TLS timeout tolerance of read_body_tls.
            if tls_handle.is_none() || retries == 3 {
                return None;
            }
            retries += 1;
            anyos_std::process::sleep(50);
        }
    }
}

fn read_body(sock: u32, initial: &[u8], content_length: Option<u32>) -> Vec<u8> {
    // Pre-allocate full body size if Content-Length is known.
    let capacity = content_length
        .map(|cl| (cl as usize).min(32 * 1024 * 1024))
        .unwrap_or(65536);
    let mut body: Vec<u8> = Vec::with_capacity(capacity);
    body.extend_from_slice(initial);

    let mut recv_buf = [0u8; RECV_BUF_SIZE];
    loop {
        if let Some(cl) = content_length {
            if body.len() >= cl as usize {
                break;
            }
        }
        let n = net::tcp_recv(sock, &mut recv_buf);
        if n == 0 || n == u32::MAX {
            break;
        }
        body.extend_from_slice(&recv_buf[..n as usize]);
    }
    body
}

fn read_body_tls(
    tls_handle: crate::tls::TlsHandle,
    initial: &[u8],
    content_length: Option<u32>,
) -> Vec<u8> {
    let capacity = content_length
        .map(|cl| (cl as usize).min(32 * 1024 * 1024))
        .unwrap_or(65536);
    let mut body: Vec<u8> = Vec::with_capacity(capacity);
    body.extend_from_slice(initial);

    let mut recv_buf = [0u8; RECV_BUF_SIZE];
    let mut zero_count: u32 = 0;
    loop {
        if let Some(cl) = content_length {
            if body.len() >= cl as usize {
                break;
            }
        }
        let n = crate::tls::recv(tls_handle, &mut recv_buf);
        if n > 0 {
            body.extend_from_slice(&recv_buf[..n as usize]);
            zero_count = 0;
        } else {
            // n <= 0: TLS layer returned error or EOF.  If we know the
            // expected Content-Length and haven't reached it yet, retry
            // briefly — the BearSSL low_read may have given up on a
            // transient TCP timeout.
            if let Some(cl) = content_length {
                if body.len() < cl as usize && zero_count < 3 {
                    zero_count += 1;
                    anyos_std::process::sleep(50);
                    continue;
                }
            }
            break;
        }
    }
    body
}

/// A short read is not a valid end of a chunked response. Consume trailers
/// through the empty line before allowing another request on this connection.
fn read_chunked_body(
    sock: u32,
    tls_handle: Option<crate::tls::TlsHandle>,
    initial: &[u8],
    mut progress: Option<&mut dyn FnMut(&[u8]) -> bool>,
    limit: usize,
) -> Option<Vec<u8>> {
    let mut buf = initial.to_vec();
    let mut cursor = 0;
    let mut body = Vec::with_capacity(65536);
    let mut recv_buf = [0u8; RECV_BUF_SIZE];
    let mut more = |buf: &mut Vec<u8>| {
        let n = recv_some(sock, tls_handle, &mut recv_buf);
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&recv_buf[..n]);
        Some(())
    };

    let mut trailers = false;
    loop {
        if cursor > 65536 {
            buf.drain(..cursor);
            cursor = 0;
        }
        let end = loop {
            if let Some(n) = find_crlf(&buf[cursor..]) {
                break cursor + n;
            }
            if buf.len() - cursor > 8192 {
                return None;
            }
            more(&mut buf)?;
        };
        let line = &buf[cursor..end];
        cursor = end + 2;
        if trailers {
            if line.is_empty() {
                return (cursor == buf.len()).then_some(body);
            }
            continue;
        }
        let size = core::str::from_utf8(line.split(|&b| b == b';').next()?).ok()?.trim();
        let len = usize::from_str_radix(size, 16).ok()?;
        if len == 0 {
            trailers = true;
            continue;
        }
        // Cap deferred storage before receiving a declared chunk. The
        // decoder and the JS-visible MediaSource also cap stores at 64 MiB.
        if progress.is_some() && body.len().checked_add(len)? > limit {
            return None;
        }
        let end = cursor.checked_add(len)?;
        let next = end.checked_add(2)?;
        while buf.len() < next {
            more(&mut buf)?;
        }
        if &buf[end..next] != b"\r\n" {
            return None;
        }
        body.extend_from_slice(&buf[cursor..end]);
        if let Some(report) = progress.as_mut() {
            if !report(&body) {
                return None;
            }
        }
        cursor = next;
    }
}

fn find_crlf(data: &[u8]) -> Option<usize> {
    if data.len() < 2 {
        return None;
    }
    for i in 0..data.len() - 1 {
        if data[i] == b'\r' && data[i + 1] == b'\n' {
            return Some(i);
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Internal helpers
// ---------------------------------------------------------------------------

fn resolve_host(host: &str) -> Option<[u8; 4]> {
    if let Some(ip) = parse_ip(host) {
        return Some(ip);
    }
    let mut resolved = [0u8; 4];
    if net::dns(host, &mut resolved) == 0 {
        Some(resolved)
    } else {
        None
    }
}

fn find_header_end(data: &[u8]) -> Option<usize> {
    if data.len() < 4 {
        return None;
    }
    for i in 0..data.len() - 3 {
        if data[i] == b'\r' && data[i + 1] == b'\n' && data[i + 2] == b'\r' && data[i + 3] == b'\n'
        {
            return Some(i + 4);
        }
    }
    None
}

fn parse_status_line(header: &str) -> (u16, &str) {
    let first_line = match header.find('\r') {
        Some(i) => &header[..i],
        None => match header.find('\n') {
            Some(i) => &header[..i],
            None => header,
        },
    };
    let mut parts = first_line.splitn(3, ' ');
    let _version = parts.next().unwrap_or("");
    let code_str = parts.next().unwrap_or("0");
    let reason = parts.next().unwrap_or("Unknown");
    let code = parse_u16(&code_str[..code_str.len().min(3)]).unwrap_or(0);
    (code, reason)
}

pub fn find_header_value<'a>(headers: &'a str, name: &str) -> Option<&'a str> {
    for line in headers.split('\n') {
        let line = line.trim_end_matches('\r');
        if line.len() > name.len() + 1 && starts_with_ignore_case(line, name) {
            let rest = &line[name.len()..];
            if rest.starts_with(':') {
                let val = rest[1..].trim_start();
                return Some(val);
            }
        }
    }
    None
}

fn parse_content_length(headers: &str) -> Option<u32> {
    let val = find_header_value(headers, "content-length")?;
    parse_u32(val)
}

fn build_request(url: &Url, cookies: &CookieJar, destination: FetchDestination) -> Vec<u8> {
    build_request_with_method(url, "GET", None, cookies, destination, None, false, &Default::default())
}

fn build_post_request(url: &Url, posted: &Posted, cookies: &CookieJar) -> Vec<u8> {
    build_request_with_method(
        url,
        "POST",
        Some((&posted.body, Some(&posted.content_type))),
        cookies,
        FetchDestination::Document,
        None,
        false,
        &Default::default(),
    )
}

fn build_request_with_method(
    url: &Url,
    method: &str,
    // With the type of a form. A script names its own among the headers.
    body: Option<(&[u8], Option<&str>)>,
    cookies: &CookieJar,
    destination: FetchDestination,
    script: Option<&libwebview::js::ScriptRequest>,
    identity: bool,
    referrer: &libwebview::js::Referrer,
) -> Vec<u8> {
    let target = crate::ui::format_url(url);
    let mut req = String::new();
    req.push_str(method);
    req.push(' ');
    req.push_str(target::request_target(&url.path));
    req.push_str(" HTTP/1.1\r\nHost: ");
    req.push_str(&url.host);
    if (url.scheme == "http" && url.port != 80) || (url.scheme == "https" && url.port != 443) {
        req.push(':');
        push_u32(&mut req, url.port as u32);
    }
    req.push_str("\r\nUser-Agent: ");
    req.push_str(libwebview::USER_AGENT);
    let supplied = |name| script.is_some_and(|s| s.headers.iter().any(|(k, _)| k == name));
    if !supplied("accept") {
        req.push_str("\r\nAccept: ");
        req.push_str(destination.accept_header());
    }
    if !supplied("accept-language") {
        req.push_str("\r\nAccept-Language: de-DE,de;q=0.9,en-US;q=0.8,en;q=0.7");
    }
    // Range offsets refer to the unencoded representation.
    req.push_str(if identity || supplied("range") {
        "\r\nAccept-Encoding: identity"
    } else {
        "\r\nAccept-Encoding: gzip, deflate"
    });
    if destination == FetchDestination::Document {
        req.push_str("\r\nUpgrade-Insecure-Requests: 1");
    }
    req.push_str("\r\nSec-Fetch-Dest: ");
    req.push_str(script.map_or(destination.sec_fetch_dest(), |script| script.destination.header()));
    req.push_str("\r\nSec-Fetch-Mode: ");
    if let Some(script) = script {
        req.push_str(if script.no_cors { "no-cors" } else { "cors" });
        req.push_str("\r\nSec-Fetch-Site: ");
        req.push_str(if !script.cross_origin {
            "same-origin"
        } else if from_same_site(script, url) {
            "same-site"
        } else {
            "cross-site"
        });
        if let Some(origin) = &script.origin {
            req.push_str("\r\nOrigin: ");
            req.push_str(origin);
        }
        for (name, value) in &script.headers {
            req.push_str("\r\n");
            req.push_str(name);
            req.push_str(": ");
            req.push_str(value);
        }
    } else {
        req.push_str(destination.sec_fetch_mode());
        req.push_str("\r\nSec-Fetch-Site: ");
        req.push_str(referrer.relation(&target));
    }
    if let Some(value) = referrer.header(&target) {
        req.push_str("\r\nReferer: ");
        req.push_str(&value);
    }
    if destination == FetchDestination::Document {
        req.push_str("\r\nSec-Fetch-User: ?1");
    }
    req.push_str("\r\nConnection: keep-alive");

    if let Some((body, content_type)) = body {
        if let Some(content_type) = content_type {
            req.push_str("\r\nContent-Type: ");
            req.push_str(content_type);
        }
        req.push_str("\r\nContent-Length: ");
        push_u32(&mut req, body.len() as u32);
    }

    // Append cookies
    let is_secure = url.scheme == "https";
    let header = if let Some(request) = script {
        request.first_party.as_ref()
            .filter(|_| request.destination == Destination::Page)
            .and_then(|jar| jar.request(&request.url))
    } else if destination == FetchDestination::Document {
        cookies.navigation_header(url, method)
    } else {
        cookies.cookie_header(&url.host, target::request_target(&url.path), is_secure)
    };
    if let Some(cookie_val) = header {
        req.push_str("\r\nCookie: ");
        req.push_str(&cookie_val);
    }

    req.push_str("\r\n\r\n");

    let mut req = req.into_bytes();
    if let Some((body, _)) = body {
        req.extend_from_slice(body);
    }

    req
}

fn is_redirect(status: u16) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308)
}

pub fn clone_url(url: &Url) -> Url {
    Url {
        scheme: url.scheme.clone(),
        host: url.host.clone(),
        port: url.port,
        path: url.path.clone(),
    }
}

// ---------------------------------------------------------------------------
// Numeric / string helpers
// ---------------------------------------------------------------------------

fn parse_u16(s: &str) -> Option<u16> {
    let mut val: u32 = 0;
    if s.is_empty() {
        return None;
    }
    for b in s.bytes() {
        match b {
            b'0'..=b'9' => {
                val = val * 10 + (b - b'0') as u32;
                if val > 65535 {
                    return None;
                }
            }
            _ => return None,
        }
    }
    Some(val as u16)
}

fn parse_u32(s: &str) -> Option<u32> {
    let mut val: u32 = 0;
    if s.is_empty() {
        return None;
    }
    for b in s.bytes() {
        match b {
            b'0'..=b'9' => {
                val = val.checked_mul(10)?.checked_add((b - b'0') as u32)?;
            }
            b'\r' | b'\n' | b' ' => break,
            _ => return None,
        }
    }
    Some(val)
}

fn parse_ip(s: &str) -> Option<[u8; 4]> {
    let mut parts = [0u8; 4];
    let mut idx = 0;
    let mut num: u32 = 0;
    let mut has_digit = false;
    for b in s.bytes() {
        match b {
            b'0'..=b'9' => {
                num = num * 10 + (b - b'0') as u32;
                if num > 255 {
                    return None;
                }
                has_digit = true;
            }
            b'.' => {
                if !has_digit || idx >= 3 {
                    return None;
                }
                parts[idx] = num as u8;
                idx += 1;
                num = 0;
                has_digit = false;
            }
            _ => return None,
        }
    }
    if !has_digit || idx != 3 {
        return None;
    }
    parts[3] = num as u8;
    Some(parts)
}

fn ascii_lower(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' {
        b + 32
    } else {
        b
    }
}

fn starts_with_ignore_case(s: &str, prefix: &str) -> bool {
    if s.len() < prefix.len() {
        return false;
    }
    let sb = s.as_bytes();
    let pb = prefix.as_bytes();
    for i in 0..pb.len() {
        if ascii_lower(sb[i]) != ascii_lower(pb[i]) {
            return false;
        }
    }
    true
}

pub fn push_u32(s: &mut String, val: u32) {
    if val >= 10 {
        push_u32(s, val / 10);
    }
    s.push((b'0' + (val % 10) as u8) as char);
}
