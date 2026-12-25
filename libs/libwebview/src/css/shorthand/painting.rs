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
    [(Property::BorderStyle, style), (Property::BorderColor, color), (Property::BorderWidth, width),
        (Property::BorderImageSource, CssValue::None)]
        .map(|(property, value)| Declaration { property, value, important: false }).into()
}

/// `background` and `mask`: https://www.w3.org/TR/css-backgrounds-3/#background
/// Every longhand the value leaves out returns to its initial value. A value
/// with an unknown part is ignored as a whole.
fn expand_layer_shorthand(value: &str, mask: bool) -> Vec<Declaration> {
    let layers = split_layers(value);
    let mut color = CssValue::Color(0);
    let mut lists: [Vec<String>; 7] = Default::default();
    for (index, layer) in layers.iter().enumerate() {
        let mut tokens = Vec::new();
        for part in split_top_level_whitespace(layer) {
            split_slashes(part, &mut tokens);
        }
        let (mut image, mut repeat, mut position, mut size, mut boxes) =
            (None, Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut after_slash = false;
        let mut way = None;
        for token in tokens {
            let lower = to_ascii_lower(token);
            let name = lower.split('(').next().unwrap_or("");
            let math = lower.contains('(') && is_math_function(name);
            let length = math || matches!(try_parse_dimension(&lower), Some(CssValue::Length(..) | CssValue::ViewportMath(_) | CssValue::Percentage(_) | CssValue::Number(0)));
            if token == "/" {
                after_slash = true;
            } else if after_slash && size.len() < 2 && (length || matches!(lower.as_str(), "auto" | "cover" | "contain")) {
                size.push(lower);
            } else if lower == "none" || lower.contains('(') && (matches!(name, "url" | "image" | "cross-fade" | "element" | "paint")
                || name.ends_with("image-set") || name.ends_with("gradient"))
            {
                image = Some(String::from(token));
            } else if matches!(lower.as_str(), "repeat" | "no-repeat" | "repeat-x" | "repeat-y" | "space" | "round") {
                repeat.push(lower);
            } else if length || matches!(lower.as_str(), "left" | "right" | "top" | "bottom" | "center") {
                position.push(lower);
            } else if matches!(lower.as_str(), "border-box" | "padding-box" | "content-box" | "text" | "no-clip"
                | "fill-box" | "stroke-box" | "view-box")
            {
                boxes.push(lower);
            } else if mask && matches!(lower.as_str(), "add" | "subtract" | "intersect" | "exclude"
                | "source-over" | "source-in" | "source-out" | "xor")
            {
                way = Some(lower);
            } else if matches!(lower.as_str(), "scroll" | "fixed" | "local")
                || mask && matches!(lower.as_str(), "alpha" | "luminance" | "match-source")
            {
            } else if !mask && index + 1 == layers.len() {
                color = match lower.as_str() {
                    "currentcolor" => CssValue::CurrentColor,
                    "transparent" => CssValue::Color(0),
                    _ => match try_parse_color(token).or_else(|| named_color(&lower)) {
                        Some(color) => CssValue::Color(color),
                        None => return Vec::new(),
                    },
                };
            } else {
                return Vec::new();
            }
        }
        let joined = |parts: Vec<String>, initial: &str| {
            if parts.is_empty() { String::from(initial) } else { parts.join(" ") }
        };
        lists[0].push(image.unwrap_or_else(|| String::from("none")));
        lists[1].push(joined(position, "0% 0%"));
        lists[2].push(joined(size, "auto"));
        lists[3].push(joined(repeat, "repeat"));
        // The first box is the origin, the last one clips.
        lists[4].push(boxes.first().filter(|name| *name != "text").cloned()
            .unwrap_or_else(|| String::from(if mask { "border-box" } else { "padding-box" })));
        lists[5].push(boxes.pop().unwrap_or_else(|| String::from("border-box")));
        lists[6].push(way.unwrap_or_else(|| String::from("add")));
    }
    let properties: &[Property] = if mask {
        &[Property::MaskImage, Property::MaskPosition, Property::MaskSize, Property::MaskRepeat,
            Property::MaskOrigin, Property::MaskClip, Property::MaskComposite]
    } else {
        &[Property::BackgroundImage, Property::BackgroundPosition, Property::BackgroundSize,
            Property::BackgroundRepeat, Property::BackgroundOrigin, Property::BackgroundClip]
    };
    let mut decls: Vec<Declaration> = properties.iter().cloned().zip(lists)
        .map(|(property, list)| Declaration { property, value: CssValue::Keyword(list.join(",")), important: false })
        .collect();
    if !mask {
        decls.push(Declaration { property: Property::BackgroundColor, value: color, important: false });
    }
    decls
}

/// `source || slice [/ width [/ outset]] || repeat`. A value with an unknown
/// part is ignored as a whole.
fn expand_border_image_shorthand(value: &str) -> Vec<Declaration> {
    let mut tokens = Vec::new();
    for part in split_top_level_whitespace(value) {
        split_slashes(part, &mut tokens);
    }
    let mut source = None;
    let mut sizes: [Vec<String>; 3] = Default::default();
    let mut repeat = Vec::new();
    let mut place = 0;
    for token in tokens {
        let lower = to_ascii_lower(token);
        let name = lower.split('(').next().unwrap_or("");
        if token == "/" {
            place += 1;
            if place > 2 {
                return Vec::new();
            }
        } else if matches!(lower.as_str(), "stretch" | "repeat" | "round" | "space") {
            repeat.push(lower);
        } else if lower == "none" || lower.contains('(') && !is_math_function(name) {
            if source.replace(String::from(token)).is_some() {
                return Vec::new();
            }
        } else if lower == "fill" || lower == "auto" || lower.starts_with(|c: char| c.is_ascii_digit() || c == '.' || c == '+') || is_math_function(name) {
            sizes[place].push(lower);
        } else {
            return Vec::new();
        }
    }
    let [slice, width, outset] = sizes;
    [(Property::BorderImageSource, source.into_iter().collect(), "none"), (Property::BorderImageSlice, slice, "100%"),
        (Property::BorderImageWidth, width, "1"), (Property::BorderImageOutset, outset, "0"),
        (Property::BorderImageRepeat, repeat, "stretch")]
        .map(|(property, words, usual): (_, Vec<String>, _)| {
            let text = if words.is_empty() { String::from(usual) } else { words.join(" ") };
            Declaration { property, value: CssValue::Keyword(text), important: false }
        }).into()
}

/// Split at the commas between layers.
fn split_layers(value: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut start, mut depth, mut quote) = (0, 0i32, None);
    for (at, byte) in value.bytes().enumerate() {
        match (quote, byte) {
            (Some(open), _) => if byte == open { quote = None },
            (None, b'"' | b'\'') => quote = Some(byte),
            (None, b'(') => depth += 1,
            (None, b')') => depth -= 1,
            (None, b',') if depth == 0 => {
                parts.push(value[start..at].trim());
                start = at + 1;
            }
            _ => {}
        }
    }
    parts.push(value[start..].trim());
    parts
}

