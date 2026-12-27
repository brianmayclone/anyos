fn parse_selector_list_ast(input: &str) -> Vec<CssSelectorAst> {
    let mut out = Vec::new();
    let bytes = input.as_bytes();
    let mut start = 0usize;
    let mut i = 0usize;
    let mut paren_depth = 0i32;
    let mut bracket_depth = 0i32;
    let mut string_quote = 0u8;

    while i < bytes.len() {
        let ch = bytes[i];
        if string_quote != 0 {
            if ch == b'\\' {
                i = (i + 2).min(bytes.len());
                continue;
            }
            i += 1;
            if ch == string_quote {
                string_quote = 0;
            }
            continue;
        }
        match ch {
            b'\\' => i = escape_end(bytes, i),
            b'"' | b'\'' => {
                string_quote = ch;
                i += 1;
            }
            b'(' => {
                paren_depth += 1;
                i += 1;
            }
            b')' => {
                if paren_depth > 0 {
                    paren_depth -= 1;
                }
                i += 1;
            }
            b'[' => {
                bracket_depth += 1;
                i += 1;
            }
            b']' => {
                if bracket_depth > 0 {
                    bracket_depth -= 1;
                }
                i += 1;
            }
            b',' if paren_depth == 0 && bracket_depth == 0 => {
                if let Some(sel) = parse_selector_ast(input[start..i].trim()) {
                    out.push(sel);
                }
                i += 1;
                start = i;
            }
            _ => i += 1,
        }
    }

    if start < bytes.len() {
        if let Some(sel) = parse_selector_ast(input[start..].trim()) {
            out.push(sel);
        }
    }

    out
}

fn parse_selector_ast(input: &str) -> Option<CssSelectorAst> {
    if input.is_empty() {
        return None;
    }
    let bytes = input.as_bytes();
    let mut parts: Vec<(Option<Combinator>, CssSimpleSelectorAst)> = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    let mut paren_depth = 0i32;
    let mut bracket_depth = 0i32;
    let mut string_quote = 0u8;
    let mut pending_space = false;
    let mut pending_combinator = None;

    while i < bytes.len() {
        let ch = bytes[i];
        if string_quote != 0 {
            if ch == b'\\' {
                i = (i + 2).min(bytes.len());
                continue;
            }
            i += 1;
            if ch == string_quote {
                string_quote = 0;
            }
            continue;
        }

        match ch {
            b'\\' => i = escape_end(bytes, i),
            b'"' | b'\'' => {
                string_quote = ch;
                i += 1;
            }
            b'(' => {
                paren_depth += 1;
                i += 1;
            }
            b')' => {
                if paren_depth > 0 {
                    paren_depth -= 1;
                }
                i += 1;
            }
            b'[' => {
                bracket_depth += 1;
                i += 1;
            }
            b']' => {
                if bracket_depth > 0 {
                    bracket_depth -= 1;
                }
                i += 1;
            }
            b'>' | b'+' | b'~' if paren_depth == 0 && bracket_depth == 0 => {
                let raw = input[start..i].trim();
                if let Some(simple) = parse_simple_selector_ast(raw) {
                    let combinator = if parts.is_empty() {
                        None
                    } else if let Some(comb) = pending_combinator.take() {
                        Some(comb)
                    } else if pending_space {
                        Some(Combinator::Descendant)
                    } else {
                        None
                    };
                    parts.push((combinator, simple));
                }
                let comb = match ch {
                    b'>' => Combinator::Child,
                    b'+' => Combinator::AdjacentSibling,
                    _ => Combinator::GeneralSibling,
                };
                i += 1;
                while i < bytes.len()
                    && (bytes[i] == b' '
                        || bytes[i] == b'\t'
                        || bytes[i] == b'\n'
                        || bytes[i] == b'\r')
                {
                    i += 1;
                }
                start = i;
                pending_space = false;
                pending_combinator = Some(comb);
            }
            b' ' | b'\t' | b'\n' | b'\r' if paren_depth == 0 && bracket_depth == 0 => {
                let raw = input[start..i].trim();
                if let Some(simple) = parse_simple_selector_ast(raw) {
                    let combinator = if parts.is_empty() {
                        None
                    } else if let Some(comb) = pending_combinator.take() {
                        Some(comb)
                    } else {
                        Some(Combinator::Descendant)
                    };
                    parts.push((combinator, simple));
                }
                i += 1;
                while i < bytes.len()
                    && (bytes[i] == b' '
                        || bytes[i] == b'\t'
                        || bytes[i] == b'\n'
                        || bytes[i] == b'\r')
                {
                    i += 1;
                }
                start = i;
                pending_space = true;
            }
            _ => i += 1,
        }
    }

    let raw = input[start..].trim();
    if let Some(simple) = parse_simple_selector_ast(raw) {
        let combinator = if parts.is_empty() {
            None
        } else if let Some(comb) = pending_combinator.take() {
            Some(comb)
        } else if pending_space {
            Some(Combinator::Descendant)
        } else {
            None
        };

        if parts.is_empty() {
            parts.push((None, simple));
        } else {
            parts.push((combinator, simple));
        }
    }

    let mut iter = parts.into_iter();
    let (_, first) = iter.next()?;
    let mut rest = Vec::new();
    for (comb, raw) in iter {
        rest.push((comb.unwrap_or(Combinator::Descendant), raw));
    }
    Some(CssSelectorAst { first, rest })
}

