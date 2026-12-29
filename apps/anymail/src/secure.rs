// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Signed and encrypted mail (S/MIME and OpenPGP) for anyMail.
//!
//! The crypto itself lives in `libmailcrypt`. This module keeps the key
//! store and glues it to the message list and the composer:
//!
//! * public material (contact certificates, PGP public keys, trusted CAs)
//!   as files in `<store>/keys/`, listed in `keys/index.json`;
//! * private material (S/MIME identities as PEM, PGP secret keys with their
//!   passphrase) only in keyringd under `mail/<id>`.

use alloc::string::String;
use alloc::vec::Vec;
use alloc::format;

use anyos_std::json::Value;
use libmailcrypt::{cms, codec, keys, mime, pgp, pgp_key, x509};
use libmailcrypt::hash::Hash;

use crate::mail::message::FullMessage;

/// Severity of a security note shown above the message.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Level {
    Info = 0,
    Good = 1,
    Warn = 2,
    Bad = 3,
}

#[derive(Clone)]
pub(crate) struct Note {
    pub(crate) level: Level,
    pub(crate) text: String,
}

fn note(level: Level, text: impl Into<String>) -> Note {
    Note { level, text: text.into() }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    SmimeIdentity,
    PgpIdentity,
    SmimeContact,
    PgpContact,
    TrustedCa,
}

impl Kind {
    fn tag(self) -> &'static str {
        match self {
            Kind::SmimeIdentity => "smime-id",
            Kind::PgpIdentity => "pgp-id",
            Kind::SmimeContact => "smime-contact",
            Kind::PgpContact => "pgp-contact",
            Kind::TrustedCa => "ca",
        }
    }
    fn from_tag(t: &str) -> Option<Kind> {
        Some(match t {
            "smime-id" => Kind::SmimeIdentity,
            "pgp-id" => Kind::PgpIdentity,
            "smime-contact" => Kind::SmimeContact,
            "pgp-contact" => Kind::PgpContact,
            "ca" => Kind::TrustedCa,
            _ => return None,
        })
    }
    pub(crate) fn is_identity(self) -> bool {
        matches!(self, Kind::SmimeIdentity | Kind::PgpIdentity)
    }
}

#[derive(Clone)]
pub(crate) struct Entry {
    pub(crate) id: String,
    pub(crate) kind: Kind,
    pub(crate) label: String,
    /// E-mail addresses, lower case.
    pub(crate) emails: Vec<String>,
}

#[derive(Default)]
struct Store {
    dir: String,
    entries: Vec<Entry>,
    /// Parsed PGP secret keys (opening them is slow), by entry id.
    secrets: Vec<(String, Vec<pgp_key::SecretCert>)>,
    /// Decrypted messages by digest of the original.
    cache: Vec<(String, Vec<u8>, Vec<Note>)>,
}

static mut STORE: Option<Store> = None;

fn store() -> &'static mut Store {
    unsafe { (*core::ptr::addr_of_mut!(STORE)).get_or_insert_with(Store::default) }
}

pub(crate) fn init(base_dir: &str) {
    let dir = format!("{}/keys", base_dir);
    let _ = anyos_std::fs::mkdir(&dir);
    let mut s = Store { dir, ..Default::default() };
    if let Ok(text) = anyos_std::fs::read_to_string(&format!("{}/index.json", s.dir)) {
        if let Ok(v) = Value::parse(&text) {
            for e in v.as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
                let Some(kind) = Kind::from_tag(e["kind"].as_str().unwrap_or("")) else { continue };
                s.entries.push(Entry {
                    id: String::from(e["id"].as_str().unwrap_or("")),
                    kind,
                    label: String::from(e["label"].as_str().unwrap_or("")),
                    emails: e["emails"]
                        .as_array()
                        .map(|a| a.iter().filter_map(|x| x.as_str()).map(String::from).collect())
                        .unwrap_or_default(),
                });
            }
        }
    }
    unsafe { *core::ptr::addr_of_mut!(STORE) = Some(s) };
}

