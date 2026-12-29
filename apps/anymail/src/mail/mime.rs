// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! MIME parser for multipart email messages (RFC 2045, 2046).
//!
//! Handles:
//! - multipart/mixed, multipart/alternative, multipart/related
//! - Content-Transfer-Encoding: base64, quoted-printable, 7bit, 8bit
//! - Content-Type parameters (charset, boundary, name)
//! - Inline and attachment dispositions

#[path = "html_text.rs"]
pub(crate) mod html_text;

use super::message::{self, Attachment, FullMessage, MessageSummary};
use super::rfc2822::EmailAddress;
use super::{base64, quoted_printable, rfc2047, rfc2822};
use alloc::string::String;
use alloc::vec::Vec;

pub(crate) fn header_address(value: &str) -> EmailAddress {
    let mut addr = rfc2822::parse_address(value);
    addr.name = rfc2047::decode_header(&addr.name);
    addr
}

/// Split before decoding names. An encoded comma is text.
pub(crate) fn header_addresses(value: &str) -> Vec<EmailAddress> {
    let mut addresses = rfc2822::parse_address_list(value);
    for addr in &mut addresses {
        addr.name = rfc2047::decode_header(&addr.name);
    }
    addresses
}

/// Parsed Content-Type header.
struct ContentType {
    media_type: String, // e.g., "text/plain", "multipart/mixed"
    charset: String,    // e.g., "utf-8"
    boundary: String,   // for multipart
    name: String,       // attachment filename from Content-Type
}

impl ContentType {
    fn new() -> Self {
        Self {
            media_type: String::from("text/plain"),
            charset: String::from("utf-8"),
            boundary: String::new(),
            name: String::new(),
        }
    }

    fn is_multipart(&self) -> bool {
        starts_with_ci(&self.media_type, "multipart/")
    }

    fn is_text(&self) -> bool {
        starts_with_ci(&self.media_type, "text/")
    }

    fn is_html(&self) -> bool {
        eq_ci(&self.media_type, "text/html")
    }

    fn is_plain(&self) -> bool {
        eq_ci(&self.media_type, "text/plain")
    }
}

/// Parsed Content-Disposition header.
struct ContentDisposition {
    disposition: String, // "inline" or "attachment"
    filename: String,
}

impl ContentDisposition {
    fn new() -> Self {
        Self {
            disposition: String::new(),
            filename: String::new(),
        }
    }

    fn is_attachment(&self) -> bool {
        eq_ci(&self.disposition, "attachment")
    }
}

/// A single MIME part (recursive for multipart).
struct MimePart {
    content_type: ContentType,
    transfer_encoding: String,
    disposition: ContentDisposition,
    content_id: String,
    body: Vec<u8>,
    parts: Vec<MimePart>,
}

/// Parse a raw RFC 2822 message into a FullMessage.
pub fn parse_message(raw: &[u8]) -> FullMessage {
    parse_for_display(raw, raw)
}

