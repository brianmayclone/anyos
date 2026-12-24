//! Cryptographic primitives for TLS.
//!
//! All implementations are pure Rust, `no_std` compatible, and designed
//! for correctness first. SHA-256 and SHA-1 are adapted from the anyOS
//! kernel crypto module.
//!
//! AES-GCM, SHA-256 and ChaCha20 use the instructions of an x86-64 processor
//! that has them. The portable version stays for every other one, and for the
//! kernel, which must not touch the vector registers of a program.

pub mod aes;
pub mod bignum;
pub mod chacha20;
#[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
mod chacha20_avx2;
pub mod chacha20poly1305;
#[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
mod cpu;
pub mod ed25519;
pub mod gcm;
#[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
mod gcm_ni;
pub mod hkdf;
pub mod hmac;
pub mod p256;
pub mod poly1305;
pub mod rsa;
pub mod sha1;
pub mod sha256;
pub mod sha384;
pub mod sha512;
pub mod x25519;

/// Whether AES-GCM is the fastest cipher here.
pub fn fast_aes() -> bool {
    #[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
    return cpu::aes();
    #[cfg(not(all(target_arch = "x86_64", target_feature = "sse2")))]
    false
}