fn save_index() {
    let s = store();
    let mut arr = Value::new_array();
    for e in &s.entries {
        let mut o = Value::new_object();
        o.set("id", e.id.as_str().into());
        o.set("kind", e.kind.tag().into());
        o.set("label", e.label.as_str().into());
        let mut em = Value::new_array();
        for x in &e.emails {
            em.push(x.as_str().into());
        }
        o.set("emails", em);
        arr.push(o);
    }
    let _ = anyos_std::fs::write_bytes(&format!("{}/index.json", s.dir), arr.to_json_string_pretty().as_bytes());
}

pub(crate) fn entries() -> &'static [Entry] {
    &store().entries
}

fn file(id: &str) -> String {
    format!("{}/{}.bin", store().dir, id)
}

fn read_public(id: &str) -> Option<Vec<u8>> {
    anyos_std::fs::read_to_vec(&file(id)).ok()
}

fn secret_name(id: &str) -> String {
    format!("mail/{}", id)
}

fn rng(buf: &mut [u8]) {
    anyos_std::sys::random(buf);
}

fn now() -> i64 {
    crate::outbox::now()
}

fn add_entry(e: Entry) {
    let s = store();
    s.entries.retain(|x| x.id != e.id);
    s.entries.push(e);
    save_index();
}

/// False if the private key could not be removed. Then the entry stays.
pub(crate) fn remove(id: &str) -> bool {
    let s = store();
    if let Some(e) = s.entries.iter().find(|e| e.id == id) {
        if e.kind.is_identity() {
            if libkeyring::Keyring::connect().and_then(|mut k| k.delete(&secret_name(id))).is_err() {
                return false;
            }
        } else {
            let _ = anyos_std::fs::unlink(&file(id));
        }
    }
    s.secrets.retain(|(i, _)| i != id);
    s.entries.retain(|e| e.id != id);
    s.cache.clear();
    save_index();
    true
}

fn keyring_store(id: &str, data: &[u8]) -> Result<(), String> {
    let mut k = libkeyring::Keyring::connect().map_err(|_| String::from(anyos_std::i18n::t("Keyring service is not available.")))?;
    k.store(&secret_name(id), data).map_err(|_| String::from(anyos_std::i18n::t("The key is too large for the keyring or could not be stored.")))
}

fn keyring_load(id: &str) -> Option<Vec<u8>> {
    libkeyring::Keyring::connect().ok()?.load(&secret_name(id)).ok()
}

fn lower_all(v: &[String]) -> Vec<String> {
    v.iter().map(|s| s.to_ascii_lowercase()).collect()
}

fn err_text(e: libmailcrypt::Error) -> String {
    use libmailcrypt::Error::*;
    let t = anyos_std::i18n::t;
    match e {
        Format(m) => format!("{}: {}", t("Invalid data"), m),
        Unsupported(m) => format!("{}: {}", t("Not supported"), m),
        BadPassphrase => String::from(t("Wrong password or passphrase.")),
        NoKey => String::from(t("No matching key found.")),
        BadSignature => String::from(t("Signature is not valid.")),
    }
}

// ── Import ──────────────────────────────────────────────────────────────────

/// Import an S/MIME identity (PKCS#12 or PEM with key) from a file.
pub(crate) fn import_smime_identity(data: &[u8], password: &str) -> Result<String, String> {
    let text = core::str::from_utf8(data).ok().filter(|t| t.contains("-----BEGIN"));
    let id = match text {
        Some(t) => keys::identity_from_pem(t, password),
        None => keys::identity_from_pkcs12(data, password),
    }
    .map_err(err_text)?;
    // Store it unprotected in the keyring (which encrypts it), so that opening
    // does not need the slow key derivation each time.
    let mut pem = String::new();
    pem.push_str(&codec::pem_encode("CERTIFICATE", &id.cert.der));
    for c in &id.chain {
        pem.push_str(&codec::pem_encode("CERTIFICATE", &c.der));
    }
    pem.push_str(&codec::pem_encode("RSA PRIVATE KEY", &id.key.to_pkcs1()));
    let eid = format!("sm-{}", id.cert.fingerprint());
    keyring_store(&eid, pem.as_bytes())?;
    let label = id.cert.subject.clone();
    add_entry(Entry { id: eid.clone(), kind: Kind::SmimeIdentity, label, emails: lower_all(&id.cert.emails) });
    Ok(eid)
}

