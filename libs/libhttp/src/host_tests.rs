//! Test the actual HTTP client against a loopback server without invoking
//! anyOS system calls. Run with cargo test --manifest-path libs/libhttp/Cargo.toml.
use crate::http;
use std::cell::RefCell;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

pub use libsyscall::{O_APPEND, O_CREATE, O_TRUNC, O_WRITE};

#[derive(Default)]
struct State {
    sockets: Vec<Option<TcpStream>>,
    file: Vec<u8>,
    open: bool,
    recv_limit: usize,
    fail_after: Option<usize>,
    timeouts: usize,
    progress: Vec<(u32, u32, u64)>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
    static TID: u32 = NEXT.fetch_add(1, Ordering::Relaxed);
}
static NEXT: AtomicU32 = AtomicU32::new(1);

pub fn get_tid() -> u32 {
    TID.with(|tid| *tid)
}

pub fn sleep(_: u32) {}
pub fn yield_cpu() {
    std::thread::yield_now();
}
pub fn random(_: &mut [u8]) -> u32 {
    unreachable!("plain HTTP fixture")
}

pub fn tcp_connect(ip: &[u8; 4], port: u16, _: u32) -> u32 {
    assert_eq!(*ip, [127, 0, 0, 1]);
    let Ok(stream) = TcpStream::connect((std::net::Ipv4Addr::from(*ip), port)) else {
        return u32::MAX;
    };
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    STATE.with_borrow_mut(|s| {
        s.sockets.push(Some(stream));
        s.sockets.len() as u32 - 1
    })
}

pub fn tcp_close(sock: u32) {
    STATE.with_borrow_mut(|s| {
        s.sockets[sock as usize].take().unwrap();
    });
}

pub fn tcp_send(sock: u32, data: &[u8]) -> u32 {
    STATE.with_borrow_mut(|s| {
        // Force partial sends.
        s.sockets[sock as usize]
            .as_mut()
            .unwrap()
            .write(&data[..data.len().min(13)])
            .unwrap() as u32
    })
}

pub fn tcp_recv(sock: u32, buf: &mut [u8]) -> u32 {
    STATE.with_borrow_mut(|s| {
        if s.timeouts > 0 {
            s.timeouts -= 1;
            return u32::MAX;
        }
        let mut len = if s.recv_limit == 0 {
            buf.len()
        } else {
            buf.len().min(s.recv_limit)
        };
        if let Some(remaining) = s.fail_after {
            if remaining == 0 {
                return u32::MAX;
            }
            len = len.min(remaining);
        }
        let n = s.sockets[sock as usize]
            .as_mut()
            .unwrap()
            .read(&mut buf[..len])
            .unwrap();
        if let Some(remaining) = &mut s.fail_after {
            *remaining -= n;
        }
        n as u32
    })
}

pub fn tcp_recv_available(_: u32) -> u32 {
    STATE.with_borrow(|s| if s.fail_after == Some(0) { u32::MAX } else { 0 })
}

pub fn open(_: &str, flags: u32) -> u32 {
    STATE.with_borrow_mut(|s| {
        assert!(!s.open);
        s.open = true;
        if flags & O_TRUNC != 0 {
            s.file.clear();
        }
    });
    3
}

pub fn close(_: u32) {
    STATE.with_borrow_mut(|s| s.open = false);
}
pub fn fsync(_: u32) -> u32 {
    0
}
pub fn file_size(_: u32) -> u32 {
    STATE.with_borrow(|s| s.file.len() as u32)
}

pub fn write(_: u32, data: &[u8]) -> u32 {
    STATE.with_borrow_mut(|s| {
        assert!(s.open);
        let n = data.len().min(4093);
        s.file.extend_from_slice(&data[..n]);
        n as u32
    })
}

fn serve(responses: Vec<Vec<u8>>) -> String {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/pkg/index", server.local_addr().unwrap());
    std::thread::spawn(move || {
        for response in responses {
            let (mut client, _) = server.accept().unwrap();
            let mut reader = BufReader::new(&client);
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap() != 0 && line != "\r\n" {
                line.clear();
            }
            if !response.is_empty() {
                let _ = client.write_all(&response);
            }
        }
    });
    url
}

fn reply(data: &[u8]) -> String {
    serve(vec![data.to_vec()])
}

