//! Values written without spaces.
//!
//! The parts of a value are tokens, and two tokens may follow each other
//! without white space where they cannot be mistaken for one:
//! `calc(1px)calc(2px)`, `var(--width)solid red`, `4px/**/8px`
//! (CSS Syntax 3, section 4). The value parsers of this crate split at white
//! space, so it is added here.

use alloc::borrow::Cow;
use alloc::string::String;

/// The value with a space between neighbours that have none.
pub(super) fn separated(value: &str) -> Cow<'_, str> {
    let bytes = value.as_bytes();
    if !bytes.windows(2).any(|pair| pair == b"/*" || (matches!(pair[0], b')' | b'"' | b'\'') && starts(pair[1]))) {
        return Cow::Borrowed(value);
    }
    let mut out = String::with_capacity(value.len() + 8);
    let mut copied = 0;
    let mut at = 0;
    while at < bytes.len() {
        let end = match bytes[at] {
            quote @ (b'"' | b'\'') => text_end(bytes, at + 1, quote),
            b'(' if at >= 3 && bytes[at - 3..at].eq_ignore_ascii_case(b"url") => {
                let first = bytes[at + 1..].iter().position(|byte| !byte.is_ascii_whitespace()).map(|skip| at + 1 + skip);
                match first {
                    // An address without quotes is a single token.
                    Some(first) if !matches!(bytes[first], b'"' | b'\'') => {
                        bytes[first..].iter().position(|&byte| byte == b')').map_or(bytes.len(), |len| first + len + 1)
                    }
                    _ => {
                        at += 1;
                        continue;
                    }
                }
            }
            b')' => at + 1,
            b'/' if bytes.get(at + 1) == Some(&b'*') => {
                out.push_str(&value[copied..at]);
                out.push(' ');
                at = value[at + 2..].find("*/").map_or(bytes.len(), |len| at + len + 4);
                copied = at;
                continue;
            }
            _ => {
                at += 1;
                continue;
            }
        };
        if bytes.get(end).is_some_and(|&next| starts(next)) {
            out.push_str(&value[copied..end]);
            out.push(' ');
            copied = end;
        }
        at = end;
    }
    out.push_str(&value[copied..]);
    Cow::Owned(out)
}

/// Whether a byte begins a word, a number, a colour or a text.
fn starts(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'#' | b'.' | b'-' | b'_' | b'"' | b'\'')
}

fn text_end(bytes: &[u8], mut at: usize, quote: u8) -> usize {
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => at += 1,
            byte if byte == quote => return at + 1,
            _ => {}
        }
        at += 1;
    }
    bytes.len()
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::separated;

    #[test]
    fn neighbours_get_a_space_and_texts_stay() {
        for (value, expected) in [
            ("calc(1px)calc(2px)", "calc(1px) calc(2px)"),
            ("var(--w)solid red", "var(--w) solid red"),
            ("4px/**/8px", "4px 8px"),
            ("rgb(0,0,0)0%,#fff", "rgb(0,0,0) 0%,#fff"),
            ("url(a.png)no-repeat", "url(a.png) no-repeat"),
            ("url(data:x,'a'b/*c)", "url(data:x,'a'b/*c)"),
            ("url(\"a)b\")left", "url(\"a)b\") left"),
            ("\"a)b/*\"attr(x)\"c\"", "\"a)b/*\" attr(x) \"c\""),
            ("'it\\'s'", "'it\\'s'"),
            ("\"ä\"\"ö\"", "\"ä\" \"ö\""),
            ("calc((1px + 2px)*3)", "calc((1px + 2px)*3)"),
            ("a/*", "a "),
        ] {
            assert_eq!(separated(value), expected);
        }
    }

    #[test]
    fn padding_of_two_calculations_counts() {
        let mut page = crate::WebView::new(300, 200);
        page.set_html("<style>:root{--v:4px;--h:14px}p{padding:calc(var(--v) - 0px)calc(var(--h) - 0px);border:var(--v)solid red}</style><p id=p>a");
        page.execute_js(&["const s=getComputedStyle(document.getElementById('p'));console.log(s.padding,s.borderTopWidth)".into()]);
        assert_eq!(page.js_console().join(""), "4px 14px 4px");
    }
}
