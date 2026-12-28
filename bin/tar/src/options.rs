//! The options may come without a dash, as in `tar xzf archive.tar.gz`.

use alloc::{borrow::Cow, format};

pub fn with_dash(raw: &str) -> Cow<'_, str> {
    let raw = raw.trim_start();
    let first = raw.split_ascii_whitespace().next().unwrap_or("");
    // Only a word made of nothing but options, so that a mistake still shows the help.
    if !first.is_empty() && first.bytes().all(|b| b"cxtzfC".contains(&b)) && first.bytes().any(|b| b"cxt".contains(&b)) {
        return Cow::Owned(format!("-{raw}"));
    }
    Cow::Borrowed(raw)
}
