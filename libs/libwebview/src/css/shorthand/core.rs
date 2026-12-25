fn is_expandable_shorthand(p: &Property) -> bool {
    matches!(
        p,
        Property::Margin
            | Property::Padding
            | Property::Border
            | Property::BorderTop
            | Property::BorderRight
            | Property::BorderBottom
            | Property::BorderLeft
            | Property::BorderRadius
            | Property::BorderColor
            | Property::BorderWidth
            | Property::BorderStyle
            | Property::Outline
            | Property::ListStyle
            | Property::Columns
            | Property::ColumnRule
            | Property::Flex
            | Property::Gap
            | Property::Overflow
            | Property::Background
            | Property::Mask
            | Property::BorderImage
            | Property::TextDecoration
            | Property::Inset
            | Property::BorderInline
            | Property::BorderBlock
            | Property::MarginInline
            | Property::MarginBlock
            | Property::PaddingInline
            | Property::PaddingBlock
            | Property::InsetInline
            | Property::InsetBlock
            | Property::BorderInlineWidth
            | Property::BorderBlockWidth
            | Property::BorderInlineStyle
            | Property::BorderBlockStyle
            | Property::BorderInlineColor
            | Property::BorderBlockColor
            | Property::GridTemplate
            | Property::Grid
            | Property::GridTemplateAreas
    )
}

/// One value for both sides, or one for the start and one for the end.
fn expand_pair_shorthand(value_str: &str, start: Property, end: Property) -> Vec<Declaration> {
    let parts = split_top_level_whitespace(value_str);
    let (first, last) = match parts.as_slice() {
        [both] => (both, both),
        [first, last] => (first, last),
        _ => return Vec::new(),
    };
    [(start, first), (end, last)].into_iter().map(|(property, text)| {
        let value = parse_property_value_ast(&property, text);
        Declaration { property, value, important: false }
    }).collect()
}

fn expand_shorthand(property: Property, value_str: &str) -> Vec<Declaration> {
    match &property {
        Property::Margin => expand_box_shorthand(
            value_str,
            Property::MarginTop,
            Property::MarginRight,
            Property::MarginBottom,
            Property::MarginLeft,
        ),
        Property::Padding => expand_box_shorthand(
            value_str,
            Property::PaddingTop,
            Property::PaddingRight,
            Property::PaddingBottom,
            Property::PaddingLeft,
        ),
        Property::Border => expand_border_shorthand(value_str),
        Property::BorderColor | Property::BorderWidth | Property::BorderStyle
            if split_top_level_whitespace(value_str).len() > 1 =>
        {
            let [top, right, bottom, left] = match property {
                Property::BorderColor => [
                    Property::BorderTopColor, Property::BorderRightColor, Property::BorderBottomColor,
                    Property::BorderLeftColor,
                ],
                Property::BorderWidth => [
                    Property::BorderTopWidth, Property::BorderRightWidth, Property::BorderBottomWidth,
                    Property::BorderLeftWidth,
                ],
                _ => [
                    Property::BorderTopStyle, Property::BorderRightStyle, Property::BorderBottomStyle,
                    Property::BorderLeftStyle,
                ],
            };
            expand_box_shorthand(value_str, top, right, bottom, left)
        }
        Property::Flex => expand_flex_shorthand(value_str),
        Property::Gap => expand_gap_shorthand(value_str),
        Property::Overflow => expand_overflow_shorthand(value_str),
        Property::Background => expand_layer_shorthand(value_str, false),
        Property::Mask => expand_layer_shorthand(value_str, true),
        Property::BorderImage => expand_border_image_shorthand(value_str),
        Property::BorderTop => expand_border_side_shorthand(
            value_str,
            Property::BorderTopWidth,
            Property::BorderTopStyle,
            Property::BorderTopColor,
        ),
        Property::BorderRight => expand_border_side_shorthand(
            value_str,
            Property::BorderRightWidth,
            Property::BorderRightStyle,
            Property::BorderRightColor,
        ),
        Property::BorderBottom => expand_border_side_shorthand(
            value_str,
            Property::BorderBottomWidth,
            Property::BorderBottomStyle,
            Property::BorderBottomColor,
        ),
        Property::BorderLeft => expand_border_side_shorthand(
            value_str,
            Property::BorderLeftWidth,
            Property::BorderLeftStyle,
            Property::BorderLeftColor,
        ),
        Property::BorderRadius => expand_border_radius_shorthand(value_str),
        Property::Outline => expand_outline_shorthand(value_str),
        Property::ListStyle => expand_list_style_shorthand(value_str),
        Property::ColumnRule => expand_border_side_shorthand(
            value_str,
            Property::ColumnRuleWidth,
            Property::ColumnRuleStyle,
            Property::ColumnRuleColor,
        ),
        Property::Columns => expand_columns_shorthand(value_str),
        Property::TextDecoration => expand_text_decoration_shorthand(value_str),
        Property::BorderInline => [Property::BorderLeft, Property::BorderRight]
            .into_iter().flat_map(|side| expand_shorthand(side, value_str)).collect(),
        Property::BorderBlock => [Property::BorderTop, Property::BorderBottom]
            .into_iter().flat_map(|side| expand_shorthand(side, value_str)).collect(),
        Property::MarginInline => expand_pair_shorthand(value_str, Property::MarginLeft, Property::MarginRight),
        Property::MarginBlock => expand_pair_shorthand(value_str, Property::MarginTop, Property::MarginBottom),
        Property::PaddingInline => expand_pair_shorthand(value_str, Property::PaddingLeft, Property::PaddingRight),
        Property::PaddingBlock => expand_pair_shorthand(value_str, Property::PaddingTop, Property::PaddingBottom),
        Property::InsetInline => expand_pair_shorthand(value_str, Property::Left, Property::Right),
        Property::InsetBlock => expand_pair_shorthand(value_str, Property::Top, Property::Bottom),
        Property::BorderInlineWidth => expand_pair_shorthand(value_str, Property::BorderLeftWidth, Property::BorderRightWidth),
        Property::BorderBlockWidth => expand_pair_shorthand(value_str, Property::BorderTopWidth, Property::BorderBottomWidth),
        Property::BorderInlineStyle => expand_pair_shorthand(value_str, Property::BorderLeftStyle, Property::BorderRightStyle),
        Property::BorderBlockStyle => expand_pair_shorthand(value_str, Property::BorderTopStyle, Property::BorderBottomStyle),
        Property::BorderInlineColor => expand_pair_shorthand(value_str, Property::BorderLeftColor, Property::BorderRightColor),
        Property::BorderBlockColor => expand_pair_shorthand(value_str, Property::BorderTopColor, Property::BorderBottomColor),
        Property::Inset => expand_box_shorthand(
            value_str,
            Property::Top,
            Property::Right,
            Property::Bottom,
            Property::Left,
        ),
        Property::GridTemplate => expand_grid_template_shorthand(value_str),
        Property::Grid => expand_grid_shorthand(value_str),
        Property::GridTemplateAreas => expand_grid_template_areas(value_str),
        _ => {
            let value = parse_property_value_ast(&property, value_str);
            let mut v = Vec::new();
            v.push(Declaration {
                property: property.clone(),
                value,
                important: false,
            });
            v
        }
    }
}

