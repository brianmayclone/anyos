//! Decides whether a server is who it claims to be: it has to hold the key of
//! its certificate, and the certificate has to lead to a known authority, be
//! valid today and name the server. The user can make an exception for one
//! certificate of one server, see [`ask`].

use crate::crypto::{rsa, sha256};
use crate::error::TlsError;
use crate::{links, system};
use crate::x509::{self, asn1};
use alloc::{format, string::String, vec::Vec};
use p256::ecdsa::signature::hazmat::PrehashVerifier;
use pki_types::{
    alg_id, AlgorithmIdentifier, CertificateDer, InvalidSignature, ServerName, SignatureVerificationAlgorithm,
    TrustAnchor, UnixTime,
};
use webpki::{
    BorrowedCertRevocationList, CertRevocationList, EndEntityCert, Error, ExpirationPolicy, KeyUsage,
    RevocationCheckDepth, RevocationOptionsBuilder, UnknownStatusPolicy,
};

// -- Signatures --

#[derive(Debug, Clone, Copy)]
enum Key {
    P256,
    P384,
    Rsa,
    RsaPss,
}

#[derive(Debug)]
struct Algorithm {
    key: Key,
    hash: rsa::HashAlgorithm,
    id: AlgorithmIdentifier,
}

impl SignatureVerificationAlgorithm for Algorithm {
    fn verify_signature(&self, key: &[u8], message: &[u8], signature: &[u8]) -> Result<(), InvalidSignature> {
        let digest = self.hash.hash(message);
        let good = match self.key {
            Key::P256 => p256::ecdsa::VerifyingKey::from_sec1_bytes(key)
                .and_then(|key| key.verify_prehash(&digest, &p256::ecdsa::Signature::from_der(signature)?))
                .is_ok(),
            Key::P384 => p384::ecdsa::VerifyingKey::from_sec1_bytes(key)
                .and_then(|key| key.verify_prehash(&digest, &p384::ecdsa::Signature::from_der(signature)?))
                .is_ok(),
            Key::Rsa | Key::RsaPss => {
                let Some(x509::PublicKey::Rsa(key)) = x509::parse_rsa_public_key(key) else {
                    return Err(InvalidSignature);
                };
                // Short keys are weak. Huge ones only cost time.
                if !(2048..=8192).contains(&key.n.bit_len()) || !(2..=33).contains(&key.e.bit_len()) {
                    return Err(InvalidSignature);
                }
                if matches!(self.key, Key::Rsa) {
                    rsa::verify_pkcs1_v15(&key, signature, &digest, self.hash)
                } else {
                    rsa::verify_pss(&key, signature, &digest, self.hash)
                }
            }
        };
        if good { Ok(()) } else { Err(InvalidSignature) }
    }

    fn public_key_alg_id(&self) -> AlgorithmIdentifier {
        match self.key {
            Key::P256 => alg_id::ECDSA_P256,
            Key::P384 => alg_id::ECDSA_P384,
            Key::Rsa | Key::RsaPss => alg_id::RSA_ENCRYPTION,
        }
    }

    fn signature_alg_id(&self) -> AlgorithmIdentifier {
        self.id
    }
}

macro_rules! algorithms {
    ($($name:ident = $key:ident, $hash:ident, $id:ident;)*) => {
        $(const $name: Algorithm =
            Algorithm { key: Key::$key, hash: rsa::HashAlgorithm::$hash, id: alg_id::$id };)*
    };
}

algorithms! {
    P256_SHA256 = P256, Sha256, ECDSA_SHA256;
    P256_SHA384 = P256, Sha384, ECDSA_SHA384;
    P384_SHA256 = P384, Sha256, ECDSA_SHA256;
    P384_SHA384 = P384, Sha384, ECDSA_SHA384;
    RSA_SHA256 = Rsa, Sha256, RSA_PKCS1_SHA256;
    RSA_SHA384 = Rsa, Sha384, RSA_PKCS1_SHA384;
    RSA_SHA512 = Rsa, Sha512, RSA_PKCS1_SHA512;
    PSS_SHA256 = RsaPss, Sha256, RSA_PSS_SHA256;
    PSS_SHA384 = RsaPss, Sha384, RSA_PSS_SHA384;
    PSS_SHA512 = RsaPss, Sha512, RSA_PSS_SHA512;
}

