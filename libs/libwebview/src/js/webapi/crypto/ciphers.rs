//! AES modes, HMAC and the key derivations of the Web Cryptography API.
use super::digest::digest;
use alloc::vec::Vec;
use libmailcrypt::aes::{self, Aes};

/// AES-CTR (NIST SP 800-38A): only the lowest `bits` of the block count.
pub(super) fn ctr(key: &[u8], counter: &[u8], bits: u32, data: &mut [u8]) -> Option<()> {
    let aes = Aes::new(key)?;
    let start = u128::from_be_bytes(counter.try_into().ok()?);
    let mask = match bits {
        128 => u128::MAX,
        1..=127 => (1 << bits) - 1,
        _ => return None,
    };
    let blocks = data.len().div_ceil(16) as u128;
    if mask != u128::MAX && blocks > mask + 1 {
        return None;
    }
    for (at, block) in data.chunks_mut(16).enumerate() {
        let mut stream = (start & !mask | start.wrapping_add(at as u128) & mask).to_be_bytes();
        aes.encrypt_block(&mut stream);
        block.iter_mut().zip(stream).for_each(|(byte, key)| *byte ^= key);
    }
    Some(())
}

pub(super) fn cbc(key: &[u8], iv: &[u8], data: &[u8], encrypt: bool) -> Option<Vec<u8>> {
    if encrypt {
        aes::cbc_encrypt(key, iv.try_into().ok()?, data)
    } else {
        aes::cbc_decrypt(key, iv, data)
    }
}

/// Multiplication in the field of GHASH (NIST SP 800-38D, 6.3).
fn multiply(x: u128, h: u128) -> u128 {
    let (mut product, mut factor) = (0, h);
    for bit in (0..128).rev() {
        if x >> bit & 1 == 1 {
            product ^= factor;
        }
        factor = factor >> 1 ^ if factor & 1 == 1 { 0xE1 << 120 } else { 0 };
    }
    product
}

fn ghash(h: u128, parts: [&[u8]; 2]) -> u128 {
    let mut state = 0;
    for part in parts {
        for chunk in part.chunks(16) {
            let mut block = [0; 16];
            block[..chunk.len()].copy_from_slice(chunk);
            state = multiply(state ^ u128::from_be_bytes(block), h);
        }
    }
    let lengths = (parts[0].len() as u128 * 8) << 64 | parts[1].len() as u128 * 8;
    multiply(state ^ lengths, h)
}

/// The keys the fast implementation knows, with its usual sizes.
fn fast(key: &[u8]) -> Option<libtls::crypto::gcm::AesGcm> {
    use libtls::crypto::gcm::AesGcm;
    match key.len() {
        16 => Some(AesGcm::new_128(key.try_into().ok()?)),
        32 => Some(AesGcm::new_256(key.try_into().ok()?)),
        _ => None,
    }
}

/// The complete tag, and `text` encrypted or decrypted. Any nonce fits.
fn gcm_crypt(key: &[u8], nonce: &[u8], extra: &[u8], text: &mut [u8], encrypt: bool) -> Option<[u8; 16]> {
    let aes = Aes::new(key)?;
    let mut h = [0; 16];
    aes.encrypt_block(&mut h);
    let h = u128::from_be_bytes(h);
    let first = if nonce.len() == 12 {
        let mut block = [0; 16];
        block[..12].copy_from_slice(nonce);
        block[15] = 1;
        block
    } else {
        ghash(h, [&[], nonce]).to_be_bytes()
    };
    let counter = u128::from_be_bytes(first);
    let low = u128::from(u32::MAX);
    let next = (counter & !low | counter.wrapping_add(1) & low).to_be_bytes();
    let before = if encrypt { 0 } else { ghash(h, [extra, text]) };
    ctr(key, &next, 32, text)?;
    let hash = if encrypt { ghash(h, [extra, text]) } else { before };
    let mut mask = first;
    aes.encrypt_block(&mut mask);
    Some((u128::from_be_bytes(mask) ^ hash).to_be_bytes())
}

