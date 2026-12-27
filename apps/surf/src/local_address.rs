//! Addresses inside of pages that lie on the disk.
extern crate alloc;
use crate::http::download::percent_decoded;
use alloc::{format, string::String, vec::Vec};

/// The path of the file that `reference` names on the page at `page`. None for
/// other addresses and for places on the same page.
pub(crate) fn path_of(page: &str, reference: &str) -> Option<String> {
    let mut rest = reference.trim();
    let end = rest.find([':', '/', '?', '#']).unwrap_or(rest.len());
    if rest[end..].starts_with(':') {
        if !rest[..end].eq_ignore_ascii_case("file") {
            return None;
        }
        rest = &rest[end + 1..];
        if let Some(path) = rest.strip_prefix("//") {
            rest = path;
        }
    } else if rest.starts_with("//") {
        return None;
    }
    let rest = &rest[..rest.find(['?', '#']).unwrap_or(rest.len())];
    if rest.is_empty() {
        return None;
    }
    let rest = String::from_utf8(percent_decoded(rest)).unwrap_or_else(|_| rest.into());
    if rest.starts_with('/') {
        return Some(normalize_local_path(&rest));
    }
    let folder = page.rfind('/').map_or("", |slash| &page[..slash + 1]);
    Some(normalize_local_path(&format!("{folder}{rest}")))
}

/// The address of a file, so that `path_of` finds it again.
pub(crate) fn of_path(path: &str) -> String {
    let mut out = String::from("file://");
    for c in path.chars() {
        match c {
            '%' => out.push_str("%25"),
            '#' => out.push_str("%23"),
            '?' => out.push_str("%3F"),
            _ => out.push(c),
        }
    }
    out
}

fn normalize_local_path(path: &str) -> String {
    let absolute = path.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            if !parts.is_empty() {
                parts.pop();
            } else if !absolute {
                parts.push(part);
            }
            continue;
        }
        parts.push(part);
    }

    let mut out = String::new();
    if absolute {
        out.push('/');
    }
    for (idx, part) in parts.iter().enumerate() {
        if idx > 0 {
            out.push('/');
        }
        out.push_str(part);
    }
    if out.is_empty() {
        if absolute {
            out.push('/');
        } else {
            out.push('.');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_pages_find_their_files() {
        let page = "/Users/a/Meine Seite.html";
        for (reference, path) in [
            ("Meine%20Seite-Dateien/Gr%C3%BC%C3%9Fe.png", Some("/Users/a/Meine Seite-Dateien/Grüße.png")),
            ("./b.css?v=2#x", Some("/Users/a/b.css")), ("../c d.js", Some("/Users/c d.js")), ("/x/y", Some("/x/y")),
            ("file:///x/a%231.svg", Some("/x/a#1.svg")), ("FILE:/x/y", Some("/x/y")), ("100%.png", Some("/Users/a/100%.png")),
            ("%FF.png", Some("/Users/a/%FF.png")), ("a/b:c", Some("/Users/a/a/b:c")),
            ("#top", None), ("", None), ("https://example.org/a", None), ("mailto:a@example.org", None),
            ("data:,a", None), ("//example.org/a", None),
        ] {
            assert_eq!(path_of(page, reference).as_deref(), path, "{reference}");
        }
        let odd = "/Users/a/Bild #1? 100%25.svg";
        assert_eq!(path_of("/", &of_path(odd)).as_deref(), Some(odd));
    }
}
