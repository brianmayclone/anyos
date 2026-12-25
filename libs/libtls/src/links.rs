//! Addresses inside a certificate: where the certificate of its issuer is and
//! where the list of revoked certificates is.

use crate::trust::fields;
use crate::x509::asn1::{parse_tlv, TlvIterator};
use alloc::{string::String, vec::Vec};

/// Where the certificate of the issuer can be fetched.
pub fn issuer(der: &[u8]) -> Vec<String> {
    const ACCESS: &[u8] = &[0x2b, 6, 1, 5, 5, 7, 1, 1];
    const ISSUER: &[u8] = &[0x2b, 6, 1, 5, 5, 7, 0x30, 2];
    let mut out = Vec::new();
    for entry in extension(der, ACCESS).into_iter().flat_map(TlvIterator::new) {
        let mut entry = TlvIterator::new(entry.value);
        if entry.next().is_some_and(|kind| kind.value == ISSUER) {
            out.extend(entry.next().and_then(|place| address(place.tag, place.value)));
        }
    }
    out
}

/// Where the authority lists the certificates that it revoked.
pub fn revoked(der: &[u8]) -> Vec<String> {
    const POINTS: &[u8] = &[0x55, 0x1d, 0x1f];
    let mut out = Vec::new();
    for point in extension(der, POINTS).into_iter().flat_map(TlvIterator::new) {
        // point > name of the point > full name > addresses
        let Some(name) = TlvIterator::new(point.value).next().filter(|part| part.tag == 0xa0) else { continue };
        let Some(full) = TlvIterator::new(name.value).next().filter(|part| part.tag == 0xa0) else { continue };
        out.extend(TlvIterator::new(full.value).filter_map(|place| address(place.tag, place.value)));
    }
    out
}

/// The certificate may issue others (basic constraints).
pub fn is_authority(der: &[u8]) -> bool {
    const CONSTRAINTS: &[u8] = &[0x55, 0x1d, 0x13];
    extension(der, CONSTRAINTS)
        .and_then(|data| TlvIterator::new(data).next())
        .is_some_and(|first| first.tag == 1 && first.value.iter().any(|&b| b != 0))
}

/// Only plain HTTP. These files carry signatures, and an encrypted
/// connection would need the check that is still running.
fn address(tag: u8, value: &[u8]) -> Option<String> {
    let text = core::str::from_utf8(value).ok().filter(|_| tag == 0x86)?;
    let good = text.len() <= 500 && text.bytes().all(|b| b.is_ascii_graphic());
    (good && text.get(..7)?.eq_ignore_ascii_case("http://")).then(|| text.into())
}

/// The entries of an extension.
fn extension<'a>(der: &'a [u8], id: &[u8]) -> Option<&'a [u8]> {
    let all = fields(der)?.skip(4).find(|part| part.tag == 0xa3)?;
    for one in TlvIterator::new(parse_tlv(all.value)?.value) {
        let mut parts = TlvIterator::new(one.value);
        if parts.next()?.value == id {
            let data = parts.find(|part| part.tag == 4)?;
            return Some(parse_tlv(data.value)?.value);
        }
    }
    None
}