/// For the signatures between certificates.
static ALL: &[&dyn SignatureVerificationAlgorithm] = &[
    &P256_SHA256, &P256_SHA384, &P384_SHA256, &P384_SHA384, &RSA_SHA256, &RSA_SHA384, &RSA_SHA512, &PSS_SHA256,
    &PSS_SHA384, &PSS_SHA512,
];

/// What a scheme of the handshake allows. TLS 1.3 ties the hash to the curve
/// and has no PKCS #1 signatures.
fn of_scheme(scheme: u16, tls13: bool) -> &'static [&'static dyn SignatureVerificationAlgorithm] {
    match (scheme, tls13) {
        (0x0403, true) => &[&P256_SHA256],
        (0x0503, true) => &[&P384_SHA384],
        (0x0403, false) => &[&P256_SHA256, &P384_SHA256],
        (0x0503, false) => &[&P256_SHA384, &P384_SHA384],
        (0x0401, false) => &[&RSA_SHA256],
        (0x0501, false) => &[&RSA_SHA384],
        (0x0804, _) => &[&PSS_SHA256],
        (0x0805, _) => &[&PSS_SHA384],
        _ => &[],
    }
}

/// The certificates of a stored chain, the one of the server first.
fn certificates(chain: &[u8]) -> Vec<CertificateDer<'_>> {
    let mut out = Vec::new();
    let mut rest = chain;
    while let Some((length, tail)) = rest.split_first_chunk::<4>() {
        let length = u32::from_le_bytes(*length) as usize;
        let Some(der) = tail.get(..length) else { break };
        out.push(CertificateDer::from(der));
        rest = &tail[length..];
    }
    out
}

/// The server signed `message` with the key of its certificate. Without this
/// proof anybody could show a copy of the certificate.
pub(crate) fn verify_handshake(
    chain: &[u8],
    scheme: u16,
    message: &[u8],
    signature: &[u8],
    tls13: bool,
) -> Result<(), TlsError> {
    let certificates = certificates(chain);
    let leaf = certificates.first().ok_or(TlsError::CertificateError)?;
    let (id, key) = public_key(leaf).ok_or(TlsError::CertificateError)?;
    of_scheme(scheme, tls13)
        .iter()
        .find(|algorithm| {
            algorithm.public_key_alg_id().as_ref() == id
                && algorithm.verify_signature(key, message, signature).is_ok()
        })
        .map(|_| ())
        .ok_or(TlsError::SignatureVerifyFailed)
}

/// Algorithm and key of a certificate. Old devices still have version 1.
fn public_key(der: &[u8]) -> Option<(&[u8], &[u8])> {
    let mut parts = fields(der)?;
    let info = parts.nth(3)?;
    let mut info = asn1::TlvIterator::new(info.value);
    let (id, key) = (info.next()?, info.next()?);
    let key = key.value.strip_prefix(&[0]).filter(|_| key.tag == asn1::TAG_BIT_STRING)?;
    Some((id.value, key))
}

/// The parts of a certificate from its issuer on.
pub(crate) fn fields(der: &[u8]) -> Option<asn1::TlvIterator<'_>> {
    let cert = asn1::parse_tlv(der)?;
    let body = asn1::TlvIterator::new(cert.value).next()?;
    let mut parts = asn1::TlvIterator::new(body.value);
    if parts.next()?.tag == asn1::TAG_CONTEXT_0 {
        parts.next()?;
    }
    parts.next()?;
    Some(parts)
}

/// What the server signs in TLS 1.3 (RFC 8446, 4.4.3).
pub(crate) fn tls13_signed(transcript_hash: &[u8]) -> Vec<u8> {
    let mut out = alloc::vec![b' '; 64];
    out.extend_from_slice(b"TLS 1.3, server CertificateVerify\0");
    out.extend_from_slice(transcript_hash);
    out
}

// -- The chain --

/// What was found beyond the chain that the server sent.
#[derive(Default)]
struct Extra {
    /// Authorities that the user added.
    anchors: Vec<TrustAnchor<'static>>,
    /// Certificates that the server should have sent.
    missing: Vec<CertificateDer<'static>>,
    /// Lists of revoked certificates.
    revoked: Vec<Vec<u8>>,
}