/// Import an OpenPGP secret key; the passphrase is kept in the keyring too.
pub(crate) fn import_pgp_identity(data: &[u8], passphrase: &str) -> Result<String, String> {
    let bin = mime::armor_to_binary(data);
    let sc = pgp_key::parse_secret_certs(&bin, passphrase).map_err(err_text)?;
    let first = sc.first().ok_or_else(|| String::from(anyos_std::i18n::t("No secret key found in the file.")))?;
    let eid = format!("pg-{}", first.cert.fingerprint_hex());
    let mut blob = Vec::new();
    blob.extend_from_slice(&(passphrase.len() as u16).to_be_bytes());
    blob.extend_from_slice(passphrase.as_bytes());
    blob.extend_from_slice(&bin);
    keyring_store(&eid, &blob)?;
    let emails = first.cert.uids.iter().filter_map(|u| uid_email(u)).collect();
    let label = first.cert.display();
    add_entry(Entry { id: eid.clone(), kind: Kind::PgpIdentity, label, emails });
    // The public part is needed for verification and encrypting to ourselves.
    let _ = anyos_std::fs::write_bytes(&file(&eid), &first.cert.raw);
    store().secrets.retain(|(i, _)| i != &eid);
    store().secrets.push((eid.clone(), sc));
    Ok(eid)
}

fn uid_email(uid: &str) -> Option<String> {
    let (a, b) = (uid.rfind('<')?, uid.rfind('>')?);
    (a < b).then(|| uid[a + 1..b].to_ascii_lowercase())
}

/// Import a contact's S/MIME certificate (DER or PEM).
pub(crate) fn import_smime_contact(data: &[u8], trusted_ca: bool) -> Result<usize, String> {
    let mut ders: Vec<Vec<u8>> = Vec::new();
    match core::str::from_utf8(data) {
        Ok(t) if t.contains("-----BEGIN") => {
            for (label, body) in codec::pem_blocks(t) {
                if label.contains("CERTIFICATE") {
                    ders.push(body);
                }
            }
        }
        _ => ders.push(data.to_vec()),
    }
    let mut n = 0;
    for der in ders {
        let c = x509::Cert::parse(&der).ok_or_else(|| String::from(anyos_std::i18n::t("Not a valid certificate.")))?;
        add_cert(&c, trusted_ca || (c.is_ca && c.self_signed() && false));
        n += 1;
    }
    Ok(n)
}

fn add_cert(c: &x509::Cert, ca: bool) {
    let kind = if ca { Kind::TrustedCa } else { Kind::SmimeContact };
    let id = format!("{}-{}", if ca { "ca" } else { "sc" }, c.fingerprint());
    let _ = anyos_std::fs::write_bytes(&file(&id), &c.der);
    add_entry(Entry { id, kind, label: c.subject.clone(), emails: lower_all(&c.emails) });
}

/// Import PGP public keys (armored or binary).
pub(crate) fn import_pgp_contact(data: &[u8]) -> Result<usize, String> {
    let bin = mime::armor_to_binary(data);
    let certs = pgp_key::parse_certs(&bin).map_err(err_text)?;
    if certs.is_empty() {
        return Err(String::from(anyos_std::i18n::t("No public key found in the file.")));
    }
    for c in &certs {
        let id = format!("pc-{}", c.fingerprint_hex());
        let _ = anyos_std::fs::write_bytes(&file(&id), &c.raw);
        let emails = c.uids.iter().filter_map(|u| uid_email(u)).collect();
        add_entry(Entry { id, kind: Kind::PgpContact, label: c.display(), emails });
    }
    Ok(certs.len())
}

// ── Lookup ──────────────────────────────────────────────────────────────────

fn x509_certs(kinds: &[Kind]) -> Vec<x509::Cert> {
    let mut out = Vec::new();
    for e in entries().iter().filter(|e| kinds.contains(&e.kind)) {
        if let Some(c) = read_public(&e.id).and_then(|d| x509::Cert::parse(&d)) {
            out.push(c);
        }
    }
    out
}

