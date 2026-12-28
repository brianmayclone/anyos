//! Numbers of list items as text.

use super::*;

pub(super) fn format_decimal(out: &mut String, mut n: u32) {
    if n == 0 {
        out.push('0');
        return;
    }
    let mut buf = [0u8; 10];
    let mut i = 0;
    while n > 0 {
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        i += 1;
    }
    while i > 0 {
        i -= 1;
        out.push(buf[i] as char);
    }
}

/// a–z, then aa–az, ba–bz, … (CSS `lower-alpha` / `lower-latin`)
pub(super) fn format_alpha(out: &mut String, n: u32, upper: bool) {
    if n == 0 {
        out.push(if upper { 'A' } else { 'a' });
        return;
    }
    let base: u32 = 26;
    // Convert to bijective base-26 (1=a, 26=z, 27=aa, …)
    let mut chars: [u8; 8] = [0; 8];
    let mut len = 0;
    let mut v = n;
    while v > 0 {
        v -= 1;
        chars[len] = (v % base) as u8;
        v /= base;
        len += 1;
    }
    for i in (0..len).rev() {
        let c = chars[i] + if upper { b'A' } else { b'a' };
        out.push(c as char);
    }
}

/// Standard roman numerals (I–MMMCMXCIX = 1–3999); fallback to decimal beyond that.
pub(super) fn format_roman(out: &mut String, n: u32, upper: bool) {
    if n == 0 || n > 3999 {
        format_decimal(out, n);
        return;
    }
    const VALS: &[u32] = &[1000, 900, 500, 400, 100, 90, 50, 40, 10, 9, 5, 4, 1];
    const SYMS: &[&str] = &[
        "M", "CM", "D", "CD", "C", "XC", "L", "XL", "X", "IX", "V", "IV", "I",
    ];
    let mut v = n;
    for (&val, &sym) in VALS.iter().zip(SYMS.iter()) {
        while v >= val {
            if upper {
                out.push_str(sym);
            } else {
                for c in sym.chars() {
                    out.push(c.to_ascii_lowercase());
                }
            }
            v -= val;
        }
    }
}
