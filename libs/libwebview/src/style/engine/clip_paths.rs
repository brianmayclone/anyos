// Clip-path parsing
// ---------------------------------------------------------------------------

/// Parse `clip: rect(top, right, bottom, left)` into [top, right, bottom, left] in px.
/// Also accepts space-separated values (legacy syntax).
fn parse_clip_rect(s: &str, parent_fs: FontSize, root_fs: FontSize) -> Option<[i32; 4]> {
    let s = s.trim();
    // Must start with "rect("
    let inner = s.strip_prefix("rect(")?.strip_suffix(')')?.trim();
    // Values can be comma- or space-separated.
    let parts: Vec<&str> = if inner.contains(',') {
        inner.split(',').map(|p| p.trim()).collect()
    } else {
        inner.split_whitespace().collect()
    };
    if parts.len() != 4 {
        return None;
    }
    let mut vals = [0i32; 4];
    for (i, p) in parts[..4].iter().enumerate() {
        vals[i] = if p.eq_ignore_ascii_case("auto") {
            // Right and bottom depend on the used dimensions after layout.
            if i == 1 || i == 2 { i32::MIN } else { 0 }
        } else {
            let cv = crate::css::parse_value(&crate::css::Property::Top, p);
            resolve_length(&cv, parent_fs, root_fs)?
        };
    }
    Some(vals)
}

