//! Numbers in generated content, https://www.w3.org/TR/css-lists-3/#auto-numbering

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use crate::css::PseudoElement;
use crate::dom::{Dom, NodeId, Tag};
use crate::style::{ComputedStyle, Display, PseudoStyles};

struct Counter<'a> {
    name: &'a str,
    value: i32,
    /// How deep the element is nested that created it.
    depth: usize,
}

/// `\x01name\x02style\x02separator\x01`; the separator marks `counters()`.
pub(crate) fn marker(arguments: &str, nested: bool) -> Option<String> {
    let mut parts = Vec::new();
    let mut quote = None;
    let mut start = 0;
    for (at, c) in arguments.char_indices() {
        match c {
            '"' | '\'' if quote.is_none() => quote = Some(c),
            _ if quote == Some(c) => quote = None,
            ',' if quote.is_none() => {
                parts.push(arguments[start..at].trim());
                start = at + 1;
            }
            _ => {}
        }
    }
    parts.push(arguments[start..].trim());
    let name = parts[0];
    if name.is_empty() || nested && parts.len() < 2 {
        return None;
    }
    let style = parts.get(1 + usize::from(nested)).copied().unwrap_or("decimal").to_ascii_lowercase();
    let separator = if nested { alloc::format!("\x02{}", parts[1].trim_matches(['"', '\''])) } else { String::new() };
    Some(alloc::format!("\x01{name}\x02{style}{separator}\x01"))
}

/// Fill in the numbers of all pseudo elements that show any.
pub(crate) fn resolve(dom: &Dom, styles: &[ComputedStyle], pseudo: &mut PseudoStyles) {
    let shows = |slot: &Option<Arc<ComputedStyle>>| {
        slot.as_ref().is_some_and(|style| {
            style.generated.content_template.is_some() || style.generated.content.as_deref().is_some_and(|text| text.contains('\x01'))
        })
    };
    if !pseudo.before.iter().chain(&pseudo.after).any(shows) && !pseudo.parts.values().any(|style| shows(&Some(style.clone()))) {
        return;
    }
    let mut results = Vec::new();
    let mut state = Vec::new();
    walk(dom, styles, pseudo, 0, 0, &mut state, &mut results);
    for (id, place, template, text) in results {
        let slot = match place {
            PseudoElement::After => pseudo.after[id].as_mut(),
            PseudoElement::Marker => pseudo.parts.get_mut(&id),
            _ => pseudo.before[id].as_mut(),
        };
        if let Some(style) = slot.filter(|style| style.generated.content.as_ref() != Some(&text)) {
            let style = Arc::make_mut(style);
            style.generated.content = Some(text);
            style.generated.content_template = Some(template);
        }
    }
}

type Resolved = (NodeId, PseudoElement, String, String);

fn walk<'a>(
    dom: &Dom,
    styles: &'a [ComputedStyle],
    pseudo: &'a PseudoStyles,
    id: NodeId,
    depth: usize,
    state: &mut Vec<Counter<'a>>,
    results: &mut Vec<Resolved>,
) {
    if dom.tag(id).is_some() {
        let Some(style) = styles.get(id) else { return };
        // Elements without a box do not count.
        if matches!(style.display, Display::None) {
            return;
        }
        apply(style, depth, state);
    }
    if let Some(marker) = pseudo.parts.get(&id).filter(|_| styles.get(id).is_some_and(|style| style.display == Display::ListItem)) {
        generated(dom, Some(marker), (id, PseudoElement::Marker), depth, state, results);
    }
    generated(dom, pseudo.before.get(id).and_then(Option::as_ref), (id, PseudoElement::Before), depth, state, results);
    for &child in pseudo.children(dom, id) {
        walk(dom, styles, pseudo, child, depth + 1, state, results);
    }
    generated(dom, pseudo.after.get(id).and_then(Option::as_ref), (id, PseudoElement::After), depth, state, results);
    // Counters of the children end with their parent.
    state.retain(|counter| counter.depth <= depth);
}

fn generated<'a>(
    dom: &Dom,
    style: Option<&'a Arc<ComputedStyle>>,
    (id, place): (NodeId, PseudoElement),
    depth: usize,
    state: &mut Vec<Counter<'a>>,
    results: &mut Vec<Resolved>,
) {
    let Some(style) = style else { return };
    apply(style, depth + 1, state);
    let template = style.generated.content_template.as_ref().or(style.generated.content.as_ref());
    if let Some(template) = template.filter(|text| text.contains('\x01')) {
        results.push((id, place, template.clone(), fill(template, dom, id, state)));
    }
}

