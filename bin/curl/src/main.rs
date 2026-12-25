//! curl: loads from and sends to web servers. Options and exit codes are
//! those of the well-known program, so scripts work.
#![no_std]
#![no_main]

use alloc::{format, string::String, vec, vec::Vec};
use anyos_std::{fs, print, println, process, sys};
use libhttpwire::request::{self, Request};
use libhttpwire::response::{head_end, Body, Head, MAX_HEAD};
use libhttpwire::url::{Bad, Url};

mod connection;
mod files;
mod options;
mod output;

use connection::Connection;
use options::{Ask, Content, Options};
use output::{Progress, Sink};

anyos_std::entry!(main);

const MAX_REDIRECTS: u32 = 50;
const PART: usize = 32 * 1024;
/// Of a compressed answer, as it is unpacked in one piece.
const MAX_UNPACKED: usize = 256 * 1024 * 1024;

const HELP: &str = "Usage: curl [options] URL...

Receive
  -o, --output FILE        Save to FILE
  -O, --remote-name        Save under the name on the server
      --output-dir DIR     Save files in DIR
      --create-dirs        Create missing folders
  -L, --location           Follow redirects
  -C, --continue-at N      Go on at byte N, with - at the end of the file
  -r, --range RANGE        Only a part, for example 0-499
      --compressed         Ask for a compressed answer and unpack it
Send
  -d, --data DATA          Send DATA as a form, @FILE sends a file
      --data-binary DATA   Send DATA as it is
      --data-urlencode D   Encode DATA first
      --json DATA          Send JSON
  -F, --form NAME=VALUE    Send a form with files, NAME=@FILE
  -T, --upload-file FILE   Send FILE with PUT
  -G, --get                Put the data into the address
  -X, --request METHOD     Use another method
  -H, --header LINE        Add a header
  -u, --user USER:PASSWORD Sign in
  -A, --user-agent NAME    -e, --referer URL    -b, --cookie NAME=VALUE
Show
  -i, --include            Show the head of the answer, too
  -I, --head               Show only the head
  -D, --dump-header FILE   Save the head to FILE
  -v, --verbose            Show what is sent and received
  -s, --silent             No progress and no errors
  -S, --show-error         Errors in spite of -s
  -w, --write-out FORMAT   Show facts afterwards, for example %{http_code}
Rules
  -f, --fail               An error of the server is an error
  -m, --max-time SECONDS       --connect-timeout SECONDS
      --retry N                --retry-delay SECONDS
      --proto =https       Only this protocol
  -k, --insecure           Do not check the certificate this time
  -4, --ipv4    -6, --ipv6    -V, --version    -h, --help";

pub struct Fail {
    code: u32,
    text: String,
}

impl Fail {
    pub fn new(code: u32, text: impl Into<String>) -> Fail {
        Fail { code, text: text.into() }
    }
}

/// For `-w`.
#[derive(Default)]
struct Report {
    head: Option<Head>,
    url: String,
    method: String,
    address: String,
    redirects: u32,
    /// Where a redirect leads that is not followed.
    next: String,
    received: u64,
    sent: u64,
    start: u32,
    connected: u32,
    first: u32,
    total: u32,
}

fn main() -> u32 {
    let mut buf = [0u8; process::ARGS_MAX];
    let words = anyos_std::args::tokenize(process::args(&mut buf));
    let o = match options::read(words) {
        Ok(Ask::Run(options)) => options,
        Ok(Ask::Help) => {
            println!("{}", HELP);
            return 0;
        }
        Ok(Ask::Version) => {
            println!("curl {} (anyOS)\nProtocols: http https\nFeatures: IPv6 libz SSL", env!("CARGO_PKG_VERSION"));
            return 0;
        }
        Err(text) => {
            anyos_std::eprintln!("curl: {}\ncurl: try 'curl --help' for more information", text);
            return 2;
        }
    };
    let mut code = 0;
    for (i, address) in o.urls.iter().enumerate() {
        code = 0;
        if let Err(fail) = load(address, o.outputs.get(i), &o) {
            code = fail.code;
            if !o.silent || o.show_error {
                anyos_std::eprintln!("curl: ({}) {}", fail.code, fail.text);
            }
        }
    }
    code
}

