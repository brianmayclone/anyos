//! Encrypted packets. Both methods also protect against changes, so there is
//! no separate MAC.

use crate::{wipe, Error, Random};
use alloc::vec::Vec;
use libtls::crypto::{chacha20, gcm::AesGcm, poly1305};

/// Largest packet taken. Servers send up to about 32 KiB of data in one.
const MAX_PACKET: usize = 256 * 1024;
const TAG: usize = 16;

pub(crate) enum Cipher {
    None,
    ChaCha { data: [u8; 32], length: [u8; 32] },
    Gcm { key: AesGcm, nonce: [u8; 12] },
}

impl Drop for Cipher {
    fn drop(&mut self) {
        if let Cipher::ChaCha { data, length } = self {
            wipe(data);
            wipe(length);
        }
    }
}

impl Cipher {
    /// Bytes of key and nonce that [`Cipher::new`] needs.
    pub fn sizes(name: &str) -> (usize, usize) {
        if name == CHACHA { (64, 0) } else { (32, 12) }
    }

    pub fn new(name: &str, key: &[u8], nonce: &[u8]) -> Option<Self> {
        Some(if name == CHACHA {
            Cipher::ChaCha { data: key.get(..32)?.try_into().ok()?, length: key.get(32..64)?.try_into().ok()? }
        } else {
            Cipher::Gcm { key: AesGcm::new_256(key.try_into().ok()?), nonce: nonce.try_into().ok()? }
        })
    }

    /// Appends the packet with `payload` to `out`.
    pub fn seal(&mut self, seq: u32, payload: &[u8], random: Random, out: &mut Vec<u8>) -> Result<(), Error> {
        let (block, counted) = match self {
            Cipher::None => (8, 5),
            Cipher::ChaCha { .. } => (8, 1),
            Cipher::Gcm { .. } => (16, 1),
        };
        let mut padding = block - (payload.len() + counted) % block;
        if padding < 4 {
            padding += block;
        }
        let start = out.len();
        out.extend_from_slice(&((1 + payload.len() + padding) as u32).to_be_bytes());
        out.push(padding as u8);
        out.extend_from_slice(payload);
        let end = out.len();
        out.resize(end + padding, 0);
        if !random(&mut out[end..]) {
            return Err(Error::Random);
        }
        let packet = &mut out[start..];
        let tag = match self {
            Cipher::None => return Ok(()),
            Cipher::ChaCha { data, length } => {
                let nonce = chacha_nonce(seq);
                chacha20::chacha20_crypt(length, 0, &nonce, &mut packet[..4]);
                chacha20::chacha20_crypt(data, 1, &nonce, &mut packet[4..]);
                poly1305::poly1305(&poly_key(data, &nonce), packet)
            }
            Cipher::Gcm { key, nonce } => {
                let (length, rest) = packet.split_at_mut(4);
                let mut tag = [0; TAG];
                key.encrypt(nonce, length, rest, &mut tag);
                next(nonce);
                tag
            }
        };
        out.extend_from_slice(&tag);
        Ok(())
    }

    /// Payload of the first packet in `input` and the bytes it used. `None`
    /// if it is not complete.
    pub fn open(&mut self, seq: u32, input: &mut [u8]) -> Result<Option<(Vec<u8>, usize)>, Error> {
        if input.len() < 4 {
            return Ok(None);
        }
        let mut head: [u8; 4] = input[..4].try_into().unwrap();
        if let Cipher::ChaCha { length, .. } = self {
            chacha20::chacha20_crypt(length, 0, &chacha_nonce(seq), &mut head);
        }
        let length = u32::from_be_bytes(head) as usize;
        let (block, counted, tag_length) = match self {
            Cipher::None => (8, 4, 0),
            Cipher::ChaCha { .. } => (8, 0, TAG),
            Cipher::Gcm { .. } => (16, 0, TAG),
        };
        if length < 6 || length > MAX_PACKET || (length + counted) % block != 0 {
            // A wrong length is also what a damaged packet looks like.
            return Err(if tag_length == 0 { Error::Protocol("length of a packet") } else { Error::Integrity });
        }
        let used = 4 + length + tag_length;
        if input.len() < used {
            return Ok(None);
        }
        let (packet, tag) = input[..used].split_at_mut(4 + length);
        match self {
            Cipher::None => {}
            Cipher::ChaCha { data, .. } => {
                let nonce = chacha_nonce(seq);
                let wanted = poly1305::poly1305(&poly_key(data, &nonce), packet);
                if wanted.iter().zip(tag.iter()).fold(0, |all, (a, b)| all | (a ^ b)) != 0 {
                    return Err(Error::Integrity);
                }
                chacha20::chacha20_crypt(data, 1, &nonce, &mut packet[4..]);
            }
            Cipher::Gcm { key, nonce } => {
                let (length, rest) = packet.split_at_mut(4);
                let tag: &[u8; TAG] = (&*tag).try_into().unwrap();
                if !key.decrypt(nonce, length, rest, tag) {
                    return Err(Error::Integrity);
                }
                next(nonce);
            }
        }
        let padding = packet[4] as usize;
        if padding < 4 || padding + 2 > length {
            return Err(Error::Protocol("padding of a packet"));
        }
        Ok(Some((packet[5..4 + length - padding].to_vec(), used)))
    }
}