extern "C" fn progress(n: u32, total: u32, user: u64) {
    STATE.with_borrow_mut(|s| s.progress.push((n, total, user)));
}

#[test]
fn large_download_with_short_reads_writes_and_timeout() {
    let body = (0..12_084_798usize)
        .map(|i| (i % 251) as u8)
        .collect::<Vec<_>>();
    let mut response =
        format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len()).into_bytes();
    response.extend_from_slice(&body);
    STATE.with_borrow_mut(|s| {
        s.recv_limit = 8192;
        s.timeouts = 2;
    });
    assert!(http::download_to_file(
        &serve(vec![response]),
        "out",
        Some(progress),
        4
    ));
    STATE.with_borrow(|s| {
        assert!(!s.open && s.sockets.iter().all(Option::is_none));
        assert_eq!(s.file, body);
        let len = body.len() as u32;
        assert_eq!(s.progress.last(), Some(&(len, len, 4)));
        assert!(s.progress.windows(2).all(|p| p[0].0 <= p[1].0));
    });
}

#[test]
fn failed_download_closes_output_before_retry() {
    assert!(!http::download(
        &reply(b"HTTP/1.1 200 OK\r\nContent-Length: 99\r\n\r\nabc"),
        "out"
    ));
    STATE.with_borrow(|s| assert!(!s.open && s.sockets.iter().all(Option::is_none)));
    assert!(http::download(
        &reply(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabc"),
        "out"
    ));
}

#[test]
fn failed_post_releases_socket() {
    assert_eq!(http::post(&reply(b""), b"", "text/plain"), None);
    STATE.with_borrow(|s| assert!(s.sockets.iter().all(Option::is_none)));
}

#[test]
fn reset_is_not_a_clean_close() {
    let data = b"HTTP/1.1 200 OK\r\n\r\npartial";
    STATE.with_borrow_mut(|s| s.fail_after = Some(data.len()));
    assert_eq!(http::get(&reply(data)), None);
    assert_eq!(http::last_error(), http::ERR_NO_RESPONSE);
}

#[test]
fn redirect_retries_target_after_empty_response() {
    let url = serve(vec![
        b"HTTP/1.1 302 Found\r\nLocation: ../archive\r\n\r\n".to_vec(),
        vec![],
        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok".to_vec(),
    ]);
    assert_eq!(http::get(&url).as_deref(), Some(&b"ok"[..]));
    assert_eq!(http::last_status(), 200);
}

#[test]
fn chunked_fragmentation_across_all_three_paths() {
    let data = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: Chunked\r\n\r\n2;ext=v\r\nab\r\n1\r\nc\r\n0\r\nX-End: 1\r\n\r\n";
    STATE.with_borrow_mut(|s| s.recv_limit = 1);
    assert_eq!(http::get(&reply(data)).unwrap(), b"abc");
    assert!(http::download(&reply(data), "out"));
    STATE.with_borrow(|s| assert_eq!(s.file, b"abc"));
    assert_eq!(http::drain_progress(&reply(data), None, 0), Some(3));
}

#[test]
fn incomplete_chunk_framing_is_rejected() {
    for chunk in ["1\r\na\r\n0\r\n", "bad!\r\n", "z\r\n", "1\r\na0\r\n\r\n"] {
        let data = format!("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{chunk}");
        assert_eq!(http::get(&reply(data.as_bytes())), None, "{chunk:?}");
    }
}

#[test]
fn informational_reply_precedes_the_real_response() {
    let data = b"HTTP/1.1 103 Early Hints\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok";
    assert_eq!(http::get(&reply(data)).unwrap(), b"ok");
}

#[test]
fn incorrect_resume_offset_keeps_existing_bytes() {
    STATE.with_borrow_mut(|s| s.file.extend_from_slice(b"abc"));
    let data = b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 1-3/4\r\nContent-Length: 3\r\n\r\nbcd";
    assert!(!http::download_to_file_resume(
        &reply(data),
        "out",
        None,
        0,
        3
    ));
    STATE.with_borrow(|s| assert_eq!(s.file, b"abc"));
}

#[test]
fn redirect_without_location_is_not_a_download() {
    assert!(!http::download(
        &reply(b"HTTP/1.1 302 Found\r\n\r\n"),
        "out"
    ));
}

#[test]
fn invalid_response_does_not_replace_a_file() {
    STATE.with_borrow_mut(|s| s.file.extend_from_slice(b"old"));
    assert!(!http::download(&reply(b"invalid\r\n\r\nnew"), "out"));
    STATE.with_borrow(|s| assert_eq!(s.file, b"old"));
}

#[test]
fn large_single_chunk_streams_and_finishes_after_trailers() {
    let n = 2 * 1024 * 1024 + 19;
    let mut response =
        format!("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{n:x}\r\n").into_bytes();
    response.resize(response.len() + n, b'x');
    response.extend_from_slice(b"\r\n0\r\nX-End: yes\r\n\r\n");
    assert!(http::download_to_file(
        &serve(vec![response]),
        "out",
        Some(progress),
        77
    ));
    STATE.with_borrow(|s| {
        assert_eq!(s.file.len(), n);
        assert!(s.file.iter().all(|b| *b == b'x'));
        assert!(s.progress.len() > 2, "progress within one chunk");
        assert_eq!(s.progress.last(), Some(&(n as u32, 0, 77)));
    });
}

#[test]
fn resume_and_fallback_to_full_download() {
    STATE.with_borrow_mut(|s| s.file.extend_from_slice(b"abc"));
    let data = b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 3-5/6\r\nContent-Length: 3\r\n\r\ndef";
    assert!(http::download_to_file_resume(
        &reply(data),
        "out",
        Some(progress),
        1,
        3
    ));
    STATE.with_borrow(|s| {
        assert_eq!(s.file, b"abcdef");
        assert_eq!(s.progress.last(), Some(&(6, 6, 1)));
    });
    let fresh = b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nfresh";
    assert!(http::download_to_file_resume(
        &reply(fresh),
        "out",
        Some(progress),
        2,
        6
    ));
    STATE.with_borrow(|s| {
        assert_eq!(s.file, b"fresh");
        assert_eq!(s.progress.last(), Some(&(5, 5, 2)));
    });
}

#[test]
fn length_is_respected_even_in_the_header_packet() {
    let data = b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabcdef";
    assert_eq!(http::get(&reply(data)).unwrap(), b"abc");
    let head = b"HTTP/1.1 200 OK\r\nContent-Length: 12345\r\n\r\n";
    assert_eq!(
        http::request_with_headers(&reply(head), "HEAD", &[], "", ""),
        Some(vec![])
    );
    assert_eq!(
        http::get(&reply(b"HTTP/1.1 200 OK\r\n\r\nby close")).unwrap(),
        b"by close"
    );
}

#[test]
fn bad_or_conflicting_lengths_are_not_close_delimited() {
    for headers in [
        "Content-Length: 9x",
        "Content-Length: 5\r\nContent-Length: 6",
        "Content-Length: 4294967296",
    ] {
        let data = format!("HTTP/1.1 200 OK\r\n{headers}\r\n\r\nwrong");
        assert_eq!(http::get(&reply(data.as_bytes())), None);
        assert_eq!(http::last_status(), 200);
        assert_eq!(http::last_error(), http::ERR_NO_RESPONSE);
    }
}

#[test]
fn results_and_callbacks_stay_with_their_thread() {
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));
    let handles: Vec<_> = (0..8u32)
        .map(|id| {
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                let code = if id % 2 == 0 { 200 } else { 201 };
                let data =
                    format!("HTTP/1.1 {code} OK\r\nX-ID: {id}\r\nContent-Length: 5\r\n\r\nbytes");
                let url = reply(data.as_bytes());
                barrier.wait();
                let result = http::drain_progress(&url, Some(progress), id as u64);
                barrier.wait();
                assert_eq!(result, Some(5));
                assert_eq!(http::last_status(), code);
                assert!(http::last_headers().contains(&format!("X-ID: {id}\r\n")));
                STATE.with_borrow(|s| assert_eq!(s.progress, [(5, 5, id as u64)]));
            })
        })
        .collect();
    for handle in handles {
        handle.join().unwrap();
    }
}

