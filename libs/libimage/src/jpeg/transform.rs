// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! From the coefficients of a block to its samples: the inverse cosine
//! transform by Loeffler, Ligtenberg and Moschytz with whole numbers, as in
//! stb_image. Both versions give the same samples.

/// The coefficients of a block and the sum of their amounts.
pub(super) struct Block {
    pub(super) values: [i32; 64],
    pub(super) sum: u32,
}

/// With larger columns the numbers do not fit into 16 bits.
#[cfg(target_arch = "x86_64")]
const MOST_IN_COLUMN: u32 = 2900;

impl Block {
    pub(super) const fn new() -> Self {
        Block { values: [0; 64], sum: 0 }
    }

    #[inline(always)]
    pub(super) fn set(&mut self, place: usize, value: i32) {
        self.values[place & 63] = value;
        self.sum = self.sum.saturating_add(value.unsigned_abs());
    }

    /// Write the 8 rows of samples, `stride` bytes apart.
    #[inline]
    pub(super) fn write(&self, precision: u8, out: &mut [u8], stride: usize) {
        let out = &mut out[..stride * 7 + 8];
        if precision == 8 {
            if self.sum == self.values[0].unsigned_abs() && self.sum < 1 << 16 {
                // One colour.
                let sample = (((self.values[0] as i64) << 14) + (1 << 16) + (128 << 17)) >> 17;
                for row in out.chunks_mut(stride) {
                    row[..8].fill(sample.clamp(0, 255) as u8);
                }
                return;
            }
            #[cfg(target_arch = "x86_64")]
            if self.sum <= MOST_IN_COLUMN || (0..8).all(|x| {
                (0..8).fold(0u32, |sum, y| sum.saturating_add(self.values[y * 8 + x].unsigned_abs())) <= MOST_IN_COLUMN
            }) {
                // SAFETY: SSE2 belongs to x86-64, the rows are inside of `out`.
                unsafe { sse::write(&self.values, out, stride) };
                return;
            }
        }
        self.write_plain(precision, out, stride);
    }

    fn write_plain(&self, precision: u8, out: &mut [u8], stride: usize) {
        let mut block = self.values;
        for x in 0..8 {
            let column = core::array::from_fn(|y| block[y * 8 + x] as i64);
            for (y, value) in line(column, 512, 10).into_iter().enumerate() {
                block[y * 8 + x] = value;
            }
        }
        let bias = (1i64 << 16) + (1i64 << (precision - 1 + 17));
        for (y, row) in out.chunks_mut(stride).enumerate() {
            let samples = line(core::array::from_fn(|x| block[y * 8 + x] as i64), bias, 17);
            for (sample, value) in row.iter_mut().zip(samples) {
                *sample = (value >> (precision - 8)).clamp(0, 255) as u8;
            }
        }
    }
}

/// One row or column. The factors are fractions of 4096.
fn line(s: [i64; 8], bias: i64, shift: u32) -> [i32; 8] {
    let p1 = (s[2] + s[6]) * 2217;
    let t2 = p1 + s[6] * -7568;
    let t3 = p1 + s[2] * 3135;
    let (p0, p4) = ((s[0] + s[4]) << 12, (s[0] - s[4]) << 12);
    let x = [p0 + t3 + bias, p4 + t2 + bias, p4 - t2 + bias, p0 - t3 + bias];

    let p5 = (s[7] + s[3] + s[5] + s[1]) * 4816;
    let p1 = p5 + (s[7] + s[1]) * -3686;
    let p2 = p5 + (s[5] + s[3]) * -10498;
    let p3 = (s[7] + s[3]) * -8035;
    let p4 = (s[5] + s[1]) * -1598;
    let t = [s[1] * 6149 + p1 + p4, s[3] * 12586 + p2 + p3, s[5] * 8410 + p2 + p4, s[7] * 1223 + p1 + p3];
    core::array::from_fn(|i| if i < 4 { (x[i] + t[i]) >> shift } else { (x[7 - i] - t[7 - i]) >> shift } as i32)
}

#[cfg(target_arch = "x86_64")]
mod sse {
    use core::arch::x86_64::*;

    /// `a * p + b * q` of two rows, in 32 bits.
    #[inline(always)]
    unsafe fn turn(a: __m128i, b: __m128i, p: i16, q: i16) -> [__m128i; 2] {
        let factors = _mm_set1_epi32((q as i32) << 16 | p as u16 as i32);
        [_mm_madd_epi16(_mm_unpacklo_epi16(a, b), factors), _mm_madd_epi16(_mm_unpackhi_epi16(a, b), factors)]
    }

    #[inline(always)]
    unsafe fn add(a: [__m128i; 2], b: [__m128i; 2]) -> [__m128i; 2] {
        [_mm_add_epi32(a[0], b[0]), _mm_add_epi32(a[1], b[1])]
    }

    #[inline(always)]
    unsafe fn sub(a: [__m128i; 2], b: [__m128i; 2]) -> [__m128i; 2] {
        [_mm_sub_epi32(a[0], b[0]), _mm_sub_epi32(a[1], b[1])]
    }

