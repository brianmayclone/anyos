//! Writes values the way printf describes it.

use anyos_std::{String, format};

use crate::value::{Value, format_float, format_float_prec};

pub(crate) fn awk_sprintf(fmt: &str, vals: &[Value]) -> String {
    let mut result = String::new();
    let mut vi = 0;
    let mut chars = fmt.chars().peekable();

    while let Some(c) = chars.next() {
        if c == '%' {
            if chars.peek() == Some(&'%') {
                chars.next();
                result.push('%');
                continue;
            }
            // Parse format spec
            let mut width = 0i32;
            let mut left_align = false;
            let mut zero_pad = false;
            let mut precision: Option<u32> = None;

            // Flags
            loop {
                match chars.peek() {
                    Some(&'-') => {
                        left_align = true;
                        chars.next();
                    }
                    Some(&'0') => {
                        zero_pad = true;
                        chars.next();
                    }
                    _ => break,
                }
            }
            // Width
            while let Some(&d) = chars.peek() {
                if d >= '0' && d <= '9' {
                    width = width * 10 + (d as i32 - '0' as i32);
                    chars.next();
                } else {
                    break;
                }
            }
            // Precision
            if chars.peek() == Some(&'.') {
                chars.next();
                let mut prec = 0u32;
                while let Some(&d) = chars.peek() {
                    if d >= '0' && d <= '9' {
                        prec = prec * 10 + (d as u32 - '0' as u32);
                        chars.next();
                    } else {
                        break;
                    }
                }
                precision = Some(prec);
            }
            // Conversion char
            let conv = chars.next().unwrap_or('s');
            let val = if vi < vals.len() {
                &vals[vi]
            } else {
                &Value::Uninit
            };
            vi += 1;

            let formatted = match conv {
                'd' | 'i' => {
                    let n = val.as_num() as i64;
                    format!("{}", n)
                }
                'f' => {
                    let n = val.as_num();
                    let p = precision.unwrap_or(6) as usize;
                    format_float_prec(n, p)
                }
                'e' => {
                    let n = val.as_num();
                    format!("{}", n) // simplified
                }
                'g' => {
                    let n = val.as_num();
                    format_float(n)
                }
                's' => {
                    let s = val.as_str();
                    if let Some(p) = precision {
                        if (p as usize) < s.len() {
                            String::from(&s[..p as usize])
                        } else {
                            s
                        }
                    } else {
                        s
                    }
                }
                'c' => {
                    let n = val.as_num() as u32;
                    let ch = char::from_u32(n).unwrap_or('?');
                    let mut s = String::new();
                    s.push(ch);
                    s
                }
                'x' => {
                    let n = val.as_num() as u64;
                    format!("{:x}", n)
                }
                'o' => {
                    let n = val.as_num() as u64;
                    format!("{:o}", n)
                }
                _ => String::from("?"),
            };

            // Apply width and alignment
            let w = width as usize;
            if w > formatted.len() {
                let pad_char = if zero_pad && !left_align { '0' } else { ' ' };
                let padding = w - formatted.len();
                if left_align {
                    result.push_str(&formatted);
                    for _ in 0..padding {
                        result.push(' ');
                    }
                } else {
                    for _ in 0..padding {
                        result.push(pad_char);
                    }
                    result.push_str(&formatted);
                }
            } else {
                result.push_str(&formatted);
            }
        } else if c == '\\' {
            match chars.next() {
                Some('n') => result.push('\n'),
                Some('t') => result.push('\t'),
                Some('\\') => result.push('\\'),
                Some(o) => {
                    result.push('\\');
                    result.push(o);
                }
                None => result.push('\\'),
            }
        } else {
            result.push(c);
        }
    }
    result
}
