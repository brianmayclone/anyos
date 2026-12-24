//! Host keys, signatures and key files.

use crate::wire::{Put, Reader};
use crate::{wipe, Random};
use alloc::string::String;
use alloc::vec::Vec;
use libtls::crypto::{aes::AesKey, bignum::BigUint, ed25519, p256, rsa, sha256::sha256, sha512::sha512};

pub(crate) const ED25519: &str = "ssh-ed25519";
pub(crate) const ECDSA: &str = "ecdsa-sha2-nistp256";
pub(crate) const RSA: &str = "ssh-rsa";

/// Kind of a public key, like `ssh-ed25519`.
pub fn kind(blob: &[u8]) -> &str {
    Reader(blob).text().unwrap_or("")
}

/// `SHA256:…`, as OpenSSH shows it.
pub fn fingerprint(blob: &[u8]) -> String {
    let mut text = base64(&sha256(blob));
    text.truncate(text.trim_end_matches('=').len());
    alloc::format!("SHA256:{text}")
}

/// Whether `signature` of the wanted method belongs to key and message.
pub(crate) fn verify(method: &str, blob: &[u8], message: &[u8], signature: &[u8]) -> bool {
    check(method, blob, message, signature).unwrap_or(false)
}

fn check(method: &str, blob: &[u8], message: &[u8], signature: &[u8]) -> Option<bool> {
    let mut key = Reader(blob);
    let mut signature = Reader(signature);
    if signature.text()? != method {
        return None;
    }
    let value = signature.string()?;
    let kind = key.text()?;
    let valid = match method {
        ED25519 if kind == ED25519 => ed25519::verify(key.string()?.try_into().ok()?, message, value),
        ECDSA if kind == ECDSA => {
            if key.text()? != "nistp256" {
                return None;
            }
            let point = p256::P256Point::from_uncompressed(key.string()?)?;
            let mut value = Reader(value);
            let (r, s) = (value.string()?, value.string()?);
            if r.len() > 33 || s.len() > 33 || !value.0.is_empty() {
                return None;
            }
            p256::ecdsa_verify(&point, &sha256(message), r, s)
        }
        "rsa-sha2-256" | "rsa-sha2-512" if kind == RSA => {
            let e = BigUint::from_be_bytes(key.string()?);
            let n = BigUint::from_be_bytes(key.string()?);
            if !(2048..=8192).contains(&n.bit_len()) || e.bit_len() > 64 {
                return None;
            }
            let public = rsa::RsaPublicKey { n, e };
            if method == "rsa-sha2-256" {
                rsa::verify_pkcs1_v15(&public, value, &sha256(message), rsa::HashAlgorithm::Sha256)
            } else {
                rsa::verify_pkcs1_v15(&public, value, &sha512(message), rsa::HashAlgorithm::Sha512)
            }
        }
        _ => return None,
    };
    Some(valid && key.0.is_empty() && signature.0.is_empty())
}

/// An Ed25519 key pair for signing in.
pub struct KeyPair {
    seed: [u8; 32],
    pub comment: String,
}

impl Drop for KeyPair {
    fn drop(&mut self) {
        wipe(&mut self.seed);
    }
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum KeyError {
    /// No private key in the format of OpenSSH.
    Format,
    /// Another kind than Ed25519, or another encryption.
    Unsupported,
    /// The key needs a passphrase, or this one is wrong.
    Passphrase,
}

const BEGIN: &str = "-----BEGIN OPENSSH PRIVATE KEY-----";
const END: &str = "-----END OPENSSH PRIVATE KEY-----";
const MAGIC: &[u8] = b"openssh-key-v1\0";
/// Rounds of the passphrase, the same as OpenSSH.
const ROUNDS: u32 = 24;

impl KeyPair {
    pub fn generate(comment: &str, random: Random) -> Option<Self> {
        let mut seed = [0; 32];
        random(&mut seed).then(|| Self { seed, comment: comment.into() })
    }

    /// The public key as the protocol sends it.
    pub fn public_blob(&self) -> Vec<u8> {
        let mut blob = Vec::new();
        blob.put_string(ED25519.as_bytes());
        blob.put_string(&ed25519::public_key(&self.seed));
        blob
    }

