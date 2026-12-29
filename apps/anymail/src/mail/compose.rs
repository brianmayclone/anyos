// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! MIME message composition for sending email.

use super::message::{Attachment, ComposeMode, FullMessage};
use super::rfc2822::EmailAddress;
use super::{base64, rfc2822};
use alloc::string::String;
use alloc::vec::Vec;

/// A compose window may replace only the version it opened or last saved.
/// Keep a digest rather than a second copy of the message and attachments.
pub struct DraftId {
    account: String,
    uid: u32,
    message_id: String,
    digest: [u8; 32],
}

impl DraftId {
    pub fn new(account: &str, uid: u32, raw: &[u8]) -> Self {
        Self {
            account: String::from(account),
            uid,
            message_id: super::mime::parse_headers_only(raw).message_id,
            digest: libtls::crypto::sha256::sha256(raw),
        }
    }

    pub fn uid_for(&self, account: &str) -> Option<u32> {
        (self.account == account).then_some(self.uid)
    }

    pub fn position(
        &self, account: &str, rows: &[super::message::MessageSummary], stored: Option<&[u8]>,
    ) -> Option<usize> {
        let uid = self.uid_for(account)?;
        let mut matches = rows.iter().enumerate().filter(|(_, row)| row.uid == uid);
        let (pos, row) = matches.next()?;
        let bytes = stored?;
        if matches.next().is_some() || row.message_id != self.message_id || bytes.is_empty()
            || libtls::crypto::sha256::sha256(bytes) != self.digest
        {
            return None;
        }
        Some(pos)
    }
}

/// Only a resumed draft keeps its reply chain and configured sender alias.
/// Edit as New starts a separate message with the account's default sender.
pub fn draft_headers(
    mode: ComposeMode,
    full: &FullMessage,
    account: &str,
    senders: &[(String, String, String)],
) -> (Option<usize>, String, String) {
    if mode != ComposeMode::Draft {
        return (None, String::new(), String::new());
    }
    let summary = &full.summary;
    let sender = senders.iter().position(|(id, _, address)| {
        id == account && address.eq_ignore_ascii_case(&summary.from.address)
    });
    (sender, summary.in_reply_to.clone(), summary.references.clone())
}

/// Optional headers of a composed message.
#[derive(Default)]
pub struct Extras<'a> {
    /// Written as `Bcc:` header. Only for drafts; sent mail must not carry it.
    pub bcc: &'a [EmailAddress],
    /// Written as `Reply-To:` header.
    pub reply_to: &'a [EmailAddress],
    /// 1 = high, 3 = normal (default), 5 = low.
    pub priority: u8,
    /// Ask for a return receipt (`Disposition-Notification-To`).
    pub return_receipt: bool,
    /// Inline images referenced by `cid:` in the HTML body (`content_id` set).
    pub inline: &'a [Attachment],
}

/// Build an RFC 2822 MIME message ready for SMTP DATA.
pub fn build_message(
    from: &EmailAddress,
    to: &[EmailAddress],
    cc: &[EmailAddress],
    subject: &str,
    text_body: &str,
    html_body: &str,
    attachments: &[Attachment],
    in_reply_to: &str,
    references: &str,
) -> Vec<u8> {
    build_message_ex(
        from,
        to,
        cc,
        subject,
        text_body,
        html_body,
        attachments,
        in_reply_to,
        references,
        &Extras::default(),
    )
}

