//! Takes out of a text what names a person, a computer or a network. Runs on
//! the tester's computer, before anything is encrypted. Rather too much than
//! too little: addresses of devices such as 00:1f.3 stay.

use alloc::{string::String, vec::Vec};

const REMOVED: &str = "[removed]";
/// What follows such a word is a number of this very computer.
const LABELS: [&str; 7] = ["serial", "serialnumber", "sn", "s/n", "uuid", "ssid", "bssid"];

/// `names` are the accounts, the computer and the networks it knows.
pub fn text(text: &str, names: &[&str]) -> String {
    let mut out = String::new();
    for line in text.split_inclusive('\n') {
        // Names of files can contain blanks, so the whole line goes.
        if ["/Users/", "/home/"].iter().any(|p| line.contains(p)) {
            out.push_str(REMOVED);
            out.push_str(if line.ends_with('\n') { "\n" } else { "" });
            continue;
        }
        let mut rest = line;
        // The next word is the number or name behind a label.
        let mut label = false;
        while !rest.is_empty() {
            let quote = rest.chars().next().filter(|c| label && matches!(c, '"' | '\''));
            if let Some(quote) = quote {
                // A name in quotation marks can have several words. Without
                // an end the whole line goes.
                let end = rest[1..].find(quote).map_or(rest.trim_end().len(), |n| n + 1);
                out.push(quote);
                out.push_str(REMOVED);
                rest = &rest[end..];
                label = false;
                if let Some(tail) = rest.strip_prefix(quote) {
                    out.push(quote);
                    rest = tail;
                }
                continue;
            }
            let end = rest.find(breaks).unwrap_or(rest.len());
            if end == 0 {
                let c = rest.chars().next().unwrap_or(' ');
                out.push(c);
                rest = &rest[c.len_utf8()..];
                continue;
            }
            let (word, tail) = rest.split_at(end);
            rest = tail;
            let cut = word.find([':', '=', '#']).map_or(word.len(), |n| n + 1);
            let (key, value) = word.split_at(cut);
            if LABELS.iter().any(|l| key.trim_end_matches([':', '=', '#']).eq_ignore_ascii_case(l)) {
                out.push_str(key);
                out.push_str(if value.is_empty() { "" } else { REMOVED });
                label = value.is_empty();
            } else if label && !filler(word) {
                out.push_str(REMOVED);
                label = false;
            } else if key.ends_with('=') && private(value) {
                out.push_str(key);
                out.push_str(REMOVED);
            } else if private(word) || private(value) {
                out.push_str(REMOVED);
            } else {
                out.push_str(word);
            }
        }
    }
    // Longest first, so that no part of a longer name stays.
    let mut names: Vec<&str> = names.iter().map(|n| n.trim()).filter(|n| n.chars().count() >= 3).collect();
    names.sort_by_key(|n| core::cmp::Reverse(n.len()));
    names.iter().fold(out, |text, name| without(&text, name))
}

fn breaks(c: char) -> bool {
    c.is_whitespace() || matches!(c, ',' | ';' | '(' | ')' | '[' | ']' | '"' | '\'' | '<' | '>')
}
fn filler(word: &str) -> bool {
    word.bytes().all(|b| matches!(b, b':' | b'=' | b'#')) || matches!(word, "number" | "Number" | "is" | "no." | "number:" | "Number:")
}

/// Replaces a name in any spelling of its letters, but not inside a word.
fn without(text: &str, name: &str) -> String {
    let mut out = String::new();
    let mut at = 0;
    let mut before = ' ';
    while let Some(c) = text[at..].chars().next() {
        let end = at + name.len();
        let same = text.get(at..end).is_some_and(|t| t.eq_ignore_ascii_case(name));
        let after = text.get(end..).and_then(|t| t.chars().next()).unwrap_or(' ');
        if same && !before.is_alphanumeric() && !after.is_alphanumeric() {
            out.push_str(REMOVED);
            at = end;
            before = ' ';
        } else {
            out.push(c);
            at += c.len_utf8();
            before = c;
        }
    }
    out
}

fn private(word: &str) -> bool {
    let word = word.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != ':');
    let word = word.strip_suffix(':').unwrap_or(word);
    mac(word) || uuid(word) || ipv4(word) || ipv6(word)
}

fn hex(part: &str, digits: core::ops::RangeInclusive<usize>) -> bool {
    digits.contains(&part.len()) && part.bytes().all(|b| b.is_ascii_hexdigit())
}
fn mac(word: &str) -> bool {
    // Also inside a longer word, such as a name of a device.
    word.as_bytes().windows(17).any(|w| {
        matches!(w[2], b':' | b'-')
            && w.chunks(3).all(|p| p[0].is_ascii_hexdigit() && p[1].is_ascii_hexdigit() && p.get(2).is_none_or(|&by| by == w[2]))
    })
}
fn uuid(word: &str) -> bool {
    let parts: Vec<&str> = word.split('-').collect();
    parts.len() == 5 && parts.iter().zip([8, 4, 4, 4, 12]).all(|(p, n)| hex(p, n..=n))
}
fn ipv4(word: &str) -> bool {
    let address = word.split(['/', ':']).next().unwrap_or("");
    let Ok(ip) = address.parse::<core::net::Ipv4Addr>() else { return false };
    // Version numbers such as 1.2.3.4 go as well.
    !(ip.is_private() || ip.is_loopback() || ip.is_link_local() || ip.is_unspecified() || ip.is_broadcast())
}
/// It can contain the address of the network card, also a local one.
fn ipv6(word: &str) -> bool {
    let address = word.split(['/', '%']).next().unwrap_or("");
    address.parse::<core::net::Ipv6Addr>().is_ok_and(|ip| !ip.is_loopback() && !ip.is_unspecified())
}
