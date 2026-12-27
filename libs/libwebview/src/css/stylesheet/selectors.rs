fn block_declarations(block: &CssBlockNode) -> Vec<Declaration> {
    let mut declarations = Vec::new();
    visit_declarations(&block.source, |name, raw| {
        let (value, important) = strip_important(raw);
        if !name.is_empty() && (!value.is_empty() || name.starts_with("--")) {
            append_declaration(&mut declarations, name, value, important);
        }
    });
    declarations
}

fn lower_qualified_rule_ast(node: &CssQualifiedRuleNode, around: &Surroundings, sheet: &mut Stylesheet) {
    let prelude = match &around.parent {
        Some(parent) => combine_nested_selector_preludes(parent, &node.prelude),
        None => node.prelude.clone(),
    };
    let prelude = without_comments(prelude);
    let list = parse_selector_list_ast(&prelude);
    // Selectors 4, 3.9: one invalid selector makes the list invalid.
    if list.iter().any(is_malformed) || !crate::js::selector::is_valid(&prelude) {
        return;
    }
    let selectors = lower_selector_list_ast(&list);
    if selectors.is_empty() {
        return;
    }
    let declarations = block_declarations(&node.block);
    if !declarations.is_empty() {
        around.add(selectors, declarations, sheet);
    }
    if !node.block.items.is_empty() {
        let inner = Surroundings { parent: Some(prelude), ..around.clone() };
        lower_ast_items(&node.block.items, &inner, sheet);
    }
}

fn without_comments(text: String) -> String {
    if !text.contains("/*") {
        return text;
    }
    let mut out = String::new();
    let mut rest = text.as_str();
    while let Some(at) = rest.find("/*") {
        out.push_str(&rest[..at]);
        rest = rest[at + 2..].find("*/").map_or("", |end| &rest[at + end + 4..]);
    }
    out.push_str(rest);
    out
}

fn is_malformed(selector: &CssSelectorAst) -> bool {
    let bad = |part: &CssSimpleSelectorAst| part.pseudo_classes.iter().any(|p| matches!(p, CssPseudoClassAst::Malformed));
    bad(&selector.first) || selector.rest.iter().any(|(_, part)| bad(part))
}

fn combine_nested_selector_preludes(parent_prelude: &str, nested_prelude: &str) -> String {
    let parents = split_selector_list_text(parent_prelude);
    let nested = split_selector_list_text(nested_prelude);
    let mut out = String::new();

    for parent in &parents {
        for child in &nested {
            let combined = if child.contains('&') {
                replace_nesting_parent(child, parent)
            } else {
                let mut s = String::from(parent.trim());
                if !s.is_empty() && !child.trim().is_empty() {
                    s.push(' ');
                }
                s.push_str(child.trim());
                s
            };
            if !combined.trim().is_empty() {
                if !out.is_empty() {
                    out.push_str(", ");
                }
                out.push_str(combined.trim());
            }
        }
    }

    out
}

fn replace_nesting_parent(selector: &str, parent: &str) -> String {
    let mut out = String::new();
    let mut quote = None;
    let mut chars = selector.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                out.push(c);
                out.extend(chars.next());
                continue;
            }
            '"' | '\'' if quote.is_none() => quote = Some(c),
            _ if quote == Some(c) => quote = None,
            '&' if quote.is_none() => {
                out.push_str(parent.trim());
                continue;
            }
            _ => {}
        }
        out.push(c);
    }
    out
}

fn split_selector_list_text(input: &str) -> Vec<String> {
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
                let item = input[start..i].trim();
                if !item.is_empty() {
                    out.push(String::from(item));
                }
                i += 1;
                start = i;
            }
            _ => i += 1,
        }
    }

    let item = input[start..].trim();
    if !item.is_empty() {
        out.push(String::from(item));
    }
    out
}

