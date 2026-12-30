//! Which responses are files to keep, what they are called and how their
//! bytes are framed. No I/O here.
extern crate alloc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

fn field<'a>(headers: &'a str, name: &str) -> Option<&'a str> {
    headers.lines().filter_map(|l| l.split_once(':')).find(|(n, _)| n.trim().eq_ignore_ascii_case(name)).map(|(_, v)| v.trim())
}

/// The media type without parameters, in lower case. Empty if unknown.
pub(crate) fn media_type(headers: &str) -> String {
    let mime = field(headers, "content-type").and_then(|v| v.split(';').next()).unwrap_or("").trim().to_ascii_lowercase();
    match mime.as_str() {
        "unknown/unknown" | "application/unknown" | "*/*" => String::new(),
        _ if !mime.contains('/') => String::new(),
        _ => mime,
    }
}

/// Bytes that do not occur in text (WHATWG MIME Sniffing, 3).
pub(crate) fn binary(data: &[u8]) -> bool {
    if data.starts_with(&[0xFE, 0xFF]) || data.starts_with(&[0xFF, 0xFE]) || data.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return false;
    }
    data.iter().take(1445).any(|b| matches!(b, 0..=8 | 0x0B | 0x0E..=0x1A | 0x1C..=0x1F))
}

pub(crate) fn picture(mime: &str) -> bool {
    matches!(mime, "image/png" | "image/jpeg" | "image/jpg" | "image/gif" | "image/webp" | "image/bmp"
        | "image/x-ms-bmp" | "image/svg+xml" | "image/x-icon" | "image/vnd.microsoft.icon")
}

/// Text that is no markup. Shown as it is, letter by letter.
pub(crate) fn plain(mime: &str) -> bool {
    match mime {
        "text/html" | "text/xml" => false,
        "application/json" | "application/javascript" | "application/x-javascript" | "application/ecmascript" => true,
        _ => mime.starts_with("text/") || mime.ends_with("+json"),
    }
}

fn shown(mime: &str) -> bool {
    match mime {
        // Apple installer packages can contain binary XAR data despite the +xml suffix.
        "application/vnd.apple.installer+xml" => false,
        "text/csv" | "text/calendar" | "text/vcard" | "text/x-vcard" | "text/rtf" => false,
        "text/html" | "text/xml" | "application/xhtml+xml" | "application/xml" | "video/mp4" | "video/webm" => true,
        _ => plain(mime) || picture(mime) || mime.ends_with("+xml"),
    }
}

/// Keep the HTTP status visible while rendering the server's error document.
/// Text follows the same escaped presentation as successful responses.
pub(crate) fn error_document(status: u16, mime: &str, body: &[u8]) -> bool {
    (400..600).contains(&status)
        && !body.is_empty()
        && (mime == "text/html" || (plain(mime) && shown(mime) && !binary(body)))
}

#[derive(Debug, PartialEq)]
pub(crate) enum Verdict {
    Show,
    Save,
    /// The first bytes of the body decide.
    Look,
}

pub(crate) fn verdict(status: u16, headers: &str) -> Verdict {
    if !(200..300).contains(&status) || matches!(status, 204 | 205) {
        return Verdict::Show;
    }
    let disposition = field(headers, "content-disposition").and_then(|v| v.split(';').next()).unwrap_or("").trim();
    // Unknown words count as attachment (RFC 6266, 4.2).
    if !disposition.is_empty() && !disposition.eq_ignore_ascii_case("inline") && !disposition.contains('=') {
        return Verdict::Save;
    }
    match media_type(headers).as_str() {
        "" | "text/plain" if field(headers, "content-encoding").is_none() => Verdict::Look,
        "" => Verdict::Show,
        mime if shown(mime) => Verdict::Show,
        _ => Verdict::Save,
    }
}

