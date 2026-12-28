//! Native HTTP worker for both PE ABIs. The only input is the request
//! pipe. No network request is made until the complete record is checked.
use alloc::{format, string::String, vec, vec::Vec};
use anyos_std::fs;
use libhttps::{exchange_with_timeouts, Result, Timeouts};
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

fn request(started: &mut bool) -> Result<()> {
    let mut words = [0; 12];
    for word in &mut words {
        let mut value = [0; 4];
        read(&mut value)?;
        *word = u32::from_le_bytes(value);
    }
    let [magic, host_len, port, secure, method_len, path_len, header_len, body_len, resolve, connect, send_ms, receive] =
        words;
    if magic == certificate::MAGIC {
        return certificate::check(&words);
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
    let mut wire =
        format!("{method} {path} HTTP/1.1\r\nHost: {authority}\r\nConnection: close\r\n");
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
        // Every exchange uses its own connection and sends the whole body.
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
    exchange_with_timeouts(
        &host,
        port as u16,
        secure != 0,
        &wire,
        Timeouts {
            resolve,
            connect,
            send: send_ms,
            receive,
            // As on Windows only the wait for the next data is limited, unless
            // the caller asked for more.
            total: u32::from_le_bytes(total),
        },
        |recv| {
            response::forward(
                recv,
                method.eq_ignore_ascii_case("HEAD"),
                &mut send,
                started,
            )
        },
    )
}
pub(super) fn run() {
    let mut started = false;
    if let Err(error) = request(&mut started) {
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
}
