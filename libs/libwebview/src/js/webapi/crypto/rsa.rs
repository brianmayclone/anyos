//! RSA: OAEP, PSS and the older signatures of PKCS #1 (RFC 8017).
//!
//! Keys are kept in the form of PKCS #1, private and public ones alike.
use crate::js::window::fill_random;
use alloc::vec::Vec;
use libmailcrypt::asn1::{integer_small, integer_u, null, octets, oid, parse, seq, tlv, uint_bytes, Der};
use rsa::rand_core::{TryCryptoRng, TryRng};
use rsa::traits::{PrivateKeyParts, PublicKeyParts};
use rsa::{BoxedUint, Oaep, Pkcs1v15Sign, PrivateKey, Pss, PublicKey};

const RSA: &str = "1.2.840.113549.1.1.1";
/// Longer keys would keep a page busy for minutes.
const LONGEST: u32 = 8192;

struct Random;

#[derive(Debug)]
struct NoRandom;

impl core::fmt::Display for NoRandom {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("no random numbers")
    }
}

impl core::error::Error for NoRandom {}

impl TryRng for Random {
    type Error = NoRandom;

    fn try_next_u32(&mut self) -> Result<u32, NoRandom> {
        let mut bytes = [0; 4];
        self.try_fill_bytes(&mut bytes).map(|()| u32::from_le_bytes(bytes))
    }

    fn try_next_u64(&mut self) -> Result<u64, NoRandom> {
        let mut bytes = [0; 8];
        self.try_fill_bytes(&mut bytes).map(|()| u64::from_le_bytes(bytes))
    }

    fn try_fill_bytes(&mut self, out: &mut [u8]) -> Result<(), NoRandom> {
        if fill_random(out) { Ok(()) } else { Err(NoRandom) }
    }
}

impl TryCryptoRng for Random {}

fn number(bytes: &[u8]) -> Option<BoxedUint> {
    let bytes = uint_bytes(bytes);
    BoxedUint::from_be_slice(bytes, bytes.len().max(1) as u32 * 8).ok()
}

/// The numbers of a key.
fn numbers(key: &[u8]) -> Option<Vec<Vec<u8>>> {
    let key = parse(key)?;
    (key.tag == 0x30).then(|| key.children().iter().map(|part| uint_bytes(part.value).to_vec()).collect())
}

/// Number `at` of a key, without zeros in front.
pub(super) fn part(key: &[u8], at: usize) -> Option<Vec<u8>> {
    numbers(key)?.get(at).cloned()
}

fn public(key: &[u8]) -> Option<PublicKey> {
    let parts = numbers(key)?;
    let [n, e] = &parts[..] else { return None };
    PublicKey::new_with_size_limits(number(n)?, number(e)?, 1024..=LONGEST as usize).ok()
}

fn private(key: &[u8]) -> Option<PrivateKey> {
    let parts = numbers(key)?;
    let [_, n, e, d, p, q, ..] = &parts[..] else { return None };
    private_from(n, e, d, p, q)
}

fn private_from(n: &[u8], e: &[u8], d: &[u8], p: &[u8], q: &[u8]) -> Option<PrivateKey> {
    let modulus = number(n)?;
    let bits = modulus.bits_precision();
    if !(1024..=LONGEST).contains(&bits) {
        return None;
    }
    let wide = |bytes: &[u8]| BoxedUint::from_be_slice(uint_bytes(bytes), bits).ok();
    PrivateKey::from_components(modulus, number(e)?, wide(d)?, alloc::vec![wide(p)?, wide(q)?]).ok()
}

fn write_public(key: &PublicKey) -> Vec<u8> {
    seq(&[&integer_u(&key.n_bytes()), &integer_u(&key.e_bytes())])
}

fn write_private(key: &PrivateKey) -> Option<Vec<u8>> {
    let int = |value: &BoxedUint| integer_u(uint_bytes(&value.to_be_bytes()));
    let [p, q] = key.primes() else { return None };
    Some(seq(&[
        &integer_small(0), &integer_u(&key.n_bytes()), &integer_u(&key.e_bytes()), &int(key.d()), &int(p), &int(q),
        &int(key.dp()?), &int(key.dq()?), &int(&key.crt_coefficient()?),
    ]))
}

