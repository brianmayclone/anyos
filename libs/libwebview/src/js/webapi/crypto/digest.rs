//! SHA-1 and SHA-2 (FIPS 180-4) for `crypto.subtle`.

use alloc::vec::Vec;

/// https://www.w3.org/TR/SRI/#does-response-match-metadatalist
///
/// Only the strongest listed algorithm counts. Text without any known hash
/// demands nothing, but a response the page may not read never matches.
pub(in crate::js) fn integrity_matches(metadata: &str, body: &[u8], readable: bool) -> bool {
    let hashes = || metadata.split_ascii_whitespace().filter_map(|item| {
        let (name, value) = item.split_once('-')?;
        let strength = ["sha256", "sha384", "sha512"].iter().position(|known| name.eq_ignore_ascii_case(known))?;
        Some((strength, value.split('?').next().unwrap_or("")))
    });
    let Some(strongest) = hashes().map(|(strength, _)| strength).max() else { return true };
    if !readable {
        return false;
    }
    let Some(actual) = digest(["SHA-256", "SHA-384", "SHA-512"][strongest], body) else { return false };
    let actual = crate::js::websocket::base64_encode(&actual);
    hashes().any(|(strength, value)| {
        strength == strongest
            && value.replace('-', "+").replace('_', "/").trim_end_matches('=') == actual.trim_end_matches('=')
    })
}

pub(super) fn digest(name: &str, data: &[u8]) -> Option<Vec<u8>> {
    Some(match name {
        "SHA-1" => sha1(data),
        "SHA-256" => sha256(data),
        "SHA-384" => sha512(data, &INIT_384, 48),
        "SHA-512" => sha512(data, &INIT_512, 64),
        _ => return None,
    })
}

fn padded(data: &[u8], block: usize) -> Vec<u8> {
    let mut out = data.to_vec();
    out.push(0x80);
    while out.len() % block != block - 8 {
        out.push(0);
    }
    out.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    out
}

pub(in crate::js) fn sha1(data: &[u8]) -> Vec<u8> {
    let mut h: [u32; 5] = [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0];
    for block in padded(data, 64).chunks_exact(64) {
        let mut w = [0u32; 80];
        for (slot, word) in w.iter_mut().zip(block.chunks_exact(4)) {
            *slot = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, word) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5a827999),
                20..=39 => (b ^ c ^ d, 0x6ed9eba1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8f1bbcdc),
                _ => (b ^ c ^ d, 0xca62c1d6u32),
            };
            let next = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*word);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = next;
        }
        for (slot, value) in h.iter_mut().zip([a, b, c, d, e]) {
            *slot = slot.wrapping_add(value);
        }
    }
    h.iter().flat_map(|v| v.to_be_bytes()).collect()
}

/// The first 64 bits of the fractional parts of the cube roots of the first
/// 80 primes. SHA-256 uses the upper half of the first 64.
const K: [u64; 80] = [
    0x428a2f98d728ae22, 0x7137449123ef65cd, 0xb5c0fbcfec4d3b2f, 0xe9b5dba58189dbbc, 0x3956c25bf348b538,
    0x59f111f1b605d019, 0x923f82a4af194f9b, 0xab1c5ed5da6d8118, 0xd807aa98a3030242, 0x12835b0145706fbe,
    0x243185be4ee4b28c, 0x550c7dc3d5ffb4e2, 0x72be5d74f27b896f, 0x80deb1fe3b1696b1, 0x9bdc06a725c71235,
    0xc19bf174cf692694, 0xe49b69c19ef14ad2, 0xefbe4786384f25e3, 0x0fc19dc68b8cd5b5, 0x240ca1cc77ac9c65,
    0x2de92c6f592b0275, 0x4a7484aa6ea6e483, 0x5cb0a9dcbd41fbd4, 0x76f988da831153b5, 0x983e5152ee66dfab,
    0xa831c66d2db43210, 0xb00327c898fb213f, 0xbf597fc7beef0ee4, 0xc6e00bf33da88fc2, 0xd5a79147930aa725,
    0x06ca6351e003826f, 0x142929670a0e6e70, 0x27b70a8546d22ffc, 0x2e1b21385c26c926, 0x4d2c6dfc5ac42aed,
    0x53380d139d95b3df, 0x650a73548baf63de, 0x766a0abb3c77b2a8, 0x81c2c92e47edaee6, 0x92722c851482353b,
    0xa2bfe8a14cf10364, 0xa81a664bbc423001, 0xc24b8b70d0f89791, 0xc76c51a30654be30, 0xd192e819d6ef5218,
    0xd69906245565a910, 0xf40e35855771202a, 0x106aa07032bbd1b8, 0x19a4c116b8d2d0c8, 0x1e376c085141ab53,
    0x2748774cdf8eeb99, 0x34b0bcb5e19b48a8, 0x391c0cb3c5c95a63, 0x4ed8aa4ae3418acb, 0x5b9cca4f7763e373,
    0x682e6ff3d6b2b8a3, 0x748f82ee5defb2fc, 0x78a5636f43172f60, 0x84c87814a1f0ab72, 0x8cc702081a6439ec,
    0x90befffa23631e28, 0xa4506cebde82bde9, 0xbef9a3f7b2c67915, 0xc67178f2e372532b, 0xca273eceea26619c,
    0xd186b8c721c0c207, 0xeada7dd6cde0eb1e, 0xf57d4f7fee6ed178, 0x06f067aa72176fba, 0x0a637dc5a2c898a6,
    0x113f9804bef90dae, 0x1b710b35131c471b, 0x28db77f523047d84, 0x32caab7b40c72493, 0x3c9ebe0a15c9bebc,
    0x431d67c49c100d4c, 0x4cc5d4becb3e42b6, 0x597f299cfc657e2a, 0x5fcb6fab3ad6faec, 0x6c44198c4a475817,
];

