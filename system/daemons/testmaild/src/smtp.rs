// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Minimal SMTP server. Every accepted message is answered by an automatic
//! reply that lands in the INBOX of the test account.

use anyos_std::{format, String, Vec};

use crate::imap::{header_value, split_message};
use crate::store::*;

pub struct SmtpSession {
    pub from: String,
    pub rcpts: Vec<String>,
    pub in_data: bool,
    pub data: Vec<u8>,
    /// 0 = none, 1 = AUTH LOGIN expects user, 2 = expects password, 3 = AUTH PLAIN expects blob.
    pub auth_state: u8,
    pub auth_user: String,
    pub close: bool,
}

impl SmtpSession {
    pub fn new() -> Self {
        Self { from: String::new(), rcpts: Vec::new(), in_data: false, data: Vec::new(), auth_state: 0, auth_user: String::new(), close: false }
    }
    fn reset(&mut self) {
        self.from.clear();
        self.rcpts.clear();
        self.data.clear();
        self.in_data = false;
    }
}

pub fn greeting() -> &'static str {
    "220 anyos ESMTP anyOS test mail server\r\n"
}

fn b64_decode(s: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let (mut acc, mut bits) = (0u32, 0);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        } as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    out
}

fn creds_ok(user: &str, pass: &str) -> bool {
    (user.eq_ignore_ascii_case(ACCOUNT_USER) || user == "test") && pass == ACCOUNT_PASS
}

fn addr_of(arg: &str) -> String {
    // "FROM:<a@b> SIZE=.." -> a@b
    match (arg.find('<'), arg.find('>')) {
        (Some(a), Some(b)) if a < b => String::from(&arg[a + 1..b]),
        _ => String::from(arg.split_once(':').map(|x| x.1).unwrap_or(arg).trim()),
    }
}

fn http_date() -> String {
    let mut b = [0u8; 8];
    anyos_std::sys::time(&mut b);
    let y = b[0] as i32 | ((b[1] as i32) << 8);
    let (m, d, h, mi, s) = (b[2] as i32, b[3] as i32, b[4], b[5], b[6]);
    let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let yy = if m < 3 { y - 1 } else { y };
    let wd = ((yy + yy / 4 - yy / 100 + yy / 400 + t[(m.clamp(1, 12) - 1) as usize] + d) % 7) as usize;
    let days = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    let mons = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{}, {:02} {} {:04} {:02}:{:02}:{:02} +0000", days[wd], d, mons[(m.clamp(1, 12) - 1) as usize], y, h, mi, s)
}

/// Build the automatic reply to `orig` (sent to `rcpt` by `sender`).
fn build_reply(orig: &[u8], sender: &str, rcpt: &str, serial: u32) -> Vec<u8> {
    let (hdr, body_off) = split_message(orig);
    let subject = header_value(hdr, "Subject").unwrap_or_default();
    let msgid = header_value(hdr, "Message-ID").unwrap_or_default();
    let reply_to = header_value(hdr, "Reply-To").filter(|s| !s.is_empty());
    let to = reply_to.unwrap_or_else(|| String::from(sender));
    let from = if is_account(rcpt) || rcpt.is_empty() {
        String::from("Auto-Reply <autoreply@anyos>")
    } else {
        format!("<{}>", rcpt)
    };
    let subj = if subject.to_ascii_lowercase().starts_with("re:") { subject.clone() } else { format!("Re: {}", subject) };
    let mut out = String::new();
    out.push_str(&format!("From: {}\r\nTo: {}\r\nSubject: {}\r\nDate: {}\r\n", from, to, subj, http_date()));
    out.push_str(&format!("Message-ID: <autoreply-{}@anyos>\r\n", serial));
    if !msgid.is_empty() {
        out.push_str(&format!("In-Reply-To: {}\r\nReferences: {}\r\n", msgid, msgid));
    }
    // multipart/mixed: a short note, then the original body with all of its
    // attachments embedded unchanged (same Content-Type incl. boundary).
    let boundary = format!("=_anyos-reply-{}", serial);
    out.push_str(&format!("MIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"{}\"\r\n\r\n", boundary));
    out.push_str(&format!("--{}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: 8bit\r\n\r\n", boundary));
    out.push_str("Das ist eine automatische Antwort des anyOS Test-Mailservers.\r\n");
    out.push_str(&format!("Deine Nachricht \"{}\" wurde empfangen. Original unten:\r\n\r\n", subject));
    out.push_str(&format!("--{}\r\n", boundary));
    // Original content headers (folded lines kept).
    let htext = String::from_utf8_lossy(hdr).into_owned();
    let mut keep = false;
    let mut have_ct = false;
    for line in htext.split("\r\n") {
        if line.is_empty() {
            continue;
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            if keep {
                out.push_str(line);
                out.push_str("\r\n");
            }
            continue;
        }
        let name = line.split_once(':').map(|x| x.0).unwrap_or("");
        keep = name.eq_ignore_ascii_case("Content-Type")
            || name.eq_ignore_ascii_case("Content-Transfer-Encoding")
            || name.eq_ignore_ascii_case("Content-Disposition")
            || name.eq_ignore_ascii_case("Content-ID");
        if name.eq_ignore_ascii_case("Content-Type") {
            have_ct = true;
        }
        if keep {
            out.push_str(line);
            out.push_str("\r\n");
        }
    }
    if !have_ct {
        out.push_str("Content-Type: text/plain; charset=utf-8\r\n");
    }
    out.push_str("\r\n");
    let mut bytes = out.into_bytes();
    bytes.extend_from_slice(&orig[body_off.min(orig.len())..]);
    if !bytes.ends_with(b"\r\n") {
        bytes.extend_from_slice(b"\r\n");
    }
    bytes.extend_from_slice(format!("--{}--\r\n", boundary).as_bytes());
    bytes
}

