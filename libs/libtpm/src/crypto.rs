//! Hashes, key derivation and encryption with the algorithm chosen at run time.
use crate::codes::{alg, rc, Rc};
use alloc::{vec, vec::Vec};
use core::convert::Infallible;
use hmac::{digest::KeyInit, Hmac, Mac};
use rand_core::{TryCryptoRng, TryRng};
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha384, Sha512};

pub(crate) const HASHES: [u16; 4] = [alg::SHA1, alg::SHA256, alg::SHA384, alg::SHA512];

/// Size of a digest, or 0 for something that is no hash.
pub(crate) fn digest_size(hash: u16) -> usize {
    match hash {
        alg::SHA1 => 20,
        alg::SHA256 => 32,
        alg::SHA384 => 48,
        alg::SHA512 => 64,
        _ => 0,
    }
}

pub(crate) fn check_hash(hash: u16) -> Rc<u16> {
    if digest_size(hash) == 0 { Err(rc::HASH) } else { Ok(hash) }
}

/// A hash that takes its data in pieces.
#[derive(Clone)]
pub(crate) enum Hasher {
    Sha1(Sha1),
    Sha256(Sha256),
    Sha384(Sha384),
    Sha512(Sha512),
}

impl Hasher {
    pub fn new(hash: u16) -> Rc<Self> {
        Ok(match hash {
            alg::SHA1 => Self::Sha1(Sha1::new()),
            alg::SHA256 => Self::Sha256(Sha256::new()),
            alg::SHA384 => Self::Sha384(Sha384::new()),
            alg::SHA512 => Self::Sha512(Sha512::new()),
            _ => return Err(rc::HASH),
        })
    }

    pub fn update(&mut self, data: &[u8]) {
        match self {
            Self::Sha1(h) => h.update(data),
            Self::Sha256(h) => h.update(data),
            Self::Sha384(h) => h.update(data),
            Self::Sha512(h) => h.update(data),
        }
    }

    pub fn finish(self) -> Vec<u8> {
        match self {
            Self::Sha1(h) => h.finalize().to_vec(),
            Self::Sha256(h) => h.finalize().to_vec(),
            Self::Sha384(h) => h.finalize().to_vec(),
            Self::Sha512(h) => h.finalize().to_vec(),
        }
    }
}

/// The digest of all parts in a row. Empty for an unknown algorithm.
pub(crate) fn hash(hash: u16, parts: &[&[u8]]) -> Vec<u8> {
    let Ok(mut hasher) = Hasher::new(hash) else { return Vec::new() };
    parts.iter().for_each(|part| hasher.update(part));
    hasher.finish()
}

fn mac<M: Mac + KeyInit>(key: &[u8], parts: &[&[u8]]) -> Vec<u8> {
    let Ok(mut mac) = <M as KeyInit>::new_from_slice(key) else { return Vec::new() };
    parts.iter().for_each(|part| mac.update(part));
    mac.finalize().into_bytes().to_vec()
}

pub(crate) fn hmac(hash: u16, key: &[u8], parts: &[&[u8]]) -> Vec<u8> {
    match hash {
        alg::SHA1 => mac::<Hmac<Sha1>>(key, parts),
        alg::SHA256 => mac::<Hmac<Sha256>>(key, parts),
        alg::SHA384 => mac::<Hmac<Sha384>>(key, parts),
        alg::SHA512 => mac::<Hmac<Sha512>>(key, parts),
        _ => Vec::new(),
    }
}

/// Compare without telling by the time where the difference is.
pub(crate) fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |sum, (x, y)| sum | (x ^ y)) == 0
}

/// Repeats `block` with a counter until there are enough bits.
fn stretch(bits: usize, block: impl Fn(&[u8]) -> Vec<u8>) -> Vec<u8> {
    let bytes = bits.div_ceil(8);
    let mut out = Vec::with_capacity(bytes + 64);
    let mut counter = 1u32;
    while out.len() < bytes {
        let part = block(&counter.to_be_bytes());
        if part.is_empty() {
            return vec![0; bytes];
        }
        out.extend_from_slice(&part);
        counter += 1;
    }
    out.truncate(bytes);
    if bits % 8 != 0 {
        out[0] &= (1 << (bits % 8)) - 1;
    }
    out
}

/// Key derivation with an HMAC, part 1, 11.4.10.2.
pub(crate) fn kdfa(alg: u16, key: &[u8], label: &str, u: &[u8], v: &[u8], bits: usize) -> Vec<u8> {
    let size = (bits as u32).to_be_bytes();
    stretch(bits, |i| hmac(alg, key, &[i, label.as_bytes(), &[0], u, v, &size]))
}

