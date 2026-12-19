// SPDX-License-Identifier: MIT
use alloc::{format, string::String, vec::Vec};
pub(super) enum Redirect {
    Code(String),
    Error(String),
    Ignore,
}

/// Parse `GET /?code=…&state=… HTTP/1.1`. Requests that are not the
/// redirect (favicon, probes) are ignored; a wrong `state` is an error.
pub(super) fn parse_redirect(request: &str, expected_state: &str) -> Redirect {
    let line = request.lines().next().unwrap_or("");
    let mut parts = line.split_whitespace();
    if parts.next() != Some("GET") {
        return Redirect::Ignore;
    }
    let target = parts.next().unwrap_or("");
    let Some(query) = target.strip_prefix("/?") else {
        return Redirect::Ignore;
    };

    let (mut code, mut state, mut error, mut desc) = (None, None, None, String::new());
    for pair in query.split('&') {
        let Some((k, v)) = pair.split_once('=') else {
            continue;
        };
        let v = percent_decode(&v.replace('+', " "));
        match k {
            "code" if code.is_some() || error.is_some() => {
                return Redirect::Error("Ambiguous sign-in response.".into())
            }
            "error" if error.is_some() || code.is_some() => {
                return Redirect::Error("Ambiguous sign-in response.".into())
            }
            "state" if state.is_some() => {
                return Redirect::Error("Ambiguous sign-in response.".into())
            }
            "code" => code = Some(v),
            "state" => state = Some(v),
            "error" => error = Some(v),
            "error_description" => desc = v,
            _ => {}
        }
    }
    if state.as_deref() != Some(expected_state) {
        return Redirect::Error(String::from(
            "The sign-in response did not match the request.",
        ));
    }
    if let Some(e) = error {
        return Redirect::Error(format!(
            "{}: {}",
            e,
            desc.chars().take(200).collect::<String>()
        ));
    }
    match code {
        Some(c) if !c.is_empty() => Redirect::Code(c),
        _ => Redirect::Ignore,
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hi = (b[i + 1] as char).to_digit(16);
            let lo = (b[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (hi, lo) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(super) fn start_response(request: &str, entry: &str, authorize: &str) -> Option<String> {
    let mut request = request.lines().next()?.split_ascii_whitespace();
    if request.next()? != "GET"
        || request.next()? != entry
        || !authorize.starts_with("https://")
        || authorize.chars().any(char::is_control)
    {
        return None;
    }
    Some(format!("HTTP/1.1 302 Found\r\nLocation: {authorize}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_launch_redirect_preserves_full_target() {
        let url = format!("https://example.invalid/?scope={}", "a".repeat(900));
        let reply = start_response("GET /signin/test HTTP/1.1", "/signin/test", &url).unwrap();
        assert!(reply.contains(&url));
        assert!(reply.contains("Cache-Control: no-store"));
        assert!(start_response("GET /signin/other HTTP/1.1", "/signin/test", &url).is_none());
        assert!(start_response("GET / HTTP/1.1", "/", "https://example.invalid/\r\n").is_none());
    }
    #[test]
    fn only_root_get_is_a_callback() {
        for uri in [
            "GET /favicon.ico",
            "POST /?code=x&state=y",
            "GET /other?code=x&state=y",
        ] {
            assert!(matches!(parse_redirect(uri, "y"), Redirect::Ignore));
        }
    }
    #[test]
    fn validates_state_and_code() {
        for query in [
            "code=x",
            "code=x&state=z",
            "state=y&code=x&code=w",
            "state=y&state=y&code=x",
            "code=x&state=y&error=denied",
        ] {
            assert!(matches!(
                parse_redirect(&format!("GET /?{query} HTTP/1.1"), "y"),
                Redirect::Error(_)
            ));
        }
        assert!(
            matches!(parse_redirect("GET /?state=y&code=x%2By HTTP/1.1","y"), Redirect::Code(c) if c=="x+y")
        );
        assert!(
            matches!(parse_redirect("GET /?state=y&error=denied HTTP/1.1","y"), Redirect::Error(e) if e.contains("denied"))
        );
    }
}