/// Read the visible MIME parts while retaining the original bytes for source and export.
pub(crate) fn parse_for_display(original: &[u8], shown: &[u8]) -> FullMessage {
    let mut msg = FullMessage::new();
    msg.raw = Vec::from(original);

    // Split headers and body
    let (headers_bytes, body_bytes) = split_headers_body(shown);
    let headers_str = lossy_utf8(headers_bytes);

    // Parse headers
    let headers = unfold_headers(&headers_str);
    let mut content_type = ContentType::new();
    let mut transfer_encoding = String::from("7bit");
    let mut attachment = false;

    for (name, value) in &headers {
        let name_lower = to_lower(name);
        match name_lower.as_str() {
            "from" => {
                msg.summary.from = header_address(value);
            }
            "to" => {
                msg.summary.to = header_addresses(value);
            }
            "cc" => {
                msg.cc = header_addresses(value);
            }
            "bcc" => {
                msg.bcc = header_addresses(value);
            }
            "reply-to" => {
                msg.reply_to = header_addresses(value);
            }
            "subject" => {
                msg.summary.subject = rfc2047::decode_header(value);
            }
            "date" => {
                msg.summary.date = rfc2822::parse_date(value);
            }
            "message-id" => {
                msg.summary.message_id = String::from(value.trim());
            }
            "in-reply-to" => {
                msg.summary.in_reply_to = String::from(value.trim());
            }
            "list-unsubscribe" => msg.list_unsubscribe = String::from(value.trim()),
            "list-unsubscribe-post" => msg.list_unsubscribe_post = String::from(value.trim()),
            "auto-submitted" => msg.auto_submitted = String::from(value.trim()),
            "precedence" => msg.precedence = String::from(value.trim()),
            "list-id" => msg.list_id = String::from(value.trim()),
            "references" => {
                msg.summary.references = String::from(value.trim());
            }
            "content-type" => {
                content_type = parse_content_type(value);
            }
            "content-transfer-encoding" => {
                transfer_encoding = String::from(value.trim());
            }
            "content-disposition" => {
                attachment = parse_content_disposition(value).is_attachment();
            }
            _ => {}
        }
    }

    msg.summary.size = original.len() as u64;

    // A truncated message cannot disprove the attachment hint from its headers.
    msg.attachment_scan_complete = headers_bytes.len() < shown.len();
    // Parse body based on content type
    if content_type.is_multipart() {
        let (parts, complete) = split_multipart(body_bytes, &content_type.boundary);
        msg.attachment_scan_complete &= complete;
        for part_bytes in &parts {
            process_part(part_bytes, &mut msg);
        }
    } else if attachment {
        // A message can consist of a single attachment without a multipart wrapper.
        process_part(shown, &mut msg);
    } else {
        // Single-part message
        let decoded_body = decode_body(body_bytes, &transfer_encoding);
        let text = convert_to_utf8(&decoded_body, &content_type.charset);

        if eq_ci(&content_type.media_type, "text/calendar") {
            msg.calendar = text;
        } else if content_type.is_html() {
            msg.html_body = text;
        } else {
            msg.text_body = text;
        }
    }

    // Generate preview from text body
    if !msg.text_body.is_empty() {
        let preview: String = msg.text_body.chars().take(150).collect();
        msg.summary.preview = preview.replace('\n', " ").replace('\r', "");
    } else if !msg.html_body.is_empty() {
        // Strip HTML tags for preview
        msg.summary.preview = html_text::preview(&msg.html_body, 150);
    }

    // Set attachment flag
    if !msg.attachments.is_empty() {
        msg.summary.flags |= message::FLAG_HAS_ATTACHMENT;
    }

    msg
}

/// Parse just headers from raw data (faster for index building).
pub fn parse_headers_only(raw: &[u8]) -> MessageSummary {
    let mut summary = MessageSummary::new();
    let (headers_bytes, _) = split_headers_body(raw);
    let headers_str = lossy_utf8(headers_bytes);
    let headers = unfold_headers(&headers_str);

    let mut has_attachment = false;

    for (name, value) in &headers {
        let name_lower = to_lower(name);
        match name_lower.as_str() {
            "from" => {
                summary.from = header_address(value);
            }
            "to" => {
                summary.to = header_addresses(value);
            }
            "subject" => {
                summary.subject = rfc2047::decode_header(value);
            }
            "date" => {
                summary.date = rfc2822::parse_date(value);
            }
            "message-id" => {
                summary.message_id = String::from(value.trim());
            }
            "in-reply-to" => {
                summary.in_reply_to = String::from(value.trim());
            }
            "references" => {
                summary.references = String::from(value.trim());
            }
            "content-type" => {
                // Check for multipart/mixed (likely has attachments)
                if value.split(';').next().unwrap_or("").trim().eq_ignore_ascii_case("multipart/mixed") {
                    has_attachment = true;
                }
            }
            "content-disposition" => {
                has_attachment |= parse_content_disposition(value).is_attachment();
            }
            _ => {}
        }
    }

    summary.size = raw.len() as u64;
    if has_attachment {
        summary.flags |= message::FLAG_HAS_ATTACHMENT;
    }

    summary
}

/// Keep the serialized thread headers and the local folder metadata together.
pub(crate) fn draft_summary(raw: &[u8], uid: u32, date: String) -> MessageSummary {
    let mut summary = parse_headers_only(raw);
    summary.uid = uid;
    summary.date = date;
    summary.flags |= message::FLAG_DRAFT | message::FLAG_SEEN;
    summary
}

// --- Internal parsing helpers ---

fn split_headers_body(data: &[u8]) -> (&[u8], &[u8]) {
    // Find \r\n\r\n or \n\n
    for i in 0..data.len() {
        if i + 3 < data.len()
            && data[i] == b'\r'
            && data[i + 1] == b'\n'
            && data[i + 2] == b'\r'
            && data[i + 3] == b'\n'
        {
            return (&data[..i], &data[i + 4..]);
        }
        if i + 1 < data.len() && data[i] == b'\n' && data[i + 1] == b'\n' {
            return (&data[..i], &data[i + 2..]);
        }
    }
    (data, &[])
}

