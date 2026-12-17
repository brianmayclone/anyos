//! Single-origin HTTP POSTs. Cloud secrets never go through the local adapter
//! or a redirect. The TLS engine authenticates the peer before writing data.
use crate::{Profile, Provider, Result};
use alloc::{format, string::String, vec::Vec};
use zeroize::Zeroizing;

const MAX_RESPONSE: usize = 1024 * 1024;
fn transact(host: &str, port: u16, secure: bool, req: &[u8]) -> Result<(u16, String)> {
    libhttps::exchange(host, port, secure, req, |recv| {
        Reader {
            buf: [0; 4096],
            start: 0,
            end: 0,
            total: 0,
            recv,
        }
        .response()
    })
}

struct Reader<F> {
    buf: [u8; 4096],
    start: usize,
    end: usize,
    total: usize,
    recv: F,
}
impl<F: FnMut(&mut [u8]) -> i32> Reader<F> {
    fn byte(&mut self) -> Result<u8> {
        if self.start == self.end {
            let n = (self.recv)(&mut self.buf);
            if n <= 0 {
                return Err("Incomplete HTTP response");
            }
            self.start = 0;
            self.end = n as usize;
        }
        self.total += 1;
        if self.total > MAX_RESPONSE {
            return Err("Response too large");
        }
        self.start += 1;
        Ok(self.buf[self.start - 1])
    }
    fn line(&mut self) -> Result<String> {
        let mut line = Vec::new();
        loop {
            let c = self.byte()?;
            if c == b'\r' && self.byte()? == b'\n' {
                break;
            }
            if c < 32 && c != b'\t' || line.len() >= 8192 {
                return Err("Invalid HTTP header");
            }
            line.push(c);
        }
        String::from_utf8(line).map_err(|_| "Invalid HTTP header")
    }
    fn response(&mut self) -> Result<(u16, String)> {
        let status = self.line()?;
        let mut fields = status.split_ascii_whitespace();
        if !matches!(fields.next(), Some("HTTP/1.1" | "HTTP/1.0")) {
            return Err("Invalid response");
        }
        let code = fields
            .next()
            .and_then(|s| s.parse::<u16>().ok())
            .ok_or("Missing status")?;
        if code != 200 {
            return Ok((code, String::new()));
        }
        let (mut length, mut chunked) = (None, false);
        loop {
            let line = self.line()?;
            if line.is_empty() {
                break;
            }
            let (k, v) = line.split_once(':').ok_or("Missing header value")?;
            if k.eq_ignore_ascii_case("content-length") {
                if length.is_some() || chunked {
                    return Err("Ambiguous response");
                }
                length = Some(v.trim().parse::<usize>().map_err(|_| "Invalid length")?);
            } else if k.eq_ignore_ascii_case("transfer-encoding") {
                if length.is_some() || chunked || !v.trim().eq_ignore_ascii_case("chunked") {
                    return Err("Unsupported transfer");
                }
                chunked = true;
            }
        }
        let mut out = Vec::new();
        loop {
            let count = if chunked {
                let line = self.line()?;
                usize::from_str_radix(line.split(';').next().unwrap_or("").trim(), 16)
                    .map_err(|_| "Invalid chunk")?
            } else {
                length.ok_or("Missing response length")?
            };
            if count > MAX_RESPONSE - self.total {
                return Err("Response too large");
            }
            for _ in 0..count {
                out.push(self.byte()?)
            }
            if !chunked {
                break;
            }
            if count == 0 {
                while !self.line()?.is_empty() {}
                break;
            }
            if !self.line()?.is_empty() {
                return Err("Invalid chunk ending");
            }
        }
        Ok((code, String::from_utf8(out).map_err(|_| "Invalid UTF-8")?))
    }
}

pub fn check(provider: Provider) -> Result<u16> {
    let host = provider.cloud_host().ok_or("Use a cloud provider")?;
    let request = format!("GET /v1/models HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
    transact(host, 443, true, request.as_bytes()).map(|r| r.0)
}

pub(crate) fn post(profile: &Profile, key: &str, body: &str) -> Result<String> {
    let secure = profile.provider.cloud_host().is_some();
    let host = profile.provider.cloud_host().unwrap_or("127.0.0.1");
    let port = if secure { 443 } else { profile.port };
    let (path, auth) = match profile.provider {
        Provider::OpenAI => ("/v1/responses", format!("Authorization: Bearer {key}\r\n")),
        Provider::Claude => (
            "/v1/messages",
            format!("x-api-key: {key}\r\nanthropic-version: 2023-06-01\r\n"),
        ),
        Provider::Local => ("/v1/chat/completions", String::new()),
        Provider::Native => return Err("Native models use no network"),
    };
    let auth = Zeroizing::new(auth);
    let req=Zeroizing::new(format!("POST {path} HTTP/1.1\r\nHost: {host}:{port}\r\nContent-Type: application/json\r\nAccept: application/json\r\nAccept-Encoding: identity\r\nConnection: close\r\n{}Content-Length: {}\r\n\r\n{body}",auth.as_str(),body.len()));
    match transact(host, port, secure, req.as_bytes())? {
        (200, s) => Ok(s),
        (401 | 403, _) => Err("Access denied. Check the API key and model"),
        (429, _) => Err("Provider rate or quota limit"),
        (404, _) => Err("Model or API unavailable"),
        _ => Err("Inference request failed"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn response(mut data: &[u8]) -> Result<(u16, String)> {
        Reader {
            buf: [0; 4096],
            start: 0,
            end: 0,
            total: 0,
            recv: |buf: &mut [u8]| {
                let n = data.len().min(3);
                buf[..n].copy_from_slice(&data[..n]);
                data = &data[n..];
                n as i32
            },
        }
        .response()
    }
    #[test]
    fn fragmented() {
        assert_eq!(response(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nhe\r\n3;foo=1\r\nllo\r\n0\r\n\r\n").unwrap().1,"hello");
        assert!(response(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nx").is_err());
        assert!(response(
            b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\nTransfer-Encoding: chunked\r\n\r\nx"
        )
        .is_err());
        assert_eq!(
            response(b"HTTP/1.1 302 Found\r\nLocation: https://example.com/\r\n\r\n")
                .unwrap()
                .0,
            302
        );
    }
    #[test]
    #[ignore = "real unauthenticated HTTPS only"]
    fn handshake() {
        for p in [Provider::OpenAI, Provider::Claude] {
            let code = check(p).unwrap();
            std::println!("{p:?} unauthenticated {code}");
            assert!(matches!(code, 401 | 403));
        }
    }
}
