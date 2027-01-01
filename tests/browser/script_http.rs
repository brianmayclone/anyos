//! cargo +stable test --manifest-path tests/browser/Cargo.toml --target x86_64-unknown-linux-gnu --test script_http
//! Loopback integration of Surf's actual credential-free GET, including redirects.
#![allow(dead_code, static_mut_refs)]
extern crate alloc;
extern crate self as anyos_std;
pub const USER_AGENT: &str = "Surf";
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

#[path = "../../apps/surf/src/http.rs"]
mod http;
#[path = "../../apps/surf/src/page_numbers.rs"]
mod page_numbers;
#[path = "../../apps/surf/src/plain_document.rs"]
mod plain_document;
#[path = "../../apps/surf/src/local_address.rs"]
mod local_address;
#[path = "../../apps/surf/src/address.rs"]
mod address;
// The loopback harness has no diagnostics log or browser window to notify.
mod problems {
    pub fn request(_: &str, _: Result<u16, &crate::http::FetchError>) {}
}
mod other_browser {
    pub fn answered(_: &str, _: &crate::http::Url, _: u16) {}
}
mod event_source {
    pub enum Notice {
        Headers { url: super::http::Url, headers: String },
        Open,
        Data(Vec<u8>),
    }
}

#[macro_export]
macro_rules! println {
    ($($arg:tt)*) => { let _ = format_args!($($arg)*); };
}
mod net_worker {
    pub fn current_unix_secs() -> u32 {
        crate::http::days_from_civil(2026, 12, 16) as u32 * 86400 + 36000
    }
}
mod sys {
    pub fn uptime_ms() -> u32 {
        static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        START
            .get_or_init(std::time::Instant::now)
            .elapsed()
            .as_millis() as u32
    }
}
mod ui {
    pub fn format_url(url: &crate::http::Url) -> String {
        format!("{}://{}:{}{}", url.scheme, url.host, url.port, url.path)
    }
}
mod resources {
    pub fn decode_http_body(body: &[u8], _: &str) -> String {
        String::from_utf8(body.to_vec()).unwrap()
    }
}
mod process {
    pub fn sleep(ms: u32) {
        std::thread::sleep(std::time::Duration::from_millis(ms as u64))
    }
    pub fn getpid() -> u32 {
        1
    }
}
mod net {
    use std::{
        io::{Read, Write},
        net::TcpStream,
        sync::Mutex,
    };
    static SOCKET: Mutex<Option<TcpStream>> = Mutex::new(None);
    pub fn dns(name: &str, ip: &mut [u8; 4]) -> u32 {
        assert!(name.ends_with(".test"));
        *ip = [127, 0, 0, 1];
        0
    }
    pub fn tcp_connect(ip: &[u8; 4], port: u16, _: u32) -> u32 {
        let Ok(sock) = TcpStream::connect((std::net::Ipv4Addr::from(*ip), port)) else { return u32::MAX };
        sock.set_read_timeout(Some(std::time::Duration::from_secs(2)))
            .unwrap();
        *SOCKET.lock().unwrap() = Some(sock);
        1
    }
    pub fn tcp_send(_: u32, buf: &[u8]) -> u32 {
        SOCKET
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .write_all(buf)
            .unwrap();
        buf.len() as u32
    }
    pub fn tcp_send_all(sock: u32, buf: &[u8]) -> bool {
        tcp_send(sock, buf) as usize == buf.len()
    }
    pub fn tcp_recv(_: u32, buf: &mut [u8]) -> u32 {
        SOCKET.lock().unwrap().as_mut().unwrap().read(buf).unwrap() as u32
    }
    pub fn tcp_recv_available(_: u32) -> u32 {
        let socket = SOCKET.lock().unwrap();
        let socket = socket.as_ref().unwrap();
        socket.set_nonblocking(true).unwrap();
        let waiting = socket.peek(&mut [0]);
        socket.set_nonblocking(false).unwrap();
        // Reading from a closed connection tells about its end.
        if waiting.is_ok() { 8192 } else { 0 }
    }
    pub fn tcp_close(_: u32) {
        SOCKET.lock().unwrap().take();
    }
}
mod tls {
    pub type TlsHandle = u32;
    pub const PATIENCE_MS: u32 = 10_000;
    pub fn recv_header(_: u32, _: u32, _: &mut [u8], _: crate::http::headers::Wait) -> i32 {
        unreachable!()
    }
    pub fn be_patient(_: u32, _: bool) {}
    pub fn recv_record(_: u32, _: &mut [u8]) -> Option<i32> {
        unreachable!()
    }
    pub fn connect(_: u32, _: &str) -> i32 {
        unreachable!()
    }
    pub fn refused(_: i32) -> bool {
        unreachable!()
    }
    pub fn send(_: u32, _: &[u8]) -> i32 {
        unreachable!()
    }
    pub fn recv(_: u32, _: &mut [u8]) -> i32 {
        unreachable!()
    }
    pub fn close(_: u32) {
        unreachable!()
    }
}
mod deflate {
    pub fn decompress_gzip(_: &[u8]) -> Option<Vec<u8>> {
        unreachable!()
    }
    pub use decompress_gzip as decompress_deflate;
    pub use decompress_gzip as decompress_zlib;
}

