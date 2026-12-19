//! MS-CSSP 2.2, 3.1.5. Only v5+ with bidirectional TLS public-key binding.
//! Invoked only inside an approved TLS session negotiated as PROTOCOL_HYBRID.
use crate::wire::{Link, Result};
use alloc::{vec, vec::Vec};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;
mod ntlm;
pub(crate) mod kerberos;
const BAD: &str = "Ungültige CredSSP-Antwort";
const DENIED: &str = "NLA-Anmeldung abgelehnt. Konto und Passwort prüfen.";
const BIND: &str = "CredSSP konnte die Serveridentität nicht bestätigen.";

fn der(tag: u8, p: &[u8]) -> Vec<u8> {
    let mut b = Vec::with_capacity(p.len() + 4);
    b.push(tag);
    match p.len() {
        0..=127 => b.push(p.len() as u8),
        128..=255 => b.extend([129, p.len() as u8]),
        n => {
            b.push(130);
            b.extend((n as u16).to_be_bytes());
        }
    }
    b.extend(p);
    b
}
fn explicit(tag: u8, p: &[u8]) -> Vec<u8> {
    der(0xa0 + tag, &Zeroizing::new(der(4, p)))
}
fn tlv<'a>(p: &mut &'a [u8], tag: u8) -> Result<&'a [u8]> {
    if p.first() != Some(&tag) {
        return Err(BAD);
    }
    let (n, i) = match *p.get(1).ok_or(BAD)? {
        n @ 0..=127 => (n as usize, 2),
        129 if p.get(2).is_some_and(|&n| n >= 128) => (p[2] as usize, 3),
        130 if p.len() >= 4 && p[2] != 0 => (u16::from_be_bytes([p[2], p[3]]) as usize, 4),
        _ => return Err(BAD),
    };
    let (body, next) = p.split_at_checked(i + n).ok_or(BAD)?;
    *p = next;
    Ok(&body[i..])
}
fn only(mut p: &[u8], tag: u8) -> Result<&[u8]> {
    let b = tlv(&mut p, tag)?;
    if !p.is_empty() {
        return Err(BAD);
    }
    Ok(b)
}
fn public_key(cert: &[u8]) -> Result<&[u8]> {
    let mut tbs = tlv(&mut only(cert, 48)?, 48)?;
    if tbs.first() == Some(&0xa0) {
        tlv(&mut tbs, 0xa0)?;
    }
    for tag in [2, 48, 48, 48, 48] {
        tlv(&mut tbs, tag)?;
    }
    let mut spki = tlv(&mut tbs, 48)?;
    tlv(&mut spki, 48)?;
    let bits = only(spki, 3)?;
    bits.strip_prefix(&[0])
        .filter(|s| !s.is_empty())
        .ok_or(BIND)
}
fn receive(io: &mut impl Link) -> Result<Vec<u8>> {
    let mut h = [0; 2];
    io.read(&mut h)?;
    if h[0] != 48 {
        return Err(BAD);
    }
    let n = match h[1] {
        x @ 1..=127 => x as usize,
        129 => {
            io.read(&mut h[..1])?;
            h[0] as usize
        }
        130 => {
            io.read(&mut h)?;
            u16::from_be_bytes(h) as usize
        }
        _ => return Err(BAD),
    };
    let mut buf = vec![0; n];
    io.read(&mut buf)?;
    Ok(buf)
}
fn reply(mut p: &[u8], field: u8) -> Result<&[u8]> {
    let ver = only(tlv(&mut p, 160)?, 2)?;
    if !matches!(ver, [5 | 6]) {
        return Err("CredSSP ab Version 5 erforderlich.");
    }
    let mut found = None;
    let mut last = 160;
    while let Some(&tag) = p.first() {
        if tag <= last || tag > 165 {
            return Err(BAD);
        }
        last = tag;
        let val = tlv(&mut p, tag)?;
        if tag == 164 && only(val, 2)?.iter().any(|&b| b != 0) {
            return Err(DENIED);
        }
        if tag == field {
            found = Some(val);
        }
    }
    let val = found.ok_or(BAD)?;
    if field == 161 {
        only(only(only(only(val, 48)?, 48)?, 160)?, 4)
    } else {
        only(val, 4)
    }
}
fn request(
    io: &mut impl Link,
    token: &[u8],
    proof: &[u8],
    nonce: &[u8],
    auth: &[u8],
) -> Result<()> {
    let mut p = vec![160, 3, 2, 1, 6];
    if !token.is_empty() {
        p.extend(der(161, &der(48, &der(48, &explicit(0, token)))))
    }
    if !auth.is_empty() {
        p.extend(explicit(2, auth))
    }
    if !proof.is_empty() {
        p.extend(explicit(3, proof));
        p.extend(explicit(5, nonce))
    }
    io.send(&Zeroizing::new(der(48, &p)))
}
fn utf16(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}
fn credentials(domain: &str, user: &str, password: &str) -> Zeroizing<Vec<u8>> {
    let mut fields = Zeroizing::new(Vec::new());
    for (tag, s) in [(0, domain), (1, user), (2, password)] {
        let field = Zeroizing::new(explicit(tag, &Zeroizing::new(utf16(s))));
        fields.extend_from_slice(&field);
    }
    let mut inner = Zeroizing::new(vec![160, 3, 2, 1, 1]);
    let pass = Zeroizing::new(der(48, &fields));
    inner.extend_from_slice(&Zeroizing::new(explicit(1, &pass)));
    Zeroizing::new(der(48, &inner))
}
pub fn authenticate(
    io: &mut impl Link,
    cert: &[u8],
    host: &str,
    account: &str,
    password: &str,
    random: &[u8; 56],
) -> Result<()> {
    let key = public_key(cert)?;
    let (domain, user) = account.split_once('\\').unwrap_or(("", account));
    if user.is_empty() {
        return Err(DENIED);
    }
    let first = ntlm::negotiate();
    request(io, &first, &[], &[], &[])?;
    let msg = receive(io)?;
    let challenge = reply(&msg, 161)?;
    let (auth, mut client, mut server) =
        ntlm::authenticate(challenge, domain, user, password, host, cert, random)?;
    let nonce = &random[..32];
    let binding = |direction: &[u8]| {
        Sha256::new()
            .chain_update(direction)
            .chain_update(nonce)
            .chain_update(key)
            .finalize()
    };
    let proof = client.seal(&binding(b"CredSSP Client-To-Server Binding Hash\0"));
    request(io, &auth, &proof, nonce, &[])?;
    let msg = receive(io)?;
    let proof = reply(&msg, 163)?;
    let expected = binding(b"CredSSP Server-To-Client Binding Hash\0");
    if !bool::from(server.seal(&expected).as_slice().ct_eq(proof)) {
        return Err(BIND);
    }
    let encrypted = client.seal(&credentials(domain, user, password));
    request(io, &[], &[], &[], &encrypted)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn version_and_explicit_failure_are_checked_before_delegation() {
        let mut p = vec![160, 3, 2, 1, 6];
        p.extend(explicit(3, &[1; 48]));
        assert_eq!(reply(&p, 163).unwrap(), &[1; 48]);
        for i in 0..p.len() {
            assert!(reply(&p[..i], 163).is_err());
        }
        p[4] = 4;
        assert!(reply(&p, 163).is_err());
        p[4] = 5;
        p.extend([164, 3, 2, 1, 5]);
        assert_eq!(reply(&p, 163), Err(DENIED));
    }

    #[test]
    fn strict_der_length_boundaries() {
        for n in [0, 1, 127, 128, 255, 256, 1024, 32768] {
            let bytes = vec![1; n];
            assert_eq!(only(&der(4, &bytes), 4).unwrap(), bytes);
        }
        for bad in [&[4, 128][..], &[4, 129, 1, 0], &[4, 130, 0, 0], &[4, 0, 0]] {
            assert!(only(bad, 4).is_err());
        }
    }

    #[test]
    fn password_fields_are_utf16_and_length_delimited() {
        let encoded = credentials("D", "user", "aä🙂");
        let mut seq = only(&encoded, 48).unwrap();
        assert_eq!(tlv(&mut seq, 160).unwrap(), [2, 1, 1]);
        let mut fields = only(only(only(seq, 161).unwrap(), 4).unwrap(), 48).unwrap();
        for (i, s) in ["D", "user", "aä🙂"].iter().enumerate() {
            assert_eq!(
                only(tlv(&mut fields, 160 + i as u8).unwrap(), 4).unwrap(),
                utf16(s)
            );
        }
        assert!(fields.is_empty());
    }
}