fn parse_simple_selector_ast(input: &str) -> Option<CssSimpleSelectorAst> {
    let input = input.trim();
    if input.is_empty() {
        return None;
    }

    let bytes = input.as_bytes();
    let mut i = 0usize;
    let mut explicit_universal = false;
    let mut tag_name = None;
    let mut id = None;
    let mut classes = Vec::new();
    let mut attrs = Vec::new();
    let mut pseudo_classes = Vec::new();
    let mut pseudo_element = None;

    if bytes[i] == b'*' {
        explicit_universal = true;
        i += 1;
    } else if is_ident_start(bytes[i]) || bytes[i] == b'\\' {
        tag_name = Some(read_ident_at(input, &mut i));
    }

    while i < bytes.len() {
        match bytes[i] {
            b'#' => {
                i += 1;
                let ident = read_ident_at(input, &mut i);
                if !ident.is_empty() {
                    id = Some(ident);
                }
            }
            b'.' => {
                i += 1;
                let ident = read_ident_at(input, &mut i);
                if !ident.is_empty() {
                    classes.push(ident);
                }
            }
            b'[' => {
                match parse_attr_selector_ast(input, &mut i) {
                    Some(attr) => attrs.push(attr),
                    None => pseudo_classes.push(CssPseudoClassAst::Malformed),
                }
            }
            b':' if i + 1 < bytes.len() && bytes[i + 1] == b':' => {
                i += 2;
                let name = read_ident_at(input, &mut i);
                let lower = name.to_ascii_lowercase();
                if lower == "slotted" && bytes.get(i) == Some(&b'(') {
                    pseudo_classes.push(parse_pseudo_selector_list_arg(input, &mut i)
                        .map_or(CssPseudoClassAst::Unsupported, CssPseudoClassAst::Slotted));
                    continue;
                }
                if lower == "part" && bytes.get(i) == Some(&b'(') {
                    let start = i + 1;
                    skip_balanced_parens(input, &mut i);
                    let names: Vec<String> = input.get(start..i.saturating_sub(1)).unwrap_or("")
                        .split_ascii_whitespace().map(String::from).collect();
                    pseudo_classes.push(if names.is_empty() {
                        CssPseudoClassAst::Unsupported
                    } else {
                        CssPseudoClassAst::Part(names)
                    });
                    continue;
                }
                pseudo_element = Some(match lower.as_str() {
                    "before" => CssPseudoElementAst::Before,
                    "after" => CssPseudoElementAst::After,
                    "first-letter" => CssPseudoElementAst::FirstLetter,
                    "backdrop" => CssPseudoElementAst::Backdrop,
                    "placeholder" | "-webkit-input-placeholder" => CssPseudoElementAst::Placeholder,
                    "marker" => CssPseudoElementAst::Marker,
                    _ => {
                        if i < bytes.len() && bytes[i] == b'(' {
                            skip_balanced_parens(input, &mut i);
                        }
                        CssPseudoElementAst::Unknown
                    }
                });
            }
            b':' => {
                i += 1;
                let name = read_ident_at(input, &mut i);
                let lower = name.to_ascii_lowercase();
                if lower == "before" {
                    pseudo_element = Some(CssPseudoElementAst::Before);
                } else if lower == "after" {
                    pseudo_element = Some(CssPseudoElementAst::After);
                } else if lower == "first-letter" {
                    pseudo_element = Some(CssPseudoElementAst::FirstLetter);
                } else if let Some(pseudo) = parse_pseudo_class_ast_from_name(&lower, input, &mut i)
                {
                    pseudo_classes.push(pseudo);
                }
            }
            _ => break,
        }
    }

    let selector = CssSimpleSelectorAst {
        explicit_universal,
        tag_name,
        id,
        classes,
        attrs,
        pseudo_classes,
        pseudo_element,
    };

    if simple_selector_has_components(&selector) {
        Some(selector)
    } else {
        None
    }
}

/// An attribute selector, with `i` behind it afterwards. None if it breaks
/// the grammar (https://www.w3.org/TR/selectors-4/#attribute-selectors).
fn parse_attr_selector_ast(input: &str, i: &mut usize) -> Option<CssAttrSelectorAst> {
    let bytes = input.as_bytes();
    let selector = attr_selector_inside(input, i);
    if selector.is_none() {
        while *i < bytes.len() && bytes[*i] != b']' {
            *i = if bytes[*i] == b'\\' { escape_end(bytes, *i) } else { *i + 1 };
        }
        *i = (*i + 1).min(bytes.len());
    }
    selector
}

