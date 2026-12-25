//! A small HTTP client. It talks only to public addresses on port 80, because
//! the address comes from a certificate that nobody has checked yet.
use alloc::{format, string::String, vec::Vec};
use anyos_std::{net, sys::uptime_ms};

const TIME_MS: u32 = 20_000;
const HEADER: usize = 16 * 1024;

pub fn get(url: &str, limit: usize) -> Option<Vec<u8>> {
    let mut url = String::from(url);
    for _ in 0..3 {
        match once(&url, limit)? {
            Answer::File(file) => return Some(file),
            Answer::Moved(to) => url = to,
        }
    }
    None
}

enum Answer {
    File(Vec<u8>),
    Moved(String),
}

fn once(url: &str, limit: usize) -> Option<Answer> {
    let (host, path) = parts(url)?;
    let mut ip = [0u8; 4];
    if net::dns(host, &mut ip) != 0 || !is_public(ip) {
        return None;
    }
    let socket = net::tcp_connect(&ip, 80, 5000);
    if socket == u32::MAX {
        return None;
    }
    // Version 1.0: the server neither splits the file nor waits for more.
    let request = format!("GET {path} HTTP/1.0\r\nHost: {host}\r\nUser-Agent: anyOS\r\nAccept: */*\r\nConnection: close\r\n\r\n");
    let answer = send(socket, request.as_bytes()).and_then(|()| receive(socket, limit));
    net::tcp_close(socket);
    read(&answer?, limit)
}

fn send(socket: u32, mut data: &[u8]) -> Option<()> {
    let start = uptime_ms();
    while !data.is_empty() {
        let n = net::tcp_send(socket, data);
        if n == u32::MAX || uptime_ms().wrapping_sub(start) > TIME_MS {
            return None;
        }
        if n == 0 {
            anyos_std::process::sleep(5);
        }
        data = data.get(n as usize..)?;
    }
    Some(())
}

fn receive(socket: u32, limit: usize) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut buf = alloc::vec![0u8; 16 * 1024];
    let start = uptime_ms();
    loop {
        if out.len() > limit + HEADER || uptime_ms().wrapping_sub(start) > TIME_MS {
            return None;
        }
        // Zero is the end. A pause of three seconds counts as a failure.
        match net::tcp_recv(socket, &mut buf) {
            0 => return Some(out),
            u32::MAX => return complete(&out).then_some(out),
            n => out.extend_from_slice(buf.get(..n as usize)?),
        }
        if complete(&out) {
            return Some(out);
        }
    }
}

fn header(answer: &[u8]) -> Option<(&str, &[u8])> {
    let end = answer.windows(4).take(HEADER).position(|four| four == b"\r\n\r\n")?;
    Some((core::str::from_utf8(&answer[..end]).ok()?, &answer[end + 4..]))
}

fn field<'a>(header: &'a str, name: &str) -> Option<&'a str> {
    header.lines().skip(1).filter_map(|line| line.split_once(':')).find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.trim())
}

fn length(header: &str) -> Option<usize> {
    field(header, "content-length")?.parse().ok()
}

fn complete(answer: &[u8]) -> bool {
    header(answer).is_some_and(|(header, body)| length(header).is_some_and(|length| body.len() >= length))
}

fn read(answer: &[u8], limit: usize) -> Option<Answer> {
    let (header, body) = header(answer)?;
    let status = header.lines().next()?.split(' ').nth(1)?;
    match status {
        "200" => {
            let whole = length(header).is_none_or(|length| length == body.len());
            (whole && body.len() <= limit).then(|| Answer::File(body.into()))
        }
        "301" | "302" | "303" | "307" | "308" => Some(Answer::Moved(field(header, "location")?.into())),
        _ => None,
    }
}

/// Name of the server and path. Another port is not allowed.
fn parts(url: &str) -> Option<(&str, &str)> {
    let rest = url.get(7..).filter(|_| url[..7].eq_ignore_ascii_case("http://"))?;
    let (host, path) = rest.find(['/', '?']).map_or((rest, "/"), |at| rest.split_at(at));
    let host = host.strip_suffix(":80").unwrap_or(host);
    let good = (1..=253).contains(&host.len()) && host.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b));
    let path_good = path.starts_with('/') && path.bytes().all(|b| b.is_ascii_graphic());
    (good && path_good).then_some((host, path))
}

/// Not this computer, not the local network, not a group of computers.
fn is_public(ip: [u8; 4]) -> bool {
    !matches!(
        ip,
        [0 | 10 | 127, ..]
            | [100, 64..=127, ..]
            | [169, 254, ..]
            | [172, 16..=31, ..]
            | [192, 168, ..]
            | [192, 0, 0 | 2, _]
            | [198, 18 | 19, ..]
            | [198, 51, 100, _]
            | [203, 0, 113, _]
            | [224..=255, ..]
    )
}
