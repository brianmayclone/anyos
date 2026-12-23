// Background image parsing (litehtml-inspired)
// ---------------------------------------------------------------------------

/// Return the URL and the unconsumed portion containing any image-set descriptors.
fn css_image_url_and_tail(s: &str) -> Option<(&str, &str)> {
    let s = s.trim();
    if let Some(quote @ ('"' | '\'')) = s.chars().next() {
        let mut chars = s[1..].char_indices();
        while let Some((pos, c)) = chars.next() {
            if c == '\\' {
                chars.next();
            } else if c == quote {
                return Some((&s[1..pos + 1], &s[pos + 2..]));
            }
        }
        return None;
    }
    if !s.get(..4)?.eq_ignore_ascii_case("url(") {
        return None;
    }
    let mut i = 4;
    let bytes = s.as_bytes();
    let mut quote: Option<u8> = None;
    let mut depth: i32 = 1;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' {
            i += 2;
            continue;
        }
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if b == b'\'' || b == b'"' {
            quote = Some(b);
            i += 1;
            continue;
        }
        if b == b'(' {
            depth += 1;
        } else if b == b')' {
            depth -= 1;
            if depth == 0 {
                let inner = s[4..i].trim();
                return Some((inner.trim_matches('"').trim_matches('\''), &s[i + 1..]));
            }
        }
        i += 1;
    }
    None
}

fn css_image_density(s: &str) -> Option<i32> {
    use crate::dom::{parse_density_score, supports_image_mime};

    let mut density = None;
    for descriptor in s.split_ascii_whitespace() {
        if let Some(mime) = descriptor
            .strip_prefix("type(")
            .and_then(|d| d.strip_suffix(')'))
        {
            if !supports_image_mime(mime.trim_matches(['"', '\''])) {
                return None;
            }
            continue;
        }
        if density.is_some() {
            return None;
        }
        let d = if let Some(n) = descriptor.strip_suffix("dpi") {
            parse_density_score(n)? / 96
        } else if let Some(n) = descriptor.strip_suffix("dpcm") {
            (parse_density_score(n)? as i64 * 254 / 9600) as i32
        } else {
            parse_density_score(
                descriptor
                    .strip_suffix("dppx")
                    .or_else(|| descriptor.strip_suffix('x'))?,
            )?
        };
        density = Some(d.max(1));
    }
    Some(density.unwrap_or(1000))
}

fn css_image_set(s: &str) -> Option<String> {
    let (_, values) = s.strip_suffix(')')?.split_once('(')?;
    split_comma_respecting_parens(values)
        .into_iter()
        .filter_map(|candidate| {
            let (url, tail) = css_image_url_and_tail(candidate)?;
            let d = css_image_density(&tail.to_ascii_lowercase())?;
            // A declared MIME type determines support. If absent, prefer
            // recognized extensions but keep a URL for unknown server formats.
            let url = unescape_css_string(url);
            let unsupported = !crate::dom::supports_image_url(&url);
            Some(((unsupported, crate::dom::density_rank(d)), url))
        })
        .min_by_key(|&(rank, _)| rank)
        .map(|(_, url)| url)
}

/// Parse `background-image` value: `url(...)`, `image-set(...)`, or CSS gradients.
fn parse_background_image_val(s: &str) -> Option<BackgroundImageVal> {
    let trimmed = s.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower == "none" {
        return Some(BackgroundImageVal::None);
    }
    if lower.starts_with("url(") {
        return css_image_url_and_tail(trimmed)
            .map(|(url, _)| BackgroundImageVal::Url(unescape_css_string(url)));
    }
    if lower.starts_with("image-set(") || lower.starts_with("-webkit-image-set(") {
        return css_image_set(trimmed).map(BackgroundImageVal::Url);
    }
    if lower.starts_with("linear-gradient(") && lower.ends_with(')') {
        let inner = &lower["linear-gradient(".len()..lower.len() - 1];
        return parse_linear_gradient(inner);
    }
    if lower.starts_with("radial-gradient(") && lower.ends_with(')') {
        let inner = &lower["radial-gradient(".len()..lower.len() - 1];
        return parse_radial_gradient(inner);
    }
    if lower.starts_with("conic-gradient(") && lower.ends_with(')') {
        let inner = &lower["conic-gradient(".len()..lower.len() - 1];
        return parse_conic_gradient(inner);
    }
    None
}

/// Parse the interior of `linear-gradient(...)`.
fn parse_linear_gradient(inner: &str) -> Option<BackgroundImageVal> {
    let parts: Vec<&str> = split_comma_respecting_parens(inner);
    if parts.is_empty() {
        return None;
    }

    let mut angle_deg: i32 = 180; // default top-to-bottom
    let mut stops = Vec::new();
    let mut start_idx = 0;

    // Check if first part is an angle or direction
    let first = parts[0].trim();
    let first_direction = first
        .split_once(" in ")
        .map(|(dir, _)| dir.trim())
        .unwrap_or(first);
    if let Some(a) = parse_gradient_angle(first_direction) {
        angle_deg = a;
        start_idx = 1;
    } else if first_direction.starts_with("to ") {
        angle_deg = match first_direction {
            "to top" => 0,
            "to right" => 90,
            "to bottom" => 180,
            "to left" => 270,
            "to top right" | "to right top" => 45,
            "to bottom right" | "to right bottom" => 135,
            "to bottom left" | "to left bottom" => 225,
            "to top left" | "to left top" => 315,
            _ => return None,
        };
        start_idx = 1;
    } else if looks_like_invalid_gradient_angle(first_direction) {
        return None;
    }

    for i in start_idx..parts.len() {
        let part = parts[i].trim();
        let (color_str, position_str) = split_gradient_stop(part);
        let color = crate::css::try_parse_color_pub(color_str)
            .or_else(|| crate::css::named_color_pub(&color_str.to_ascii_lowercase()))?;
        let position = if let Some(pos) = position_str {
            parse_gradient_position(pos)
        } else {
            -1 // auto
        };
        let pixels = position_str
            .and_then(|pos| pos.strip_suffix("px"))
            .and_then(|length| length.parse::<f32>().ok())
            .filter(|px| px.is_finite() && *px >= 0.0);
        stops.push(GradientStop { color, position, pixels });
    }

    if stops.iter().all(|stop| stop.pixels.is_none()) {
        distribute_gradient_positions(&mut stops);
    }
    Some(BackgroundImageVal::LinearGradient { angle_deg, stops })
}