pub(crate) const CHACHA: &str = "chacha20-poly1305@openssh.com";
pub(crate) const GCM: &str = "aes256-gcm@openssh.com";

/// The original ChaCha20 with a counter and a nonce of 64 bits each. The
/// upper half of the counter stays 0.
fn chacha_nonce(seq: u32) -> [u8; 12] {
    let mut nonce = [0; 12];
    nonce[8..].copy_from_slice(&seq.to_be_bytes());
    nonce
}

fn poly_key(key: &[u8; 32], nonce: &[u8; 12]) -> [u8; 32] {
    chacha20::chacha20_block(key, 0, nonce)[..32].try_into().unwrap()
}

fn next(nonce: &mut [u8; 12]) {
    let count = u64::from_be_bytes(nonce[4..].try_into().unwrap()).wrapping_add(1);
    nonce[4..].copy_from_slice(&count.to_be_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn random(buf: &mut [u8]) -> bool {
        buf.fill(7);
        true
    }

    fn both() -> [[Cipher; 2]; 3] {
        let new = |name| Cipher::new(name, &(0..Cipher::sizes(name).0 as u8).collect::<Vec<_>>(), &[0xff; 12][..Cipher::sizes(name).1]).unwrap();
        [[Cipher::None, Cipher::None], [new(CHACHA), new(CHACHA)], [new(GCM), new(GCM)]]
    }

    #[test]
    fn there_and_back() {
        for [mut a, mut b] in both() {
            let mut bytes = Vec::new();
            for length in 1..40 {
                a.seal(length, &vec![length as u8; length as usize], random, &mut bytes).unwrap();
            }
            for length in 1..40 {
                assert_eq!(b.open(length, &mut bytes[..3]), Ok(None));
                let (payload, used) = b.open(length, &mut bytes).unwrap().unwrap();
                assert_eq!(payload, vec![length as u8; length as usize]);
                bytes.drain(..used);
            }
            assert!(bytes.is_empty());
        }
    }

    #[test]
    fn changes_are_found() {
        for index in 1..3 {
            for at in 0..36 {
                let [mut a, mut b] = both().into_iter().nth(index).unwrap();
                let mut bytes = Vec::new();
                a.seal(1, b"hello", random, &mut bytes).unwrap();
                let at = at % bytes.len();
                bytes[at] ^= 1;
                bytes.resize(MAX_PACKET + 64, 0);
                assert_eq!(b.open(1, &mut bytes), Err(Error::Integrity), "byte {at}");
            }
            // The same packet with another number, as after a removed one.
            let [mut a, mut b] = both().into_iter().nth(1).unwrap();
            let mut bytes = Vec::new();
            a.seal(1, b"hello", random, &mut bytes).unwrap();
            bytes.resize(MAX_PACKET + 64, 0);
            assert_eq!(b.open(2, &mut bytes), Err(Error::Integrity));
        }
    }

    #[test]
    fn broken_lengths() {
        for head in [[0, 0, 0, 0], [0xff, 0xff, 0xff, 0xff], [0, 0, 0, 13]] {
            let mut bytes = [0; 64];
            bytes[..4].copy_from_slice(&head);
            assert!(Cipher::None.open(0, &mut bytes).is_err());
        }
        // Padding longer than the packet
        let mut bytes = [0xff; 64];
        bytes[..4].copy_from_slice(&[0, 0, 0, 12]);
        assert!(Cipher::None.open(0, &mut bytes).is_err());
    }
}