fn sha256(data: &[u8]) -> Vec<u8> {
    let mut h: [u32; 8] = core::array::from_fn(|i| (INIT_512[i] >> 32) as u32);
    for block in padded(data, 64).chunks_exact(64) {
        let mut w = [0u32; 64];
        for (slot, word) in w.iter_mut().zip(block.chunks_exact(4)) {
            *slot = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let a = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let b = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(a).wrapping_add(w[i - 7]).wrapping_add(b);
        }
        let mut s = h;
        for i in 0..64 {
            let [a, b, c, d, e, f, g, last] = s;
            let x = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let y = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let t = last.wrapping_add(x).wrapping_add((e & f) ^ (!e & g))
                .wrapping_add((K[i] >> 32) as u32).wrapping_add(w[i]);
            let u = y.wrapping_add((a & b) ^ (a & c) ^ (b & c));
            s = [t.wrapping_add(u), a, b, c, d.wrapping_add(t), e, f, g];
        }
        for (slot, value) in h.iter_mut().zip(s) {
            *slot = slot.wrapping_add(value);
        }
    }
    h.iter().flat_map(|v| v.to_be_bytes()).collect()
}

const INIT_512: [u64; 8] = [
    0x6a09e667f3bcc908, 0xbb67ae8584caa73b, 0x3c6ef372fe94f82b, 0xa54ff53a5f1d36f1, 0x510e527fade682d1,
    0x9b05688c2b3e6c1f, 0x1f83d9abfb41bd6b, 0x5be0cd19137e2179,
];
const INIT_384: [u64; 8] = [
    0xcbbb9d5dc1059ed8, 0x629a292a367cd507, 0x9159015a3070dd17, 0x152fecd8f70e5939, 0x67332667ffc00b31,
    0x8eb44a8768581511, 0xdb0c2e0d64f98fa7, 0x47b5481dbefa4fa4,
];

fn sha512(data: &[u8], init: &[u64; 8], len: usize) -> Vec<u8> {
    let mut h = *init;
    // The length field has 128 bits, its upper half is always zero here.
    let mut input = data.to_vec();
    input.push(0x80);
    while input.len() % 128 != 120 {
        input.push(0);
    }
    input.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    if (data.len() + 1) % 128 > 112 && (data.len() + 1) % 128 <= 120 {
        // The zero half did not fit: move the length into another block.
        let at = input.len() - 8;
        input.truncate(at);
        input.resize(at + 128, 0);
        input.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    }
    for block in input.chunks_exact(128) {
        let mut w = [0u64; 80];
        for (slot, word) in w.iter_mut().zip(block.chunks_exact(8)) {
            *slot = u64::from_be_bytes(core::array::from_fn(|i| word[i]));
        }
        for i in 16..80 {
            let a = w[i - 15].rotate_right(1) ^ w[i - 15].rotate_right(8) ^ (w[i - 15] >> 7);
            let b = w[i - 2].rotate_right(19) ^ w[i - 2].rotate_right(61) ^ (w[i - 2] >> 6);
            w[i] = w[i - 16].wrapping_add(a).wrapping_add(w[i - 7]).wrapping_add(b);
        }
        let mut s = h;
        for i in 0..80 {
            let [a, b, c, d, e, f, g, last] = s;
            let x = e.rotate_right(14) ^ e.rotate_right(18) ^ e.rotate_right(41);
            let y = a.rotate_right(28) ^ a.rotate_right(34) ^ a.rotate_right(39);
            let t = last.wrapping_add(x).wrapping_add((e & f) ^ (!e & g)).wrapping_add(K[i]).wrapping_add(w[i]);
            let u = y.wrapping_add((a & b) ^ (a & c) ^ (b & c));
            s = [t.wrapping_add(u), a, b, c, d.wrapping_add(t), e, f, g];
        }
        for (slot, value) in h.iter_mut().zip(s) {
            *slot = slot.wrapping_add(value);
        }
    }
    let mut out: Vec<u8> = h.iter().flat_map(|v| v.to_be_bytes()).collect();
    out.truncate(len);
    out
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::digest;

    #[test]
    fn matches_the_system_tools_across_block_boundaries() {
        use std::io::Write;
        for (name, tool) in [("SHA-1", "sha1sum"), ("SHA-256", "sha256sum"), ("SHA-384", "sha384sum"), ("SHA-512", "sha512sum")] {
            for len in [0usize, 3, 55, 56, 63, 64, 110, 111, 112, 119, 120, 127, 128, 239, 240, 247, 1000] {
                let data: alloc::vec::Vec<u8> = (0..len).map(|i| (i * 7) as u8).collect();
                let mut child = std::process::Command::new(tool)
                    .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().unwrap();
                child.stdin.take().unwrap().write_all(&data).unwrap();
                let out = child.wait_with_output().unwrap().stdout;
                let got: alloc::string::String = digest(name, &data).unwrap().iter().map(|b| alloc::format!("{b:02x}")).collect();
                assert_eq!(got, core::str::from_utf8(&out).unwrap().split(' ').next().unwrap(), "{name} {len}");
            }
        }
    }
}

#[cfg(test)]
pub(in crate::js) fn sha256_of(data: &[u8]) -> Vec<u8> {
    sha256(data)
}
