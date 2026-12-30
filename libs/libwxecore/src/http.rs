//! Native HTTP worker for both PE ABIs. The only input is the request
//! pipe. No network request is made until the complete record is checked.
use alloc::{format, string::String, vec, vec::Vec};
use anyos_std::fs;
use libhttps::{Connection, Result, Timeouts};
#[path = "http_certificate.rs"]
mod certificate;
#[path = "http_response.rs"]
mod response;

const TIMEOUT: &str = "Timeout";
/// In place of the length of the next piece: the server went silent.
const TIMED_OUT: u32 = u32::MAX - 1;

fn read(mut out: &mut [u8]) -> Result<()> {
    while !out.is_empty() {
        let n = fs::read(0, out) as usize;
        if n == 0 || n > out.len() {
            return Err("Request pipe");
        }
        out = &mut out[n..];
    }
    Ok(())
}
fn send(mut data: &[u8]) -> Result<()> {
    while !data.is_empty() {
        let n = fs::write(1, data) as usize;
        if n == 0 || n > data.len() {
            return Err("Response pipe");
        }
        data = &data[n..];
    }
    Ok(())
}
fn string(len: u32, max: u32) -> Result<String> {
    if len > max {
        return Err("Invalid request");
    }
    let mut bytes = vec![0; len as usize];
    read(&mut bytes)?;
    String::from_utf8(bytes).map_err(|_| "Invalid request")
}

/// A connection waits this long for the next request, see KEEP in http_pool.h.
const IDLE: u32 = 15_000;

/// The program closes its end of the request pipe when it gives up.
fn wanted() -> bool {
    anyos_std::ipc::pipe_bytes_available_fd(0) != u32::MAX - 1
}
fn next_request() -> bool {
    let start = anyos_std::sys::uptime_ms();
    loop {
        let waited = anyos_std::sys::uptime_ms().wrapping_sub(start);
        match anyos_std::ipc::pipe_bytes_available_fd(0) {
            0 if waited < IDLE => anyos_std::process::sleep(if waited < 200 { 1 } else { 20 }),
            0 | 0xffff_fffe.. => return false,
            _ => return true,
        }
    }
}