fn load(address: &str, output: Option<&options::Output>, o: &Options) -> Result<(), Fail> {
    let url = Url::parse(address).map_err(bad)?;
    let mut wait = 1000;
    let mut tries = 0;
    loop {
        let mut report = Report { start: sys::uptime_ms(), ..Default::default() };
        let mut sink = Sink::new(output, &url, o)?;
        let result = transfer(&url, &mut sink, o, &mut report, tries == o.retries);
        report.total = sys::uptime_ms().wrapping_sub(report.start);
        let again = match &result {
            Err(fail) => matches!(fail.code, 6 | 28) || fail.code == AGAIN,
            Ok(()) => false,
        };
        if again && tries < o.retries && sink.fresh() {
            tries += 1;
            let pause = o.retry_delay.unwrap_or(wait);
            if !o.silent {
                anyos_std::eprintln!("curl: Trying again in {} s, {} of {}", pause.div_ceil(1000), tries, o.retries);
            }
            process::sleep(pause);
            wait = (wait * 2).min(600_000);
            continue;
        }
        if let Some(format) = &o.write_out {
            print!("{}", facts(format, &report, &sink, result.as_ref().err().map_or(0, |f| f.code)));
        }
        return result;
    }
}

/// The server asks to come back later. Never shown.
const AGAIN: u32 = u32::MAX;

fn bad(bad: Bad) -> Fail {
    match bad {
        Bad::Scheme(name) => Fail::new(1, format!("Protocol \"{name}\" is not supported")),
        Bad::Malformed => Fail::new(3, "The address is not valid"),
    }
}

fn allowed(url: &Url, o: &Options) -> Result<(), Fail> {
    let (off, name) = if url.https { (o.no_https, "https") } else { (o.no_http, "http") };
    if off { Err(Fail::new(1, format!("Protocol \"{name}\" is switched off by --proto"))) } else { Ok(()) }
}

/// Follows redirects until the content is there.
fn transfer(first: &Url, sink: &mut Sink, o: &Options, report: &mut Report, last_try: bool) -> Result<(), Fail> {
    connection::begin(o.max_time);
    let mut url = first.clone();
    let mut method = String::from(o.method());
    let mut content = o.content.as_ref();
    let resume = match (o.resume, &sink.path) {
        (Some(Some(at)), _) => at,
        (Some(None), Some(path)) => files::size(path).unwrap_or(0),
        _ => 0,
    };
    let mut heads = Vec::new();
    loop {
        allowed(&url, o)?;
        report.url = url.text();
        report.method = method.clone();
        let connection = Connection::open(&url, o)?;
        report.address = connection.address.clone();
        report.connected = sys::uptime_ms().wrapping_sub(report.start);
        if o.verbose {
            let about = connection.about();
            let about = if about.is_empty() { about } else { format!(", {about}") };
            anyos_std::eprintln!("* Connected to {} ({}) port {}{}", url.host, connection.address, url.port, about);
        }
        send(&connection, &url, first, &method, content, resume, o, report)?;
        let (head, rest) = receive_head(&connection, o)?;
        report.first = sys::uptime_ms().wrapping_sub(report.start);
        if o.show_head || o.head_only {
            sink.write(head.text.as_bytes(), o)?;
        }
        if let Some(path) = &o.save_head {
            heads.extend_from_slice(head.text.as_bytes());
            let saved = if path == "-" { files::write_all(1, head.text.as_bytes()) } else { fs::write_bytes(path, &heads).is_ok() };
            if !saved {
                return Err(Fail::new(23, format!("Cannot write to {path}")));
            }
        }
        let status = head.status;
        let next = head.redirect().map(|to| url.follow(to));
        if let (true, Some(next)) = (o.follow, &next) {
            if report.redirects >= o.max_redirects.unwrap_or(MAX_REDIRECTS) {
                return Err(Fail::new(47, format!("Maximum ({}) redirects followed", report.redirects)));
            }
            report.redirects += 1;
            let after = request::method_after(status, &method);
            if after != method {
                content = None;
                if !o.fixed_method {
                    method = after.into();
                }
            }
            url = match next {
                Ok(next) => next.clone(),
                Err(Bad::Scheme(name)) => return Err(bad(Bad::Scheme(name.clone()))),
                Err(Bad::Malformed) => return Err(Fail::new(3, "The server redirects to an address that is not valid")),
            };
            continue;
        }
        if let Some(Ok(next)) = next {
            report.next = next.text();
        }
        let result = receive_body(&connection, &head, rest, resume, sink, o, report, last_try);
        report.head = Some(head);
        return result;
    }
}