#[test]
fn pseudo_content_reads_literal_text_from_its_originating_element() {
    let mut page = crate::WebView::new_headless(400, 180);
    page.set_html_no_js(r#"<style>
        a::before{content:attr(aria-label) / "accessible name"}
        a::after{content:"(" attr(data-note, 'empty') ")"}
    </style><a aria-label="Settings &amp; links"></a><a data-note="url(test.png)"></a>"#);
    page.relayout();
    let before = page.resolved_pseudo_styles.before.iter().flatten()
        .map(|s| s.generated.content.as_deref().unwrap()).collect::<Vec<_>>();
    let after = page.resolved_pseudo_styles.after.iter().flatten()
        .map(|s| s.generated.content.as_deref().unwrap()).collect::<Vec<_>>();
    assert_eq!(before, ["Settings & links", ""]);
    assert_eq!(after, ["(empty)", "(url(test.png))"]);
}

/// Parse a CSS `content` property value.
///
/// Handles:
/// - Quoted strings: `"text"` or `'text'`
/// - `none` / `normal` → (None, None)
/// - `counter()` and `counters()` → markers that `layout::counters` replaces
/// - `url("...")` → (Some(""), Some(url))
/// - Multi-value: `"(" counter(n) ")"` → concatenated result
/// - Icon/unicode: `"\e900"` → kept as-is (Unicode escape)
///
/// Returns `(text_content, url_content)`.
pub(crate) fn parse_content_value(raw: &str) -> (Option<String>, Option<String>) {
    parse_generated_content(raw, None)
}

fn parse_generated_content(raw: &str, host: Option<(&Dom, NodeId)>) -> (Option<String>, Option<String>) {
    let s = raw.trim();
    if s.is_empty() {
        return (None, None);
    }

    let lower = s.to_ascii_lowercase();
    if lower == "none" || lower == "normal" || lower == "no-open-quote" || lower == "no-close-quote"
    {
        return (None, None);
    }

    // Pure url(...) without any surrounding text
    if lower.starts_with("url(") && !lower.contains('"') && !lower.contains('\'')
        || lower.starts_with("url(\"")
        || lower.starts_with("url('")
    {
        // Check if the whole value is url(...)
        let trimmed = s.trim_end_matches(')').trim();
        if trimmed.starts_with("url(") || trimmed.to_ascii_lowercase().starts_with("url(") {
            let url = extract_css_url(s);
            return (Some(String::new()), Some(url));
        }
    }

    // Multi-value parser: iterate over tokens
    let mut result = String::new();
    let mut has_attribute = false;
    let mut url_found: Option<String> = None;
    let bytes = s.as_bytes();
    let mut pos = 0;

    while pos < bytes.len() {
        // Skip whitespace
        while pos < bytes.len() && (bytes[pos] == b' ' || bytes[pos] == b'\t') {
            pos += 1;
        }
        if pos >= bytes.len() {
            break;
        }

        if bytes[pos] == b'/' {
            // Text following the slash is an accessibility alternative.
            break;
        } else if bytes[pos] == b'"' || bytes[pos] == b'\'' {
            // Quoted string: collect content between quotes
            let quote = bytes[pos];
            pos += 1;
            let start = pos;
            while pos < bytes.len() && bytes[pos] != quote {
                pos += 1;
            }
            let text = core::str::from_utf8(&bytes[start..pos]).unwrap_or("");
            // Unescape CSS unicode escapes like \e900
            result.push_str(&unescape_css_string(text));
            if pos < bytes.len() {
                pos += 1;
            } // skip closing quote
        } else if rest_starts_with_ci(bytes, pos, b"counter(") || rest_starts_with_ci(bytes, pos, b"counters(") {
            let nested = !rest_starts_with_ci(bytes, pos, b"counter(");
            pos += if nested { 9 } else { 8 };
            let mut quote = None;
            let len = s[pos..].find(|c: char| {
                match quote {
                    Some(open) if open == c => quote = None,
                    None if matches!(c, '"' | '\'') => quote = Some(c),
                    _ => {}
                }
                c == ')' && quote.is_none()
            });
            let Some(len) = len else { return (None, None) };
            let Some(marker) = crate::layout::counters::marker(&s[pos..pos + len], nested) else { return (None, None) };
            result.push_str(&marker);
            pos += len + 1;
        } else if rest_starts_with_ci(bytes, pos, b"url(") {
            // url(...) inside multi-value content
            pos += 4;
            // Skip past closing paren
            let mut depth = 1usize;
            let url_start = pos;
            while pos < bytes.len() && depth > 0 {
                if bytes[pos] == b'(' {
                    depth += 1;
                } else if bytes[pos] == b')' {
                    depth -= 1;
                }
                if depth > 0 {
                    pos += 1;
                }
            }
            let url_raw = core::str::from_utf8(&bytes[url_start..pos]).unwrap_or("");
            let url = url_raw.trim().trim_matches('"').trim_matches('\'');
            url_found = Some(String::from(url));
            if pos < bytes.len() {
                pos += 1;
            }
        } else if rest_starts_with_ci(bytes, pos, b"open-quote") {
            result.push('\u{201C}');
            pos += 10;
        } else if rest_starts_with_ci(bytes, pos, b"close-quote") {
            result.push('\u{201D}');
            pos += 11;
        } else if rest_starts_with_ci(bytes, pos, b"attr(") {
            pos += 5;
            let Some(len) = s[pos..].find(')') else { return (None, None) };
            let arg = s[pos..pos + len].trim();
            pos += len + 1;
            let (name, fallback) = arg.split_once(',').unwrap_or((arg, ""));
            let name = name.trim();
            if name.is_empty() || name.contains(char::is_whitespace) {
                return (None, None);
            }
            has_attribute = true;
            // Insert literal attribute text, never parse it as CSS or URLs.
            if let Some(value) = host.and_then(|(dom, id)| dom.attr(id, name)) {
                result.push_str(value);
            } else {
                let fallback = fallback.trim();
                if fallback.len() >= 2 && matches!(fallback.as_bytes()[0], b'"' | b'\'')
                    && fallback.as_bytes()[0] == fallback.as_bytes()[fallback.len() - 1]
                {
                    result.push_str(&unescape_css_string(&fallback[1..fallback.len() - 1]));
                }
            }
        } else {
            // Unknown token — skip to next whitespace or quote
            while pos < bytes.len()
                && bytes[pos] != b' '
                && bytes[pos] != b'\t'
                && bytes[pos] != b'"'
                && bytes[pos] != b'\''
            {
                pos += 1;
            }
        }
    }

    if result.is_empty() && url_found.is_none() && !has_attribute {
        // Nothing useful parsed — treat the raw value as a plain text string
        // (handles icon font chars stored as unquoted keywords)
        let stripped = s.trim_matches('"').trim_matches('\'');
        if stripped == "none" || stripped == "normal" {
            return (None, None);
        }
        if stripped.is_empty() {
            return (Some(String::new()), None);
        }
        return (Some(String::from(stripped)), None);
    }

    let text = if result.is_empty() {
        Some(String::new())
    } else {
        Some(result)
    };
    (text, url_found)
}

/// Decode CSS escapes after tokenization. A backslash followed by a non-hex
/// character quotes that character, unlike the escapes in a JavaScript string.
fn unescape_css_string(s: &str) -> String {
    if !s.as_bytes().contains(&b'\\') {
        return String::from(s);
    }
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let Some(next) = chars.next() else {
            out.push(char::REPLACEMENT_CHARACTER);
            break;
        };
        if let Some(mut value) = next.to_digit(16) {
            for _ in 1..6 {
                let Some(d) = chars.peek().and_then(|c| c.to_digit(16)) else { break };
                value = value * 16 + d;
                chars.next();
            }
            if matches!(chars.peek(), Some(' ' | '\t' | '\r' | '\n' | '\x0c')) {
                if chars.next() == Some('\r') && chars.peek() == Some(&'\n') {
                    chars.next();
                }
            }
            let decoded = char::from_u32(value).filter(|&ch| ch != '\0');
            out.push(decoded.unwrap_or(char::REPLACEMENT_CHARACTER));
        } else if next == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
        } else if !matches!(next, '\n' | '\x0c') {
            out.push(next);
        }
    }
    out
}

