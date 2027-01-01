//! Addresses such as `https://example.org/` that a program hands on. They
//! travel in a command line and come from programs nobody has to trust.
use alloc::{format, string::String};

/// Sign-in addresses are long. This leaves room for the command around them.
pub const MAX: usize = 3000;

/// The address as it may stand in a command line, or None if it is none.
/// Characters that could end an argument are written as `%XX`.
pub fn clean(address: &str) -> Option<String> {
    let address = address.trim();
    let scheme = scheme(address)?;
    let web = matches!(&*scheme, "http" | "https");
    let rest = &address[scheme.len() + 1..];
    if address.len() > MAX || rest.is_empty() || address.chars().any(char::is_control) {
        return None;
    }
    if web && !rest.strip_prefix("//").is_some_and(|host| host.starts_with(|c: char| c.is_alphanumeric() || c == '[')) {
        return None;
    }
    let mut out = format!("{scheme}:");
    for b in rest.bytes() {
        if b.is_ascii_graphic() && !b"\"'`<>\\^{|}".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    (out.len() <= MAX).then_some(out)
}

/// The scheme in lower case.
pub fn scheme(address: &str) -> Option<String> {
    let (scheme, _) = address.split_once(':')?;
    let good = scheme.len() <= 32
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme.bytes().all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b));
    good.then(|| scheme.to_ascii_lowercase())
}

/// Whether somebody has typed the address of a web page and not a file name.
pub fn is_web(text: &str) -> bool {
    matches!(scheme(text).as_deref(), Some("http" | "https")) && text.contains("://")
}

/// The type under which a program names a scheme in `opens=`, as on Linux.
pub fn kind(scheme: &str) -> String {
    format!("x-scheme-handler/{scheme}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn good_ones() {
        for same in ["https://claude.ai/login?a=1&b=%20#x", "http://[::1]:80/", "claude://login/callback?code=a-b_c~d"] {
            assert_eq!(clean(same).as_deref(), Some(same));
        }
        assert_eq!(clean(" HTTPS://a.de/b c\"d'ü ").as_deref(), Some("https://a.de/b%20c%22d%27%C3%BC"));
    }

    #[test]
    fn web_pages_and_file_names() {
        assert!(is_web("https://a.de/b c") && is_web("HTTP://a.de"));
        for file in ["", "a.txt", "/tmp/https://a.de", "http:notes.txt", "file:///etc/hosts", "claude://login"] {
            assert!(!is_web(file), "{file:?}");
        }
    }

    #[test]
    fn broken_ones() {
        let long = format!("https://a.de/{}", "x".repeat(MAX));
        let grows = format!("https://a.de/{}", "\"".repeat(MAX / 2));
        for bad in ["", "a.de", "https:", "https://", "https:a.de", "https:///etc", "https://-x", "-x:y", "/etc/passwd",
            "a b:c", "https://a.de/\n-x", "https://a.de/\0", &long, &grows] {
            assert_eq!(clean(bad), None, "{bad:?}");
        }
    }
}
