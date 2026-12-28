// SPDX-License-Identifier: MIT
//! The operations on numbers, known by their number in the binary format.
//!
//! Numbers of 32 bits have zeros in the upper half of their slot.

use crate::{float, Trap, ValType};
use ValType::{F32, F64, I32, I64};

/// The operands and the result of an operation.
pub(crate) fn signature(op: u16) -> Option<(&'static [ValType], ValType)> {
    Some(match op {
        0x45 | 0x67..=0x69 | 0xc0 | 0xc1 => (&[I32], I32),
        0x46..=0x4f | 0x6a..=0x78 => (&[I32, I32], I32),
        0x50 | 0xa7 => (&[I64], I32),
        0x51..=0x5a => (&[I64, I64], I32),
        0x5b..=0x60 => (&[F32, F32], I32),
        0x61..=0x66 => (&[F64, F64], I32),
        0x79..=0x7b | 0xc2..=0xc4 => (&[I64], I64),
        0x7c..=0x8a => (&[I64, I64], I64),
        0x8b..=0x91 => (&[F32], F32),
        0x92..=0x98 => (&[F32, F32], F32),
        0x99..=0x9f => (&[F64], F64),
        0xa0..=0xa6 => (&[F64, F64], F64),
        0xa8 | 0xa9 | 0xbc | 0x100 | 0x101 => (&[F32], I32),
        0xaa | 0xab | 0x102 | 0x103 => (&[F64], I32),
        0xac | 0xad => (&[I32], I64),
        0xae | 0xaf | 0x104 | 0x105 => (&[F32], I64),
        0xb0 | 0xb1 | 0xbd | 0x106 | 0x107 => (&[F64], I64),
        0xb2 | 0xb3 | 0xbe => (&[I32], F32),
        0xb4 | 0xb5 => (&[I64], F32),
        0xb6 => (&[F64], F32),
        0xb7 | 0xb8 => (&[I32], F64),
        0xb9 | 0xba | 0xbf => (&[I64], F64),
        0xbb => (&[F32], F64),
        _ => return None,
    })
}

/// Whether the second operand can be part of the instruction.
pub(crate) fn takes_const(op: u16) -> bool {
    matches!(op, 0x46..=0x4f | 0x51..=0x5a | 0x6a..=0x78 | 0x7c..=0x8a)
}

/// The number without its fraction, if it is above `low` and below `high`.
#[inline]
fn within(x: f64, low: f64, high: f64) -> Result<f64, Trap> {
    if x > low && x < high {
        Ok(x)
    } else if x != x {
        Err(Trap::InvalidConversion)
    } else {
        Err(Trap::IntegerOverflow)
    }
}

const TWO_31: f64 = 2147483648.0;
const TWO_32: f64 = 4294967296.0;
const TWO_63: f64 = 9223372036854775808.0;
const TWO_64: f64 = 18446744073709551616.0;
/// The next number below -2^63.
const BELOW: f64 = -9223372036854777856.0;

