// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! The MIME framing of S/MIME (RFC 8551) and PGP/MIME (RFC 3156): finding
//! the signed part, the signature and the encrypted payload in a message,
//! and wrapping results into outgoing messages.

use alloc::string::String;
use alloc::vec::Vec;

use crate::codec;

/// Split a message into header block and body (at the first empty line).
pub fn split(raw: &[u8]) -> (&[u8], &[u8]) {
    for i in 0..raw.len() {
        if raw[i] == b'\n' {
            if raw.get(i + 1) == Some(&b'\n') {
                return (&raw[..i + 1], &raw[i + 2..]);
            }
            if raw.get(i + 1) == Some(&b'\r') && raw.get(i + 2) == Some(&b'\n') {
                return (&raw[..i + 1], &raw[i + 3..]);
            }
        }
    }
    (raw, &[])
}

/// Unfolded headers as (name, value) pairs.
pub fn headers(block: &[u8]) -> Vec<(String, String)> {
    let text = String::from_utf8_lossy(block);
    let mut out: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        if (line.starts_with(' ') || line.starts_with('\t')) && !out.is_empty() {
            let l = out.last_mut().unwrap();
            l.1.push(' ');
            l.1.push_str(line.trim());
        } else if let Some((n, v)) = line.split_once(':') {
            out.push((String::from(n.trim()), String::from(v.trim())));
        }
    }
    out
}

pub fn header<'a>(h: &'a [(String, String)], name: &str) -> Option<&'a str> {
    h.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
}

/// Parameter of a header value (`boundary="x"`), case-insensitive name.
pub fn param(value: &str, name: &str) -> Option<String> {
    let mut rest = value;
    while let Some(i) = rest.find(';') {
        rest = &rest[i + 1..];
        let item = rest.split(';').next().unwrap_or("");
        if let Some((k, v)) = item.split_once('=') {
            if k.trim().eq_ignore_ascii_case(name) {
                return Some(String::from(v.trim().trim_matches('"')));
            }
        }
    }
    None
}

fn media_type(value: &str) -> String {
    value.split(';').next().unwrap_or("").trim().to_ascii_lowercase()
}

/// Convert bare LF to CRLF.
pub fn crlf(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 64);
    for (i, b) in data.iter().enumerate() {
        if *b == b'\n' && (i == 0 || data[i - 1] != b'\r') {
            out.push(b'\r');
        }
        out.push(*b);
    }
    out
}

/// Parts of a multipart body, exactly as they appear (without the line break
/// that belongs to the following delimiter).
pub fn parts<'a>(body: &'a [u8], boundary: &str) -> Vec<&'a [u8]> {
    let delim: Vec<u8> = [b"--", boundary.as_bytes()].concat();
    // Positions of delimiter lines.
    let mut marks: Vec<(usize, usize, bool)> = Vec::new(); // (start of line, end incl. line break, closing)
    let mut i = 0;
    while i < body.len() {
        let line_end = body[i..].iter().position(|b| *b == b'\n').map(|p| i + p + 1).unwrap_or(body.len());
        let line = &body[i..line_end];
        if line.starts_with(&delim) {
            let after = &line[delim.len()..];
            let closing = after.starts_with(b"--");
            if closing || after.iter().all(|b| b" \t\r\n".contains(b)) {
                marks.push((i, line_end, closing));
            }
        }
        i = line_end;
    }
    let mut out = Vec::new();
    for w in marks.windows(2) {
        let start = w[0].1;
        let mut end = w[1].0;
        // drop the line break before the delimiter
        if end > start && body[end - 1] == b'\n' {
            end -= 1;
            if end > start && body[end - 1] == b'\r' {
                end -= 1;
            }
        }
        out.push(&body[start..end.max(start)]);
        if w[1].2 {
            break;
        }
    }
    out
}

/// Decode the body of a part according to its Content-Transfer-Encoding.
pub fn part_body(part: &[u8]) -> (Vec<(String, String)>, Vec<u8>) {
    let (hb, body) = split(part);
    let h = headers(hb);
    let enc = header(&h, "content-transfer-encoding").unwrap_or("7bit").to_ascii_lowercase();
    let data = if enc == "base64" {
        codec::b64_decode(&String::from_utf8_lossy(body)).unwrap_or_default()
    } else {
        body.to_vec()
    };
    (h, data)
}

