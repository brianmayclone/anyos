// Filter parsing (litehtml-inspired)
// ---------------------------------------------------------------------------

/// A CSS `filter` value like `blur(5px) grayscale(50%) brightness(120%)`.
/// Nothing for a value that is not valid as a whole.
fn parse_filter_value(text: &str, parent_fs: FontSize, root_fs: FontSize) -> Option<FilterVal> {
    let mut filter = FilterVal::none();
    let mut rest = text.trim();
    if rest.eq_ignore_ascii_case("none") {
        return Some(filter);
    }
    while !rest.is_empty() {
        let open = rest.find('(')?;
        let mut depth = 0;
        let close = rest.char_indices().find_map(|(at, c)| {
            depth += (c == '(') as i32 - (c == ')') as i32;
            (c == ')' && depth == 0).then_some(at)
        })?;
        let (name, arg) = (rest[..open].trim().to_ascii_lowercase(), rest[open + 1..close].trim());
        rest = rest[close + 1..].trim_start();
        // An amount left out is a full effect, except for the angle.
        let amount = || if arg.is_empty() { Some(1.0) } else { filter_amount(arg) };
        let share = || amount().map(|value: f32| value.min(1.0));
        filter.active = true;
        filter.colors.push(match name.as_str() {
            "blur" => {
                if !arg.is_empty() {
                    let length = crate::css::try_parse_dimension_pub(arg)?;
                    filter.blur_px = resolve_length(&length, parent_fs, root_fs)?.max(0);
                }
                continue;
            }
            "opacity" => {
                filter.opacity = (filter.opacity as f32 * share()? + 0.5) as i32;
                continue;
            }
            // Not painted yet.
            "drop-shadow" | "url" => continue,
            "brightness" => ColorStep::brightness(amount()?),
            "contrast" => ColorStep::contrast(amount()?),
            "saturate" => ColorStep::saturate(amount()?),
            "grayscale" => ColorStep::grayscale(share()?),
            "sepia" => ColorStep::sepia(share()?),
            "invert" => ColorStep::invert(share()?),
            "hue-rotate" => {
                let (sin, cos) = filter_angle(arg)?;
                ColorStep::hue_rotate(sin, cos)
            }
            _ => return None,
        });
    }
    filter.active.then_some(filter)
}

/// A share as a number or percentage; negative ones are not allowed.
fn filter_amount(text: &str) -> Option<f32> {
    let value = match text.strip_suffix('%') {
        Some(number) => number.parse::<f32>().ok()? / 100.0,
        None => text.parse::<f32>().ok()?,
    };
    (value.is_finite() && value >= 0.0).then_some(value)
}

/// Sine and cosine of an angle.
fn filter_angle(text: &str) -> Option<(f32, f32)> {
    let text = text.to_ascii_lowercase();
    let units = [("grad", 0.9), ("rad", 180.0 / core::f32::consts::PI), ("deg", 1.0), ("turn", 360.0)];
    let degrees = match units.iter().find_map(|(unit, scale)| Some(text.strip_suffix(unit)?.trim().parse::<f32>().ok()? * scale)) {
        Some(degrees) => degrees,
        None if text.is_empty() || text.parse::<f32>() == Ok(0.0) => 0.0,
        None => return None,
    };
    let radians = (degrees % 360.0) as f64 * core::f64::consts::PI / 180.0;
    degrees.is_finite().then(|| (crate::css::sin_f64(radians) as f32, crate::css::cos_f64(radians) as f32))
}

/// Parse a simple float/int string to fixed-point * 100 (returns Option).
fn try_parse_simple_float(s: &str) -> Option<i32> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(dim) = crate::css::try_parse_dimension_pub(s) {
        match dim {
            CssValue::Number(v) => return Some(v),
            CssValue::Length(v, _) => return Some(v),
            _ => {}
        }
    }
    None
}

// ---------------------------------------------------------------------------
