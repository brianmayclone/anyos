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
fn parse_background_image_val(s: &str, font_size: FontSize) -> Option<BackgroundImageVal> {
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
    if lower.contains("-gradient(") && (!lower.starts_with('-') || lower.starts_with("-webkit-")) {
        return Gradient::parse(&lower, font_size).map(|gradient| BackgroundImageVal::Gradient(Arc::new(gradient)));
    }
    None
}

pub(super) fn split_comma_respecting_parens(s: &str) -> Vec<&str> {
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

pub(super) fn split_transform_component_list(s: &str) -> Vec<&str> {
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
    parent_fs: FontSize,
    root_fs: FontSize,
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
    parent_fs: FontSize,
    root_fs: FontSize,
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
fn parse_length_value(text: &str, font_size: FontSize, root_font_size: FontSize) -> CssValue {
    match crate::css::parse_value(&Property::Width, text) {
        CssValue::ViewportMath(text) => {
            let viewport = super::lengths::viewport();
            crate::css::resolve_math(&text, crate::css::MathBasis { viewport, font_size, root_font_size })
        }
        value => value,
    }
}

fn translate_component_from_str(s: &str, parent_fs: FontSize, root_fs: FontSize) -> Option<(i32, i32)> {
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

/// The turn in hundredths of a degree and the scales in thousandths of a
/// `matrix()` (CSS Transforms 1, 12.2).
fn matrix_parts(a: f32, b: f32, c: f32, d: f32) -> (i32, i32, i32) {
    let whole = |value: f32| (value + if value < 0.0 { -0.5 } else { 0.5 }) as i32;
    if (b, c) == (0.0, 0.0) {
        return (0, whole(a * 1000.0), whole(d * 1000.0));
    }
    let x = libjs::vm::native_math::sqrt_f64(f64::from(a * a + b * b)) as f32;
    let y = if x == 0.0 { 0.0 } else { (a * d - b * c) / x };
    (whole(crate::style::atan2_degrees(b, a) * 100.0), whole(x * 1000.0), whole(y * 1000.0))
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
            apply_declaration(&mut style, decl, None, FontSize::MEDIUM, FontSize::MEDIUM);
        }
        assert_eq!(style.max_width, None);
        assert_eq!(style.mixed.max_width_calc, Some((-300, 5000)));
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
            apply_declaration(&mut style, decl, None, FontSize::MEDIUM, FontSize::MEDIUM);
        }

        assert_eq!(style.left_offset, Some(3));
        assert_eq!(style.right_offset, Some(24));
        assert_eq!(style.top, None);
        assert_eq!(style.mixed.top_calc, Some((0, 5000)));
        assert_eq!(style.bottom_offset, None);
        assert_eq!(style.mixed.bottom_calc, Some((0, 5000)));
    }

    #[test]
    fn zero_depth_translation_keeps_its_percentages() {
        let mut style = default_style();
        for decl in &crate::css::parse_inline_style("transform:translate3d(0,-50%,0)") {
            apply_declaration(&mut style, decl, None, FontSize::MEDIUM, FontSize::MEDIUM);
        }
        assert_eq!(style.effects.transform_ty_pct, -5000);
    }

    #[test]
    fn scales_only_affect_following_translations() {
        let decls = crate::css::parse_inline_style(
            "transform: translateX(10px) scale(.25) translateY(-25%) scaleX(2) translate(20px,12px) rotate(45deg)",
        );
        let mut style = default_style();
        for decl in &decls {
            apply_declaration(&mut style, decl, None, FontSize::MEDIUM, FontSize::MEDIUM);
        }
        assert_eq!((style.effects.transform_sx, style.effects.transform_sy), (500, 250));
        assert_eq!((style.effects.transform_tx, style.effects.transform_ty), (20, 3));
        assert_eq!(style.effects.transform_ty_pct, -625);
        assert_eq!(style.effects.transform_rotate, 4500);
    }

    #[test]
    fn transform_translate_percent_uses_fixed_percent_units() {
        let decls = crate::css::parse_inline_style("transform: translateX(-50%) translateY(25%)");
        let mut style = default_style();
        for decl in &decls {
            apply_declaration(&mut style, decl, None, FontSize::MEDIUM, FontSize::MEDIUM);
        }
        assert_eq!(style.effects.transform_tx_pct, -5000);
        assert_eq!(style.effects.transform_ty_pct, 2500);
    }

    #[test]
    fn individual_translate_percent_uses_fixed_percent_units() {
        let decls = crate::css::parse_inline_style("translate: -50% 25%");
        let mut style = default_style();
        for decl in &decls {
            apply_declaration(&mut style, decl, None, FontSize::MEDIUM, FontSize::MEDIUM);
        }
        assert_eq!(style.effects.transform_tx_pct, -5000);
        assert_eq!(style.effects.transform_ty_pct, 2500);
    }

    #[test]
    fn individual_transform_properties_apply_translate_scale_and_rotate() {
        let decls = crate::css::parse_inline_style(
            "translate: calc(1rem * -2) 50%; scale: 1.05 95%; rotate: 0.25turn",
        );
        let mut style = default_style();
        for decl in &decls {
            apply_declaration(&mut style, decl, None, FontSize::MEDIUM, FontSize::MEDIUM);
        }
        assert_eq!(style.effects.transform_tx, -32);
        assert_eq!(style.effects.transform_ty_pct, 5000);
        assert_eq!(style.effects.transform_sx, 1050);
        assert_eq!(style.effects.transform_sy, 950);
        assert_eq!(style.effects.transform_rotate, 9000);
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
                apply_declaration(&mut style, &decl, None, FontSize::MEDIUM, FontSize::MEDIUM);
            }
            assert_eq!(style.effects.transform_rotate, expected, "{input}");
        }
    }

    #[test]
    fn border_radius_accepts_percentage_for_avatar_circles() {
        let decls = crate::css::parse_inline_style("border-radius: 50%");
        let mut style = default_style();
        for decl in &decls {
            apply_declaration(&mut style, decl, None, FontSize::MEDIUM, FontSize::MEDIUM);
        }
        assert_eq!(style.border_top_left_radius, -5000);
        assert_eq!(style.border_top_right_radius, -5000);
        assert_eq!(style.border_bottom_right_radius, -5000);
        assert_eq!(style.border_bottom_left_radius, -5000);
    }

    #[test]
    fn invalid_gradient_angle_is_rejected() {
        assert!(parse_background_image_val("linear-gradient(90degree, red, red)", FontSize::MEDIUM).is_none());
        assert!(parse_background_image_val("-webkit-linear-gradient(#e6e6e6 10%, #d9d9d9 90%)", FontSize::MEDIUM).is_some());
        assert!(parse_background_image_val("-moz-linear-gradient(#e6e6e6 10%, #d9d9d9 90%)", FontSize::MEDIUM).is_none());
        assert!(parse_background_image_val("linear-gradient(100gradian, red, red)", FontSize::MEDIUM).is_none());
        assert!(parse_background_image_val("linear-gradient(1.57radian, red, red)", FontSize::MEDIUM).is_none());
        assert!(parse_background_image_val("linear-gradient(0.25turns, red, red)", FontSize::MEDIUM).is_none());
    }

    #[test]
    fn gradients_accept_modern_colors_and_spaces() {
        for css in ["linear-gradient(to right, oklch(0.65 0.2 280), rgb(59 130 246 / 1))",
            "linear-gradient(to right in oklab, #863bff 0%, #47bfff 100%)"] {
            assert!(matches!(parse_background_image_val(css, FontSize::MEDIUM), Some(BackgroundImageVal::Gradient(_))), "{css}");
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
            let Some(BackgroundImageVal::Url(actual)) = parse_background_image_val(css, FontSize::MEDIUM) else {
                panic!("expected image URL for {css}");
            };
            assert_eq!(actual, expected, "{css}");
        }
    }

    #[test]
    fn background_url_preserves_asset_path_case() {
        let parsed = parse_background_image_val("url('/Images/HeroLarge.PNG')", FontSize::MEDIUM);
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
            parse_background_image_val("image-set(url('/hero.avif') 1x, url('/hero@2x.avif') 2x)", FontSize::MEDIUM);
        assert!(matches!(
            parsed,
            Some(BackgroundImageVal::Url(ref src)) if src == "/hero.avif"
        ));

        let parsed = parse_background_image_val(
            "-webkit-image-set(url(\"/Promo/Hero.JPG\") 1x, url(\"/Promo/Hero_2x.JPG\") 2x)", FontSize::MEDIUM);
        assert!(matches!(
            parsed,
            Some(BackgroundImageVal::Url(ref src)) if src == "/Promo/Hero.JPG"
        ));
    }
}