fn smime_identity(id: &str) -> Option<keys::Identity> {
    let blob = keyring_load(id)?;
    keys::identity_from_pem(core::str::from_utf8(&blob).ok()?, "").ok()
}

fn smime_identities() -> Vec<keys::Identity> {
    entries()
        .iter()
        .filter(|e| e.kind == Kind::SmimeIdentity)
        .filter_map(|e| smime_identity(&e.id))
        .collect()
}

fn pgp_secret(id: &str) -> Option<&'static Vec<pgp_key::SecretCert>> {
    let s = store();
    if !s.secrets.iter().any(|(i, _)| i == id) {
        let blob = keyring_load(id)?;
        if blob.len() < 2 {
            return None;
        }
        let pl = u16::from_be_bytes([blob[0], blob[1]]) as usize;
        let pass = core::str::from_utf8(blob.get(2..2 + pl)?).ok()?;
        let sc = pgp_key::parse_secret_certs(&blob[2 + pl..], pass).ok()?;
        s.secrets.push((String::from(id), sc));
    }
    s.secrets.iter().find(|(i, _)| i == id).map(|(_, v)| v)
}

fn pgp_secrets() -> Vec<pgp_key::SecretCert> {
    let ids: Vec<String> = entries().iter().filter(|e| e.kind == Kind::PgpIdentity).map(|e| e.id.clone()).collect();
    let mut out = Vec::new();
    for id in ids {
        if let Some(v) = pgp_secret(&id) {
            for sc in v {
                out.push(pgp_key::SecretCert { cert: sc.cert.clone(), keys: sc.keys.clone() });
            }
        }
    }
    out
}

fn pgp_publics() -> Vec<pgp_key::Cert> {
    let mut out = Vec::new();
    for e in entries().iter().filter(|e| matches!(e.kind, Kind::PgpContact | Kind::PgpIdentity)) {
        if let Some(c) = read_public(&e.id).and_then(|d| pgp_key::parse_certs(&d).ok()) {
            out.extend(c);
        }
    }
    out
}

/// Whether the user has a signing identity for `proto` (`true` = OpenPGP).
pub(crate) fn has_identity(pgp: bool) -> bool {
    let k = if pgp { Kind::PgpIdentity } else { Kind::SmimeIdentity };
    entries().iter().any(|e| e.kind == k)
}

// ── Incoming ────────────────────────────────────────────────────────────────

fn digest_key(raw: &[u8]) -> String {
    codec::hex(&Hash::Sha256.digest(raw))
}

fn addr_of(raw: &[u8]) -> String {
    let (hb, _) = mime::split(raw);
    let h = mime::headers(hb);
    let from = mime::header(&h, "from").unwrap_or("");
    let a = match (from.rfind('<'), from.rfind('>')) {
        (Some(a), Some(b)) if a < b => &from[a + 1..b],
        _ => from,
    };
    a.trim().to_ascii_lowercase()
}

/// Examine a received message. Returns the message to display (decrypted if
/// necessary) and the notes about signatures and encryption.
pub(crate) fn open(raw: &[u8]) -> (Vec<u8>, Vec<Note>) {
    open_depth(raw, 0, &addr_of(raw))
}

