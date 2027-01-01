// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Lengths are whole numbers of 1/914400 inch. Twips, points, millimetres and the
//! measures of all supported formats fit without rounding. 64 bits hold the height of
//! any text, 32 would end after some three hundred pages.

pub type Length = i64;

pub const INCH: Length = 914_400;
pub const CENTIMETRE: Length = 360_000;
pub const POINT: Length = 12_700;
pub const HALF_POINT: Length = 6_350;
pub const TWIP: Length = 635;

/// No length of a file is taken beyond this, so that sums of a few never overflow.
pub const LARGEST: Length = 200 * INCH;

/// A number of a file in units of `unit`, kept within the bounds.
pub fn bounded(number: i64, unit: Length) -> Length {
    number.saturating_mul(unit).clamp(-LARGEST, LARGEST)
}

pub fn twips(number: i32) -> Length {
    bounded(number as i64, TWIP)
}

pub fn points(number: i32) -> Length {
    bounded(number as i64, POINT)
}

/// `value * by / of`, rounded, without overflow in between.
pub fn part(value: Length, by: i64, of: i64) -> Length {
    if of == 0 {
        return 0;
    }
    let product = value.saturating_mul(by);
    let half = if (product < 0) == (of < 0) { of / 2 } else { -(of / 2) };
    product.saturating_add(half) / of
}