pub(super) fn generate(bits: u32, exponent: &[u8]) -> Option<Vec<u8>> {
    if !(1024..=LONGEST).contains(&bits) || bits % 8 != 0 {
        return None;
    }
    write_private(&PrivateKey::new_with_exp(&mut Random, bits as usize, number(exponent)?).ok()?)
}

pub(super) fn public_of(key: &[u8]) -> Option<Vec<u8>> {
    Some(write_public(private(key)?.as_public_key()))
}

/// Whether the key is one of RSA.
fn is_rsa(algorithm: &Der) -> bool {
    algorithm.children().first().is_some_and(|name| name.tag == 6 && tlv(6, name.value) == oid(RSA))
}

/// Reads a key from `spki` or `pkcs8`.
pub(super) fn read(form: &str, data: &[u8]) -> Option<Vec<u8>> {
    let parts = parse(data)?.children();
    match (form, &parts[..]) {
        ("spki", [algorithm, key]) if is_rsa(algorithm) && key.tag == 3 && key.value.first() == Some(&0) =>
            Some(write_public(&public(&key.value[1..])?)),
        ("pkcs8", [_, algorithm, key, ..]) if is_rsa(algorithm) && key.tag == 4 => write_private(&private(key.value)?),
        _ => None,
    }
}

pub(super) fn write(form: &str, key: &[u8]) -> Option<Vec<u8>> {
    let algorithm = seq(&[&oid(RSA), &null()]);
    Some(match form {
        "spki" => {
            let bits: Vec<u8> = core::iter::once(0).chain(key.iter().copied()).collect();
            seq(&[&algorithm, &tlv(3, &bits)])
        }
        _ => seq(&[&integer_small(0), &algorithm, &octets(key)]),
    })
}

/// Puts a key together from `n`, `e` and for a private one `d`, `p` and `q`.
pub(super) fn build(parts: &[Vec<u8>]) -> Option<Vec<u8>> {
    match parts {
        [n, e] => Some(write_public(&public(&seq(&[&integer_u(n), &integer_u(e)]))?)),
        [n, e, d, p, q] => write_private(&private_from(n, e, d, p, q)?),
        _ => None,
    }
}

/// Uses the hash function called `$name` as the type `$hash`.
macro_rules! with_hash {
    ($name:expr, $hash:ident => $work:expr) => {
        match $name {
            "SHA-1" => { type $hash = sha1::Sha1; $work }
            "SHA-256" => { type $hash = sha2::Sha256; $work }
            "SHA-384" => { type $hash = sha2::Sha384; $work }
            "SHA-512" => { type $hash = sha2::Sha512; $work }
            _ => return None,
        }
    };
}

pub(super) fn encrypt(hash: &str, key: &[u8], data: &[u8], label: Vec<u8>) -> Option<Vec<u8>> {
    let key = public(key)?;
    with_hash!(hash, Hash => key.encrypt(&mut Random, Oaep::<Hash>::new_with_label(label), data).ok())
}

pub(super) fn decrypt(hash: &str, key: &[u8], data: &[u8], label: Vec<u8>) -> Option<Vec<u8>> {
    let key = private(key)?;
    with_hash!(hash, Hash => key.decrypt_blinded(&mut Random, Oaep::<Hash>::new_with_label(label), data).ok())
}

/// Signs a digest, with PSS if there is a length for its salt.
pub(super) fn sign(hash: &str, key: &[u8], digest: &[u8], salt: Option<usize>) -> Option<Vec<u8>> {
    let key = private(key)?;
    with_hash!(hash, Hash => match salt {
        Some(length) => key.sign_with_rng(&mut Random, Pss::<Hash>::new_with_salt(length), digest).ok(),
        None => key.sign_with_rng(&mut Random, Pkcs1v15Sign::new::<Hash>(), digest).ok(),
    })
}

pub(super) fn verify(hash: &str, key: &[u8], signature: &[u8], digest: &[u8], salt: Option<usize>) -> Option<bool> {
    let key = public(key)?;
    Some(with_hash!(hash, Hash => match salt {
        Some(length) => key.verify(Pss::<Hash>::new_with_salt(length), digest, signature).is_ok(),
        None => key.verify(Pkcs1v15Sign::new::<Hash>(), digest, signature).is_ok(),
    }))
}