impl GradientStop {
    pub(crate) fn resolve_lengths(stops: &mut [Self], length: f32) {
        if stops.iter().all(|stop| stop.pixels.is_none()) {
            return;
        }
        let mut previous = 0;
        for stop in stops.iter_mut() {
            if let Some(px) = stop.pixels.take() {
                stop.position = (px * 10000.0 / length.max(1.0)) as i32;
            }
            if stop.position >= 0 {
                stop.position = previous.max(stop.position);
                previous = stop.position;
            }
        }
        if let Some(last) = stops.last_mut() {
            if last.position < 0 {
                last.position = previous.max(10000);
            }
        }
        distribute_gradient_positions(stops);
    }
}

fn parse_radial_gradient(inner: &str) -> Option<BackgroundImageVal> {
    let parts: Vec<&str> = split_comma_respecting_parens(inner);
    if parts.len() < 2 {
        return None;
    }

    let mut center_x = 5000;
    let mut center_y = 5000;
    let mut radii_pct = None;
    let mut start_idx = 0;
    let first = parts[0].trim();
    if !looks_like_color_stop(first) {
        let size = first
            .split_once(" at ")
            .map(|(size, _)| size)
            .unwrap_or(first);
        let mut lengths = size.split_whitespace().filter(|&token| token != "ellipse");
        if let (Some(x), Some(y), None) = (lengths.next(), lengths.next(), lengths.next()) {
            let rx = parse_gradient_position(x);
            let ry = parse_gradient_position(y);
            if rx > 0 && ry > 0 {
                radii_pct = Some([rx, ry]);
            }
        }
        let position = first
            .split_once(" at ")
            .map(|(_, pos)| pos)
            .unwrap_or_else(|| first.strip_prefix("at ").unwrap_or("center"));
        if let Some((cx, cy)) = parse_radial_position(position) {
            center_x = cx;
            center_y = cy;
        }
        start_idx = 1;
    }

    let mut stops: Vec<GradientStop> = Vec::new();
    let mut hint = None;
    for part in parts.iter().skip(start_idx) {
        let part = part.trim();
        // A percentage on its own describes the midpoint of the two
        // adjacent colors. Approximate the curve by two linear segments.
        let midpoint = parse_gradient_position(part);
        if midpoint >= 0 {
            if stops.is_empty() || hint.is_some() {
                return None;
            }
            hint = Some(midpoint);
            continue;
        }
        let (color_str, position_str) = split_gradient_stop(part);
        let color = crate::css::try_parse_color_pub(color_str)
            .or_else(|| crate::css::named_color_pub(&color_str.to_ascii_lowercase()))?;
        let position = if let Some(pos) = position_str {
            parse_gradient_position(pos)
        } else {
            -1
        };
        if let Some(position) = hint.take() {
            let prev = stops.last()?.color;
            let mixed = (prev & color) + (((prev ^ color) & 0xfefefefe) >> 1);
            stops.push(GradientStop {
                pixels: None,
                color: mixed,
                position,
            });
        }
        stops.push(GradientStop { color, position, pixels: None });
    }
    if hint.is_some() || stops.len() < 2 {
        return None;
    }
    distribute_gradient_positions(&mut stops);
    Some(BackgroundImageVal::RadialGradient {
        center_x,
        center_y,
        radii_pct,
        stops,
    })
}

fn parse_conic_gradient(inner: &str) -> Option<BackgroundImageVal> {
    let parts: Vec<&str> = split_comma_respecting_parens(inner);
    if parts.len() < 2 {
        return None;
    }

    let mut from_deg = 0;
    let mut center_x = 5000;
    let mut center_y = 5000;
    let mut start_idx = 0;
    let first = parts[0].trim();
    if !looks_like_color_stop(first) {
        let (from, cx, cy) = parse_conic_prelude(first);
        from_deg = from;
        center_x = cx;
        center_y = cy;
        start_idx = 1;
    }

    let mut stops = Vec::new();
    for part in parts.iter().skip(start_idx) {
        let part = part.trim();
        let (color_str, position_str) = split_gradient_stop(part);
        let color = crate::css::try_parse_color_pub(color_str)
            .or_else(|| crate::css::named_color_pub(&color_str.to_ascii_lowercase()))?;
        let position = if let Some(pos) = position_str {
            parse_conic_gradient_position(pos)
        } else {
            -1
        };
        stops.push(GradientStop { color, position, pixels: None });
    }
    distribute_gradient_positions(&mut stops);
    Some(BackgroundImageVal::ConicGradient {
        from_deg,
        center_x,
        center_y,
        stops,
    })
}

fn parse_conic_prelude(s: &str) -> (i32, i32, i32) {
    let mut from_deg = 0;
    let mut center_x = 5000;
    let mut center_y = 5000;
    let lower = s.replace('_', " ").to_ascii_lowercase();
    let mut before_at = lower.as_str();
    let mut after_at = "";
    if let Some((before, after)) = lower.split_once(" at ") {
        before_at = before.trim();
        after_at = after.trim();
    }

    if let Some(rest) = before_at.strip_prefix("from ") {
        if let Some(angle) = parse_gradient_angle(rest.trim()) {
            from_deg = angle;
        }
    }
    if !after_at.is_empty() {
        if let Some((cx, cy)) = parse_radial_position(after_at) {
            center_x = cx;
            center_y = cy;
        }
    }
    (from_deg, center_x, center_y)
}