fn lower_selector_list_ast(ast: &[CssSelectorAst]) -> Vec<Selector> {
    let mut out = Vec::new();
    for sel in ast {
        if let Some(lowered) = lower_selector_ast(sel) {
            out.push(lowered);
        }
    }
    out
}

fn lower_selector_ast(ast: &CssSelectorAst) -> Option<Selector> {
    let first = lower_simple_selector_ast(&ast.first)?;
    let mut result = if ast.first.explicit_universal && is_universal(&first) {
        Selector::Universal
    } else {
        Selector::Simple(first)
    };
    for (comb, simple) in &ast.rest {
        let next = lower_simple_selector_ast(simple)?;
        result = match comb {
            Combinator::Descendant => Selector::Descendant(Box::new(result), next),
            Combinator::Child => Selector::Child(Box::new(result), next),
            Combinator::AdjacentSibling => Selector::AdjacentSibling(Box::new(result), next),
            Combinator::GeneralSibling => Selector::GeneralSibling(Box::new(result), next),
        };
    }
    Some(result)
}

fn lower_simple_selector_ast(ast: &CssSimpleSelectorAst) -> Option<SimpleSelector> {
    let mut tag = None;
    let mut custom_tag = None;
    if let Some(tag_name) = &ast.tag_name {
        let parsed = Tag::from_str(tag_name);
        if parsed == Tag::Unknown {
            custom_tag = Some(tag_name.to_ascii_lowercase());
        }
        tag = Some(parsed);
    }

    let mut attrs = Vec::new();
    for attr in &ast.attrs {
        attrs.push(AttrSelector {
            name: attr.name.clone(),
            op: match attr.op {
                CssAttrOpAst::Exists => AttrOp::Exists,
                CssAttrOpAst::Exact => AttrOp::Exact,
                CssAttrOpAst::Contains => AttrOp::Contains,
                CssAttrOpAst::Prefix => AttrOp::Prefix,
                CssAttrOpAst::Suffix => AttrOp::Suffix,
                CssAttrOpAst::Substring => AttrOp::Substring,
                CssAttrOpAst::DashMatch => AttrOp::DashMatch,
            },
            value: attr.value.clone(),
        });
    }

    let mut pseudo_classes = Vec::new();
    for pseudo in &ast.pseudo_classes {
        pseudo_classes.push(lower_pseudo_class_ast(pseudo)?);
    }

    let pseudo_element = ast.pseudo_element.map(|pseudo| match pseudo {
        CssPseudoElementAst::Before => PseudoElement::Before,
        CssPseudoElementAst::After => PseudoElement::After,
        CssPseudoElementAst::FirstLetter => PseudoElement::FirstLetter,
        CssPseudoElementAst::Backdrop => PseudoElement::Backdrop,
        CssPseudoElementAst::Placeholder => PseudoElement::Placeholder,
        CssPseudoElementAst::Marker => PseudoElement::Marker,
        CssPseudoElementAst::Unknown => PseudoElement::Unknown,
    });

    Some(SimpleSelector {
        tag,
        custom_tag,
        id: ast.id.clone(),
        classes: ast.classes.clone(),
        attrs,
        pseudo_classes,
        pseudo_element,
    })
}

