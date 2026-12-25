//! RSA keys and keys on elliptic curves.
use crate::codes::{alg, curve, rc, Rc};
use crate::crypto::{digest_size, Drbg};
use crate::public::Scheme;
use alloc::{boxed::Box, vec, vec::Vec};
use rsa::{
    hazmat, pkcs1v15::Pkcs1v15Sign, pss::Pss, traits::PrivateKeyParts, BoxedUint, Oaep, Pkcs1v15Encrypt,
    RsaPrivateKey, RsaPublicKey,
};
use sha1::Sha1;
use sha2::{Sha256, Sha384, Sha512};

const EXPONENT: u64 = 65537;

/// Run `$body` with the type of the hash as `$D`.
macro_rules! with_hash {
    ($alg:expr, $D:ident => $body:expr) => {
        match $alg {
            alg::SHA1 => { type $D = Sha1; $body }
            alg::SHA256 => { type $D = Sha256; $body }
            alg::SHA384 => { type $D = Sha384; $body }
            alg::SHA512 => { type $D = Sha512; $body }
            _ => return Err(rc::HASH),
        }
    };
}

/// A number with exactly `size` bytes, zeros in front.
fn padded(value: &[u8], size: usize) -> Vec<u8> {
    let start = value.iter().position(|byte| *byte != 0).unwrap_or(value.len());
    let value = &value[start..];
    let mut out = vec![0; size.saturating_sub(value.len())];
    out.extend_from_slice(value);
    out
}

fn number(bytes: &[u8]) -> Rc<BoxedUint> {
    BoxedUint::from_be_slice(bytes, bytes.len().max(8) as u32 * 8).map_err(|_| rc::SIZE)
}

/// The private half of an RSA key, ready to use.
#[derive(Clone)]
pub(crate) struct RsaKey(Box<RsaPrivateKey>);

impl RsaKey {
    pub fn generate(bits: u16, random: &mut Drbg) -> Rc<Self> {
        RsaPrivateKey::new(random, bits as usize).map(|key| Self(Box::new(key))).map_err(|_| rc::VALUE)
    }

    /// From the modulus and one of its two primes, as a guest stores it.
    pub fn load(modulus: &[u8], prime: &[u8]) -> Rc<Self> {
        if prime.is_empty() || prime.len() * 2 != modulus.len() || prime[0] & 0x80 == 0 {
            return Err(rc::KEY);
        }
        let n = number(modulus)?;
        let p = BoxedUint::from_be_slice(prime, modulus.len() as u32 * 8).map_err(|_| rc::KEY)?;
        let divisor = Option::from(p.to_nz()).ok_or(rc::KEY)?;
        let (q, rest) = n.div_rem(&divisor);
        if !bool::from(rest.is_zero()) {
            return Err(rc::BINDING);
        }
        let q = padded(&q.to_be_bytes(), prime.len());
        if q.len() != prime.len() {
            return Err(rc::BINDING);
        }
        let (p, q) = (number(prime)?, number(&q)?);
        let key = RsaPrivateKey::from_p_q(p, q, BoxedUint::from(EXPONENT)).map_err(|_| rc::KEY)?;
        Ok(Self(Box::new(key)))
    }

    pub fn modulus(&self) -> Vec<u8> {
        use rsa::traits::PublicKeyParts;
        padded(&self.0.n().as_ref().to_be_bytes(), self.0.size())
    }

    pub fn prime(&self) -> Vec<u8> {
        padded(&self.0.primes()[0].as_ref().to_be_bytes(), self.modulus().len() / 2)
    }

    pub fn sign(&self, scheme: Scheme, digest: &[u8], random: &mut Drbg) -> Rc<Vec<u8>> {
        if digest.len() != digest_size(scheme.hash) {
            return Err(rc::SIZE);
        }
        with_hash!(scheme.hash, D => match scheme.alg {
            alg::RSASSA => self.0.sign_with_rng(random, Pkcs1v15Sign::new::<D>(), digest),
            alg::RSAPSS => self.0.sign_with_rng(random, Pss::<D>::new(), digest),
            _ => return Err(rc::SCHEME),
        })
        .map_err(|_| rc::VALUE)
    }

    pub fn decrypt(&self, scheme: Scheme, label: &[u8], data: &[u8], random: &mut Drbg) -> Rc<Vec<u8>> {
        if data.len() != self.modulus().len() {
            return Err(rc::SIZE);
        }
        match scheme.alg {
            alg::RSAES => self.0.decrypt_blinded(random, Pkcs1v15Encrypt, data),
            alg::OAEP => with_hash!(scheme.hash, D => {
                self.0.decrypt_blinded(random, Oaep::<D>::new_with_label(label), data)
            }),
            alg::NULL => {
                let plain = hazmat::rsa_decrypt(Some(random), &*self.0, &number(data)?);
                return plain.map(|m| padded(&m.to_be_bytes(), data.len())).map_err(|_| rc::VALUE);
            }
            _ => return Err(rc::SCHEME),
        }
        .map_err(|_| rc::VALUE)
    }
}

