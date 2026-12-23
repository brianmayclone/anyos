/// Width, style and color in any order; what is missing is reset.
fn line_shorthand(value: &str) -> [CssValue; 3] {
    let (mut width, mut style, mut color) = (None, None, None);
    for part in split_top_level_whitespace(value) {
        let lower = to_ascii_lower(part);
        match lower.as_str() {
            "none" => style = Some(CssValue::None),
            "solid" | "dashed" | "dotted" | "double" | "groove" | "ridge" | "inset" | "outset" | "hidden" | "auto" =>
                style = Some(CssValue::Keyword(lower)),
            "thin" | "medium" | "thick" => width = Some(CssValue::Keyword(lower)),
            _ => match parse_property_value_ast(&Property::BorderColor, part) {
                found @ (CssValue::Color(_) | CssValue::CurrentColor) => color = Some(found),
                found @ (CssValue::Length(..) | CssValue::Calc(..) | CssValue::Number(0) | CssValue::ViewportMath(_)) =>
                    width = Some(found),
                _ => {}
            },
        }
    }
    let style = style.unwrap_or(CssValue::None);
    // Without a style there is no line, whatever its width.
    let width = if style == CssValue::None {
        CssValue::Length(0, Unit::Px)
    } else {
        width.unwrap_or_else(|| CssValue::Keyword(String::from("medium")))
    };
    [width, style, color.unwrap_or(CssValue::CurrentColor)]
}

fn expand_border_shorthand(value_str: &str) -> Vec<Declaration> {
    let [width, style, color] = line_shorthand(value_str);
    [(Property::BorderStyle, style), (Property::BorderColor, color), (Property::BorderWidth, width)]
        .map(|(property, value)| Declaration { property, value, important: false }).into()
}

fn expand_background_shorthand(value_str: &str) -> Vec<Declaration> {
    let s = value_str.trim();
    let lower = to_ascii_lower(s);
    if lower == "none" || lower == "transparent" {
        let mut v = Vec::new();
        v.push(Declaration {
            property: Property::BackgroundColor,
            value: CssValue::Color(0x00000000),
            important: false,
        });
        return v;
    }
    if lower == "inherit" {
        let mut v = Vec::new();
        v.push(Declaration {
            property: Property::BackgroundColor,
            value: CssValue::Inherit,
            important: false,
        });
        return v;
    }
    if lower.starts_with("var(") {
        let var_val = parse_var_value(&Property::BackgroundColor, s);
        let mut v = Vec::new();
        v.push(Declaration {
            property: Property::BackgroundColor,
            value: var_val,
            important: false,
        });
        return v;
    }
    let mut found_color: Option<u32> = None;
    let mut found_var: Option<CssValue> = None;
    let mut found_image: Option<String> = None;
    let mut found_repeat: Option<String> = None;
    let mut position_parts: Vec<String> = Vec::new();
    let raw_parts: Vec<&str> = split_background_tokens(s);
    let parts = reassemble_var_parts(&raw_parts.iter().map(|s| *s).collect::<Vec<&str>>());
    for part in &parts {
        let pl = to_ascii_lower(part);
        if pl.starts_with("var(") {
            found_var = Some(parse_var_value(&Property::BackgroundColor, part));
            continue;
        }
        if pl.starts_with("url(")
            || pl.starts_with("image-set(")
            || pl.starts_with("-webkit-image-set(")
            || pl.starts_with("linear-gradient(")
            || pl.starts_with("radial-gradient(")
            || pl.starts_with("conic-gradient(")
            || pl.starts_with("repeating-")
        {
            found_image = Some((*part).to_string());
            continue;
        }
        if matches!(
            pl.as_str(),
            "no-repeat" | "repeat" | "repeat-x" | "repeat-y"
        ) {
            found_repeat = Some(pl);
            continue;
        }
        if matches!(pl.as_str(), "center" | "left" | "right" | "top" | "bottom")
            || matches!(try_parse_dimension(&pl), Some(CssValue::Length(..) | CssValue::Percentage(_)))
        {
            if position_parts.len() < 2 {
                position_parts.push((*part).to_string());
            }
            continue;
        }
        if matches!(
            pl.as_str(),
            "cover"
                | "contain"
                | "fixed"
                | "scroll"
                | "local"
                | "border-box"
                | "padding-box"
                | "content-box"
        ) {
            continue;
        }
        if pl == "transparent" {
            found_color = Some(0x00000000);
            continue;
        }
        if pl == "currentcolor" {
            let mut v = Vec::new();
            v.push(Declaration {
                property: Property::BackgroundColor,
                value: CssValue::CurrentColor,
                important: false,
            });
            return v;
        }
        if let Some(c) = try_parse_color(part) {
            found_color = Some(c);
            continue;
        }
        if let Some(c) = named_color(&pl) {
            found_color = Some(c);
            continue;
        }
    }
    let mut v = Vec::new();
    // A bare position (commonly `background: 0 0` in minified styles)
    // resets omitted layers, unlike the background-position longhand.
    if !position_parts.is_empty() && position_parts.len() == parts.len() && !s.contains(',') {
        for (property, value) in [
            (Property::BackgroundColor, CssValue::Color(0)),
            (Property::BackgroundImage, CssValue::None),
            (Property::BackgroundSize, CssValue::Auto),
            (Property::BackgroundRepeat, CssValue::Keyword("repeat".into())),
            (Property::BackgroundClip, CssValue::Keyword("border-box".into())),
        ] {
            v.push(Declaration { property, value, important: false });
        }
    }
    if let Some(image) = found_image {
        v.push(Declaration {
            property: Property::BackgroundImage,
            value: CssValue::Keyword(image),
            important: false,
        });
    }
    if let Some(repeat) = found_repeat {
        v.push(Declaration {
            property: Property::BackgroundRepeat,
            value: CssValue::Keyword(repeat),
            important: false,
        });
    }
    if !position_parts.is_empty() {
        v.push(Declaration {
            property: Property::BackgroundPosition,
            value: CssValue::Keyword(position_parts.join(" ")),
            important: false,
        });
    }
    if let Some(c) = found_color {
        v.push(Declaration {
            property: Property::BackgroundColor,
            value: CssValue::Color(c),
            important: false,
        });
    } else if let Some(var_val) = found_var {
        v.push(Declaration {
            property: Property::BackgroundColor,
            value: var_val,
            important: false,
        });
    }
    v
}

