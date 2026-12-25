//! TLS 1.2 client handshake (RFC 5246) and its record protection.
//!
//! Ephemeral elliptic curve suites with AEAD ciphers only: AES-GCM (RFC 5288,
//! RFC 5289) and ChaCha20-Poly1305 (RFC 7905). The master secret is bound to
//! the handshake when the server supports it (RFC 7627).

use super::extensions;
use super::tls13::ClientShares;
use crate::cipher_suite::CipherSuite;
use crate::connection::{aead_decrypt, aead_encrypt, recv_record, send_all};
use crate::crypto::{hmac, sha256, sha384};
use crate::error::TlsError;
use crate::record::ContentType;
use alloc::vec::Vec;

const HELLO_REQUEST: u8 = 0;
const NEW_SESSION_TICKET: u8 = 4;
const CERTIFICATE: u8 = 11;
const SERVER_KEY_EXCHANGE: u8 = 12;
const CERTIFICATE_REQUEST: u8 = 13;
const SERVER_HELLO_DONE: u8 = 14;
const CLIENT_KEY_EXCHANGE: u8 = 16;
const FINISHED: u8 = 20;
const CERTIFICATE_STATUS: u8 = 22;

/// Far above any real certificate chain.
pub(crate) const MAX_MESSAGE: usize = 256 * 1024;

pub(crate) struct Tls12Handshake {
    pub peer_certificate: Vec<u8>,
    pub peer_chain: Vec<u8>,
    pub client_key: Vec<u8>,
    pub client_iv: Vec<u8>,
    pub server_key: Vec<u8>,
    pub server_iv: Vec<u8>,
    /// Plaintext that followed the server's Finished in the same flight.
    /// Both sides have protected one record so far.
    pub next_seq: u64,
}

/// Handshake messages out of plaintext records. A record may carry several
/// messages, and a message may span records.
struct Messages {
    fd: u32,
    pending: Vec<u8>,
}

impl Messages {
    fn next(&mut self) -> Result<Vec<u8>, TlsError> {
        loop {
            if let Some(length) = message_length(&self.pending) {
                if length > MAX_MESSAGE {
                    return Err(TlsError::RecordOverflow);
                }
                if self.pending.len() >= length {
                    let rest = self.pending.split_off(length);
                    let message = core::mem::replace(&mut self.pending, rest);
                    if message[0] == HELLO_REQUEST {
                        continue;
                    }
                    return Ok(message);
                }
            }
            let (content_type, body) = recv_record(self.fd)?;
            if content_type == ContentType::Alert as u8 {
                return Err(TlsError::AlertReceived);
            }
            if content_type != ContentType::Handshake as u8 || body.is_empty() {
                return Err(TlsError::UnexpectedMessage);
            }
            self.pending.extend_from_slice(&body);
        }
    }
}

/// Header and body of the message at the start of `data`.
pub(crate) fn message_length(data: &[u8]) -> Option<usize> {
    let header = data.get(1..4)?;
    Some(4 + (usize::from(header[0]) << 16 | usize::from(header[1]) << 8 | usize::from(header[2])))
}