#[test]
fn relative_redirects_handle_authority_query_and_fragment() {
    let base = crate::url::parse_url("https://example.test/one/two?path=/a/b").unwrap();
    let next = crate::url::resolve_url(&base, "../three?q=/x/../y#anchor").unwrap();
    assert_eq!(next.path, "/three?q=/x/../y");
    let next = crate::url::resolve_url(&base, "?download").unwrap();
    assert_eq!(next.path, "/one/two?download");
    let next = crate::url::resolve_url(&base, "//other.test:8080?query").unwrap();
    assert_eq!(
        (
            next.scheme.as_str(),
            next.host.as_str(),
            next.port,
            next.path.as_str()
        ),
        ("https", "other.test", 8080, "/?query")
    );
}

#[test]
fn short_abi_buffers_never_report_success() {
    let reply_bytes =
        b"HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: 5\r\n\r\nimage";
    for custom in [true, false] {
        let url = reply(reply_bytes);
        let mut buf = [0xffu8; 4];
        let n = if custom {
            crate::libhttp_request_with_headers(
                url.as_ptr(),
                url.len() as u32,
                b"GET".as_ptr(),
                3,
                b"".as_ptr(),
                0,
                b"".as_ptr(),
                0,
                b"".as_ptr(),
                0,
                buf.as_mut_ptr(),
                buf.len() as u32,
            )
        } else {
            crate::libhttp_get(
                url.as_ptr(),
                url.len() as u32,
                buf.as_mut_ptr(),
                buf.len() as u32,
            )
        };
        assert_eq!(http::last_status(), 200);
        assert_eq!(http::last_error(), http::ERR_BUFFER_TOO_SMALL);
        assert_eq!(n, u32::MAX);
        assert_eq!(buf, [0xff; 4]);
    }
}

