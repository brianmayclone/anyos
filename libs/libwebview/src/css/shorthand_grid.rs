fn grid_declaration(property: Property, value: &str) -> Declaration {
    let value = if value.eq_ignore_ascii_case("none") && !matches!(property, Property::GridTemplateAreas) {
        CssValue::None
    } else {
        CssValue::Keyword(String::from(value))
    };
    Declaration { property, value, important: false }
}

/// `grid-template` sets the rows, columns and areas, or resets them.
fn expand_grid_template_shorthand(value_str: &str) -> Vec<Declaration> {
    let s = value_str.trim();
    let (rows, columns) = match find_grid_template_slash(s) {
        Some(at) => (s[..at].trim(), s[at + 1..].trim()),
        None if s.contains(['\'', '"']) => (s, "none"),
        None => (s, if s.eq_ignore_ascii_case("none") { "none" } else { "" }),
    };
    let (areas, rows) = if rows.contains(['\'', '"']) {
        let (areas, rows) = parse_interleaved_areas_rows(rows);
        (areas.join(" "), rows.join(" "))
    } else {
        (String::from("none"), String::from(rows))
    };
    let mut decls = alloc::vec![
        grid_declaration(Property::GridTemplateAreas, &areas),
        grid_declaration(Property::GridTemplateRows, &rows),
    ];
    if !columns.is_empty() {
        decls.push(grid_declaration(Property::GridTemplateColumns, columns));
    }
    decls
}

/// `grid: <template>`, `rows / auto-flow columns` or `auto-flow rows / columns`
fn expand_grid_shorthand(value_str: &str) -> Vec<Declaration> {
    let s = value_str.trim();
    let mut flow = "row";
    let (mut auto_rows, mut auto_columns) = (String::from("auto"), String::from("auto"));
    let mut decls = Vec::new();
    let mut dense = "";
    let sides = find_grid_template_slash(s).map(|at| (s[..at].trim(), s[at + 1..].trim()));
    let mut automatic = |side: &str| {
        let lower = side.to_ascii_lowercase();
        lower.contains("auto-flow").then(|| {
            if lower.split_ascii_whitespace().any(|word| word == "dense") {
                dense = " dense";
            }
            let rest = side.split_ascii_whitespace()
                .filter(|word| !word.eq_ignore_ascii_case("auto-flow") && !word.eq_ignore_ascii_case("dense"))
                .collect::<Vec<_>>().join(" ");
            if rest.is_empty() { String::from("auto") } else { rest }
        })
    };
    let kinds = sides.map(|(rows, columns)| (automatic(rows), automatic(columns)));
    match (sides, kinds) {
        (Some((_, columns)), Some((Some(rows), _))) => {
            auto_rows = rows;
            decls.push(grid_declaration(Property::GridTemplateAreas, "none"));
            decls.push(grid_declaration(Property::GridTemplateRows, "none"));
            decls.push(grid_declaration(Property::GridTemplateColumns, columns));
        }
        (Some((rows, _)), Some((_, Some(columns)))) => {
            flow = "column";
            auto_columns = columns;
            decls.push(grid_declaration(Property::GridTemplateAreas, "none"));
            decls.push(grid_declaration(Property::GridTemplateRows, rows));
            decls.push(grid_declaration(Property::GridTemplateColumns, "none"));
        }
        _ => decls = expand_grid_template_shorthand(s),
    }
    decls.push(grid_declaration(Property::GridAutoFlow, &alloc::format!("{flow}{dense}")));
    decls.push(grid_declaration(Property::GridAutoRows, &auto_rows));
    decls.push(grid_declaration(Property::GridAutoColumns, &auto_columns));
    decls
}

/// `[ <line-names>? <string> <track-size>? <line-names>? ]+` as the quoted
/// rows and the matching track list.
fn parse_interleaved_areas_rows(s: &str) -> (Vec<String>, Vec<String>) {
    let mut areas = Vec::new();
    let mut tracks = Vec::new();
    let mut pending = false;
    let mut rest = s.trim();
    while let Some(first) = rest.chars().next() {
        let mut depth = 0;
        let end = rest.char_indices().skip(1).find_map(|(at, c)| match first {
            '"' | '\'' => (c == first).then_some(at + 1),
            '[' => (c == ']').then_some(at + 1),
            _ => {
                match c {
                    '(' => depth += 1,
                    ')' => depth -= 1,
                    _ => {}
                }
                (depth == 0 && (c.is_ascii_whitespace() || matches!(c, '[' | '"' | '\''))).then_some(at)
            }
        }).unwrap_or(rest.len());
        let token = &rest[..end];
        if matches!(first, '"' | '\'' | '[') {
            if pending {
                tracks.push(String::from("auto"));
            }
            pending = first != '[';
            if pending { areas.push(String::from(token)) } else { tracks.push(String::from(token)) }
        } else {
            tracks.push(String::from(token));
            pending = false;
        }
        rest = rest[end..].trim_start();
    }
    if pending {
        tracks.push(String::from("auto"));
    }
    (areas, tracks)
}