    /// The line for `authorized_keys` and the `.pub` file.
    pub fn public_line(&self) -> String {
        alloc::format!("{ED25519} {} {}\n", base64(&self.public_blob()), self.comment)
    }

    pub(crate) fn sign(&self, message: &[u8]) -> Vec<u8> {
        let mut signature = Vec::new();
        signature.put_string(ED25519.as_bytes());
        signature.put_string(&ed25519::sign(&self.seed, message));
        signature
    }

    /// Reads a private key file of OpenSSH.
    pub fn from_file(text: &str, passphrase: &str) -> Result<Self, KeyError> {
        let start = text.find(BEGIN).ok_or(KeyError::Format)? + BEGIN.len();
        let end = text[start..].find(END).ok_or(KeyError::Format)?;
        let mut data = unbase64(&text[start..start + end]).ok_or(KeyError::Format)?;
        let key = Self::parse(&data, passphrase);
        wipe(&mut data);
        key
    }

    fn parse(data: &[u8], passphrase: &str) -> Result<Self, KeyError> {
        use KeyError::*;
        let mut file = Reader(data.strip_prefix(MAGIC).ok_or(Format)?);
        let cipher = file.text().ok_or(Format)?;
        let kdf = file.text().ok_or(Format)?;
        let options = file.string().ok_or(Format)?;
        if file.u32() != Some(1) {
            return Err(Unsupported);
        }
        let public = file.string().ok_or(Format)?;
        if kind(public) != ED25519 {
            return Err(Unsupported);
        }
        let mut secret = file.string().ok_or(Format)?.to_vec();
        match (cipher, kdf) {
            ("none", "none") => {}
            ("aes256-ctr", "bcrypt") => {
                let mut options = Reader(options);
                let salt = options.string().ok_or(Format)?;
                let rounds = options.u32().ok_or(Format)?;
                if rounds > 1024 {
                    return Err(Unsupported);
                }
                if passphrase.is_empty() || !crypt(passphrase, salt, rounds, &mut secret) {
                    return Err(Passphrase);
                }
            }
            _ => return Err(Unsupported),
        }
        let key = Self::parse_secret(&secret, public);
        wipe(&mut secret);
        key.ok_or(if cipher == "none" { Format } else { Passphrase })
    }

    fn parse_secret(secret: &[u8], public: &[u8]) -> Option<Self> {
        let mut secret = Reader(secret);
        if secret.u32()? != secret.u32()? || secret.text()? != ED25519 {
            return None;
        }
        secret.string()?;
        let seed = secret.string()?.get(..32)?.try_into().ok()?;
        let key = Self { seed, comment: String::from_utf8_lossy(secret.string()?).into() };
        (key.public_blob() == public).then_some(key)
    }

