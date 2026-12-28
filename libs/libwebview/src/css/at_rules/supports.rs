const WIDE_KEYWORDS: [&str; 5] = ["initial", "inherit", "unset", "revert", "revert-layer"];

/// `CSS.supports(condition)`; a bare declaration counts as a condition.
pub(crate) fn supports_condition(cond: &str) -> bool {
    let cond = cond.trim();
    !cond.is_empty() && (cond.contains(['(', ':'])) && evaluate_supports_condition(cond)
}

/// `CSS.supports(property, value)`.
pub(crate) fn supports_declaration(name: &str, value: &str) -> bool {
    let (name, value) = (name.trim(), value.trim());
    if value.is_empty() || name.starts_with("-moz-") || name.starts_with("-ms-") {
        return false;
    }
    if name.eq_ignore_ascii_case("all") {
        return WIDE_KEYWORDS.iter().any(|word| value.eq_ignore_ascii_case(word));
    }
    name.starts_with("--") || parse_property(name).is_some() && known_keyword(name, value)
}

/// Reject keywords the engine does not implement for the properties pages
/// commonly test; other values are taken as valid.
fn known_keyword(name: &str, value: &str) -> bool {
    let value = value.to_ascii_lowercase();
    match name.to_ascii_lowercase().as_str() {
        "position" => matches!(value.as_str(), "static" | "relative" | "absolute" | "fixed" | "sticky"),
        _ => WIDE_KEYWORDS.contains(&value.as_str()) || is_deferred(&value)
            || parse_property(name).is_none_or(|property| !is_unknown_keyword(&property, &value)),
    }
}

fn evaluate_supports_condition(cond: &str) -> bool {
    evaluate_supports_depth(cond, 0)
}

fn evaluate_supports_depth(cond: &str, depth: u32) -> bool {
    if depth > 10 {
        return false;
    }
    let cond = cond.trim();
    if cond.is_empty() {
        return false;
    }

    let cond = if cond.starts_with('(') && cond.ends_with(')') {
        let mut d = 0i32;
        let mut matches_outer = true;
        for (i, ch) in cond.chars().enumerate() {
            if ch == '(' {
                d += 1;
            } else if ch == ')' {
                d -= 1;
            }
            if d == 0 && i < cond.len() - 1 {
                matches_outer = false;
                break;
            }
        }
        if matches_outer {
            let inner = cond[1..cond.len() - 1].trim();
            // Any number of brackets may stand around a condition.
            if inner.starts_with('(') {
                return evaluate_supports_depth(inner, depth + 1);
            }
            inner
        } else {
            cond
        }
    } else {
        cond
    };

    if cond.starts_with("not ") || cond.starts_with("not(") {
        let rest = cond[3..].trim();
        return !evaluate_supports_depth(rest, depth + 1);
    }

    if let Some(pos) = find_top_level(cond, " and ") {
        let left = &cond[..pos];
        let right = &cond[pos + 5..];
        return evaluate_supports_depth(left, depth + 1)
            && evaluate_supports_depth(right, depth + 1);
    }

    if let Some(pos) = find_top_level(cond, " or ") {
        let left = &cond[..pos];
        let right = &cond[pos + 4..];
        return evaluate_supports_depth(left, depth + 1)
            || evaluate_supports_depth(right, depth + 1);
    }

    let inner = cond.trim();
    if let Some(selector) = inner.strip_prefix("selector(").and_then(|rest| rest.strip_suffix(')')) {
        return crate::js::selector::is_valid(selector);
    }
    if let Some(colon) = inner.find(':') {
        return supports_declaration(&inner[..colon], &inner[colon + 1..]);
    }

    true
}

fn find_top_level(s: &str, needle: &str) -> Option<usize> {
    let mut depth = 0i32;
    let bytes = s.as_bytes();
    let needle_bytes = needle.as_bytes();
    for i in 0..bytes.len() {
        match bytes[i] {
            b'(' => depth += 1,
            b')' => depth -= 1,
            _ => {}
        }
        if depth == 0 && i + needle_bytes.len() <= bytes.len() {
            if &bytes[i..i + needle_bytes.len()] == needle_bytes {
                return Some(i);
            }
        }
    }
    None
}

#[test]
fn brackets_around_a_support_condition_change_nothing() {
    for (condition, expected) in [
        ("(((color:red)))", true),
        ("((color:red) or (nonsense:1))", true),
        ("(((nonsense:1) or (color:red)))", true),
        ("not (((color:red) or (nonsense:1)))", false),
        ("not (((nonsense:1) and (color:red)))", true),
        ("((color:red)) and (not ((nonsense:1)))", true),
    ] {
        assert_eq!(evaluate_supports_condition(condition), expected, "{condition}");
    }
}
