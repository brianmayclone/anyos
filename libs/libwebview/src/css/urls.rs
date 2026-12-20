use alloc::string::String;

/// Resolve external stylesheet URLs while copying all surrounding UTF-8
/// verbatim. Byte indices at ASCII delimiters are always string boundaries.
pub fn rewrite_urls(css: &str, mut resolve: impl FnMut(&str) -> String) -> String {
    let bytes = css.as_bytes();
    let mut out = String::with_capacity(css.len());
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        if matches!(bytes[i], b'\'' | b'"') {
            i = quoted_end(bytes, i + 1, bytes[i]).saturating_add(1);
            continue;
        }
        if bytes[i..].starts_with(b"/*") {
            let Some(end) = css[i + 2..].find("*/") else {
                break;
            };
            i += end + 4;
            continue;
        }
        if !matches!(bytes[i], b'u' | b'U')
            || !bytes[i..]
                .get(..4)
                .is_some_and(|s| s.eq_ignore_ascii_case(b"url("))
            || (i > 0
                && (bytes[i - 1].is_ascii_alphanumeric() || matches!(bytes[i - 1], b'-' | b'_')))
        {
            i += 1;
            continue;
        }
        i += 4;
        while bytes.get(i).is_some_and(u8::is_ascii_whitespace) {
            i += 1;
        }
        let quoted = matches!(bytes.get(i), Some(b'"' | b'\''));
        let first = i + usize::from(quoted);
        if quoted {
            i = quoted_end(bytes, first, bytes[i]);
        } else {
            while i < bytes.len() && bytes[i] != b')' && !bytes[i].is_ascii_whitespace() {
                i += if bytes[i] == b'\\' { 2 } else { 1 };
            }
        }
        let last = i;
        i += usize::from(quoted);
        while bytes.get(i).is_some_and(u8::is_ascii_whitespace) {
            i += 1;
        }
        if bytes.get(i) == Some(&b')') {
            out.push_str(&css[start..first]);
            out.push_str(&resolve(&css[first..last]));
            start = last;
            i += 1;
        }
    }
    out.push_str(&css[start..]);
    out
}

fn quoted_end(bytes: &[u8], mut i: usize, quote: u8) -> usize {
    while i < bytes.len() && bytes[i] != quote {
        i += if bytes[i] == b'\\' { 2 } else { 1 };
    }
    i
}

#[cfg(all(test, feature = "host"))]
#[test]
fn rewrite_only_url_payloads_without_reencoding_generated_content() {
    let input = r#"a{background:URL( "é.png" )} b::before{content:"• 動画 url(x)"} /*url(y)*/ c{mask:url(a.svg)}"#;
    let output = rewrite_urls(input, |url| alloc::format!("/img/{url}"));
    assert_eq!(
        output,
        r#"a{background:URL( "/img/é.png" )} b::before{content:"• 動画 url(x)"} /*url(y)*/ c{mask:url(/img/a.svg)}"#
    );
    let broken = "é URL('no closing quote";
    assert_eq!(rewrite_urls(broken, |_| unreachable!()), broken);
}
