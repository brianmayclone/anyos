//! A server that knows none of the key shares in the first ClientHello asks
//! for another one (HelloRetryRequest, RFC 8446 section 4.1.4).

use super::extensions::{self, Offer};
use super::tls13::ClientShares;
use crate::cipher_suite::{CipherSuite, NamedGroup};
use crate::error::TlsError;
use alloc::vec::Vec;

const EXT_COOKIE: u16 = 44;
const EXT_KEY_SHARE: u16 = 51;
const MESSAGE_HASH: u8 = 254;
/// SHA-256 of "HelloRetryRequest", in place of the random of the server
const RANDOM: [u8; 32] = [
    0xcf, 0x21, 0xad, 0x74, 0xe5, 0x9a, 0x61, 0x11, 0xbe, 0x1d, 0x8c, 0x02, 0x1e, 0x65, 0xb8, 0x91,
    0xc2, 0xa2, 0x11, 0x16, 0x7a, 0xbb, 0x8c, 0x5e, 0x07, 0x9e, 0x09, 0xe2, 0xc8, 0xa8, 0x33, 0x9c,
];

pub(crate) fn is_retry(server_hello: &[u8]) -> bool {
    server_hello.get(6..38) == Some(&RANDOM[..])
}

/// What the server asks for
struct Request<'a> {
    group: Option<u16>,
    cookie: Option<&'a [u8]>,
}

fn parse(message: &[u8]) -> Option<Request<'_>> {
    // Header, version and random, then session id, suite and compression
    let session = usize::from(*message.get(38)?);
    let mut rest = message.get(39 + session + 3 + 2..)?;
    let mut request = Request { group: None, cookie: None };
    while let [a, b, c, d, tail @ ..] = rest {
        let length = usize::from(u16::from_be_bytes([*c, *d]));
        let data = tail.get(..length)?;
        match u16::from_be_bytes([*a, *b]) {
            EXT_KEY_SHARE => request.group = Some(u16::from_be_bytes(data.try_into().ok()?)),
            EXT_COOKIE => request.cookie = Some(data),
            _ => {}
        }
        rest = &tail[length..];
    }
    rest.is_empty().then_some(request)
}

/// The second ClientHello
pub(crate) fn client_hello(
    shares: &ClientShares,
    random: &[u8; 32],
    host: &str,
    retry: &[u8],
) -> Result<Vec<u8>, TlsError> {
    let request = parse(retry).ok_or(TlsError::UnexpectedMessage)?;
    let sent = [NamedGroup::X25519 as u16, NamedGroup::Secp256r1 as u16];
    let groups = match request.group {
        // Only a group that was offered and whose share was missing
        Some(group) if group == NamedGroup::Secp384r1 as u16 => alloc::vec![group],
        None if request.cookie.is_some() => sent.to_vec(),
        _ => return Err(TlsError::KeyExchangeFailed),
    };
    let mut keys = Vec::new();
    for group in groups {
        keys.push((group, shares.public(group)?));
    }
    Ok(extensions::client_hello(random, host, &Offer { keys: &keys, cookie: request.cookie }))
}

/// The messages so far as the later hashes see them. The first ClientHello
/// is replaced by its hash (RFC 8446 section 4.4.1).
pub(crate) fn transcript(suite: CipherSuite, first: &[u8], retry: &[u8], second: &[u8]) -> Vec<u8> {
    let hash = crate::connection::compute_hash(first, suite);
    let mut out = alloc::vec![MESSAGE_HASH, 0, 0, hash.len() as u8];
    for part in [&hash[..], retry, second] {
        out.extend_from_slice(part);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys() -> ClientShares {
        ClientShares::new(|buf| {
            buf.fill(1);
            buf.len() as u32
        })
        .unwrap()
    }

    fn message(extensions: &[u8]) -> Vec<u8> {
        let mut m = alloc::vec![2, 0, 0, 0, 3, 3];
        m.extend(RANDOM);
        m.extend([0, 0x13, 1, 0, 0, extensions.len() as u8]);
        m.extend(extensions);
        m
    }

    #[test]
    fn only_a_missing_share_or_a_cookie_is_worth_another_try() {
        let ask = |extensions: &[u8]| client_hello(&keys(), &[7; 32], "localhost", &message(extensions));
        assert!(is_retry(&message(&[])) && !is_retry(&[2; 60]) && !is_retry(&[2; 20]));
        assert!(ask(&[0, 51, 0, 2, 0, 0x18]).is_ok());
        // Already sent, never offered, nothing new, cut off
        for bad in [&[0, 51, 0, 2, 0, 0x1d][..], &[0, 51, 0, 2, 0, 0x17], &[0, 51, 0, 2, 0, 0x19], &[], &[0, 51, 0, 2, 0], &[0, 51, 0]] {
            assert!(ask(bad).is_err(), "{bad:?}");
        }
        let cookie = [0, 44, 0, 5, 0, 3, 9, 8, 7];
        let hello = ask(&cookie).unwrap();
        assert!(hello.windows(cookie.len()).any(|w| w == cookie));
    }
}
