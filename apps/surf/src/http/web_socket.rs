//! One WebSocket connection, run from start to end on its own thread.
use super::event_stream::Connection;
use super::*;
use core::sync::atomic::{AtomicBool, Ordering};
use libwebview::js::websocket::{
    build_upgrade_request, encode_binary_frame, encode_close_frame, encode_pong_frame,
    encode_text_frame, parse_upgrade_response, Command, Connect, Event, Incoming, Reader,
};

/// How long a server may take to answer a close.
const CLOSE_TIMEOUT_MS: u32 = 3_000;
/// Rest between two looks at a quiet connection.
const IDLE_MS: u32 = 15;

/// What a look at the connection found.
enum Read {
    Quiet,
    Data(usize),
    End,
}

/// Never waits for a server that has sent nothing.
fn read(conn: &Connection, buf: &mut [u8]) -> Read {
    let available = match net::tcp_recv_available(conn.0) {
        u32::MAX | 0xFFFF_FFFE => return Read::End,
        0 => return Read::Quiet,
        n => (n as usize).min(buf.len()),
    };
    let received = match conn.1 {
        Some(handle) => match crate::tls::recv_record(handle, buf) {
            None => return Read::Quiet,
            Some(n) => n,
        },
        None => net::tcp_recv(conn.0, &mut buf[..available]) as i32,
    };
    if received > 0 { Read::Data(received as usize) } else { Read::End }
}

fn send(conn: &Connection, mut data: &[u8]) -> bool {
    while !data.is_empty() {
        let written = match conn.1 {
            Some(handle) => crate::tls::send(handle, data),
            None => net::tcp_send(conn.0, data) as i32,
        };
        if written <= 0 || written as usize > data.len() {
            return false;
        }
        data = &data[written as usize..];
    }
    true
}

/// Connect, then pass events to `emit` and page commands from `next` to the
/// server until either side ends the connection or the page goes away.
pub fn web_socket(
    request: &Connect,
    cookies: &CookieJar,
    cancelled: &AtomicBool,
    mut next: impl FnMut() -> Option<Command>,
    mut emit: impl FnMut(Event) -> bool,
) {
    let end = connect(request, cookies, cancelled, &mut emit)
        .and_then(|(conn, reader, first)| run(request.id, &conn, reader, first, cancelled, &mut next, &mut emit));
    emit(end.unwrap_or_else(Event::failure));
}

fn connect(
    request: &Connect,
    cookies: &CookieJar,
    cancelled: &AtomicBool,
    emit: &mut impl FnMut(Event) -> bool,
) -> Option<(Connection, Reader, Vec<u8>)> {
    // Cookies and their rules are those of the matching HTTP address.
    let url = parse_url(&request.url.replacen("ws", "http", 1)).ok()?;
    let secure = url.scheme == "https";
    let cookie = cookies.cookie_header(&url.host, target::request_target(&url.path), secure);
    let (_, _, _, _, hello, key) = build_upgrade_request(
        &request.url, request.id, &request.protocols, &request.origin, cookie.as_deref(),
    )?;
    let (sock, tls) = connect_fresh(
        &mut ConnPool::new(), &url.host, url.port, secure, &mut RequestTiming::default(),
    ).ok()?;
    let conn = Connection(sock, tls);
    if !send(&conn, &hello) {
        return None;
    }
    let start = anyos_std::sys::uptime_ms();
    let mut incoming = Vec::new();
    let mut buf = alloc::vec![0u8; 16384];
    let header_end = loop {
        if let Some(end) = find_header_end(&incoming) {
            break end;
        }
        if incoming.len() > 65536
            || cancelled.load(Ordering::Acquire)
            || anyos_std::sys::uptime_ms().wrapping_sub(start) >= HEADER_RECV_TIMEOUT_MS
        {
            return None;
        }
        match read(&conn, &mut buf) {
            Read::Data(n) => incoming.extend_from_slice(&buf[..n]),
            Read::Quiet => anyos_std::process::sleep(IDLE_MS),
            Read::End => return None,
        }
    };
    let first = incoming.split_off(header_end);
    let headers = String::from_utf8_lossy(&incoming);
    cookies.store_from_headers(&headers, &url);
    let protocol = parse_upgrade_response(&headers, &key, &request.protocols)?;
    // The first messages often arrive together with the answer.
    emit(Event::Open { protocol }).then(|| (conn, Reader::default(), first))
}

/// Returns how the connection ended, `None` when it broke.
fn run(
    id: u64,
    conn: &Connection,
    mut reader: Reader,
    first: Vec<u8>,
    cancelled: &AtomicBool,
    next: &mut impl FnMut() -> Option<Command>,
    emit: &mut impl FnMut(Event) -> bool,
) -> Option<Event> {
    let mut buf = alloc::vec![0u8; 16384];
    let mut data = first;
    let mut closing = None;
    loop {
        if cancelled.load(Ordering::Acquire) {
            send(conn, &encode_close_frame(Some(1001), "", id));
            return None;
        }
        if closing.is_none() {
            while let Some(command) = next() {
                let frame = match &command {
                    Command::Text(bytes) => encode_text_frame(bytes, id),
                    Command::Binary(bytes) => encode_binary_frame(bytes, id),
                    Command::Close { code, reason } => encode_close_frame(*code, reason, id),
                };
                if !send(conn, &frame) {
                    return None;
                }
                if matches!(command, Command::Close { .. }) {
                    closing = Some(anyos_std::sys::uptime_ms());
                    break;
                }
            }
        }
        let messages = match reader.feed(&data) {
            Ok(messages) => messages,
            Err(code) => {
                send(conn, &encode_close_frame(Some(code), "", id));
                return None;
            }
        };
        data.clear();
        for message in messages {
            let delivered = match message {
                Incoming::Text(text) => emit(Event::Text(text)),
                Incoming::Binary(bytes) => emit(Event::Binary(bytes)),
                Incoming::Ping(payload) => send(conn, &encode_pong_frame(&payload, id)),
                Incoming::Close { code, reason } => {
                    if closing.is_none() {
                        send(conn, &encode_close_frame((code != 1005).then_some(code), "", id));
                    }
                    return Some(Event::Closed { code, reason, clean: true, failed: false });
                }
            };
            if !delivered {
                return None;
            }
        }
        match read(conn, &mut buf) {
            Read::Data(n) => data.extend_from_slice(&buf[..n]),
            Read::End => {
                return closing.map(|_| Event::Closed {
                    code: 1006, reason: String::new(), clean: false, failed: false,
                });
            }
            Read::Quiet => {
                if closing.is_some_and(|t| anyos_std::sys::uptime_ms().wrapping_sub(t) >= CLOSE_TIMEOUT_MS) {
                    return Some(Event::Closed { code: 1006, reason: String::new(), clean: false, failed: false });
                }
                anyos_std::process::sleep(IDLE_MS);
            }
        }
    }
}
