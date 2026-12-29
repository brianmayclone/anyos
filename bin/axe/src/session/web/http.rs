//! One exchange for a test origin already checked by the launcher.
use anyos_std::{format, vec, String, Vec};
use libhttps::{Connection, Timeouts};
use libhttpwire::{request, response, url::Url};
use libwebwire::broker::{Request, Response};

const HEAD: usize = 16 * 1024;
const BODY: usize = 512 * 1024;
const LIMITS: Timeouts = Timeouts { resolve: 2000, connect: 2000, send: 2000, receive: 3000, total: 8000 };

fn request_head(req: &Request, url: &Url) -> Option<String> {
    let mut defaults = vec![("Connection", String::from("close")), ("Accept-Encoding", "identity".into())];
    match req.method.as_str() {
        "GET" | "HEAD" if req.body.is_empty() => {}
        "POST" if req.body.len() <= BODY => defaults.push(("Content-Length", format!("{}", req.body.len()))),
        _ => return None,
    }
    // Let the wire library write Host. Only forward these fields, once each.
    for (name, value) in &req.headers {
        let field =
            ["Accept", "Content-Type", "Origin", "Referer"].into_iter().find(|key| key.eq_ignore_ascii_case(name))?;
        if defaults.iter().any(|(key, _)| *key == field)
            || value.len() > HEAD
            || value.bytes().any(|b| b.is_ascii_control())
        {
            return None;
        }
        if matches!(field, "Origin" | "Referer") && Url::parse(value).ok()?.user.is_some() {
            return None;
        }
        defaults.push((field, value.clone()));
    }
    let text = request::Request { method: &req.method, url, headers: &[], defaults, foreign: false }.head();
    (text.len() <= HEAD).then_some(text)
}

fn response_head(head: &response::Head) -> Option<Response> {
    if !(200..=599).contains(&head.status) || !matches!(head.version.as_str(), "1.0" | "1.1") {
        return None;
    }
    let mut headers = Vec::new();
    for line in head.text.lines().skip(1).take_while(|line| !line.is_empty()) {
        let (key, value) = request::header(line)?;
        let name = key.to_ascii_lowercase();
        let value = value.unwrap_or("");
        match name.as_str() {
            "content-encoding" if !value.eq_ignore_ascii_case("identity") => return None,
            "transfer-encoding" if !value.eq_ignore_ascii_case("chunked") || head.value("content-length").is_some() => {
                return None
            }
            // Preserve repeated CORS fields for the caller's policy check.
            "content-type"
            | "location"
            | "x-content-type-options"
            | "access-control-allow-origin"
            | "access-control-allow-credentials"
            | "access-control-allow-headers"
            | "access-control-allow-methods"
            | "access-control-expose-headers"
            | "access-control-max-age" => {
                headers.push((name, String::from(value)));
            }
            _ => {}
        }
    }
    // Report 3xx as received. Never follow a Location or store cookies.
    Some(Response { status: head.status.into(), headers, body: Vec::new() })
}

pub(super) fn exchange(req: Request, wanted: fn() -> bool) -> Option<Response> {
    if !wanted() || req.url.len() > HEAD {
        return None;
    }
    let url = Url::parse(&req.url).ok()?;
    if url.user.is_some() {
        return None;
    }
    let text = request_head(&req, &url)?;
    let mut socket = Connection::open(&url.host, url.port, url.https, LIMITS, wanted).ok()?;
    #[cfg(target_os = "none")]
    socket.enable_interruptible_reads();
    if !wanted() {
        return None;
    }
    socket.send(text.as_bytes()).ok()?;
    for chunk in req.body.chunks(8192) {
        if !wanted() {
            return None;
        }
        socket.send(chunk).ok()?;
    }

    let mut buf = vec![0; HEAD];
    let mut used = 0;
    let end = loop {
        if used == HEAD || !wanted() {
            return None;
        }
        let n = socket.read(&mut buf[used..]);
        if n <= 0 {
            return None;
        }
        used += n as usize;
        if let Some(end) = response::head_end(&buf[..used]) {
            break end;
        }
    };
    let head = response::Head::parse(&buf[..end])?;
    let mut reply = response_head(&head)?;
    let mut body = head.body(&req.method)?;
    if matches!(body, response::Body::Length(n) if n > BODY as u64) {
        return None;
    }
    body.feed(&buf[end..used], &mut reply.body)?;
    // Count chunk framing and trailers too, even if they yield no body bytes.
    while !body.done() {
        if reply.body.len() > BODY || used > BODY + 2 * HEAD || !wanted() {
            return None;
        }
        match socket.read(&mut buf) {
            0 if body.may_end() => break,
            n if n > 0 => {
                used += n as usize;
                body.feed(&buf[..n as usize], &mut reply.body)?;
            }
            _ => return None,
        }
    }
    (wanted() && reply.body.len() <= BODY && used <= BODY + 2 * HEAD).then_some(reply)
}
