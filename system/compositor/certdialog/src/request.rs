//! What the caller wants to know. Every text comes from an unknown server.

use alloc::{format, string::String, vec::Vec};

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Problem {
    Expired,
    NotYetValid,
    WrongName,
    UnknownIssuer,
    SelfSigned,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Request {
    pub host: String,
    pub problem: Problem,
    /// SHA-256 of the certificate, 64 lower case hex digits.
    pub sha256: String,
    pub owner: String,
    pub issuer: String,
    pub from: i64,
    pub until: i64,
}

const TEXT_MAX: usize = 80;

/// The path of a certificate of an authority, after the word `authority`.
pub fn authority(args: &str) -> Option<&str> {
    let path = args.strip_prefix("authority\x1F")?;
    (path.starts_with('/') && path.len() <= 256 && !path.contains(char::is_control)).then_some(path)
}

/// `host, problem, sha256, owner, issuer, from, until`, separated by `\x1F`.
pub fn parse(args: &str) -> Option<Request> {
    let fields: Vec<_> = args.split('\x1F').collect();
    let [host, problem, sha256, owner, issuer, from, until] = fields[..] else {
        return None;
    };
    // Written like the keyring names servers.
    let host = host.trim().trim_matches(['[', ']']).trim_end_matches('.');
    let valid_host = (1..=253).contains(&host.len())
        && host.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b':'));
    if !valid_host || sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(Request {
        host: host.to_ascii_lowercase(),
        problem: match problem {
            "16" => Problem::Expired,
            "17" => Problem::NotYetValid,
            "18" => Problem::WrongName,
            "19" => Problem::UnknownIssuer,
            "20" => Problem::SelfSigned,
            _ => return None,
        },
        sha256: sha256.to_ascii_lowercase(),
        owner: harmless(owner),
        issuer: harmless(issuer),
        from: from.trim().parse().ok()?,
        until: until.trim().parse().ok()?,
    })
}

/// One short line without characters that hide or turn around text.
pub fn harmless(text: &str) -> String {
    let mut line = String::new();
    let mut count = 0;
    for c in text.chars() {
        let hidden = c.is_control()
            || matches!(c, '\u{00AD}' | '\u{061C}' | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}' | '\u{FFF9}'..='\u{FFFB}' | '\u{E0000}'..='\u{E007F}');
        let c = if hidden || c.is_whitespace() { ' ' } else { c };
        if c == ' ' && (line.is_empty() || line.ends_with(' ')) {
            continue;
        }
        if count == TEXT_MAX {
            line.push('…');
            break;
        }
        line.push(c);
        count += 1;
    }
    line.truncate(line.trim_end().len());
    line
}

/// The end of a name says whom it belongs to, so a long one loses its start.
pub fn end_of_name(host: &str, fits: impl Fn(&str) -> bool) -> String {
    if fits(host) {
        return host.into();
    }
    (1..host.len()).map(|start| format!("…{}", &host[start..])).find(|text| fits(text)).unwrap_or_default()
}

/// Groups of four digits, four groups in a line of the certificate card.
pub fn fingerprint(sha256: &str) -> String {
    let mut text = String::new();
    for (i, digit) in sha256.chars().enumerate() {
        if i > 0 && i % 32 == 0 {
            text.push('\n');
        } else if i > 0 && i % 4 == 0 {
            text.push(' ');
        }
        text.push(digit.to_ascii_uppercase());
    }
    text
}