/// Whether a file in a frame is one to keep. Documents and recordings are
/// meant to be shown there; saving them would surprise everyone who reads the
/// page around them.
pub(crate) fn kept_from_frame(headers: &str) -> bool {
    let mime = media_type(headers);
    field(headers, "content-disposition").is_some_and(|v| {
        let kind = v.split(';').next().unwrap_or("").trim();
        !kind.is_empty() && !kind.eq_ignore_ascii_case("inline") && !kind.contains('=')
    }) || !(mime == "application/pdf" || mime.starts_with("audio/") || mime.starts_with("video/"))
}

pub(crate) fn percent_decoded(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let digit = |i: usize| bytes.get(i).and_then(|b| (*b as char).to_digit(16));
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if let (b'%', Some(a), Some(b)) = (bytes[i], digit(i + 1), digit(i + 2)) {
            out.push((a * 16 + b) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    out
}

/// Parameters of a header value. Quoted strings may contain semicolons.
fn parameters(value: &str) -> Vec<(String, String)> {
    let mut parts = Vec::new();
    let (mut part, mut quoted, mut escaped) = (String::new(), false, false);
    for c in value.chars() {
        match c {
            _ if escaped => { part.push(c); escaped = false }
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            ';' if !quoted => parts.push(core::mem::take(&mut part)),
            _ => part.push(c),
        }
    }
    parts.push(part);
    parts.iter().filter_map(|p| p.split_once('='))
        .map(|(n, v)| (n.trim().to_ascii_lowercase(), v.trim().to_string())).collect()
}

/// The name a server gives the file (RFC 6266). `filename*` wins.
fn named(headers: &str) -> Option<String> {
    let all = parameters(field(headers, "content-disposition")?);
    let get = |name: &str| all.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str());
    let extended = get("filename*").and_then(|v| {
        let mut parts = v.splitn(3, '\'');
        let (charset, _, text) = (parts.next()?, parts.next()?, parts.next()?);
        let bytes = percent_decoded(text);
        if charset.eq_ignore_ascii_case("utf-8") {
            String::from_utf8(bytes).ok()
        } else {
            Some(bytes.iter().map(|b| *b as char).collect())
        }
    });
    let simple = || get("filename").map(|v| {
        // Many servers encode this one too, although they should not.
        String::from_utf8(percent_decoded(v)).unwrap_or_else(|_| v.into())
    });
    let usable = |n: &String| !clean(n).is_empty();
    extended.filter(usable).or_else(|| simple().filter(usable))
}

/// A file name can never lead into another folder or hide the file.
pub(crate) fn clean(name: &str) -> String {
    let name = name.rsplit(['/', '\\']).next().unwrap_or("");
    let name: String = name.chars().filter(|c| !c.is_control()
        && !matches!(*c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'))
        .map(|c| if matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c }).collect();
    let name = name.trim_matches(|c: char| c == '.' || c.is_whitespace());
    const MAX: usize = 120;
    if name.len() <= MAX {
        return name.into();
    }
    let ending = name.rfind('.').map(|i| &name[i..]).filter(|e| e.len() <= 12).unwrap_or("");
    let mut cut = MAX - ending.len();
    while !name.is_char_boundary(cut) {
        cut -= 1;
    }
    alloc::format!("{}{}", &name[..cut], ending)
}

/// What `/System/bin/open` gets for a finished file. The type comes from the
/// server and must not turn into a path or another option.
pub(crate) fn open_arguments(kind: &str, path: &str) -> String {
    let word = |s: &str| !s.is_empty() && !s.starts_with('-') && s.len() < 100
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'+' | b'-' | b'_'));
    match kind.split_once('/') {
        Some((a, b)) if word(a) && word(b) => alloc::format!("open --choose --type {kind} {path}"),
        _ => alloc::format!("open --choose {path}"),
    }
}

