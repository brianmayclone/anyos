// SPDX-License-Identifier: MIT
//! Keep transport and DOM URLs intact. Filter only diagnostics, UI and storage.
use alloc::string::String;

pub fn sign_in(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let path = lower.split(['?', '#']).next().unwrap_or_default();
    if path.contains("/signin/")
        || path.ends_with("/signin")
        || path.contains("/oauth")
        || path.contains("/authorize")
        || path.contains("/callback")
        || path.contains("login.microsoftonline.com")
        || path.contains("accounts.google.com")
        || path.contains('@')
    {
        return true;
    }
    lower.split(['?', '#', '&', ';']).skip(1).any(|field| {
        let key = field.split('=').next().unwrap_or_default();
        key.contains('%')
            || matches!(
                key,
                "code"
                    | "state"
                    | "error_description"
                    | "access_token"
                    | "id_token"
                    | "refresh_token"
                    | "token"
                    | "client_secret"
                    | "code_verifier"
                    | "code_challenge"
                    | "login_hint"
                    | "redirect_uri"
                    | "response_type"
            )
    })
}

/// The address field may show the destination origin while signing in.
/// Do not put userinfo, callback nonces or authorization details in tab titles.
pub fn display_url(url: &str) -> String {
    if !sign_in(url) {
        return url.into();
    }
    if let Some((scheme, rest)) = url.split_once("://") {
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        if matches!(scheme, "http" | "https")
            && !authority.is_empty()
            && authority
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b".-:[]".contains(&c))
        {
            return alloc::format!("{scheme}://{authority}/");
        }
    }
    String::new()
}

/// Replace the whole record when it includes a URL. Relative targets and
/// strings containing multiple URLs cannot be safely split at whitespace.
pub fn diagnostic(message: &str) -> &str {
    if message.contains(['?', '#', '%', '@', '&', '\r', '\n'])
        || message.contains("://")
        || message.contains("data:")
        || message.contains("code=")
        || message.contains("state=")
        || message.contains("token=")
        || (message.contains('/') && sign_in(message))
    {
        "[URL omitted]"
    } else {
        message
    }
}

/// Replace each word that may be an address, a path or the name of a file or
/// server. Counts, times and versions stay.
pub fn without_addresses(message: &str) -> String {
    let word = |word: &str| {
        let named = word.bytes().any(|b| b.is_ascii_alphabetic() || !b.is_ascii());
        let dotted = word.split('.').skip(1).any(|part| part.starts_with(|c: char| c.is_alphabetic()));
        // An IPv4 address, or a server and its port
        let numbers = word.bytes().filter(|b| *b == b'.').count() >= 3;
        let port = named && word.split(':').skip(1).any(|part| part.starts_with(|c: char| c.is_ascii_digit()));
        if !(dotted || numbers || port || named && word.contains('/')) {
            return String::from(word);
        }
        // `src=` in front says what was left out.
        match word.split_once('=') {
            Some((name, _)) if name.bytes().all(|b| b.is_ascii_alphabetic() || b == b'_') => alloc::format!("{name}=[address]"),
            _ => String::from("[address]"),
        }
    };
    message.split(' ').map(word).collect::<alloc::vec::Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_left_out_of_a_line() {
        for (line, expected) in [
            ("page request: mail.example/inbox/7", "page request: [address]"),
            ("image done: tab=0 src=/me/face.png bytes=2445", "image done: tab=0 src=[address] bytes=2445"),
            ("applied CSS: style.css", "applied CSS: [address]"),
            ("fetching iframe: node=8 //a.example", "fetching iframe: node=8 [address]"),
            ("worker thread started (1/4, stack=8388608 bytes)", "worker thread started (1/4, stack=8388608 bytes)"),
            ("page request: 192.168.1.5/ nas:8080", "page request: [address] [address]"),
            ("nav done: tab=0 status=403 bytes=5559 in 0.5 s", "nav done: tab=0 status=403 bytes=5559 in 0.5 s"),
        ] {
            assert_eq!(without_addresses(line), expected);
        }
    }

    #[test]
    fn sign_in_urls_are_neither_logged_nor_recorded() {
        for url in [
            "http://127.0.0.1:1234/signin/MARKER",
            "http://localhost:5000/?code=MARKER&state=s",
            "http://127.0.0.1:5000/?code=MARKER",
            "https://login.microsoftonline.com/MARKER/oauth2/v2.0/authorize",
            "https://accounts.google.com/o/oauth2/v2/auth?redirect_uri=MARKER",
            "https://example.test/a#access_token=MARKER",
            "https://example.test/a?%63ode=MARKER",
            "https://user:MARKER@example.test/a",
        ] {
            assert!(sign_in(url));
            assert!(!display_url(url).contains("MARKER"));
            assert!(!diagnostic(&alloc::format!("redirect {url}")).contains("MARKER"));
        }
        for text in ["src=/signin/MARKER", "path=/a?p=MARKER", "src=x#MARKER"] {
            assert!(!diagnostic(text).contains("MARKER"));
        }
        assert_eq!(
            display_url("http://localhost:5010/signin/MARKER"),
            "http://localhost:5010/"
        );
        let ordinary = "https://example.test/article?q=abc#part";
        assert!(!sign_in(ordinary));
        assert_eq!(display_url(ordinary), ordinary);
        assert_eq!(diagnostic("received 12 bytes"), "received 12 bytes");
    }
}