/// What the message contains.
pub enum Protected {
    None,
    /// `multipart/signed` with a CMS signature.
    SmimeSigned { signed: Vec<u8>, signature: Vec<u8> },
    /// `application/pkcs7-mime`, `smime-type=signed-data`.
    SmimeOpaque { der: Vec<u8> },
    /// `application/pkcs7-mime`, enveloped data.
    SmimeEncrypted { der: Vec<u8> },
    PgpSigned { signed: Vec<u8>, signature: Vec<u8> },
    PgpEncrypted { data: Vec<u8> },
    /// Armored PGP block in a plain text body.
    PgpInline { text: String },
}

pub fn classify(raw: &[u8]) -> Protected {
    let (hb, body) = split(raw);
    let h = headers(hb);
    let ct = header(&h, "content-type").unwrap_or("text/plain");
    let mt = media_type(ct);
    match mt.as_str() {
        "multipart/signed" => {
            let Some(b) = param(ct, "boundary") else { return Protected::None };
            let protocol = param(ct, "protocol").unwrap_or_default().to_ascii_lowercase();
            let ps = parts(body, &b);
            if ps.len() < 2 {
                return Protected::None;
            }
            let (_, sig) = part_body(ps[1]);
            let signed = crlf(ps[0]);
            if protocol.contains("pkcs7-signature") {
                Protected::SmimeSigned { signed, signature: sig }
            } else if protocol.contains("pgp-signature") {
                Protected::PgpSigned { signed, signature: armor_to_binary(&sig) }
            } else {
                Protected::None
            }
        }
        "multipart/encrypted" => {
            let Some(b) = param(ct, "boundary") else { return Protected::None };
            let ps = parts(body, &b);
            if ps.len() < 2 {
                return Protected::None;
            }
            let (_, data) = part_body(ps[1]);
            Protected::PgpEncrypted { data: armor_to_binary(&data) }
        }
        "application/pkcs7-mime" | "application/x-pkcs7-mime" => {
            let (_, der) = part_body(raw);
            let st = param(ct, "smime-type").unwrap_or_default().to_ascii_lowercase();
            if st == "signed-data" {
                Protected::SmimeOpaque { der }
            } else {
                Protected::SmimeEncrypted { der }
            }
        }
        _ => {
            let text = String::from_utf8_lossy(body);
            if text.contains("-----BEGIN PGP MESSAGE-----") {
                Protected::PgpInline { text: text.into_owned() }
            } else {
                Protected::None
            }
        }
    }
}

/// Binary OpenPGP data of an armored block (or the data itself if binary).
pub fn armor_to_binary(data: &[u8]) -> Vec<u8> {
    if data.starts_with(b"-----BEGIN PGP") || data.iter().take(40).any(|b| *b == b'-') && String::from_utf8_lossy(data).contains("-----BEGIN PGP") {
        let text = String::from_utf8_lossy(data);
        codec::pem_blocks(&text).into_iter().next().map(|b| b.1).unwrap_or_default()
    } else {
        data.to_vec()
    }
}

// ── Building ────────────────────────────────────────────────────────────────

/// Split a composed message into the envelope headers (From, To, Subject, ...
/// and `MIME-Version`) and the entity (Content-* headers and body) that gets
/// signed or encrypted.
pub fn split_entity(raw: &[u8]) -> (String, Vec<u8>) {
    let (hb, body) = split(raw);
    let text = String::from_utf8_lossy(hb);
    let mut envelope = String::new();
    let mut entity = String::new();
    let mut in_entity = false;
    for line in text.lines() {
        let cont = line.starts_with(' ') || line.starts_with('\t');
        if !cont {
            let name = line.split(':').next().unwrap_or("").to_ascii_lowercase();
            in_entity = name.starts_with("content-");
        }
        let target = if in_entity { &mut entity } else { &mut envelope };
        target.push_str(line);
        target.push_str("\r\n");
    }
    entity.push_str("\r\n");
    let mut e = entity.into_bytes();
    e.extend_from_slice(&crlf(body));
    (envelope, e)
}

fn b64_lines(data: &[u8]) -> String {
    let enc = codec::b64_encode(data);
    let mut s = String::new();
    for c in enc.as_bytes().chunks(76) {
        s.push_str(core::str::from_utf8(c).unwrap_or(""));
        s.push_str("\r\n");
    }
    s
}