fn open_depth(raw: &[u8], depth: u8, from: &str) -> (Vec<u8>, Vec<Note>) {
    let t = anyos_std::i18n::t;
    if depth > 3 {
        return (raw.to_vec(), Vec::new());
    }
    let kind = mime::classify(raw);
    if matches!(kind, mime::Protected::None) {
        return (raw.to_vec(), Vec::new());
    }
    let key = digest_key(raw);
    if depth == 0 {
        if let Some((_, d, n)) = store().cache.iter().find(|(k, _, _)| *k == key) {
            return (d.clone(), n.clone());
        }
    }
    let mut notes = Vec::new();
    let mut shown = raw.to_vec();
    match kind {
        mime::Protected::None => {}
        mime::Protected::SmimeSigned { signed, signature } => {
            smime_verify(&signature, Some(&signed), from, &mut notes);
        }
        mime::Protected::SmimeOpaque { der } => {
            if let Some(content) = smime_verify(&der, None, from, &mut notes) {
                shown = mime::replace_entity(raw, &content);
            }
        }
        mime::Protected::SmimeEncrypted { der } => {
            let ids = smime_identities();
            let pairs: Vec<(x509::Cert, libmailcrypt::rsa::RsaPrivate)> =
                ids.into_iter().map(|i| (i.cert, i.key)).collect();
            match cms::decrypt_enveloped(&der, &pairs) {
                Ok(inner) => {
                    notes.push(note(Level::Good, t("Encrypted message (S/MIME), decrypted.")));
                    let inner_msg = mime::replace_entity(raw, &inner);
                    let (d, n) = open_depth(&inner_msg, depth + 1, from);
                    notes.extend(n);
                    shown = d;
                }
                Err(e) => notes.push(note(Level::Bad, format!("{} {}", t("This S/MIME message cannot be decrypted:"), err_text(e)))),
            }
        }
        mime::Protected::PgpSigned { signed, signature } => {
            let certs = pgp_publics();
            match pgp::verify_detached(&signature, &signed, &certs) {
                Ok(sigs) => pgp_notes(&sigs, &mut notes),
                Err(e) => notes.push(note(Level::Bad, err_text(e))),
            }
        }
        mime::Protected::PgpEncrypted { data } => pgp_open(raw, &data, depth, from, &mut shown, &mut notes, false),
        mime::Protected::PgpInline { text } => {
            let (a, b) = (text.find("-----BEGIN PGP MESSAGE-----"), text.find("-----END PGP MESSAGE-----"));
            if let (Some(a), Some(b)) = (a, b) {
                let block = &text[a..b + "-----END PGP MESSAGE-----".len()];
                let bin = mime::armor_to_binary(block.as_bytes());
                pgp_open(raw, &bin, depth, from, &mut shown, &mut notes, true);
            }
        }
    }
    if depth == 0 {
        let c = &mut store().cache;
        if c.len() >= 8 {
            c.remove(0);
        }
        c.push((key, shown.clone(), notes.clone()));
    }
    (shown, notes)
}

fn pgp_open(raw: &[u8], data: &[u8], depth: u8, from: &str, shown: &mut Vec<u8>, notes: &mut Vec<Note>, inline: bool) {
    let t = anyos_std::i18n::t;
    let secrets = pgp_secrets();
    let publics = pgp_publics();
    match pgp::open_message(data, &secrets, &publics) {
        Ok(d) => {
            notes.push(note(Level::Good, t("Encrypted message (OpenPGP), decrypted.")));
            pgp_notes(&d.sigs, notes);
            if inline {
                // The decrypted data is the body text itself.
                let mut m = Vec::new();
                let (hb, _) = mime::split(raw);
                let mut head = String::from_utf8_lossy(hb).into_owned();
                head = strip_content_headers(&head);
                head.push_str("Content-Type: text/plain; charset=utf-8\r\n\r\n");
                m.extend_from_slice(head.as_bytes());
                m.extend_from_slice(&d.data);
                *shown = m;
            } else {
                let inner = mime::replace_entity(raw, &d.data);
                let (s, n) = open_depth(&inner, depth + 1, from);
                notes.extend(n);
                *shown = s;
            }
        }
        Err(e) => notes.push(note(Level::Bad, format!("{} {}", t("This OpenPGP message cannot be decrypted:"), err_text(e)))),
    }
}

fn strip_content_headers(h: &str) -> String {
    let mut out = String::new();
    let mut skip = false;
    for line in h.lines() {
        let cont = line.starts_with(' ') || line.starts_with('\t');
        if !cont {
            skip = line.to_ascii_lowercase().starts_with("content-");
        }
        if !skip && !line.is_empty() {
            out.push_str(line);
            out.push_str("\r\n");
        }
    }
    out
}