fn attr_selector_inside(input: &str, i: &mut usize) -> Option<CssAttrSelectorAst> {
    let bytes = input.as_bytes();
    let at = |i: usize| bytes.get(i).copied();
    // The end of the text closes the bracket too.
    let closes = |i: &mut usize| match at(*i) {
        Some(b']') => {
            *i += 1;
            true
        }
        byte => byte.is_none(),
    };
    *i += 1;
    skip_inline_selector_whitespace(input, i);
    if starts_with_at(bytes, *i, b"*|") {
        *i += 2;
    } else if at(*i) == Some(b'|') {
        *i += 1;
    }
    let name = read_ident_at(input, i);
    if name.is_empty() {
        return None;
    }
    skip_inline_selector_whitespace(input, i);
    if closes(i) {
        return Some(CssAttrSelectorAst { name, op: CssAttrOpAst::Exists, value: None });
    }
    let op = match at(*i)? {
        b'=' => CssAttrOpAst::Exact,
        b'~' => CssAttrOpAst::Contains,
        b'^' => CssAttrOpAst::Prefix,
        b'$' => CssAttrOpAst::Suffix,
        b'*' => CssAttrOpAst::Substring,
        b'|' => CssAttrOpAst::DashMatch,
        _ => return None,
    };
    if at(*i) != Some(b'=') {
        *i += 1;
    }
    if at(*i) != Some(b'=') {
        return None;
    }
    *i += 1;
    skip_inline_selector_whitespace(input, i);
    let value = match at(*i)? {
        b'"' | b'\'' => read_quoted_string_at(input, i),
        byte if byte.is_ascii_digit() => return None,
        _ => Some(read_ident_at(input, i)).filter(|value| !value.is_empty())?,
    };
    skip_inline_selector_whitespace(input, i);
    if matches!(at(*i), Some(b'i' | b'I' | b's' | b'S')) {
        *i += 1;
        skip_inline_selector_whitespace(input, i);
    }
    closes(i).then_some(CssAttrSelectorAst { name, op, value: Some(value) })
}

fn parse_pseudo_class_ast_from_name(
    lower: &str,
    input: &str,
    i: &mut usize,
) -> Option<CssPseudoClassAst> {
    match lower {
        "hover" => Some(CssPseudoClassAst::Hover),
        "active" => Some(CssPseudoClassAst::Active),
        "focus" => Some(CssPseudoClassAst::Focus),
        "link" | "any-link" | "-webkit-any-link" | "-moz-any-link" => Some(CssPseudoClassAst::Link),
        "visited" => Some(CssPseudoClassAst::Visited),
        "first-child" => Some(CssPseudoClassAst::FirstChild),
        "last-child" => Some(CssPseudoClassAst::LastChild),
        "first-of-type" => Some(CssPseudoClassAst::FirstOfType),
        "last-of-type" => Some(CssPseudoClassAst::LastOfType),
        "empty" => Some(CssPseudoClassAst::Empty),
        "checked" => Some(CssPseudoClassAst::Checked),
        "disabled" => Some(CssPseudoClassAst::Disabled),
        "enabled" => Some(CssPseudoClassAst::Enabled),
        "root" => Some(CssPseudoClassAst::Root),
        "host" if input.as_bytes().get(*i) != Some(&b'(') => Some(CssPseudoClassAst::Host),
        "host" => Some(
            parse_pseudo_selector_list_arg(input, i)
                .map(CssPseudoClassAst::HostMatches)
                .unwrap_or(CssPseudoClassAst::Unsupported),
        ),
        "focus-visible" => Some(CssPseudoClassAst::FocusVisible),
        "focus-within" => Some(CssPseudoClassAst::FocusWithin),
        "placeholder-shown" => Some(CssPseudoClassAst::PlaceholderShown),
        "modal" => Some(CssPseudoClassAst::Modal),
        "popover-open" => Some(CssPseudoClassAst::PopoverOpen),
        "defined" => Some(CssPseudoClassAst::Defined),
        "required" => Some(CssPseudoClassAst::Required),
        "optional" => Some(CssPseudoClassAst::Optional),
        "read-only" => Some(CssPseudoClassAst::ReadOnly),
        "read-write" => Some(CssPseudoClassAst::ReadWrite),
        "valid" => Some(CssPseudoClassAst::Valid),
        "invalid" => Some(CssPseudoClassAst::Invalid),
        "in-range" => Some(CssPseudoClassAst::InRange),
        "out-of-range" => Some(CssPseudoClassAst::OutOfRange),
        "default" => Some(CssPseudoClassAst::Default),
        "indeterminate" => Some(CssPseudoClassAst::Indeterminate),
        "only-child" => Some(CssPseudoClassAst::OnlyChild),
        "only-of-type" => Some(CssPseudoClassAst::OnlyOfType),
        "nth-child" | "nth-last-child" | "nth-of-type" | "nth-last-of-type" => {
            let start = *i + 1;
            if input.as_bytes().get(*i) != Some(&b'(') {
                return Some(CssPseudoClassAst::Unsupported);
            }
            skip_balanced_parens(input, i);
            let argument = input.get(start..i.saturating_sub(1)).unwrap_or("");
            Some(Nth::parse(lower, argument)
                .map_or(CssPseudoClassAst::Unsupported, CssPseudoClassAst::Nth))
        }
        "lang" if input.as_bytes().get(*i) == Some(&b'(') => {
            let start = *i + 1;
            skip_balanced_parens(input, i);
            Some(CssPseudoClassAst::Lang(language_ranges(input.get(start..i.saturating_sub(1)).unwrap_or(""))))
        }
        "not" => Some(
            parse_pseudo_selector_list_arg(input, i)
                .map(CssPseudoClassAst::Not)
                .unwrap_or(CssPseudoClassAst::Unsupported),
        ),
        "is" | "matches" | "-webkit-any" | "-moz-any" => Some(
            parse_pseudo_selector_list_arg(input, i)
                .map(CssPseudoClassAst::Is)
                .unwrap_or(CssPseudoClassAst::Unsupported),
        ),
        "where" => Some(
            parse_pseudo_selector_list_arg(input, i)
                .map(CssPseudoClassAst::Where)
                .unwrap_or(CssPseudoClassAst::Unsupported),
        ),
        "has" => Some(
            parse_pseudo_has_arg(input, i)
                .map(CssPseudoClassAst::Has)
                .unwrap_or(CssPseudoClassAst::Unsupported),
        ),
        "-moz-focusring" => Some(CssPseudoClassAst::FocusVisible),
        _ => {
            if *i < input.len() && input.as_bytes()[*i] == b'(' {
                skip_balanced_parens(input, i);
            }
            Some(CssPseudoClassAst::Unsupported)
        }
    }
}