/// The result of an operation. With a known `op` only its own part is left.
#[inline(always)]
pub(crate) fn apply(op: u16, x: u64, y: u64) -> Result<u64, Trap> {
    let (a, b) = (x as u32, y as u32);
    let (sa, sb) = (a as i32, b as i32);
    let (sx, sy) = (x as i64, y as i64);
    let (fa, fb) = (f32::from_bits(a), f32::from_bits(b));
    let (fx, fy) = (f64::from_bits(x), f64::from_bits(y));
    let single = |value: f32| value.to_bits() as u64;
    let double = |value: f64| value.to_bits();
    // Where 64 bits give the exact result for 32.
    let wide = fa as f64;
    Ok(match op {
        0x45 => (a == 0) as u64,
        0x46 => (a == b) as u64,
        0x47 => (a != b) as u64,
        0x48 => (sa < sb) as u64,
        0x49 => (a < b) as u64,
        0x4a => (sa > sb) as u64,
        0x4b => (a > b) as u64,
        0x4c => (sa <= sb) as u64,
        0x4d => (a <= b) as u64,
        0x4e => (sa >= sb) as u64,
        0x4f => (a >= b) as u64,
        0x50 => (x == 0) as u64,
        0x51 => (x == y) as u64,
        0x52 => (x != y) as u64,
        0x53 => (sx < sy) as u64,
        0x54 => (x < y) as u64,
        0x55 => (sx > sy) as u64,
        0x56 => (x > y) as u64,
        0x57 => (sx <= sy) as u64,
        0x58 => (x <= y) as u64,
        0x59 => (sx >= sy) as u64,
        0x5a => (x >= y) as u64,
        0x5b => (fa == fb) as u64,
        0x5c => (fa != fb) as u64,
        0x5d => (fa < fb) as u64,
        0x5e => (fa > fb) as u64,
        0x5f => (fa <= fb) as u64,
        0x60 => (fa >= fb) as u64,
        0x61 => (fx == fy) as u64,
        0x62 => (fx != fy) as u64,
        0x63 => (fx < fy) as u64,
        0x64 => (fx > fy) as u64,
        0x65 => (fx <= fy) as u64,
        0x66 => (fx >= fy) as u64,
        0x67 => a.leading_zeros() as u64,
        0x68 => a.trailing_zeros() as u64,
        0x69 => a.count_ones() as u64,
        0x6a => a.wrapping_add(b) as u64,
        0x6b => a.wrapping_sub(b) as u64,
        0x6c => a.wrapping_mul(b) as u64,
        0x6d | 0x6f if b == 0 => return Err(Trap::DivideByZero),
        0x6d => match sa.checked_div(sb) {
            Some(value) => value as u32 as u64,
            None => return Err(Trap::IntegerOverflow),
        },
        0x6e => a.checked_div(b).ok_or(Trap::DivideByZero)? as u64,
        0x6f => sa.wrapping_rem(sb) as u32 as u64,
        0x70 => a.checked_rem(b).ok_or(Trap::DivideByZero)? as u64,
        0x71 => (a & b) as u64,
        0x72 => (a | b) as u64,
        0x73 => (a ^ b) as u64,
        0x74 => a.wrapping_shl(b) as u64,
        0x75 => sa.wrapping_shr(b) as u32 as u64,
        0x76 => a.wrapping_shr(b) as u64,
        0x77 => a.rotate_left(b & 31) as u64,
        0x78 => a.rotate_right(b & 31) as u64,
        0x79 => x.leading_zeros() as u64,
        0x7a => x.trailing_zeros() as u64,
        0x7b => x.count_ones() as u64,
        0x7c => x.wrapping_add(y),
        0x7d => x.wrapping_sub(y),
        0x7e => x.wrapping_mul(y),
        0x7f | 0x81 if y == 0 => return Err(Trap::DivideByZero),
        0x7f => sx.checked_div(sy).ok_or(Trap::IntegerOverflow)? as u64,
        0x80 => x.checked_div(y).ok_or(Trap::DivideByZero)?,
        0x81 => sx.wrapping_rem(sy) as u64,
        0x82 => x.checked_rem(y).ok_or(Trap::DivideByZero)?,
        0x83 => x & y,
        0x84 => x | y,
        0x85 => x ^ y,
        0x86 => x.wrapping_shl(b),
        0x87 => sx.wrapping_shr(b) as u64,
        0x88 => x.wrapping_shr(b),
        0x89 => x.rotate_left(b & 63),
        0x8a => x.rotate_right(b & 63),
        0x8b => x & 0x7fff_ffff,
        0x8c => x ^ 0x8000_0000,
        0x8d => single(float::ceil(wide) as f32),
        0x8e => single(float::floor(wide) as f32),
        0x8f => single(float::trunc(wide) as f32),
        0x90 => single(float::nearest(wide) as f32),
        0x91 => single(float::sqrt(wide) as f32),
        0x92 => single(fa + fb),
        0x93 => single(fa - fb),
        0x94 => single(fa * fb),
        0x95 => single(fa / fb),
        0x96 => single(float::min(wide, fb as f64) as f32),
        0x97 => single(float::max(wide, fb as f64) as f32),
        0x98 => (a & 0x7fff_ffff | b & 0x8000_0000) as u64,
        0x99 => x & !(1 << 63),
        0x9a => x ^ 1 << 63,
        0x9b => double(float::ceil(fx)),
        0x9c => double(float::floor(fx)),
        0x9d => double(float::trunc(fx)),
        0x9e => double(float::nearest(fx)),
        0x9f => double(float::sqrt(fx)),
        0xa0 => double(fx + fy),
        0xa1 => double(fx - fy),
        0xa2 => double(fx * fy),
        0xa3 => double(fx / fy),
        0xa4 => double(float::min(fx, fy)),
        0xa5 => double(float::max(fx, fy)),
        0xa6 => x & !(1 << 63) | y & 1 << 63,
        0xa7 => a as u64,
        0xa8 => within(wide, -TWO_31 - 1.0, TWO_31)? as i32 as u32 as u64,
        0xa9 => within(wide, -1.0, TWO_32)? as u32 as u64,
        0xaa => within(fx, -TWO_31 - 1.0, TWO_31)? as i32 as u32 as u64,
        0xab => within(fx, -1.0, TWO_32)? as u32 as u64,
        0xac => sa as i64 as u64,
        0xad => a as u64,
        0xae => within(wide, BELOW, TWO_63)? as i64 as u64,
        0xaf => within(wide, -1.0, TWO_64)? as u64,
        0xb0 => within(fx, BELOW, TWO_63)? as i64 as u64,
        0xb1 => within(fx, -1.0, TWO_64)? as u64,
        0xb2 => single(sa as f32),
        0xb3 => single(a as f32),
        0xb4 => single(sx as f32),
        0xb5 => single(x as f32),
        0xb6 => single(fx as f32),
        0xb7 => double(sa as f64),
        0xb8 => double(a as f64),
        0xb9 => double(sx as f64),
        0xba => double(x as f64),
        0xbb => double(wide),
        // The same bits as another type.
        0xbc..=0xbf => x,
        0xc0 => a as i8 as i32 as u32 as u64,
        0xc1 => a as i16 as i32 as u32 as u64,
        0xc2 => x as i8 as i64 as u64,
        0xc3 => x as i16 as i64 as u64,
        0xc4 => sa as i64 as u64,
        0x100 => wide as i32 as u32 as u64,
        0x101 => wide as u32 as u64,
        0x102 => fx as i32 as u32 as u64,
        0x103 => fx as u32 as u64,
        0x104 => wide as i64 as u64,
        0x105 => wide as u64,
        0x106 => fx as i64 as u64,
        0x107 => fx as u64,
        // The translation only lets known operations through.
        _ => return Err(Trap::Unreachable),
    })
}