/// `name`, or with a number if something with this name is there already.
pub(crate) fn free_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(name) {
        return name.into();
    }
    let dot = name.rfind('.').filter(|&at| at > 0).unwrap_or(name.len());
    let (stem, ending) = name.split_at(dot);
    // The number belongs in front of both endings of `a.tar.gz`.
    let (stem, ending) = match stem.strip_suffix(".tar").filter(|s| !s.is_empty()) {
        Some(short) => (short, &name[short.len()..]),
        None => (stem, ending),
    };
    (2..1000).map(|n| alloc::format!("{stem} ({n}){ending}")).find(|name| !taken(name)).unwrap_or_else(|| name.into())
}

fn ending(mime: &str) -> &'static str {
    match mime {
        "application/pdf" => ".pdf",
        "application/zip" | "application/x-zip-compressed" => ".zip",
        "application/gzip" | "application/x-gzip" => ".gz",
        "application/x-tar" => ".tar",
        "application/x-7z-compressed" => ".7z",
        "text/html" => ".html",
        "text/plain" => ".txt",
        "text/csv" => ".csv",
        "text/calendar" => ".ics",
        "application/json" => ".json",
        "image/png" => ".png",
        "image/jpeg" => ".jpg",
        "image/gif" => ".gif",
        "image/webp" => ".webp",
        "image/svg+xml" => ".svg",
        "audio/mpeg" => ".mp3",
        "audio/ogg" => ".ogg",
        "audio/wav" | "audio/x-wav" => ".wav",
        "video/mp4" => ".mp4",
        "video/webm" => ".webm",
        _ => "",
    }
}

/// `path` is the part of the address behind the host. `wish` is what the
/// page suggested, for example in the `download` attribute of a link.
pub(crate) fn file_name(headers: &str, path: &str, wish: &str) -> String {
    let path = path.split(['?', '#']).next().unwrap_or("");
    let last = String::from_utf8_lossy(&percent_decoded(path.rsplit('/').next().unwrap_or(""))).into_owned();
    let name = named(headers).or_else(|| Some(wish.to_string()).filter(|w| !clean(w).is_empty())).unwrap_or(last);
    let mut name = clean(&name);
    if name.is_empty() {
        name.push_str("download");
    }
    if !name.contains('.') {
        name.push_str(ending(&media_type(headers)));
    }
    name
}

/// Whether the content coding belongs to the transfer. Servers also label
/// `.tar.gz` files that way, and those have to stay as they are.
pub(crate) fn coded(headers: &str) -> bool {
    let coding = field(headers, "content-encoding").unwrap_or("").to_ascii_lowercase();
    matches!(coding.as_str(), "gzip" | "deflate")
        && !matches!(media_type(headers).as_str(), "application/gzip" | "application/x-gzip" | "application/x-tgz"
            | "application/x-compressed-tar" | "application/x-gtar-compressed")
}

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Size { any: bool, extension: bool },
    Data,
    /// The line break behind a chunk.
    Break,
    Trailer { any: bool },
    Done,
}

/// Takes the body of a response apart while it arrives.
pub(crate) struct Body {
    chunked: bool,
    /// Bytes of the whole file, if the server says so.
    pub(crate) total: Option<u64>,
    left: u64,
    step: Step,
}