/// Like [`build_message`] with optional extra headers.
pub fn build_message_ex(
    from: &EmailAddress,
    to: &[EmailAddress],
    cc: &[EmailAddress],
    subject: &str,
    text_body: &str,
    html_body: &str,
    attachments: &[Attachment],
    in_reply_to: &str,
    references: &str,
    extra: &Extras,
) -> Vec<u8> {
    let mut msg = String::new();

    // Generate a simple message ID
    let msg_id = generate_message_id(&from.address);

    // Headers
    msg.push_str("From: ");
    msg.push_str(&header_address(from));
    msg.push_str("\r\n");

    msg.push_str("To: ");
    msg.push_str(&format_address_list(to));
    msg.push_str("\r\n");

    if !cc.is_empty() {
        msg.push_str("Cc: ");
        msg.push_str(&format_address_list(cc));
        msg.push_str("\r\n");
    }

    if !extra.bcc.is_empty() {
        msg.push_str("Bcc: ");
        msg.push_str(&format_address_list(extra.bcc));
        msg.push_str("\r\n");
    }

    if !extra.reply_to.is_empty() {
        msg.push_str("Reply-To: ");
        msg.push_str(&format_address_list(extra.reply_to));
        msg.push_str("\r\n");
    }

    msg.push_str("Subject: ");
    msg.push_str(&super::rfc2047::encode_header(subject));
    msg.push_str("\r\n");

    if extra.priority == 1 {
        msg.push_str("X-Priority: 1 (Highest)\r\nImportance: high\r\n");
    } else if extra.priority == 5 {
        msg.push_str("X-Priority: 5 (Lowest)\r\nImportance: low\r\n");
    }
    if extra.return_receipt {
        msg.push_str("Disposition-Notification-To: ");
        msg.push_str(&header_address(from));
        msg.push_str("\r\n");
    }

    msg.push_str("Date: ");
    msg.push_str(&rfc2822_date());
    msg.push_str("\r\n");

    msg.push_str("Message-ID: <");
    msg.push_str(&msg_id);
    msg.push_str(">\r\n");

    if !in_reply_to.is_empty() {
        msg.push_str("In-Reply-To: ");
        msg.push_str(in_reply_to);
        msg.push_str("\r\n");
    }

    if !references.is_empty() {
        msg.push_str("References: ");
        msg.push_str(references);
        msg.push_str("\r\n");
    }

    msg.push_str("MIME-Version: 1.0\r\n");
    msg.push_str("User-Agent: anyMail/1.0\r\n");

    let has_attachments = !attachments.is_empty();

    if has_attachments {
        // multipart/mixed (attachments + body)
        let boundary_mixed = alloc::format!("anymail-mixed-{}", msg_id_counter());
        msg.push_str("Content-Type: multipart/mixed;\r\n boundary=\"");
        msg.push_str(&boundary_mixed);
        msg.push_str("\"\r\n\r\n");
        msg.push_str("This is a multi-part message in MIME format.\r\n\r\n");

        // Body part
        msg.push_str("--");
        msg.push_str(&boundary_mixed);
        msg.push_str("\r\n");

        write_body(&mut msg, text_body, html_body, extra.inline);

        // Attachment parts
        for att in attachments {
            msg.push_str("--");
            msg.push_str(&boundary_mixed);
            msg.push_str("\r\n");
            write_attachment_part(&mut msg, att, false);
        }

        msg.push_str("--");
        msg.push_str(&boundary_mixed);
        msg.push_str("--\r\n");
    } else {
        write_body(&mut msg, text_body, html_body, extra.inline);
    }

    msg.into_bytes()
}

fn prefixed_subject(subject: &str, prefix: &str) -> String {
    if subject.get(..prefix.len()).is_some_and(|s| s.eq_ignore_ascii_case(prefix)) {
        String::from(subject)
    } else {
        alloc::format!("{prefix} {subject}")
    }
}

/// Prepare reply headers and quoted body.
pub fn prepare_reply(
    original: &FullMessage,
    reply_all: bool,
) -> (
    Vec<EmailAddress>,
    Vec<EmailAddress>,
    String,
    String,
    String,
    String,
) {
    // To
    let mut to = if !original.reply_to.is_empty() {
        original.reply_to.clone()
    } else {
        alloc::vec![original.summary.from.clone()]
    };

    let mut cc = Vec::new();
    if reply_all {
        // Prefer the reply targets, keeping the first spelling and display name.
        let mut seen = alloc::collections::BTreeSet::new();
        to.retain(|addr| seen.insert(addr.address.to_ascii_lowercase()));
        for addr in original.summary.to.iter().chain(&original.cc) {
            if seen.insert(addr.address.to_ascii_lowercase()) {
                cc.push(addr.clone());
            }
        }
    }

    // Subject
    let subject = prefixed_subject(&original.summary.subject, "Re:");

    // In-Reply-To
    let in_reply_to = original.summary.message_id.clone();

    // References
    let references = if original.summary.references.is_empty() {
        original.summary.message_id.clone()
    } else {
        alloc::format!(
            "{} {}",
            original.summary.references,
            original.summary.message_id
        )
    };

    // Quoted body
    let body = format_quoted_body(
        &original.summary.from.display_short(),
        &original.summary.date,
        &original.text_body,
    );

    (to, cc, subject, body, in_reply_to, references)
}

/// Keep files, including zero-byte attachments, separate from editor images.
pub fn file_attachments(original: &FullMessage) -> Vec<Attachment> {
    original.attachments.iter().filter(|a| !a.inline_resource).cloned().collect()
}

/// Prepare forward message.
pub fn prepare_forward(original: &FullMessage) -> (String, String) {
    let subject = prefixed_subject(&original.summary.subject, "Fwd:");

    let mut body = String::from("\r\n\r\n---------- Forwarded message ----------\r\n");
    body.push_str("From: ");
    body.push_str(&original.summary.from.to_header_string());
    body.push_str("\r\nDate: ");
    body.push_str(&original.summary.date);
    body.push_str("\r\nSubject: ");
    body.push_str(&original.summary.subject);
    body.push_str("\r\nTo: ");
    for (i, to) in original.summary.to.iter().enumerate() {
        if i > 0 {
            body.push_str(", ");
        }
        body.push_str(&to.to_header_string());
    }
    body.push_str("\r\n\r\n");
    body.push_str(&original.text_body);

    (subject, body)
}