fn pgp_notes(sigs: &[pgp::SigCheck], notes: &mut Vec<Note>) {
    let t = anyos_std::i18n::t;
    for s in sigs {
        let who = s.signer.clone().unwrap_or_else(|| format!("{}", codec::hex(&s.key_id)));
        if !s.known {
            notes.push(note(Level::Warn, format!("{} {}", t("Signed (OpenPGP) with an unknown key:"), who)));
        } else if s.valid {
            notes.push(note(Level::Good, format!("{} {}", t("Valid OpenPGP signature from"), who)));
        } else {
            notes.push(note(Level::Bad, format!("{} {}", t("Invalid OpenPGP signature from"), who)));
        }
    }
}

/// Verify a CMS signature. Returns the signed content for opaque signatures.
fn smime_verify(p7: &[u8], detached: Option<&[u8]>, from: &str, notes: &mut Vec<Note>) -> Option<Vec<u8>> {
    use x509::Chain;
    let t = anyos_std::i18n::t;
    let mut trusted = x509_certs(&[Kind::TrustedCa]);
    let known = x509_certs(&[Kind::SmimeContact]);
    for id in smime_identities() {
        trusted.push(id.cert);
        trusted.extend(id.chain);
    }
    match cms::verify_signed(p7, detached, &known, &trusted, now()) {
        Err(e) => {
            notes.push(note(Level::Bad, format!("{} {}", t("S/MIME signature cannot be checked:"), err_text(e))));
            None
        }
        Ok(v) => {
            for s in &v.signers {
                let name = s.cert.as_ref().map(|c| c.subject.clone()).unwrap_or_default();
                if !s.valid {
                    notes.push(note(Level::Bad, format!("{} {} ({})", t("Invalid S/MIME signature from"), name, s.reason)));
                    continue;
                }
                let Some(c) = s.cert.as_ref() else { continue };
                let mismatch = !from.is_empty() && !c.has_email(from);
                match s.chain {
                    Chain::Trusted if !mismatch => {
                        notes.push(note(Level::Good, format!("{} {}", t("Valid S/MIME signature from"), name)))
                    }
                    Chain::Trusted => notes.push(note(
                        Level::Warn,
                        format!("{} {}", t("Signature is valid but the certificate does not belong to the sender:"), name),
                    )),
                    Chain::Untrusted => notes.push(note(
                        Level::Warn,
                        format!("{} {}", t("Valid S/MIME signature, but the certificate is not trusted:"), name),
                    )),
                    Chain::Expired => notes.push(note(
                        Level::Warn,
                        format!("{} {}", t("Valid S/MIME signature, but the certificate has expired:"), name),
                    )),
                    Chain::Broken => notes.push(note(
                        Level::Bad,
                        format!("{} {}", t("The certificate chain of the signer is broken:"), name),
                    )),
                }
                // Remember the signer's certificate for later replies.
                if matches!(s.chain, Chain::Trusted | Chain::Untrusted) && !mismatch {
                    let id = format!("sc-{}", c.fingerprint());
                    if !entries().iter().any(|e| e.id == id) {
                        add_cert(c, false);
                    }
                }
            }
            v.content
        }
    }
}

/// `parse_message` with signature checks and decryption; the notes land in
/// `FullMessage::security`.
pub(crate) fn parse_message(raw: &[u8]) -> FullMessage {
    let (shown, notes) = open(raw);
    let mut m = crate::mail::mime::parse_for_display(raw, &shown);
    m.security = notes
        .into_iter()
        .map(|n| crate::mail::message::SecurityNote { level: n.level as u8, text: n.text })
        .collect();
    m.attachments.retain(|a| {
        let n = a.filename.to_ascii_lowercase();
        n != "smime.p7s" && n != "signature.asc" && n != "smime.p7m"
    });
    m
}

// ── Outgoing ────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    None,
    Sign,
    Encrypt,
    SignEncrypt,
}

