//! ECDSA and ECDH on the curves P-256 and P-384.
use alloc::vec::Vec;

macro_rules! curve {
    ($module:ident, $library:ident, $size:expr) => {
        pub(super) mod $module {
            use super::*;
            use $library::ecdsa::signature::hazmat::{PrehashSigner, PrehashVerifier};
            use $library::ecdsa::{Signature, SigningKey, VerifyingKey};
            use $library::elliptic_curve::sec1::ToSec1Point;
            use $library::{PublicKey, SecretKey};

            pub const SIZE: usize = $size;

            pub fn is_private(key: &[u8]) -> bool {
                SecretKey::from_slice(key).is_ok()
            }

            /// Uncompressed, as `raw` keys are.
            pub fn public_of(key: &[u8]) -> Option<Vec<u8>> {
                Some(SecretKey::from_slice(key).ok()?.public_key().to_sec1_point(false).as_bytes().to_vec())
            }

            /// The uncompressed form of a point on the curve.
            pub fn point(data: &[u8]) -> Option<Vec<u8>> {
                Some(PublicKey::from_sec1_bytes(data).ok()?.to_sec1_point(false).as_bytes().to_vec())
            }

            pub fn sign(key: &[u8], hash: &[u8]) -> Option<Vec<u8>> {
                let signature: Signature = SigningKey::from_slice(key).ok()?.sign_prehash(&widened(hash, SIZE)).ok()?;
                Some(signature.to_bytes().to_vec())
            }

            pub fn verify(key: &[u8], signature: &[u8], hash: &[u8]) -> Option<bool> {
                let key = VerifyingKey::from_sec1_bytes(key).ok()?;
                let Ok(signature) = Signature::from_slice(signature) else { return Some(false) };
                Some(key.verify_prehash(&widened(hash, SIZE), &signature).is_ok())
            }

            pub fn agree(key: &[u8], peer: &[u8]) -> Option<Vec<u8>> {
                let peer = PublicKey::from_sec1_bytes(peer).ok()?;
                Some(SecretKey::from_slice(key).ok()?.diffie_hellman(&peer).raw_secret_bytes().to_vec())
            }
        }
    };
}

/// A hash is a number. The library refuses much shorter ones.
fn widened(hash: &[u8], size: usize) -> Vec<u8> {
    let mut out = alloc::vec![0; size.saturating_sub(hash.len())];
    out.extend_from_slice(hash);
    out
}

curve!(short, p256, 32);
curve!(long, p384, 48);

/// Run the same function of the curve called `$name`.
macro_rules! on_curve {
    ($name:expr, $call:ident($($argument:expr),*)) => {
        match $name {
            "P-256" => curves::short::$call($($argument),*),
            "P-384" => curves::long::$call($($argument),*),
            _ => Default::default(),
        }
    };
}
pub(super) use on_curve;

pub(super) fn size(name: &str) -> Option<usize> {
    match name {
        "P-256" => Some(short::SIZE),
        "P-384" => Some(long::SIZE),
        _ => None,
    }
}
