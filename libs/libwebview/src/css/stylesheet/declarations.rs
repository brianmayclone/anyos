/// Lower directly into the rule. Unknown properties need no value AST,
/// and custom properties and shorthands consume their original source.
fn append_declaration(decls: &mut Vec<Declaration>, name: &str, raw: &str, important: bool) {
    if name.starts_with("--") {
        decls.push(Declaration {
            property: Property::CustomProperty(String::from(name)),
            value: CssValue::Keyword(String::from(raw)),
            important,
        });
        return;
    }
    if name.eq_ignore_ascii_case("container") {
        let (names, kind) = raw.split_once('/').unwrap_or((raw, "normal"));
        append_declaration(decls, "container-name", names.trim(), important);
        append_declaration(decls, "container-type", kind.trim(), important);
        return;
    }
    let lower = to_ascii_lower(raw.trim());
    let wide = matches!(lower.as_str(), "initial" | "inherit" | "unset" | "revert" | "revert-layer");
    let mut push = |property: Property, value: &str| {
        decls.push(Declaration { property, value: CssValue::Keyword(String::from(value)), important });
    };
    if name.eq_ignore_ascii_case("all") {
        if wide {
            for property in [Property::FontSize, Property::WritingMode, Property::All] {
                push(property, &lower);
            }
        }
        return;
    }
    let is_font = name.eq_ignore_ascii_case("font");
    if is_font && wide {
        for property in [
            Property::FontSize, Property::FontFamily, Property::FontWeight, Property::FontStyle, Property::FontVariant,
            Property::LineHeight,
        ] {
            push(property, &lower);
        }
        return;
    }
    if is_font && is_deferred(&lower) {
        push(Property::Font, raw);
        push(Property::FontDetails, raw);
        return;
    }
    let mut expanded = if is_font {
        expand_font_shorthand(raw)
    } else {
        let Some(property) = parse_property(name) else {
            return;
        };
        if !is_expandable_shorthand(&property) {
            decls.push(Declaration {
                value: parse_property_value_ast(&property, raw),
                property,
                important,
            });
            return;
        }
        if wide || is_deferred(&lower) {
            push(property, if wide { &lower } else { raw });
            return;
        }
        expand_shorthand(property, raw)
    };
    if important {
        for d in &mut expanded {
            d.important = true;
        }
    }
    decls.extend(expanded);
}

/// Values with variables or a colour for each scheme are only known on the
/// element. `lower` is in lower case.
pub(crate) fn is_deferred(lower: &str) -> bool {
    lower.contains("var(") || lower.contains("light-dark(")
}

fn parse_property_value_ast(property: &Property, value_str: &str) -> CssValue {
    if value_str.contains('(') && is_deferred(&to_ascii_lower(value_str)) {
        return CssValue::Keyword(String::from(value_str.trim()));
    }
    let value_ast = parse_value_ast(value_str);
    lower_property_value_ast(property, &value_ast)
}

fn lower_property_value_ast(property: &Property, value: &CssValueAst) -> CssValue {
    if is_layer_list(property) {
        return parse_value(property, &value.raw);
    }
    if value.components.len() == 1 {
        match &value.components[0] {
            CssValueComponentAst::Ident(ident) => {
                let lower = to_ascii_lower(ident.trim());
                match lower.as_str() {
                    "auto" => return CssValue::Auto,
                    "none" => return CssValue::None,
                    "inherit" => return CssValue::Inherit,
                    "currentcolor" => return CssValue::CurrentColor,
                    "transparent" => return CssValue::Color(0x00000000),
                    _ => {
                        if is_color_property(property) {
                            if let Some(color) = named_color(&lower) {
                                return CssValue::Color(color);
                            }
                        }
                    }
                }
            }
            CssValueComponentAst::Hash(hash) => {
                if let Some(color) = try_parse_color(hash) {
                    return CssValue::Color(color);
                }
            }
            CssValueComponentAst::Number(number) | CssValueComponentAst::Dimension(number) => {
                if let Some(value) = property_dimension(property, number) {
                    return value;
                }
            }
            CssValueComponentAst::Function { name, args } => {
                let lower = to_ascii_lower(name);
                match lower.as_str() {
                    "var" => {
                        if let Some(var_name) = args.first() {
                            let fallback = args
                                .get(1)
                                .map(|fallback| Box::new(lower_property_value_ast(property, fallback)));
                            return CssValue::Var(var_name.raw.trim().into(), fallback);
                        }
                    }
                    _ if is_math_function(&lower) => return parse_value(property, &value.raw),
                    "rgb" | "rgba" | "hsl" | "hsla" | "hwb" | "lab" | "lch" | "oklab"
                    | "oklch" | "color" | "color-mix" | "light-dark" => {
                        if let Some(color) = try_parse_color(&value.raw) {
                            return CssValue::Color(color);
                        }
                    }
                    "url" => {
                        return CssValue::Keyword(value.raw.clone());
                    }
                    _ => {}
                }
            }
            CssValueComponentAst::String(text) => {
                // Generated content distinguishes "normal" and "none" as
                // literal strings from the unquoted CSS keywords. Preserve
                // delimiters and escapes until parse_content_value runs.
                if matches!(property, Property::Content) {
                    return CssValue::Keyword(value.raw.clone());
                }
                return CssValue::Keyword(text.clone());
            }
            CssValueComponentAst::Comma
            | CssValueComponentAst::Slash
            | CssValueComponentAst::Delim(_) => {}
        }
    }

    parse_value(property, &value.raw)
}

/// The longhands of a shorthand whose variables have been replaced.
pub(crate) fn expand_resolved(property: &Property, value: &str) -> Option<Vec<Declaration>> {
    match property {
        Property::Font | Property::FontDetails => {
            let mut decls = expand_font_shorthand(value);
            decls.retain(|decl| (decl.property == Property::FontSize) == (*property == Property::Font));
            Some(decls)
        }
        property if is_expandable_shorthand(property) => Some(expand_shorthand(property.clone(), value)),
        _ => None,
    }
}
