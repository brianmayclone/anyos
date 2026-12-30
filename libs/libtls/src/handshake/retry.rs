//! A server that knows none of the key shares in the first ClientHello asks
//! for another one (HelloRetryRequest, RFC 8446 section 4.1.4).

use super::extensions::{self, Offer};
use super::tls13::ClientShares;
use crate::cipher_suite::{CipherSuite, NamedGroup};
use crate::error::TlsError;
use alloc::vec::Vec;

const EXT_SUPPORTED_VERSIONS: u16 = 43;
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
    /// With its inner length, as it goes back
    cookie: Option<&'a [u8]>,
}

/// Groups whose public keys are in the first ClientHello
pub(crate) const FIRST: [u16; 2] = [NamedGroup::X25519 as u16, NamedGroup::Secp256r1 as u16];

fn parse(message: &[u8]) -> Option<Request<'_>> {
    // Header, version and random, then session id, suite and compression
    let session = usize::from(*message.get(38)?);
    let (length, mut rest) = message.get(39 + session + 3..)?.split_first_chunk()?;
    if usize::from(u16::from_be_bytes(*length)) != rest.len() {
        return None;
    }
    let mut request = Request { group: None, cookie: None };
    let mut versions = false;
    while let [a, b, c, d, tail @ ..] = rest {
        let length = usize::from(u16::from_be_bytes([*c, *d]));
        let data = tail.get(..length)?;
        match u16::from_be_bytes([*a, *b]) {
            EXT_KEY_SHARE if request.group.is_none() => {
                request.group = Some(u16::from_be_bytes(data.try_into().ok()?));
            }
            EXT_COOKIE if request.cookie.is_none() => {
                let (inner, value) = data.split_first_chunk()?;
                if value.is_empty() || usize::from(u16::from_be_bytes(*inner)) != value.len() {
                    return None;
                }
                request.cookie = Some(data);
            }
            EXT_SUPPORTED_VERSIONS if !versions && data == [3, 4] => versions = true,
            // Twice, malformed, or nothing that belongs here
            _ => return None,
        }
        rest = &tail[length..];
    }
    (rest.is_empty() && versions).then_some(request)
}

/// The second ClientHello, and the groups whose public keys are in it
pub(crate) fn client_hello(
    shares: &ClientShares,
    random: &[u8; 32],
    host: &str,
    retry: &[u8],
) -> Result<(Vec<u8>, Vec<u16>), TlsError> {
    let request = parse(retry).ok_or(TlsError::UnexpectedMessage)?;
    let groups = match request.group {
        // Only a group that was offered and whose share was missing
        Some(group) if group == NamedGroup::Secp384r1 as u16 => alloc::vec![group],
        None if request.cookie.is_some() => FIRST.to_vec(),
        _ => return Err(TlsError::KeyExchangeFailed),
    };
    let mut keys = Vec::new();
    for group in &groups {
        keys.push((*group, shares.public(*group)?));
    }
    let hello = extensions::client_hello(random, host, &Offer { keys: &keys, cookie: request.cookie });
    Ok((hello, groups))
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

    const VERSION: [u8; 6] = [0, 43, 0, 2, 3, 4];

    fn message(extensions: &[u8]) -> Vec<u8> {
        let mut m = alloc::vec![2, 0, 0, 0, 3, 3];
        m.extend(RANDOM);
        m.extend([0, 0x13, 1, 0, 0, extensions.len() as u8]);
        m.extend(extensions);
        m
    }

    fn ask(extensions: &[u8]) -> Result<(Vec<u8>, Vec<u16>), TlsError> {
        client_hello(&keys(), &[7; 32], "localhost", &message(&[&VERSION, extensions].concat()))
    }

    #[test]
    fn only_a_missing_share_or_a_cookie_is_worth_another_try() {
        assert!(is_retry(&message(&[])) && !is_retry(&[2; 60]) && !is_retry(&[2; 20]));
        assert_eq!(ask(&[0, 51, 0, 2, 0, 0x18]).unwrap().1, [0x18]);
        // Already sent, never offered, nothing new
        for group in [0x1d, 0x17, 0x19] {
            assert!(ask(&[0, 51, 0, 2, 0, group]).is_err());
        }
        assert!(ask(&[]).is_err());
        let cookie = [0, 44, 0, 5, 0, 3, 9, 8, 7];
        let (hello, groups) = ask(&cookie).unwrap();
        assert!(hello.windows(cookie.len()).any(|w| w == cookie));
        assert_eq!(groups, FIRST);
        let both = [&[0, 51, 0, 2, 0, 0x18], &cookie[..]].concat();
        assert_eq!(ask(&both).unwrap().1, [0x18]);
    }

    #[test]
    fn the_server_takes_a_group_whose_key_it_got() {
        let (shares, group) = (keys(), NamedGroup::Secp384r1 as u16);
        let key = shares.public(group).unwrap();
        let mut hello = alloc::vec![2, 0, 0, 0, 3, 3];
        hello.extend([5; 32]);
        hello.extend([0, 0x13, 1, 0, 0, 6 + 8 + 97]);
        hello.extend(VERSION);
        hello.extend([0, 51, 0, 4 + 97, 0, 0x18, 0, 97]);
        hello.extend(key);
        // Offered, but without a key. Nothing more is read then.
        let result = crate::connection::do_tls13_continuation(0, &shares, &FIRST, &[], &hello, false);
        assert_eq!(result.err(), Some(TlsError::KeyExchangeFailed));
    }

    #[test]
    fn malformed_requests_are_refused() {
        let share = [0, 51, 0, 2, 0, 0x18];
        for bad in [
            &[0, 51, 0, 2, 0][..],
            &[0, 51, 0],
            &[0, 51, 0, 3, 0, 0x18, 0],
            &[&share[..], &share].concat(),
            &[&share[..], &VERSION].concat(),
            &[&share[..], &[0, 23, 0, 0]].concat(),
            // A cookie that is empty, or does not fill its extension
            &[0, 44, 0, 2, 0, 0],
            &[0, 44, 0, 0],
            &[0, 44, 0, 5, 0, 2, 9, 8, 7],
        ] {
            assert!(ask(bad).is_err(), "{bad:?}");
        }
        // Without a version, with another one or a longer field
        for version in [&[][..], &[0, 43, 0, 2, 3, 3], &[0, 43, 0, 3, 3, 4, 0], &[0, 43, 0, 1, 3]] {
            let retry = message(&[version, &share].concat());
            assert!(client_hello(&keys(), &[7; 32], "localhost", &retry).is_err(), "{version:?}");
        }
        // More behind the announced extensions
        let mut longer = message(&[&VERSION[..], &share].concat());
        longer.push(0);
        assert!(client_hello(&keys(), &[7; 32], "localhost", &longer).is_err());
    }
}