/// Key derivation from a point of an elliptic curve, part 1, 11.4.10.3.
pub(crate) fn kdfe(alg: u16, z: &[u8], label: &str, u: &[u8], v: &[u8], bits: usize) -> Vec<u8> {
    stretch(bits, |i| hash(alg, &[i, z, label.as_bytes(), &[0], u, v]))
}

/// AES in CFB mode. The size of the key selects the variant.
pub(crate) fn cfb(encrypt: bool, key: &[u8], iv: &[u8], data: &mut [u8]) -> Rc<()> {
    use cfb_mode::cipher::KeyIvInit;
    macro_rules! run {
        ($aes:ty) => {
            if encrypt {
                cfb_mode::Encryptor::<$aes>::new_from_slices(key, iv).map_err(|_| rc::SIZE)?.encrypt(data)
            } else {
                cfb_mode::Decryptor::<$aes>::new_from_slices(key, iv).map_err(|_| rc::SIZE)?.decrypt(data)
            }
        };
    }
    match key.len() {
        16 => run!(aes::Aes128),
        24 => run!(aes::Aes192),
        32 => run!(aes::Aes256),
        _ => return Err(rc::SYMMETRIC),
    }
    Ok(())
}

/// Random numbers that only depend on a secret. The same secret gives the same
/// key again, which is how primary keys come back after a restart.
pub(crate) struct Drbg {
    secret: Vec<u8>,
    counter: u64,
    rest: Vec<u8>,
}

impl Drbg {
    pub fn new(secret: Vec<u8>) -> Self {
        Self { secret, counter: 0, rest: Vec::new() }
    }

    pub fn take(&mut self, count: usize) -> Vec<u8> {
        while self.rest.len() < count {
            let block = hmac(alg::SHA512, &self.secret, &[&self.counter.to_be_bytes()]);
            self.rest.extend_from_slice(&block);
            self.counter += 1;
        }
        let rest = self.rest.split_off(count);
        core::mem::replace(&mut self.rest, rest)
    }
}

impl TryRng for Drbg {
    type Error = Infallible;
    fn try_next_u32(&mut self) -> Result<u32, Infallible> {
        Ok(self.take(4).iter().fold(0, |value, byte| value << 8 | *byte as u32))
    }
    fn try_next_u64(&mut self) -> Result<u64, Infallible> {
        Ok(self.take(8).iter().fold(0, |value, byte| value << 8 | *byte as u64))
    }
    fn try_fill_bytes(&mut self, out: &mut [u8]) -> Result<(), Infallible> {
        out.copy_from_slice(&self.take(out.len()));
        Ok(())
    }
}
impl TryCryptoRng for Drbg {}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(text: &str) -> Vec<u8> {
        (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap()).collect()
    }

    #[test]
    fn known_answers() {
        assert_eq!(hash(alg::SHA1, &[b"a", b"bc"]), hex("a9993e364706816aba3e25717850c26c9cd0d89d"));
        assert_eq!(
            hmac(alg::SHA256, b"Jefe", &[b"what do ya want ", b"for nothing?"]),
            hex("5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843")
        );
        // NIST SP 800-38A, F.3.13
        let mut data = hex("6bc1bee22e409f96e93d7e117393172a");
        let key = hex("2b7e151628aed2a6abf7158809cf4f3c");
        let iv = hex("000102030405060708090a0b0c0d0e0f");
        cfb(true, &key, &iv, &mut data).unwrap();
        assert_eq!(data, hex("3b3fd92eb72dad20333449f8e83cfb4a"));
        cfb(false, &key, &iv, &mut data).unwrap();
        assert_eq!(data, hex("6bc1bee22e409f96e93d7e117393172a"));
        assert!(cfb(true, &key[..5], &iv, &mut data).is_err());
    }

    #[test]
    fn derived_values_have_the_wanted_size() {
        assert_eq!(kdfa(alg::SHA256, b"k", "CFB", b"u", b"v", 256 + 128).len(), 48);
        assert!(kdfe(alg::SHA256, b"z", "X", b"u", b"v", 521)[0] < 2);
        let (mut a, mut b) = (Drbg::new(vec![1]), Drbg::new(vec![1]));
        assert_eq!(a.take(100), [b.take(30), b.take(70)].concat());
        assert_ne!(a.take(8), Drbg::new(vec![2]).take(8));
    }
}