fn resolve_border_radius(value: &CssValue, parent_fs: FontSize, root_fs: FontSize) -> Option<i32> {
    match value {
        CssValue::Length(v, Unit::Percent) | CssValue::Percentage(v) => Some(-(*v).max(0)),
        _ => resolve_length(value, parent_fs, root_fs),
    }
}

/// The entries of a layered property. An invalid entry voids the declaration.
fn apply_layer_list(style: &mut ComputedStyle, decl: &Declaration, parent_fs: FontSize, root_fs: FontSize) {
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
        ($values:expr, $tail:ident, $first:expr) => { store!(backdrop.background_rest, $values, $tail, $first) };
        ($part:ident . $rest:ident, $values:expr, $tail:ident, $first:expr) => {{
            let Some(mut values) = $values else { return };
            let tail = values.split_off(1.min(values.len()));
            let Some(first) = values.pop() else { return };
            if !tail.is_empty() || style.$part.$rest.is_some() {
                style.$part.$rest.get_or_insert_with(Default::default).$tail = tail;
            }
            $first(style, first);
        }};
    }
    let image = |entry: &str| match parse_background_image_val(entry, parent_fs) {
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
        (style.backdrop.background_position_x, style.backdrop.background_position_x_is_percent, style.backdrop.background_offset[0]) = (x.value, x.percent, x.offset);
    };
    let set_y = |style: &mut ComputedStyle, y: LayerPosition| {
        (style.backdrop.background_position_y, style.backdrop.background_position_y_is_percent, style.backdrop.background_offset[1]) = (y.value, y.percent, y.offset);
    };
    match decl.property {
        Property::BackgroundImage => store!(all(&entries, image), images, |s: &mut ComputedStyle, v| s.backdrop.background_image = v),
        Property::BackgroundSize => store!(all(&entries, size), sizes, |s: &mut ComputedStyle, v| s.backdrop.background_size = v),
        Property::BackgroundRepeat => store!(all(&entries, parse_layer_repeat), repeats, |s: &mut ComputedStyle, v| s.backdrop.background_repeat = v),
        Property::BackgroundClip => store!(all(&entries, parse_layer_box), clips, |s: &mut ComputedStyle, v| s.backdrop.background_clip = v),
        Property::BackgroundOrigin => store!(all(&entries, parse_layer_box), origins, |s: &mut ComputedStyle, v| s.backdrop.background_origin = v),
        Property::BackgroundPositionX => store!(all(&entries, axis), xs, set_x),
        Property::BackgroundPositionY => store!(all(&entries, axis), ys, set_y),
        Property::BackgroundPosition => {
            let Some(pairs) = all(&entries, position) else { return };
            store!(Some(pairs.iter().map(|pair| pair[0]).collect::<Vec<_>>()), xs, set_x);
            store!(Some(pairs.iter().map(|pair| pair[1]).collect::<Vec<_>>()), ys, set_y);
        }
        Property::MaskImage =>
            store!(mask.mask_rest, all(&entries, image), images, |s: &mut ComputedStyle, v| set_rare!(s, mask, mask_image, v)),
        Property::MaskSize =>
            store!(mask.mask_rest, all(&entries, size), sizes, |s: &mut ComputedStyle, v| set_rare!(s, mask, mask_size, v)),
        Property::MaskRepeat =>
            store!(mask.mask_rest, all(&entries, parse_layer_repeat), repeats, |s: &mut ComputedStyle, v| set_rare!(s, mask, mask_repeat, v)),
        Property::MaskClip =>
            store!(mask.mask_rest, all(&entries, parse_layer_box), clips, |s: &mut ComputedStyle, v| set_rare!(s, mask, mask_clip, v)),
        Property::MaskOrigin =>
            store!(mask.mask_rest, all(&entries, parse_layer_box), origins, |s: &mut ComputedStyle, v| set_rare!(s, mask, mask_origin, v)),
        Property::MaskPosition => {
            let Some(pairs) = all(&entries, position) else { return };
            store!(mask.mask_rest, Some(pairs.iter().map(|pair| pair[0]).collect::<Vec<_>>()), xs, |s: &mut ComputedStyle, x: LayerPosition| {
                (s.mask.mask_position_x, s.mask.mask_position_x_is_percent, s.mask.mask_offset[0]) = (x.value, x.percent, x.offset);
            });
            store!(mask.mask_rest, Some(pairs.iter().map(|pair| pair[1]).collect::<Vec<_>>()), ys, |s: &mut ComputedStyle, y: LayerPosition| {
                (s.mask.mask_position_y, s.mask.mask_position_y_is_percent, s.mask.mask_offset[1]) = (y.value, y.percent, y.offset);
            });
        }
        Property::MaskComposite => if let Some(ways) = all(&entries, parse_mask_composite) {
            // The usual way needs no list.
            let ways = if ways.iter().all(|way| *way == MaskComposite::Add) { Vec::new() } else { ways };
            set_rare!(style, mask, mask_composite, ways);
        },
        _ => {}
    }
}

/// The older names belong to `-webkit-mask-composite`.
fn parse_mask_composite(entry: &str) -> Option<MaskComposite> {
    Some(match entry {
        "add" | "source-over" => MaskComposite::Add,
        "subtract" | "source-out" => MaskComposite::Subtract,
        "intersect" | "source-in" => MaskComposite::Intersect,
        "exclude" | "xor" => MaskComposite::Exclude,
        _ => return None,
    })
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

fn layer_length(word: &str, parent_fs: FontSize, root_fs: FontSize) -> Option<LayerLength> {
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

fn parse_layer_size(entry: &str, parent_fs: FontSize, root_fs: FontSize) -> Option<BackgroundSizeVal> {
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

fn layer_position(word: &str, parent_fs: FontSize, root_fs: FontSize) -> Option<LayerPosition> {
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
fn position_from_edge(side: &str, offset: &str, parent_fs: FontSize, root_fs: FontSize) -> Option<LayerPosition> {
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
fn parse_layer_position(entry: &str, parent_fs: FontSize, root_fs: FontSize) -> Option<[LayerPosition; 2]> {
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
    parent_fs: FontSize,
    root_fs: FontSize,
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
    parent_fs: FontSize,
    root_fs: FontSize,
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