/// Sign and / or encrypt a composed message. `recipients` are all envelope
/// addresses, `from` the sender's address.
pub(crate) fn protect(raw: Vec<u8>, pgp_mode: bool, mode: Mode, from: &str, recipients: &[String]) -> Result<Vec<u8>, String> {
    if mode == Mode::None {
        return Ok(raw);
    }
    let t = anyos_std::i18n::t;
    let (sign, encrypt) = (matches!(mode, Mode::Sign | Mode::SignEncrypt), matches!(mode, Mode::Encrypt | Mode::SignEncrypt));
    let (envelope, entity) = mime::split_entity(&raw);
    let from = from.to_ascii_lowercase();
    let n = now();
    if !pgp_mode {
        let idents = smime_identities();
        let me = idents.iter().find(|i| i.cert.has_email(&from)).or_else(|| idents.first());
        let mut data = (envelope.clone(), entity);
        let mut out = None;
        if sign {
            let id = me.ok_or_else(|| String::from(t("No S/MIME identity is set up (Settings > Keys and certificates).")))?;
            let sig = cms::sign_detached(&data.1, &id.cert, &id.chain, &id.key, n, Hash::Sha256).map_err(err_text)?;
            let msg = mime::smime_signed(&data.0, &data.1, &sig, "sha-256");
            data = mime::split_entity(&msg);
            out = Some(msg);
        }
        if encrypt {
            let mut certs = Vec::new();
            let mut missing = Vec::new();
            let contacts = x509_certs(&[Kind::SmimeContact]);
            for r in recipients.iter().map(|r| r.to_ascii_lowercase()).chain(core::iter::once(from.clone())) {
                let found = contacts
                    .iter()
                    .chain(idents.iter().map(|i| &i.cert))
                    .find(|c| c.has_email(&r));
                match found {
                    Some(c) if !certs.iter().any(|x: &x509::Cert| x.der == c.der) => certs.push(c.clone()),
                    Some(_) => {}
                    None => missing.push(r),
                }
            }
            if !missing.is_empty() {
                return Err(format!("{} {}", t("No S/MIME certificate for:"), missing.join(", ")));
            }
            let der = cms::encrypt(&data.1, &certs, rng).map_err(err_text)?;
            return Ok(mime::smime_enveloped(&data.0, &der));
        }
        return Ok(out.unwrap_or(raw));
    }
    // OpenPGP
    let ids: Vec<String> = entries().iter().filter(|e| e.kind == Kind::PgpIdentity).map(|e| e.id.clone()).collect();
    let mut chosen: Option<pgp_key::SecretKey> = None;
    for id in &ids {
        if let Some(v) = pgp_secret(id) {
            for sc in v {
                if sc.cert.has_email(&from) || chosen.is_none() {
                    if let Some(k) = sc.signing_key(n as u32) {
                        chosen = Some(k.clone());
                    }
                }
            }
        }
    }
    if sign && chosen.is_none() {
        return Err(String::from(t("No OpenPGP key is set up (Settings > Keys and certificates).")));
    }
    if encrypt {
        let publics = pgp_publics();
        let mut rc: Vec<&pgp_key::Cert> = Vec::new();
        let mut missing = Vec::new();
        for r in recipients.iter().map(|r| r.to_ascii_lowercase()).chain(core::iter::once(from.clone())) {
            match publics.iter().find(|c| c.has_email(&r) && c.encryption_key(n as u32).is_some()) {
                Some(c) => {
                    if !rc.iter().any(|x| x.fingerprint_hex() == c.fingerprint_hex()) {
                        rc.push(c)
                    }
                }
                None => missing.push(r),
            }
        }
        if !missing.is_empty() {
            return Err(format!("{} {}", t("No OpenPGP key for:"), missing.join(", ")));
        }
        let signer = if sign { chosen.as_ref() } else { None };
        let enc = pgp::encrypt(&entity, &rc, signer, n as u32, rng).map_err(err_text)?;
        return Ok(mime::pgp_encrypted(&envelope, &codec::armor("MESSAGE", &enc)));
    }
    let key = chosen.ok_or_else(|| String::from(t("No OpenPGP key is set up (Settings > Keys and certificates).")))?;
    let sig = pgp::sign_data(&key, &entity, n as u32, true).map_err(err_text)?;
    Ok(mime::pgp_signed(&envelope, &entity, &codec::armor("SIGNATURE", &sig), "pgp-sha256"))
}

/// Forget cached results (after the key store changed).
pub(crate) fn clear_cache() {
    store().cache.clear();
}