/// Answer one request. Says whether the program was told that this helper
/// stays, and gives back the connection if it can take another request.
fn request(started: &mut bool, kept: Option<Connection>) -> Result<(bool, Option<Connection>)> {
    let mut words = [0; 12];
    for word in &mut words {
        let mut value = [0; 4];
        read(&mut value)?;
        *word = u32::from_le_bytes(value);
    }
    let [magic, host_len, port, secure, method_len, path_len, header_len, body_len, resolve, connect, send_ms, receive] =
        words;
    if magic == certificate::MAGIC {
        return certificate::check(&words).map(|()| (false, None));
    }
    if magic != 0x31504857 || port == 0 || port > 65535 || secure > 1 || body_len > 16 * 1024 * 1024
    {
        return Err("Invalid request");
    }
    let mut total = [0; 4];
    read(&mut total)?;
    let host = string(host_len, 253)?;
    let method = string(method_len, 32)?;
    let path = string(path_len, 16384)?;
    let headers = string(header_len, 65536)?;
    if host.is_empty()
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
        || method.is_empty()
        || !method.bytes().all(|b| b.is_ascii_alphabetic() || b == b'-')
        || method.eq_ignore_ascii_case("CONNECT")
        || !path.starts_with('/')
        || path.bytes().any(|b| b <= 32 || b == 127)
    {
        return Err("Invalid request");
    }
    // A caller may name another virtual host. The connection stays the same.
    let named = headers
        .split_terminator("\r\n")
        .filter_map(|line| line.split_once(':'))
        .find(|(key, _)| key.eq_ignore_ascii_case("host"))
        .map(|(_, value)| String::from(value.trim()));
    let authority = match named {
        Some(name) => name,
        None if port == if secure != 0 { 443 } else { 80 } => host.clone(),
        None => format!("{host}:{port}"),
    };
    // Such a sign-in counts for the connection, not for the request. Nobody
    // else may get that connection.
    let signs_in = headers
        .split_terminator("\r\n")
        .filter_map(|line| line.split_once(':'))
        .any(|(key, value)| key.eq_ignore_ascii_case("authorization") && response::for_connection(value));
    let kept = kept.filter(|_| !signs_in);
    let mut wire =
        format!("{method} {path} HTTP/1.1\r\nHost: {authority}\r\n");
    for line in headers.split_terminator("\r\n") {
        let (key, value) = line.split_once(':').ok_or("Invalid request")?;
        if key.is_empty()
            || !key
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
            || value.bytes().any(|b| (b < 32 && b != 9) || b == 127)
            || [
                "content-length",
                "transfer-encoding",
                "proxy-authorization",
                "upgrade",
            ]
            .iter()
            .any(|k| k.eq_ignore_ascii_case(key))
        {
            return Err("Invalid request");
        }
        // The connection is ours, and the whole body is always sent.
        if ["host", "connection", "proxy-connection", "keep-alive", "expect"]
            .iter()
            .any(|k| k.eq_ignore_ascii_case(key))
        {
            continue;
        }
        wire.push_str(line);
        wire.push_str("\r\n");
    }
    if body_len > 0 || matches!(method.as_str(), "POST" | "PUT" | "PATCH") {
        wire.push_str(&format!("Content-Length: {body_len}\r\n"));
    }
    wire.push_str("\r\n");
    let mut wire: Vec<_> = wire.into_bytes();
    let n = wire.len();
    wire.resize(n + body_len as usize, 0);
    read(&mut wire[n..])?;
    let limits = Timeouts {
        resolve,
        connect,
        send: send_ms,
        receive,
        // As on Windows only the wait for the next data is limited, unless
        // the caller asked for more.
        total: u32::from_le_bytes(total),
    };
    let head = method.eq_ignore_ascii_case("HEAD");
    // The server may close a used connection at the moment the request goes
    // out. Then nobody knows whether it was carried out, so only a request
    // that can be repeated takes that way.
    if head || method.eq_ignore_ascii_case("GET") {
        if let Some(mut old) = kept {
            if old.reuse(limits) && old.send(&wire).is_ok() {
                let (result, first) = answer(&mut old, head, started);
                if first > 0 || first == libhttps::TIMED_OUT || result.is_ok() || !wanted() {
                    return result.map(|keep| (keep, keep.then_some(old)));
                }
            }
        }
    }
    let mut connection = Connection::open(&host, port as u16, secure != 0, limits, wanted)?;
    connection.send(&wire)?;
    let keep = answer(&mut connection, head, started).0?;
    Ok((keep, (keep && !signs_in).then_some(connection)))
}
/// Hand on one answer. The number is what the first read returned.
fn answer(from: &mut Connection, head: bool, started: &mut bool) -> (Result<bool>, i32) {
    let (mut first, mut last) = (None, 0);
    let mut read = |buf: &mut [u8]| {
        last = from.read(buf);
        first.get_or_insert(last);
        last
    };
    let result = response::forward(&mut read, head, &mut send, started);
    let result = result.map_err(|error| if last == libhttps::TIMED_OUT { TIMEOUT } else { error });
    (result, first.unwrap_or(0))
}
pub(super) fn run() {
    libtls::windows_root::serve_windows_program();
    let mut kept = None;
    let mut started = false;
    let error = loop {
        match request(&mut started, kept) {
            Ok((false, _)) => return,
            Ok((true, connection)) => kept = connection,
            Err(error) => break error,
        }
        if !next_request() {
            return;
        }
        started = false;
    };
    let code: u32 = if started {
        // The program only learns that the connection was lost.
        anyos_std::log::log_msg("WARN", format_args!("an HTTP answer ended early: {error}"));
        if error == TIMEOUT { TIMED_OUT } else { u32::MAX }
    } else {
        match (libhttps::refusal(error), error) {
            (Some(code), _) => certificate::internet_error(code),
            (_, "DNS lookup failed") => 12007,
            (_, TIMEOUT) => 12002,
            (_, "Cannot connect to server") => 12029,
            (_, "Connection lost") => 12030,
            (_, "TLS handshake or authenticated write failed" | "TLS needs entropy") => 12175,
            (_, "Invalid request") => 87,
            _ => 12152,
        }
    };
    let _ = send(&code.to_le_bytes());
}
