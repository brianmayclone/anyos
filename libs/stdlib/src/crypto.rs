//! Cryptographic utilities for user-space programs.

/// Compute MD5 hex digest of input bytes.
/// Returns a 32-byte array containing the hex characters.
pub fn md5_hex(input: &[u8]) -> [u8; 32] {
    let digest = md5(input);
    let mut hex = [0u8; 32];
    let hex_chars = b"0123456789abcdef";
    for (i, &byte) in digest.iter().enumerate() {
        hex[i * 2] = hex_chars[(byte >> 4) as usize];
        hex[i * 2 + 1] = hex_chars[(byte & 0xF) as usize];
    }
    hex
}

/// Compute raw MD5 digest (16 bytes).
pub fn md5(input: &[u8]) -> [u8; 16] {
    let mut state = Md5::new();
    state.update(input);
    state.finish()
}

/// Incremental checksums for legacy file formats such as MSI.
pub struct Md5 {
    state: [u32; 4],
    bytes: u64,
    partial: [u8; 64],
}

impl Md5 {
    pub fn new() -> Self {
        Self {
            state: [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476],
            bytes: 0,
            partial: [0; 64],
        }
    }

    pub fn update(&mut self, mut input: &[u8]) {
        let used = self.bytes as usize % 64;
        self.bytes = self.bytes.wrapping_add(input.len() as u64);
        if used != 0 {
            let take = input.len().min(64 - used);
            self.partial[used..used + take].copy_from_slice(&input[..take]);
            if used + take < 64 {
                return;
            }
            compress(&mut self.state, &self.partial);
            input = &input[take..];
        }
        let mut chunks = input.chunks_exact(64);
        for chunk in chunks.by_ref() {
            compress(&mut self.state, chunk);
        }
        let tail = chunks.remainder();
        self.partial[..tail.len()].copy_from_slice(tail);
    }

    pub fn finish(mut self) -> [u8; 16] {
        let used = self.bytes as usize % 64;
        self.partial[used..].fill(0);
        self.partial[used] = 0x80;
        if used >= 56 {
            compress(&mut self.state, &self.partial);
            self.partial.fill(0);
        }
        self.partial[56..].copy_from_slice(&self.bytes.wrapping_mul(8).to_le_bytes());
        compress(&mut self.state, &self.partial);
        let [a0, b0, c0, d0] = self.state;
        let mut result = [0u8; 16];
        result[0..4].copy_from_slice(&a0.to_le_bytes());
        result[4..8].copy_from_slice(&b0.to_le_bytes());
        result[8..12].copy_from_slice(&c0.to_le_bytes());
        result[12..16].copy_from_slice(&d0.to_le_bytes());
        result
    }
}

fn compress(state: &mut [u32; 4], chunk: &[u8]) {
    let [mut a0, mut b0, mut c0, mut d0] = *state;
    let s: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    let k: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613,
        0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193,
        0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d,
        0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
        0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122,
        0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
        0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244,
        0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb,
        0xeb86d391,
    ];

    let mut m = [0u32; 16];
    for (i, word) in m.iter_mut().enumerate() {
        let base = i * 4;
        *word = u32::from_le_bytes([
            chunk[base],
            chunk[base + 1],
            chunk[base + 2],
            chunk[base + 3],
        ]);
    }

    let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);

    for i in 0..64 {
        let (f, g) = match i {
            0..=15 => ((b & c) | ((!b) & d), i),
            16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
            32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
            _ => (c ^ (b | (!d)), (7 * i) % 16),
        };

        let temp = d;
        d = c;
        c = b;
        let sum = a.wrapping_add(f).wrapping_add(k[i]).wrapping_add(m[g]);
        b = b.wrapping_add(sum.rotate_left(s[i]));
        a = temp;
    }

    a0 = a0.wrapping_add(a);
    b0 = b0.wrapping_add(b);
    c0 = c0.wrapping_add(c);
    d0 = d0.wrapping_add(d);

    *state = [a0, b0, c0, d0];
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checksums_match_across_chunk_boundaries() {
        assert_eq!(&md5_hex(b""), b"d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(&md5_hex(b"abc"), b"900150983cd24fb0d6963f7d28e17f72");
        let text = [b'a'; 1000];
        let expected = md5(&text);
        assert_eq!(&md5_hex(&text), b"cabe45dcc9ae5b66ba86600cca6b8ba8");
        for width in 1..=129 {
            let mut state = Md5::new();
            for chunk in text.chunks(width) {
                state.update(chunk);
            }
            assert_eq!(state.finish(), expected);
        }
        assert_eq!(&md5_hex(&text[..56]), b"3b0c8ac703f828b04c6c197006d17218");
    }
}
