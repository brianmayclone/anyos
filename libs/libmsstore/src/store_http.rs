//! HTTPS transport for the Store worker. Catalog queries stay on Microsoft's
//! server. Installer bytes go to a temporary sink whose caller must verify the
//! digest before use. This module never logs queries or signed URLs.

use alloc::{format, vec, vec::Vec};
use anyos_std::sys::uptime_ms;
use libhttps::{Connection, Timeouts};
use libhttpwire::{
    request::Request,
    response::{head_end, Body, Head},
    url::Url,
};

const BASE: &str = "https://storeedgefd.dsx.mp.microsoft.com/v9.0/";
const MAX_HEAD: usize = 32 * 1024;
pub(crate) const MAX_FILE: usize = 512 * 1024 * 1024;
const DOWNLOAD_BASE_MS: u32 = 300_000;
// Only the first 256 MiB earn extra time. Even larger installers must
// finish in under 75 minutes, regardless of how often data arrives.
const TIMED_BYTES: usize = 256 * 1024 * 1024;
const BYTES_PER_MS: usize = 64;

/// An oversized response is distinct from a failed transfer. Never expose
/// a partial body to a catalog parser or installer.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Response<T> {
    Complete(T),
    TooLarge,
}

pub fn catalog(
    path: &str,
    post: Option<&str>,
    max: usize,
    budget: u32,
    wanted: fn() -> bool,
) -> Option<Response<Vec<u8>>> {
    if path.is_empty()
        || path.len() > 256
        || path.starts_with('/')
        || path.contains("..")
        || !path
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"/?=-_.&".contains(&c))
        || post.is_some_and(|s| s.len() > 8192)
    {
        return None;
    }
    let url = Url::parse(&format!("{BASE}{path}")).ok()?;
    let transfer = Transfer::new(max.min(512 * 1024), budget.min(20_000), wanted, true);
    let mut result = Vec::new();
    let response = transfer.run(url, post, |part, _| {
        if result.try_reserve(part.len()).is_err() {
            return false;
        }
        result.extend_from_slice(part);
        true
    })?;
    Some(match response {
        Response::Complete(()) => Response::Complete(result),
        Response::TooLarge => Response::TooLarge,
    })
}

pub fn download(url: &str, chunk: impl FnMut(&[u8], Option<u64>) -> bool) -> bool {
    if !valid_address(url) || !url.starts_with("https://") {
        return false;
    }
    let Ok(url) = Url::parse(url) else {
        return false;
    };
    Transfer::new(MAX_FILE, DOWNLOAD_BASE_MS, || true, false)
        .run(url, None, chunk)
        == Some(Response::Complete(()))
}

fn valid_address(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 8192
        && text
            .bytes()
            .all(|b| b.is_ascii_graphic() && !b"\\#".contains(&b))
}

