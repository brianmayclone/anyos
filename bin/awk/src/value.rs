//! A value of awk: a number, a text, or both at once, and how one becomes the
//! other.

use anyos_std::{String, format};

#[derive(Clone)]
pub(crate) enum Value {
    Str(String),
    Num(f64),
    Uninit,
}

impl Value {
    pub(crate) fn as_str(&self) -> String {
        match self {
            Value::Str(s) => s.clone(),
            Value::Num(n) => format_float(*n),
            Value::Uninit => String::new(),
        }
    }

    pub(crate) fn as_num(&self) -> f64 {
        match self {
            Value::Num(n) => *n,
            Value::Str(s) => parse_float(s),
            Value::Uninit => 0.0,
        }
    }

    pub(crate) fn is_true(&self) -> bool {
        match self {
            Value::Num(n) => *n != 0.0,
            Value::Str(s) => !s.is_empty(),
            Value::Uninit => false,
        }
    }
}

pub(crate) fn parse_float(s: &str) -> f64 {
    let s = s.trim();
    if s.is_empty() {
        return 0.0;
    }
    let mut neg = false;
    let mut chars = s.chars().peekable();
    if chars.peek() == Some(&'-') {
        neg = true;
        chars.next();
    } else if chars.peek() == Some(&'+') {
        chars.next();
    }
    let mut int_part: f64 = 0.0;
    while let Some(&c) = chars.peek() {
        if c >= '0' && c <= '9' {
            int_part = int_part * 10.0 + (c as u32 - '0' as u32) as f64;
            chars.next();
        } else {
            break;
        }
    }
    let mut frac_part: f64 = 0.0;
    if chars.peek() == Some(&'.') {
        chars.next();
        let mut divisor = 10.0;
        while let Some(&c) = chars.peek() {
            if c >= '0' && c <= '9' {
                frac_part += (c as u32 - '0' as u32) as f64 / divisor;
                divisor *= 10.0;
                chars.next();
            } else {
                break;
            }
        }
    }
    let result = int_part + frac_part;
    if neg {
        -result
    } else {
        result
    }
}

pub(crate) fn format_float(n: f64) -> String {
    // Check if it's an integer
    let i = n as i64;
    if (i as f64 - n).abs() < 1e-9 {
        return format!("{}", i);
    }
    // Format with up to 6 decimal places, strip trailing zeros
    let neg = n < 0.0;
    let abs = if neg { -n } else { n };
    let int = abs as u64;
    let frac = ((abs - int as f64) * 1000000.0 + 0.5) as u64;
    let mut s = if neg {
        format!("-{}.{:06}", int, frac)
    } else {
        format!("{}.{:06}", int, frac)
    };
    // Trim trailing zeros after decimal point
    while s.ends_with('0') {
        s.pop();
    }
    if s.ends_with('.') {
        s.pop();
    }
    s
}

pub(crate) fn format_float_prec(n: f64, prec: usize) -> String {
    let neg = n < 0.0;
    let abs = if neg { -n } else { n };
    let int_part = abs as u64;
    let frac = abs - int_part as f64;

    let mut frac_str = String::new();
    let mut rem = frac;
    for _ in 0..prec {
        rem *= 10.0;
        let digit = rem as u32;
        frac_str.push(char::from_u32('0' as u32 + digit).unwrap_or('0'));
        rem -= digit as f64;
    }

    if prec > 0 {
        if neg {
            format!("-{}.{}", int_part, frac_str)
        } else {
            format!("{}.{}", int_part, frac_str)
        }
    } else {
        if neg {
            format!("-{}", int_part)
        } else {
            format!("{}", int_part)
        }
    }
}