// Exercise the same ABI and collector that the native client resolves via
// dl_sym, rather than the separate curl-based host feature implementation.
#[path = "../../libhttp_client/src/response.rs"]
mod client;

fn collect(url: &str, method: Option<&str>) -> Option<Vec<u8>> {
    client::stream(
        crate::libhttp_request_stream,
        url,
        method,
        &[],
        "",
        "Accept: image/*\r\n",
    )
}

fn bitmap(id: u8) -> Vec<u8> {
    // 32x24, 24-bit BGR. Each scan line is already four-byte aligned.
    let mut bytes = vec![0; 54];
    bytes[..2].copy_from_slice(b"BM");
    for (offset, value) in [(2, 2358u32), (10, 54), (14, 40), (18, 32), (22, 24)] {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    bytes[26] = 1;
    bytes[28] = 24;
    bytes.extend((0..2304).map(|p| id ^ p as u8));
    bytes
}

#[test]
fn parallel_image_responses_retain_only_their_payloads() {
    const WORKERS: usize = 8;
    const IMAGES: usize = 12;
    let start = std::sync::Barrier::new(WORKERS);
    let retained = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..WORKERS).map(|worker| {
            let start = &start;
            scope.spawn(move || {
                let mut responses = Vec::new();
                for i in 0..IMAGES {
                    let id = (worker * IMAGES + i) as u8;
                    let image = bitmap(id);
                    let mut data = format!("HTTP/1.1 200 OK\r\nContent-Type: image/bmp\r\nX-Image: {id}\r\nContent-Length: {}\r\n\r\n", image.len()).into_bytes();
                    data.extend_from_slice(&image);
                    responses.push(data);
                }
                let url = serve(responses);
                STATE.with_borrow_mut(|s| s.recv_limit = 137 + worker);
                start.wait();
                let mut images = Vec::new();
                for i in 0..IMAGES {
                    let id = (worker * IMAGES + i) as u8;
                    let data = collect(&url, (i % 2 == 0).then_some("GET")).unwrap();
                    assert_eq!(data, bitmap(id));
                    assert_eq!(http::last_status(), 200);
                    assert!(http::last_headers().contains(&format!("X-Image: {id}\r\n")));
                    assert_eq!(http::last_error(), 0);
                    images.push(data);
                }
                STATE.with_borrow(|s| {
                    assert_eq!(s.sockets.len(), IMAGES);
                    assert!(s.sockets.iter().all(Option::is_none));
                });
                images
            })
        }).collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap())
            .collect::<Vec<_>>()
    });
    let payload: usize = retained.iter().map(Vec::len).sum();
    let capacity: usize = retained.iter().map(Vec::capacity).sum();
    eprintln!(
        "{} images: {payload} payload bytes, {capacity} retained capacity",
        retained.len()
    );
    assert_eq!(retained.len(), WORKERS * IMAGES);
    assert_eq!(capacity, payload);
}

