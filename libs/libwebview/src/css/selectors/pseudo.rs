fn parse_pseudo_class(p: &mut Parser) -> Option<PseudoClass> {
    let name = p.read_ident();
    let lower = to_ascii_lower(&name);
    parse_pseudo_class_from_name(&lower, p)
}

fn parse_pseudo_class_from_name(lower: &str, p: &mut Parser) -> Option<PseudoClass> {
    match lower {
        "hover" => Some(PseudoClass::Hover),
        "active" => Some(PseudoClass::Active),
        "focus" => Some(PseudoClass::Focus),
        "link" | "any-link" | "-webkit-any-link" | "-moz-any-link" => Some(PseudoClass::Link),
        "visited" => Some(PseudoClass::Visited),
        "first-child" => Some(PseudoClass::FirstChild),
        "last-child" => Some(PseudoClass::LastChild),
        "first-of-type" => Some(PseudoClass::FirstOfType),
        "last-of-type" => Some(PseudoClass::LastOfType),
        "empty" => Some(PseudoClass::Empty),
        "checked" => Some(PseudoClass::Checked),
        "disabled" => Some(PseudoClass::Disabled),
        "enabled" => Some(PseudoClass::Enabled),
        "root" => Some(PseudoClass::Root),
        "host" if p.peek() != b'(' => Some(PseudoClass::Host),
        "host" => {
            let input = core::str::from_utf8(p.input).ok()?;
            Some(parse_pseudo_selector_list_arg(input, &mut p.pos)
                .map_or(PseudoClass::Unsupported, |list| PseudoClass::HostMatches(lower_selector_list_ast(&list))))
        }
        "only-child" => Some(PseudoClass::OnlyChild),
        "only-of-type" => Some(PseudoClass::OnlyOfType),
        "nth-child" | "nth-last-child" | "nth-of-type" | "nth-last-of-type" => {
            if p.peek() != b'(' {
                return Some(PseudoClass::Unsupported);
            }
            p.pos += 1;
            let start = p.pos;
            let mut depth = 1u32;
            while !p.eof() && depth > 0 {
                match p.advance() {
                    b'(' => depth += 1,
                    b')' => depth -= 1,
                    _ => {}
                }
            }
            let end = if depth == 0 { p.pos - 1 } else { p.pos };
            let argument = core::str::from_utf8(&p.input[start..end]).unwrap_or("");
            Some(Nth::parse(lower, argument).map_or(PseudoClass::Unsupported, PseudoClass::Nth))
        }
        "lang" if p.peek() == b'(' => {
            let input = core::str::from_utf8(p.input).ok()?;
            let start = p.pos + 1;
            skip_balanced_parens(input, &mut p.pos);
            Some(PseudoClass::Lang(language_ranges(input.get(start..p.pos.saturating_sub(1)).unwrap_or(""))))
        }
        "not" | "is" | "matches" | "-webkit-any" | "-moz-any" | "where" => {
            let input = core::str::from_utf8(p.input).ok()?;
            let Some(args) = parse_pseudo_selector_list_arg(input, &mut p.pos) else {
                return Some(PseudoClass::Unsupported);
            };
            let selectors = lower_selector_list_ast(&args);
            Some(match lower {
                "not" => PseudoClass::Not(selectors),
                "where" => PseudoClass::Where(selectors),
                _ => PseudoClass::Is(selectors),
            })
        }
        "has" => {
            let input = core::str::from_utf8(p.input).ok()?;
            let args = parse_pseudo_has_arg(input, &mut p.pos)?;
            lower_pseudo_class_ast(&CssPseudoClassAst::Has(args))
        }
        "-moz-focusring" => Some(PseudoClass::FocusVisible),
        "focus-visible" => Some(PseudoClass::FocusVisible),
        "focus-within" => Some(PseudoClass::FocusWithin),
        "placeholder-shown" => Some(PseudoClass::PlaceholderShown),
        "modal" => Some(PseudoClass::Modal),
        "popover-open" => Some(PseudoClass::PopoverOpen),
        "defined" => Some(PseudoClass::Defined),
        "required" => Some(PseudoClass::Required),
        "optional" => Some(PseudoClass::Optional),
        "read-only" => Some(PseudoClass::ReadOnly),
        "read-write" => Some(PseudoClass::ReadWrite),
        "valid" => Some(PseudoClass::Valid),
        "invalid" => Some(PseudoClass::Invalid),
        "in-range" => Some(PseudoClass::InRange),
        "out-of-range" => Some(PseudoClass::OutOfRange),
        "default" => Some(PseudoClass::Default),
        "indeterminate" => Some(PseudoClass::Indeterminate),
        _ => {
            if p.peek() == b'(' {
                let mut depth: u32 = 1;
                p.pos += 1;
                while !p.eof() && depth > 0 {
                    match p.advance() {
                        b'(' => depth += 1,
                        b')' => depth -= 1,
                        _ => {}
                    }
                }
            }
            Some(PseudoClass::Unsupported)
        }
    }
}

/// The argument of `:lang()`: names or strings with commas between them.
pub(crate) fn language_ranges(text: &str) -> Vec<String> {
    text.split(',').map(|range| String::from(range.trim().trim_matches(['"', '\'']))).collect()
}

/// Whether the content language of an element is in one of the ranges
/// (Selectors 4, section 7.2). `own` gives the `lang` attributes, from the
/// element upwards.
pub(crate) fn language_matches<'a>(ranges: &[String], mut own: impl Iterator<Item = &'a str>) -> bool {
    let Some(lang) = own.next() else { return false };
    ranges.iter().any(|range| range == "*" && !lang.is_empty()
        || !range.is_empty() && lang.get(..range.len()).is_some_and(|start| start.eq_ignore_ascii_case(range))
            && matches!(lang.as_bytes().get(range.len()), None | Some(b'-')))
}
