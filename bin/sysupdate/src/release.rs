//! Shared release signature verifier for System Update and KDRV.
use crate::crypto::{
    bignum::BigUint,
    rsa::{verify_pkcs1_v15, HashAlgorithm, RsaPublicKey},
};

// Use the updater's streaming digest in both privilege domains.
#[path = "../../../libs/libtls/src/crypto/sha256.rs"]
pub(super) mod digest;

pub const KEY_BYTES: usize = 384;
const TRUSTED: [&[u8; KEY_BYTES]; 2] = [
    include_bytes!("release.modulus"),
    include_bytes!("release-next.modulus"),
];

pub fn verify(data: &[u8], sig: &[u8]) -> Result<(), &'static str> {
    let digest = digest::sha256(data);
    if sig.len() != KEY_BYTES
        || !TRUSTED.iter().any(|&modulus| {
            if sig >= &modulus[..] {
                return false;
            }
            let key = RsaPublicKey {
                n: BigUint::from_be_bytes(modulus),
                e: BigUint::from_be_bytes(&[1, 0, 1]),
            };
            verify_pkcs1_v15(&key, sig, &digest, HashAlgorithm::Sha256)
        })
    {
        return Err("signature");
    }
    Ok(())
}
