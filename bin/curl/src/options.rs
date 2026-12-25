//! The command line.
use alloc::{format, string::String, vec::Vec};

use libhttpwire::{request, url};

use crate::files;

pub enum Output {
    /// Of `-O`: named like the file on the server.
    Remote,
    /// Of `-o`.
    File(String),
}

/// What is sent behind the head.
pub enum Content {
    Data(Vec<u8>),
    /// Of `-T`: read while it is sent.
    File { path: String, size: u64 },
}

#[derive(Default)]
pub struct Options {
    pub urls: Vec<String>,
    pub outputs: Vec<Output>,
    pub folder: Option<String>,
    pub make_folders: bool,
    method: Option<String>,
    /// Of `-X`: stays after a redirect, too.
    pub fixed_method: bool,
    pub head_only: bool,
    pub show_head: bool,
    pub save_head: Option<String>,
    pub headers: Vec<String>,
    data: Option<Vec<u8>>,
    json: bool,
    in_query: bool,
    fields: Vec<request::Field>,
    upload: Option<String>,
    pub content: Option<Content>,
    pub kind: Option<String>,
    pub agent: Option<String>,
    pub referer: Option<String>,
    pub cookies: Option<String>,
    pub user: Option<String>,
    pub bearer: Option<String>,
    pub follow: bool,
    pub max_redirects: Option<u32>,
    pub fail: bool,
    pub fail_with_body: bool,
    pub silent: bool,
    pub show_error: bool,
    pub quiet_progress: bool,
    pub verbose: bool,
    pub write_out: Option<String>,
    /// In milliseconds, like the next one.
    pub max_time: Option<u32>,
    pub connect_time: Option<u32>,
    pub range: Option<String>,
    /// `Some(None)` looks how much of the file is there.
    pub resume: Option<Option<u64>>,
    pub retries: u32,
    pub retry_delay: Option<u32>,
    pub compressed: bool,
    pub insecure: bool,
    pub only_v4: bool,
    pub only_v6: bool,
    /// Of `--proto`.
    pub no_http: bool,
    pub no_https: bool,
}

pub enum Ask {
    Run(Options),
    Help,
    Version,
}

/// Long names of the short options. The second list takes a value.
const SHORT: &[(char, &str)] = &[
    ('#', "progress-bar"), ('4', "ipv4"), ('6', "ipv6"), ('f', "fail"), ('G', "get"), ('h', "help"), ('i', "include"),
    ('I', "head"), ('k', "insecure"), ('L', "location"), ('N', "no-buffer"), ('O', "remote-name"), ('s', "silent"),
    ('S', "show-error"), ('v', "verbose"), ('V', "version"),
];
const SHORT_WITH_VALUE: &[(char, &str)] = &[
    ('A', "user-agent"), ('b', "cookie"), ('C', "continue-at"), ('d', "data"), ('D', "dump-header"), ('e', "referer"),
    ('F', "form"), ('H', "header"), ('m', "max-time"), ('o', "output"), ('r', "range"), ('T', "upload-file"),
    ('u', "user"), ('w', "write-out"), ('X', "request"),
];
const LONG_WITH_VALUE: &[&str] = &[
    "connect-timeout", "data-ascii", "data-binary", "data-raw", "data-urlencode", "form-string", "json", "max-redirs",
    "oauth2-bearer", "output-dir", "proto", "retry", "retry-delay", "url",
];