    /// `line` for all columns at once.
    #[inline(always)]
    unsafe fn lines<const SHIFT: i32>(s: [__m128i; 8], bias: i32) -> [__m128i; 8] {
        let bias = [_mm_set1_epi32(bias); 2];
        let t2 = turn(s[2], s[6], 2217, 2217 - 7568);
        let t3 = turn(s[2], s[6], 2217 + 3135, 2217);
        let p0 = add(turn(s[0], s[4], 4096, 4096), bias);
        let p4 = add(turn(s[0], s[4], 4096, -4096), bias);
        let x = [add(p0, t3), add(p4, t2), sub(p4, t2), sub(p0, t3)];

        let (s17, s35) = (_mm_add_epi16(s[1], s[7]), _mm_add_epi16(s[3], s[5]));
        let p1 = turn(s17, s35, 4816 - 3686, 4816);
        let p2 = turn(s17, s35, 4816, 4816 - 10498);
        let t = [
            add(turn(s[1], s[5], 6149 - 1598, -1598), p1),
            add(turn(s[3], s[7], 12586 - 8035, -8035), p2),
            add(turn(s[1], s[5], -1598, 8410 - 1598), p2),
            add(turn(s[3], s[7], -8035, 1223 - 8035), p1),
        ];
        let narrow = |v: [__m128i; 2]| _mm_packs_epi32(_mm_srai_epi32::<SHIFT>(v[0]), _mm_srai_epi32::<SHIFT>(v[1]));
        [
            narrow(add(x[0], t[0])), narrow(add(x[1], t[1])), narrow(add(x[2], t[2])), narrow(add(x[3], t[3])),
            narrow(sub(x[3], t[3])), narrow(sub(x[2], t[2])), narrow(sub(x[1], t[1])), narrow(sub(x[0], t[0])),
        ]
    }

    /// Rows become columns.
    #[inline(always)]
    unsafe fn swap(r: [__m128i; 8]) -> [__m128i; 8] {
        let a: [__m128i; 4] = core::array::from_fn(|i| _mm_unpacklo_epi16(r[i], r[i + 4]));
        let b: [__m128i; 4] = core::array::from_fn(|i| _mm_unpackhi_epi16(r[i], r[i + 4]));
        let (c0, c1) = (_mm_unpacklo_epi16(a[0], a[2]), _mm_unpackhi_epi16(a[0], a[2]));
        let (c2, c3) = (_mm_unpacklo_epi16(a[1], a[3]), _mm_unpackhi_epi16(a[1], a[3]));
        let (c4, c5) = (_mm_unpacklo_epi16(b[0], b[2]), _mm_unpackhi_epi16(b[0], b[2]));
        let (c6, c7) = (_mm_unpacklo_epi16(b[1], b[3]), _mm_unpackhi_epi16(b[1], b[3]));
        [
            _mm_unpacklo_epi16(c0, c2), _mm_unpackhi_epi16(c0, c2), _mm_unpacklo_epi16(c1, c3), _mm_unpackhi_epi16(c1, c3),
            _mm_unpacklo_epi16(c4, c6), _mm_unpackhi_epi16(c4, c6), _mm_unpacklo_epi16(c5, c7), _mm_unpackhi_epi16(c5, c7),
        ]
    }

    /// `out` holds 8 rows of 8 samples, `stride` bytes apart.
    pub(super) unsafe fn write(block: &[i32; 64], out: &mut [u8], stride: usize) {
        let rows = core::array::from_fn(|y| {
            let row = block.as_ptr().add(y * 8);
            _mm_packs_epi32(_mm_loadu_si128(row.cast()), _mm_loadu_si128(row.add(4).cast()))
        });
        let columns = swap(lines::<10>(rows, 512));
        let rows = swap(lines::<17>(columns, (1 << 16) + (128 << 17)));
        for y in 0..8 {
            _mm_storel_epi64(out.as_mut_ptr().add(y * stride).cast(), _mm_packus_epi16(rows[y], rows[y]));
        }
    }
}

#[cfg(all(test, feature = "host"))]
#[test]
fn both_transforms_give_the_same_samples() {
    let mut seed = 7u32;
    let mut next = |most: i32| { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); (seed >> 8) as i32 % (2 * most + 1) - most };
    for round in 0..200_000 {
        let mut block = Block::new();
        let most = [3, 60, 700, 2900, 9000, 40_000_000][round % 6];
        for _ in 0..[1, 2, 5, 64][round / 6 % 4] {
            let (place, value) = (next(31) + 31, next(most));
            if block.values[place as usize] == 0 {
                block.set(place as usize, value);
            }
        }
        let (mut fast, mut plain) = ([0u8; 64], [0u8; 64]);
        block.write(8, &mut fast, 8);
        block.write_plain(8, &mut plain, 8);
        assert!(fast == plain, "{:?}", block.values);
    }
}