fn unfold_headers(headers: &str) -> Vec<(String, String)> {
    let mut result: Vec<(String, String)> = Vec::new();
    let mut current_name = String::new();
    let mut current_value = String::new();

    for line in headers.split('\n') {
        let line = line.trim_end_matches('\r');

        if line.is_empty() {
            break;
        }

        // Continuation line (starts with whitespace)
        if line.starts_with(' ') || line.starts_with('\t') {
            if !current_name.is_empty() {
                current_value.push(' ');
                current_value.push_str(line.trim());
            }
            continue;
        }

        // Save previous header
        if !current_name.is_empty() {
            result.push((current_name.clone(), current_value.clone()));
        }

        // Parse new header
        if let Some(colon) = line.find(':') {
            current_name = String::from(&line[..colon]);
            current_value = String::from(line[colon + 1..].trim());
        } else {
            current_name = String::new();
            current_value = String::new();
        }
    }

    // Save last header
    if !current_name.is_empty() {
        result.push((current_name, current_value));
    }

    result
}

fn parse_content_type(value: &str) -> ContentType {
    let mut ct = ContentType::new();

    // Split on ';' for parameters
    let mut parts = value.splitn(2, ';');
    if let Some(media) = parts.next() {
        ct.media_type = String::from(media.trim());
    }

    if let Some(params_str) = parts.next() {
        let params = parse_params(params_str);
        for (k, v) in &params {
            let k_lower = to_lower(k);
            match k_lower.as_str() {
                "charset" => ct.charset = String::from(v.as_str()),
                "boundary" => ct.boundary = String::from(v.as_str()),
                _ => {}
            }
        }
        ct.name = filename_param(&params, "name");
    }

    ct
}

fn parse_params(params_str: &str) -> Vec<(String, String)> {
    let mut result = Vec::new();

    // A quoted file name may contain a semicolon or an escaped quote.
    let mut quoted = false;
    let mut escaped = false;
    for param in params_str.split(|c| {
        if escaped {
            escaped = false;
        } else if quoted && c == '\\' {
            escaped = true;
        } else if c == '"' {
            quoted = !quoted;
        } else {
            return c == ';' && !quoted;
        }
        false
    }) {
        let param = param.trim();
        if let Some(eq) = param.find('=') {
            let key = param[..eq].trim();
            let mut val = param[eq + 1..].trim();
            // Strip quotes
            if val.starts_with('"') && val.ends_with('"') && val.len() >= 2 {
                val = &val[1..val.len() - 1];
            }
            result.push((String::from(key), String::from(val)));
        }
    }

    result
}

fn filename_param(params: &[(String, String)], key: &str) -> String {
    let mut plain = "";
    for (k, v) in params {
        if eq_ci(k, key) {
            plain = v.as_str();
        } else if k.strip_suffix('*').is_some_and(|base| eq_ci(base, key)) {
            // An extended name takes precedence regardless of parameter order.
            if let Some(name) = rfc2047::decode_param_value(v) {
                return name;
            }
        }
    }
    rfc2047::decode_header(plain)
}

fn split_multipart<'a>(body: &'a [u8], boundary: &str) -> (Vec<&'a [u8]>, bool) {
    let mut parts = Vec::new();
    if boundary.is_empty() {
        return (parts, false);
    }

    // MIME boundaries are lines in the wire bytes. Converting a part to
    // Unicode before slicing would change offsets for 8-bit and binary data.
    let delimiter = alloc::format!("--{}", boundary);
    let mut start = None;
    let mut opened = 0;
    let mut offset = 0;
    for line in body.split_inclusive(|&b| b == b'\n') {
        let line_start = offset;
        offset += line.len();
        let line = line.strip_suffix(b"\n").unwrap_or(line);
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let Some(tail) = line.strip_prefix(delimiter.as_bytes()) else {
            continue;
        };
        let closing = tail.strip_prefix(b"--");
        if !closing.unwrap_or(tail).iter().all(|&b| matches!(b, b' ' | b'\t')) {
            continue;
        }

        if let Some(first) = start {
            let part = &body[first..line_start];
            // Only the line break introducing the boundary belongs to it.
            let part = part.strip_suffix(b"\r\n").or_else(|| part.strip_suffix(b"\n")).unwrap_or(part);
            if !part.is_empty() {
                parts.push(part);
            }
        }
        if closing.is_some() {
            let complete = !parts.is_empty() && parts.len() == opened;
            return (parts, complete);
        }
        opened += 1;
        start = Some(offset);
    }

    (parts, false)
}