/// Continue after a ServerHello that selected TLS 1.2. `flight` starts with
/// the ServerHello and may already hold the messages behind it.
pub(crate) fn continue_handshake(
    fd: u32,
    shares: &ClientShares,
    client_hello: &[u8],
    flight: Vec<u8>,
    suite: CipherSuite,
    verify: bool,
) -> Result<Tls12Handshake, TlsError> {
    if !CipherSuite::TLS12_SUITES.contains(&suite) {
        return Err(TlsError::NoCipherSuite);
    }
    let mut messages = Messages { fd, pending: flight };
    let server_hello = messages.next()?;
    // A server that knows TLS 1.3 marks its random if somebody forced it down.
    if verify && random_of(&server_hello)?.ends_with(b"DOWNGRD\x01") {
        return Err(TlsError::HandshakeFailed);
    }
    let bound = extensions::server_binds_master_secret(&server_hello);
    let mut transcript = Vec::with_capacity(8192);
    transcript.extend_from_slice(client_hello);
    transcript.extend_from_slice(&server_hello);

    let mut certificate = Vec::new();
    let mut secret = None;
    let mut wants_certificate = false;
    loop {
        let message = messages.next()?;
        transcript.extend_from_slice(&message);
        match message[0] {
            CERTIFICATE if certificate.is_empty() => certificate = message,
            CERTIFICATE_STATUS => {}
            SERVER_KEY_EXCHANGE if !certificate.is_empty() && secret.is_none() => {
                let (group, point) = server_share(&message)?;
                if verify {
                    let (params, rest) = message[4..].split_at(4 + point.len());
                    let (scheme, signature) = signature(rest)?;
                    let signed = [random_of(client_hello)?, random_of(&server_hello)?, params].concat();
                    let chain = crate::peer_certificate::chain(&certificate, false);
                    crate::trust::verify_handshake(&chain, scheme, &signed, signature, false)?;
                }
                secret = Some((group, shares.agree(group, point)?));
            }
            CERTIFICATE_REQUEST => wants_certificate = true,
            SERVER_HELLO_DONE => break,
            _ => return Err(TlsError::UnexpectedMessage),
        }
    }
    let (group, secret) = secret.ok_or(TlsError::UnexpectedMessage)?;

    if wants_certificate {
        // We have none. The server decides whether it goes on.
        let message = handshake_message(CERTIFICATE, &[0, 0, 0]);
        transcript.extend_from_slice(&message);
        send_all(fd, &plain_record(ContentType::Handshake, &message))?;
    }
    let public = shares.public(group)?;
    let mut body = Vec::with_capacity(1 + public.len());
    body.push(public.len() as u8);
    body.extend_from_slice(&public);
    let message = handshake_message(CLIENT_KEY_EXCHANGE, &body);
    transcript.extend_from_slice(&message);

    let (client_random, server_random) = (random_of(client_hello)?, random_of(&server_hello)?);
    let mut master = [0u8; 48];
    if bound {
        prf(suite, &secret, b"extended master secret", &[&hash(suite, &transcript)], &mut master);
    } else {
        prf(suite, &secret, b"master secret", &[client_random, server_random], &mut master);
    }

    let (key_len, iv_len) = (suite.key_len(), implicit_iv_len(suite));
    let mut block = alloc::vec![0u8; 2 * (key_len + iv_len)];
    prf(suite, &master, b"key expansion", &[server_random, client_random], &mut block);
    let (keys, ivs) = block.split_at(2 * key_len);
    let (client_key, server_key) = keys.split_at(key_len);
    let (client_iv, server_iv) = ivs.split_at(iv_len);

    let finished = |label: &[u8], transcript: &[u8]| {
        let mut verify_data = [0u8; 12];
        prf(suite, &master, label, &[&hash(suite, transcript)], &mut verify_data);
        handshake_message(FINISHED, &verify_data)
    };
    let client_finished = finished(b"client finished", &transcript);
    transcript.extend_from_slice(&client_finished);
    let mut out = plain_record(ContentType::Handshake, &message);
    out.extend_from_slice(&plain_record(ContentType::ChangeCipherSpec, &[1]));
    out.extend_from_slice(&protect(
        suite, client_key, client_iv, 0, ContentType::Handshake as u8, &client_finished,
    ));
    send_all(fd, &out)?;

    // A ticket is still sent in the clear and belongs to the transcript.
    loop {
        if !messages.pending.is_empty() {
            let message = messages.next()?;
            if message[0] != NEW_SESSION_TICKET {
                return Err(TlsError::UnexpectedMessage);
            }
            transcript.extend_from_slice(&message);
            continue;
        }
        let (content_type, body) = recv_record(fd)?;
        match content_type {
            t if t == ContentType::Handshake as u8 => messages.pending = body,
            t if t == ContentType::ChangeCipherSpec as u8 => break,
            t if t == ContentType::Alert as u8 => return Err(TlsError::AlertReceived),
            _ => return Err(TlsError::UnexpectedMessage),
        }
    }
    let (content_type, body) = recv_record(fd)?;
    let message = unprotect(suite, server_key, server_iv, 0, content_type, &body)?;
    let expected = finished(b"server finished", &transcript);
    if content_type != ContentType::Handshake as u8 || !same_bytes(&message, &expected) {
        return Err(TlsError::HandshakeFailed);
    }

    Ok(Tls12Handshake {
        peer_certificate: crate::peer_certificate::leaf(&certificate, false),
        peer_chain: crate::peer_certificate::chain(&certificate, false),
        client_key: client_key.to_vec(),
        client_iv: client_iv.to_vec(),
        server_key: server_key.to_vec(),
        server_iv: server_iv.to_vec(),
        next_seq: 1,
    })
}

// -- Record protection --

fn is_chacha(suite: CipherSuite) -> bool {
    matches!(
        suite,
        CipherSuite::EcdheRsaChacha20Poly1305Sha256 | CipherSuite::EcdheEcdsaChacha20Poly1305Sha256
    )
}