/// Check if `bytes[pos..]` starts with `prefix` (case-insensitive ASCII).
fn rest_starts_with_ci(bytes: &[u8], pos: usize, prefix: &[u8]) -> bool {
    if pos + prefix.len() > bytes.len() {
        return false;
    }
    for (i, &pb) in prefix.iter().enumerate() {
        let b = bytes[pos + i];
        let bl = if b >= b'A' && b <= b'Z' { b + 32 } else { b };
        let pl = if pb >= b'A' && pb <= b'Z' {
            pb + 32
        } else {
            pb
        };
        if bl != pl {
            return false;
        }
    }
    true
}

/// Extract the URL from `url("...")` or `url(...)`.
fn extract_css_url(s: &str) -> String {
    let s = s.trim();
    let inner = if let Some(rest) = s.strip_prefix("url(") {
        rest.trim_end_matches(')').trim()
    } else if let Some(rest) = s.to_ascii_lowercase().strip_prefix("url(").map(|_| &s[4..]) {
        rest.trim_end_matches(')').trim()
    } else {
        s
    };
    String::from(inner.trim_matches('"').trim_matches('\''))
}

fn parse_clip_path_value(s: &str, parent_fs: FontSize, root_fs: FontSize) -> ClipPathVal {
    let s = s.trim();
    if s == "none" {
        return ClipPathVal::None;
    }

    let dimension = |value: &str| {
        match parse_length_value(value, parent_fs, root_fs) {
            CssValue::Percentage(pct) => Some(ClipLength::Percent(pct)),
            CssValue::Calc(px, pct) => Some(ClipLength::Sum(px / 100, pct)),
            dim => resolve_length(&dim, parent_fs, root_fs).map(ClipLength::Px),
        }
    };
    if let Some(shape) = parse_basic_shape(s, &dimension) {
        return ClipPathVal::Shape(shape);
    }

    if let Some(inner) = s.strip_prefix("rect(").or_else(|| s.strip_prefix("xywh(")).and_then(|v| v.strip_suffix(')')) {
        return parse_edges(inner, s.starts_with("xywh("), &dimension).unwrap_or(ClipPathVal::None);
    }

    if let Some(inner) = s.strip_prefix("inset(").and_then(|v| v.strip_suffix(')')) {
        let tokens = split_whitespace_respecting_parens(inner);
        let mut tokens = tokens.iter().map(|token| token.trim());
        let mut edges = [ClipLength::Px(0); 4];
        let mut count = 0;
        let mut radius = ClipLength::Px(0);
        while let Some(token) = tokens.next() {
            if token == "round" {
                let Some(r) = tokens.next().and_then(&dimension) else {
                    return ClipPathVal::None;
                };
                radius = r;
                break;
            }
            let Some(length) = dimension(token) else {
                return ClipPathVal::None;
            };
            if count == 4 {
                return ClipPathVal::None;
            }
            edges[count] = length;
            count += 1;
        }
        let [top, right, bottom, _] = edges;
        edges = match count {
            1 => [top; 4],
            2 => [top, right, top, right],
            3 => [top, right, bottom, right],
            4 => edges,
            _ => return ClipPathVal::None,
        };
        return ClipPathVal::Inset { edges, radius };
    }

    ClipPathVal::None
}

/// `circle()`, `ellipse()` and `polygon()`
fn parse_basic_shape(text: &str, dimension: &impl Fn(&str) -> Option<ClipLength>) -> Option<BasicShape> {
    let (name, inner) = text.split_once('(')?;
    let inner = inner.trim_end().strip_suffix(')')?;
    if name == "polygon" {
        let mut parts = split_comma_respecting_parens(inner).into_iter().map(|part| part.trim()).peekable();
        let rule = parts.next_if(|part| matches!(*part, "evenodd" | "nonzero"));
        let points = parts.map(|part| {
            let pair = split_whitespace_respecting_parens(part);
            let [x, y] = pair.as_slice() else { return None };
            Some([dimension(x.trim())?, dimension(y.trim())?])
        }).collect::<Option<Vec<_>>>()?;
        return (!points.is_empty()).then(|| BasicShape::Polygon { even_odd: rule == Some("evenodd"), points: points.into() });
    }
    let words = split_whitespace_respecting_parens(inner);
    let words: Vec<&str> = words.iter().map(|word| word.trim()).collect();
    let split = words.iter().position(|word| *word == "at").unwrap_or(words.len());
    let at = match words.get(split + 1..) {
        None => [ClipLength::Percent(5000); 2],
        Some(place) => parse_shape_position(place, dimension)?,
    };
    let radii = words[..split].iter().map(|word| Some(match *word {
        "closest-side" => ShapeRadius::ClosestSide,
        "farthest-side" => ShapeRadius::FarthestSide,
        length => ShapeRadius::Length(dimension(length)?),
    })).collect::<Option<Vec<_>>>()?;
    match (name, radii.as_slice()) {
        ("circle", []) => Some(BasicShape::Circle { radius: ShapeRadius::ClosestSide, at }),
        ("circle", &[radius]) => Some(BasicShape::Circle { radius, at }),
        ("ellipse", []) => Some(BasicShape::Ellipse { radii: [ShapeRadius::ClosestSide; 2], at }),
        ("ellipse", &[x, y]) => Some(BasicShape::Ellipse { radii: [x, y], at }),
        _ => None,
    }
}