pub(crate) fn safe_server(url: &Url) -> bool {
    url.https
        && url.port == 443
        && url.user.is_none()
        && url.host.contains('.')
        && url
            .host
            .rsplit('.')
            .next()
            .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphabetic()))
        && url.host.split('.').all(|s| {
            !s.is_empty()
                && s.len() <= 63
                && !s.starts_with('-')
                && !s.ends_with('-')
                && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

fn redirect(from: &Url, location: &str) -> Option<Url> {
    if !valid_address(location) {
        return None;
    }
    let next = from.follow(location).ok()?;
    let known = matches!(
        (from.host.as_str(), next.host.as_str()),
        ("github.com", "release-assets.githubusercontent.com")
            | ("www.sumatrapdfreader.org", "files.sumatrapdfreader.org")
    );
    (safe_server(&next) && (known || from.same_server(&next))).then_some(next)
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
    // A close alone cannot distinguish truncation from a complete response.
    head.body("GET").filter(|b| !matches!(b, Body::Open))
}

// Length counts the remaining payload. For chunked responses only the
// decoded bytes count, even when a chunk spans several reads.
fn decode_part(
    body: &mut Body,
    input: &[u8],
    decoded: &mut Vec<u8>,
    remaining: usize,
) -> Option<Response<()>> {
    decoded.clear();
    if matches!(body, Body::Length(n) if *n > remaining as u64) {
        return Some(Response::TooLarge);
    }
    body.feed(input, decoded)?;
    if decoded.len() > remaining {
        return Some(Response::TooLarge);
    }
    Some(Response::Complete(()))
}

struct Transfer {
    max: usize,
    start: u32,
    accepted: usize,
    budget: u32,
    wanted: fn() -> bool,
    catalog: bool,
    retry_dns: bool,
}

impl Transfer {
    fn new(max: usize, budget: u32, wanted: fn() -> bool, catalog: bool) -> Self {
        Self {
            max,
            budget,
            start: uptime_ms(),
            accepted: 0,
            wanted,
            catalog,
            retry_dns: !catalog,
        }
    }

    // Use cumulative counts so small fragments get the same allowance.
    fn accept(&mut self, received: usize) -> u32 {
        if self.catalog {
            return 0;
        }
        let bytes = received.min(TIMED_BYTES);
        let extra = (bytes / BYTES_PER_MS).saturating_sub(self.accepted / BYTES_PER_MS) as u32;
        self.accepted = self.accepted.max(bytes);
        self.budget = self.budget.saturating_add(extra);
        extra
    }

    fn time_left(&self, now: u32) -> Option<u32> {
        self.budget
            .checked_sub(now.wrapping_sub(self.start))
            .filter(|&n| n > 0 && (self.wanted)())
    }

    fn remaining(&self) -> Option<u32> {
        self.time_left(uptime_ms())
    }

    // One extra lookup per installer, shared across redirects. A failed
    // resolution precedes TCP and HTTP, so this never replays a request.
    fn open<T>(&mut self, mut connect: impl FnMut(Timeouts) -> libhttps::Result<T>) -> Option<T> {
        loop {
            let total = self.remaining()?;
            let limits = Timeouts {
                resolve: total.min(5000),
                connect: total.min(5000),
                send: total.min(5000),
                receive: total.min(if self.catalog { 8000 } else { 20_000 }),
                total,
            };
            match connect(limits) {
                Ok(connection) => return Some(connection),
                Err(libhttps::DNS_FAILED) if self.retry_dns => self.retry_dns = false,
                Err(_) => return None,
            }
        }
    }

    fn request(&mut self, url: &Url, post: Option<&str>) -> Option<Connection> {
        if !safe_server(url) {
            return None;
        }
        let wanted = self.wanted;
        let mut connection = self.open(|limits| Connection::open(&url.host, 443, true, limits, wanted))?;
        #[cfg(target_os = "none")]
        connection.enable_interruptible_reads();
        self.remaining()?;
        let mut defaults = vec![
            ("User-Agent", "anyOS Store/0.6".into()),
            ("Accept-Encoding", "identity".into()),
            ("Connection", "close".into()),
        ];
        if self.catalog {
            defaults.push(("Version", "1.6.0".into()));
            defaults.push(("Accept", "application/json".into()));
        }
        if let Some(body) = post {
            defaults.push(("Content-Type", "application/json".into()));
            defaults.push(("Content-Length", format!("{}", body.len())));
        }
        let request = Request {
            method: if post.is_some() { "POST" } else { "GET" },
            url,
            headers: &[],
            defaults,
            foreign: false,
        };
        connection.send(request.head().as_bytes()).ok()?;
        if let Some(body) = post {
            self.remaining()?;
            connection.send(body.as_bytes()).ok()?;
        }
        Some(connection)
    }

    fn read(&self, conn: &mut Connection, data: &mut [u8]) -> Option<usize> {
        self.remaining()?;
        let n = conn.read(data);
        self.remaining()?;
        (n > 0).then_some(n as usize)
    }

    fn run(
        mut self,
        mut url: Url,
        post: Option<&str>,
        mut chunk: impl FnMut(&[u8], Option<u64>) -> bool,
    ) -> Option<Response<()>> {
        let mut buf = vec![0; MAX_HEAD];
        for hop in 0..=4 {
            let mut conn = self.request(&url, post)?;
            let mut used = 0;
            let end = loop {
                if used == MAX_HEAD {
                    return None;
                }
                let old = used;
                used += self.read(&mut conn, &mut buf[used..])?;
                // Recheck the last CRLF if the separator straddled two reads.
                let start = old.saturating_sub(4);
                if let Some(n) = head_end(&buf[start..used]) {
                    break start + n;
                }
            };
            let head = Head::parse(&buf[..end])?;
            if let Some(location) = head.redirect() {
                if self.catalog || hop == 4 || head.values("location").count() != 1 {
                    return None;
                }
                url = redirect(&url, location)?;
                continue;
            }
            let mut body = framing(&head)?;
            let total = match &body {
                Body::Length(n) => Some(*n),
                _ => None,
            };
            let mut received = 0;
            let mut decoded = Vec::with_capacity(MAX_HEAD);
            let mut input = &buf[end..used];
            loop {
                let remaining = self.max - received;
                if decode_part(&mut body, input, &mut decoded, remaining)? == Response::TooLarge {
                    return Some(Response::TooLarge);
                }
                received += decoded.len();
                if !decoded.is_empty() && !chunk(&decoded, total) {
                    return None;
                }
                let extra = self.accept(received);
                #[cfg(target_os = "none")]
                if extra != 0 {
                    conn.extend_total_timeout(extra);
                }
                #[cfg(not(target_os = "none"))]
                let _ = extra;
                if body.done() {
                    self.remaining()?;
                    return (received > 0).then_some(Response::Complete(()));
                }
                let n = self.read(&mut conn, &mut buf)?;
                input = &buf[..n];
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_failed_installer_lookup_gets_one_retry_across_redirects() {
        let mut file = Transfer::new(MAX_FILE, DOWNLOAD_BASE_MS, || true, false);
        let mut calls = 0;
        let first = file.open(|limits| {
            assert!(limits.total <= DOWNLOAD_BASE_MS);
            calls += 1;
            if calls == 1 { Err(libhttps::DNS_FAILED) } else { Ok(42) }
        });
        assert_eq!(first, Some(42));
        assert_eq!(calls, 2);
        assert_eq!(file.open::<()>(|_| {
            calls += 1;
            Err(libhttps::DNS_FAILED)
        }), None);
        assert_eq!(calls, 3);
    }

    #[test]
    fn never_retry_catalog_or_transport_errors() {
        for (catalog, error) in [(true, libhttps::DNS_FAILED), (false, "Timeout"),
                                 (false, "Cannot connect to server"), (false, "TLS error")] {
            let mut transfer = Transfer::new(1024, 20_000, || true, catalog);
            let mut calls = 0;
            assert_eq!(transfer.open::<()>(|_| {
                calls += 1;
                Err(error)
            }), None);
            assert_eq!(calls, 1);
        }
    }

    #[test]
    fn only_payload_bytes_extend_download_time() {
        let mut file = Transfer::new(MAX_FILE, DOWNLOAD_BASE_MS, || true, false);
        file.start = u32::MAX - 100;
        let edge = file.start.wrapping_add(DOWNLOAD_BASE_MS);
        assert_eq!(file.time_left(edge), None);
        assert_eq!(file.accept(63), 0);
        assert_eq!(file.accept(64), 1);
        assert_eq!(file.accept(64), 0);
        assert_eq!(file.time_left(edge), Some(1));
        assert_eq!(file.time_left(edge + 1), None);
        assert_eq!(file.accept(3_846_144), 60_095);
        assert_eq!(file.time_left(edge + 30_000), Some(30_096));
        file.accept(TIMED_BYTES);
        assert_eq!(file.accept(MAX_FILE), 0);
        assert_eq!(file.time_left(edge + 4_194_303), Some(1));
        assert_eq!(file.time_left(edge + 4_194_304), None);
        let mut catalog = Transfer::new(524288, 20_000, || true, true);
        catalog.start = 100;
        assert_eq!(catalog.accept(catalog.max), 0);
        assert_eq!(catalog.time_left(20_100), None);
        file.wanted = || false;
        assert_eq!(file.time_left(edge), None);
    }

    #[test]
    fn only_known_https_hops_without_credentials() {
        let from = Url::parse("https://github.com/project/download").unwrap();
        let asset = redirect(
            &from,
            "https://release-assets.githubusercontent.com/a?sig=x%2By&v=1",
        )
        .unwrap();
        assert_eq!(asset.target, "/a?sig=x%2By&v=1");
        assert!(redirect(&from, "/next").is_some());
        for bad in [
            "http://github.com/a",
            "https://github.com:81/a",
            "//evil.example/file",
            "https://u@github.com/a",
            "/a\r\nX: y",
        ] {
            assert!(redirect(&from, bad).is_none());
        }
    }

    #[test]
    fn only_the_publisher_can_redirect_to_its_file_host() {
        let publisher = Url::parse("https://www.sumatrapdfreader.org/download").unwrap();
        let other = Url::parse("https://example.org/download").unwrap();
        let asset = "https://files.sumatrapdfreader.org/setup.exe";
        assert!(redirect(&publisher, asset).is_some());
        assert!(redirect(&other, asset).is_none());
        assert!(redirect(&publisher, "http://files.sumatrapdfreader.org/setup.exe").is_none());
        assert!(redirect(
            &publisher,
            "https://files.sumatrapdfreader.org.example.org/setup.exe"
        )
        .is_none());
    }

    #[test]
    fn oversized_bodies_are_distinct_from_invalid_framing() {
        let mut part = Vec::new();
        let mut fixed = Body::Length(4);
        assert_eq!(decode_part(&mut fixed, b"", &mut part, 3), Some(Response::TooLarge));
        assert_eq!(decode_part(&mut fixed, b"abcd", &mut part, 4), Some(Response::Complete(())));
        let head = Head::parse(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n").unwrap();
        let mut chunks = framing(&head).unwrap();
        assert_eq!(decode_part(&mut chunks, b"4\r\nab", &mut part, 3), Some(Response::Complete(())));
        assert_eq!(decode_part(&mut chunks, b"cd\r\n0\r\n\r\n", &mut part, 1), Some(Response::TooLarge));
        assert_eq!(decode_part(&mut framing(&head).unwrap(), b"X", &mut part, 3), None);
    }

    #[test]
    fn only_complete_uncompressed_bodies() {
        for fields in [
            "",
            "Content-Encoding: gzip\r\nContent-Length: 3",
            "Transfer-Encoding: chunked\r\nContent-Length: 3",
        ] {
            let head =
                Head::parse(format!("HTTP/1.1 200 OK\r\n{fields}\r\n\r\n").as_bytes()).unwrap();
            assert!(framing(&head).is_none());
        }
    }
}