/// AES-GCM sends half of the nonce in every record, ChaCha20 none of it.
fn implicit_iv_len(suite: CipherSuite) -> usize {
    if is_chacha(suite) { 12 } else { 4 }
}

fn chacha_nonce(iv: &[u8], seq: u64) -> [u8; 12] {
    let mut nonce = [0u8; 12];
    nonce.copy_from_slice(iv);
    for (byte, seq) in nonce[4..].iter_mut().zip(seq.to_be_bytes()) {
        *byte ^= seq;
    }
    nonce
}

fn gcm_nonce(iv: &[u8], explicit: &[u8]) -> [u8; 12] {
    let mut nonce = [0u8; 12];
    nonce[..4].copy_from_slice(iv);
    nonce[4..].copy_from_slice(explicit);
    nonce
}

fn additional_data(seq: u64, content_type: u8, length: usize) -> [u8; 13] {
    let mut data = [0u8; 13];
    data[..8].copy_from_slice(&seq.to_be_bytes());
    data[8..11].copy_from_slice(&[content_type, 3, 3]);
    data[11..].copy_from_slice(&(length as u16).to_be_bytes());
    data
}

/// A complete protected record including its header.
pub(crate) fn protect(
    suite: CipherSuite,
    key: &[u8],
    iv: &[u8],
    seq: u64,
    content_type: u8,
    plaintext: &[u8],
) -> Vec<u8> {
    let explicit = seq.to_be_bytes();
    let (nonce, explicit) = if is_chacha(suite) {
        (chacha_nonce(iv, seq), &explicit[..0])
    } else {
        (gcm_nonce(iv, &explicit), &explicit[..])
    };
    let mut data = plaintext.to_vec();
    let mut tag = [0u8; 16];
    let aad = additional_data(seq, content_type, plaintext.len());
    aead_encrypt(suite, key, &nonce, &aad, &mut data, &mut tag);
    let length = explicit.len() + data.len() + tag.len();
    let mut record = Vec::with_capacity(5 + length);
    record.extend_from_slice(&[content_type, 3, 3]);
    record.extend_from_slice(&(length as u16).to_be_bytes());
    record.extend_from_slice(explicit);
    record.extend_from_slice(&data);
    record.extend_from_slice(&tag);
    record
}

/// The plaintext of a record body.
pub(crate) fn unprotect(
    suite: CipherSuite,
    key: &[u8],
    iv: &[u8],
    seq: u64,
    content_type: u8,
    body: &[u8],
) -> Result<Vec<u8>, TlsError> {
    let explicit_len = if is_chacha(suite) { 0 } else { 8 };
    if body.len() < explicit_len + 16 {
        return Err(TlsError::DecryptionFailed);
    }
    let (explicit, sealed) = body.split_at(explicit_len);
    let (data, tag) = sealed.split_at(sealed.len() - 16);
    let nonce = if is_chacha(suite) { chacha_nonce(iv, seq) } else { gcm_nonce(iv, explicit) };
    let aad = additional_data(seq, content_type, data.len());
    let mut data = data.to_vec();
    let tag = tag.try_into().map_err(|_| TlsError::DecryptionFailed)?;
    if !aead_decrypt(suite, key, &nonce, &aad, &mut data, tag)? {
        return Err(TlsError::DecryptionFailed);
    }
    Ok(data)
}

// -- Key derivation (RFC 5246 section 5) --

fn hash(suite: CipherSuite, data: &[u8]) -> Vec<u8> {
    if suite.hash_len() == 48 { sha384::sha384(data).to_vec() } else { sha256::sha256(data).to_vec() }
}

fn mac(suite: CipherSuite, key: &[u8], data: &[u8]) -> Vec<u8> {
    if suite.hash_len() == 48 {
        hmac::hmac_sha384(key, data).to_vec()
    } else {
        hmac::hmac_sha256(key, data).to_vec()
    }
}

fn prf(suite: CipherSuite, secret: &[u8], label: &[u8], seeds: &[&[u8]], output: &mut [u8]) {
    let mut seed = label.to_vec();
    seeds.iter().for_each(|part| seed.extend_from_slice(part));
    let mut a = mac(suite, secret, &seed);
    for chunk in output.chunks_mut(suite.hash_len()) {
        let mut input = a.clone();
        input.extend_from_slice(&seed);
        chunk.copy_from_slice(&mac(suite, secret, &input)[..chunk.len()]);
        a = mac(suite, secret, &a);
    }
}

