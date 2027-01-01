//! One authenticated GET from the configured mirror. Never follow redirects.
use alloc::{format, vec, vec::Vec};
use anyos_std::sys::uptime_ms;
use libhttps::{Connection, Timeouts};
use libhttpwire::{
    request::Request,
    response::{head_end, Body, Head},
    url::Url,
};

const MAX_HEAD: usize = 32 * 1024;
const MAX_INDEX: usize = 4 * 1024 * 1024;
const TOTAL_MS: u32 = 30_000;

fn index_url(base: &str) -> Option<Url> {
    if base.len() > 2048
        || !base
            .bytes()
            .all(|b| b.is_ascii_graphic() && !b"?#\\".contains(&b))
    {
        return None;
    }
    let mut url = Url::parse(base).ok()?;
    if !url.https
        || url.user.is_some()
        || base.split_once("://")?.1.split('/').next()?.ends_with(':')
        || !url.host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return None;
    }
    url.target = format!("{}/index.json", url.target.trim_end_matches('/'));
    Some(url)
}

pub fn valid_base(base: &str) -> bool {
    index_url(base).is_some()
}

fn framing(head: &Head) -> Option<Body> {
    if head.status != 200
        || head
            .values("content-encoding")
            .any(|v| !v.eq_ignore_ascii_case("identity"))
        || head.values("transfer-encoding").count() > 1
        || head.value("transfer-encoding").is_some_and(|v| {
            !v.eq_ignore_ascii_case("chunked") || head.value("content-length").is_some()
        })
    {
        return None;
    }
    match head.body("GET")? {
        body @ Body::Length(n) if (1..=MAX_INDEX as u64).contains(&n) => Some(body),
        body @ Body::Chunks(_) => Some(body),
        _ => None,
    }
}

pub fn fetch(base: &str) -> Option<Vec<u8>> {
    let url = index_url(base)?;
    let start = uptime_ms();
    let active = || uptime_ms().wrapping_sub(start) < TOTAL_MS;
    let limits = Timeouts {
        resolve: 5000,
        connect: 5000,
        send: 5000,
        receive: 10_000,
        total: TOTAL_MS,
    };
    let mut conn = Connection::open(&url.host, url.port, true, limits, || true).ok()?;
    if !active() {
        return None;
    }
    let request = Request {
        method: "GET",
        url: &url,
        headers: &[],
        defaults: vec![
            ("Accept", "application/json".into()),
            ("Accept-Encoding", "identity".into()),
            ("Connection", "close".into()),
        ],
        foreign: false,
    };
    conn.send(request.head().as_bytes()).ok()?;
    let mut read = |buf: &mut [u8]| {
        if buf.is_empty() || !active() {
            return None;
        }
        let n = conn.read(buf);
        (n > 0 && active()).then_some(n as usize)
    };

    let mut buf = vec![0; MAX_HEAD];
    let mut used = 0usize;
    let end = loop {
        let from = used.saturating_sub(4);
        used += read(&mut buf[used..])?;
        if let Some(len) = head_end(&buf[from..used]) {
            break from + len;
        }
    };
    let mut body = framing(&Head::parse(&buf[..end])?)?;
    let mut index = Vec::new();
    if let Body::Length(n) = &body {
        index.try_reserve_exact(*n as usize).ok()?;
    }
    let mut decoded = Vec::with_capacity(MAX_HEAD);
    let mut input = &buf[end..used];
    // Bound chunk extensions and trailers as well as the decoded document.
    let mut wire = 0;
    loop {
        wire += input.len();
        if wire > MAX_INDEX + 256 * 1024 {
            return None;
        }
        decoded.clear();
        body.feed(input, &mut decoded)?;
        if decoded.len() > MAX_INDEX - index.len() {
            return None;
        }
        index.try_reserve(decoded.len()).ok()?;
        index.extend_from_slice(&decoded);
        if body.done() {
            return (active() && !index.is_empty()).then_some(index);
        }
        let n = read(&mut buf)?;
        input = &buf[..n];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_stays_on_the_selected_mirror() {
        let url = index_url("https://mirror.example/packages/").unwrap();
        assert_eq!(url.text(), "https://mirror.example/packages/index.json");
        assert_eq!(
            index_url("https://mirror.example").unwrap().target,
            "/index.json"
        );
        for bad in [
            "http://mirror.example",
            "https://user@mirror.example",
            "https://mirror.example:",
            "https://mirror.example/?other",
            "https://mirror.example/#fragment",
            "https://mirror.example/\r\n",
        ] {
            assert!(!valid_base(bad));
        }
    }

    #[test]
    fn only_complete_bounded_identity_responses() {
        let accepted = |text: &str| framing(&Head::parse(text.as_bytes()).unwrap()).is_some();
        assert!(accepted(
            "HTTP/1.1 200 OK\r\nContent-Length: 4194304\r\n\r\n"
        ));
        assert!(accepted(
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n"
        ));
        for bad in [
            "HTTP/1.1 302 Found\r\nContent-Length: 10\r\n\r\n",
            "HTTP/1.1 200 OK\r\nContent-Length: 4194305\r\n\r\n",
            "HTTP/1.1 200 OK\r\nContent-Length: 10\r\nContent-Encoding: gzip\r\n\r\n",
            "HTTP/1.1 200 OK\r\nContent-Length: 10\r\nTransfer-Encoding: chunked\r\n\r\n",
            "HTTP/1.1 200 OK\r\n\r\n",
        ] {
            assert!(!accepted(bad));
        }
    }
}