fn lower_pseudo_class_ast(ast: &CssPseudoClassAst) -> Option<PseudoClass> {
    Some(match ast {
        CssPseudoClassAst::Hover => PseudoClass::Hover,
        CssPseudoClassAst::Active => PseudoClass::Active,
        CssPseudoClassAst::Focus => PseudoClass::Focus,
        CssPseudoClassAst::Link => PseudoClass::Link,
        CssPseudoClassAst::Visited => PseudoClass::Visited,
        CssPseudoClassAst::FirstChild => PseudoClass::FirstChild,
        CssPseudoClassAst::LastChild => PseudoClass::LastChild,
        CssPseudoClassAst::Nth(nth) => PseudoClass::Nth(*nth),
        CssPseudoClassAst::OnlyChild => PseudoClass::OnlyChild,
        CssPseudoClassAst::OnlyOfType => PseudoClass::OnlyOfType,
        CssPseudoClassAst::FirstOfType => PseudoClass::FirstOfType,
        CssPseudoClassAst::LastOfType => PseudoClass::LastOfType,
        CssPseudoClassAst::Not(selectors) => {
            PseudoClass::Not(lower_selector_list_ast(selectors))
        }
        CssPseudoClassAst::Is(selectors) => {
            PseudoClass::Is(lower_selector_list_ast(selectors))
        }
        CssPseudoClassAst::Where(selectors) => {
            PseudoClass::Where(lower_selector_list_ast(selectors))
        }
        CssPseudoClassAst::Has(list) => {
            let mut relative = Vec::with_capacity(list.len());
            for (axis, selector) in list {
                let mut steps = Vec::with_capacity(1 + selector.rest.len());
                for (axis, part) in core::iter::once((axis, &selector.first))
                    .chain(selector.rest.iter().map(|(axis, part)| (axis, part)))
                {
                    if part.pseudo_element.is_some() || part.pseudo_classes.iter()
                        .any(|p| matches!(p, CssPseudoClassAst::Has(_)))
                    {
                        return Some(PseudoClass::Unsupported);
                    }
                    steps.push((*axis, lower_simple_selector_ast(part)?));
                }
                relative.push(steps);
            }
            PseudoClass::Has(relative)
        }
        CssPseudoClassAst::Empty => PseudoClass::Empty,
        CssPseudoClassAst::Checked => PseudoClass::Checked,
        CssPseudoClassAst::Disabled => PseudoClass::Disabled,
        CssPseudoClassAst::Enabled => PseudoClass::Enabled,
        CssPseudoClassAst::Root => PseudoClass::Root,
        CssPseudoClassAst::Host => PseudoClass::Host,
        CssPseudoClassAst::HostMatches(list) => PseudoClass::HostMatches(lower_selector_list_ast(list)),
        CssPseudoClassAst::Slotted(list) => PseudoClass::Slotted(lower_selector_list_ast(list)),
        CssPseudoClassAst::Part(names) => PseudoClass::Part(names.clone()),
        CssPseudoClassAst::FocusVisible => PseudoClass::FocusVisible,
        CssPseudoClassAst::FocusWithin => PseudoClass::FocusWithin,
        CssPseudoClassAst::Lang(ranges) => PseudoClass::Lang(ranges.clone()),
        CssPseudoClassAst::PlaceholderShown => PseudoClass::PlaceholderShown,
        CssPseudoClassAst::Modal => PseudoClass::Modal,
        CssPseudoClassAst::PopoverOpen => PseudoClass::PopoverOpen,
        CssPseudoClassAst::Defined => PseudoClass::Defined,
        CssPseudoClassAst::Required => PseudoClass::Required,
        CssPseudoClassAst::Optional => PseudoClass::Optional,
        CssPseudoClassAst::ReadOnly => PseudoClass::ReadOnly,
        CssPseudoClassAst::ReadWrite => PseudoClass::ReadWrite,
        CssPseudoClassAst::Valid => PseudoClass::Valid,
        CssPseudoClassAst::Invalid => PseudoClass::Invalid,
        CssPseudoClassAst::InRange => PseudoClass::InRange,
        CssPseudoClassAst::OutOfRange => PseudoClass::OutOfRange,
        CssPseudoClassAst::Default => PseudoClass::Default,
        CssPseudoClassAst::Indeterminate => PseudoClass::Indeterminate,
        CssPseudoClassAst::Unsupported | CssPseudoClassAst::Malformed => PseudoClass::Unsupported,
    })
}

#[cfg(test)]
mod stylesheet_selector_tests {
    use super::*;

