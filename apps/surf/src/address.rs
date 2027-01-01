//! What the text in the address bar means: an address or words to search for.
extern crate alloc;
use alloc::string::String;

pub(crate) const DEFAULT_ENGINE: &str = "duckduckgo";
pub(crate) const CUSTOM: &str = "custom";
pub(crate) const OFF: &str = "off";

/// Name in the settings file, name on screen and address. `%s` stands for
/// the words. DuckDuckGo's plain page also works without scripts.
pub(crate) const ENGINES: &[(&str, &str, &str)] = &[
    (DEFAULT_ENGINE, "DuckDuckGo", "https://html.duckduckgo.com/html/?q=%s"),
    ("google", "Google", "https://www.google.com/search?q=%s"),
    ("bing", "Bing", "https://www.bing.com/search?q=%s"),
    ("brave", "Brave Search", "https://search.brave.com/search?q=%s"),
    ("ecosia", "Ecosia", "https://www.ecosia.org/search?q=%s"),
    ("qwant", "Qwant", "https://www.qwant.com/?q=%s"),
    ("startpage", "Startpage", "https://www.startpage.com/sp/search?query=%s"),
];

#[derive(Debug, PartialEq)]
pub(crate) enum Entry {
    /// `guessed`: written without a scheme. If its host does not exist, the
    /// text was more likely meant as words.
    Address { url: String, guessed: bool },
    Words,
}

/// The template of the chosen engine, `None` if searching is switched off.
pub(crate) fn template<'a>(engine: &str, custom: &'a str) -> Option<&'a str> {
    match engine {
        OFF => None,
        CUSTOM => Some(custom.trim()).filter(|t| !t.is_empty()),
        _ => ENGINES.iter().find(|e| e.0 == engine).or(ENGINES.first()).map(|e| e.2),
    }
}

/// Where an engine offers searches for what was typed so far. All of them are
/// the open interfaces of these services, without an account.
pub(crate) fn suggestions(engine: &str) -> Option<&'static str> {
    Some(match engine {
        "duckduckgo" => "https://duckduckgo.com/ac/?q=%s&type=list",
        "google" => "https://www.google.com/complete/search?output=toolbar&ie=utf-8&oe=utf-8&q=%s",
        "bing" => "https://api.bing.com/osjson.aspx?query=%s",
        "brave" => "https://search.brave.com/api/suggest?q=%s",
        "ecosia" => "https://ac.ecosia.org/autocomplete?q=%s&type=list",
        "qwant" => "https://api.qwant.com/v3/suggest?q=%s&client=opensearch",
        _ => return None,
    })
}

pub(crate) fn search_url(template: &str, words: &str) -> String {
    let mut encoded = String::new();
    for b in words.trim().bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => encoded.push(b as char),
            b' ' => encoded.push('+'),
            _ => encoded.push_str(&alloc::format!("%{:02X}", b)),
        }
    }
    if template.contains("%s") {
        template.replace("%s", &encoded)
    } else {
        alloc::format!("{}{}", template, encoded)
    }
}

/// The address for what another program started Surf with: an address or the
/// path of a file as it is.
pub(crate) fn of_argument(text: &str) -> String {
    match text.starts_with('/') && !text.starts_with("//") {
        true => alloc::format!("file://{text}"),
        false => text.into(),
    }
}

pub(crate) fn read(text: &str) -> Entry {
    let text = text.trim();
    let address = |url: String, guessed| Entry::Address { url: url.replace(' ', "%20"), guessed };
    if let Some((scheme, rest)) = text.split_once("://") {
        let named = scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'));
        if named && !rest.is_empty() {
            // A path of a local file is taken as it is.
            if scheme.eq_ignore_ascii_case("file") {
                return Entry::Address { url: alloc::format!("file://{}", rest), guessed: false };
            }
            return address(text.into(), false);
        }
    }
    if text.len() > 1 && text.starts_with('/') && !text.starts_with("//") {
        return Entry::Address { url: alloc::format!("file://{}", text), guessed: false };
    }
    let end = text.find(['/', '?', '#']).unwrap_or(text.len());
    let (authority, rest) = text.split_at(end);
    match host(authority, rest) {
        Some(guessed) => address(text.into(), guessed),
        None => Entry::Words,
    }
}

