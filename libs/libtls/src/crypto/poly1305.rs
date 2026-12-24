//! Poly1305 MAC (RFC 8439).
//!
//! One-time authenticator using a 256-bit key (r || s). The number is kept in
//! limbs of 44, 44 and 42 bits.

pub const TAG_SIZE: usize = 16;

const M44: u64 = (1 << 44) - 1;
const M42: u64 = (1 << 42) - 1;

struct Poly1305 {
    r: [u64; 3],
    s: [u64; 2],
    h: [u64; 3],
}

impl Poly1305 {
    /// The first 16 bytes of the key are `r` (clamped), the last 16 are `s`.
    fn new(key: &[u8; 32]) -> Self {
        let (t0, t1) = (le_u64(&key[0..8]), le_u64(&key[8..16]));
        Self {
            r: [
                t0 & 0xffc_0fff_ffff,
                (t0 >> 44 | t1 << 20) & 0xfff_ffc0_ffff,
                t1 >> 24 & 0x0ff_ffff_c0f,
            ],
            s: [le_u64(&key[16..24]), le_u64(&key[24..32])],
            h: [0; 3],
        }
    }

    /// `top` is the bit above a full block.
    #[inline(always)]
    fn block(&mut self, block: &[u8], top: u64) {
        let (t0, t1) = (le_u64(&block[0..8]), le_u64(&block[8..16]));
        let [r0, r1, r2] = self.r;
        let (s1, s2) = (r1 * 20, r2 * 20);
        let h0 = self.h[0] + (t0 & M44);
        let h1 = self.h[1] + ((t0 >> 44 | t1 << 20) & M44);
        let h2 = self.h[2] + (t1 >> 24 | top << 40);
        let mul = |a: u64, b: u64| a as u128 * b as u128;
        let d0 = mul(h0, r0) + mul(h1, s2) + mul(h2, s1);
        let d1 = mul(h0, r1) + mul(h1, r0) + mul(h2, s2) + (d0 >> 44);
        let d2 = mul(h0, r2) + mul(h1, r1) + mul(h2, r0) + (d1 >> 44);
        let low = (d0 as u64 & M44) + (d2 >> 42) as u64 * 5;
        self.h = [low & M44, (d1 as u64 & M44) + (low >> 44), d2 as u64 & M42];
    }

    /// Whole blocks. The last one is filled up with zeros.
    fn padded(&mut self, data: &[u8]) {
        let blocks = data.chunks_exact(16);
        let rest = blocks.remainder();
        for block in blocks {
            self.block(block, 1);
        }
        if !rest.is_empty() {
            let mut last = [0; 16];
            last[..rest.len()].copy_from_slice(rest);
            self.block(&last, 1);
        }
    }

    fn finish(self) -> [u8; TAG_SIZE] {
        let [mut h0, mut h1, mut h2] = self.h;
        for _ in 0..2 {
            h1 += h0 >> 44;
            h0 &= M44;
            h2 += h1 >> 44;
            h1 &= M44;
            h0 += (h2 >> 42) * 5;
            h2 &= M42;
        }
        h1 += h0 >> 44;
        h0 &= M44;
        // Subtract 2^130 - 5 if that leaves no borrow.
        let g0 = h0 + 5;
        let g1 = h1 + (g0 >> 44);
        let g2 = (h2 + (g1 >> 44)).wrapping_sub(1 << 42);
        let keep = (g2 >> 63).wrapping_neg();
        h0 = h0 & keep | g0 & M44 & !keep;
        h1 = h1 & keep | g1 & M44 & !keep;
        h2 = h2 & keep | g2 & M42 & !keep;
        let number = h0 as u128 | (h1 as u128) << 44 | (h2 as u128) << 88;
        let s = self.s[0] as u128 | (self.s[1] as u128) << 64;
        number.wrapping_add(s).to_le_bytes()
    }
}

/// Compute Poly1305 MAC.
pub fn poly1305(key: &[u8; 32], msg: &[u8]) -> [u8; TAG_SIZE] {
    let mut mac = Poly1305::new(key);
    let blocks = msg.chunks_exact(16);
    let rest = blocks.remainder();
    for block in blocks {
        mac.block(block, 1);
    }
    if !rest.is_empty() {
        let mut last = [0; 16];
        last[..rest.len()].copy_from_slice(rest);
        last[rest.len()] = 1;
        mac.block(&last, 0);
    }
    mac.finish()
}

/// The construction of RFC 8439 Section 2.8:
/// AAD || pad(AAD) || ciphertext || pad(CT) || len(AAD) || len(CT)
pub(super) fn aead(key: &[u8; 32], aad: &[u8], data: &[u8]) -> [u8; TAG_SIZE] {
    let mut mac = Poly1305::new(key);
    mac.padded(aad);
    mac.padded(data);
    let mut lengths = [0; 16];
    lengths[..8].copy_from_slice(&(aad.len() as u64).to_le_bytes());
    lengths[8..].copy_from_slice(&(data.len() as u64).to_le_bytes());
    mac.block(&lengths, 1);
    mac.finish()
}

#[inline(always)]
fn le_u64(data: &[u8]) -> u64 {
    u64::from_le_bytes([data[0], data[1], data[2], data[3], data[4], data[5], data[6], data[7]])
}

#[cfg(test)]
mod tests {
    use super::poly1305;

    #[test]
    fn rfc8439_test_vector() {
        let key = [
            0x85, 0xd6, 0xbe, 0x78, 0x57, 0x55, 0x6d, 0x33, 0x7f, 0x44, 0x52, 0xfe, 0x42, 0xd5,
            0x06, 0xa8, 0x01, 0x03, 0x80, 0x8a, 0xfb, 0x0d, 0xb2, 0xfd, 0x4a, 0xbf, 0xf6, 0xaf,
            0x41, 0x49, 0xf5, 0x1b,
        ];
        let msg = b"Cryptographic Forum Research Group";
        let expected = [
            0xa8, 0x06, 0x1d, 0xc1, 0x30, 0x51, 0x36, 0xc6, 0xc2, 0x2b, 0x8b, 0xaf, 0x0c, 0x01,
            0x27, 0xa9,
        ];

        assert_eq!(poly1305(&key, msg), expected);
    }
}