fn rsa_public(modulus: &[u8]) -> Rc<RsaPublicKey> {
    RsaPublicKey::new(number(modulus)?, BoxedUint::from(EXPONENT)).map_err(|_| rc::KEY)
}

pub(crate) fn rsa_encrypt(
    modulus: &[u8], scheme: Scheme, label: &[u8], data: &[u8], random: &mut Drbg,
) -> Rc<Vec<u8>> {
    let key = rsa_public(modulus)?;
    match scheme.alg {
        alg::RSAES => key.encrypt(random, Pkcs1v15Encrypt, data),
        alg::OAEP => with_hash!(scheme.hash, D => {
            key.encrypt(random, Oaep::<D>::new_with_label(label), data)
        }),
        alg::NULL => {
            let data = padded(data, modulus.len());
            if data.len() != modulus.len() || data[..] >= *modulus {
                return Err(rc::VALUE);
            }
            let secret = hazmat::rsa_encrypt(&key, &number(&data)?).map_err(|_| rc::VALUE)?;
            return Ok(padded(&secret.to_be_bytes(), modulus.len()));
        }
        _ => return Err(rc::SCHEME),
    }
    .map_err(|_| rc::VALUE)
}

pub(crate) fn rsa_verify(modulus: &[u8], scheme: Scheme, digest: &[u8], signature: &[u8]) -> Rc<()> {
    let key = rsa_public(modulus)?;
    if digest.len() != digest_size(scheme.hash) {
        return Err(rc::SIZE);
    }
    with_hash!(scheme.hash, D => match scheme.alg {
        alg::RSASSA => key.verify(Pkcs1v15Sign::new::<D>(), digest, signature),
        alg::RSAPSS => key.verify(Pss::<D>::new(), digest, signature),
        _ => return Err(rc::SCHEME),
    })
    .map_err(|_| rc::SIGNATURE)
}

/// A point or a pair of numbers, each with the full size of the curve.
pub(crate) type Pair = (Vec<u8>, Vec<u8>);

/// The same functions for each curve.
macro_rules! curve {
    ($module:ident, $crate_:ident, $size:expr) => {
        pub mod $module {
            use super::*;
            use $crate_::ecdsa::signature::hazmat::{PrehashSigner, PrehashVerifier};
            use $crate_::ecdsa::{Signature, SigningKey, VerifyingKey};
            use $crate_::elliptic_curve::sec1::ToSec1Point;
            use $crate_::{ProjectivePoint, PublicKey, SecretKey};

            fn split(point: &impl ToSec1Point<$crate_::$module>) -> Rc<Pair> {
                let point = point.to_sec1_point(false);
                let bytes = point.as_bytes();
                if bytes.len() != 1 + 2 * $size {
                    return Err(rc::ECC_POINT);
                }
                Ok((bytes[1..=$size].to_vec(), bytes[1 + $size..].to_vec()))
            }

            fn join(x: &[u8], y: &[u8]) -> Rc<PublicKey> {
                let point = [&[4][..], &padded(x, $size), &padded(y, $size)].concat();
                PublicKey::from_sec1_bytes(&point).map_err(|_| rc::ECC_POINT)
            }

            fn secret(d: &[u8]) -> Rc<SecretKey> {
                SecretKey::from_slice(&padded(d, $size)).map_err(|_| rc::KEY)
            }

            pub fn public(d: &[u8]) -> Rc<Pair> {
                split(&secret(d)?.public_key())
            }

            pub fn check(x: &[u8], y: &[u8]) -> Rc<()> {
                join(x, y).map(|_| ())
            }

            pub fn multiply(d: &[u8], x: &[u8], y: &[u8]) -> Rc<Pair> {
                let point: ProjectivePoint = join(x, y)?.to_projective();
                split(&(point * *secret(d)?.to_nonzero_scalar()).to_affine())
            }

            pub fn sign(d: &[u8], digest: &[u8]) -> Rc<Pair> {
                let key = SigningKey::from(secret(d)?);
                let signature: Signature = key.sign_prehash(digest).map_err(|_| rc::SCHEME)?;
                let bytes = signature.to_bytes();
                Ok((bytes[..$size].to_vec(), bytes[$size..].to_vec()))
            }

            pub fn verify(x: &[u8], y: &[u8], digest: &[u8], r: &[u8], s: &[u8]) -> Rc<()> {
                let key = VerifyingKey::from(join(x, y)?);
                let bytes = [padded(r, $size), padded(s, $size)].concat();
                let signature = Signature::from_slice(&bytes).map_err(|_| rc::SIGNATURE)?;
                key.verify_prehash(digest, &signature).map_err(|_| rc::SIGNATURE)
            }
        }
    };
}

#[allow(non_snake_case)]
mod curves {
    use super::*;
    curve!(NistP256, p256, 32);
    curve!(NistP384, p384, 48);
}

macro_rules! on_curve {
    ($curve:expr, $name:ident($($arg:expr),*)) => {
        match $curve {
            curve::P256 => curves::NistP256::$name($($arg),*),
            curve::P384 => curves::NistP384::$name($($arg),*),
            _ => Err(rc::CURVE),
        }
    };
}

