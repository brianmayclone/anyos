//! RFC 3961 §5.3 and RFC 3962 AES256-CTS-HMAC-SHA1-96 (etype 18).
use super::*;
use aes::{
    cipher::{BlockCipherEncrypt, KeyInit},
    Aes256,
};
use cts::{CbcCs3, Decrypt, Encrypt, KeyIvInit};
use hmac::{Hmac, Mac};
use sha1::Sha1;
pub(super) type Key = Zeroizing<[u8; 32]>;

// RFC 3961 n-fold for the two fixed-length public derivation constants.
fn fold(input: &[u8]) -> [u8; 16] {
    let mut sum = 0u128;
    let bits = input.len() * 8;
    for block in 0..(if bits == 64 { 1 } else { 5 }) {
        let mut part = 0u128;
        for i in block * 128..(block + 1) * 128 {
            let j = (i + bits - (i / bits * 13) % bits) % bits;
            part = part << 1 | ((input[j / 8] >> (7 - j % 8)) & 1) as u128;
        }
        let (s, c) = sum.overflowing_add(part);
        sum = s + c as u128;
    }
    sum.to_be_bytes()
}
fn derive(k: &Key, label: &[u8]) -> Key {
    let aes = Aes256::new((&**k).into());
    let mut b = fold(label).into();
    let mut out = Key::default();
    for chunk in out.chunks_mut(16) {
        aes.encrypt_block(&mut b);
        chunk.copy_from_slice(&b);
    }
    zeroize::Zeroize::zeroize(&mut b[..]);
    out
}
pub(super) fn password_key(pass: &str, salt: &[u8], rounds: u32) -> Result<Key> {
    if !(4096..=1_000_000).contains(&rounds) {
        return Err("Kerberos-Iterationszahl nicht unterstützt");
    }
    let mut tmp = Key::default();
    pbkdf2::pbkdf2_hmac::<Sha1>(pass.as_bytes(), salt, rounds, &mut tmp[..]);
    Ok(derive(&tmp, b"kerberos"))
}
fn sub(k: &Key, usage: u8, label: u8) -> Key {
    derive(k, &[0, 0, 0, usage, label])
}
fn mac(k: &Key, p: &[u8]) -> [u8; 12] {
    let mut h = Hmac::<Sha1>::new_from_slice(&k[..]).unwrap();
    h.update(p);
    h.finalize().into_bytes()[..12].try_into().unwrap()
}
pub(super) fn checksum(k: &Key, usage: u8, p: &[u8]) -> [u8; 12] {
    mac(&sub(k, usage, 0x99), p)
}
fn cipher(k: &Key, usage: u8) -> CbcCs3<Aes256> {
    CbcCs3::new((&*sub(k, usage, 0xaa)).into(), &Default::default())
}
pub(super) fn seal(k: &Key, usage: u8, p: &[u8], rng: &mut impl Realm) -> Result<Vec<u8>> {
    let mut out = Zeroizing::new(vec![0; 16]);
    rng.random(&mut out)?;
    out.extend(p);
    let tag = mac(&sub(k, usage, 0x55), &out);
    cipher(k, usage).encrypt(&mut out).map_err(|_| INVALID)?;
    out.extend(tag);
    Ok(core::mem::take(&mut *out))
}
pub(super) fn open(k: &Key, usage: u8, p: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    if p.len() <= 28 {
        return Err(INVALID);
    }
    let (body, tag) = p.split_at(p.len() - 12);
    let mut plain = Zeroizing::new(body.to_vec());
    cipher(k, usage).decrypt(&mut plain).map_err(|_| INVALID)?;
    if !bool::from(mac(&sub(k, usage, 0x55), &plain).ct_eq(tag)) {
        return Err(BIND);
    }
    Ok(Zeroizing::new(plain[16..].to_vec()))
}
