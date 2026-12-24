//! AES-GCM with the AES and PCLMULQDQ instructions. Eight blocks go through
//! the processor side by side. Unlike the tables of the portable version the
//! time does not depend on key or data.
//!
//! GHASH follows Intel's "Carry-Less Multiplication Instruction and its Usage
//! for Computing the GCM Mode": products are summed and reduced once.

use core::arch::x86_64::*;

const WIDE: usize = 8;

/// Round keys and the powers H^1 to H^8 of the hash key.
pub(super) struct Keys {
    round: [__m128i; 15],
    rounds: usize,
    power: [__m128i; WIDE],
}

#[target_feature(enable = "ssse3")]
unsafe fn swap(v: __m128i) -> __m128i {
    _mm_shuffle_epi8(v, _mm_set_epi8(0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15))
}

/// Low, middle and high part of a product that is not reduced yet.
#[inline]
#[target_feature(enable = "pclmulqdq")]
unsafe fn product(a: __m128i, b: __m128i) -> (__m128i, __m128i, __m128i) {
    (
        _mm_clmulepi64_si128(a, b, 0x00),
        _mm_xor_si128(_mm_clmulepi64_si128(a, b, 0x10), _mm_clmulepi64_si128(a, b, 0x01)),
        _mm_clmulepi64_si128(a, b, 0x11),
    )
}

#[inline]
#[target_feature(enable = "pclmulqdq")]
unsafe fn reduce((low, middle, high): (__m128i, __m128i, __m128i)) -> __m128i {
    let mut low = _mm_xor_si128(low, _mm_slli_si128(middle, 8));
    let mut high = _mm_xor_si128(high, _mm_srli_si128(middle, 8));
    // The bits are reflected, so the product moves up by one.
    let (carry_low, carry_high) = (_mm_srli_epi32(low, 31), _mm_srli_epi32(high, 31));
    low = _mm_or_si128(_mm_slli_epi32(low, 1), _mm_slli_si128(carry_low, 4));
    high = _mm_or_si128(_mm_slli_epi32(high, 1), _mm_slli_si128(carry_high, 4));
    high = _mm_or_si128(high, _mm_srli_si128(carry_low, 12));
    // Modulo x^128 + x^7 + x^2 + x + 1
    let up = _mm_xor_si128(
        _mm_xor_si128(_mm_slli_epi32(low, 31), _mm_slli_epi32(low, 30)),
        _mm_slli_epi32(low, 25),
    );
    low = _mm_xor_si128(low, _mm_slli_si128(up, 12));
    let down = _mm_xor_si128(
        _mm_xor_si128(_mm_srli_epi32(low, 1), _mm_srli_epi32(low, 2)),
        _mm_xor_si128(_mm_srli_epi32(low, 7), _mm_srli_si128(up, 4)),
    );
    _mm_xor_si128(high, _mm_xor_si128(low, down))
}

/// `key` as the portable version expands it. The caller has checked the CPU.
#[target_feature(enable = "aes,pclmulqdq,ssse3,sse4.1")]
pub(super) unsafe fn keys(key: &[[u8; 16]; 15], rounds: usize) -> Keys {
    let round = core::array::from_fn(|i| _mm_loadu_si128(key[i].as_ptr().cast()));
    let mut keys = Keys { round, rounds, power: [_mm_setzero_si128(); WIDE] };
    let h = swap(encrypt(&keys, _mm_setzero_si128()));
    keys.power[0] = h;
    for i in 1..WIDE {
        keys.power[i] = reduce(product(keys.power[i - 1], h));
    }
    keys
}

#[inline]
#[target_feature(enable = "aes")]
unsafe fn encrypt(keys: &Keys, block: __m128i) -> __m128i {
    let mut block = _mm_xor_si128(block, keys.round[0]);
    for key in &keys.round[1..keys.rounds] {
        block = _mm_aesenc_si128(block, *key);
    }
    _mm_aesenclast_si128(block, keys.round[keys.rounds])
}

/// Counter mode from block 2, the first one that carries data.
#[target_feature(enable = "aes,ssse3,sse4.1")]
pub(super) unsafe fn crypt(keys: &Keys, nonce: &[u8; 12], data: &mut [u8]) {
    let mut start = [0; 16];
    start[..12].copy_from_slice(nonce);
    let start = _mm_loadu_si128(start.as_ptr().cast());
    let block = |n: u32| _mm_insert_epi32(start, n.swap_bytes() as i32, 3);
    let mut n = 2u32;
    let mut wide = data.chunks_exact_mut(WIDE * 16);
    for chunk in &mut wide {
        let mut b: [__m128i; WIDE] =
            core::array::from_fn(|i| _mm_xor_si128(block(n.wrapping_add(i as u32)), keys.round[0]));
        n = n.wrapping_add(WIDE as u32);
        for key in &keys.round[1..keys.rounds] {
            for b in &mut b {
                *b = _mm_aesenc_si128(*b, *key);
            }
        }
        for (b, out) in b.iter().zip(chunk.chunks_exact_mut(16)) {
            let stream = _mm_aesenclast_si128(*b, keys.round[keys.rounds]);
            let out = out.as_mut_ptr().cast::<__m128i>();
            _mm_storeu_si128(out, _mm_xor_si128(_mm_loadu_si128(out), stream));
        }
    }
    for chunk in wide.into_remainder().chunks_mut(16) {
        let mut stream = [0u8; 16];
        _mm_storeu_si128(stream.as_mut_ptr().cast(), encrypt(keys, block(n)));
        n = n.wrapping_add(1);
        for (out, key) in chunk.iter_mut().zip(stream) {
            *out ^= key;
        }
    }
}

#[target_feature(enable = "pclmulqdq,ssse3")]
unsafe fn absorb(keys: &Keys, mut y: __m128i, data: &[u8]) -> __m128i {
    let wide = data.chunks_exact(WIDE * 16);
    let rest = wide.remainder();
    for chunk in wide {
        let at = |i: usize| swap(_mm_loadu_si128(chunk.as_ptr().add(i * 16).cast()));
        let mut sum = product(_mm_xor_si128(y, at(0)), keys.power[WIDE - 1]);
        for i in 1..WIDE {
            let p = product(at(i), keys.power[WIDE - 1 - i]);
            sum = (_mm_xor_si128(sum.0, p.0), _mm_xor_si128(sum.1, p.1), _mm_xor_si128(sum.2, p.2));
        }
        y = reduce(sum);
    }
    for chunk in rest.chunks(16) {
        let mut block = [0u8; 16];
        block[..chunk.len()].copy_from_slice(chunk);
        let block = swap(_mm_loadu_si128(block.as_ptr().cast()));
        y = reduce(product(_mm_xor_si128(y, block), keys.power[0]));
    }
    y
}

#[target_feature(enable = "aes,pclmulqdq,ssse3,sse4.1")]
pub(super) unsafe fn tag(keys: &Keys, nonce: &[u8; 12], aad: &[u8], data: &[u8]) -> [u8; 16] {
    let y = absorb(keys, absorb(keys, _mm_setzero_si128(), aad), data);
    let bits = _mm_set_epi64x((aad.len() as u64 * 8) as i64, (data.len() as u64 * 8) as i64);
    let y = swap(reduce(product(_mm_xor_si128(y, bits), keys.power[0])));
    let mut first = [0; 16];
    first[..12].copy_from_slice(nonce);
    first[15] = 1;
    let mut tag = [0; 16];
    let mask = encrypt(keys, _mm_loadu_si128(first.as_ptr().cast()));
    _mm_storeu_si128(tag.as_mut_ptr().cast(), _mm_xor_si128(y, mask));
    tag
}