fn process_part(part_data: &[u8], msg: &mut FullMessage) {
    let (headers_bytes, body_bytes) = split_headers_body(part_data);
    msg.attachment_scan_complete &= headers_bytes.len() < part_data.len();
    let headers_str = lossy_utf8(headers_bytes);
    let headers = unfold_headers(&headers_str);

    let mut content_type = ContentType::new();
    let mut transfer_encoding = String::from("7bit");
    let mut disposition = ContentDisposition::new();
    let mut content_id = String::new();

    for (name, value) in &headers {
        let name_lower = to_lower(name);
        match name_lower.as_str() {
            "content-type" => {
                content_type = parse_content_type(value);
            }
            "content-transfer-encoding" => {
                transfer_encoding = String::from(value.trim());
            }
            "content-disposition" => {
                disposition = parse_content_disposition(value);
            }
            "content-id" => {
                let mut cid = String::from(value.trim());
                // Strip angle brackets
                if cid.starts_with('<') && cid.ends_with('>') {
                    cid = String::from(&cid[1..cid.len() - 1]);
                }
                content_id = cid;
            }
            _ => {}
        }
    }

    // Recurse into nested multipart
    if content_type.is_multipart() {
        let (sub_parts, complete) = split_multipart(body_bytes, &content_type.boundary);
        msg.attachment_scan_complete &= complete;
        for sub in &sub_parts {
            process_part(sub, msg);
        }
        return;
    }

    // Decode body
    let decoded = decode_body(body_bytes, &transfer_encoding);

    // Invitation: keep the text for the Accept / Decline banner. A part with
    // a file name stays an attachment (.ics) as well.
    if eq_ci(&content_type.media_type, "text/calendar") {
        if msg.calendar.is_empty() {
            msg.calendar = convert_to_utf8(&decoded, &content_type.charset);
        }
        if !disposition.is_attachment() && content_type.name.is_empty() {
            return;
        }
    }

    // Handle based on type/disposition
    if disposition.is_attachment() || !content_type.name.is_empty() {
        let filename = if !disposition.filename.is_empty() {
            disposition.filename.clone()
        } else if !content_type.name.is_empty() {
            content_type.name.clone()
        } else {
            String::from("attachment")
        };

        msg.attachments.push(Attachment {
            filename,
            content_type: content_type.media_type.clone(),
            data: decoded.clone(),
            size: decoded.len() as u64,
            inline_resource: !content_id.is_empty() && !disposition.is_attachment(),
            content_id,
        });
    } else if content_type.is_html() {
        if msg.html_body.is_empty() {
            msg.html_body = convert_to_utf8(&decoded, &content_type.charset);
        }
    } else if content_type.is_plain() {
        if msg.text_body.is_empty() {
            msg.text_body = convert_to_utf8(&decoded, &content_type.charset);
        }
    } else if content_type.is_text() {
        // Other text/* types - treat as plain text
        if msg.text_body.is_empty() {
            msg.text_body = convert_to_utf8(&decoded, &content_type.charset);
        }
    } else {
        // Binary/other content type → attachment
        let filename = if !disposition.filename.is_empty() {
            disposition.filename.clone()
        } else {
            let ext = guess_extension(&content_type.media_type);
            alloc::format!("attachment{}", ext)
        };
        msg.attachments.push(Attachment {
            filename,
            content_type: content_type.media_type.clone(),
            data: decoded.clone(),
            size: decoded.len() as u64,
            inline_resource: !content_id.is_empty() && !disposition.is_attachment(),
            content_id,
        });
    }
}

fn parse_content_disposition(value: &str) -> ContentDisposition {
    let mut disp = ContentDisposition::new();
    let mut parts = value.splitn(2, ';');
    if let Some(d) = parts.next() {
        disp.disposition = String::from(d.trim());
    }
    if let Some(params_str) = parts.next() {
        disp.filename = filename_param(&parse_params(params_str), "filename");
    }
    disp
}