fn check(chain: &[u8], host: &str, now: u64, extra: &Extra) -> Result<(), TlsError> {
    let mut certificates = certificates(chain);
    certificates.extend(extra.missing.iter().cloned());
    let (leaf, between) = certificates.split_first().ok_or(TlsError::CertificateError)?;
    let own = Details::of(leaf).is_some_and(|d| d.own);
    let unknown = if own { TlsError::SelfSigned } else { TlsError::UnknownIssuer };
    let kind = |error: Error| match error {
        Error::CertExpired { .. } => TlsError::CertificateExpired,
        Error::CertNotValidYet { .. } => TlsError::CertificateNotYetValid,
        Error::CertNotValidForName(_) => TlsError::WrongName,
        Error::UnknownIssuer | Error::CaUsedAsEndEntity => unknown,
        Error::CertRevoked => TlsError::Revoked,
        _ => TlsError::CertificateError,
    };
    // No authority issues certificates in a form that cannot be read here.
    let cert = EndEntityCert::try_from(leaf).map_err(|_| unknown)?;
    let name = ServerName::try_from(host.trim_end_matches('.')).map_err(|_| TlsError::WrongName)?;
    let known = &crate::roots().anchors;
    let windows = crate::windows_root::anchor();
    let anchors: Vec<_> = known.iter().chain(&windows).chain(&extra.anchors).cloned().collect();
    let time = UnixTime::since_unix_epoch(core::time::Duration::from_secs(now));
    let lists: Vec<_> = extra
        .revoked
        .iter()
        .filter_map(|list| BorrowedCertRevocationList::from_der(list).ok())
        .map(CertRevocationList::from)
        .collect();
    let lists: Vec<_> = lists.iter().collect();
    // Without a list nobody knows. An old list still names the revoked ones.
    let options = RevocationOptionsBuilder::new(&lists).ok().map(|options| {
        options
            .with_depth(RevocationCheckDepth::Chain)
            .with_status_policy(UnknownStatusPolicy::Allow)
            .with_expiration_policy(ExpirationPolicy::Ignore)
            .build()
    });
    cert.verify_for_usage(ALL, &anchors, between, time, KeyUsage::server_auth(), options, None).map_err(kind)?;
    cert.verify_is_valid_for_subject_name(&name).map_err(kind)
}

/// Check a chain and get what it needs: first the authorities of the user,
/// then certificates that the server left out, then what was revoked.
fn complete(chain: &[u8], host: &str, now: u64) -> Result<(), TlsError> {
    let mut extra = Extra { anchors: extra_roots(), ..Extra::default() };
    let unknown = |result: &Result<(), TlsError>| {
        matches!(result, Err(TlsError::UnknownIssuer | TlsError::SelfSigned))
    };
    let mut result = check(chain, host, now, &extra);
    if unknown(&result) {
        extra.anchors.extend(system::own_roots().iter().filter_map(|der| anchor(der)));
        if !extra.anchors.is_empty() {
            result = check(chain, host, now, &extra);
        }
    }
    if unknown(&result) {
        extra.missing = missing(&certificates(chain));
        if !extra.missing.is_empty() {
            result = check(chain, host, now, &extra);
        }
    }
    result?;
    let fingerprint = sha256::sha256(chain);
    if crate::not_revoked_lately(&fingerprint, now) {
        return Ok(());
    }
    let mut all_known = true;
    for certificate in certificates(chain).iter().chain(&extra.missing).take(4) {
        // Each address leads to the same list.
        if let Some(url) = links::revoked(certificate).first() {
            match system::fetch("LIST", url, LIST_WAIT) {
                Some(list) => extra.revoked.push(list),
                None => all_known = false,
            }
        }
    }
    if !extra.revoked.is_empty() {
        // A damaged list says nothing. Only a clear answer counts.
        if check(chain, host, now, &extra) == Err(TlsError::Revoked) {
            return Err(TlsError::Revoked);
        }
    }
    crate::remember_not_revoked(fingerprint, now + if all_known { 3600 } else { 60 });
    Ok(())
}

/// How long a connection waits for a file, in milliseconds. The service goes
/// on loading, so the next connection finds it.
const LIST_WAIT: u32 = 2500;
const CERTIFICATE_WAIT: u32 = 6000;

