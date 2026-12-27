//! Documents around content that is no markup itself: pictures and plain text.
extern crate alloc;
use crate::http::download::{percent_decoded, picture, plain};
use alloc::{format, string::String};

fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}

/// `None` if the content is a document of its own. An empty type means that
/// the server did not name one.
pub(crate) fn wrap(mime: &str, text: &str, url: &str) -> Option<String> {
    if picture(mime) {
        let name = url.rsplit('/').next().unwrap_or("").split('?').next().unwrap_or("");
        return Some(format!("<!DOCTYPE html><html><head><title>{0}</title><style>body{{margin:0;background:#1c1c1e;\
text-align:center}}img{{max-width:100%}}</style></head><body><img src=\"{1}\"></body></html>",
            escaped(&String::from_utf8_lossy(&percent_decoded(name))), escaped(url)));
    }
    let markup = || text.trim_start_matches('\u{FEFF}').trim_start().starts_with('<');
    if plain(mime) || (mime.is_empty() && !text.trim().is_empty() && !markup()) {
        return Some(format!("<!DOCTYPE html><html><head><style>pre{{white-space:pre-wrap;overflow-wrap:break-word}}\
</style></head><body><pre>\n{}</pre></body></html>", escaped(text)));
    }
    None
}

/// Local files have only their name. Empty if it says nothing.
pub(crate) fn local_type(path: &str) -> &'static str {
    match path.rsplit(['.', '/']).next().unwrap_or("").to_ascii_lowercase().as_str() {
        "html" | "htm" | "xhtml" | "xml" => "text/html",
        "txt" | "md" | "log" | "css" | "js" | "mjs" | "conf" | "ini" => "text/plain",
        "json" => "application/json",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "svg" => "image/svg+xml",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_stays_text_and_pages_stay_pages() {
        assert_eq!(wrap("text/html", "a", "u"), None);
        assert_eq!(wrap("", " <p>x", "u"), None);
        assert_eq!(wrap("", "", "u"), None);
        assert!(wrap("", "# a", "u").unwrap().contains("<pre>\n# a</pre>"));
        assert!(wrap("text/plain", "<b>&", "u").unwrap().contains("<pre>\n&lt;b>&amp;</pre>"));
        assert!(wrap("image/png", "", "http://h/a.png?x=\"1").unwrap().contains("<title>a.png</title>"));
        assert!(wrap("image/png", "", "http://h/a.png?x=\"1").unwrap().contains("src=\"http://h/a.png?x=&quot;1\""));
        assert_eq!((local_type("/a/B.PNG"), local_type("/a.b/c")), ("image/png", ""));
    }
}