fn split_background_tokens(s: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let bytes = s.as_bytes();
    let mut start = 0;
    let mut depth = 0;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'(' => depth += 1,
            b')' => {
                if depth > 0 {
                    depth -= 1;
                }
            }
            b' ' | b'\t' if depth == 0 => {
                if start < i {
                    tokens.push(&s[start..i]);
                }
                start = i + 1;
            }
            b',' if depth == 0 => {
                if start < i {
                    tokens.push(&s[start..i]);
                }
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    if start < bytes.len() {
        tokens.push(&s[start..]);
    }
    tokens
}

fn expand_border_side_shorthand(
    value_str: &str,
    width_prop: Property,
    style_prop: Property,
    color_prop: Property,
) -> Vec<Declaration> {
    let [width, style, color] = line_shorthand(value_str);
    [(style_prop, style), (color_prop, color), (width_prop, width)]
        .map(|(property, value)| Declaration { property, value, important: false }).into()
}

fn expand_outline_shorthand(value_str: &str) -> Vec<Declaration> {
    expand_border_side_shorthand(value_str, Property::OutlineWidth, Property::OutlineStyle, Property::OutlineColor)
}

fn expand_text_decoration_shorthand(value_str: &str) -> Vec<Declaration> {
    let lower = to_ascii_lower(value_str);
    let mut decls = Vec::new();
    let line_kw = if lower.contains("underline") {
        "underline"
    } else if lower.contains("line-through") {
        "line-through"
    } else if lower.contains("overline") {
        "overline"
    } else if lower.contains("none") {
        "none"
    } else {
        "none"
    };
    decls.push(Declaration {
        property: Property::TextDecoration,
        value: CssValue::Keyword(String::from(line_kw)),
        important: false,
    });
    decls
}
