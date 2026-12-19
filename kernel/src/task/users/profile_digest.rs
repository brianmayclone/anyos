//! Directory configuration integrity. Compare the digest of the complete file,
//! preserving every byte, including the optional final newline.
use sha2::{Digest, Sha256};

pub(super) fn matches(data: &[u8], expected: &str) -> bool {
    const HEX: &[u8] = b"0123456789abcdef";
    let digest = Sha256::digest(data);
    expected.len() == 64
        && digest
            .iter()
            .zip(expected.as_bytes().chunks_exact(2))
            .all(|(&b, pair)| pair == [HEX[(b >> 4) as usize], HEX[(b & 15) as usize]])
}
