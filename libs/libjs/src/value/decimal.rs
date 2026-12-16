//! Decimal formatting shared by Number conversions and Number.prototype.
//! All inputs here are finite. Rust's formatter supplies the rounded digits
//! without multiplying the value by a power of ten (which can overflow).
use alloc::{format, string::String};

// Rust rounds exact ties to even. ECMAScript's explicit precision formats
// choose the larger magnitude. If |x| * 10^scale is an even integer plus
// 1/2, increase the final (even) digit. All other cases already agree.
fn halfway_above_even(x: f64, scale: i32) -> bool {
    if x == 0.0 {
        return false;
    }
    let bits = x.to_bits();
    let biased = ((bits >> 52) & 0x7ff) as i32;
    let mut m = bits & ((1 << 52) - 1);
    if biased != 0 {
        m |= 1 << 52;
    }
    // Factor |x| as odd m times 2^e, including subnormal numbers.
    let zeros = m.trailing_zeros();
    let e = biased.max(1) - 1023 - 52 + zeros as i32;
    m >>= zeros;
    // Powers of five preserve the low two bits of an odd integer.
    if e + scale != -1 || m & 3 != 1 {
        return false;
    }
    for _ in scale..0 {
        if m % 5 != 0 {
            return false;
        }
        m /= 5;
    }
    true
}

fn round_half_up(text: &mut String, x: f64, scale: i32) {
    if !halfway_above_even(x, scale) {
        return;
    }
    if let Some(ch @ ('0' | '2' | '4' | '6' | '8')) = text.chars().next_back() {
        text.pop();
        text.push((ch as u8 + 1) as char);
    }
}

// With no precision argument Number uses the shortest round-tripping
// decimal, choosing the even last digit if both candidates are equally
// close. Rust's shortest formatter can choose the higher odd digit.
fn shortest_tie(text: &mut String, end: usize, x: f64, scale: i32) {
    let last = text.as_bytes()[end - 1];
    if last & 1 == 0 || !halfway_above_even(x, scale) {
        return;
    }
    let lower = [last - 1];
    text.replace_range(end - 1..end, core::str::from_utf8(&lower).unwrap());
    if text.parse::<f64>() != Ok(x) {
        text.replace_range(end - 1..end, core::str::from_utf8(&[last]).unwrap());
    }
}

pub(crate) fn shortest(x: f64) -> String {
    let mut text = format!("{x}");
    let end = text.len();
    let places = text.find('.').map_or(0, |dot| end - dot - 1);
    shortest_tie(&mut text, end, x, places as i32);
    text
}

pub(crate) fn fixed(x: f64, places: usize) -> String {
    let x = if x == 0.0 { 0.0 } else { x };
    let mut text = format!("{x:.places$}");
    round_half_up(&mut text, x, places as i32);
    text
}

pub(crate) fn scientific(x: f64, places: Option<usize>, allow_fixed: bool) -> String {
    let x = if x == 0.0 { 0.0 } else { x };
    let mut text = match places {
        Some(p) => format!("{x:.p$e}"),
        None => format!("{x:e}"),
    };
    let split = text.find('e').unwrap();
    let exponent: i32 = text[split + 1..].parse().unwrap();
    if let Some(p) = places {
        text.truncate(split);
        round_half_up(&mut text, x, p as i32 - exponent);
        // toPrecision chooses notation after rounding, including a carry
        // across a power of ten. p excludes the leading significant digit.
        if allow_fixed && (-6..=p as i32).contains(&exponent) {
            let sign = usize::from(x < 0.0);
            if p > 0 {
                text.remove(sign + 1);
            }
            if exponent < 0 {
                let prefix = "0.00000";
                text.insert_str(sign, &prefix[..(1 - exponent) as usize]);
            } else if exponent < p as i32 {
                text.insert(sign + 1 + exponent as usize, '.');
            }
            return text;
        }
        use core::fmt::Write;
        write!(text, "e{exponent:+}").unwrap();
    } else {
        let digits = split - usize::from(x < 0.0);
        let places = digits.saturating_sub(2) as i32;
        shortest_tie(&mut text, split, x, places - exponent);
        if exponent >= 0 {
            text.insert(split + 1, '+');
        }
    }
    text
}
