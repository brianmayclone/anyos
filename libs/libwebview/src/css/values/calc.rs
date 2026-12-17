fn parse_calc_value(s: &str) -> CssValue {
    let s = s.trim();
    let lower = s.to_ascii_lowercase();
    if uses_viewport_units(&lower) {
        return CssValue::ViewportMath(lower);
    }
    eval_calc_value(s, (0, 0))
}

fn uses_viewport_units(lower: &str) -> bool {
    lower.contains("vw") || lower.contains("vh") || lower.contains("vmin") || lower.contains("vmax")
}

pub(crate) fn resolve_viewport_math(s: &str, viewport: (i32, i32)) -> CssValue {
    if s.starts_with("min(") {
        eval_min_max_clamp(s, CssMathFunc::Min, viewport)
    } else if s.starts_with("max(") {
        eval_min_max_clamp(s, CssMathFunc::Max, viewport)
    } else if s.starts_with("clamp(") {
        eval_min_max_clamp(s, CssMathFunc::Clamp, viewport)
    } else {
        eval_calc_value(s, viewport)
    }
}

fn eval_calc_value(s: &str, viewport: (i32, i32)) -> CssValue {
    let inner = if s.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("calc(")) {
        let without_prefix = &s[5..];
        without_prefix
            .strip_suffix(')')
            .unwrap_or(without_prefix)
            .trim()
    } else {
        s
    };

    let (px, pct) = eval_calc_components(inner, viewport);
    if pct == 0 {
        CssValue::Length(px, Unit::Px)
    } else if px == 0 {
        CssValue::Percentage(pct)
    } else {
        CssValue::Calc(px, pct)
    }
}

fn clamp_calc_i64(v: i64) -> i32 {
    const LIMIT: i64 = i32::MAX as i64 / 4;
    v.clamp(-LIMIT, LIMIT) as i32
}

fn calc_add(a: i32, b: i32) -> i32 {
    clamp_calc_i64(a as i64 + b as i64)
}

fn calc_sub(a: i32, b: i32) -> i32 {
    clamp_calc_i64(a as i64 - b as i64)
}

fn calc_mul_div(a: i32, b: i32, div: i32) -> i32 {
    if div == 0 {
        return 0;
    }
    clamp_calc_i64((a as i64) * (b as i64) / (div as i64))
}

fn eval_calc_components(s: &str, viewport: (i32, i32)) -> (i32, i32) {
    let s = s.trim();
    let bytes = s.as_bytes();

    let mut depth: i32 = 0;
    let mut split_i: Option<usize> = None;
    let mut split_op: u8 = 0;
    let mut i = bytes.len();
    while i > 0 {
        i -= 1;
        match bytes[i] {
            b')' => depth += 1,
            b'(' => depth -= 1,
            b'+' | b'-' if depth == 0 && i > 0 => {
                if calc_is_binary_add_sub(bytes, i) {
                    split_i = Some(i);
                    split_op = bytes[i];
                    break;
                }
            }
            _ => {}
        }
    }
    if let Some(pos) = split_i {
        let (lpx, lpct) = eval_calc_components(&s[..pos], viewport);
        let (rpx, rpct) = eval_calc_components(&s[pos + 1..], viewport);
        return if split_op == b'+' {
            (calc_add(lpx, rpx), calc_add(lpct, rpct))
        } else {
            (calc_sub(lpx, rpx), calc_sub(lpct, rpct))
        };
    }

    depth = 0;
    split_i = None;
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'(' => depth += 1,
            b')' => depth -= 1,
            b'*' | b'/' if depth == 0 => {
                split_i = Some(i);
                split_op = b;
            }
            _ => {}
        }
    }
    if let Some(pos) = split_i {
        let (lpx, lpct) = eval_calc_components(&s[..pos], viewport);
        let (rpx, rpct) = eval_calc_components(&s[pos + 1..], viewport);
        if split_op == b'*' {
            if lpct == 0 && rpct == 0 {
                return (calc_mul_div(lpx, rpx, 100), 0);
            } else if lpct == 0 && rpct != 0 {
                let mul = lpx;
                return (calc_mul_div(rpx, mul, 100), calc_mul_div(rpct, mul, 100));
            } else if rpct == 0 {
                let mul = rpx;
                return (calc_mul_div(lpx, mul, 100), calc_mul_div(lpct, mul, 100));
            } else {
                // Invalid CSS math: dimensions/percentages cannot be multiplied
                // by another percentage-bearing term into a length-percentage.
                return (0, 0);
            }
        } else {
            let div = rpx;
            if div != 0 {
                return (calc_mul_div(lpx, 100, div), calc_mul_div(lpct, 100, div));
            } else {
                return (0, 0);
            }
        }
    }

    parse_calc_operand(s, viewport)
}