fn decode_body(body: &[u8], encoding: &str) -> Vec<u8> {
    let enc = to_lower(encoding);
    match enc.as_str() {
        "base64" => base64::decode(body),
        "quoted-printable" => quoted_printable::decode(body),
        "7bit" | "8bit" | "binary" | "" => Vec::from(body),
        _ => Vec::from(body),
    }
}

fn convert_to_utf8(data: &[u8], charset: &str) -> String {
    let cs = to_upper(charset);
    match cs.as_str() {
        "UTF-8" | "UTF8" | "" => core::str::from_utf8(data).unwrap_or("").into(),
        "ISO-8859-1" | "LATIN1" | "LATIN-1" | "ISO_8859-1" | "ISO-8859-15" => {
            let mut s = String::with_capacity(data.len() * 2);
            for &b in data {
                s.push(b as char);
            }
            s
        }
        "WINDOWS-1252" | "CP1252" => {
            // Simplified: treat like latin1 for most chars
            let mut s = String::with_capacity(data.len() * 2);
            for &b in data {
                s.push(b as char);
            }
            s
        }
        "US-ASCII" | "ASCII" => {
            let mut s = String::new();
            for &b in data {
                s.push(if b < 0x80 { b as char } else { '?' });
            }
            s
        }
        _ => {
            // Try UTF-8, fallback to latin1
            match core::str::from_utf8(data) {
                Ok(s) => String::from(s),
                Err(_) => {
                    let mut s = String::with_capacity(data.len() * 2);
                    for &b in data {
                        s.push(b as char);
                    }
                    s
                }
            }
        }
    }
}

fn guess_extension(media_type: &str) -> &'static str {
    let mt = to_lower(media_type);
    if mt.contains("jpeg") || mt.contains("jpg") {
        return ".jpg";
    }
    if mt.contains("png") {
        return ".png";
    }
    if mt.contains("gif") {
        return ".gif";
    }
    if mt.contains("pdf") {
        return ".pdf";
    }
    if mt.contains("zip") {
        return ".zip";
    }
    if mt.contains("html") {
        return ".html";
    }
    if mt.contains("xml") {
        return ".xml";
    }
    if mt.contains("octet-stream") {
        return ".bin";
    }
    ""
}

fn lossy_utf8(data: &[u8]) -> String {
    match core::str::from_utf8(data) {
        Ok(s) => String::from(s),
        Err(_) => {
            // Fallback: Latin-1 (ISO-8859-1) conversion
            // This properly maps bytes 0x00-0xFF to Unicode code points
            let mut s = String::with_capacity(data.len());
            for &b in data {
                s.push(b as char); // In Rust, byte b casts to Unicode code point U+00xx
            }
            s
        }
    }
}

// Case-insensitive string helpers
fn to_lower(s: &str) -> String {
    let mut r = String::with_capacity(s.len());
    for c in s.chars() {
        if c >= 'A' && c <= 'Z' {
            r.push((c as u8 + 32) as char);
        } else {
            r.push(c);
        }
    }
    r
}

fn to_upper(s: &str) -> String {
    let mut r = String::with_capacity(s.len());
    for c in s.chars() {
        if c >= 'a' && c <= 'z' {
            r.push((c as u8 - 32) as char);
        } else {
            r.push(c);
        }
    }
    r
}

fn starts_with_ci(s: &str, prefix: &str) -> bool {
    if s.len() < prefix.len() {
        return false;
    }
    let a = to_lower(&s[..prefix.len()]);
    let b = to_lower(prefix);
    a == b
}

fn eq_ci(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    to_lower(a) == to_lower(b)
}

/// Match decoded, readable body text. Transport headers, MIME boundaries,
/// inline image payloads and attachment names are not message text.
pub(crate) fn body_matches(raw: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return false;
    }
    let matched = |text: &str| text.as_bytes().windows(needle.len())
        .any(|part| part.eq_ignore_ascii_case(needle));
    let full = parse_message(raw);
    matched(&full.text_body)
        || (!full.html_body.is_empty() && matched(&html_text::html_to_text(&full.html_body)))
}

#[cfg(test)]
mod body_search_tests {
    use super::body_matches;

    #[test]
    fn only_visible_body_text_matches() {
        let raw = b"Message-ID: <summer@example.invalid>\r\nContent-Type: text/html; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n<p title='summer'>Fest=69val</p>";
        assert!(body_matches(raw, b"festival"));
        assert!(!body_matches(raw, b"summer"));
        assert!(!body_matches(raw, b""));
    }
}