#[test]
fn streamed_framing_and_timeout_discard_partial_results() {
    STATE.with_borrow_mut(|s| s.recv_limit = 1);
    let valid = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nab\r\n1\r\nc\r\n0\r\nTrailer: end\r\n\r\n";
    assert_eq!(collect(&reply(valid), None).unwrap(), b"abc");
    assert_eq!(collect(&reply(&valid[..valid.len() - 2]), None), None);
    assert_eq!(http::last_error(), http::ERR_NO_RESPONSE);
    assert_eq!(
        collect(
            &reply(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nabc"),
            Some("GET")
        ),
        None
    );
    assert_eq!(http::last_error(), http::ERR_NO_RESPONSE);
    let reset = b"HTTP/1.1 200 OK\r\n\r\nabc";
    STATE.with_borrow_mut(|s| s.fail_after = Some(reset.len()));
    assert_eq!(collect(&reply(reset), None), None);
    assert_eq!(http::last_error(), http::ERR_NO_RESPONSE);
    STATE.with_borrow(|s| assert!(s.sockets.iter().all(Option::is_none)));
}

#[test]
fn streamed_headers_redirect_and_decoding() {
    let image = bitmap(7);
    let zipped = libzip::gzip::gzip_compress(&image);
    let mut data = format!(
        "HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\n\r\n",
        zipped.len()
    )
    .into_bytes();
    data.extend_from_slice(&zipped);
    let url = serve(vec![
        b"HTTP/1.1 302 Found\r\nLocation: /asset.bmp\r\n\r\n".to_vec(),
        data,
    ]);
    assert_eq!(collect(&url, Some("GET")).unwrap(), image);
    let head = b"HTTP/1.1 200 OK\r\nContent-Length: 12345\r\n\r\n";
    assert_eq!(collect(&reply(head), Some("HEAD")), Some(vec![]));
    assert_eq!(
        collect(&reply(b"HTTP/1.1 204 No Content\r\n\r\n"), None),
        Some(vec![])
    );
}

#[test]
fn response_limit_and_legacy_truncation() {
    let mut data = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
        client::LIMIT
    )
    .into_bytes();
    data.resize(data.len() + client::LIMIT, 0x7f);
    assert_eq!(collect(&reply(&data), None).unwrap().len(), client::LIMIT);
    let too_large = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\nx",
        client::LIMIT + 1
    );
    assert_eq!(collect(&reply(too_large.as_bytes()), None), None);
    assert_eq!(http::last_error(), http::ERR_BUFFER_TOO_SMALL);
    let mut unknown = b"HTTP/1.1 200 OK\r\n\r\n".to_vec();
    unknown.resize(unknown.len() + client::LIMIT + 1, 0x7f);
    assert_eq!(collect(&serve(vec![unknown]), Some("GET")), None);
    assert_eq!(http::last_error(), http::ERR_BUFFER_TOO_SMALL);
    assert_eq!(
        client::finish(vec![1; 4], 4, http::ERR_BUFFER_TOO_SMALL),
        None
    );
    assert_eq!(client::finish(vec![1; 4], 4, 0), Some(vec![1; 4]));
}

#[test]
fn truncated_gzip_is_not_a_valid_image() {
    let mut compressed = libzip::gzip::gzip_compress(&bitmap(77));
    compressed.pop();
    // Complete HTTP framing, incomplete gzip trailer.
    let mut data = format!(
        "HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\n\r\n",
        compressed.len()
    )
    .into_bytes();
    data.extend_from_slice(&compressed);
    assert!(collect(&reply(&data), None).is_none());
    assert_eq!(http::last_error(), http::ERR_NO_RESPONSE);
    assert!(http::get(&reply(&data)).is_none());
    assert_eq!(http::last_error(), http::ERR_NO_RESPONSE);
    let no_content = b"HTTP/1.1 304 Not Modified\r\nContent-Encoding: gzip\r\n\r\n";
    assert_eq!(collect(&reply(no_content), None), Some(vec![]));
}