fn expand_box_shorthand(
    value_str: &str,
    top: Property,
    right: Property,
    bottom: Property,
    left: Property,
) -> Vec<Declaration> {
    let parts = split_top_level_whitespace(value_str);
    if parts.is_empty() {
        return Vec::new();
    }
    let (t, r, b, l) = match parts.len() {
        1 => (parts[0], parts[0], parts[0], parts[0]),
        2 => (parts[0], parts[1], parts[0], parts[1]),
        3 => (parts[0], parts[1], parts[2], parts[1]),
        _ => (parts[0], parts[1], parts[2], parts[3]),
    };
    let mut v = Vec::with_capacity(4);
    let v_t = parse_property_value_ast(&top, t);
    v.push(Declaration { property: top, value: v_t, important: false });
    let v_r = parse_property_value_ast(&right, r);
    v.push(Declaration { property: right, value: v_r, important: false });
    let v_b = parse_property_value_ast(&bottom, b);
    v.push(Declaration { property: bottom, value: v_b, important: false });
    let v_l = parse_property_value_ast(&left, l);
    v.push(Declaration { property: left, value: v_l, important: false });
    v
}

/// Words of a value; spaces inside of functions do not separate.
pub(crate) fn split_words(value: &str) -> Vec<&str> {
    split_top_level_whitespace(value)
}

fn split_top_level_whitespace(value_str: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start: Option<usize> = None;
    let mut depth = 0u32;
    let mut in_quote: Option<u8> = None;
    let bytes = value_str.as_bytes();

    for (i, &b) in bytes.iter().enumerate() {
        match in_quote {
            Some(q) => {
                if b == q {
                    in_quote = None;
                }
            }
            None => match b {
                b'"' | b'\'' => {
                    if start.is_none() {
                        start = Some(i);
                    }
                    in_quote = Some(b);
                }
                b'(' => {
                    if start.is_none() {
                        start = Some(i);
                    }
                    depth += 1;
                }
                b')' => depth = depth.saturating_sub(1),
                _ if b.is_ascii_whitespace() && depth == 0 => {
                    if let Some(token_start) = start.take() {
                        parts.push(&value_str[token_start..i]);
                    }
                }
                _ => {
                    if start.is_none() {
                        start = Some(i);
                    }
                }
            },
        }
    }

    if let Some(token_start) = start {
        parts.push(&value_str[token_start..]);
    }

    parts
}

fn reassemble_var_parts(parts: &[&str]) -> Vec<String> {
    let mut result = Vec::new();
    let mut i = 0;
    while i < parts.len() {
        let lower = parts[i].to_ascii_lowercase();
        if lower.starts_with("var(") && !lower.ends_with(')') {
            let mut combined = String::from(parts[i]);
            i += 1;
            while i < parts.len() {
                combined.push(' ');
                combined.push_str(parts[i]);
                if parts[i].ends_with(')') {
                    i += 1;
                    break;
                }
                i += 1;
            }
            result.push(combined);
        } else {
            result.push(String::from(parts[i]));
            i += 1;
        }
    }
    result
}
