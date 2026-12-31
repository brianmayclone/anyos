//! Responses that need no server: `data:` and `blob:` addresses.
//! https://fetch.spec.whatwg.org/#scheme-fetch

use alloc::string::String;
use alloc::vec::Vec;

use super::http::Reply;
use super::ScriptResponse;

/// The rest of `url` after `scheme`, which includes the colon.
pub(super) fn after_scheme<'a>(url: &'a str, scheme: &str) -> Option<&'a str> {
    url.get(..scheme.len())
        .filter(|start| start.eq_ignore_ascii_case(scheme))
        .map(|_| &url[scheme.len()..])
}

/// A successful response. Its origin is the one of the document.
pub(super) fn reply(url: &str, mime: String, body: Vec<u8>) -> Reply {
    let mut headers = Vec::new();
    if !mime.is_empty() {
        headers.push(("content-type".into(), mime));
    }
    Reply {
        script: None,
        url: url.into(),
        kind: "basic",
        redirected: false,
        response: ScriptResponse { status: 200, body, headers, status_text: "OK".into() },
    }
}

/// Type and content of a `data:` address without its fragment.
/// https://fetch.spec.whatwg.org/#data-url-processor
pub(super) fn data_url(url: &str) -> Option<(String, Vec<u8>)> {
    let (kind, content) = after_scheme(url, "data:")?.split_once(',')?;
    let mut kind = kind.trim_matches(|c: char| c.is_ascii_whitespace());
    let mut body = percent_decode(content);
    if let Some((rest, last)) = kind.rsplit_once(';') {
        if last.trim_start_matches(' ').eq_ignore_ascii_case("base64") {
            kind = rest;
            body = base64_decode(&body)?;
        }
    }
    let essence = kind.split(';').next().unwrap_or("").trim();
    let mime = match essence.split_once('/') {
        Some((group, name)) if !group.is_empty() && !name.is_empty() => String::from(kind),
        _ if kind.starts_with(';') => alloc::format!("text/plain{kind}"),
        _ => String::from("text/plain;charset=US-ASCII"),
    };
    Some((mime, body))
}

/// What a `data:` address contains.
pub fn data_content(url: &str) -> Option<Vec<u8>> {
    data_url(url).map(|(_, body)| body)
}

fn percent_decode(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let digit = |at: usize| bytes.get(at).and_then(|b| (*b as char).to_digit(16));
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        match (bytes[at], digit(at + 1), digit(at + 2)) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                at += 3;
            }
            // The URL parser drops these.
            (b'\t' | b'\n' | b'\r', ..) => at += 1,
            (byte, ..) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    out
}

/// https://infra.spec.whatwg.org/#forgiving-base64-decode
fn base64_decode(input: &[u8]) -> Option<Vec<u8>> {
    let mut digits: Vec<u8> = input.iter().copied().filter(|b| !b.is_ascii_whitespace()).collect();
    if digits.len() % 4 == 0 {
        for _ in 0..2 {
            if digits.last() == Some(&b'=') {
                digits.pop();
            }
        }
    }
    if digits.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(digits.len() / 4 * 3 + 2);
    let (mut buffer, mut bits) = (0u32, 0);
    for digit in digits {
        let value = match digit {
            b'A'..=b'Z' => digit - b'A',
            b'a'..=b'z' => digit - b'a' + 26,
            b'0'..=b'9' => digit - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        buffer = buffer << 6 | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_addresses_carry_their_type_and_content() {
        let read = |url: &str| data_url(url).map(|(mime, body)| (mime, String::from_utf8_lossy(&body).into_owned()));
        let is = |mime: &str, body: &str| Some((String::from(mime), String::from(body)));
        assert_eq!(read("data:text/javascript,1"), is("text/javascript", "1"));
        assert_eq!(read("DATA:text/plain;charset=utf-8,a%20b,c"), is("text/plain;charset=utf-8", "a b,c"));
        assert_eq!(read("data:,x%zz"), is("text/plain;charset=US-ASCII", "x%zz"));
        assert_eq!(read("data:;charset=x,"), is("text/plain;charset=x", ""));
        assert_eq!(read("data:nonsense,a"), is("text/plain;charset=US-ASCII", "a"));
        assert_eq!(read("data:text/a; BASE64,aGk%3D"), is("text/a", "hi"));
        assert_eq!(read("data:text/a;base64,aGk"), is("text/a", "hi"));
        assert_eq!(read("data:text/a;base64,a"), None);
        assert_eq!(read("data:text/a;base64,a*=="), None);
        assert_eq!(read("data:text/plain"), None);
        assert_eq!(read("dat"), None);
    }
}