#[allow(clippy::too_many_arguments)]
fn send(connection: &Connection, url: &Url, first: &Url, method: &str, content: Option<&Content>, resume: u64, o: &Options, report: &mut Report) -> Result<(), Fail> {
    let mut defaults = Vec::new();
    if let Some(token) = &o.bearer {
        defaults.push(("Authorization", format!("Bearer {token}")));
    } else if let Some(user) = o.user.as_ref().or(first.user.as_ref()) {
        let user = if user.contains(':') { user.clone() } else { format!("{user}:") };
        defaults.push(("Authorization", format!("Basic {}", request::base64(user.as_bytes()))));
    }
    if let Some(range) = &o.range {
        defaults.push(("Range", format!("bytes={range}")));
    } else if resume != 0 {
        defaults.push(("Range", format!("bytes={resume}-")));
    }
    let agent = o.agent.clone().unwrap_or_else(|| concat!("curl/", env!("CARGO_PKG_VERSION"), " (anyOS)").into());
    if !agent.is_empty() {
        defaults.push(("User-Agent", agent));
    }
    defaults.push(("Accept", if o.wants_json() { "application/json" } else { "*/*" }.into()));
    if o.compressed {
        defaults.push(("Accept-Encoding", "deflate, gzip".into()));
    }
    if let Some(referer) = &o.referer {
        defaults.push(("Referer", referer.clone()));
    }
    if let Some(cookies) = &o.cookies {
        defaults.push(("Cookie", cookies.clone()));
    }
    if let Some(content) = content {
        let size = match content {
            Content::Data(data) => data.len() as u64,
            Content::File { size, .. } => *size,
        };
        defaults.push(("Content-Length", format!("{size}")));
        if let Some(kind) = &o.kind {
            defaults.push(("Content-Type", kind.clone()));
        }
    }
    let head = Request { method, url, headers: &o.headers, defaults, foreign: !url.same_server(first) }.head();
    if o.verbose {
        show('>', &head);
    }
    connection.send(head.as_bytes())?;
    match content {
        Some(Content::Data(data)) => {
            connection.send(data)?;
            report.sent += data.len() as u64;
        }
        Some(Content::File { path, size }) => {
            let mut file = fs::File::open(path).map_err(|_| Fail::new(26, format!("Cannot read {path}")))?;
            let mut part = vec![0; PART];
            let mut left = *size;
            while left != 0 {
                let want = left.min(PART as u64) as usize;
                let n = match anyos_std::fs::Read::read(&mut file, &mut part[..want]) {
                    Ok(n) if n != 0 => n,
                    _ => return Err(Fail::new(26, format!("Cannot read {path}"))),
                };
                connection.send(&part[..n])?;
                left -= n as u64;
                report.sent += n as u64;
            }
        }
        None => {}
    }
    Ok(())
}

/// For `-v`. Nobody shall read secrets over the shoulder or in a log.
fn show(sign: char, head: &str) {
    for line in head.trim_end().lines() {
        let name = line.split(':').next().unwrap_or("");
        let secret = ["authorization", "cookie", "set-cookie", "proxy-authorization"].iter().any(|n| name.eq_ignore_ascii_case(n));
        if secret {
            anyos_std::eprintln!("{} {}: (hidden)", sign, name);
        } else {
            anyos_std::eprintln!("{} {}", sign, line);
        }
    }
    anyos_std::eprintln!("{}", sign);
}

