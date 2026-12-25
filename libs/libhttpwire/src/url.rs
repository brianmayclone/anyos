//! Addresses of web servers, as RFC 3986 describes them.
use alloc::{format, string::String, vec::Vec};

#[derive(Clone, Debug, PartialEq)]
pub struct Url {
    pub https: bool,
    /// In small letters, an IPv6 address without its brackets.
    pub host: String,
    pub port: u16,
    /// Path and query, always with a slash at the start.
    pub target: String,
    /// "user:password" from the address.
    pub user: Option<String>,
}

#[derive(Debug, PartialEq)]
pub enum Bad {
    Scheme(String),
    Malformed,
}

/// The scheme in front of "://".
fn scheme(text: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = text.split_once("://")?;
    let valid = scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme.bytes().all(|c| c.is_ascii_alphanumeric() || b"+-.".contains(&c));
    valid.then_some((scheme, rest))
}

impl Url {
    pub fn parse(text: &str) -> Result<Url, Bad> {
        let (name, rest) = scheme(text).unwrap_or(("http", text));
        let https = match name.to_ascii_lowercase().as_str() {
            "http" => false,
            "https" => true,
            other => return Err(Bad::Scheme(other.into())),
        };
        let rest = rest.split('#').next().unwrap_or("");
        let end = rest.find(['/', '?']).unwrap_or(rest.len());
        let (authority, target) = rest.split_at(end);
        let (user, place) = match authority.rsplit_once('@') {
            Some((user, place)) => (Some(decode(user).ok_or(Bad::Malformed)?), place),
            None => (None, authority),
        };
        let (host, port) = if let Some(inner) = place.strip_prefix('[') {
            let (host, after) = inner.split_once(']').ok_or(Bad::Malformed)?;
            host.parse::<core::net::Ipv6Addr>().map_err(|_| Bad::Malformed)?;
            match after {
                "" => (host, ""),
                _ => (host, after.strip_prefix(':').ok_or(Bad::Malformed)?),
            }
        } else {
            place.split_once(':').unwrap_or((place, ""))
        };
        let valid = |c: u8| c.is_ascii_alphanumeric() || b"-._~:".contains(&c);
        if host.is_empty() || host.len() > 253 || !host.bytes().all(valid) {
            return Err(Bad::Malformed);
        }
        let port = match port {
            "" => if https { 443 } else { 80 },
            digits if digits.bytes().all(|c| c.is_ascii_digit()) => {
                digits.parse().ok().filter(|p| *p != 0).ok_or(Bad::Malformed)?
            }
            _ => return Err(Bad::Malformed),
        };
        // A blank or a line break would end the line of the request.
        if target.bytes().any(|c| c <= b' ' || c == 127) {
            return Err(Bad::Malformed);
        }
        Ok(Url { https, host: host.to_ascii_lowercase(), port, target: clean(target), user })
    }

    /// The host as the request and messages name it.
    pub fn authority(&self) -> String {
        let host = if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() };
        if self.port == if self.https { 443 } else { 80 } { host } else { format!("{host}:{}", self.port) }
    }

    /// Without user and password.
    pub fn text(&self) -> String {
        format!("{}://{}{}", if self.https { "https" } else { "http" }, self.authority(), self.target)
    }

    /// Where a redirect leads.
    pub fn follow(&self, location: &str) -> Result<Url, Bad> {
        // Servers send blanks and other signs as they are.
        let mut to = String::new();
        for c in location.trim().chars() {
            match c {
                ' ' => to.push_str("%20"),
                c if c.is_control() => return Err(Bad::Malformed),
                c => to.push(c),
            }
        }
        if scheme(&to).is_some() {
            return Url::parse(&to);
        }
        if let Some(rest) = to.strip_prefix("//") {
            return Url::parse(&format!("{}://{rest}", if self.https { "https" } else { "http" }));
        }
        let to = to.split('#').next().unwrap_or("");
        let path = self.target.split('?').next().unwrap_or("/");
        let target = match to.as_bytes().first() {
            None => self.target.clone(),
            Some(b'/') => to.into(),
            Some(b'?') => format!("{path}{to}"),
            _ => format!("{}{to}", &path[..path.rfind('/').map_or(0, |at| at + 1)]),
        };
        Ok(Url { target: clean(&target), user: None, ..self.clone() })
    }

    /// Secrets for one server are not for another.
    pub fn same_server(&self, other: &Url) -> bool {
        (self.https, &self.host, self.port) == (other.https, &other.host, other.port)
    }

    /// Adds to the query.
    pub fn add_query(&mut self, text: &str) {
        if !text.is_empty() {
            self.target.push(if self.target.contains('?') { '&' } else { '?' });
            self.target.push_str(text);
        }
    }

    /// The name of the file for `-O`: the last part of the path.
    pub fn file_name(&self) -> Option<&str> {
        let name = self.target.split('?').next()?.rsplit('/').next()?;
        (!matches!(name, "" | "." | "..") && !name.contains('\\')).then_some(name)
    }
}

/// Resolves "." and ".." in the path and encodes what is not ASCII.
fn clean(target: &str) -> String {
    let (path, query) = match target.find('?') {
        Some(at) => target.split_at(at),
        None => (target, ""),
    };
    let mut parts: Vec<&str> = Vec::new();
    let all: Vec<&str> = path.split('/').skip(1).collect();
    for (i, part) in all.iter().enumerate() {
        let last = i + 1 == all.len();
        match *part {
            "." | ".." => {
                if *part == ".." {
                    parts.pop();
                }
                if last {
                    parts.push("");
                }
            }
            part => parts.push(part),
        }
    }
    let mut out = String::from("/");
    for byte in parts.join("/").bytes().chain(query.bytes()) {
        if byte.is_ascii() { out.push(byte as char) } else { out.push_str(&format!("%{byte:02X}")) }
    }
    out
}

/// Resolves "%41".
fn decode(text: &str) -> Option<String> {
    let mut out = Vec::new();
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        out.push(if byte == b'%' {
            let mut digit = || (bytes.next()? as char).to_digit(16);
            (digit()? * 16 + digit()?) as u8
        } else {
            byte
        });
    }
    String::from_utf8(out).ok()
}

/// For values of a form.
pub fn encode(data: &[u8]) -> String {
    let mut out = String::new();
    for &byte in data {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}