fn write_text_part(msg: &mut String, text: &str) {
    msg.push_str("Content-Type: text/plain; charset=utf-8\r\n");
    msg.push_str("Content-Transfer-Encoding: quoted-printable\r\n\r\n");
    let encoded = super::quoted_printable::encode(text.as_bytes());
    if let Ok(s) = core::str::from_utf8(&encoded) {
        msg.push_str(s);
    }
    msg.push_str("\r\n");
}

fn write_html_part(msg: &mut String, html: &str) {
    msg.push_str("Content-Type: text/html; charset=utf-8\r\n");
    msg.push_str("Content-Transfer-Encoding: quoted-printable\r\n\r\n");
    let encoded = super::quoted_printable::encode(html.as_bytes());
    if let Ok(s) = core::str::from_utf8(&encoded) {
        msg.push_str(s);
    }
    msg.push_str("\r\n");
}

/// Body entity: text only, text+html alternative, or alternative with the
/// HTML wrapped in `multipart/related` together with its inline images.
fn write_body(msg: &mut String, text: &str, html: &str, inline: &[Attachment]) {
    if html.is_empty() {
        write_text_part(msg, text);
        return;
    }
    let boundary_alt = alloc::format!("anymail-alt-{}", msg_id_counter());
    msg.push_str("Content-Type: multipart/alternative;\r\n boundary=\"");
    msg.push_str(&boundary_alt);
    msg.push_str("\"\r\n\r\n");

    msg.push_str("--");
    msg.push_str(&boundary_alt);
    msg.push_str("\r\n");
    write_text_part(msg, text);

    msg.push_str("--");
    msg.push_str(&boundary_alt);
    msg.push_str("\r\n");
    if inline.is_empty() {
        write_html_part(msg, html);
    } else {
        let boundary_rel = alloc::format!("anymail-rel-{}", msg_id_counter());
        msg.push_str("Content-Type: multipart/related; type=\"text/html\";\r\n boundary=\"");
        msg.push_str(&boundary_rel);
        msg.push_str("\"\r\n\r\n");
        msg.push_str("--");
        msg.push_str(&boundary_rel);
        msg.push_str("\r\n");
        write_html_part(msg, html);
        for img in inline {
            msg.push_str("--");
            msg.push_str(&boundary_rel);
            msg.push_str("\r\n");
            write_attachment_part(msg, img, true);
        }
        msg.push_str("--");
        msg.push_str(&boundary_rel);
        msg.push_str("--\r\n");
    }

    msg.push_str("--");
    msg.push_str(&boundary_alt);
    msg.push_str("--\r\n");
}

fn write_attachment_part(msg: &mut String, att: &Attachment, inline: bool) {
    let ct = if att.content_type.is_empty() {
        "application/octet-stream"
    } else {
        att.content_type.as_str()
    };
    let ascii_name: String = att
        .filename
        .chars()
        .map(|c| if c.is_ascii() && c != '"' && c != '\\' && !c.is_control() { c } else { '_' })
        .collect();
    msg.push_str("Content-Type: ");
    msg.push_str(ct);
    msg.push_str(";\r\n name=\"");
    msg.push_str(&ascii_name);
    msg.push_str("\"\r\n");
    msg.push_str(if inline {
        "Content-Disposition: inline;\r\n filename=\""
    } else {
        "Content-Disposition: attachment;\r\n filename=\""
    });
    msg.push_str(&ascii_name);
    msg.push('"');
    if ascii_name != att.filename {
        msg.push_str(";\r\n filename*=UTF-8''");
        msg.push_str(&super::rfc2047::encode_param_value(&att.filename));
    }
    msg.push_str("\r\n");
    if inline && !att.content_id.is_empty() {
        msg.push_str("Content-ID: <");
        msg.push_str(att.content_id.trim_matches(|c| c == '<' || c == '>'));
        msg.push_str(">\r\n");
    }
    msg.push_str("Content-Transfer-Encoding: base64\r\n\r\n");

    // Base64 encode with line wrapping at 76 chars
    let encoded = base64::encode(&att.data);
    let mut col = 0;
    for &b in &encoded {
        msg.push(b as char);
        col += 1;
        if col >= 76 {
            msg.push_str("\r\n");
            col = 0;
        }
    }
    if col > 0 || encoded.is_empty() {
        msg.push_str("\r\n");
    }
}

/// `Name <addr>` with the display name quoted / RFC 2047 encoded as needed.
pub(crate) fn header_address(a: &EmailAddress) -> String {
    if a.name.is_ascii() {
        return a.to_header_string();
    }
    let name = super::rfc2047::encode_header(&a.name);
    alloc::format!("{} <{}>", name, a.address)
}

