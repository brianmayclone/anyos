//! What the user means by the text in the field for the file name.

use alloc::string::String;
use alloc::vec::Vec;

/// A name in `folder`, a path below it, or a complete path. `drive` is the
/// folder that a program calls drive C. Its paths then also have the form
/// `C:\folder\name`, and names follow the rules of Windows.
pub fn path(folder: &str, text: &str, drive: &str) -> Option<String> {
    let windows = !drive.is_empty();
    let separator = |c: char| c == '/' || windows && c == '\\';
    let bytes = text.as_bytes();
    let letter = windows && bytes.len() > 1 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    let (base, rest) = if letter {
        if !bytes[0].eq_ignore_ascii_case(&b'c') {
            return None;
        }
        (drive, &text[2..])
    } else if text.starts_with('/') {
        ("/", text)
    } else if windows && text.starts_with("\\\\") {
        return None; // the name of a server
    } else if windows && text.starts_with('\\') {
        (drive, text)
    } else {
        (folder, text)
    };
    let refused = |c: char| c.is_control() || windows && matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|');
    if text.is_empty() || rest.contains(refused) {
        return None;
    }
    let mut parts: Vec<&str> = base.split('/').filter(|p| !p.is_empty()).collect();
    // ".." does not leave the drive.
    let floor = if windows && base == drive { parts.len() } else { 0 };
    for part in rest.split(separator) {
        match part {
            "" | "." => {}
            ".." => {
                if parts.len() > floor {
                    parts.pop();
                }
            }
            _ => parts.push(part),
        }
    }
    let mut full = String::new();
    for part in parts {
        full.push('/');
        full.push_str(part);
    }
    Some(if full.is_empty() { "/".into() } else { full })
}

/// Does the text name a place, and not only a file in the folder shown?
pub fn names_place(text: &str, drive: &str) -> bool {
    text == ".." || text.contains('/') || !drive.is_empty() && text.contains(['\\', ':'])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_names_and_complete_paths() {
        let native = |text| path("/Users/anna", text, "");
        assert_eq!(native("a.txt").as_deref(), Some("/Users/anna/a.txt"));
        assert_eq!(native("sub/a.txt").as_deref(), Some("/Users/anna/sub/a.txt"));
        assert_eq!(native("/tmp/a.txt").as_deref(), Some("/tmp/a.txt"));
        assert_eq!(native("../a").as_deref(), Some("/Users/a"));
        assert_eq!(native("/../..").as_deref(), Some("/"));
        assert_eq!(native("C:\\a?").as_deref(), Some("/Users/anna/C:\\a?"));
        assert_eq!(path("/", "a", "").as_deref(), Some("/a"));
        assert_eq!((native(""), native("a\0b")), (None, None));
    }

    #[test]
    fn windows_paths() {
        let typed = |text| path("/w/c/Users", text, "/w/c");
        for text in ["C:/a/b.kra", "c:\\a\\b.kra", "C:a/b.kra", "\\a\\b.kra", "..\\a\\b.kra", "C:\\..\\..\\a\\b.kra"] {
            assert_eq!(typed(text).as_deref(), Some("/w/c/a/b.kra"), "{text}");
        }
        assert_eq!(typed("b.kra").as_deref(), Some("/w/c/Users/b.kra"));
        assert_eq!(typed("C:").as_deref(), Some("/w/c"));
        assert_eq!(typed("/Users/anna/b").as_deref(), Some("/Users/anna/b"));
        for text in ["D:\\b", "\\\\server\\b", "a*b", "a:b", "C:\\a?", "a|b", ""] {
            assert_eq!(typed(text), None, "{text}");
        }
    }

    #[test]
    fn places() {
        assert!(names_place("a/b", "") && names_place("..", "") && names_place("C:", "/w") && names_place("a\\b", "/w"));
        assert!(!names_place("a.b", "/w") && !names_place("a\\b", "") && !names_place("C:", ""));
    }
}