/// Find the '/' in a grid-template value that separates rows from columns.
/// Must skip '/' inside parentheses (e.g. `minmax(0,1fr)`).
fn find_grid_template_slash(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut depth: u32 = 0;
    let mut in_quote = false;
    let mut quote_char: u8 = 0;
    for i in 0..bytes.len() {
        match bytes[i] {
            b'\'' | b'"' => {
                if !in_quote {
                    in_quote = true;
                    quote_char = bytes[i];
                } else if bytes[i] == quote_char {
                    in_quote = false;
                }
            }
            b'(' if !in_quote => depth += 1,
            b')' if !in_quote => {
                if depth > 0 {
                    depth -= 1;
                }
            }
            b'/' if !in_quote && depth == 0 => return Some(i),
            _ => {}
        }
    }
    None
}

/// Parse `grid-template-areas` value.
/// Example: `'header header' 'sidebar content' 'footer footer'`
/// Each quoted string defines one row. Area names map to grid positions.
/// Emits a GridTemplateAreas keyword value that the style resolver will parse.
fn expand_grid_template_areas(value_str: &str) -> Vec<Declaration> {
    let mut decls = Vec::new();
    // Store the raw areas string as a keyword — the grid layout engine will parse it.
    decls.push(Declaration {
        property: Property::GridTemplateAreas,
        value: CssValue::Keyword(String::from(value_str.trim())),
        important: false,
    });
    decls
}

fn expand_font_shorthand(value_str: &str) -> Vec<Declaration> {
    let mut decls = Vec::new();
    // Every supported font longhand is inherited. A CSS-wide keyword resets
    // earlier explicit values, including the UA rules on form controls.
    let value = value_str.trim();
    if value.eq_ignore_ascii_case("inherit") || value.eq_ignore_ascii_case("unset") {
        for property in [
            Property::FontSize,
            Property::FontFamily,
            Property::FontWeight,
            Property::FontStretch,
            Property::FontStyle,
            Property::FontVariant,
            Property::LineHeight,
        ] {
            decls.push(Declaration { property, value: CssValue::Inherit, important: false });
        }
        return decls;
    }
    // `14px / 1.5 "A B", serif`: the size ends the leading keywords, a slash
    // may stand alone, and the rest is the family list.
    let mut longhand = |property: Property, text: &str| {
        let value = parse_property_value_ast(&property, text);
        decls.push(Declaration { property, value, important: false });
    };
    let (mut style, mut weight, mut variant, mut stretch) = ("normal", "normal", "normal", "normal");
    let mut parts = split_top_level_whitespace(value).into_iter().peekable();
    let size = loop {
        let Some(part) = parts.next() else { return Vec::new() };
        let lower = part.to_ascii_lowercase();
        match lower.as_str() {
            "italic" | "oblique" => style = part,
            "bold" | "bolder" | "lighter" => weight = part,
            "small-caps" => variant = part,
            "normal" => {}
            "condensed" | "expanded" | "semi-condensed" | "semi-expanded" | "extra-condensed"
            | "extra-expanded" | "ultra-condensed" | "ultra-expanded" => stretch = part,
            _ if lower.parse::<f32>().is_ok_and(|number| number >= 1.0) => weight = part,
            _ if lower.ends_with("deg") => {}
            _ => break part,
        }
    };
    let slash = find_grid_template_slash(size);
    let (size, mut line_height) = match slash {
        Some(at) => (&size[..at], &size[at + 1..]),
        None => (size, "normal"),
    };
    if slash.is_none() {
        if let Some(next) = parts.next_if(|part| part.starts_with('/')) {
            line_height = &next[1..];
        }
    }
    if line_height.is_empty() {
        line_height = parts.next().unwrap_or("normal");
    }
    let family = parts.collect::<Vec<_>>().join(" ");
    if !families::valid(&family) {
        return Vec::new();
    }
    longhand(Property::FontStyle, style);
    longhand(Property::FontVariant, variant);
    longhand(Property::FontWeight, weight);
    longhand(Property::FontStretch, stretch);
    longhand(Property::FontSize, size);
    longhand(Property::LineHeight, line_height);
    decls.push(Declaration { property: Property::FontFamily, value: CssValue::Keyword(family), important: false });
    decls
}

// ---------------------------------------------------------------------------