pub fn read(words: Vec<String>) -> Result<Ask, String> {
    let mut o = Options::default();
    let mut words = words.into_iter();
    let mut only_urls = false;
    while let Some(word) = words.next() {
        let missing = |name: &str| format!("option {name}: requires parameter");
        if only_urls || word == "-" || !word.starts_with('-') {
            o.urls.push(word);
        } else if word == "--" {
            only_urls = true;
        } else if let Some(name) = word.strip_prefix("--") {
            let takes = LONG_WITH_VALUE.contains(&name) || SHORT_WITH_VALUE.iter().any(|s| s.1 == name);
            let value = if takes { words.next().ok_or_else(|| missing(&word))? } else { String::new() };
            match name {
                "help" => return Ok(Ask::Help),
                "version" => return Ok(Ask::Version),
                _ => o.set(name, value)?,
            }
        } else {
            let mut letters = word[1..].char_indices();
            while let Some((at, letter)) = letters.next() {
                let find = |list: &[(char, &'static str)]| list.iter().find(|s| s.0 == letter).map(|s| s.1);
                match find(SHORT) {
                    Some("help") => return Ok(Ask::Help),
                    Some("version") => return Ok(Ask::Version),
                    Some(name) => {
                        o.set(name, String::new())?;
                        continue;
                    }
                    None => {}
                }
                let name = find(SHORT_WITH_VALUE).ok_or_else(|| format!("option -{letter}: is unknown"))?;
                // The value follows at once or as the next word.
                let rest = &word[1 + at + letter.len_utf8()..];
                let value = if rest.is_empty() { words.next().ok_or_else(|| missing(&format!("-{letter}")))? } else { rest.into() };
                o.set(name, value)?;
                break;
            }
        }
    }
    if o.urls.is_empty() {
        return Err("no URL specified".into());
    }
    o.finish()?;
    Ok(Ask::Run(o))
}

/// "2.5" as milliseconds.
fn seconds(name: &str, text: &str) -> Result<u32, String> {
    let (whole, part) = text.split_once('.').unwrap_or((text, ""));
    let digits = |t: &str| t.bytes().all(|c| c.is_ascii_digit());
    let value = whole.parse::<u32>().ok().and_then(|w| w.checked_mul(1000)).filter(|_| digits(whole) && digits(part));
    let part: u32 = part.bytes().chain(*b"000").take(3).fold(0, |all, c| all * 10 + (c & 15) as u32);
    value.and_then(|v| v.checked_add(part)).ok_or_else(|| format!("option --{name}: expected a number of seconds"))
}

fn number<T: core::str::FromStr>(name: &str, text: &str) -> Result<T, String> {
    text.parse().map_err(|_| format!("option --{name}: expected a number"))
}

impl Options {
    fn set(&mut self, name: &str, value: String) -> Result<(), String> {
        match name {
            "url" => self.urls.push(value),
            "output" => self.outputs.push(Output::File(value)),
            "remote-name" => self.outputs.push(Output::Remote),
            "output-dir" => self.folder = Some(value),
            "create-dirs" => self.make_folders = true,
            "request" => {
                if value.is_empty() || !value.bytes().all(|c| c.is_ascii_alphabetic() || b"-_".contains(&c)) {
                    return Err("option -X: this is no method".into());
                }
                self.method = Some(value);
                self.fixed_method = true;
            }
            "head" => self.head_only = true,
            "include" => self.show_head = true,
            "dump-header" => self.save_head = Some(value),
            "header" => match value.strip_prefix('@') {
                Some(file) => {
                    let text = files::read(file)?;
                    let text = String::from_utf8_lossy(&text);
                    for line in text.lines().filter(|l| !l.trim().is_empty()) {
                        self.add_header(line.into())?;
                    }
                }
                None => self.add_header(value)?,
            },
            "data" | "data-ascii" => {
                let data = match value.strip_prefix('@') {
                    Some(file) => files::read(file)?.into_iter().filter(|c| !matches!(c, b'\r' | b'\n' | 0)).collect(),
                    None => value.into_bytes(),
                };
                self.add_data(data);
            }
            "data-raw" => self.add_data(value.into_bytes()),
            "data-binary" => self.add_data(files::given(value)?),
            "data-urlencode" => {
                let at = value.find(['=', '@']);
                let (name, rest) = at.map_or(("", &value[..]), |at| (&value[..at], &value[at + 1..]));
                let data = if at.is_some_and(|at| value.as_bytes()[at] == b'@') { files::read(rest)? } else { rest.as_bytes().into() };
                let coded = url::encode(&data).replace("%20", "+");
                self.add_data(if name.is_empty() { coded } else { format!("{name}={coded}") }.into_bytes());
            }
            "json" => {
                let data = files::given(value)?;
                self.data.get_or_insert_default().extend(data);
                self.json = true;
            }
            "get" => self.in_query = true,
            "form" => self.fields.push(field(&value)?),
            "form-string" => {
                let (name, text) = value.split_once('=').ok_or("option --form-string: expected name=value")?;
                self.fields.push(request::Field { name: name.into(), data: text.into(), file: None, kind: None });
            }
            "upload-file" => self.upload = Some(value),
            "user-agent" => self.agent = Some(line(name, value)?),
            "referer" => self.referer = Some(line(name, value)?),
            "cookie" => {
                if !value.contains('=') {
                    return Err("option -b: files with cookies are not supported, expected name=value".into());
                }
                self.cookies = Some(line(name, value)?);
            }
            "user" => {
                if !value.contains(':') {
                    return Err("option -u: expected user:password".into());
                }
                self.user = Some(value);
            }
            "oauth2-bearer" => self.bearer = Some(line(name, value)?),
            "location" => self.follow = true,
            "max-redirs" => self.max_redirects = Some(if value == "-1" { u32::MAX } else { number(name, &value)? }),
            "fail" => self.fail = true,
            "fail-with-body" => self.fail_with_body = true,
            "silent" => self.silent = true,
            "show-error" => self.show_error = true,
            "no-progress-meter" => self.quiet_progress = true,
            "verbose" => self.verbose = true,
            "write-out" => self.write_out = Some(match value.strip_prefix('@') {
                Some(file) => String::from_utf8_lossy(&files::read(file)?).into_owned(),
                None => value,
            }),
            "max-time" => self.max_time = Some(seconds(name, &value)?).filter(|t| *t != 0),
            "connect-timeout" => self.connect_time = Some(seconds(name, &value)?).filter(|t| *t != 0),
            "range" => {
                if value.is_empty() || !value.bytes().all(|c| c.is_ascii_digit() || b"-,".contains(&c)) {
                    return Err("option -r: expected a range like 0-499".into());
                }
                self.range = Some(value);
            }
            "continue-at" => self.resume = Some(if value == "-" { None } else { Some(number(name, &value)?) }),
            "retry" => self.retries = number(name, &value)?,
            "retry-delay" => self.retry_delay = Some(seconds(name, &value)?),
            "compressed" => self.compressed = true,
            "insecure" => self.insecure = true,
            "ipv4" => self.only_v4 = true,
            "ipv6" => self.only_v6 = true,
            "proto" => self.protocols(&value)?,
            // Always so, or only a wish.
            "progress-bar" | "no-buffer" | "http1.1" | "http2" | "tlsv1" | "tlsv1.0" | "tlsv1.1" | "tlsv1.2" | "globoff" => {}
            _ => return Err(format!("option --{name}: is unknown or not supported")),
        }
        Ok(())
    }

    fn add_header(&mut self, text: String) -> Result<(), String> {
        if request::header(&text).is_none() {
            return Err("option -H: expected \"Name: value\"".into());
        }
        self.headers.push(text);
        Ok(())
    }

    fn add_data(&mut self, more: Vec<u8>) {
        match &mut self.data {
            Some(data) => {
                data.push(b'&');
                data.extend(more);
            }
            None => self.data = Some(more),
        }
    }

    /// "=https", "-http" or "http,https".
    fn protocols(&mut self, text: &str) -> Result<(), String> {
        for part in text.split(',') {
            let (sign, name) = match part.chars().next() {
                Some(sign @ ('=' | '+' | '-')) => (sign, &part[1..]),
                _ => ('+', part),
            };
            let (http, https) = match name {
                "http" => (true, false),
                "https" => (false, true),
                "all" => (true, true),
                // Protocols that we do not have.
                _ => (false, false),
            };
            match sign {
                '=' => (self.no_http, self.no_https) = (!http, !https),
                '+' => (self.no_http, self.no_https) = (self.no_http && !http, self.no_https && !https),
                _ => (self.no_http, self.no_https) = (self.no_http || http, self.no_https || https),
            }
        }
        if self.no_http && self.no_https { Err("option --proto: nothing is left".into()) } else { Ok(()) }
    }

    /// Puts together what several options say.
    fn finish(&mut self) -> Result<(), String> {
        let sources = [self.data.is_some(), !self.fields.is_empty(), self.upload.is_some(), self.head_only && !self.in_query];
        if sources.iter().filter(|s| **s).count() > 1 {
            return Err("only one of -d, -F, -T and -I is possible".into());
        }
        if self.resume.is_some() && self.range.is_some() {
            return Err("only one of -C and -r is possible".into());
        }
        if let Some(data) = self.data.take() {
            if self.in_query {
                let text = String::from_utf8(data).map_err(|_| "option -G: this data cannot be part of an address")?;
                self.query(&text);
            } else {
                self.content = Some(Content::Data(data));
                self.kind = Some(if self.json { "application/json" } else { "application/x-www-form-urlencoded" }.into());
            }
        } else if !self.fields.is_empty() {
            let boundary = format!("------------------------{:016x}", files::random());
            self.content = Some(Content::Data(request::multipart(&self.fields, &boundary)));
            self.kind = Some(format!("multipart/form-data; boundary={boundary}"));
        } else if let Some(path) = self.upload.take() {
            // A folder as the address gets the name of the file.
            let name = path.rsplit('/').next().unwrap_or("");
            for url in self.urls.iter_mut().filter(|u| u.ends_with('/') && path != "-") {
                url.push_str(&url::encode(name.as_bytes()));
            }
            self.content = Some(match path.as_str() {
                "-" => Content::Data(files::read("-")?),
                _ => Content::File { size: files::size(&path).ok_or_else(|| format!("cannot open '{path}'"))?, path },
            });
            self.method.get_or_insert("PUT".into());
        }
        Ok(())
    }

    fn query(&mut self, text: &str) {
        for url in &mut self.urls {
            let (front, part) = url.split_once('#').map_or((&url[..], None), |(f, p)| (f, Some(p)));
            let sign = if front.contains('?') { '&' } else { '?' };
            *url = format!("{front}{sign}{text}{}{}", if part.is_some() { "#" } else { "" }, part.unwrap_or(""));
        }
    }

    pub fn method(&self) -> &str {
        match (&self.method, self.head_only, &self.content) {
            (Some(method), ..) => method,
            (None, true, _) => "HEAD",
            (None, false, Some(_)) => "POST",
            _ => "GET",
        }
    }

    pub fn wants_json(&self) -> bool {
        self.json
    }
}

/// A value that becomes a line of the head.
fn line(name: &str, value: String) -> Result<String, String> {
    if value.contains(['\r', '\n', '\0']) { Err(format!("option --{name}: a line break is not possible")) } else { Ok(value) }
}

/// "name=text", "name=@file;type=image/png;filename=a.png" or "name=<file".
fn field(text: &str) -> Result<request::Field, String> {
    let (name, value) = text.split_once('=').ok_or("option -F: expected name=value")?;
    let mut parts = value.split(';');
    let mut value = String::from(parts.next().unwrap_or(""));
    let (mut kind, mut file) = (None, None);
    for part in parts {
        if let Some(text) = part.trim_start().strip_prefix("type=") {
            kind = Some(text.into());
        } else if let Some(text) = part.trim_start().strip_prefix("filename=") {
            file = Some(text.trim_matches('"').into());
        } else {
            // It belongs to the text.
            value = format!("{value};{part}");
        }
    }
    let data = if let Some(path) = value.strip_prefix('@') {
        file.get_or_insert_with(|| path.rsplit('/').next().unwrap_or("").into());
        kind.get_or_insert_with(|| request::kind_of(path).into());
        files::read(path)?
    } else if let Some(path) = value.strip_prefix('<') {
        files::read(path)?
    } else {
        value.into_bytes()
    };
    Ok(request::Field { name: name.into(), data, file, kind })
}