/// The encrypted text followed by `size` bytes of the tag.
pub(super) fn gcm_seal(key: &[u8], nonce: &[u8], extra: &[u8], text: &[u8], size: usize) -> Option<Vec<u8>> {
    let mut out = text.to_vec();
    let tag = match (fast(key), <&[u8; 12]>::try_from(nonce)) {
        (Some(cipher), Ok(nonce)) => {
            let mut tag = [0; 16];
            cipher.encrypt(nonce, extra, &mut out, &mut tag);
            tag
        }
        _ => gcm_crypt(key, nonce, extra, &mut out, true)?,
    };
    out.extend_from_slice(tag.get(..size)?);
    Some(out)
}

pub(super) fn gcm_open(key: &[u8], nonce: &[u8], extra: &[u8], sealed: &[u8], size: usize) -> Option<Vec<u8>> {
    let (text, tag) = sealed.split_at_checked(sealed.len().checked_sub(size)?)?;
    let mut out = text.to_vec();
    if let (Some(cipher), Ok(nonce), Ok(tag)) = (fast(key), <&[u8; 12]>::try_from(nonce), <&[u8; 16]>::try_from(tag)) {
        return cipher.decrypt(nonce, extra, &mut out, tag).then_some(out);
    }
    let expected = gcm_crypt(key, nonce, extra, &mut out, false)?;
    equal(expected.get(..size)?, tag).then_some(out)
}

/// Compare without telling by the time where the first difference is.
pub(super) fn equal(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |all, (a, b)| all | (a ^ b)) == 0
}

/// HMAC (RFC 2104) with a prepared key.
struct Hmac<'a> {
    hash: &'a str,
    inner: Vec<u8>,
    outer: Vec<u8>,
    block: usize,
}

impl<'a> Hmac<'a> {
    fn new(hash: &'a str, key: &[u8]) -> Option<Self> {
        let block = if matches!(hash, "SHA-384" | "SHA-512") { 128 } else { 64 };
        let mut key = if key.len() > block { digest(hash, key)? } else { key.to_vec() };
        key.resize(block, 0);
        let mixed = |with: u8| key.iter().map(|byte| byte ^ with).collect();
        Some(Hmac { hash, inner: mixed(0x36), outer: mixed(0x5C), block })
    }

    fn sign(&mut self, parts: &[&[u8]]) -> Option<Vec<u8>> {
        self.inner.truncate(self.block);
        parts.iter().for_each(|part| self.inner.extend_from_slice(part));
        let inside = digest(self.hash, &self.inner)?;
        self.outer.truncate(self.block);
        self.outer.extend_from_slice(&inside);
        digest(self.hash, &self.outer)
    }
}

pub(super) fn hmac(hash: &str, key: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    Hmac::new(hash, key)?.sign(&[data])
}

/// RFC 8018, 5.2.
pub(super) fn pbkdf2(hash: &str, password: &[u8], salt: &[u8], rounds: u32, size: usize) -> Option<Vec<u8>> {
    let mut mac = Hmac::new(hash, password)?;
    let mut out = Vec::new();
    let mut block = 1u32;
    while out.len() < size {
        let mut last = mac.sign(&[salt, &block.to_be_bytes()])?;
        let mut sum = last.clone();
        for _ in 1..rounds {
            last = mac.sign(&[&last])?;
            sum.iter_mut().zip(&last).for_each(|(sum, byte)| *sum ^= byte);
        }
        out.extend_from_slice(&sum);
        block += 1;
    }
    out.truncate(size);
    Some(out)
}

/// RFC 5869.
pub(super) fn hkdf(hash: &str, secret: &[u8], salt: &[u8], info: &[u8], size: usize) -> Option<Vec<u8>> {
    // A missing salt is a key of zeros, which HMAC adds by itself.
    let mut mac = Hmac::new(hash, &hmac(hash, salt, secret)?)?;
    let (mut out, mut last) = (Vec::new(), Vec::new());
    let mut count = 0u8;
    while out.len() < size {
        count = count.checked_add(1)?;
        last = mac.sign(&[&last, info, &[count]])?;
        out.extend_from_slice(&last);
    }
    out.truncate(size);
    Some(out)
}