/// `net` above has a single socket, so these tests take turns.
static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn repeated_gets_and_cache_bypasses() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    static RECOVERY: AtomicUsize = AtomicUsize::new(0);
    static READS: AtomicUsize = AtomicUsize::new(0);
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", server.local_addr().unwrap());
    let (prefix_tx, prefix_rx) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        for socket in server.incoming() {
            let mut socket = socket.unwrap();
            let mut reader = BufReader::new(&socket);
            let mut request = String::new();
            reader.read_line(&mut request).unwrap();
            let mut size = 0;
            let mut fields = Vec::new();
            for line in reader.by_ref().lines() {
                let line = line.unwrap();
                if line.is_empty() {
                    break;
                }
                if let Some(len) = line.strip_prefix("Content-Length: ") {
                    size = len.parse().unwrap();
                }
                fields.push(line);
            }
            let mut payload = vec![0; size];
            reader.read_exact(&mut payload).unwrap();
            let path = request.split_ascii_whitespace().nth(1).unwrap();
            if request.starts_with("POST") && payload == b"a=b" {
                assert!(fields.iter().any(|line| line == "Content-Type: multipart/form-data; boundary=x"));
            }
            if path == "/stop" {
                break;
            }
            READS.fetch_add(1, Ordering::Relaxed);
            std::thread::sleep(Duration::from_millis(5));
            if let Some(case) = path.strip_prefix("/partial/") {
                assert!(fields.iter().any(|line| line == "range: bytes=3-7"));
                let first = if case == "wrong" { 2 } else { 3 };
                let head = format!("HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {first}-7/20\r\nConnection: close\r\n");
                let chunked = matches!(case, "chunked" | "short" | "long");
                if chunked {
                    write!(socket, "{head}Transfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n").unwrap();
                } else {
                    let len = if case == "mismatch" { 6 } else { 5 };
                    write!(socket, "{head}Content-Length: {len}\r\n\r\nabc").unwrap();
                }
                if !matches!(case, "wrong" | "mismatch") {
                    prefix_rx.recv_timeout(Duration::from_secs(2)).unwrap();
                    let tail: &[u8] = match case {
                        "short" => b"0\r\n\r\n",
                        "long" => b"3\r\n",
                        "chunked" => b"2\r\nxy\r\n0\r\n\r\n",
                        _ => b"xy",
                    };
                    socket.write_all(tail).unwrap();
                    if case == "long" {
                        // Only two bytes remain. Reject the size line before payload.
                        socket.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                        assert_eq!(socket.read(&mut [0]).unwrap(), 0);
                    }
                }
                continue;
            }
            if let Some(case) = path.strip_prefix("/fixed/") {
                if matches!(case, "te-duplicate" | "te-other") {
                    let extra = if case == "te-duplicate" { "chunked" } else { "gzip" };
                    write!(socket, "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\ntransfer-encoding: {extra}\r\nConnection: close\r\n\r\n3\r\nabc\r\n0\r\n\r\n").unwrap();
                    continue;
                }
                let length = match case {
                    "huge" => "67108865",
                    "invalid" => "5 bytes",
                    "conflict" => "5\r\nContent-Length: 9",
                    "same" => "5\r\nContent-Length: 5",
                    "both" => "5\r\nTransfer-Encoding: chunked",
                    "empty" => "0",
                    _ => "5",
                };
                write!(socket, "HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n").unwrap();
                if matches!(case, "ok" | "same" | "short" | "cancel") {
                    socket.write_all(b"abc").unwrap();
                    // The client must see progress before we release the tail.
                    prefix_rx.recv_timeout(Duration::from_secs(2)).unwrap();
                    if matches!(case, "ok" | "same") {
                        socket.write_all(b"xy").unwrap();
                    }
                }
                if case != "short" {
                    socket.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                    assert_eq!(socket.read(&mut [0]).unwrap(), 0, "client did not close {case}");
                }
                continue;
            }
            if path.starts_with("/chunks/") {
                socket.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n").unwrap();
                let bytes: &[u8] = match path {
                    "/chunks/huge" => b"4000001\r\n",
                    "/chunks/broken" => b"3\r\nabc\r\n2\r\nx",
                    _ => b"3\r\nabc\r\n2\r\nxy\r\n0\r\n\r\n",
                };
                socket.write_all(bytes).unwrap();
                if path == "/chunks/huge" {
                    // A client enforcing its bound must close on the size line,
                    // before we send any payload or EOF.
                    socket.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                    assert_eq!(socket.read(&mut [0]).unwrap(), 0);
                }
                continue;
            }
            let (status, extra) = match path {
                "/origin" => {
                    assert!(fields.iter().any(|line| line == "Sec-Fetch-Site: same-site"));
                    assert!(fields.iter().any(|line| line == "Origin: http://127.0.0.1:8081"));
                    assert!(fields.iter().any(|line| line == "Referer: http://127.0.0.1:8081/"));
                    ("200 OK", "")
                }
                "/binary" => {
                    assert!(!fields.iter().any(|line| line.starts_with("Referer:")));
                    assert!(fields.iter().any(|line| line == "Sec-Fetch-Site: cross-site"));
                    assert!(request.starts_with("POST "));
                    assert_eq!(payload, [0, 0x80, 0xff]);
                    assert!(fields
                        .iter()
                        .any(|line| line == "Origin: https://example.test"));
                    assert!(fields.iter().any(|line| line == "content-type: text/plain"));
                    assert!(!fields
                        .iter()
                        .any(|line| line.to_ascii_lowercase().starts_with("cookie:")));
                    (
                        "404 Not Found",
                        "Access-Control-Allow-Origin: https://example.test\r\n",
                    )
                }
                "/range" => {
                    assert!(fields.iter().any(|line| line == "range: bytes=0-5"));
                    assert!(fields.iter().any(|line| line == "Accept-Encoding: identity"));
                    assert!(fields.iter().any(|line| line == "Origin: https://example.test"));
                    ("206 Partial Content", "Content-Range: bytes 0-5/10\r\nAccess-Control-Allow-Origin: https://example.test\r\n")
                }
                "/app.js" | "/other.js" => ("200 OK", "Content-Type: text/javascript; charset=utf-8\r\nCache-Control: public, max-age=900, immutable, no-transform\r\nAccess-Control-Allow-Origin: *\r\nVary: Accept-Encoding\r\n"),
                "/private" => ("200 OK", "Cache-Control: no-store\r\n"),
                "/cookie" => ("200 OK", "Set-Cookie: id=abc\r\n"),
                "/vary" => ("200 OK", "Vary: Cookie\r\n"),
                "/redirect" => ("302 Found", "Location: /changed\r\n"),
                _ => ("200 OK", ""),
            };
            let body = if path == "/large" {
                "abcd".repeat(150_000)
            } else {
                path.to_string()
            };
            if path == "/recover" {
                if RECOVERY.fetch_add(1, Ordering::Relaxed) == 0 {
                    socket.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n8\r\npartial").unwrap();
                    continue;
                }
                assert!(fields.iter().any(|line| line == "Accept-Encoding: identity"));
            }
            let length = if path == "/short" { 100 } else { body.len() };
            write!(socket,"HTTP/1.1 {status}\r\nConnection: close\r\nDate: Wed, 16 Dec 2026 10:00:00 GMT\r\nLast-Modified: Wed, 16 Dec 2026 09:00:00 GMT\r\n{extra}Content-Length: {length}\r\n\r\n{body}").unwrap();
        }
    });
    let count = || READS.load(Ordering::Relaxed);
    for cached in [false, true] {
        let start = Instant::now();
        let initial = count();
        for n in 0..30 {
            let path = format!("/data/{}", n % 10);
            let url = format!("{base}{path}#{}", n);
            let result = if cached {
                http::cached_script_get(&url)
            } else {
                http::script_get(&url)
            };
            assert_eq!(result, Some((200, path.into_bytes())));
        }
        let requests = count() - initial;
        std::println!(
            "cached={cached} requests={requests} time={:?}",
            start.elapsed()
        );
        assert_eq!(requests, if cached { 10 } else { 30 });
    }
    let initial = count();
    for _ in 0..2 {
        for path in ["/private", "/cookie", "/vary"] {
            assert_eq!(
                http::cached_script_get(&format!("{base}{path}")).unwrap().0,
                200
            );
        }
        assert_eq!(
            http::cached_script_get(&format!("{base}/redirect"))
                .unwrap()
                .1,
            b"/changed"
        );
        assert!(http::cached_script_get(&format!("{base}/short")).is_none());
    }
    // A truncated answer is asked for once more without compression, and a
    // lost connection once more as a whole. It stays uncached.
    assert_eq!(count() - initial, 18);
    let initial = count();
    assert_eq!(http::script_get(&format!("{base}/recover")).unwrap().1, b"/recover");
    assert_eq!(count() - initial, 2);
    let initial = count();
    let url = format!("{base}/large");
    for _ in 0..2 {
        assert_eq!(
            http::cached_script_get(&url).unwrap().1,
            b"abcd".repeat(150_000)
        );
    }
    assert_eq!(count() - initial, 1);
    // A caller bypasses the cache, forcing a fresh GET for the next default request.
    http::script_get(&url).unwrap();
    http::cached_script_get(&url).unwrap();
    assert_eq!(count() - initial, 3);
    let target = http::parse_url(&url).ok().unwrap();
    assert!(http::fetch_post(
        &target,
        &http::Posted { body: b"a=b".to_vec(), content_type: "multipart/form-data; boundary=x".into() },
        &mut http::CookieJar::new(),
        &mut http::ConnPool::new()
    )
    .is_ok());
    http::cached_script_get(&url).unwrap();
    assert_eq!(count() - initial, 5);
    let mut request = libwebview::js::ScriptRequest {
        first_party: None,
        referrer: Default::default(),
        method: "POST".into(),
        url: format!("{base}/binary"),
        headers: vec![("content-type".into(), "text/plain".into())],
        body: vec![0, 0x80, 0xff],
        origin: Some("https://example.test".into()),
        cross_origin: true,
        no_cors: false,
        destination: libwebview::js::Destination::Page,
        allow_cache: false,
    };
    let response = http::script_request(&request).unwrap();
    assert_eq!(response.status, 404);
    assert_eq!(response.body, b"/binary");
    assert!(response
        .headers
        .iter()
        .any(|(k, v)| { k == "access-control-allow-origin" && v == "https://example.test" }));
    request.referrer.document = "http://127.0.0.1:8081/".into();
    request.origin = Some("http://127.0.0.1:8081".into());
    request.url = format!("{base}/origin");
    assert_eq!(http::script_request(&request).unwrap().status, 200);
    request.referrer = Default::default();
    request.origin = Some("https://example.test".into());
    request.url = format!("{base}/short");
    let before = count();
    assert!(http::script_request(&request).is_none());
    assert_eq!(count() - before, 1, "never replay POST on a short read");
    request.url = format!("{base}/redirect");
    let before = count();
    // The engine decides about the next hop, the transport never follows.
    let hop = http::script_request(&request).unwrap();
    assert!((300..400).contains(&hop.status));
    assert_eq!(count() - before, 1);
    request.url = format!("{base}/range");
    request.method = "GET".into();
    request.body.clear();
    request.headers = vec![("range".into(), "bytes=0-5".into())];
    let partial = http::script_request(&request).unwrap();
    assert_eq!(partial.status, 206);
    assert_eq!(partial.body, b"/range");
    request.headers.clear();
    request.url = format!("{base}/mutable");
    request.cross_origin = false;
    request.origin = None;
    http::cached_script_get(&request.url).unwrap();
    for method in ["POST", "GET"] {
        request.method = method.into();
        let initial = count();
        http::script_request(&request).unwrap();
        http::cached_script_get(&request.url).unwrap();
        assert_eq!(count() - initial, 2);
    }
    request.destination = libwebview::js::Destination::Script;
    request.cross_origin = true;
    request.origin = Some("https://a.test".into());
    request.headers = vec![("accept".into(), "text/javascript, application/javascript".into())];
    request.url = format!("{base}/app.js");
    let before = count();
    for _ in 0..2 {
        let response = http::script_request(&request).unwrap();
        assert_eq!(response.body, b"/app.js");
        assert!(response.headers.iter().any(|(k, v)| k == "content-type" && v.starts_with("text/javascript")));
        assert!(response.headers.iter().any(|(k, v)| k == "access-control-allow-origin" && v == "*"));
    }
    assert_eq!(count() - before, 1, "same origin partition should reuse a script");
    request.origin = Some("https://b.test".into());
    http::script_request(&request).unwrap();
    request.destination = libwebview::js::Destination::Page;
    http::script_request(&request).unwrap();
    assert_eq!(count() - before, 3, "different initiator and explicit Fetch must miss");
    request.destination = libwebview::js::Destination::Script;
    for path in ["/private", "/cookie", "/vary", "/unknown"] {
        request.url = format!("{base}{path}");
        let before = count();
        for _ in 0..2 {
            http::script_request(&request).unwrap();
        }
        assert_eq!(count() - before, 2, "unexpected script cache hit for {path}");
    }
    request.destination = libwebview::js::Destination::Page;
    request.headers.clear();
    request.method = "GET".into();
    for path in ["ok", "broken", "huge", "cancel"] {
        request.url = format!("{base}/chunks/{path}");
        let before = count();
        let mut seen = Vec::new();
        let response = http::stream_request(&request, &mut |head, bytes| {
            assert_eq!(head.status, 200);
            assert!(head.body.is_empty());
            seen.push(bytes.to_vec());
            path != "cancel"
        });
        let tries = if path == "huge" { 2 } else { 1 };
        assert_eq!(count() - before, tries, "requests for {path}");
        if path == "huge" {
            assert!(seen.is_empty());
        } else {
            assert_eq!(seen[0], b"abc");
        }
        if path == "ok" {
            assert_eq!(response.unwrap().body, b"abcxy");
        } else {
            assert!(response.is_none());
        }
    }
    for path in [
        "ok", "same", "short", "cancel", "huge", "invalid", "conflict", "both", "empty",
        "te-duplicate", "te-other",
    ] {
        request.url = format!("{base}/fixed/{path}");
        let before = count();
        let mut seen = Vec::new();
        let response = http::stream_request(&request, &mut |head, bytes| {
            assert_eq!(head.status, 200);
            assert!(head.body.is_empty());
            if seen.is_empty() {
                prefix_tx.send(()).unwrap();
            }
            seen.push(bytes.to_vec());
            path != "cancel"
        });
        // Nothing was passed on yet, so one more attempt is safe.
        let tries = if matches!(path, "ok" | "same" | "short" | "cancel" | "empty") { 1 } else { 2 };
        assert_eq!(count() - before, tries, "requests for {path}");
        if matches!(path, "ok" | "same" | "short" | "cancel") {
            assert!(!seen[0].is_empty() && b"abc".starts_with(&seen[0]));
        } else {
            assert!(seen.is_empty(), "unexpected data for {path}");
        }
        match path {
            "ok" | "same" => assert_eq!(response.unwrap().body, b"abcxy"),
            "empty" => assert!(response.unwrap().body.is_empty()),
            _ => assert!(response.is_none(), "accepted {path}"),
        }
    }
    request.headers = vec![("range".into(), "bytes=3-7".into())];
    for path in ["fixed", "chunked", "short", "long", "wrong", "mismatch"] {
        request.url = format!("{base}/partial/{path}");
        let before = count();
        let mut delivered = false;
        let response = http::stream_request(&request, &mut |head, prefix| {
            assert_eq!(head.status, 206);
            assert!(!prefix.is_empty() && b"abcxy".starts_with(prefix));
            if !delivered {
                assert!(b"abc".starts_with(prefix));
                prefix_tx.send(()).unwrap();
                delivered = true;
            }
            true
        });
        let tries = if matches!(path, "wrong" | "mismatch") { 2 } else { 1 };
        assert_eq!(count() - before, tries, "requests for {path}");
        assert_eq!(delivered, !matches!(path, "wrong" | "mismatch"));
        if matches!(path, "fixed" | "chunked") {
            assert_eq!(response.unwrap().body, b"abcxy");
        } else {
            assert!(response.is_none());
        }
    }
    http::script_get(&format!("{base}/stop"));
    worker.join().unwrap();
}