fn looks_like_color_stop(s: &str) -> bool {
    let lower = s.trim().to_ascii_lowercase();
    lower.starts_with('#')
        || lower.starts_with("rgb(")
        || lower.starts_with("rgba(")
        || lower.starts_with("hsl(")
        || lower.starts_with("hsla(")
        || lower == "transparent"
        || crate::css::named_color_pub(&lower).is_some()
}

fn parse_radial_position(s: &str) -> Option<(i32, i32)> {
    let lower = s.replace('_', " ");
    let lower = lower.to_ascii_lowercase();
    let after_at = lower
        .split_once(" at ")
        .map(|(_, pos)| pos.trim())
        .unwrap_or_else(|| lower.trim());
    if after_at.is_empty() || after_at == "circle" || after_at == "ellipse" {
        return Some((5000, 5000));
    }

    let mut cx = 5000;
    let mut cy = 5000;
    let mut x_set = false;
    for token in after_at.split_whitespace() {
        match token {
            "left" | "right" => {
                cx = if token == "left" { 0 } else { 10000 };
                x_set = true;
            }
            "top" => cy = 0,
            "bottom" => cy = 10000,
            "center" => x_set = true,
            _ if token.ends_with('%') || token == "0" => {
                let pct = parse_gradient_position(token).clamp(0, 10000);
                if x_set {
                    cy = pct;
                } else {
                    cx = pct;
                    x_set = true;
                }
            }
            _ => {}
        }
    }
    Some((cx, cy))
}

fn distribute_gradient_positions(stops: &mut [GradientStop]) {
    if stops.is_empty() {
        return;
    }
    let len = stops.len();
    if stops[0].position < 0 {
        stops[0].position = 0;
    }
    if len > 1 && stops[len - 1].position < 0 {
        stops[len - 1].position = 10000;
    }
    let mut i = 1;
    while i < len.saturating_sub(1) {
        if stops[i].position < 0 {
            let mut j = i + 1;
            while j < len && stops[j].position < 0 {
                j += 1;
            }
            if j < len {
                let start_pos = stops[i - 1].position;
                let end_pos = stops[j].position;
                let span = j - i + 1;
                for k in i..j {
                    stops[k].position =
                        start_pos + ((end_pos - start_pos) as i64 * (k - i + 1) as i64 / span as i64) as i32;
                }
            }
            i = j + 1;
        } else {
            i += 1;
        }
    }
}

fn split_gradient_stop(part: &str) -> (&str, Option<&str>) {
    let s = part.trim();
    if s.is_empty() {
        return (s, None);
    }
    let bytes = s.as_bytes();
    let mut i = 0usize;
    let mut depth = 0u32;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'(' {
            depth += 1;
        } else if b == b')' {
            depth = depth.saturating_sub(1);
        } else if b.is_ascii_whitespace() && depth == 0 {
            let color = s[..i].trim();
            let rest = s[i..].trim();
            return (color, if rest.is_empty() { None } else { Some(rest) });
        }
        i += 1;
    }
    (s, None)
}

fn parse_gradient_angle(s: &str) -> Option<i32> {
    if s.ends_with("deg") {
        return s
            .trim_end_matches("deg")
            .trim()
            .parse::<f32>()
            .ok()
            .map(|a| a as i32);
    }
    if s.ends_with("grad") {
        return s
            .trim_end_matches("grad")
            .trim()
            .parse::<f32>()
            .ok()
            .map(|g| (g * 0.9) as i32);
    }
    if s.ends_with("rad") {
        return s
            .trim_end_matches("rad")
            .trim()
            .parse::<f32>()
            .ok()
            .map(|r| (r * 180.0 / core::f32::consts::PI) as i32);
    }
    if s.ends_with("turn") {
        return s
            .trim_end_matches("turn")
            .trim()
            .parse::<f32>()
            .ok()
            .map(|t| (t * 360.0) as i32);
    }
    None
}

fn looks_like_invalid_gradient_angle(s: &str) -> bool {
    let trimmed = s.trim();
    let starts_numeric = trimmed
        .as_bytes()
        .first()
        .map(|b| b.is_ascii_digit() || *b == b'+' || *b == b'-' || *b == b'.')
        .unwrap_or(false);
    starts_numeric && trimmed.as_bytes().iter().any(|b| b.is_ascii_alphabetic())
}

fn parse_gradient_position(s: &str) -> i32 {
    if s.ends_with('%') {
        if let Ok(v) = s.trim_end_matches('%').parse::<f32>() {
            return (v * 100.0) as i32;
        }
    }
    -1
}

fn parse_conic_gradient_position(s: &str) -> i32 {
    let pos = s.split_whitespace().next().unwrap_or(s).trim();
    if let Some(angle) = parse_gradient_angle(pos) {
        let mut normalized = angle % 360;
        if normalized < 0 {
            normalized += 360;
        }
        return ((normalized as i64 * 10000) / 360) as i32;
    }
    parse_gradient_position(pos)
}

