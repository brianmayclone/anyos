fn lower_at_rule_ast(node: &CssAtRuleNode, around: &Surroundings, sheet: &mut Stylesheet) {
    let Some(block) = &node.block else {
        match node.name.as_str() {
            "import" => sheet.imports.extend(parse_import_prelude(&node.prelude)),
            "layer" => register_layer_statement(&node.prelude, around.layer.as_deref(), &mut sheet.layer_order),
            _ => {}
        }
        return;
    };
    let mut inner = around.clone();
    match node.name.as_str() {
        "font-face" => {
            sheet.font_faces.extend(parse_font_face_block(&block.source));
            return;
        }
        "property" => {
            sheet.properties.extend(parse_property_block(&node.prelude, &block.source));
            return;
        }
        "keyframes" | "-webkit-keyframes" => {
            sheet.keyframes.extend(lower_keyframes_at_rule(node, block));
            return;
        }
        "media" => {
            let query = MediaQuery::parse(&node.prelude);
            inner.media = Some(match &around.media {
                Some(outer) => outer.and(query),
                None => query,
            });
            inner.open_block(sheet);
        }
        "supports" => {
            if !evaluate_supports_condition(&node.prelude) {
                return;
            }
        }
        "container" => {
            let mut query = parse_container_query(&node.prelude);
            query.outer = inner.container.take().map(Box::new);
            inner.container = Some(query);
        }
        "layer" => {
            inner.layer = Some(resolve_layer_block_name(&node.prelude, around.layer.as_deref(), &mut sheet.layer_order));
        }
        _ => return,
    }
    // Inside a style rule the block can also hold plain declarations.
    if let Some(parent) = &inner.parent {
        let selectors = lower_selector_list_ast(&parse_selector_list_ast(parent));
        let declarations = block_declarations(block);
        if !selectors.is_empty() && !declarations.is_empty() {
            inner.add(selectors, declarations, sheet);
        }
    }
    lower_ast_items(&block.items, &inner, sheet);
    if node.name == "media" {
        around.open_block(sheet);
    }
}

fn lower_keyframes_at_rule(node: &CssAtRuleNode, block: &CssBlockNode) -> Option<KeyframeSet> {
    let mut snippet = String::from(node.prelude.trim());
    snippet.push_str(" {");
    snippet.push_str(&block.source);
    snippet.push('}');
    let mut p = Parser::new(&snippet);
    parse_keyframes(&mut p)
}

fn parse_import_prelude(prelude: &str) -> Option<String> {
    let s = prelude.trim();
    let (url, tail) = if s.get(..4).is_some_and(|start| start.eq_ignore_ascii_case("url(")) {
        s[4..].split_once(')')?
    } else {
        let quote = s.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        s[1..].split_once(quote)?
    };
    let url = url.trim().trim_matches(['"', '\'']).trim();
    // Sizes can change later, but a sheet for print is never needed.
    (!url.is_empty() && !MediaQuery::parse(tail).never_on_screen()).then(|| String::from(url))
}