/// Follow the addresses of the issuers until the chain has no gap.
fn missing(sent: &[CertificateDer<'_>]) -> Vec<CertificateDer<'static>> {
    let mut found: Vec<CertificateDer<'static>> = Vec::new();
    let Some(mut last) = sent.first().map(|leaf| leaf.to_vec()) else { return found };
    for _ in 0..8 {
        let Some((issuer, subject)) = names(&last) else { break };
        if issuer == subject {
            break;
        }
        let known = sent.iter().chain(&found).find(|der| names(der).is_some_and(|(_, name)| name == issuer));
        if let Some(known) = known {
            last = known.to_vec();
            continue;
        }
        if found.len() == 3 {
            break;
        }
        let next = links::issuer(&last).iter().take(2).find_map(|url| system::fetch("CERT", url, CERTIFICATE_WAIT));
        let Some(next) = next.filter(|der| names(der).is_some_and(|(_, name)| name == issuer)) else { break };
        found.push(CertificateDer::from(next.clone()));
        last = next;
    }
    found
}

/// Issuer and subject as they are written.
fn names(der: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let mut parts = fields(der)?;
    let issuer = parts.next()?.value.to_vec();
    Some((issuer, parts.nth(1)?.value.to_vec()))
}

pub(crate) fn anchor(der: &[u8]) -> Option<TrustAnchor<'static>> {
    webpki::anchor_from_trusted_cert(&CertificateDer::from(der)).ok().map(|anchor| anchor.to_owned())
}

// -- Authorities that the user adds --

/// What Settings shows before the user adds an authority.
#[derive(Debug)]
pub struct Authority {
    pub name: String,
    pub sha256: String,
    pub from: u64,
    pub to: u64,
    pub der: Vec<u8>,
}

/// Read a file with a certificate, as DER or PEM. None if it is unreadable or
/// not the certificate of an authority.
pub fn authority(file: &[u8]) -> Option<Authority> {
    let der = match core::str::from_utf8(file).ok().and_then(from_pem) {
        Some(der) => der,
        None => file.to_vec(),
    };
    let whole = asn1::parse_tlv(&der)?.total_len == der.len();
    if !whole || der.len() > 8000 || !links::is_authority(&der) {
        return None;
    }
    anchor(&der)?;
    let details = Details::of(&der)?;
    Some(Authority {
        name: plain(&details.subject),
        sha256: hex(&sha256::sha256(&der)),
        from: details.from,
        to: details.to,
        der,
    })
}

/// The first certificate of a PEM file.
fn from_pem(text: &str) -> Option<Vec<u8>> {
    let (_, rest) = text.split_once("-----BEGIN CERTIFICATE-----")?;
    let (body, _) = rest.split_once("-----END CERTIFICATE-----")?;
    let mut out = Vec::new();
    let (mut bits, mut count) = (0u32, 0);
    for c in body.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=') {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    Some(out)
}

/// The key was proven before. Now decide about the certificate itself.
pub(crate) fn verify(chain: &[u8], host: &str) -> Result<(), TlsError> {
    let Err(error) = complete(chain, host, system::now()) else { return Ok(()) };
    if !may_be_trusted(-(error as i32)) {
        return Err(error);
    }
    let certificates = certificates(chain);
    let leaf = certificates.first().ok_or(TlsError::CertificateError)?;
    let fingerprint = hex(&sha256::sha256(leaf));
    if system::trusted(host, &fingerprint) {
        return Ok(());
    }
    let details = Details::of(leaf).unwrap_or_default();
    let question = format!(
        "{}\x1f{}\x1f{}\x1f{}\x1f{}\x1f{}\x1f{}",
        plain(host), error as u32, fingerprint, plain(&details.subject), plain(&details.issuer), details.from, details.to
    );
    crate::remember_question(host, question);
    Err(error)
}

/// The same check for a TLS library other than this one. `certificates` is
/// what the server sent, as DER, its own first. The library itself has to
/// check that the server owns the key. 0 or an error like `connect`.
pub fn check_server(certificates: &[&[u8]], host: &str) -> i32 {
    let mut chain = Vec::new();
    for der in certificates {
        chain.extend((der.len() as u32).to_le_bytes());
        chain.extend_from_slice(der);
    }
    verify(&chain, host).map_or_else(|error| -(error as i32), |()| 0)
}

/// Whether the user may make an exception for this result of `connect`. A
/// server that cannot prove its key never gets one.
pub fn may_be_trusted(code: i32) -> bool {
    (16..=20).contains(&-code)
}

/// Why `connect` failed, for people to read.
pub fn reason(code: i32) -> &'static str {
    match -code {
        2 | 3 => "the connection was lost",
        9 => "the certificate of the server cannot be used",
        10 => "the server could not prove that the certificate is its own",
        16 => "the certificate of the server has expired",
        17 => "the certificate of the server is not valid yet, or the clock is wrong",
        18 => "the certificate belongs to another server",
        19 => "no known authority stands behind the certificate of the server",
        20 => "the server issued its certificate itself",
        21 => "the certificate of the server was revoked",
        _ => "no secure connection could be agreed",
    }
}

