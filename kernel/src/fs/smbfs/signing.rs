//! MS-NLMP NTLMv2 for explicit SMB2 logons only. No NTLMv1, guest
//! fallback or delegation. The caller requires message signing on both ends.
use super::{to_utf16le as utf16, FsError};
use alloc::{format, vec, vec::Vec};
use hmac::{Hmac, KeyInit, Mac};
use md4::{Digest, Md4};
use md5::Md5;
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;
type Result<T> = core::result::Result<T, FsError>;
const BAD: FsError = FsError::PermissionDenied;
// Extended security with the session base key, no application-layer sealing.
const FLAGS: u32 = 0xa288_8215;
const REQUIRED: u32 = 0x2088_0211;
pub(super) type Key = Zeroizing<[u8; 16]>;
const VERSION: [u8; 8] = [10, 0, 0x65, 0x4a, 0, 0, 0, 15];
fn mac(key: &[u8], parts: &[&[u8]]) -> Zeroizing<[u8; 16]> {
    let mut m = Hmac::<Md5>::new_from_slice(key).unwrap();
    for p in parts {
        m.update(p)
    }
    Zeroizing::new(m.finalize().into_bytes().into())
}
pub(super) fn negotiate() -> Vec<u8> {
    let mut t = b"NTLMSSP\0\x01\0\0\0".to_vec();
    t.extend(FLAGS.to_le_bytes());
    t.resize(32, 0);
    t.extend(VERSION);
    t
}
fn number(p: &[u8], i: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(
        p.get(i..i + 4).ok_or(BAD)?.try_into().unwrap(),
    ))
}
fn pair(dst: &mut Vec<u8>, kind: u16, value: &[u8]) {
    dst.extend(kind.to_le_bytes());
    dst.extend((value.len() as u16).to_le_bytes());
    dst.extend(value);
}
fn target_info(challenge: &[u8], host: &str) -> Result<([u8; 8], Vec<u8>)> {
    let len = number(challenge, 40)? as u16 as usize;
    let offset = number(challenge, 44)? as usize;
    if !(48..=challenge.len()).contains(&offset) || len > 8192 {
        return Err(BAD);
    }
    let mut info = challenge.get(offset..offset + len).ok_or(BAD)?;
    let mut timestamp = None;
    let mut flags = 2u32;
    let mut av = Vec::new();
    loop {
        let header = number(info, 0)?;
        let n = (header >> 16) as usize;
        let kind = header as u16;
        let val = info.get(4..4 + n).ok_or(BAD)?;
        info = &info[4 + n..];
        match kind {
            0 if n == 0 && info.is_empty() => break,
            0 => return Err(BAD),
            6 if n == 4 => flags |= number(val, 0)?,
            6 => return Err(BAD),
            7 => {
                if timestamp.is_some() {
                    return Err(BAD);
                }
                timestamp = Some(val.try_into().map_err(|_| BAD)?);
                pair(&mut av, 7, val)
            }
            9 | 10 => (),
            _ => pair(&mut av, kind, val),
        }
    }
    pair(&mut av, 6, &flags.to_le_bytes());
    pair(&mut av, 9, &utf16(&format!("cifs/{host}")));
    pair(&mut av, 0, &[]);
    Ok((timestamp.ok_or(BAD)?, av))
}
pub(super) fn authenticate(
    challenge: &[u8],
    domain: &str,
    user: &str,
    password: &str,
    host: &str,
) -> Result<(Zeroizing<Vec<u8>>, Key)> {
    let mut random = [0; 8];
    if crate::crypto::random::fill_from_rng(&mut random) != random.len() {
        return Err(BAD);
    }
    if !challenge.starts_with(b"NTLMSSP\0\x02\0\0\0") {
        return Err(BAD);
    }
    let flags = number(challenge, 20)? & FLAGS;
    if flags & REQUIRED != REQUIRED {
        return Err(BAD);
    }
    let (time, av) = target_info(challenge, host)?;
    let mut blob = vec![1, 1, 0, 0, 0, 0, 0, 0];
    blob.extend(time);
    blob.extend(random);
    blob.extend([0; 4]);
    blob.extend(av);
    blob.extend([0; 4]);
    let password = Zeroizing::new(utf16(password));
    let hash: Zeroizing<[u8; 16]> = Zeroizing::new(Md4::digest(&*password).into());
    let domain = utf16(domain);
    let response_key = mac(&hash[..], &[&utf16(&user.to_uppercase()), &domain]);
    let proof = mac(&response_key[..], &[&challenge[24..32], &blob]);
    let base = mac(&response_key[..], &[&proof[..]]);
    let response = Zeroizing::new([&proof[..], &blob].concat());
    let mut msg = Zeroizing::new(Vec::with_capacity(
        128 + response.len() + domain.len() + user.len() * 2,
    ));
    msg.extend(b"NTLMSSP\0\x03\0\0\0");
    msg.resize(60, 0);
    msg.extend(flags.to_le_bytes());
    msg.extend(VERSION);
    msg.resize(88, 0);
    let name = utf16(user);
    for (i, p) in [&[0; 24][..], &response, &domain, &name, &[][..], &[][..]]
        .iter()
        .enumerate()
    {
        let pos = 12 + i * 8;
        let n = (p.len() as u16).to_le_bytes();
        let off = (msg.len() as u32).to_le_bytes();
        msg[pos..pos + 2].copy_from_slice(&n);
        msg[pos + 2..pos + 4].copy_from_slice(&n);
        msg[pos + 4..pos + 8].copy_from_slice(&off);
        msg.extend_from_slice(p);
    }
    let mic = mac(&base[..], &[&negotiate(), challenge, &msg]);
    msg[72..88].copy_from_slice(&mic[..]);
    Ok((msg, base))
}
fn signature(key: &Key, packet: &[u8]) -> [u8; 16] {
    let mut message = Zeroizing::new(packet.to_vec());
    message[48..64].fill(0);
    crate::crypto::hmac::hmac_sha256(&key[..], &message)[..16].try_into().unwrap()
}
pub(super) fn sign(key: &Key, packet: &mut [u8]) {
    packet[16] |= 8;
    let value = signature(key, packet);
    packet[48..64].copy_from_slice(&value);
}
pub(super) fn verify(key: &Key, packet: &[u8]) -> bool {
    packet.len() >= 64
        && packet[16] & 8 != 0
        && bool::from(signature(key, packet).ct_eq(&packet[48..64]))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signatures_cover_header_and_body() {
        let key = Key::new([42; 16]);
        let mut frame = [0; 96];
        sign(&key, &mut frame);
        assert!(verify(&key, &frame));
        for i in [0, 16, 48, 64, 95] {
            let mut changed = frame;
            changed[i] ^= 1;
            assert!(!verify(&key, &changed));
        }
        assert!(!verify(&key, &frame[..63]));
    }
}
