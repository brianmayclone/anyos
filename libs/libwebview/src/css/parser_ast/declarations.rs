fn parse_declaration_list_ast(input: &str) -> Vec<CssDeclarationAst> {
    let mut decls = Vec::new();
    visit_declarations(input, |name, raw_value| {
        let (value, important) = strip_important(raw_value);
        if !name.is_empty() && !value.is_empty() {
            decls.push(CssDeclarationAst {
                name: String::from(name),
                value: parse_value_ast(value),
                important,
            });
        }
    });
    decls
}

/// Share the CSS scanner with CSSOM updates. A semicolon inside quoted
/// text or a data URL does not end a declaration.
fn visit_declarations(input: &str, mut visit: impl FnMut(&str, &str)) {
    let bytes = input.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        while i < bytes.len()
            && (bytes[i] == b' ' || bytes[i] == b'\t' || bytes[i] == b'\n' || bytes[i] == b'\r')
        {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() {
                if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    i += 2;
                    break;
                }
                i += 1;
            }
            continue;
        }

        let name_start = i;
        let mut colon = None;
        let mut paren_depth = 0i32;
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
                b':' if paren_depth == 0 => {
                    colon = Some(i);
                    i += 1;
                    break;
                }
                b';' | b'{' | b'}' if paren_depth == 0 => {
                    break;
                }
                _ => i += 1,
            }
        }

        let Some(colon_pos) = colon else {
            while i < bytes.len() && bytes[i] != b';' {
                i += 1;
            }
            if i < bytes.len() && bytes[i] == b';' {
                i += 1;
            }
            continue;
        };

        let name = input[name_start..colon_pos].trim();
        let value_start = i;
        paren_depth = 0;
        string_quote = 0;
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
                b';' if paren_depth == 0 => break,
                b'{' | b'}' if paren_depth == 0 => break,
                _ => i += 1,
            }
        }

        visit(name, input[value_start..i].trim());

        if i < bytes.len() && bytes[i] == b';' {
            i += 1;
        }
    }
}

/// CSSStyleDeclaration writes replace a property. Appending a declaration
/// per frame caused unbounded growth and quadratic string copying.
pub(crate) fn update_inline_style(current: &str, property: &str, value: &str) -> String {
    let mut updated = String::with_capacity(current.len() + property.len() + value.len() + 4);
    let mut append = |key: &str, text: &str| {
        if key.is_empty() || text.is_empty() {
            return;
        }
        if !updated.is_empty() {
            updated.push_str("; ");
        }
        updated.push_str(key);
        updated.push_str(": ");
        updated.push_str(text);
    };
    visit_declarations(current, |name, raw| {
        let same = if property.starts_with("--") {
            property == name
        } else {
            property.eq_ignore_ascii_case(name)
        };
        if !same {
            append(name, raw);
        }
    });
    append(property, value.trim());
    updated
}

#[cfg(test)]
mod inline_write_tests {
    use super::*;
    #[test]
    fn replacement_preserves_custom_properties_quotes_and_data_urls() {
        let initial = r#"Opacity: 0; --X: 'a;b'; --x: b; background: url(data:image/png;base64,abc); opacity: 1 !important"#;
        let s = update_inline_style(initial, "opacity", ".25");
        assert_eq!(s, r#"--X: 'a;b'; --x: b; background: url(data:image/png;base64,abc); opacity: .25"#);
        let s = update_inline_style(&s, "--x", "");
        assert_eq!(s, r#"--X: 'a;b'; background: url(data:image/png;base64,abc); opacity: .25"#);
    }
}
