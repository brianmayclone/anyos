// SPDX-License-Identifier: MIT
//! Operations on floating point numbers that `core` does not have.
//!
//! All results for 32-bit numbers are exact when they are worked out with
//! 64 bits, except for `min` and `max` of zeros, which only need the sign.

const SIGN: u64 = 1 << 63;
/// From here on all numbers are whole.
const WHOLE: f64 = 4503599627370496.0;

fn with_sign(x: f64, sign: f64) -> f64 {
    f64::from_bits(x.to_bits() & !SIGN | sign.to_bits() & SIGN)
}

fn size(x: f64) -> f64 {
    f64::from_bits(x.to_bits() & !SIGN)
}

/// Something is done to numbers that are not whole yet, and the sign stays.
#[inline]
fn whole(x: f64, round: impl Fn(f64) -> f64) -> f64 {
    if x != x {
        x + x
    } else if size(x) >= WHOLE {
        x
    } else {
        with_sign(round(x), x)
    }
}

pub(crate) fn trunc(x: f64) -> f64 {
    whole(x, |x| x as i64 as f64)
}

pub(crate) fn floor(x: f64) -> f64 {
    whole(x, |x| {
        let near = x as i64 as f64;
        if near > x { near - 1.0 } else { near }
    })
}

pub(crate) fn ceil(x: f64) -> f64 {
    whole(x, |x| {
        let near = x as i64 as f64;
        if near < x { near + 1.0 } else { near }
    })
}

/// To the nearest whole number, halves to the even one.
pub(crate) fn nearest(x: f64) -> f64 {
    whole(x, |x| (size(x) + WHOLE) - WHOLE)
}

pub(crate) fn min(x: f64, y: f64) -> f64 {
    if x < y {
        x
    } else if y < x {
        y
    } else if x == y {
        f64::from_bits(x.to_bits() | y.to_bits())
    } else {
        x + y
    }
}

pub(crate) fn max(x: f64, y: f64) -> f64 {
    if x > y {
        x
    } else if y > x {
        y
    } else if x == y {
        f64::from_bits(x.to_bits() & y.to_bits())
    } else {
        x + y
    }
}

#[cfg(target_arch = "x86_64")]
#[allow(unsafe_code)]
#[inline]
pub(crate) fn sqrt(x: f64) -> f64 {
    use core::arch::x86_64::{_mm_cvtsd_f64, _mm_set_sd, _mm_sqrt_sd};
    // SAFETY: every x86-64 processor has SSE2.
    unsafe {
        let x = _mm_set_sd(x);
        _mm_cvtsd_f64(_mm_sqrt_sd(x, x))
    }
}

#[cfg(not(target_arch = "x86_64"))]
pub(crate) fn sqrt(x: f64) -> f64 {
    slow_sqrt(x)
}

/// Digit by digit, for processors without a known instruction.
#[cfg(any(test, not(target_arch = "x86_64")))]
fn slow_sqrt(x: f64) -> f64 {
    if x == 0.0 || x == f64::INFINITY {
        return x;
    }
    if !(x > 0.0) {
        return f64::NAN;
    }
    let bits = x.to_bits();
    let (mut exponent, mut value) = ((bits >> 52) as i32, bits & ((1 << 52) - 1));
    if exponent == 0 {
        let shift = value.leading_zeros() as i32 - 11;
        value <<= shift;
        exponent = 1 - shift;
    } else {
        value |= 1 << 52;
    }
    exponent -= 1023;
    if exponent & 1 != 0 {
        value <<= 1;
        exponent -= 1;
    }
    // 54 digits: one more than fit, to round with.
    let mut rest = (value as u128) << 54;
    let (mut root, mut bit) = (0u128, 1u128 << 106);
    while bit != 0 {
        if rest >= root + bit {
            rest -= root + bit;
            root = (root >> 1) + bit;
        } else {
            root >>= 1;
        }
        bit >>= 2;
    }
    // A root is never exactly between two numbers.
    let root = ((root + 1) >> 1) as u64;
    f64::from_bits((((exponent / 2 + 1023) as u64) << 52) + (root - (1 << 52)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_rounded_with_their_sign() {
        assert_eq!([nearest(2.5), nearest(3.5), nearest(-0.4)].map(f64::to_bits), [2.0, 4.0, -0.0].map(f64::to_bits));
        assert_eq!([floor(-0.5), ceil(-0.5), trunc(-1.9)].map(f64::to_bits), [-1.0, -0.0, -1.0].map(f64::to_bits));
        assert_eq!([min(0.0, -0.0), max(-0.0, 0.0)].map(f64::to_bits), [-0.0, 0.0f64].map(f64::to_bits));
    }

    #[test]
    fn both_square_roots_agree() {
        let mut bits = 0x1234_5678_9abc_def1u64;
        for _ in 0..20_000 {
            bits = bits.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let x = f64::from_bits(bits >> 1);
            if x == x {
                assert_eq!(slow_sqrt(x).to_bits(), sqrt(x).to_bits(), "{x:e}");
            }
        }
        for x in [0.0, 1.0, 2.0, 4.0, 5e-324, 2.2e-308, f64::MAX, f64::INFINITY] {
            assert_eq!(slow_sqrt(x).to_bits(), sqrt(x).to_bits(), "{x:e}");
        }
    }
}