fn apply<'a>(style: &'a ComputedStyle, depth: usize, state: &mut Vec<Counter<'a>>) {
    for (name, value) in changes(style.generated.counter_reset.as_deref(), 0) {
        match state.iter_mut().rev().find(|counter| counter.name.eq_ignore_ascii_case(name)).filter(|counter| counter.depth == depth) {
            Some(counter) => counter.value = value,
            None => state.push(Counter { name, value, depth }),
        }
    }
    for (name, value) in changes(style.generated.counter_increment.as_deref(), 1) {
        match state.iter_mut().rev().find(|counter| counter.name.eq_ignore_ascii_case(name)) {
            Some(counter) => counter.value = counter.value.saturating_add(value),
            None => state.push(Counter { name, value, depth }),
        }
    }
}

fn changes(text: Option<&str>, default: i32) -> impl Iterator<Item = (&str, i32)> {
    let mut words = text.unwrap_or("").split_ascii_whitespace().peekable();
    core::iter::from_fn(move || {
        let name = words.next()?;
        let value = words.peek().and_then(|word| word.parse().ok());
        if value.is_some() {
            words.next();
        }
        Some((name, value.unwrap_or(default)))
    })
}

fn fill(template: &str, dom: &Dom, id: NodeId, state: &[Counter]) -> String {
    let mut out = String::new();
    for (at, part) in template.split('\x01').enumerate() {
        if at % 2 == 0 {
            out.push_str(part);
            continue;
        }
        let mut fields = part.split('\x02');
        let name = fields.next().unwrap_or("");
        let style = fields.next().unwrap_or("");
        let values = state.iter().filter(|counter| counter.name.eq_ignore_ascii_case(name)).map(|counter| counter.value);
        if let Some(separator) = fields.next() {
            for (at, value) in values.enumerate() {
                if at > 0 {
                    out.push_str(separator);
                }
                format(&mut out, value, style);
            }
        } else if let Some(value) = values.last() {
            format(&mut out, value, style);
        } else if name == "list-item" && dom.tag(id) == Some(Tag::Li) {
            format(&mut out, super::markers::number_of(dom, id), style);
        } else {
            format(&mut out, 0, style);
        }
    }
    out
}

pub(super) fn format(out: &mut String, value: i32, style: &str) {
    let number = value.max(0) as u32;
    match style {
        "none" => {}
        "disc" => out.push('\u{2022}'),
        "circle" => out.push('\u{25CB}'),
        "square" => out.push('\u{25A0}'),
        "lower-alpha" | "lower-latin" if value > 0 => super::format_alpha(out, number, false),
        "upper-alpha" | "upper-latin" if value > 0 => super::format_alpha(out, number, true),
        "lower-roman" if value > 0 => super::format_roman(out, number, false),
        "upper-roman" if value > 0 => super::format_roman(out, number, true),
        "decimal-leading-zero" if (0..10).contains(&value) => out.push_str(&alloc::format!("0{value}")),
        _ => out.push_str(&alloc::format!("{value}")),
    }
}

#[test]
fn counters_follow_the_nesting_of_their_elements() {
    let mut view = crate::WebView::new_headless(400, 300);
    view.set_html(
        "<style>ol{counter-reset:n}li::before{counter-increment:n;content:counters(n,'.') ' \u{2665}'}\
         i{counter-increment:page 2}i::after{content:'S' counter(page,upper-roman)}\
         p{display:none;counter-increment:page}</style>\
         <ol><li>a<ol><li>b<li>c</ol><li>d</ol><i></i><p></p><i></i>",
    );
    view.relayout();
    fn texts(bx: &super::LayoutBox, out: &mut Vec<String>) {
        out.extend(bx.text.clone().filter(|text| text.contains(['\u{2665}', 'S'])));
        bx.children.iter().for_each(|child| texts(child, out));
    }
    let mut shown = Vec::new();
    texts(view.layout_root.as_ref().unwrap(), &mut shown);
    assert_eq!(shown, ["1 \u{2665}", "1.1 \u{2665}", "1.2 \u{2665}", "2 \u{2665}", "SII", "SIV"]);
}