fn calc_is_binary_add_sub(bytes: &[u8], op_index: usize) -> bool {
    let mut i = op_index;
    while i > 0 {
        i -= 1;
        let b = bytes[i];
        if matches!(b, b' ' | b'\t' | b'\n' | b'\r') {
            continue;
        }
        return b.is_ascii_digit()
            || matches!(
                b,
                b')' | b'%' | b'x' | b'm' | b'h' | b'w' | b'n' | b't' | b'c'
            );
    }
    false
}

fn split_calc_expr(s: &str) -> Option<(&str, u8, &str)> {
    let bytes = s.as_bytes();
    let mut depth: usize = 0;
    let mut i = bytes.len();
    while i > 0 {
        i -= 1;
        match bytes[i] {
            b')' => depth += 1,
            b'(' => {
                if depth > 0 {
                    depth -= 1;
                }
            }
            b'+' | b'-' if depth == 0 && i > 0 => {
                let prev = bytes[i - 1];
                if prev == b' ' || prev.is_ascii_digit() || prev == b')' {
                    let left = s[..i].trim_end();
                    let right = s[i + 1..].trim_start();
                    return Some((left, bytes[i], right));
                }
            }
            _ => {}
        }
    }

    depth = 0;
    let mut last_mul_div: Option<(usize, u8)> = None;
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'(' => depth += 1,
            b')' => {
                if depth > 0 {
                    depth -= 1;
                }
            }
            b'*' | b'/' if depth == 0 => {
                last_mul_div = Some((i, b));
            }
            _ => {}
        }
    }
    if let Some((i, op)) = last_mul_div {
        return Some((&s[..i], op, &s[i + 1..]));
    }
    None
}

fn parse_calc_operand(s: &str, viewport: (i32, i32)) -> (i32, i32) {
    let s = s.trim();
    let lower = s.to_ascii_lowercase();
    let lower = lower.trim();

    if lower.starts_with("calc(") || (lower.starts_with('(') && lower.ends_with(')')) {
        let inner = if lower.starts_with("calc(") {
            lower[5..].strip_suffix(')').unwrap_or(&lower[5..])
        } else {
            &lower[1..lower.len() - 1]
        };
        return eval_calc_components(inner, viewport);
    }
    if lower.starts_with("min(") || lower.starts_with("max(") || lower.starts_with("clamp(") {
        let func = if lower.starts_with("clamp(") {
            CssMathFunc::Clamp
        } else if lower.starts_with("min(") {
            CssMathFunc::Min
        } else {
            CssMathFunc::Max
        };
        match eval_min_max_clamp(lower, func, viewport) {
            CssValue::Length(v, Unit::Px) => return (v, 0),
            CssValue::Percentage(p) => return (0, p),
            CssValue::Calc(px, pct) => return (px, pct),
            _ => {}
        }
    }

    if lower.ends_with('%') {
        let num = &lower[..lower.len() - 1];
        let val = parse_fixed_100(num);
        (0, val)
    } else if lower.ends_with("px") {
        let num = &lower[..lower.len() - 2];
        let val = parse_fixed_100(num);
        (val, 0)
    } else if lower.ends_with("rem") {
        let num = &lower[..lower.len() - 3];
        let val = parse_fixed_100(num);
        (val * 16, 0)
    } else if lower.ends_with("em") {
        let num = &lower[..lower.len() - 2];
        let val = parse_fixed_100(num);
        (val * 16, 0)
    } else if lower.ends_with("vw")
        || lower.ends_with("vh")
        || lower.ends_with("vmin")
        || lower.ends_with("vmax")
    {
        let (suffix_len, basis) = if lower.ends_with("vmin") {
            (4, viewport.0.min(viewport.1))
        } else if lower.ends_with("vmax") {
            (4, viewport.0.max(viewport.1))
        } else if lower.ends_with("vw") {
            (2, viewport.0)
        } else {
            (2, viewport.1)
        };
        let val = parse_fixed_100(&lower[..lower.len() - suffix_len]);
        (calc_mul_div(val, basis, 100), 0)
    } else {
        let val = parse_fixed_100(s);
        (val, 0)
    }
}