// -- Messages --

fn random_of(hello: &[u8]) -> Result<&[u8], TlsError> {
    hello.get(6..38).ok_or(TlsError::UnexpectedMessage)
}

/// Curve and public key of a ServerKeyExchange.
fn server_share(message: &[u8]) -> Result<(u16, &[u8]), TlsError> {
    const NAMED_CURVE: u8 = 3;
    match message.get(4..) {
        Some([NAMED_CURVE, high, low, length, rest @ ..]) => rest
            .get(..usize::from(*length))
            .map(|point| (u16::from_be_bytes([*high, *low]), point))
            .ok_or(TlsError::KeyExchangeFailed),
        _ => Err(TlsError::KeyExchangeFailed),
    }
}

/// A signature with its scheme, as both versions of TLS send it.
pub(crate) fn signature(data: &[u8]) -> Result<(u16, &[u8]), TlsError> {
    match data {
        [s0, s1, l0, l1, rest @ ..] if rest.len() == usize::from(u16::from_be_bytes([*l0, *l1])) => {
            Ok((u16::from_be_bytes([*s0, *s1]), rest))
        }
        _ => Err(TlsError::UnexpectedMessage),
    }
}

fn handshake_message(kind: u8, body: &[u8]) -> Vec<u8> {
    let length = (body.len() as u32).to_be_bytes();
    let mut message = Vec::with_capacity(4 + body.len());
    message.extend_from_slice(&[kind, length[1], length[2], length[3]]);
    message.extend_from_slice(body);
    message
}

fn plain_record(content_type: ContentType, body: &[u8]) -> Vec<u8> {
    let mut record = Vec::with_capacity(5 + body.len());
    record.extend_from_slice(&[content_type as u8, 3, 3]);
    record.extend_from_slice(&(body.len() as u16).to_be_bytes());
    record.extend_from_slice(body);
    record
}

/// Comparison without an early exit.
pub(crate) fn same_bytes(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |diff, (a, b)| diff | (a ^ b)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prf_matches_the_published_vector() {
        // P_SHA256 test vector from the IETF TLS working group.
        let secret = [
            0x9b, 0xbe, 0x43, 0x6b, 0xa9, 0x40, 0xf0, 0x17, 0xb1, 0x76, 0x52, 0x84, 0x9a, 0x71, 0xdb, 0x35,
        ];
        let seed = [
            0xa0, 0xba, 0x9f, 0x93, 0x6c, 0xda, 0x31, 0x18, 0x27, 0xa6, 0xf7, 0x96, 0xff, 0xd5, 0x19, 0x8c,
        ];
        let mut out = [0u8; 100];
        prf(CipherSuite::EcdheRsaAes128GcmSha256, &secret, b"test label", &[&seed], &mut out);
        assert_eq!(out[..8], [0xe3, 0xf2, 0x29, 0xba, 0x72, 0x7b, 0xe1, 0x7b]);
        assert_eq!(out[96..], [0x87, 0x34, 0x7b, 0x66]);
    }

    #[test]
    fn records_survive_a_round_trip_and_reject_changes() {
        for &suite in CipherSuite::TLS12_SUITES {
            let (key, iv) = (alloc::vec![7; suite.key_len()], alloc::vec![9; implicit_iv_len(suite)]);
            let mut record = protect(suite, &key, &iv, 5, 23, b"hello");
            assert_eq!(unprotect(suite, &key, &iv, 5, 23, &record[5..]).unwrap(), b"hello");
            assert!(unprotect(suite, &key, &iv, 6, 23, &record[5..]).is_err());
            assert!(unprotect(suite, &key, &iv, 5, 22, &record[5..]).is_err());
            *record.last_mut().unwrap() ^= 1;
            assert!(unprotect(suite, &key, &iv, 5, 23, &record[5..]).is_err());
            assert!(unprotect(suite, &key, &iv, 5, 23, &[0; 10]).is_err());
        }
    }

    #[test]
    fn malformed_key_exchange_is_refused() {
        assert!(server_share(&[12, 0, 0, 0]).is_err());
        assert!(server_share(&[12, 0, 0, 4, 3, 0, 23, 65]).is_err());
        assert!(server_share(&[12, 0, 0, 5, 1, 0, 23, 1, 4]).is_err());
        assert_eq!(server_share(&[12, 0, 0, 5, 3, 0, 23, 1, 4]).unwrap(), (23, &[4u8][..]));
    }
}