/// The head of the answer, and what came behind it.
fn receive_head(connection: &Connection, o: &Options) -> Result<(Head, Vec<u8>), Fail> {
    let mut data = Vec::new();
    let mut part = vec![0; PART];
    loop {
        while let Some(end) = head_end(&data) {
            let head = Head::parse(&data[..end]).ok_or_else(|| Fail::new(1, "The server does not answer with HTTP/1.1"))?;
            if o.verbose {
                show('<', &head.text);
            }
            data.drain(..end);
            // The real answer follows notes like "100 Continue".
            if head.status >= 200 {
                return Ok((head, data));
            }
        }
        if data.len() > MAX_HEAD {
            return Err(Fail::new(56, "The head of the answer is too long"));
        }
        match connection.receive(&mut part)? {
            0 if data.is_empty() => return Err(Fail::new(52, "Empty reply from server")),
            0 => return Err(Fail::new(56, "The answer of the server is not complete")),
            n => data.extend_from_slice(&part[..n]),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn receive_body(connection: &Connection, head: &Head, rest: Vec<u8>, resume: u64, sink: &mut Sink, o: &Options, report: &mut Report, last_try: bool) -> Result<(), Fail> {
    let status = head.status;
    if !last_try && matches!(status, 408 | 429 | 500 | 502 | 503 | 504) {
        return Err(Fail::new(AGAIN, ""));
    }
    let refused = || Err(Fail::new(22, format!("The requested URL returned error: {status}")));
    if resume != 0 && !o.head_only {
        // The file was complete already.
        if status == 416 && head.value("content-range").is_some_and(|r| r.strip_prefix("bytes */") == Some(&format!("{resume}"))) {
            return Ok(());
        }
        let fits = head.value("content-range").is_some_and(|r| r.starts_with(&format!("bytes {resume}-")));
        if status == 200 || (status == 206 && !fits) {
            return Err(Fail::new(33, "The server cannot go on in the middle of the file"));
        }
        if status >= 400 {
            return refused();
        }
    }
    if o.fail && status >= 400 {
        return refused();
    }
    let mut body = head.body(o.method()).ok_or_else(|| Fail::new(8, "The answer of the server contradicts itself"))?;
    let total = match &body {
        Body::Length(length) => Some(*length),
        _ => None,
    };
    let coding = head.value("content-encoding").filter(|_| o.compressed).unwrap_or("").to_ascii_lowercase();
    let packed = matches!(coding.as_str(), "gzip" | "x-gzip" | "deflate");
    let mut progress = Progress::new(o, sink, total);
    let mut part = vec![0; PART];
    let mut data = rest;
    let mut content = Vec::new();
    loop {
        let before = content.len();
        body.feed(&data, &mut content).ok_or_else(|| Fail::new(56, "The answer of the server is damaged"))?;
        report.received += (content.len() - before) as u64;
        if !packed {
            if !content.is_empty() {
                sink.write(&content, o)?;
            }
            content.clear();
        } else if content.len() > MAX_UNPACKED {
            return Err(Fail::new(63, "The compressed answer is too large"));
        }
        progress.show(report.received, false);
        if body.done() {
            break;
        }
        match connection.receive(&mut part)? {
            0 if body.may_end() => break,
            0 => return Err(Fail::new(18, "The connection ended before everything was there")),
            n => {
                data.clear();
                data.extend_from_slice(&part[..n]);
            }
        }
    }
    if packed && !content.is_empty() {
        let unpacked = match coding.as_str() {
            // Some servers leave out the frame of zlib.
            "deflate" => libzip::zlib::zlib_decompress_with_limit(&content, MAX_UNPACKED)
                .or_else(|| libzip::inflate::inflate_with_limit(&content, MAX_UNPACKED)),
            _ => libzip::gzip::gzip_decompress_with_limit(&content, MAX_UNPACKED).ok(),
        };
        sink.write(&unpacked.ok_or_else(|| Fail::new(61, "The compressed answer is damaged"))?, o)?;
    }
    sink.finish(o)?;
    progress.show(report.received, true);
    if o.fail_with_body && status >= 400 { refused() } else { Ok(()) }
}

/// Fills in the text of `-w`.
fn facts(text: &str, r: &Report, sink: &Sink, code: u32) -> String {
    let time = |ms: u32| format!("{}.{:03}000", ms / 1000, ms % 1000);
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(['%', '\\']) {
        out.push_str(&rest[..at]);
        let sign = &rest[at..];
        if let Some((name, after)) = sign.strip_prefix("%{").and_then(|s| s.split_once('}')) {
            out.push_str(&match name {
                "http_code" | "response_code" => format!("{:03}", r.head.as_ref().map_or(0, |h| h.status)),
                "http_version" => r.head.as_ref().map_or("0".into(), |h| h.version.clone()),
                "content_type" => r.head.as_ref().and_then(|h| h.value("content-type")).unwrap_or("").into(),
                "url_effective" | "url" => r.url.clone(),
                "redirect_url" => r.next.clone(),
                "num_redirects" => format!("{}", r.redirects),
                "method" => r.method.clone(),
                "remote_ip" => r.address.clone(),
                "filename_effective" => sink.path.clone().unwrap_or_default(),
                "size_download" => format!("{}", r.received),
                "size_upload" => format!("{}", r.sent),
                "speed_download" => format!("{}", r.received * 1000 / r.total.max(1) as u64),
                "time_connect" => time(r.connected),
                "time_starttransfer" => time(r.first),
                "time_total" => time(r.total),
                "exitcode" => format!("{code}"),
                _ => String::new(),
            });
            rest = after;
            continue;
        }
        let (put, length) = match sign.as_bytes().get(1) {
            Some(b'%') if sign.starts_with('%') => ("%", 2),
            Some(b'n') if sign.starts_with('\\') => ("\n", 2),
            Some(b't') if sign.starts_with('\\') => ("\t", 2),
            Some(b'r') if sign.starts_with('\\') => ("\r", 2),
            _ => (&sign[..1], 1),
        };
        out.push_str(put);
        rest = &sign[length..];
    }
    out + rest
}
