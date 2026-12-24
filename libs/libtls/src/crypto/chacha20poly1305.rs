//! ChaCha20-Poly1305 AEAD (RFC 8439).

use crate::crypto::chacha20;
use crate::crypto::poly1305;

/// Encrypt and authenticate with ChaCha20-Poly1305.
///
/// - `key`: 32 bytes
/// - `nonce`: 12 bytes
/// - `aad`: additional authenticated data
/// - `plaintext`: modified in place to ciphertext
/// - `tag`: 16-byte output
pub fn encrypt(
    key: &[u8; 32],
    nonce: &[u8; 12],
    aad: &[u8],
    plaintext: &mut [u8],
    tag: &mut [u8; 16],
) {
    // Generate Poly1305 key from first ChaCha20 block
    let poly_key_block = chacha20::chacha20_block(key, 0, nonce);
    let mut poly_key = [0u8; 32];
    poly_key.copy_from_slice(&poly_key_block[..32]);

    // Encrypt with ChaCha20 starting at counter 1
    chacha20::chacha20_crypt(key, 1, nonce, plaintext);

    *tag = poly1305::aead(&poly_key, aad, plaintext);
}

/// Decrypt and verify with ChaCha20-Poly1305.
///
/// Returns `true` if the tag is valid. On failure, ciphertext is zeroed.
pub fn decrypt(
    key: &[u8; 32],
    nonce: &[u8; 12],
    aad: &[u8],
    ciphertext: &mut [u8],
    tag: &[u8; 16],
) -> bool {
    let poly_key_block = chacha20::chacha20_block(key, 0, nonce);
    let mut poly_key = [0u8; 32];
    poly_key.copy_from_slice(&poly_key_block[..32]);

    // Verify tag over ciphertext (before decryption)
    let computed = poly1305::aead(&poly_key, aad, ciphertext);

    // Constant-time comparison
    let mut diff = 0u8;
    for i in 0..16 {
        diff |= tag[i] ^ computed[i];
    }

    if diff != 0 {
        for b in ciphertext.iter_mut() {
            *b = 0;
        }
        return false;
    }

    // Decrypt
    chacha20::chacha20_crypt(key, 1, nonce, ciphertext);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_tamper_detection() {
        let key = [0x42; 32];
        let nonce = [0x24; 12];
        let aad = b"uid=1000;app=anymail;name=imap";
        let original = b"correct horse battery staple";
        let mut ciphertext = original.to_vec();
        let mut tag = [0; 16];
        encrypt(&key, &nonce, aad, &mut ciphertext, &mut tag);
        assert_ne!(ciphertext, original);
        assert!(decrypt(&key, &nonce, aad, &mut ciphertext, &tag));
        assert_eq!(ciphertext, original);

        let mut tampered = original.to_vec();
        encrypt(&key, &nonce, aad, &mut tampered, &mut tag);
        tampered[0] ^= 1;
        assert!(!decrypt(&key, &nonce, aad, &mut tampered, &tag));
        assert!(tampered.iter().all(|byte| *byte == 0));
    }
}
