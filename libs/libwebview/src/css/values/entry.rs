pub fn parse_value(property: &Property, value_str: &str) -> CssValue {
    let s = value_str.trim();
    if s.is_empty() {
        return CssValue::None;
    }

    let lower = to_ascii_lower(s);
    if matches!(property, Property::SvgLook(1..)) && lower != "inherit" {
        return CssValue::Keyword(String::from(s));
    }
    match lower.as_str() {
        "auto" => return CssValue::Auto,
        "none" => return CssValue::None,
        "inherit" => return CssValue::Inherit,
        "transparent" => return CssValue::Color(0x00000000),
        _ => {}
    }

    if lower.starts_with("var(") {
        return parse_var_value(property, s);
    }
    // One entry per layer. Only addresses depend on the case.
    if is_layer_list(property) {
        let image = matches!(property, Property::BackgroundImage | Property::MaskImage | Property::BorderImageSource);
        return CssValue::Keyword(if image { String::from(s) } else { lower });
    }
    if lower.contains("var(") {
        return CssValue::Keyword(String::from(s));
    }
    if let Some(open) = lower.find('(') {
        if is_math_function(&lower[..open]) && (is_entire_css_function(&lower, &lower[..open]) || !lower.ends_with(')')) {
            return parse_math_value(s);
        }
    }

    if lower == "currentcolor" {
        return CssValue::CurrentColor;
    }

    if is_color_property(property) {
        if let Some(c) = try_parse_color(s) {
            return CssValue::Color(c);
        }
    }

    if s.starts_with('#') || lower.starts_with("rgb") {
        if let Some(c) = try_parse_color(s) {
            return CssValue::Color(c);
        }
    }

    if is_color_property(property) {
        if let Some(c) = named_color(&lower) {
            return CssValue::Color(c);
        }
    }

    if let Some(v) = property_dimension(property, s) {
        return v;
    }

    let is_case_sensitive = matches!(
        property,
        Property::GridColumn
            | Property::GridColumnStart
            | Property::GridColumnEnd
            | Property::GridRow
            | Property::GridRowStart
            | Property::GridRowEnd
            | Property::GridArea
            | Property::GridTemplateAreas
            | Property::GridTemplateColumns
            | Property::GridTemplateRows
            | Property::FontFamily
            | Property::Content
            | Property::ListStyleType
            | Property::Background
            | Property::BackgroundImage
            | Property::MaskImage
            | Property::Filter
            | Property::BackdropFilter
            | Property::ClipPath
            | Property::Cursor
            | Property::Animation
            | Property::AnimationName
    );
    if is_case_sensitive {
        CssValue::Keyword(String::from(s))
    } else {
        CssValue::Keyword(lower)
    }
}

fn is_layer_list(property: &Property) -> bool {
    matches!(
        property,
        Property::BackgroundImage | Property::BackgroundSize | Property::BackgroundRepeat | Property::BackgroundClip
            | Property::BackgroundOrigin | Property::BackgroundPosition | Property::BackgroundPositionX
            | Property::BackgroundPositionY | Property::MaskImage | Property::MaskSize | Property::MaskRepeat
            | Property::MaskClip | Property::MaskOrigin | Property::MaskPosition | Property::MaskComposite
            | Property::BorderImageSource | Property::BorderImageSlice | Property::BorderImageWidth
            | Property::BorderImageOutset | Property::BorderImageRepeat
    )
}

fn is_entire_css_function(s: &str, name: &str) -> bool {
    let prefix_len = name.len();
    if !s.starts_with(name) || s.as_bytes().get(prefix_len) != Some(&b'(') {
        return false;
    }

    let bytes = s.as_bytes();
    let mut depth = 0u32;
    for (i, &b) in bytes.iter().enumerate().skip(prefix_len) {
        match b {
            b'(' => depth += 1,
            b')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return i == bytes.len() - 1;
                }
            }
            _ => {}
        }
    }
    false
}

fn parse_var_value(property: &Property, s: &str) -> CssValue {
    let inner = s.trim();
    let inner = if inner.starts_with("var(") || inner.starts_with("VAR(") {
        &inner[4..]
    } else {
        inner
    };
    let inner = inner.trim_end_matches(')').trim();

    if let Some(comma) = inner.find(',') {
        let name = inner[..comma].trim();
        let fallback_str = inner[comma + 1..].trim();
        let fallback = if fallback_str.is_empty() {
            None
        } else {
            Some(Box::new(parse_value(property, fallback_str)))
        };
        CssValue::Var(String::from(name), fallback)
    } else {
        CssValue::Var(String::from(inner), None)
    }
}

fn is_color_property(p: &Property) -> bool {
    matches!(
        p,
        Property::Color
            | Property::SvgFill
            | Property::SvgStroke
            | Property::SvgLook(0)
            | Property::BackgroundColor
            | Property::Background
            | Property::BorderColor
            | Property::BorderTopColor
            | Property::BorderRightColor
            | Property::BorderBottomColor
            | Property::BorderLeftColor
            | Property::OutlineColor
            | Property::ColumnRuleColor
            | Property::TextDecorationColor
            | Property::AccentColor
    )
}
