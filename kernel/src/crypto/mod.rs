//! Cryptographic primitives used by the kernel.

pub mod hmac;
pub mod md5;
pub mod password;
pub mod pbkdf2;
pub mod random;
pub mod sha1;
pub mod sha256;
pub mod wpa2;

// KDRV reuses the release verifier and the same no_std TLS primitives.
#[cfg(target_arch = "x86_64")]
#[allow(dead_code)]
#[path = "../../../libs/libtls/src/crypto/bignum.rs"]
pub(crate) mod bignum;
#[cfg(target_arch = "x86_64")]
#[allow(dead_code)]
#[path = "../../../libs/libtls/src/crypto/rsa.rs"]
pub(crate) mod rsa;
#[cfg(target_arch = "x86_64")]
#[allow(dead_code)]
#[path = "../../../libs/libtls/src/crypto/sha384.rs"]
pub(crate) mod sha384;
#[cfg(target_arch = "x86_64")]
#[allow(dead_code)]
#[path = "../../../libs/libtls/src/crypto/sha512.rs"]
pub(crate) mod sha512;