impl Body {
    /// `None` for framing that contradicts itself.
    pub(crate) fn new(headers: &str) -> Option<Self> {
        let (mut chunked, mut total) = (false, None);
        for (name, value) in headers.lines().filter_map(|l| l.split_once(':')) {
            if name.eq_ignore_ascii_case("transfer-encoding") {
                if chunked || !value.trim().eq_ignore_ascii_case("chunked") {
                    return None;
                }
                chunked = true;
            } else if name.eq_ignore_ascii_case("content-length") {
                for n in value.split(',').map(str::trim) {
                    if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
                        return None;
                    }
                    let n = n.parse::<u64>().ok()?;
                    if total.is_some_and(|t| t != n) {
                        return None;
                    }
                    total = Some(n);
                }
            }
        }
        if chunked {
            total = None;
        }
        let step = match total {
            _ if chunked => Step::Size { any: false, extension: false },
            Some(0) => Step::Done,
            _ => Step::Data,
        };
        Some(Self { chunked, total, left: if chunked { 0 } else { total.unwrap_or(u64::MAX) }, step })
    }

    pub(crate) fn done(&self) -> bool {
        self.step == Step::Done
    }

    /// The connection ended. Is the file complete?
    pub(crate) fn complete(&self) -> bool {
        self.done() || (!self.chunked && self.total.is_none())
    }

    /// Hands the content in `input` to `out`. `None` for broken framing or if
    /// `out` refuses.
    pub(crate) fn feed(&mut self, mut input: &[u8], out: &mut dyn FnMut(&[u8]) -> bool) -> Option<()> {
        while !input.is_empty() {
            if self.step == Step::Data {
                let n = self.left.min(input.len() as u64) as usize;
                if !out(&input[..n]) {
                    return None;
                }
                input = &input[n..];
                self.left -= n as u64;
                if self.left == 0 {
                    self.step = if self.chunked { Step::Break } else { Step::Done };
                }
                continue;
            }
            let b = input[0];
            input = &input[1..];
            self.step = match self.step {
                Step::Size { any: true, .. } if b == b'\n' => match self.left {
                    0 => Step::Trailer { any: false },
                    _ => Step::Data,
                },
                Step::Size { any: true, .. } if matches!(b, b';' | b' ' | b'\t' | b'\r') => Step::Size { any: true, extension: true },
                Step::Size { any: true, extension: true } => self.step,
                Step::Size { extension: false, .. } => {
                    let digit = (b as char).to_digit(16)? as u64;
                    self.left = self.left.checked_mul(16)?.checked_add(digit)?;
                    Step::Size { any: true, extension: false }
                }
                Step::Break if b == b'\r' => Step::Break,
                Step::Break if b == b'\n' => Step::Size { any: false, extension: false },
                Step::Trailer { any: false } if b == b'\n' => Step::Done,
                Step::Trailer { .. } => Step::Trailer { any: !matches!(b, b'\n' | b'\r') },
                Step::Done => return Some(()), // nothing of ours
                _ => return None,
            };
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_documents_accept_html_and_displayable_text() {
        let mime = media_type("Content-Type: Text/Plain; charset=utf-8");
        assert!(error_document(503, &mime, b"<b>Try again</b>"));
        assert!(error_document(404, "application/problem+json", b"{}"));
        assert!(error_document(429, "text/html", b"<p>Later</p>"));
        for kind in ["", "application/octet-stream", "text/csv", "text/xml", "image/png"] {
            assert!(!error_document(500, kind, b"message"));
        }
        assert!(!error_document(503, &mime, b"bad\0data"));
        assert!(!error_document(503, &mime, b""));
        assert!(!error_document(302, &mime, b"redirect"));
        assert!(!error_document(600, &mime, b"unknown"));
    }

    #[test]
    fn installer_packages_are_downloads_despite_the_xml_suffix() {
        let headers = "Content-Type: Application/Vnd.Apple.Installer+XML; charset=binary";
        assert_eq!(verdict(200, headers), Verdict::Save);
        assert_eq!(verdict(404, headers), Verdict::Show);
        assert_eq!(file_name(headers, "/base/R-4.6.2-arm64.pkg", ""), "R-4.6.2-arm64.pkg");
        for kind in ["application/xml", "application/rss+xml", "application/atom+xml", "image/svg+xml"] {
            assert_eq!(verdict(200, &format!("Content-Type: {kind}")), Verdict::Show);
        }
    }

    #[test]
    fn files_are_saved_and_pages_are_shown() {
        for (headers, expected) in [
            ("Content-Type: text/html; charset=utf-8", Verdict::Show),
            ("Content-Type: application/octet-stream", Verdict::Save),
            ("Content-Type: application/zip", Verdict::Save),
            ("Content-Type: application/pdf", Verdict::Save),
            ("Content-Type: audio/mpeg", Verdict::Save),
            ("Content-Type: image/png", Verdict::Show),
            ("Content-Type: image/tiff", Verdict::Save),
            ("Content-Type: video/mp4", Verdict::Show),
            ("Content-Type: video/x-matroska", Verdict::Save),
            ("Content-Type: application/ld+json", Verdict::Show),
            ("Content-Type: application/rss+xml", Verdict::Show),
            ("Content-Type: text/css", Verdict::Show),
            ("Content-Type: text/csv", Verdict::Save),
            ("Content-Type: text/plain", Verdict::Look),
            ("Server: x", Verdict::Look),
            ("Content-Encoding: gzip", Verdict::Show),
            ("Content-Type: text/html\r\nContent-Disposition: Attachment; filename=a.html", Verdict::Save),
            ("Content-Type: text/html\r\nContent-Disposition: inline; filename=a.html", Verdict::Show),
            ("Content-Type: text/html\r\nContent-Disposition: filename=a.html", Verdict::Show),
        ] {
            assert_eq!(verdict(200, headers), expected, "{headers}");
        }
        assert_eq!(verdict(404, "Content-Type: application/zip"), Verdict::Show);
        assert!(binary(b"\x7fELF\x02\x01\x01\0"));
        assert!(binary(b"PK\x03\x04"));
        assert!(!binary("Grüße\r\n\x1b[1m\t".as_bytes()));
        assert!(!binary(&[0xFF, 0xFE, b'a', 0]));
    }

    #[test]
    fn frames_keep_programs_but_not_documents() {
        for (headers, expected) in [
            ("Content-Type: application/octet-stream", true),
            ("Content-Type: application/pdf", false),
            ("Content-Type: application/pdf\r\nContent-Disposition: inline; filename=a.pdf", false),
            ("Content-Type: application/pdf\r\nContent-Disposition: attachment; filename=a.pdf", true),
            ("Content-Type: audio/mpeg", false),
        ] {
            assert_eq!(kept_from_frame(headers), expected, "{headers}");
        }
    }

    #[test]
    fn names_come_from_the_server_the_page_or_the_address() {
        let cd = |v: &str| alloc::format!("HTTP/1.1 200 OK\r\nContent-Disposition: attachment; {v}\r\n");
        assert_eq!(file_name(&cd("filename=\"a; b \\\"c\\\".zip\""), "/x", ""), "a; b _c_.zip");
        assert_eq!(file_name(&cd("filename=x.zip; filename*=UTF-8''Gr%C3%B6%C3%9Fe.zip"), "/x", "y"), "Größe.zip");
        assert_eq!(file_name(&cd("filename*=iso-8859-1'de'%FCber.txt"), "/x", ""), "über.txt");
        assert_eq!(file_name(&cd("filename=\"../../System/bin/ls\""), "/x", ""), "ls");
        assert_eq!(file_name(&cd("filename=\"C:\\\\temp\\\\.profile\""), "/x", ""), "profile");
        assert_eq!(file_name("", "/a/b%20c.iso?x=/y.zip", ""), "b c.iso");
        assert_eq!(file_name("", "/a/b.iso", "wish.iso"), "wish.iso");
        assert_eq!(file_name("Content-Type: application/pdf", "/show/", ""), "download.pdf");
        assert_eq!(file_name("Content-Type: application/pdf", "/%2e%2e%2f", ""), "download.pdf");
        assert_eq!(clean("invoice\u{202E}fdp.exe"), "invoicefdp.exe");
        let long = clean(&alloc::format!("{}.tar", "ä".repeat(200)));
        assert!(long.len() <= 120 && long.ends_with("ä.tar"));
    }

    #[test]
    fn unusable_extended_name_keeps_the_plain_filename() {
        for empty in ["", "%20", "%2E%2E", "%2F", "%00", "%FF"] {
            let headers = alloc::format!("Content-Disposition: attachment; filename=\"Setup File.msi\"; filename*=UTF-8''{empty}\r\n");
            assert_eq!(file_name(&headers, "/download", ""), "Setup File.msi", "{empty}");
        }
        let headers = "Content-Disposition: attachment; filename=..; filename*=UTF-8''";
        assert_eq!(file_name(headers, "/download", "link.zip"), "link.zip");
        assert_eq!(file_name("Content-Type: application/x-msi", "/download", ""), "download");
    }

    #[test]
    fn a_server_names_a_type_and_nothing_else() {
        let path = "/Users/a/Downloads/Über uns";
        assert_eq!(open_arguments("image/svg+xml", path), "open --choose --type image/svg+xml /Users/a/Downloads/Über uns");
        for bad in ["", "text", "/", "text/", "text/x /System/bin/sh", "a/b/c", "--x/y", "text/x\n", "text/\"x\""] {
            assert_eq!(open_arguments(bad, path), "open --choose /Users/a/Downloads/Über uns", "{bad}");
        }
    }

    #[test]
    fn a_second_file_with_the_same_name_gets_a_number() {
        let there = ["Über uns.pdf", "Über uns (2).pdf", "a.tar.gz", "Lies mich", ".tar.gz"];
        let free = |name: &str| free_name(name, |n| there.contains(&n));
        assert_eq!(free("neu.pdf"), "neu.pdf");
        assert_eq!(free("Über uns.pdf"), "Über uns (3).pdf");
        assert_eq!(free("a.tar.gz"), "a (2).tar.gz");
        assert_eq!(free("Lies mich"), "Lies mich (2)");
        assert_eq!(free(".tar.gz"), ".tar (2).gz");
        assert_eq!(free_name("x.zip", |_| true), "x.zip");
    }

    fn take(headers: &str, data: &[u8], step: usize) -> Option<(Vec<u8>, bool, bool)> {
        let mut body = Body::new(headers)?;
        let mut out = Vec::new();
        for part in data.chunks(step) {
            body.feed(part, &mut |b| { out.extend_from_slice(b); true })?;
        }
        Some((out, body.done(), body.complete()))
    }

    #[test]
    fn bodies_are_unframed_however_they_are_cut() {
        let chunks = b"4\r\nWiki\r\n6;x=y\r\npedia \r\nE \r\nin \r\n\r\nchunks.\r\n0\r\nTrailer: 1\r\n\r\n";
        for step in 1..chunks.len() + 1 {
            let (out, done, _) = take("Transfer-Encoding: chunked", chunks, step).unwrap();
            assert_eq!(out, b"Wikipedia in \r\n\r\nchunks.", "{step}");
            assert!(done);
            assert_eq!(take("Content-Length: 5", b"helloxx", step).unwrap(), (b"hello".to_vec(), true, true));
        }
        assert_eq!(take("Content-Length: 5", b"hel", 2).unwrap(), (b"hel".to_vec(), false, false));
        assert_eq!(take("Server: x", b"hel", 2).unwrap(), (b"hel".to_vec(), false, true));
        assert_eq!(take("Transfer-Encoding: chunked", b"3\r\nabc\r\n", 3).unwrap(), (b"abc".to_vec(), false, false));
        assert!(Body::new("Content-Length: 0").unwrap().done());
        assert_eq!(Body::new("Content-Length: 5000000000").unwrap().total, Some(5_000_000_000));
        for bad in ["Content-Length: 5\r\nContent-Length: 6", "Content-Length: -1", "Transfer-Encoding: gzip, chunked"] {
            assert!(Body::new(bad).is_none(), "{bad}");
        }
        for bad in ["x\r\n", "\r\n", "3\r\nabcd\r\n", "11111111111111111\r\n"] {
            assert!(take("Transfer-Encoding: chunked", bad.as_bytes(), 4).is_none(), "{bad}");
        }
    }

    #[test]
    fn archives_keep_their_compression() {
        assert!(coded("Content-Encoding: gzip\r\nContent-Type: application/pdf"));
        assert!(!coded("Content-Encoding: gzip\r\nContent-Type: application/x-gzip"));
        assert!(!coded("Content-Type: application/pdf"));
    }
}