fn split_comma_respecting_parens(s: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let bytes = s.as_bytes();
    let mut start = 0;
    let mut depth: u32 = 0;
    let mut quote = None;
    let mut escaped = false;
    for i in 0..bytes.len() {
        if escaped {
            escaped = false;
            continue;
        }
        if bytes[i] == b'\\' {
            escaped = true;
            continue;
        }
        if let Some(q) = quote {
            if bytes[i] == q {
                quote = None;
            }
            continue;
        }
        match bytes[i] {
            b'"' | b'\'' => quote = Some(bytes[i]),
            b'(' => depth += 1,
            b')' => {
                if depth > 0 {
                    depth -= 1;
                }
            }
            b',' if depth == 0 => {
                parts.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    if start < s.len() {
        parts.push(&s[start..]);
    }
    parts
}

fn split_transform_component_list(s: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (i, b) in s.bytes().enumerate() {
        match b {
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            b',' | b' ' | b'\t' | b'\n' | b'\r' if depth == 0 => {
                if start < i {
                    let part = s[start..i].trim();
                    if !part.is_empty() {
                        parts.push(part);
                    }
                }
                start = i + 1;
            }
            _ => {}
        }
    }
    if start < s.len() {
        let part = s[start..].trim();
        if !part.is_empty() {
            parts.push(part);
        }
    }
    parts
}

fn parse_individual_translate(
    value: &CssValue,
    parent_fs: i32,
    root_fs: i32,
) -> Option<(i32, i32, i32, i32)> {
    match value {
        CssValue::Length(_, _)
        | CssValue::Percentage(_)
        | CssValue::Calc(_, _)
        | CssValue::Number(_) => {
            let (tx, tx_pct) = translate_component_from_value(value, parent_fs, root_fs)?;
            Some((tx, 0, tx_pct, 0))
        }
        CssValue::Keyword(s) => {
            let parts = split_transform_component_list(s);
            if parts.is_empty() {
                return None;
            }
            let (tx, tx_pct) = translate_component_from_str(parts[0], parent_fs, root_fs)?;
            let (ty, ty_pct) = if let Some(y) = parts.get(1) {
                translate_component_from_str(y, parent_fs, root_fs)?
            } else {
                (0, 0)
            };
            Some((tx, ty, tx_pct, ty_pct))
        }
        _ => None,
    }
}

fn translate_component_from_value(
    value: &CssValue,
    parent_fs: i32,
    root_fs: i32,
) -> Option<(i32, i32)> {
    match value {
        CssValue::Length(_, _) => resolve_length(value, parent_fs, root_fs).map(|px| (px, 0)),
        CssValue::Percentage(pct) => Some((0, *pct)),
        CssValue::Calc(px, pct) => Some((px / 100, *pct)),
        CssValue::Number(n) => Some((n / 100, 0)),
        _ => None,
    }
}

/// A length or percentage inside a longer value.
fn parse_length_value(text: &str, font_size: i32, root_font_size: i32) -> CssValue {
    match crate::css::parse_value(&Property::Width, text) {
        CssValue::ViewportMath(text) => {
            let viewport = super::lengths::viewport();
            crate::css::resolve_math(&text, crate::css::MathBasis { viewport, font_size, root_font_size })
        }
        value => value,
    }
}

fn translate_component_from_str(s: &str, parent_fs: i32, root_fs: i32) -> Option<(i32, i32)> {
    if s.contains('(') {
        translate_component_from_value(&parse_length_value(s, parent_fs, root_fs), parent_fs, root_fs)
    } else {
        Some(parse_transform_translate_component(s, parent_fs))
    }
}

fn parse_individual_scale(value: &CssValue) -> Option<(i32, i32)> {
    match value {
        CssValue::Number(n) => {
            let scale = *n * 10;
            Some((scale, scale))
        }
        CssValue::Percentage(p) => {
            let scale = *p / 10;
            Some((scale, scale))
        }
        CssValue::Keyword(s) => {
            let parts = split_transform_component_list(s);
            if parts.is_empty() {
                return None;
            }
            let sx = parse_scale_component(parts[0])?;
            let sy = if let Some(y) = parts.get(1) {
                parse_scale_component(y)?
            } else {
                sx
            };
            Some((sx, sy))
        }
        _ => None,
    }
}

fn parse_scale_component(s: &str) -> Option<i32> {
    let s = s.trim();
    if let Some(num) = s.strip_suffix('%') {
        parse_decimal_fixed100(num).map(|v| v / 10)
    } else {
        parse_decimal_fixed100(s).map(|v| v * 10)
    }
}

fn parse_individual_rotate(value: &CssValue) -> Option<i32> {
    match value {
        CssValue::Number(n) => Some(*n),
        CssValue::Keyword(s) => parse_angle_deg100(s),
        _ => None,
    }
}

fn parse_angle_deg100(s: &str) -> Option<i32> {
    // Convert units before rounding to hundredths of a degree. For example,
    // quantizing 0.125turn first turns an exact 45 degrees into 43.2.
    let s = s.trim();
    let (number, factor) = if let Some(num) = s.strip_suffix("deg") {
        (num, 100.0)
    } else if let Some(num) = s.strip_suffix("turn") {
        (num, 36000.0)
    } else if let Some(num) = s.strip_suffix("grad") {
        (num, 90.0)
    } else if let Some(num) = s.strip_suffix("rad") {
        (num, 18000.0 / core::f64::consts::PI)
    } else {
        (s, 100.0)
    };
    let value = number.parse::<f64>().ok()? * factor;
    if !value.is_finite() {
        return None;
    }
    Some((value + if value < 0.0 { -0.5 } else { 0.5 }) as i32)
}

fn parse_decimal_fixed100(s: &str) -> Option<i32> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let neg = s.starts_with('-');
    let s = if neg || s.starts_with('+') {
        &s[1..]
    } else {
        s
    };
    let mut int_part = 0i32;
    let mut frac = 0i32;
    let mut in_frac = false;
    let mut frac_mul = 10;
    let mut saw_digit = false;
    for &b in s.as_bytes() {
        if b == b'.' && !in_frac {
            in_frac = true;
            continue;
        }
        if !b.is_ascii_digit() {
            return None;
        }
        saw_digit = true;
        if in_frac {
            if frac_mul <= 100 {
                frac += (b - b'0') as i32 * (100 / frac_mul);
                frac_mul *= 10;
            }
        } else {
            int_part = int_part.saturating_mul(10) + (b - b'0') as i32;
        }
    }
    if !saw_digit {
        return None;
    }
    let value = int_part.saturating_mul(100).saturating_add(frac);
    Some(if neg { -value } else { value })
}

#[cfg(test)]
mod declaration_tests {
    use super::*;

    #[test]
    fn inline_style_applies_max_width_calc() {
        let decls = crate::css::parse_inline_style("max-width: calc(50% - 3px)");
        assert_eq!(decls.len(), 1);
        let mut style = default_style();
        for decl in &decls {
            apply_declaration(&mut style, decl, None, 16, 16);
        }
        assert_eq!(style.max_width, None);
        assert_eq!(style.max_width_calc, Some((-300, 5000)));
    }

    #[test]
    fn calc_with_nested_var_is_resolved_after_custom_property_lookup() {
        let decls =
            crate::css::parse_inline_style("width: calc(956px + 2 * var(--container-spacing))");
        assert_eq!(decls.len(), 1);
        assert!(matches!(decls[0].value, CssValue::Keyword(_)));

        let resolved = crate::css::parse_value(&Property::Width, "calc(956px + 2 * 20px)");
        assert!(matches!(resolved, CssValue::Length(99_600, Unit::Px)));
    }

    #[test]
    fn calc_preserves_nested_function_parentheses() {
        let resolved = crate::css::parse_value(&Property::Width, "calc(100% - 0px - env(safe-area-inset-left) - env(safe-area-inset-right))",
        );
        assert!(matches!(resolved, CssValue::Percentage(10000)));
    }

    #[test]
    fn logical_inset_properties_expand_to_physical_offsets() {
        let decls = crate::css::parse_inline_style(
            "inset-inline: calc(.25rem * 6); inset-block: 50%; inset-inline-start: 3px",
        );
        let mut style = default_style();
        for decl in &decls {
            apply_declaration(&mut style, decl, None, 16, 16);
        }

        assert_eq!(style.left_offset, Some(3));
        assert_eq!(style.right_offset, Some(24));
        assert_eq!(style.top, None);
        assert_eq!(style.top_calc, Some((0, 5000)));
        assert_eq!(style.bottom_offset, None);
        assert_eq!(style.bottom_calc, Some((0, 5000)));
    }

    #[test]
    fn zero_depth_translation_keeps_its_percentages() {
        let mut style = default_style();
        for decl in &crate::css::parse_inline_style("transform:translate3d(0,-50%,0)") {
            apply_declaration(&mut style, decl, None, 16, 16);
        }
        assert_eq!(style.transform_ty_pct, -5000);
    }

    #[test]
    fn scales_only_affect_following_translations() {
        let decls = crate::css::parse_inline_style(
            "transform: translateX(10px) scale(.25) translateY(-25%) scaleX(2) translate(20px,12px) rotate(45deg)",
        );
        let mut style = default_style();
        for decl in &decls {
            apply_declaration(&mut style, decl, None, 16, 16);
        }
        assert_eq!((style.transform_sx, style.transform_sy), (500, 250));
        assert_eq!((style.transform_tx, style.transform_ty), (20, 3));
        assert_eq!(style.transform_ty_pct, -625);
        assert_eq!(style.transform_rotate, 4500);
    }

    #[test]
    fn transform_translate_percent_uses_fixed_percent_units() {
        let decls = crate::css::parse_inline_style("transform: translateX(-50%) translateY(25%)");
        let mut style = default_style();
        for decl in &decls {
            apply_declaration(&mut style, decl, None, 16, 16);
        }
        assert_eq!(style.transform_tx_pct, -5000);
        assert_eq!(style.transform_ty_pct, 2500);
    }

    #[test]
    fn individual_translate_percent_uses_fixed_percent_units() {
        let decls = crate::css::parse_inline_style("translate: -50% 25%");
        let mut style = default_style();
        for decl in &decls {
            apply_declaration(&mut style, decl, None, 16, 16);
        }
        assert_eq!(style.transform_tx_pct, -5000);
        assert_eq!(style.transform_ty_pct, 2500);
    }

    #[test]
    fn individual_transform_properties_apply_translate_scale_and_rotate() {
        let decls = crate::css::parse_inline_style(
            "translate: calc(1rem * -2) 50%; scale: 1.05 95%; rotate: 0.25turn",
        );
        let mut style = default_style();
        for decl in &decls {
            apply_declaration(&mut style, decl, None, 16, 16);
        }
        assert_eq!(style.transform_tx, -32);
        assert_eq!(style.transform_ty_pct, 5000);
        assert_eq!(style.transform_sx, 1050);
        assert_eq!(style.transform_sy, 950);
        assert_eq!(style.transform_rotate, 9000);
    }

    #[test]
    fn rotate_units_keep_precision_until_conversion() {
        for (input, expected) in [
            ("rotate: 0.125turn", 4500),
            ("transform: rotateZ(-100grad)", -9000),
            ("transform: rotate(1.57079632679rad)", 9000),
            ("transform: rotate(0.125turn) rotate(-5deg)", 4000),
        ] {
            let mut style = default_style();
            for decl in crate::css::parse_inline_style(input) {
                apply_declaration(&mut style, &decl, None, 16, 16);
            }
            assert_eq!(style.transform_rotate, expected, "{input}");
        }
    }

    #[test]
    fn border_radius_accepts_percentage_for_avatar_circles() {
        let decls = crate::css::parse_inline_style("border-radius: 50%");
        let mut style = default_style();
        for decl in &decls {
            apply_declaration(&mut style, decl, None, 16, 16);
        }
        assert_eq!(style.border_top_left_radius, -5000);
        assert_eq!(style.border_top_right_radius, -5000);
        assert_eq!(style.border_bottom_right_radius, -5000);
        assert_eq!(style.border_bottom_left_radius, -5000);
    }

    #[test]
    fn invalid_gradient_angle_is_rejected() {
        assert!(parse_background_image_val("linear-gradient(90degree, red, red)").is_none());
        assert!(parse_background_image_val("linear-gradient(100gradian, red, red)").is_none());
        assert!(parse_background_image_val("linear-gradient(1.57radian, red, red)").is_none());
        assert!(parse_background_image_val("linear-gradient(0.25turns, red, red)").is_none());
    }

    #[test]
    fn linear_gradient_accepts_space_separated_function_colors() {
        let parsed = parse_background_image_val(
            "linear-gradient(to right, oklch(0.65 0.2 280), rgb(59 130 246 / 1))",
        );
        assert!(matches!(
            parsed,
            Some(BackgroundImageVal::LinearGradient { ref stops, .. }) if stops.len() == 2
        ));
    }

    #[test]
    fn linear_gradient_accepts_modern_color_interpolation_space() {
        let parsed = parse_background_image_val(
            "linear-gradient(to right in oklab, #863bff 0%, #47bfff 100%)",
        );
        match parsed {
            Some(BackgroundImageVal::LinearGradient {
                angle_deg,
                ref stops,
            }) => {
                assert_eq!(angle_deg, 90);
                assert_eq!(stops.len(), 2);
                assert_eq!(stops[0].color, 0xFF863BFF);
                assert_eq!(stops[1].color, 0xFF47BFFF);
            }
            _ => panic!("expected modern color-space gradient"),
        }
    }

    #[test]
    fn background_url_decodes_css_escapes_once() {
        for (css, expected) in [
            (r#"url("data:image/svg+xml,\00003csvg fill='%23abc'/>")"#, "data:image/svg+xml,<svg fill='%23abc'/>"),
            (r"url(img\29 .png)", "img).png"),
            (r"url(hello\)world.png)", "hello)world.png"),
            (r#"url("A\"B).png")"#, "A\"B).png"),
            (r#"image-set("caf\e9.png" 1x)"#, "café.png"),
            (r#"url("pic\n\t.png")"#, "picnt.png"),
            (r"url(\0 \d800 \110000)", "���"),
        ] {
            let Some(BackgroundImageVal::Url(actual)) = parse_background_image_val(css) else {
                panic!("expected image URL for {css}");
            };
            assert_eq!(actual, expected, "{css}");
        }
    }

    #[test]
    fn background_url_preserves_asset_path_case() {
        let parsed = parse_background_image_val("url('/Images/HeroLarge.PNG')");
        assert!(matches!(
            parsed,
            Some(BackgroundImageVal::Url(ref src)) if src == "/Images/HeroLarge.PNG"
        ));
    }

    #[test]
    fn background_set_matches_dpr_and_supported_formats() {
        for (css, expected) in [
            (
                r#"image-set(url("hi.png") 2x, url("normal.png") 1x)"#,
                "normal.png",
            ),
            (
                r#"-webkit-image-set("hi.png" 2dppx, "P,ic.png" 96dpi)"#,
                "P,ic.png",
            ),
            (
                r#"image-set("hi.png" type("image/avif"), url(alt.png) 2x)"#,
                "alt.png",
            ),
            (r#"image-set("hero.avif" 1x, "alt.jpg" 2x)"#, "alt.jpg"),
        ] {
            assert_eq!(css_image_set(css).as_deref(), Some(expected));
        }
    }

    #[test]
    fn background_image_set_uses_first_url_candidate() {
        let parsed =
            parse_background_image_val("image-set(url('/hero.avif') 1x, url('/hero@2x.avif') 2x)");
        assert!(matches!(
            parsed,
            Some(BackgroundImageVal::Url(ref src)) if src == "/hero.avif"
        ));

        let parsed = parse_background_image_val(
            "-webkit-image-set(url(\"/Promo/Hero.JPG\") 1x, url(\"/Promo/Hero_2x.JPG\") 2x)",
        );
        assert!(matches!(
            parsed,
            Some(BackgroundImageVal::Url(ref src)) if src == "/Promo/Hero.JPG"
        ));
    }
}

fn resolve_border_radius(value: &CssValue, parent_fs: i32, root_fs: i32) -> Option<i32> {
    match value {
        CssValue::Length(v, Unit::Percent) | CssValue::Percentage(v) => Some(-(*v).max(0)),
        _ => resolve_length(value, parent_fs, root_fs),
    }
}

/// The entries of a layered property. An invalid entry voids the declaration.
fn apply_layer_list(style: &mut ComputedStyle, decl: &Declaration, parent_fs: i32, root_fs: i32) {
    let text = match &decl.value {
        CssValue::Keyword(text) => text.as_str(),
        CssValue::None => "none",
        CssValue::Auto => "auto",
        _ => return,
    };
    let entries = split_comma_respecting_parens(text);
    fn all<T>(entries: &[&str], parse: impl Fn(&str) -> Option<T>) -> Option<Vec<T>> {
        entries.iter().map(|entry| parse(entry.trim())).collect()
    }
    macro_rules! store {
        ($values:expr, $tail:ident, $first:expr) => {{
            let Some(mut values) = $values else { return };
            let tail = values.split_off(1.min(values.len()));
            let Some(first) = values.pop() else { return };
            if !tail.is_empty() || style.background_rest.is_some() {
                style.background_rest.get_or_insert_with(Default::default).$tail = tail;
            }
            $first(style, first);
        }};
    }
    let image = |entry: &str| match parse_background_image_val(entry) {
        // One image of an unknown kind must not take the others with it.
        None if entries.len() > 1 => Some(BackgroundImageVal::None),
        parsed => parsed,
    };
    let size = |entry: &str| parse_layer_size(entry, parent_fs, root_fs);
    let position = |entry: &str| parse_layer_position(entry, parent_fs, root_fs);
    let axis = |entry: &str| {
        let horizontal = matches!(decl.property, Property::BackgroundPositionX);
        let wrong: [&str; 2] = if horizontal { ["top", "bottom"] } else { ["left", "right"] };
        if entry.split_ascii_whitespace().any(|word| wrong.contains(&word)) {
            return None;
        }
        let edge = |word| matches!(word, "left" | "right" | "top" | "bottom");
        let mut words = entry.split_ascii_whitespace();
        match (words.next()?, words.next()) {
            (side, Some(offset)) if edge(side) => position_from_edge(side, offset, parent_fs, root_fs),
            (word, None) => layer_position(word, parent_fs, root_fs),
            _ => None,
        }
    };
    let set_x = |style: &mut ComputedStyle, x: LayerPosition| {
        (style.background_position_x, style.background_position_x_is_percent, style.background_offset[0]) = (x.value, x.percent, x.offset);
    };
    let set_y = |style: &mut ComputedStyle, y: LayerPosition| {
        (style.background_position_y, style.background_position_y_is_percent, style.background_offset[1]) = (y.value, y.percent, y.offset);
    };
    match decl.property {
        Property::BackgroundImage => store!(all(&entries, image), images, |s: &mut ComputedStyle, v| s.background_image = v),
        Property::BackgroundSize => store!(all(&entries, size), sizes, |s: &mut ComputedStyle, v| s.background_size = v),
        Property::BackgroundRepeat => store!(all(&entries, parse_layer_repeat), repeats, |s: &mut ComputedStyle, v| s.background_repeat = v),
        Property::BackgroundClip => store!(all(&entries, parse_layer_box), clips, |s: &mut ComputedStyle, v| s.background_clip = v),
        Property::BackgroundOrigin => store!(all(&entries, parse_layer_box), origins, |s: &mut ComputedStyle, v| s.background_origin = v),
        Property::BackgroundPositionX => store!(all(&entries, axis), xs, set_x),
        Property::BackgroundPositionY => store!(all(&entries, axis), ys, set_y),
        Property::BackgroundPosition => {
            let Some(pairs) = all(&entries, position) else { return };
            store!(Some(pairs.iter().map(|pair| pair[0]).collect::<Vec<_>>()), xs, set_x);
            store!(Some(pairs.iter().map(|pair| pair[1]).collect::<Vec<_>>()), ys, set_y);
        }
        // Only the first mask is applied.
        Property::MaskImage => if let Some(value) = image(entries[0].trim()) { style.mask_image = value },
        Property::MaskSize => if let Some(value) = size(entries[0].trim()) { style.mask_size = value },
        Property::MaskRepeat => if let Some(value) = parse_layer_repeat(entries[0].trim()) { style.mask_repeat = value },
        Property::MaskClip => if let Some(value) = parse_layer_box(entries[0].trim()) { style.mask_clip = value },
        Property::MaskOrigin => if let Some(value) = parse_layer_box(entries[0].trim()) { style.mask_origin = value },
        Property::MaskPosition => if let Some([x, y]) = position(entries[0].trim()) {
            (style.mask_position_x, style.mask_position_x_is_percent) = (x.value, x.percent);
            (style.mask_position_y, style.mask_position_y_is_percent) = (y.value, y.percent);
            style.mask_offset = [x.offset, y.offset];
        },
        _ => {}
    }
}

fn parse_layer_repeat(entry: &str) -> Option<BackgroundRepeatVal> {
    let mut words = entry.split_ascii_whitespace();
    let first = words.next()?;
    // Spacing and rounding only change how whole tiles are fitted.
    let repeats = |word| match word {
        "repeat" | "space" | "round" => Some(true),
        "no-repeat" => Some(false),
        _ => None,
    };
    let (x, y) = match (first, words.next()) {
        ("repeat-x", None) => (true, false),
        ("repeat-y", None) => (false, true),
        (both, None) => (repeats(both)?, repeats(both)?),
        (x, Some(y)) => (repeats(x)?, repeats(y)?),
    };
    Some(match (x, y) {
        (true, true) => BackgroundRepeatVal::Repeat,
        (true, false) => BackgroundRepeatVal::RepeatX,
        (false, true) => BackgroundRepeatVal::RepeatY,
        (false, false) => BackgroundRepeatVal::NoRepeat,
    })
}

fn parse_layer_box(entry: &str) -> Option<BackgroundClipVal> {
    Some(match entry {
        "border-box" | "no-clip" | "stroke-box" | "view-box" => BackgroundClipVal::BorderBox,
        "padding-box" => BackgroundClipVal::PaddingBox,
        "content-box" | "fill-box" => BackgroundClipVal::ContentBox,
        "text" => BackgroundClipVal::Text,
        _ => return None,
    })
}

fn layer_length(word: &str, parent_fs: i32, root_fs: i32) -> Option<LayerLength> {
    if word == "auto" {
        return Some(LayerLength::Auto);
    }
    let value = crate::css::parse_value(&Property::Width, word);
    match value {
        CssValue::Length(part, Unit::Percent) | CssValue::Percentage(part) => Some(LayerLength::Percent(part)),
        CssValue::Keyword(_) => None,
        value => resolve_length(&value, parent_fs, root_fs).map(LayerLength::Px),
    }
}

fn parse_layer_size(entry: &str, parent_fs: i32, root_fs: i32) -> Option<BackgroundSizeVal> {
    match entry {
        "cover" => return Some(BackgroundSizeVal::Cover),
        "contain" => return Some(BackgroundSizeVal::Contain),
        _ => {}
    }
    let mut words = crate::css::split_words(entry).into_iter();
    let width = layer_length(words.next()?, parent_fs, root_fs)?;
    let height = words.next().map_or(Some(LayerLength::Auto), |word| layer_length(word, parent_fs, root_fs))?;
    let px = |length| match length {
        LayerLength::Auto => Some(-1),
        LayerLength::Px(px) => Some(px.max(0)),
        LayerLength::Percent(_) => None,
    };
    Some(match (px(width), px(height)) {
        (Some(-1), Some(-1)) => BackgroundSizeVal::Auto,
        (Some(width), Some(height)) => BackgroundSizeVal::Explicit(width, height),
        _ => BackgroundSizeVal::Relative(width, height),
    })
}

fn layer_position(word: &str, parent_fs: i32, root_fs: i32) -> Option<LayerPosition> {
    let part = |value| Some(LayerPosition { value, percent: true, offset: 0 });
    match word {
        "left" | "top" => part(0),
        "center" => part(5000),
        "right" | "bottom" => part(10000),
        _ => match layer_length(word, parent_fs, root_fs)? {
            LayerLength::Percent(value) => part(value),
            LayerLength::Px(value) => Some(LayerPosition { value, percent: false, offset: 0 }),
            LayerLength::Auto => None,
        },
    }
}

/// `right 10px`: a distance from the named edge.
fn position_from_edge(side: &str, offset: &str, parent_fs: i32, root_fs: i32) -> Option<LayerPosition> {
    let mut at = layer_position(offset, parent_fs, root_fs)?;
    if matches!(side, "right" | "bottom") {
        at = if at.percent {
            LayerPosition { value: 10000 - at.value, ..at }
        } else {
            LayerPosition { value: 10000, percent: true, offset: -at.value }
        };
    }
    Some(at)
}

/// https://www.w3.org/TR/css-backgrounds-3/#background-position
fn parse_layer_position(entry: &str, parent_fs: i32, root_fs: i32) -> Option<[LayerPosition; 2]> {
    let words = crate::css::split_words(entry);
    let horizontal = |word: &str| matches!(word, "left" | "right");
    let vertical = |word: &str| matches!(word, "top" | "bottom");
    let at = |word: &str| layer_position(word, parent_fs, root_fs);
    let center = LayerPosition { value: 5000, percent: true, offset: 0 };
    match words[..] {
        [word] if vertical(word) => Some([center, at(word)?]),
        [word] => Some([at(word)?, center]),
        [first, second] if vertical(first) || horizontal(second) => Some([at(second)?, at(first)?]),
        [first, second] => Some([at(first)?, at(second)?]),
        [_, _, _] | [_, _, _, _] => {
            let (mut x, mut y) = (None, None);
            let mut index = 0;
            while index < words.len() {
                let word = words[index];
                index += 1;
                if word == "center" {
                    continue;
                }
                if !horizontal(word) && !vertical(word) {
                    return None;
                }
                let offset = words.get(index).copied().filter(|next| *next != "center" && !horizontal(next) && !vertical(next));
                index += offset.is_some() as usize;
                let place = offset.map_or_else(|| at(word), |offset| position_from_edge(word, offset, parent_fs, root_fs))?;
                *(if horizontal(word) { &mut x } else { &mut y }) = Some(place);
            }
            Some([x.unwrap_or(center), y.unwrap_or(center)])
        }
        _ => None,
    }
}

fn parse_position_component(
    s: &str,
    parent_fs: i32,
    root_fs: i32,
    default_value: i32,
    default_is_percent: bool,
) -> (i32, bool) {
    let s = s.trim();
    match s {
        "left" | "top" => (0, true),
        "center" => (5000, true),
        "right" | "bottom" => (10000, true),
        _ => {
            if let Some(stripped) = s.strip_suffix('%') {
                if let Ok(v) = stripped.trim().parse::<i32>() {
                    return (v.saturating_mul(100), true);
                }
            }
            if let Some(dim) = crate::css::try_parse_dimension_pub(s) {
                if matches!(
                    dim,
                    CssValue::Length(_, Unit::Percent) | CssValue::Percentage(_)
                ) {
                    match dim {
                        CssValue::Length(v, Unit::Percent) | CssValue::Percentage(v) => {
                            return (v, true);
                        }
                        _ => {}
                    }
                }
                if let Some(px) = resolve_length(&dim, parent_fs, root_fs) {
                    return (px, false);
                }
            }
            (default_value, default_is_percent)
        }
    }
}

fn parse_position_pair(
    s: &str,
    parent_fs: i32,
    root_fs: i32,
    default_x: i32,
    default_x_is_percent: bool,
    default_y: i32,
    default_y_is_percent: bool,
) -> (i32, bool, i32, bool) {
    let parts: Vec<&str> = s.split_whitespace().collect();
    if parts.is_empty() {
        return (
            default_x,
            default_x_is_percent,
            default_y,
            default_y_is_percent,
        );
    }

    if parts.len() == 1 {
        let part = parts[0];
        if matches!(part, "top" | "bottom") {
            let (y, y_is_percent) =
                parse_position_component(part, parent_fs, root_fs, default_y, default_y_is_percent);
            return (default_x, default_x_is_percent, y, y_is_percent);
        }
        let (x, x_is_percent) =
            parse_position_component(part, parent_fs, root_fs, default_x, default_x_is_percent);
        return (x, x_is_percent, default_y, default_y_is_percent);
    }

    let (x, x_is_percent) = parse_position_component(
        parts[0],
        parent_fs,
        root_fs,
        default_x,
        default_x_is_percent,
    );
    let (y, y_is_percent) = parse_position_component(
        parts[1],
        parent_fs,
        root_fs,
        default_y,
        default_y_is_percent,
    );
    (x, x_is_percent, y, y_is_percent)
}

// ---------------------------------------------------------------------------
