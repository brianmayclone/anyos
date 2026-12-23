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

fn font_src_score(candidate: &str, url: &str) -> u8 {
    let lower = candidate.to_ascii_lowercase();
    let url_lower = url.to_ascii_lowercase();
    let has_format = lower.contains("format(");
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

    if is_woff {
        4
    } else if is_truetype {
        3
    } else if !has_format && !is_woff {
        2
    } else if is_woff2 {
        1
    } else {
        0
    }
}

fn select_font_src_url(raw: &str) -> String {
    let mut best_url = String::new();
    let mut best_score = 0u8;
    for candidate in split_font_src_candidates(raw) {
        let Some(url) = extract_font_src_url(candidate) else {
            continue;
        };
        let score = font_src_score(candidate, &url);
        if best_url.is_empty() || score > best_score {
            best_score = score;
            best_url = url;
        }
    }
    best_url
}

fn parse_font_face_block(block: &str) -> Option<FontFaceRule> {
    let mut family = String::new();
    let mut src_url = String::new();
    let mut weight = 400u32;
    let mut italic = false;
    let mut display = FontDisplay::Auto;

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
                weight = match decl.value.raw.trim() {
                    "bold" | "700" => 700,
                    "normal" | "400" => 400,
                    "100" => 100,
                    "200" => 200,
                    "300" => 300,
                    "500" => 500,
                    "600" => 600,
                    "800" => 800,
                    "900" => 900,
                    _ => 400,
                };
            }
            "font-style" => italic = decl.value.raw.trim() == "italic",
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
            weight,
            italic,
            display,
        })
    }
}