fn boundary(seed: &[u8]) -> String {
    alloc::format!("=-anymail-{}", &codec::hex(&crate::hash::Hash::Sha256.digest(seed))[..24])
}

fn ensure_mime_version(envelope: &str) -> String {
    let mut e = String::from(envelope);
    if !e.to_ascii_lowercase().contains("mime-version:") {
        e.push_str("MIME-Version: 1.0\r\n");
    }
    e
}

/// `multipart/signed` with a CMS signature over `entity`.
pub fn smime_signed(envelope: &str, entity: &[u8], signature_der: &[u8], micalg: &str) -> Vec<u8> {
    let b = boundary(entity);
    let mut out = ensure_mime_version(envelope).into_bytes();
    out.extend_from_slice(
        alloc::format!(
            "Content-Type: multipart/signed; protocol=\"application/pkcs7-signature\"; micalg={}; boundary=\"{}\"\r\n\r\n--{}\r\n",
            micalg, b, b
        )
        .as_bytes(),
    );
    out.extend_from_slice(entity);
    out.extend_from_slice(
        alloc::format!(
            "\r\n--{}\r\nContent-Type: application/pkcs7-signature; name=\"smime.p7s\"\r\nContent-Transfer-Encoding: base64\r\nContent-Disposition: attachment; filename=\"smime.p7s\"\r\n\r\n{}\r\n--{}--\r\n",
            b,
            b64_lines(signature_der),
            b
        )
        .as_bytes(),
    );
    out
}

pub fn smime_enveloped(envelope: &str, der: &[u8]) -> Vec<u8> {
    let mut out = ensure_mime_version(envelope).into_bytes();
    out.extend_from_slice(
        alloc::format!(
            "Content-Type: application/pkcs7-mime; smime-type=enveloped-data; name=\"smime.p7m\"\r\nContent-Transfer-Encoding: base64\r\nContent-Disposition: attachment; filename=\"smime.p7m\"\r\n\r\n{}",
            b64_lines(der)
        )
        .as_bytes(),
    );
    out
}

pub fn pgp_signed(envelope: &str, entity: &[u8], armored_sig: &str, micalg: &str) -> Vec<u8> {
    let b = boundary(entity);
    let mut out = ensure_mime_version(envelope).into_bytes();
    out.extend_from_slice(
        alloc::format!(
            "Content-Type: multipart/signed; protocol=\"application/pgp-signature\"; micalg=pgp-{}; boundary=\"{}\"\r\n\r\n--{}\r\n",
            micalg, b, b
        )
        .as_bytes(),
    );
    out.extend_from_slice(entity);
    out.extend_from_slice(
        alloc::format!(
            "\r\n--{}\r\nContent-Type: application/pgp-signature; name=\"signature.asc\"\r\nContent-Description: OpenPGP digital signature\r\n\r\n{}\r\n--{}--\r\n",
            b,
            armored_sig.replace('\n', "\r\n").trim_end(),
            b
        )
        .as_bytes(),
    );
    out
}

pub fn pgp_encrypted(envelope: &str, armored: &str) -> Vec<u8> {
    let b = boundary(armored.as_bytes());
    let mut out = ensure_mime_version(envelope).into_bytes();
    out.extend_from_slice(
        alloc::format!(
            "Content-Type: multipart/encrypted; protocol=\"application/pgp-encrypted\"; boundary=\"{}\"\r\n\r\n--{}\r\nContent-Type: application/pgp-encrypted\r\nContent-Description: PGP/MIME version identification\r\n\r\nVersion: 1\r\n\r\n--{}\r\nContent-Type: application/octet-stream; name=\"encrypted.asc\"\r\nContent-Description: OpenPGP encrypted message\r\nContent-Disposition: inline; filename=\"encrypted.asc\"\r\n\r\n{}\r\n--{}--\r\n",
            b, b, b,
            armored.replace('\n', "\r\n").trim_end(),
            b
        )
        .as_bytes(),
    );
    out
}

/// The original message with its body replaced by a decrypted entity.
pub fn replace_entity(raw: &[u8], entity: &[u8]) -> Vec<u8> {
    let (envelope, _) = split_entity(raw);
    let mut out = envelope.into_bytes();
    out.extend_from_slice(entity);
    out
}