fn split_font_src_candidates(raw: &str) -> Vec<&str> {
    let mut candidates = Vec::new();
    let mut start = 0usize;
    let mut depth = 0u32;
    let mut quote = None::<u8>;
    let bytes = raw.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        match b {
            b'\'' | b'"' => quote = Some(b),
            b'(' => depth = depth.saturating_add(1),
            b')' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => {
                let part = raw[start..i].trim();
                if !part.is_empty() {
                    candidates.push(part);
                }
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    let part = raw[start..].trim();
    if !part.is_empty() {
        candidates.push(part);
    }
    candidates
}

fn extract_font_src_url(raw: &str) -> Option<String> {
    let lower = raw.to_ascii_lowercase();
    let start = lower.find("url(")?;
    let mut i = start + 4;
    let bytes = raw.as_bytes();
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    let quote = if i < bytes.len() && (bytes[i] == b'\'' || bytes[i] == b'"') {
        let q = bytes[i];
        i += 1;
        Some(q)
    } else {
        None
    };
    let value_start = i;
    while i < bytes.len() {
        if let Some(q) = quote {
            if bytes[i] == q {
                break;
            }
        } else if bytes[i] == b')' || bytes[i].is_ascii_whitespace() {
            break;
        }
        i += 1;
    }
    let url = raw[value_start..i].trim();
    if url.is_empty() {
        None
    } else {
        Some(String::from(url))
    }
}

/// None for a format that cannot be used, so that another file or another
/// rule for the same face gets its turn.
fn font_src_score(candidate: &str, url: &str) -> Option<u8> {
    let lower = candidate.to_ascii_lowercase();
    let url_lower = url.to_ascii_lowercase();
    let has_format = lower.contains("format(");
    let path = url_lower.split(['?', '#']).next().unwrap_or("");
    if lower.contains("embedded-opentype") || !url_lower.starts_with("data:") && (path.ends_with(".eot") || path.ends_with(".svg")) {
        return None;
    }
    let is_woff2 = lower.contains("format('woff2')")
        || lower.contains("format(\"woff2\")")
        || lower.contains("format(woff2)")
        || url_lower.ends_with(".woff2");
    let is_truetype = lower.contains("format('truetype')")
        || lower.contains("format(\"truetype\")")
        || lower.contains("format(truetype)")
        || lower.contains("format('opentype')")
        || lower.contains("format(\"opentype\")")
        || lower.contains("format(opentype)")
        || url_lower.ends_with(".ttf")
        || url_lower.ends_with(".otf");
    let is_woff = lower.contains("format('woff')")
        || lower.contains("format(\"woff\")")
        || lower.contains("format(woff)")
        || url_lower.ends_with(".woff");

    Some(if is_woff {
        4
    } else if is_truetype {
        3
    } else if !has_format && !is_woff {
        2
    } else if is_woff2 {
        1
    } else {
        0
    })
}

fn select_font_src_url(raw: &str) -> String {
    let mut best_url = String::new();
    let mut best_score = 0u8;
    for candidate in split_font_src_candidates(raw) {
        let Some(url) = extract_font_src_url(candidate) else {
            continue;
        };
        let Some(score) = font_src_score(candidate, &url) else { continue };
        if best_url.is_empty() || score > best_score {
            best_score = score;
            best_url = url;
        }
    }
    best_url
}

fn parse_property_block(prelude: &str, block: &str) -> Option<PropertyRule> {
    let (mut syntax, mut inherits, mut initial) = (None, None, None);
    for decl in parse_declaration_list_ast(block) {
        let raw = decl.value.raw.trim();
        match decl.name.to_ascii_lowercase().as_str() {
            "syntax" => syntax = Some(String::from(raw.trim_matches(['"', '\'']).trim())),
            "inherits" => inherits = match raw { "true" => Some(true), "false" => Some(false), _ => None },
            "initial-value" => initial = Some(String::from(raw)),
            _ => {}
        }
    }
    registered_property(prelude.trim(), &syntax?, inherits?, initial)
}

/// None if the descriptors do not define a property (section 2).
pub(crate) fn registered_property(name: &str, syntax: &str, inherits: bool, initial: Option<String>) -> Option<PropertyRule> {
    let typed = syntax != "*";
    let known = |part: &str| {
        let part = part.trim().trim_end_matches(['+', '#']);
        match part.strip_prefix('<') {
            Some(name) => matches!(name, "length>" | "number>" | "percentage>" | "length-percentage>" | "color>" | "image>"
                | "url>" | "integer>" | "angle>" | "time>" | "resolution>" | "transform-function>" | "transform-list>"
                | "custom-ident>" | "string>"),
            None => part.starts_with(|c: char| c.is_alphabetic() || c == '-' || c == '_'),
        }
    };
    let valid = name.len() > 2 && name.starts_with("--") && (!typed || syntax.split('|').all(known) && initial.is_some());
    valid.then(|| PropertyRule { name: name.into(), typed, inherits, initial })
}

fn parse_font_face_block(block: &str) -> Option<FontFaceRule> {
    let mut family = String::new();
    let mut src_url = String::new();
    let mut weight = 400u32;
    let mut weights = (400, 400);
    let mut widths = (100, 100);
    let mut italic = false;
    let mut display = FontDisplay::Auto;
    let mut ranges = Vec::new();

    for decl in parse_declaration_list_ast(block) {
        match decl.name.to_ascii_lowercase().as_str() {
            "font-family" => {
                family = decl
                    .value
                    .raw
                    .trim()
                    .trim_matches('"')
                    .trim_matches('\'')
                    .into();
            }
            "src" => {
                src_url = select_font_src_url(&decl.value.raw);
            }
            "font-weight" => {
                // A variable font names the first and last weight it has.
                let mut bounds = decl.value.raw.split_ascii_whitespace().filter_map(|word| match word {
                    "normal" => Some(400),
                    "bold" => Some(700),
                    _ => word.parse::<f32>().ok().map(|weight| weight as u32),
                });
                let low = bounds.next().unwrap_or(400);
                let high = bounds.next().unwrap_or(low).max(low);
                // Without the lighter weights the file is the bold cut.
                weight = if low >= 500 { 700 } else { 400 }.clamp(low, high);
                weights = (low, high);
            }
            "font-stretch" | "font-width" => {
                let mut bounds = decl.value.raw.split_ascii_whitespace().filter_map(|word| {
                    let share = word.strip_suffix('%').and_then(|number| number.parse::<f32>().ok()).map(|share| share as u32);
                    share.or_else(|| families::width(word).map(u32::from))
                });
                let low = bounds.next().unwrap_or(100);
                widths = (low, bounds.next().unwrap_or(low).max(low));
            }
            "font-style" => italic = decl.value.raw.trim_start().starts_with(['i', 'o']),
            "unicode-range" => ranges = unicode_ranges(&decl.value.raw),
            "font-display" => {
                display = match decl.value.raw.trim() {
                    "block" => FontDisplay::Block,
                    "swap" => FontDisplay::Swap,
                    "fallback" => FontDisplay::Fallback,
                    "optional" => FontDisplay::Optional,
                    _ => FontDisplay::Auto,
                };
            }
            _ => {}
        }
    }

    if family.is_empty() || src_url.is_empty() {
        None
    } else {
        Some(FontFaceRule {
            family,
            src_url,
            weight: crate::fonts::cut_of(weight, 100.clamp(widths.0, widths.1)),
            weights,
            widths,
            italic,
            display,
            ranges,
        })
    }
}

fn unicode_ranges(list: &str) -> Vec<(u32, u32)> {
    list.split(',').filter_map(|range| {
        let range = range.trim().to_ascii_lowercase();
        let range = range.strip_prefix("u+")?;
        let (low, high) = range.split_once('-').unwrap_or((range, range));
        let number = |text: &str, wild| u32::from_str_radix(&text.trim().replace('?', wild), 16).ok();
        number(low, "0").zip(number(high, "f")).filter(|(low, high)| low <= high)
    }).collect()
}

/// Fonts come in files for one script each. The one with Latin letters, or
/// else the last, stands for the face. The others get a name of their own,
/// see `fonts::part_of`, and only help out with characters.
fn name_partial_faces(faces: &mut [FontFaceRule]) {
    let key = |face: &FontFaceRule| (face.family.to_ascii_lowercase(), face.weight, face.italic);
    let latin = |face: &FontFaceRule| face.ranges.is_empty() || face.ranges.iter().any(|(low, high)| (*low..=*high).contains(&('a' as u32)));
    let mut main = alloc::collections::BTreeMap::new();
    for (at, face) in faces.iter().enumerate() {
        let best = main.entry(key(face)).or_insert(at);
        if latin(face) || !latin(&faces[*best]) {
            *best = at;
        }
    }
    let parts: Vec<usize> = (0..faces.len()).filter(|&at| !faces[at].ranges.is_empty() && main[&key(&faces[at])] != at).collect();
    for at in parts {
        let (low, high) = faces[at].ranges[0];
        // Two whole faces: the later one counts.
        if latin(&faces[at]) {
            continue;
        }
        faces[at].family.push_str(&alloc::format!("\0{low:x}-{high:x}"));
    }
}

#[test]
fn unusable_font_formats_leave_the_face_to_others() {
    let sheet = parse_stylesheet("@font-face{font-family:Icons;src:url(a.eot)}\
        @font-face{font-family:Icons;src:url('b.eot?#iefix') format('embedded-opentype'),url(b.woff) format('woff')}\
        @font-face{font-family:Other;src:url(c.svg#c) format('svg'),url(c.ttf)}");
    let files: Vec<_> = sheet.font_faces.iter().map(|face| face.src_url.as_str()).collect();
    assert_eq!(files, ["b.woff", "c.ttf"]);
}

#[test]
fn latin_font_files_win_over_other_scripts() {
    let face = |range: &str, file: &str, weight: &str| {
        alloc::format!("@font-face{{font-family:X;font-weight:{weight};src:url({file});unicode-range:{range}}}")
    };
    let sheet = parse_stylesheet(&[
        face("U+0460-052F,U+1C80", "cyrillic", "100 900"),
        face("U+00??,U+131", "latin", "100 900"),
        face("U+E000-F8FF", "icons", "700"),
    ].concat());
    let files: Vec<_> = sheet.font_faces.iter().map(|face| (face.src_url.as_str(), face.weight)).collect();
    assert_eq!(files, [("cyrillic", 400), ("latin", 400), ("icons", 700)]);
    let names: Vec<_> = sheet.font_faces.iter().map(|face| face.family.as_str()).collect();
    assert_eq!(names, ["X\x00460-52f", "X", "X"]);
}

#[test]
fn a_range_of_bold_weights_is_a_bold_face() {
    for (range, weight) in [("530 700", 700), ("500", 500), ("300 400", 400), ("100 900", 400), ("600 650", 650)] {
        let sheet = parse_stylesheet(&alloc::format!("@font-face{{font-family:X;font-weight:{range};src:url(a.woff)}}"));
        assert_eq!(sheet.font_faces[0].weight, weight, "{range}");
    }
}
