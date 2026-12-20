//! Streaming HTTP response handling for EventSource.
use super::*;
use crate::event_source::Notice;
use core::sync::atomic::{AtomicBool, Ordering};
#[path = "event_stream_chunk.rs"]
mod chunk;
use chunk::{response_headers, ChunkDecoder};

pub(super) fn same_origin(a: &Url, b: &Url) -> bool {
    a.scheme == b.scheme && a.port == b.port && a.host.eq_ignore_ascii_case(&b.host)
}

struct Connection(u32, Option<crate::tls::TlsHandle>);
impl Drop for Connection {
    fn drop(&mut self) {
        close_conn(self.0, self.1);
    }
}

fn read(conn: &Connection, buf: &mut [u8], cancelled: &AtomicBool, header: bool) -> usize {
    let start = anyos_std::sys::uptime_ms();
    while !cancelled.load(Ordering::Acquire) {
        match net::tcp_recv_available(conn.0) {
            u32::MAX | 0xFFFF_FFFE => return 0,
            0 => {
                if header
                    && anyos_std::sys::uptime_ms().wrapping_sub(start) >= HEADER_RECV_TIMEOUT_MS
                {
                    return 0;
                }
                anyos_std::process::sleep(RECV_POLL_MS);
            }
            n => {
                if conn.1.is_some() {
                    return recv_some(conn.0, conn.1, buf);
                }
                let len = (n as usize).min(buf.len());
                let n = net::tcp_recv(conn.0, &mut buf[..len]);
                return if n == u32::MAX { 0 } else { n as usize };
            }
        }
    }
    0
}

/// Returns whether the runtime should retry following the response's end.
pub fn event_stream(
    url: &Url,
    cookies: &CookieJar,
    last_id: &str,
    cancelled: &AtomicBool,
    mut emit: impl FnMut(Notice) -> bool,
) -> bool {
    let initial_url = url;
    let mut url = url.clone();
    let mut pool = ConnPool::new();
    let mut cookies = cookies.clone();
    for _ in 0..10 {
        if cancelled.load(Ordering::Acquire) {
            return false;
        }
        if url.path.contains(['\r', '\n']) || url.host.contains(['\r', '\n']) {
            return false;
        }
        let secure = url.scheme == "https";
        let Ok((sock, tls)) = connect_fresh(
            &mut pool,
            &url.host,
            url.port,
            secure,
            &mut RequestTiming::default(),
        ) else {
            return true;
        };
        let conn = Connection(sock, tls);
        let mut request = alloc::format!("GET {} HTTP/1.1\r\nHost: {}:{}\r\nAccept: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\nAccept-Encoding: identity\r\n", target::request_target(&url.path), url.host, url.port);
        if let Some(cookie) =
            cookies.cookie_header(&url.host, target::request_target(&url.path), secure)
        {
            request.push_str(&alloc::format!("Cookie: {}\r\n", cookie));
        }
        if !last_id.is_empty() && !last_id.contains(['\r', '\n', '\0']) {
            request.push_str(&alloc::format!("Last-Event-ID: {}\r\n", last_id));
        }
        request.push_str("\r\n");
        let mut remaining_request = request.as_bytes();
        while !remaining_request.is_empty() {
            let written = if let Some(handle) = tls {
                crate::tls::send(handle, remaining_request)
            } else {
                net::tcp_send(sock, remaining_request) as i32
            };
            if written <= 0 || written as usize > remaining_request.len() {
                return true;
            }
            remaining_request = &remaining_request[written as usize..];
        }
        let mut incoming = Vec::new();
        // A full TLS plaintext record fits, leaving no unread plaintext in TLS.
        let mut temp = [0u8; 16384];
        let header_end = loop {
            if let Some(end) = find_header_end(&incoming) {
                break end;
            }
            if incoming.len() > 65536 {
                return false;
            }
            let n = read(&conn, &mut temp, cancelled, true);
            if n == 0 {
                return true;
            }
            incoming.extend_from_slice(&temp[..n]);
        };
        let headers = response_headers(&incoming[..header_end]);
        let (status, _) = parse_status_line(&headers);
        cookies.store_from_headers(&headers, &url.host, target::request_target(&url.path));
        if !emit(Notice::Headers {
            url: url.clone(),
            headers: String::from(headers.as_ref()),
        }) {
            return false;
        }
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let Some(location) = find_header_value(&headers, "location") else {
                return false;
            };
            let next = resolve_url(&url, location);
            if !same_origin(initial_url, &next) {
                return false;
            }
            url = next;
            continue;
        }
        if status != 200
            || !find_header_value(&headers, "content-type").is_some_and(|v| {
                v.split(';')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .eq_ignore_ascii_case("text/event-stream")
            })
        {
            return false;
        }
        let chunked = find_header_value(&headers, "transfer-encoding")
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("chunked"));
        let mut remaining = parse_content_length(&headers)
            .map(|n| n as usize)
            .unwrap_or(usize::MAX);
        incoming.drain(..header_end);
        if !emit(Notice::Open) {
            return false;
        }
        let mut chunks = ChunkDecoder::default();
        loop {
            if chunked {
                match chunks.consume(&mut incoming, &mut |bytes| emit(Notice::Data(bytes))) {
                    Ok(true) => {}
                    Ok(false) => return true,
                    Err(()) => return false,
                }
            } else {
                let len = incoming.len().min(remaining);
                if len != 0 {
                    remaining -= len;
                    if !emit(Notice::Data(incoming[..len].to_vec())) {
                        return false;
                    }
                }
                incoming.clear();
                if remaining == 0 {
                    return true;
                }
            }
            let n = read(&conn, &mut temp, cancelled, false);
            if n == 0 {
                return true;
            }
            incoming.extend_from_slice(&temp[..n]);
        }
    }
    false
}