/// Files stay on the wire until somebody reads them, documents do not.
#[test]
fn files_are_handed_over_with_their_connection() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", server.local_addr().unwrap());
    let zip = b"PK\x03\x04 some archive".repeat(9000);
    let served = zip.clone();
    let (asked_tx, asked_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for socket in server.incoming() {
            let mut socket = socket.unwrap();
            let mut request = String::new();
            BufReader::new(&socket).read_line(&mut request).unwrap();
            asked_tx.send(()).unwrap();
            let zip = served.clone();
            let (head, rest) = zip.split_at(3000);
            let len = zip.len();
            match request.split(' ').nth(1).unwrap() {
                "/moved" => write!(socket, "HTTP/1.1 302 Found\r\nLocation: /a%20b.zip\r\n\r\n").unwrap(),
                "/a%20b.zip" => {
                    write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nContent-Length: {len}\r\n\r\n").unwrap();
                    socket.write_all(head).unwrap();
                    std::thread::sleep(Duration::from_millis(80));
                    socket.write_all(rest).unwrap();
                }
                "/chunked" => {
                    write!(socket, "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n").unwrap();
                    for part in zip.chunks(7000) {
                        write!(socket, "{:x}\r\n", part.len()).unwrap();
                        // The length may arrive on its own.
                        std::thread::sleep(Duration::from_millis(5));
                        socket.write_all(part).unwrap();
                        write!(socket, "\r\n").unwrap();
                    }
                    write!(socket, "0\r\n\r\n").unwrap();
                }
                "/cut" => {
                    write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nContent-Length: {len}\r\n\r\n").unwrap();
                    socket.write_all(head).unwrap();
                }
                "/text" => write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello").unwrap(),
                _ => write!(socket, "HTTP/1.1 404 Not Found\r\nContent-Type: application/zip\r\nContent-Length: 4\r\nConnection: close\r\n\r\ngone").unwrap(),
            }
        }
    });
    let load = |path: &str, files| {
        let mut pool = http::ConnPool::new();
        pool.files = files;
        let url = http::parse_url(&format!("{base}{path}")).ok().unwrap();
        http::fetch(&url, &mut http::CookieJar::new(), &mut pool).ok().unwrap()
    };
    let save = |response: http::Response| {
        let mut transfer = response.transfer.expect("a file");
        assert!(response.body.is_empty());
        let mut body = http::download::Body::new(&response.headers).unwrap();
        let mut file = Vec::new();
        let first = std::mem::take(&mut transfer.first);
        body.feed(&first, &mut |b| { file.extend_from_slice(b); true }).unwrap();
        let mut buf = vec![0; 5000];
        while !body.done() {
            let n = transfer.read(&mut buf);
            if n == 0 { break; }
            body.feed(&buf[..n], &mut |b| { file.extend_from_slice(b); true }).unwrap();
        }
        (file, body.complete())
    };
    use http::Files::*;
    let response = load("/moved", HandOver);
    assert_eq!(response.final_url.as_ref().unwrap().path, "/a%20b.zip");
    assert!(save(response) == (zip.clone(), true));
    assert!(save(load("/chunked", HandOver)) == (zip.clone(), true));
    assert!(save(load("/cut", HandOver)) == (zip[..3000].to_vec(), false));
    assert!(save(load("/text", HandOverAll)) == (b"hello".to_vec(), true));
    let page = load("/text", HandOver);
    assert!(page.transfer.is_none() && page.body == b"hello");
    assert!(load("/gone", HandOver).transfer.is_none());
    assert!(load("/gone", HandOverAll).transfer.is_none());
    assert!(load("/a%20b.zip", Read).body == zip);
    // One request each, the redirect counts twice.
    assert_eq!(asked_rx.try_iter().count(), 9);
}