fn parse_pseudo_selector_list_arg(input: &str, i: &mut usize) -> Option<Vec<CssSelectorAst>> {
    if input.as_bytes().get(*i) != Some(&b'(') {
        return None;
    }
    let start = *i + 1;
    skip_balanced_parens(input, i);
    let args = input.get(start..*i)?.strip_suffix(')')?;
    // Pseudo-elements are not valid arguments to logical pseudo-classes.
    let mut list = parse_selector_list_ast(args);
    list.retain(|sel| sel.first.pseudo_element.is_none()
        && sel.rest.iter().all(|(_, part)| part.pseudo_element.is_none()));
    (!list.is_empty()).then_some(list)
}

fn parse_pseudo_has_arg(input: &str, i: &mut usize) -> Option<Vec<(Combinator, CssSelectorAst)>> {
    if input.as_bytes().get(*i) != Some(&b'(') {
        return None;
    }
    let start = *i + 1;
    skip_balanced_parens(input, i);
    let args = input.get(start..*i)?.strip_suffix(')')?;
    let mut list = Vec::new();
    for arg in split_selector_list_text(args) {
        let (axis, rest) = match arg.as_bytes().first() {
            Some(b'>') => (Combinator::Child, &arg[1..]),
            Some(b'+') => (Combinator::AdjacentSibling, &arg[1..]),
            Some(b'~') => (Combinator::GeneralSibling, &arg[1..]),
            _ => (Combinator::Descendant, arg.as_str()),
        };
        list.push((axis, parse_selector_ast(rest.trim())?));
    }
    (!list.is_empty()).then_some(list)
}

fn skip_inline_selector_whitespace(input: &str, i: &mut usize) {
    let bytes = input.as_bytes();
    while *i < bytes.len() {
        match bytes[*i] {
            b' ' | b'\t' | b'\n' | b'\r' => *i += 1,
            b'/' if starts_with_at(bytes, *i, b"/*") => {
                *i += 2;
                while *i + 1 < bytes.len() {
                    if bytes[*i] == b'*' && bytes[*i + 1] == b'/' {
                        *i += 2;
                        break;
                    }
                    *i += 1;
                }
            }
            _ => break,
        }
    }
}

fn simple_selector_has_components(selector: &CssSimpleSelectorAst) -> bool {
    selector.explicit_universal
        || selector.tag_name.is_some()
        || selector.id.is_some()
        || !selector.classes.is_empty()
        || !selector.attrs.is_empty()
        || !selector.pseudo_classes.is_empty()
        || selector.pseudo_element.is_some()
}