fn finish_message(sess: &mut SmtpSession, store: &mut Store, serial: &mut u32) {
    let data = core::mem::take(&mut sess.data);
    let sender = sess.from.clone();
    let rcpts = core::mem::take(&mut sess.rcpts);
    for r in &rcpts {
        if is_account(r) {
            store.inbox_deliver(&data);
        }
    }
    // One automatic reply per message, written into the test account.
    let first = rcpts.first().map(|s| s.as_str()).unwrap_or("");
    *serial += 1;
    let reply = build_reply(&data, &sender, first, *serial);
    store.inbox_deliver(&reply);
    anyos_std::println!("message from <{}> to {} accepted, auto-reply stored", sender, rcpts.len());
    sess.reset();
}

pub fn handle_line(sess: &mut SmtpSession, store: &mut Store, serial: &mut u32, line: &str, out: &mut Vec<u8>) {
    let line = line.trim_end_matches(|c| c == '\r' || c == '\n');
    let mut reply = |s: &str, out: &mut Vec<u8>| out.extend_from_slice(s.as_bytes());

    if sess.in_data {
        if line == "." {
            finish_message(sess, store, serial);
            reply("250 OK message accepted\r\n", out);
        } else {
            let l = line.strip_prefix('.').filter(|_| line.starts_with("..")).unwrap_or(line);
            sess.data.extend_from_slice(l.as_bytes());
            sess.data.extend_from_slice(b"\r\n");
        }
        return;
    }
    match sess.auth_state {
        1 => {
            sess.auth_user = String::from_utf8_lossy(&b64_decode(line)).into_owned();
            sess.auth_state = 2;
            reply("334 UGFzc3dvcmQ6\r\n", out);
            return;
        }
        2 => {
            let pass = String::from_utf8_lossy(&b64_decode(line)).into_owned();
            sess.auth_state = 0;
            if creds_ok(&sess.auth_user, &pass) {
                reply("235 2.7.0 authentication successful\r\n", out);
            } else {
                reply("535 5.7.8 authentication failed\r\n", out);
            }
            return;
        }
        3 => {
            sess.auth_state = 0;
            auth_plain(line, out);
            return;
        }
        _ => {}
    }

    let up = line.to_ascii_uppercase();
    if up.starts_with("EHLO") || up.starts_with("HELO") {
        reply("250-anyos greets you\r\n250-AUTH PLAIN LOGIN\r\n250-8BITMIME\r\n250 SIZE 10485760\r\n", out);
    } else if up.starts_with("AUTH PLAIN") {
        let arg = line[10..].trim();
        if arg.is_empty() {
            sess.auth_state = 3;
            reply("334 \r\n", out);
        } else {
            auth_plain(arg, out);
        }
    } else if up.starts_with("AUTH LOGIN") {
        let arg = line[10..].trim();
        if arg.is_empty() {
            sess.auth_state = 1;
            reply("334 VXNlcm5hbWU6\r\n", out);
        } else {
            sess.auth_user = String::from_utf8_lossy(&b64_decode(arg)).into_owned();
            sess.auth_state = 2;
            reply("334 UGFzc3dvcmQ6\r\n", out);
        }
    } else if up.starts_with("MAIL FROM") {
        sess.reset();
        sess.from = addr_of(line);
        reply("250 OK\r\n", out);
    } else if up.starts_with("RCPT TO") {
        sess.rcpts.push(addr_of(line));
        reply("250 OK\r\n", out);
    } else if up == "DATA" {
        if sess.rcpts.is_empty() {
            reply("503 5.5.1 need RCPT first\r\n", out);
        } else {
            sess.in_data = true;
            reply("354 end data with <CR><LF>.<CR><LF>\r\n", out);
        }
    } else if up == "RSET" {
        sess.reset();
        reply("250 OK\r\n", out);
    } else if up == "NOOP" {
        reply("250 OK\r\n", out);
    } else if up == "QUIT" {
        reply("221 bye\r\n", out);
        sess.close = true;
    } else if up.starts_with("STARTTLS") {
        reply("502 5.5.1 STARTTLS not supported\r\n", out);
    } else {
        reply("500 5.5.1 command not recognized\r\n", out);
    }
}

fn auth_plain(blob: &str, out: &mut Vec<u8>) {
    let d = b64_decode(blob);
    let mut parts = d.split(|b| *b == 0);
    let _authzid = parts.next();
    let user = String::from_utf8_lossy(parts.next().unwrap_or(&[])).into_owned();
    let pass = String::from_utf8_lossy(parts.next().unwrap_or(&[])).into_owned();
    if creds_ok(&user, &pass) {
        out.extend_from_slice(b"235 2.7.0 authentication successful\r\n");
    } else {
        out.extend_from_slice(b"535 5.7.8 authentication failed\r\n");
    }
}