/// `center/cover` needs no spaces around the slash.
fn split_slashes<'a>(part: &'a str, tokens: &mut Vec<&'a str>) {
    let (mut start, mut depth) = (0, 0i32);
    for (at, byte) in part.bytes().enumerate() {
        match byte {
            b'(' => depth += 1,
            b')' => depth -= 1,
            b'/' if depth == 0 => {
                if start < at {
                    tokens.push(&part[start..at]);
                }
                tokens.push("/");
                start = at + 1;
            }
            _ => {}
        }
    }
    if start < part.len() {
        tokens.push(&part[start..]);
    }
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

/// Line, style, colour and thickness in any order; what is missing is reset.
/// https://www.w3.org/TR/css-text-decor-4/#text-decoration-property
fn expand_text_decoration_shorthand(value_str: &str) -> Vec<Declaration> {
    let mut lines: Vec<String> = Vec::new();
    let mut style = CssValue::Keyword(String::from("solid"));
    let (mut color, mut thickness) = (CssValue::CurrentColor, CssValue::Auto);
    for part in split_top_level_whitespace(value_str) {
        let lower = to_ascii_lower(part);
        match lower.as_str() {
            "none" | "underline" | "overline" | "line-through" | "blink" => lines.push(lower),
            "solid" | "double" | "dotted" | "dashed" | "wavy" => style = CssValue::Keyword(lower),
            "auto" | "from-font" => thickness = CssValue::Auto,
            _ => match parse_property_value_ast(&Property::BorderColor, part) {
                found @ (CssValue::Color(_) | CssValue::CurrentColor) => color = found,
                found @ (CssValue::Length(..) | CssValue::Percentage(_) | CssValue::Calc(..) | CssValue::Number(0)
                    | CssValue::ViewportMath(_)) => thickness = found,
                // Not a valid value: an earlier declaration stays.
                _ => return Vec::new(),
            },
        }
    }
    let line = if lines.is_empty() { String::from("none") } else { lines.join(" ") };
    [
        (Property::TextDecorationLine, CssValue::Keyword(line)),
        (Property::TextDecorationStyle, style),
        (Property::TextDecorationColor, color),
        (Property::TextDecorationThickness, thickness),
    ].map(|(property, value)| Declaration { property, value, important: false }).into()
}
