// Clip-path parsing
// ---------------------------------------------------------------------------

/// Parse `clip: rect(top, right, bottom, left)` into [top, right, bottom, left] in px.
/// Also accepts space-separated values (legacy syntax).
fn parse_clip_rect(s: &str, parent_fs: i32, root_fs: i32) -> Option<[i32; 4]> {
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
        .map(|s| s.content.as_deref().unwrap()).collect::<Vec<_>>();
    let after = page.resolved_pseudo_styles.after.iter().flatten()
        .map(|s| s.content.as_deref().unwrap()).collect::<Vec<_>>();
    assert_eq!(before, ["Settings & links", ""]);
    assert_eq!(after, ["(empty)", "(url(test.png))"]);
}

/// Parse a CSS `content` property value.
///
/// Handles:
/// - Quoted strings: `"text"` or `'text'`
/// - `none` / `normal` → (None, None)
/// - `counter(name)` / `counter(name, style)` → encoded as `\x01COUNTER:name\x01` in text
/// - `counters(name, sep)` → encoded as `\x01COUNTER:name\x01`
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
        } else if rest_starts_with_ci(bytes, pos, b"counter(") {
            pos += 8;
            let (name, new_pos) = read_counter_name(bytes, pos);
            pos = new_pos;
            result.push('\x01');
            result.push_str("COUNTER:");
            result.push_str(&name);
            result.push('\x01');
        } else if rest_starts_with_ci(bytes, pos, b"counters(") {
            pos += 9;
            let (name, new_pos) = read_counter_name(bytes, pos);
            pos = new_pos;
            result.push('\x01');
            result.push_str("COUNTER:");
            result.push_str(&name);
            result.push('\x01');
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

/// Read a counter name from bytes starting at `pos` (inside counter(...) after the `(`).
/// Returns (name, new_pos) where new_pos is after the closing `)`.
fn read_counter_name(bytes: &[u8], mut pos: usize) -> (String, usize) {
    // Skip whitespace
    while pos < bytes.len() && (bytes[pos] == b' ' || bytes[pos] == b'\t') {
        pos += 1;
    }
    let start = pos;
    // Read until comma or closing paren
    while pos < bytes.len() && bytes[pos] != b',' && bytes[pos] != b')' {
        pos += 1;
    }
    let name = core::str::from_utf8(&bytes[start..pos])
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    // Skip past closing paren (and anything between comma and paren)
    let mut depth = 1i32;
    while pos < bytes.len() && depth > 0 {
        if bytes[pos] == b'(' {
            depth += 1;
        } else if bytes[pos] == b')' {
            depth -= 1;
        }
        pos += 1;
    }
    (name, pos)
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

fn parse_clip_path_value(s: &str, parent_fs: i32, root_fs: i32) -> ClipPathVal {
    let s = s.trim();
    if s == "none" {
        return ClipPathVal::None;
    }

    if s.starts_with("circle(") {
        let inner = s.trim_start_matches("circle(").trim_end_matches(')').trim();
        // "50px at 100px 100px" or "50%" or "50px"
        let parts: Vec<&str> = inner.split_whitespace().collect();
        let radius = if !parts.is_empty() {
            resolve_clip_dim(parts[0], parent_fs, root_fs)
        } else {
            50
        };
        let (cx, cy) = if parts.len() >= 4 && parts[1] == "at" {
            (
                resolve_clip_dim(parts[2], parent_fs, root_fs),
                resolve_clip_dim(parts[3], parent_fs, root_fs),
            )
        } else {
            (50, 50)
        }; // default: center (percentage-like)
        return ClipPathVal::Circle { radius, cx, cy };
    }

    if let Some(inner) = s.strip_prefix("inset(").and_then(|v| v.strip_suffix(')')) {
        let dimension = |value: &str| {
            let dim = crate::css::try_parse_dimension_pub(value)?;
            match dim {
                CssValue::Percentage(pct) => Some(ClipLength::Percent(pct)),
                _ => resolve_length(&dim, parent_fs, root_fs).map(ClipLength::Px),
            }
        };
        let mut tokens = inner.split_ascii_whitespace();
        let mut edges = [ClipLength::Px(0); 4];
        let mut count = 0;
        let mut radius = ClipLength::Px(0);
        while let Some(token) = tokens.next() {
            if token == "round" {
                let Some(r) = tokens.next().and_then(dimension) else {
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

fn resolve_clip_dim(s: &str, parent_fs: i32, root_fs: i32) -> i32 {
    if let Some(dim) = crate::css::try_parse_dimension_pub(s) {
        if let Some(px) = resolve_length(&dim, parent_fs, root_fs) {
            return px;
        }
    }
    0
}

// ---------------------------------------------------------------------------