/// `None` if this cannot be a host, otherwise whether that is only a guess.
fn host(authority: &str, rest: &str) -> Option<bool> {
    let (name, port) = match authority.split_once(':') {
        Some((name, port)) => {
            port.parse::<u16>().ok().filter(|p| *p != 0 && port.bytes().all(|b| b.is_ascii_digit()))?;
            (name, true)
        }
        None => (authority, false),
    };
    let name = name.strip_suffix('.').unwrap_or(name);
    let label = |l: &str| !l.is_empty() && l.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'));
    if !name.split('.').all(label) {
        return None;
    }
    if name.eq_ignore_ascii_case("localhost") || name.to_ascii_lowercase().ends_with(".localhost") {
        return Some(false);
    }
    let Some((_, last)) = name.rsplit_once('.') else {
        // One word is an address only with a port or a slash behind it.
        return (port || rest == "/").then_some(true);
    };
    if name.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        // 192.168.1.1, but not 3.5 or 1.2.3.
        let ip = name.split('.').count() == 4 && name.split('.').all(|n| n.parse::<u8>().is_ok());
        return ip.then_some(false);
    }
    let domain = last.len() >= 2 && last.chars().all(char::is_alphabetic) || last.starts_with("xn--");
    domain.then_some(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Option<(String, bool)> {
        match read(text) {
            Entry::Address { url, guessed } => Some((url, guessed)),
            Entry::Words => None,
        }
    }

    #[test]
    fn files_from_other_programs_are_opened() {
        assert_eq!(of_argument("/Users/a/Downloads/Mein Bild für Oma #1.svg"), "file:///Users/a/Downloads/Mein Bild für Oma #1.svg");
        assert_eq!(of_argument("https://example.org/a b"), "https://example.org/a b");
    }

    #[test]
    fn addresses_are_opened() {
        for (text, expected, guessed) in [
            ("https://example.org/a b", "https://example.org/a%20b", false),
            (" example.org ", "example.org", true),
            ("example.org/search?q=a b", "example.org/search?q=a%20b", true),
            ("example.org.:8080/x", "example.org.:8080/x", true),
            ("localhost", "localhost", false),
            ("localhost:3000/x", "localhost:3000/x", false),
            ("192.168.1.1", "192.168.1.1", false),
            ("10.0.2.2:8931/", "10.0.2.2:8931/", false),
            ("nas/", "nas/", true),
            ("nas:5000", "nas:5000", true),
            ("node.js", "node.js", true),
            ("/System/my page.html", "file:///System/my page.html", false),
            ("file:///System/my page.html", "file:///System/my page.html", false),
            ("example.xn--p1ai", "example.xn--p1ai", true),
        ] {
            assert_eq!(url(text), Some((expected.into(), guessed)), "{text}");
        }
    }

    #[test]
    fn everything_else_is_searched() {
        for text in ["wetter", "wetter morgen", "3.5", "1.2.3", "1.2.3.400", "what is example.org",
            "a@example.org", "c++: templates", "and/or", "example..org", ".net", "foo:bar", "nas:0",
            "nas:+80", "1 + 1", "https://", "/", "//", "wer? wie? was?", "größe"]
        {
            assert_eq!(read(text), Entry::Words, "{text}");
        }
    }

    #[test]
    fn words_are_encoded_into_the_template() {
        let ddg = template("duckduckgo", "").unwrap();
        assert_eq!(search_url(ddg, " a&b größe + 1 "),
            "https://html.duckduckgo.com/html/?q=a%26b+gr%C3%B6%C3%9Fe+%2B+1");
        assert_eq!(search_url("https://x.org/?q=", "100% %s"), "https://x.org/?q=100%25+%25s");
        assert_eq!(template(OFF, "x"), None);
        assert_eq!(template(CUSTOM, "  "), None);
        assert_eq!(template(CUSTOM, "https://x.org/%s"), Some("https://x.org/%s"));
        assert_eq!(template("gone", ""), Some(ENGINES[0].2));
    }
}