    #[test]
    fn nested_selectors_expand_with_parent_reference() {
        let sheet = parse_stylesheet(
            ".card, .panel { color: black; &:hover, &.active { color: red; } & > .title { font-weight: 700; } }",
        );

        assert_eq!(sheet.rules.len(), 3);
        assert_eq!(sheet.rules[0].selectors.len(), 2);
        assert_eq!(sheet.rules[1].selectors.len(), 4);
        assert_eq!(sheet.rules[2].selectors.len(), 2);
        assert!(sheet.rules[1]
            .declarations
            .iter()
            .any(|d| d.property == Property::Color));
        assert!(sheet.rules[2]
            .declarations
            .iter()
            .any(|d| d.property == Property::FontWeight));
    }

    #[test]
    fn conditional_rules_nest_in_style_rules() {
        let sheet = parse_stylesheet(
            ".t { color: red; @media (min-width: 1px) { color: lime; &:hover { color: blue } } \
             @supports (display: grid) { width: 1px } .e & { height: 2px } a:hover { top: 0 } left: 3px } \
             @media screen { @media (min-width: 5px) { .n { color: red } } .o { color: red } @keyframes k { to { top: 0 } } } \
             .\\@container\\/x { container: x / inline-size }",
        );
        let text = |rule: &Rule| (rule.selectors.len(), rule.declarations.len());
        assert_eq!(sheet.rules.iter().map(text).collect::<Vec<_>>(), [(1, 2), (1, 1), (1, 1), (1, 1), (1, 2)]);
        assert!(matches!(&sheet.rules[2].selectors[0], Selector::Descendant(_, last) if last.classes == ["t"]));
        let blocks: Vec<_> = sheet.media_rules.iter().map(|block| (block.insert_at, block.rules.len())).collect();
        assert_eq!(blocks, [(1, 2), (4, 0), (4, 1), (4, 1)]);
        assert_eq!(sheet.keyframes.len(), 1);
    }

    #[test]
    fn selector_list_split_ignores_commas_in_arguments_and_attributes() {
        let selectors = split_selector_list_text(r#".a:is(.b, .c), [data-x="a,b"], .d"#);
        assert_eq!(selectors.len(), 3);
        assert_eq!(selectors[0], ".a:is(.b, .c)");
        assert_eq!(selectors[1], r#"[data-x="a,b"]"#);
        assert_eq!(selectors[2], ".d");
    }

    #[test]
    fn media_and_supports_blocks_use_ast_lowering_for_nested_rules() {
        let sheet = parse_stylesheet(
            "@media (min-width: 20px) { .card { color: black; &:hover { color: red; } } } @supports (display: grid) { .grid { & > .item { display: block; } } }",
        );

        assert_eq!(sheet.rules.len(), 1);
        assert_eq!(sheet.media_rules.len(), 1);
        assert_eq!(sheet.media_rules[0].rules.len(), 2);
        assert_eq!(sheet.rules[0].selectors.len(), 1);
        assert!(sheet.rules[0]
            .declarations
            .iter()
            .any(|d| d.property == Property::Display));
    }
}

#[cfg(test)]
mod attribute_grammar {
    #[test]
    fn a_broken_attribute_selector_drops_the_rule() {
        let rules = |css: &str| crate::css::parse_stylesheet(css).rules.len();
        for bad in [".a[\\:has\\(.open\\)]", ".a[x y], .a", ".a[x=1]", ".a[]", ".a[x=]", "[x!=y]", ".a[x=y z]"] {
            assert_eq!(rules(&alloc::format!("{bad} {{ color: red }}")), 0, "{bad}");
        }
        for good in [".a[\\:has\\(x\\)]", "[ x ]", "[x=y i]", "[x = 'a]b' s]", "[*|x|=y]", "[x~=\\31 0]", "[x$='']", ":is([x y], .b)"] {
            assert_eq!(rules(&alloc::format!("{good} {{ color: red }}")), 1, "{good}");
        }
    }
}
