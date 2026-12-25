//! Notices the address at which a started program serves its pages.
use alloc::{format, string::String};

/// Longer lines are no message about an address.
const LINE: usize = 400;

#[derive(Default)]
pub struct Listener {
    /// The line that is not complete yet.
    line: String,
    address: Option<String>,
}

impl Listener {
    pub fn address(&self) -> Option<&str> {
        self.address.as_deref()
    }

    pub fn forget(&mut self) {
        *self = Self::default();
    }

    /// Takes a piece of the output. True when it named the first address.
    pub fn hear(&mut self, text: &str) -> bool {
        if self.address.is_some() {
            return false;
        }
        for piece in text.split_inclusive('\n') {
            if self.line.len() + piece.len() <= LINE {
                self.line.push_str(piece);
            }
            // The rest of an address may still come.
            if piece.ends_with('\n') {
                self.address = find(&self.line);
                self.line.clear();
                if self.address.is_some() {
                    return true;
                }
            }
        }
        false
    }
}

/// The first address of this computer in a line, ready for the browser.
fn find(line: &str) -> Option<String> {
    line.match_indices("http").find_map(|(at, _)| {
        let (scheme, rest) = line[at..].split_once("://").filter(|s| matches!(s.0, "http" | "https"))?;
        let end = rest.find(|c: char| c.is_whitespace() || c.is_control() || "\"'<>()`,;".contains(c)).unwrap_or(rest.len());
        let rest = rest[..end].trim_end_matches('.');
        let (host, port) = ["localhost", "127.0.0.1", "0.0.0.0", "[::1]", "[::]"]
            .iter()
            .find_map(|host| Some((*host, rest.strip_prefix(host)?)))?;
        if !port.is_empty() && !port.starts_with([':', '/']) {
            return None;
        }
        // These mean every network of the computer, no page can be there.
        let host = if matches!(host, "0.0.0.0" | "[::]") { "127.0.0.1" } else { host };
        Some(format!("{scheme}://{host}{port}"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_of_this_computer_are_found() {
        for (line, address) in [
            (" * Running on http://127.0.0.1:5000", Some("http://127.0.0.1:5000")),
            ("The service runs at http://localhost:3000/.", Some("http://localhost:3000/")),
            ("  Local: http://localhost:5173/", Some("http://localhost:5173/")),
            ("listening on (http://0.0.0.0:80)", Some("http://127.0.0.1:80")),
            ("see https://example.org or http://[::1]:8/a", Some("http://[::1]:8/a")),
            ("http://localhost.example.org/", None),
            ("http 1.1, https", None),
        ] {
            assert_eq!(find(line).as_deref(), address, "{line}");
        }
    }

    #[test]
    fn pieces_make_a_line_and_the_first_address_stays() {
        let mut l = Listener::default();
        assert!(!l.hear("start\nhttp://localhost:30"));
        assert!(l.hear("00\nhttp://localhost:4\n"));
        assert!(!l.hear("http://localhost:5\n"));
        assert_eq!(l.address(), Some("http://localhost:3000"));
        l.forget();
        assert_eq!(l.address(), None);
    }
}