    /// The private key file, encrypted unless the passphrase is empty.
    pub fn to_file(&self, passphrase: &str, random: Random) -> Option<String> {
        let mut check = [0; 4];
        let mut salt = [0; 16];
        if !random(&mut check) || !random(&mut salt) {
            return None;
        }
        let public = ed25519::public_key(&self.seed);
        let mut secret = Vec::with_capacity(256 + self.comment.len());
        secret.extend_from_slice(&check);
        secret.extend_from_slice(&check);
        secret.put_string(ED25519.as_bytes());
        secret.put_string(&public);
        secret.put_u32(64);
        secret.extend_from_slice(&self.seed);
        secret.extend_from_slice(&public);
        secret.put_string(self.comment.as_bytes());
        for i in 1..=(16 - secret.len() % 16) % 16 {
            secret.push(i as u8);
        }
        let mut data = MAGIC.to_vec();
        if passphrase.is_empty() {
            data.put_string(b"none");
            data.put_string(b"none");
            data.put_string(b"");
        } else {
            if !crypt(passphrase, &salt, ROUNDS, &mut secret) {
                return None;
            }
            data.put_string(b"aes256-ctr");
            data.put_string(b"bcrypt");
            let mut options = Vec::new();
            options.put_string(&salt);
            options.put_u32(ROUNDS);
            data.put_string(&options);
        }
        data.put_u32(1);
        data.put_string(&self.public_blob());
        data.put_string(&secret);
        wipe(&mut secret);
        let mut text = String::from(BEGIN);
        for (i, c) in base64(&data).chars().enumerate() {
            if i % 70 == 0 {
                text.push('\n');
            }
            text.push(c);
        }
        wipe(&mut data);
        text.push('\n');
        text.push_str(END);
        text.push('\n');
        Some(text)
    }
}

/// AES-256 in counter mode with a key from the passphrase. The same call
/// encrypts and decrypts.
fn crypt(passphrase: &str, salt: &[u8], rounds: u32, data: &mut [u8]) -> bool {
    let mut key = [0; 48];
    if bcrypt_pbkdf::bcrypt_pbkdf(passphrase.as_bytes(), salt, rounds, &mut key).is_err() {
        return false;
    }
    let aes = AesKey::new_256(key[..32].try_into().unwrap());
    let mut counter = u128::from_be_bytes(key[32..].try_into().unwrap());
    wipe(&mut key);
    for chunk in data.chunks_mut(16) {
        let mut block = counter.to_be_bytes();
        aes.encrypt_block(&mut block);
        chunk.iter_mut().zip(block).for_each(|(byte, mask)| *byte ^= mask);
        counter = counter.wrapping_add(1);
    }
    true
}

const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64(data: &[u8]) -> String {
    let mut text = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let bits = chunk.iter().fold(0u32, |bits, byte| bits << 8 | *byte as u32) << (8 * (3 - chunk.len()));
        for i in 0..4 {
            text.push(if i <= chunk.len() { DIGITS[(bits >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    text
}

pub fn unbase64(text: &str) -> Option<Vec<u8>> {
    let mut data = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut count) = (0u32, 0);
    for byte in text.trim_end().trim_end_matches('=').bytes().filter(|byte| !byte.is_ascii_whitespace()) {
        bits = bits << 6 | DIGITS.iter().position(|digit| *digit == byte)? as u32;
        count += 6;
        if count >= 8 {
            count -= 8;
            data.push((bits >> count) as u8);
        }
    }
    Some(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn random(buf: &mut [u8]) -> bool {
        buf.iter_mut().enumerate().for_each(|(i, byte)| *byte = i as u8 * 7 + 1);
        true
    }

    #[test]
    fn key_files() {
        let key = KeyPair::generate("me@anyOS", random).unwrap();
        for passphrase in ["", "geheim"] {
            let text = key.to_file(passphrase, random).unwrap();
            let read = KeyPair::from_file(&text, passphrase).ok().unwrap();
            assert_eq!((read.seed, &read.comment), (key.seed, &key.comment));
        }
        let text = key.to_file("geheim", random).unwrap();
        for wrong in ["", "Geheim"] {
            assert_eq!(KeyPair::from_file(&text, wrong).err(), Some(KeyError::Passphrase));
        }
        assert_eq!(KeyPair::from_file("nothing", "").err(), Some(KeyError::Format));
        // Every shortened file is refused without a crash.
        let data = unbase64(&key.to_file("", random).unwrap().lines().filter(|line| !line.starts_with('-')).collect::<String>()).unwrap();
        for length in 0..data.len() - 16 {
            assert!(KeyPair::parse(&data[..length], "").is_err());
        }
    }

    #[test]
    fn signatures() {
        let key = KeyPair::generate("", random).unwrap();
        let (blob, mut signature) = (key.public_blob(), key.sign(b"text"));
        assert!(verify(ED25519, &blob, b"text", &signature));
        assert!(!verify(ED25519, &blob, b"test", &signature));
        assert!(!verify(ECDSA, &blob, b"text", &signature));
        signature.push(0);
        assert!(!verify(ED25519, &blob, b"text", &signature));
        assert!(!verify(ED25519, &[], b"", &[]));
    }

    #[test]
    fn base64_lengths() {
        for (data, text) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg==")] {
            assert_eq!(base64(data.as_bytes()), text);
            assert_eq!(unbase64(text).unwrap(), data.as_bytes());
        }
        assert!(unbase64("a!b").is_none());
    }
}