/// A new private number and its point.
pub(crate) fn ecc_generate(id: u16, random: &mut Drbg) -> Rc<(Vec<u8>, Pair)> {
    let size = crate::public::curve_size(id)?;
    loop {
        let d = random.take(size);
        // Nearly every value is one of the curve.
        if let Ok(point) = ecc_public(id, &d) {
            return Ok((d, point));
        }
    }
}

pub(crate) fn ecc_public(id: u16, d: &[u8]) -> Rc<Pair> {
    on_curve!(id, public(d))
}

pub(crate) fn ecc_check(id: u16, x: &[u8], y: &[u8]) -> Rc<()> {
    on_curve!(id, check(x, y))
}

/// The point times a private number, the shared secret of two keys.
pub(crate) fn ecc_multiply(id: u16, d: &[u8], x: &[u8], y: &[u8]) -> Rc<Pair> {
    on_curve!(id, multiply(d, x, y))
}

pub(crate) fn ecc_sign(id: u16, d: &[u8], digest: &[u8]) -> Rc<Pair> {
    on_curve!(id, sign(d, digest))
}

pub(crate) fn ecc_verify(id: u16, x: &[u8], y: &[u8], digest: &[u8], r: &[u8], s: &[u8]) -> Rc<()> {
    on_curve!(id, verify(x, y, digest, r, s))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::hash;

    #[test]
    fn rsa_keys_come_back_from_one_prime() {
        let mut random = Drbg::new(b"rsa".to_vec());
        let key = RsaKey::generate(2048, &mut random).unwrap();
        let again = RsaKey::generate(2048, &mut Drbg::new(b"rsa".to_vec())).unwrap();
        assert_eq!(key.modulus(), again.modulus(), "the same secret gives the same key");
        let (n, p) = (key.modulus(), key.prime());
        assert_eq!((n.len(), p.len()), (256, 128));
        let key = RsaKey::load(&n, &p).unwrap();
        assert_eq!(key.modulus(), n);

        let digest = hash(alg::SHA256, &[b"message"]);
        for alg in [alg::RSASSA, alg::RSAPSS] {
            let scheme = Scheme { alg, hash: alg::SHA256 };
            let mut signature = key.sign(scheme, &digest, &mut random).unwrap();
            rsa_verify(&n, scheme, &digest, &signature).unwrap();
            signature[9] ^= 1;
            assert_eq!(rsa_verify(&n, scheme, &digest, &signature), Err(rc::SIGNATURE));
            assert!(key.sign(scheme, &digest[1..], &mut random).is_err());
        }
        for scheme in [
            Scheme { alg: alg::OAEP, hash: alg::SHA256 },
            Scheme { alg: alg::OAEP, hash: alg::SHA1 },
            Scheme { alg: alg::RSAES, hash: 0 },
        ] {
            let secret = rsa_encrypt(&n, scheme, b"L\0", b"hello", &mut random).unwrap();
            assert_eq!(key.decrypt(scheme, b"L\0", &secret, &mut random).unwrap(), b"hello");
        }
        let raw = rsa_encrypt(&n, Scheme::NONE, b"", b"\x01raw", &mut random).unwrap();
        assert!(key.decrypt(Scheme::NONE, b"", &raw, &mut random).unwrap().ends_with(b"\0\x01raw"));
    }

    #[test]
    fn broken_rsa_keys_are_refused() {
        let mut n = vec![0xff; 256];
        for prime in [vec![], vec![0; 128], vec![1; 128], vec![0xff; 128], vec![0xff; 255]] {
            assert!(RsaKey::load(&n, &prime).is_err());
        }
        n[255] = 0;
        assert!(rsa_encrypt(&n, Scheme::NONE, b"", b"x", &mut Drbg::new(vec![])).is_err());
        assert!(rsa_encrypt(&[], Scheme::NONE, b"", b"x", &mut Drbg::new(vec![])).is_err());
    }

    #[test]
    fn curves_sign_and_share_secrets() {
        let mut random = Drbg::new(b"ecc".to_vec());
        for id in [curve::P256, curve::P384] {
            let (a, pa) = ecc_generate(id, &mut random).unwrap();
            let (b, pb) = ecc_generate(id, &mut random).unwrap();
            assert_eq!(ecc_multiply(id, &a, &pb.0, &pb.1), ecc_multiply(id, &b, &pa.0, &pa.1));
            let digest = hash(alg::SHA384, &[b"message"]);
            let (r, s) = ecc_sign(id, &a, &digest).unwrap();
            ecc_verify(id, &pa.0, &pa.1, &digest, &r, &s).unwrap();
            assert_eq!(ecc_verify(id, &pb.0, &pb.1, &digest, &r, &s), Err(rc::SIGNATURE));
            assert_eq!(ecc_check(id, &pa.0, &pb.1), Err(rc::ECC_POINT));
            assert!(ecc_public(id, &[0; 32]).is_err());
            assert!(ecc_check(id, &[7; 90], &[]).is_err());
        }
        assert!(ecc_generate(99, &mut random).is_err());
    }
}