/// One or two words of a `<position>`.
fn parse_shape_position(words: &[&str], dimension: &impl Fn(&str) -> Option<ClipLength>) -> Option<[ClipLength; 2]> {
    let value = |word: &str| match word {
        "left" | "top" => Some(ClipLength::Percent(0)),
        "center" => Some(ClipLength::Percent(5000)),
        "right" | "bottom" => Some(ClipLength::Percent(10000)),
        length => dimension(length),
    };
    let half = ClipLength::Percent(5000);
    match *words {
        ["top" | "bottom"] => Some([half, value(words[0])?]),
        [x] => Some([value(x)?, half]),
        [y @ ("top" | "bottom"), x] | [y, x @ ("left" | "right")] => Some([value(x)?, value(y)?]),
        [x, y] => Some([value(x)?, value(y)?]),
        _ => None,
    }
}

// ---------------------------------------------------------------------------

/// `rect(top right bottom left)` and `xywh(x y width height)` as distances
/// from the edges, https://www.w3.org/TR/css-shapes-1/#funcdef-basic-shape-rect
fn parse_edges(inner: &str, sized: bool, dimension: &dyn Fn(&str) -> Option<ClipLength>) -> Option<ClipPathVal> {
    let tokens = split_whitespace_respecting_parens(inner);
    let (values, round) = tokens.split_at_checked(4)?;
    let radius = match round {
        [] => ClipLength::Px(0),
        [word, radius, ..] if word.trim() == "round" => dimension(radius.trim())?,
        _ => return None,
    };
    let parts = |length| match length {
        ClipLength::Px(px) => (px, 0),
        ClipLength::Percent(share) => (0, share),
        ClipLength::Sum(px, share) => (px, share),
    };
    let length = |px, share| match (px, share) {
        (px, 0) => ClipLength::Px(px),
        (0, share) => ClipLength::Percent(share),
        (px, share) => ClipLength::Sum(px, share),
    };
    // From the far edge instead of the near one.
    let opposite = |(px, share): (i32, i32)| length(-px, 10_000 - share);
    let value = |at: usize| dimension(values[at].trim()).map(parts);
    let edges = if sized {
        let [x, y, width, height] = [value(0)?, value(1)?, value(2)?, value(3)?];
        [
            length(y.0, y.1),
            opposite((x.0 + width.0, x.1 + width.1)),
            opposite((y.0 + height.0, y.1 + height.1)),
            length(x.0, x.1),
        ]
    } else {
        let edge = |at: usize, far: bool| match (values[at].trim() == "auto", far) {
            (true, _) => Some(ClipLength::Px(0)),
            (_, true) => value(at).map(opposite),
            _ => value(at).map(|(px, share)| length(px, share)),
        };
        [edge(0, false)?, edge(1, true)?, edge(2, true)?, edge(3, false)?]
    };
    Some(ClipPathVal::Inset { edges, radius })
}

#[cfg(test)]
#[test]
fn rectangles_clip_like_insets() {
    let size = FontSize::MEDIUM;
    for (text, inset) in [
        ("rect(auto 20% auto auto)", "inset(0px 80% 0px 0px)"), ("rect(5px 30px 40px 10px round 3px)",
            "inset(5px calc(100% - 30px) calc(100% - 40px) 10px round 3px)"),
        ("rect(auto calc(26480/128000 * 100%) auto auto)", "inset(0px 79.31% 0px 0px)"),
        ("xywh(10px 0 50% 100%)", "inset(0px calc(50% - 10px) 0px 10px)"), ("rect(1px 2px)", "none"),
    ] {
        assert_eq!(parse_clip_path_value(text, size, size).text(), inset, "{text}");
    }
}
