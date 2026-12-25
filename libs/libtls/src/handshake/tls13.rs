//! TLS 1.3 handshake state machine (RFC 8446).
//!
//! Implements the full TLS 1.3 client handshake:
//! 1. Send ClientHello (with X25519 and secp256r1 key shares)
//! 2. Receive ServerHello (get server's key share)
//! 3. Derive handshake keys (HKDF)
//! 4. Receive EncryptedExtensions, Certificate, CertificateVerify, Finished
//! 5. Send client Finished
//! 6. Derive application traffic keys

use super::extensions;
use crate::cipher_suite::{CipherSuite, NamedGroup};
use crate::crypto::{chacha20poly1305, gcm, x25519};
use crate::error::TlsError;
use crate::record::ContentType;
use alloc::vec::Vec;

/// TLS 1.3 handshake result containing the negotiated state.
pub struct Tls13Handshake {
    pub peer_certificate: Vec<u8>,
    pub peer_chain: Vec<u8>,
    /// Negotiated cipher suite.
    pub cipher_suite: CipherSuite,
    /// Client application traffic key.
    pub client_app_key: Vec<u8>,
    /// Client application traffic IV.
    pub client_app_iv: Vec<u8>,
    /// Server application traffic key.
    pub server_app_key: Vec<u8>,
    /// Server application traffic IV.
    pub server_app_iv: Vec<u8>,
}

use p256::elliptic_curve::{sec1::ToSec1Point, zeroize::Zeroizing};

/// Ephemeral keys for one connection. Both TLS 1.3 entry points use the
/// same ClientHello construction and validate the selected group identically.
pub(crate) struct ClientShares {
    x25519: Zeroizing<[u8; 32]>,
    p256: p256::SecretKey,
}

impl ClientShares {
    pub(crate) fn new(random: crate::RandomFn) -> Result<Self, TlsError> {
        let mut x25519 = Zeroizing::new([0; 32]);
        let mut candidate = Zeroizing::new([0; 32]);
        if random(&mut x25519[..]) != 32 {
            return Err(TlsError::KeyExchangeFailed);
        }
        // Rejection sampling for a nonzero scalar in the P-256 group.
        // Bound retries so a broken randomness provider cannot hang Surf.
        for _ in 0..8 {
            if random(&mut candidate[..]) != 32 {
                break;
            }
            if let Ok(p256) = p256::SecretKey::from_slice(&candidate[..]) {
                return Ok(Self { x25519, p256 });
            }
        }
        Err(TlsError::KeyExchangeFailed)
    }

    pub(crate) fn client_hello(&self, random: &[u8; 32], host: &str) -> Vec<u8> {
        let point = self.p256.public_key().to_sec1_point(false);
        let point = point.as_bytes().try_into().expect("uncompressed P-256");
        extensions::client_hello(
            random,
            host,
            &x25519::x25519_base(&self.x25519),
            Some(point),
        )
    }

    /// Our public key for a group the server chose.
    pub(crate) fn public(&self, group: u16) -> Result<Vec<u8>, TlsError> {
        if group == NamedGroup::X25519 as u16 {
            Ok(x25519::x25519_base(&self.x25519).to_vec())
        } else if group == NamedGroup::Secp256r1 as u16 {
            Ok(self.p256.public_key().to_sec1_point(false).as_bytes().to_vec())
        } else {
            Err(TlsError::KeyExchangeFailed)
        }
    }

    pub(crate) fn agree(&self, group: u16, data: &[u8]) -> Result<[u8; 32], TlsError> {
        if group == NamedGroup::X25519 as u16 {
            let peer = data.try_into().map_err(|_| TlsError::KeyExchangeFailed)?;
            let secret = x25519::x25519(&self.x25519, peer);
            if secret.iter().fold(0u8, |acc, &b| acc | b) != 0 {
                return Ok(secret);
            }
        } else if group == NamedGroup::Secp256r1 as u16 && data.len() == 65 && data[0] == 4 {
            let peer =
                p256::PublicKey::from_sec1_bytes(data).map_err(|_| TlsError::KeyExchangeFailed)?;
            let secret =
                p256::ecdh::diffie_hellman(self.p256.to_nonzero_scalar(), peer.as_affine());
            return Ok((*secret.raw_secret_bytes()).into());
        }
        Err(TlsError::KeyExchangeFailed)
    }
}

