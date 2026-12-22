//! The basic URL parser (URL Standard, section 4.4), written over the parts
//! of the input instead of a character state machine.
use super::super::super::*;

#[derive(Clone, Default)]
pub(in crate::js) struct Record {
    pub scheme: String,
    pub username: String,
    pub password: String,
    /// None when the URL has no authority, as in `data:` and `blob:`.
    pub host: Option<String>,
    pub port: Option<u16>,
    segments: Vec<String>,
    /// The path of a URL such as `data:text/plain,x`.
    opaque: Option<String>,
    pub query: Option<String>,
    pub fragment: Option<String>,
}

fn default_port(scheme: &str) -> Option<u16> {
    match scheme {
        "http" | "ws" => Some(80),
        "https" | "wss" => Some(443),
        "ftp" => Some(21),
        _ => None,
    }
}

fn is_special(scheme: &str) -> bool {
    scheme == "file" || default_port(scheme).is_some()
}

/// Percent-encode everything outside printable ASCII and the given bytes.
fn encode(text: &str, extra: &[u8]) -> String {
    const HEX: &[u8] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if (0x21..=0x7e).contains(&byte) && !extra.contains(&byte) || byte == b' ' && !extra.contains(&b' ') {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push(HEX[(byte >> 4) as usize] as char);
            out.push(HEX[(byte & 15) as usize] as char);
        }
    }
    out
}

const PATH: &[u8] = b" \"#<>?`{}^";
const USER: &[u8] = b" \"#<>?`{}/:;=@[\\]^|";
const FRAGMENT: &[u8] = b" \"<>`";