/// Ask the user about the certificate that `connect` just refused. Waits for
/// the answer, so call it from a worker. After `true`, connect again.
pub fn ask(host: &str) -> bool {
    crate::question(host).is_some_and(|question| system::ask(&question))
}

/// Like `ask`, for a library that does not know whether somebody wants this
/// connection: only an app with windows asks, and only once for each server.
pub fn ask_from_app(host: &str) -> bool {
    system::is_app() && crate::first_question(host) && ask(host)
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

/// Text of a stranger, short and without control characters.
fn plain(text: &str) -> String {
    text.chars().filter(|c| !is_hidden(*c)).take(200).collect()
}

/// Characters that are not visible or turn the direction of the text, so a
/// name could look like another one.
fn is_hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
}

// -- What the user gets to see --

#[derive(Default)]
struct Details {
    subject: String,
    issuer: String,
    from: u64,
    to: u64,
    /// The certificate names itself as its issuer.
    own: bool,
}

impl Details {
    fn of(der: &[u8]) -> Option<Self> {
        let mut parts = fields(der)?;
        let (issuer, validity, subject) = (parts.next()?, parts.next()?, parts.next()?);
        let mut times = asn1::TlvIterator::new(validity.value);
        let (from, to) = (times.next()?, times.next()?);
        Some(Self {
            subject: common_name(subject.value),
            issuer: common_name(issuer.value),
            from: seconds(from.value)?,
            to: seconds(to.value)?,
            own: subject.value == issuer.value,
        })
    }
}

/// The common name, else the organization.
pub(crate) fn common_name(name: &[u8]) -> String {
    let mut found = [None, None];
    for set in asn1::TlvIterator::new(name) {
        for pair in asn1::TlvIterator::new(set.value) {
            let mut pair = asn1::TlvIterator::new(pair.value);
            let (Some(id), Some(value)) = (pair.next(), pair.next()) else { continue };
            let slot = match id.value {
                [0x55, 4, 3] => 0,
                [0x55, 4, 10] => 1,
                _ => continue,
            };
            found[slot] = Some(String::from_utf8_lossy(value.value).into_owned());
        }
    }
    let [common, organization] = found;
    common.or(organization).unwrap_or_default()
}

/// UTCTime has two digits for the year, GeneralizedTime four.
fn seconds(text: &[u8]) -> Option<u64> {
    let text = text.strip_suffix(b"Z")?;
    let split = text.len().checked_sub(10)?;
    if !text.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let number = |digits: &[u8]| digits.iter().fold(0u64, |n, d| n * 10 + u64::from(d - b'0'));
    let (year, rest) = text.split_at(split);
    let year = match year.len() {
        2 if number(year) < 50 => 2000 + number(year),
        2 => 1900 + number(year),
        4 => number(year),
        _ => return None,
    };
    let field = |at: usize| number(&rest[at..at + 2]);
    if year < 1970 || !(1..=12).contains(&field(0)) || field(2) == 0 {
        return None;
    }
    Some(system::days(year, field(0), field(2)) * 86400 + field(4) * 3600 + field(6) * 60 + field(8))
}

// -- Authorities of a test --

#[cfg(target_os = "none")]
fn extra_roots() -> Vec<TrustAnchor<'static>> {
    Vec::new()
}

#[cfg(not(target_os = "none"))]
mod test_roots {
    extern crate std;
    use super::*;
    static ROOTS: std::sync::Mutex<Vec<TrustAnchor<'static>>> = std::sync::Mutex::new(Vec::new());

    /// Tests on the development computer bring their own authority. This does
    /// not exist in anyOS.
    pub fn trust_root_for_tests(der: &[u8]) -> bool {
        let der = CertificateDer::from(der);
        let Ok(anchor) = webpki::anchor_from_trusted_cert(&der) else { return false };
        ROOTS.lock().unwrap().push(anchor.to_owned());
        true
    }

    pub(super) fn extra_roots() -> Vec<TrustAnchor<'static>> {
        ROOTS.lock().unwrap().clone()
    }
}
#[cfg(not(target_os = "none"))]
use test_roots::extra_roots;
#[cfg(not(target_os = "none"))]
pub use test_roots::trust_root_for_tests;