// -- Helper functions --

// -- Crypto helpers --

/// Build nonce for AEAD by XORing IV with sequence number.
fn build_nonce(iv: &[u8], seq: u64) -> [u8; 12] {
    let mut nonce = [0u8; 12];
    nonce.copy_from_slice(&iv[..12]);
    let seq_bytes = seq.to_be_bytes();
    for i in 0..8 {
        nonce[4 + i] ^= seq_bytes[i];
    }
    nonce
}

/// Encrypt a handshake/application data record for TLS 1.3.
/// Returns the full record including the 5-byte header.
pub fn encrypt_record(
    suite: CipherSuite,
    key: &[u8],
    iv: &[u8],
    seq: u64,
    plaintext: &[u8],
    content_type: u8,
) -> Vec<u8> {
    let nonce = build_nonce(iv, seq);

    // Inner plaintext: data + content type byte
    let mut inner = Vec::with_capacity(plaintext.len() + 1);
    inner.extend_from_slice(plaintext);
    inner.push(content_type);

    // AAD: record header with encrypted length
    let encrypted_len = inner.len() + 16; // + tag
    let aad = [
        ContentType::ApplicationData as u8,
        0x03,
        0x03,
        (encrypted_len >> 8) as u8,
        encrypted_len as u8,
    ];

    let mut tag = [0u8; 16];

    match suite {
        CipherSuite::Chacha20Poly1305Sha256 | CipherSuite::EcdheRsaChacha20Poly1305Sha256 => {
            let mut k = [0u8; 32];
            k.copy_from_slice(key);
            let mut n = [0u8; 12];
            n.copy_from_slice(&nonce);
            chacha20poly1305::encrypt(&k, &n, &aad, &mut inner, &mut tag);
        }
        CipherSuite::Aes128GcmSha256
        | CipherSuite::EcdheRsaAes128GcmSha256
        | CipherSuite::EcdheEcdsaAes128GcmSha256 => {
            let mut k = [0u8; 16];
            k.copy_from_slice(key);
            let aes = gcm::AesGcm::new_128(&k);
            let mut n = [0u8; 12];
            n.copy_from_slice(&nonce);
            aes.encrypt(&n, &aad, &mut inner, &mut tag);
        }
        CipherSuite::Aes256GcmSha384 => {
            let mut k = [0u8; 32];
            k.copy_from_slice(key);
            let aes = gcm::AesGcm::new_256(&k);
            let mut n = [0u8; 12];
            n.copy_from_slice(&nonce);
            aes.encrypt(&n, &aad, &mut inner, &mut tag);
        }
        _ => {}
    }

    // Build full record: header + ciphertext + tag
    let mut record = Vec::with_capacity(5 + inner.len() + 16);
    record.extend_from_slice(&aad); // header is the AAD
    record.extend_from_slice(&inner);
    record.extend_from_slice(&tag);
    record
}

#[cfg(test)]
mod key_share_tests {
    use super::*;

    #[test]
    fn reject_invalid_peer_shares_and_failed_randomness() {
        assert!(ClientShares::new(|_| 0).is_err());
        assert!(ClientShares::new(|buf| buf.len() as u32).is_err());
        let keys = ClientShares::new(|buf| {
            buf.fill(1);
            buf.len() as u32
        })
        .unwrap();
        let p256 = NamedGroup::Secp256r1 as u16;
        let mut invalid = [0; 65];
        invalid[0] = 4;
        assert!(keys.agree(p256, &invalid).is_err());
        assert!(keys.agree(p256, &[2; 33]).is_err());
        assert!(keys.agree(p256, &[0]).is_err());
        assert!(keys.agree(NamedGroup::X25519 as u16, &[0; 32]).is_err());
        assert!(keys.agree(0xffff, &[1; 32]).is_err());
    }
}