/// MIME type for a file name (by extension).
pub fn guess_content_type(filename: &str) -> &'static str {
    let ext = filename
        .rsplit('.')
        .next()
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "txt" | "log" | "md" => "text/plain",
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "csv" => "text/csv",
        "json" => "application/json",
        "xml" => "application/xml",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "gz" | "tgz" => "application/gzip",
        "tar" => "application/x-tar",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "ppt" => "application/vnd.ms-powerpoint",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "odt" => "application/vnd.oasis.opendocument.text",
        "ods" => "application/vnd.oasis.opendocument.spreadsheet",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        "ico" => "image/x-icon",
        "webp" => "image/webp",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "mp4" => "video/mp4",
        "ics" => "text/calendar",
        "vcf" => "text/vcard",
        _ => "application/octet-stream",
    }
}

fn format_address_list(addrs: &[EmailAddress]) -> String {
    let mut s = String::new();
    let mut first = true;
    for addr in addrs {
        if !first {
            s.push_str(", ");
        }
        first = false;
        s.push_str(&header_address(addr));
    }
    s
}

fn format_quoted_body(from_name: &str, date: &str, body: &str) -> String {
    let mut quoted = alloc::format!("\r\n\r\nOn {}, {} wrote:\r\n", date, from_name);
    for line in body.split('\n') {
        let line = line.trim_end_matches('\r');
        quoted.push_str("> ");
        quoted.push_str(line);
        quoted.push_str("\r\n");
    }
    quoted
}

pub(crate) fn generate_message_id(from_addr: &str) -> String {
    let domain = rfc2822::domain_of(from_addr);
    // A counter alone repeats after every restart and across mail clients.
    let mut nonce = [0u8; 16];
    if anyos_std::sys::random(&mut nonce) != nonce.len() as u32 {
        let mut time = [0u8; 8];
        anyos_std::sys::time(&mut time);
        nonce[..8].copy_from_slice(&time);
        nonce[8..12].copy_from_slice(&anyos_std::sys::uptime_ms().to_le_bytes());
        nonce[12..].copy_from_slice(&anyos_std::process::getpid().to_le_bytes());
    }
    alloc::format!("{:032x}.{}.anymail@{}", u128::from_le_bytes(nonce), msg_id_counter(), domain)
}

fn msg_id_counter() -> u32 {
    use core::sync::atomic::{AtomicU32, Ordering};
    static COUNTER: AtomicU32 = AtomicU32::new(1000);
    COUNTER.fetch_add(1, Ordering::Relaxed)
}

pub(crate) fn rfc2822_date() -> String {
    let mut buf = [0u8; 8];
    anyos_std::sys::time(&mut buf);
    let year = buf[0] as u16 | ((buf[1] as u16) << 8);
    let month = buf[2];
    let day = buf[3];
    let hour = buf[4];
    let min = buf[5];
    let sec = buf[6];
    let mon_name = match month {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        12 => "Dec",
        _ => "Jan",
    };
    alloc::format!(
        "{:02} {} {:04} {:02}:{:02}:{:02} +0000",
        day,
        mon_name,
        year,
        hour,
        min,
        sec
    )
}

/// A small single-part message (auto replies, calendar answers, unsubscribe
/// requests). `extra_headers` are complete header lines without line break.
pub(crate) fn build_simple(
    from: &EmailAddress,
    to: &[EmailAddress],
    subject: &str,
    extra_headers: &[&str],
    content_type: &str,
    body: &str,
) -> Vec<u8> {
    let mut msg = String::new();
    msg.push_str("From: ");
    msg.push_str(&header_address(from));
    msg.push_str("\r\nTo: ");
    msg.push_str(&format_address_list(to));
    msg.push_str("\r\nSubject: ");
    msg.push_str(&super::rfc2047::encode_header(subject));
    msg.push_str("\r\nDate: ");
    msg.push_str(&rfc2822_date());
    msg.push_str("\r\nMessage-ID: <");
    msg.push_str(&generate_message_id(&from.address));
    msg.push_str(">\r\nMIME-Version: 1.0\r\nUser-Agent: anyMail/1.0\r\n");
    for h in extra_headers {
        msg.push_str(h);
        msg.push_str("\r\n");
    }
    msg.push_str("Content-Type: ");
    msg.push_str(content_type);
    msg.push_str("\r\nContent-Transfer-Encoding: base64\r\n\r\n");
    let enc = base64::encode_str(body.as_bytes());
    for chunk in enc.as_bytes().chunks(76) {
        msg.push_str(core::str::from_utf8(chunk).unwrap_or(""));
        msg.push_str("\r\n");
    }
    msg.into_bytes()
}