#[test]
fn a_slow_first_answer_is_not_replayed() {
    let _turn = TURN.lock().unwrap_or_else(|p| p.into_inner());
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = http::parse_url(&format!("http://{}/slow", server.local_addr().unwrap())).ok().unwrap();
    let worker = std::thread::spawn(move || {
        let (mut client, _) = server.accept().unwrap();
        let mut line = String::new();
        BufReader::new(&client).read_line(&mut line).unwrap();
        std::thread::sleep(Duration::from_millis(5600));
        let _ = client.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nslow");
        server.set_nonblocking(true).unwrap();
        assert_eq!(server.accept().unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
    });
    let result = http::fetch(&url, &mut http::CookieJar::new(), &mut http::ConnPool::new());
    worker.join().unwrap();
    assert!(result.is_ok_and(|response| response.body == b"slow"));
}

#[test]
fn an_immediately_closed_connection_gets_a_second_chance() {
    let _turn = TURN.lock().unwrap_or_else(|p| p.into_inner());
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = http::parse_url(&format!("http://{}/a.woff2", server.local_addr().unwrap())).ok().unwrap();
    let worker = std::thread::spawn(move || {
        for attempt in 0..2 {
            let (mut client, _) = server.accept().unwrap();
            let mut reader = BufReader::new(&client);
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap() > 0 && line != "\r\n" { line.clear(); }
            if attempt == 1 {
                client.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nfont").unwrap();
            }
        }
    });
    let result = http::fetch(&url, &mut http::CookieJar::new(), &mut http::ConnPool::new());
    assert!(result.is_ok_and(|response| response.body == b"font"));
    worker.join().unwrap();
}

/// Other hosts of the page's site get and set its cookies, other sites do not.
#[test]
fn hosts_of_one_site_share_cookies() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    let worker = std::thread::spawn(move || {
        let mut seen = Vec::new();
        while seen.len() < 3 {
            let mut socket = server.accept().unwrap().0;
            let fields: Vec<String> = BufReader::new(&socket).lines().map_while(Result::ok)
                .take_while(|line| !line.is_empty()).collect();
            let find = |name: &str| fields.iter().find_map(|line| line.strip_prefix(name)).unwrap_or("").to_string();
            seen.push((find("Cookie: "), find("Sec-Fetch-Site: ")));
            socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nCache-Control: max-age=60\r\nAccess-Control-Allow-Origin: *\r\n\
                Set-Cookie: id=7; Domain=site.test; Path=/; HttpOnly\r\nConnection: close\r\n\r\nok").unwrap();
        }
        seen
    });
    let jar = http::CookieJar::new();
    let page = http::parse_url("http://www.site.test/").ok().unwrap();
    let mut request = libwebview::js::ScriptRequest {
        first_party: Some(jar.for_document(&page)),
        referrer: Default::default(),
        method: "GET".into(),
        url: format!("http://api.site.test:{port}/id"),
        headers: Vec::new(),
        body: Vec::new(),
        origin: Some("http://www.site.test".into()),
        cross_origin: true,
        no_cors: false,
        destination: libwebview::js::Destination::Page,
        allow_cache: true,
    };
    for _ in 0..2 {
        assert_eq!(http::script_request(&request).unwrap().body, b"ok");
    }
    request.url = format!("http://api.other.test:{port}/id");
    http::script_request(&request).unwrap();
    let seen = worker.join().unwrap();
    let seen: Vec<_> = seen.iter().map(|(cookie, site)| (cookie.as_str(), site.as_str())).collect();
    assert_eq!(seen, [("", "same-site"), ("id=7", "same-site"), ("", "cross-site")]);
}

#[test]
fn a_truncated_header_is_not_a_dead_idle_socket() {
    let _turn = TURN.lock().unwrap_or_else(|p| p.into_inner());
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = http::parse_url(&format!("http://{}/partial", server.local_addr().unwrap())).ok().unwrap();
    let worker = std::thread::spawn(move || {
        let (mut client, _) = server.accept().unwrap();
        let mut reader = BufReader::new(&client);
        let mut line = String::new();
        while reader.read_line(&mut line).unwrap() > 0 && line != "\r\n" { line.clear(); }
        client.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text").unwrap();
        drop(client);
        server
    });
    let result = http::fetch(&url, &mut http::CookieJar::new(), &mut http::ConnPool::new());
    let server = worker.join().unwrap();
    server.set_nonblocking(true).unwrap();
    assert_eq!(server.accept().unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
    assert!(matches!(result, Err(http::FetchError::NoResponse)));
}
