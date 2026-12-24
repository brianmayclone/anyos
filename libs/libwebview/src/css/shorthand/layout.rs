fn expand_flex_shorthand(value_str: &str) -> Vec<Declaration> {
    let lower = to_ascii_lower(value_str.trim());
    let (mut grow, mut shrink, mut basis) = (None, None, None);
    match lower.as_str() {
        "none" => (grow, shrink, basis) = (Some(0), Some(0), Some(CssValue::Auto)),
        "auto" => basis = Some(CssValue::Auto),
        _ => {
            for part in split_top_level_whitespace(&lower) {
                // Numbers without a unit are factors, also zero.
                match part.parse::<f32>().ok().map(|value| (value * 100.0 + 0.5) as i32) {
                    Some(value) if grow.is_none() => grow = Some(value),
                    Some(value) if shrink.is_none() => shrink = Some(value),
                    _ => basis = Some(parse_property_value_ast(&Property::FlexBasis, part)),
                }
            }
            if grow.is_none() && basis.is_none() {
                return Vec::new();
            }
        }
    }
    [
        (Property::FlexGrow, CssValue::Number(grow.unwrap_or(100))),
        (Property::FlexShrink, CssValue::Number(shrink.unwrap_or(100))),
        // Browsers use a percentage, which has no effect in an auto height.
        (Property::FlexBasis, basis.unwrap_or(CssValue::Percentage(0))),
    ]
    .map(|(property, value)| Declaration { property, value, important: false })
    .into()
}

fn expand_gap_shorthand(value_str: &str) -> Vec<Declaration> {
    let parts = split_top_level_whitespace(value_str);
    let mut decls = Vec::new();
    if parts.is_empty() || parts.len() > 2 {
        return decls;
    }
    decls.push(Declaration {
        property: Property::RowGap,
        value: parse_property_value_ast(&Property::RowGap, parts[0]),
        important: false,
    });
    let col = if parts.len() >= 2 { parts[1] } else { parts[0] };
    decls.push(Declaration {
        property: Property::ColumnGap,
        value: parse_property_value_ast(&Property::ColumnGap, col),
        important: false,
    });
    decls
}

/// `<column-width> || <column-count>`, with `auto` for either.
fn expand_columns_shorthand(value_str: &str) -> Vec<Declaration> {
    let (mut width, mut count) = (CssValue::Auto, CssValue::Auto);
    for part in split_top_level_whitespace(value_str) {
        match parse_property_value_ast(&Property::ColumnWidth, part) {
            CssValue::Auto => {}
            found @ CssValue::Number(_) => count = found,
            found @ (CssValue::Length(..) | CssValue::Calc(..) | CssValue::ViewportMath(_)) => width = found,
            _ => return Vec::new(),
        }
    }
    [(Property::ColumnWidth, width), (Property::ColumnCount, count)]
        .map(|(property, value)| Declaration { property, value, important: false }).into()
}

fn expand_overflow_shorthand(value_str: &str) -> Vec<Declaration> {
    let parts: Vec<&str> = value_str.split_whitespace().collect();
    let mut decls = Vec::new();
    if parts.is_empty() {
        return decls;
    }
    decls.push(Declaration {
        property: Property::OverflowX,
        value: parse_property_value_ast(&Property::OverflowX, parts[0]),
        important: false,
    });
    let y = if parts.len() >= 2 { parts[1] } else { parts[0] };
    decls.push(Declaration {
        property: Property::OverflowY,
        value: parse_property_value_ast(&Property::OverflowY, y),
        important: false,
    });
    decls
}

fn expand_border_radius_shorthand(value_str: &str) -> Vec<Declaration> {
    let s = if let Some(pos) = value_str.find('/') { &value_str[..pos] } else { value_str };
    let parts: Vec<&str> = s.split_whitespace().collect();
    if parts.is_empty() {
        return Vec::new();
    }
    let (tl, tr, br, bl) = match parts.len() {
        1 => (parts[0], parts[0], parts[0], parts[0]),
        2 => (parts[0], parts[1], parts[0], parts[1]),
        3 => (parts[0], parts[1], parts[2], parts[1]),
        _ => (parts[0], parts[1], parts[2], parts[3]),
    };
    let mut v = Vec::with_capacity(4);
    v.push(Declaration { property: Property::BorderTopLeftRadius, value: parse_property_value_ast(&Property::BorderTopLeftRadius, tl), important: false });
    v.push(Declaration { property: Property::BorderTopRightRadius, value: parse_property_value_ast(&Property::BorderTopRightRadius, tr), important: false });
    v.push(Declaration { property: Property::BorderBottomRightRadius, value: parse_property_value_ast(&Property::BorderBottomRightRadius, br), important: false });
    v.push(Declaration { property: Property::BorderBottomLeftRadius, value: parse_property_value_ast(&Property::BorderBottomLeftRadius, bl), important: false });
    v
}