fn decode(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = |i: usize| bytes.get(i).and_then(|b| (*b as char).to_digit(16));
        if let (b'%', Some(high), Some(low)) = (bytes[at], hex(at + 1), hex(at + 2)) {
            out.push((high * 16 + low) as u8);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    out
}

fn split_scheme(text: &str) -> Option<(String, &str)> {
    let (scheme, rest) = text.split_once(':')?;
    let valid = scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'));
    valid.then(|| (scheme.to_ascii_lowercase(), rest))
}

impl Record {
    pub fn parse(input: &str, base: Option<&Record>) -> Option<Record> {
        let input = input.trim_matches(|c: char| c <= ' ');
        let cleaned: String;
        let input = if input.contains(['\t', '\n', '\r']) {
            cleaned = input.chars().filter(|c| !matches!(c, '\t' | '\n' | '\r')).collect();
            cleaned.as_str()
        } else {
            input
        };
        let (input, fragment) = match input.split_once('#') {
            Some((rest, fragment)) => (rest, Some(encode(fragment, FRAGMENT))),
            None => (input, None),
        };
        let mut url = match split_scheme(input) {
            // A special scheme without slashes is relative to an equal base.
            Some((scheme, rest)) => match base {
                Some(base) if is_special(&scheme) && base.scheme == scheme
                    && base.opaque.is_none() && !rest.starts_with(['/', '\\']) => Self::relative(rest, base)?,
                _ => Self::absolute(scheme, rest)?,
            },
            None => {
                let base = base?;
                if base.opaque.is_some() {
                    if !input.is_empty() || fragment.is_none() {
                        return None;
                    }
                    base.clone()
                } else {
                    Self::relative(input, base)?
                }
            }
        };
        url.fragment = fragment;
        Some(url)
    }

    fn absolute(scheme: String, rest: &str) -> Option<Record> {
        let mut url = Record { scheme, ..Record::default() };
        let (path, query) = split_query(rest);
        let special = is_special(&url.scheme);
        let slashes = path.bytes().take_while(|b| *b == b'/' || special && *b == b'\\').count();
        if url.scheme == "file" {
            url.host = Some(String::new());
            let rest = &path[slashes.min(2)..];
            if slashes == 2 {
                let end = rest.find(['/', '\\']).unwrap_or(rest.len());
                if !is_drive(&rest[..end]) {
                    let host = parse_host(&rest[..end], true)?;
                    url.host = Some(if host == "localhost" { String::new() } else { host });
                    url.append(&rest[end..]);
                } else {
                    url.append(rest);
                }
            } else {
                url.append(rest);
            }
        } else if special || slashes >= 2 {
            let rest = &path[if special { slashes } else { 2 }..];
            let end = rest.find(|c| c == '/' || special && c == '\\').unwrap_or(rest.len());
            url.authority(&rest[..end])?;
            url.append(&rest[end..]);
        } else if slashes == 1 {
            url.append(path);
        } else {
            url.opaque = Some(encode(path, b""));
        }
        url.query = query.map(|q| url.encode_query(q));
        Some(url)
    }

    fn relative(rest: &str, base: &Record) -> Option<Record> {
        let (path, query) = split_query(rest);
        let special = is_special(&base.scheme);
        let slash = |i: usize| path.as_bytes().get(i).is_some_and(|b| *b == b'/' || special && *b == b'\\');
        if slash(0) && slash(1) {
            return Self::absolute(base.scheme.clone(), rest);
        }
        let mut url = Record { query: None, fragment: None, ..base.clone() };
        if slash(0) {
            url.segments.clear();
            url.append(path);
        } else if path.is_empty() {
            url.query = base.query.clone();
        } else {
            url.segments.pop();
            url.append(path);
        }
        if let Some(query) = query {
            url.query = Some(url.encode_query(query));
        }
        Some(url)
    }

    fn authority(&mut self, text: &str) -> Option<()> {
        let special = is_special(&self.scheme);
        let host = match text.rsplit_once('@') {
            Some((user, host)) => {
                if host.is_empty() {
                    return None;
                }
                let (name, password) = user.split_once(':').unwrap_or((user, ""));
                self.username = encode(name, USER);
                self.password = encode(password, USER);
                host
            }
            None => text,
        };
        let split = host.rfind(':').filter(|at| !host[*at..].contains(']'));
        let (host, port) = split.map_or((host, ""), |at| (&host[..at], &host[at + 1..]));
        if host.is_empty() && (special || split.is_some()) {
            return None;
        }
        self.host = Some(parse_host(host, special)?);
        if !port.is_empty() {
            if !port.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let port = port.trim_start_matches('0');
            let port = if port.is_empty() { 0 } else { port.parse::<u16>().ok()? };
            self.port = Some(port).filter(|p| default_port(&self.scheme) != Some(*p));
        }
        Some(())
    }

    /// Add path text to the segments, resolving dot segments.
    fn append(&mut self, path: &str) {
        let special = is_special(&self.scheme);
        let path = path.strip_prefix(|c| c == '/' || special && c == '\\').unwrap_or(path);
        if path.is_empty() && !special && self.segments.is_empty() && self.host.is_some() {
            return;
        }
        let mut parts = path.split(|c| c == '/' || special && c == '\\').peekable();
        while let Some(part) = parts.next() {
            let last = parts.peek().is_none();
            let dots = part.to_ascii_lowercase().replace("%2e", ".");
            match dots.as_str() {
                ".." => {
                    if !(self.scheme == "file" && self.segments.len() == 1 && is_drive(&self.segments[0])) {
                        self.segments.pop();
                    }
                    if last {
                        self.segments.push(String::new());
                    }
                }
                "." => {
                    if last {
                        self.segments.push(String::new());
                    }
                }
                _ if self.scheme == "file" && self.segments.is_empty() && is_drive(part) => {
                    self.segments.push(alloc::format!("{}:", &part[..1]));
                }
                _ => self.segments.push(encode(part, PATH)),
            }
        }
    }

    pub fn encode_query(&self, query: &str) -> String {
        let query: String = query.chars().filter(|c| !matches!(c, '\t' | '\n' | '\r')).collect();
        encode(&query, if is_special(&self.scheme) { b" \"#<>'" } else { b" \"#<>" })
    }

    pub fn path(&self) -> String {
        if let Some(path) = &self.opaque {
            return path.clone();
        }
        let mut out = String::new();
        for segment in &self.segments {
            out.push('/');
            out.push_str(segment);
        }
        out
    }

    pub fn host_and_port(&self) -> String {
        let mut out = self.host.clone().unwrap_or_default();
        if let Some(port) = self.port {
            out.push_str(&alloc::format!(":{port}"));
        }
        out
    }

    pub fn origin(&self) -> String {
        if default_port(&self.scheme).is_some() {
            return alloc::format!("{}://{}", self.scheme, self.host_and_port());
        }
        if self.scheme == "blob" {
            if let Some(inner) = Record::parse(&self.path(), None).filter(|r| matches!(r.scheme.as_str(), "http" | "https")) {
                return inner.origin();
            }
        }
        "null".into()
    }

    pub fn href(&self) -> String {
        let mut out = alloc::format!("{}:", self.scheme);
        if self.host.is_some() {
            out.push_str("//");
            if !self.username.is_empty() || !self.password.is_empty() {
                out.push_str(&self.username);
                if !self.password.is_empty() {
                    out.push(':');
                    out.push_str(&self.password);
                }
                out.push('@');
            }
            out.push_str(&self.host_and_port());
        } else if self.opaque.is_none() && self.segments.len() > 1 && self.segments[0].is_empty() {
            out.push_str("/.");
        }
        out.push_str(&self.path());
        for (mark, part) in [('?', &self.query), ('#', &self.fragment)] {
            if let Some(part) = part {
                out.push(mark);
                out.push_str(part);
            }
        }
        out
    }

    fn no_credentials(&self) -> bool {
        self.host.as_deref().unwrap_or("").is_empty() || self.scheme == "file"
    }

    pub fn set_scheme(&mut self, value: &str) {
        let Some((scheme, _)) = split_scheme(&alloc::format!("{value}:")) else { return };
        if is_special(&scheme) != is_special(&self.scheme) || scheme == "file" && (self.port.is_some() || !self.username.is_empty())
            || self.scheme == "file" && self.no_credentials() {
            return;
        }
        self.scheme = scheme;
        self.port = self.port.filter(|p| default_port(&self.scheme) != Some(*p));
    }

    pub fn set_username(&mut self, value: &str) {
        if !self.no_credentials() {
            self.username = encode(value, USER);
        }
    }

    pub fn set_password(&mut self, value: &str) {
        if !self.no_credentials() {
            self.password = encode(value, USER);
        }
    }

    fn change_host(&mut self, value: &str, with_port: bool) {
        if self.opaque.is_some() {
            return;
        }
        let special = is_special(&self.scheme);
        let end = value.find(|c| matches!(c, '/' | '?' | '#') || special && c == '\\').unwrap_or(value.len());
        let value = &value[..end];
        let split = value.rfind(':').filter(|at| !value[*at..].contains(']'));
        let (host, port) = split.map_or((value, None), |at| (&value[..at], Some(&value[at + 1..])));
        if host.is_empty() && (special && self.scheme != "file" || port.is_some()) || host.contains('@')
            || port.is_some() && !with_port {
            return;
        }
        let Some(host) = parse_host(host, special) else { return };
        self.host = Some(host);
        if let Some(port) = port.filter(|p| with_port && !p.is_empty()) {
            self.set_port(port);
        }
    }

    pub fn set_host(&mut self, value: &str) {
        self.change_host(value, true);
    }

    pub fn set_hostname(&mut self, value: &str) {
        self.change_host(value, false);
    }

    pub fn set_port(&mut self, value: &str) {
        if self.no_credentials() {
            return;
        }
        let digits: String = value.chars().take_while(char::is_ascii_digit).collect();
        if value.is_empty() {
            self.port = None;
        } else if let Ok(port) = digits.parse::<u16>() {
            self.port = Some(port).filter(|p| default_port(&self.scheme) != Some(*p));
        }
    }

    pub fn set_path(&mut self, value: &str) {
        if self.opaque.is_none() {
            self.segments.clear();
            self.append(value);
        }
    }

    pub fn set_hash(&mut self, value: &str) {
        let value = value.strip_prefix('#').unwrap_or(value);
        self.fragment = (!value.is_empty()).then(|| encode(value, FRAGMENT));
    }
}

fn split_query(text: &str) -> (&str, Option<&str>) {
    text.split_once('?').map_or((text, None), |(path, query)| (path, Some(query)))
}

fn is_drive(text: &str) -> bool {
    matches!(text.as_bytes(), [letter, b':' | b'|'] if letter.is_ascii_alphabetic())
}

fn parse_host(text: &str, special: bool) -> Option<String> {
    if let Some(address) = text.strip_prefix('[') {
        let address: core::net::Ipv6Addr = address.strip_suffix(']')?.parse().ok()?;
        return Some(alloc::format!("[{address}]"));
    }
    if !special {
        let bad = |c: char| matches!(c, '\0' | ' ' | '<' | '>' | '[' | ']' | '\\' | '^' | '|');
        return (!text.contains(bad)).then(|| encode(text, b""));
    }
    let text = String::from_utf8(decode(text)).ok()?.to_lowercase();
    let mut labels: Vec<String> = Vec::new();
    for label in text.split(['.', '\u{3002}', '\u{ff0e}', '\u{ff61}']) {
        labels.push(if label.is_ascii() { label.into() } else { alloc::format!("xn--{}", punycode(label)?) });
    }
    let host = labels.join(".");
    let bad = |c: char| c <= ' ' || matches!(c, '#' | '/' | ':' | '<' | '>' | '?' | '@' | '[' | '\\' | ']' | '^' | '|' | '%' | '\x7f');
    if host.contains(bad) {
        return None;
    }
    let last = host.trim_end_matches('.').rsplit('.').next().unwrap_or("");
    let numeric = !last.is_empty() && (last.bytes().all(|b| b.is_ascii_digit()) || part_of_address(last).is_some());
    if numeric { parse_v4(&host) } else { Some(host) }
}

fn part_of_address(text: &str) -> Option<u64> {
    let (digits, radix) = match text.strip_prefix("0x") {
        Some(rest) => (rest, 16),
        None if text.len() > 1 && text.starts_with('0') => (&text[1..], 8),
        None => (text, 10),
    };
    if digits.is_empty() { (radix == 16).then_some(0) } else { u64::from_str_radix(digits, radix).ok() }
}

fn parse_v4(host: &str) -> Option<String> {
    let host = host.strip_suffix('.').unwrap_or(host);
    let parts: Vec<u64> = host.split('.').map(part_of_address).collect::<Option<_>>()?;
    let (last, first) = parts.split_last()?;
    if first.len() > 3 || first.iter().any(|p| *p > 255) || *last >= 256u64.pow(4 - first.len() as u32) {
        return None;
    }
    let mut address = *last;
    for (i, part) in first.iter().enumerate() {
        address += part << (8 * (3 - i));
    }
    Some(alloc::format!("{}", core::net::Ipv4Addr::from(address as u32)))
}

/// RFC 3492.
fn punycode(label: &str) -> Option<String> {
    let input: Vec<u32> = label.chars().map(|c| c as u32).collect();
    let mut out: String = label.chars().filter(char::is_ascii).collect();
    let basic = out.len() as u32;
    let mut handled = basic;
    if basic > 0 {
        out.push('-');
    }
    let (mut n, mut delta, mut bias) = (128u32, 0u32, 72u32);
    while (handled as usize) < input.len() {
        let next = *input.iter().filter(|c| **c >= n).min()?;
        delta = delta.checked_add((next - n).checked_mul(handled + 1)?)?;
        n = next;
        for &c in &input {
            if c < n {
                delta = delta.checked_add(1)?;
            }
            if c != n {
                continue;
            }
            let mut q = delta;
            let mut k = 36;
            loop {
                let t = if k <= bias { 1 } else if k >= bias + 26 { 26 } else { k - bias };
                let digit = if q < t { q } else { t + (q - t) % (36 - t) };
                out.push((if digit < 26 { b'a' + digit as u8 } else { b'0' + (digit - 26) as u8 }) as char);
                if q < t {
                    break;
                }
                q = (q - t) / (36 - t);
                k += 36;
            }
            delta = if handled == basic { delta / 700 } else { delta / 2 };
            delta += delta / (handled + 1);
            let mut k = 0;
            while delta > 455 {
                delta /= 35;
                k += 36;
            }
            bias = k + 36 * delta / (delta + 38);
            delta = 0;
            handled += 1;
        }
        delta += 1;
        n += 1;
    }
    Some(out)
}
