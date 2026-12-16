//! CSS selector matching for querySelector / querySelectorAll.
//!
//! Supports compound selectors with combinators:
//!   - Descendant (space): `div p`
//!   - Child (`>`): `div > p`
//!   - Adjacent sibling (`+`): `h1 + p`
//!   - General sibling (`~`): `h1 ~ p`
//!
//! Simple selectors: `#id`, `.class`, `tag`, `tag.class`, `tag#id`,
//! `[attr]`, `[attr=val]`, `*`, and comma-separated groups.

use crate::dom::{Dom, NodeType, Tag};
use alloc::vec::Vec;

/// Combinator between two compound selectors.
#[derive(Clone, Copy, PartialEq)]
enum Combinator {
    /// Descendant (whitespace): ancestor … descendant.
    Descendant,
    /// Child (`>`): parent > child.
    Child,
    /// Adjacent sibling (`+`): prev + next.
    Adjacent,
    /// General sibling (`~`): prev ~ later.
    General,
}

/// A single segment in a parsed selector chain.
/// The chain is stored left-to-right: `div > p .cls` → [(None,"div"), (Child,"p"), (Desc,".cls")]
struct SelectorPart<'a> {
    /// Combinator connecting this part to the *previous* part (None for the leftmost).
    combinator: Option<Combinator>,
    /// Tokenize once per query, not for each candidate and its ancestors.
    compound: Vec<CompoundPart<'a>>,
}

/// Document queries follow tree order, including after moves and replacements.
/// The append-only arena also holds detached nodes, which must be skipped.
pub(super) fn document_order(dom: &Dom) -> impl Iterator<Item = usize> + '_ {
    tree_order(dom, 0, false)
}

pub(super) fn tree_order(dom: &Dom, root: usize, include_shadow: bool) -> impl Iterator<Item = usize> + '_ {
    let mut stack = Vec::new();
    if root < dom.nodes.len() {
        stack.push(root);
    }
    core::iter::from_fn(move || {
        let id = stack.pop()?;
        if dom.tag(id) != Some(Tag::Template) || id == root {
            stack.extend(dom.get(id).children.iter().rev().copied()
                .filter(|&n|include_shadow || dom.attr(n, super::element::components::SHADOW).is_none()));
        }
        Some(id)
    })
}

/// Keep the compiled groups local to this query. No DOM state or matches
/// survive insertion, removal, attribute changes or navigation.
struct Selector<'a>(Vec<Vec<SelectorPart<'a>>>);

impl<'a> Selector<'a> {
    fn new(selector: &'a str) -> Self {
        Self(
            selector
                .split(',')
                .map(|s| parse_selector(s.trim()))
                .filter(|parts| !parts.is_empty())
                .collect(),
        )
    }

    fn matches(&self, dom: &Dom, node: usize) -> bool {
        self.0.iter().any(|parts| matches_parsed(dom, node, parts))
    }
}

/// A scoped query starts at the receiver's children. Document queries
/// include the root itself. Literal IDs never go through the CSS parser.
pub(super) fn query_nodes(
    dom: &Dom,
    root: Option<usize>,
    sel: &str,
    all: bool,
    by_id: bool,
) -> Vec<usize> {
    let selector = (!by_id).then(|| Selector::new(sel));
    if selector.as_ref().is_some_and(|query| query.0.is_empty()) {
        return Vec::new();
    }
    let limit = if all { usize::MAX } else { 1 };
    tree_order(dom, root.unwrap_or(0), false)
        .skip(usize::from(root.is_some()))
        .filter(|&id| match &selector {
            Some(query) => query.matches(dom, id),
            None => dom.attr(id, "id") == Some(sel),
        })
        .take(limit)
        .collect()
}

pub fn find_first(dom: &Dom, selector: &str) -> Option<usize> {
    let query = Selector::new(selector);
    if query.0.is_empty() {
        return None;
    }
    document_order(dom).find(|&id| query.matches(dom, id))
}

pub fn find_all(dom: &Dom, selector: &str) -> Vec<usize> {
    query_nodes(dom, None, selector, true, false)
}

pub fn matches_selector(dom: &Dom, node_id: usize, selector: &str) -> bool {
    Selector::new(selector).matches(dom, node_id)
}

// ---------------------------------------------------------------------------
// Selector parser
// ---------------------------------------------------------------------------

/// Parse a selector string (without commas) into a chain of parts.
/// Returns parts in left-to-right order.
fn parse_selector(sel: &str) -> Vec<SelectorPart<'_>> {
    let mut parts: Vec<SelectorPart<'_>> = Vec::new();
    let bytes = sel.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    // Skip leading whitespace.
    while i < len && bytes[i] == b' ' {
        i += 1;
    }

    loop {
        if i >= len {
            break;
        }

        // Read compound selector (until whitespace or combinator char).
        let start = i;
        while i < len {
            let b = bytes[i];
            // Stop at whitespace or explicit combinator characters.
            if b == b' ' || b == b'>' || b == b'+' || b == b'~' {
                // But not inside [...] attribute selectors.
                if in_brackets(bytes, start, i) {
                    i += 1;
                    continue;
                }
                break;
            }
            i += 1;
        }

        if i > start {
            let compound = &sel[start..i];
            let combinator = if parts.is_empty() {
                None
            } else {
                Some(Combinator::Descendant)
            };
            // The combinator will be overridden below if an explicit combinator is found.
            parts.push(SelectorPart {
                combinator,
                compound: tokenize_compound(compound),
            });
        }

        // Skip whitespace and look for combinator.
        let mut found_combinator: Option<Combinator> = None;
        while i < len {
            match bytes[i] {
                b' ' => {
                    i += 1;
                }
                b'>' => {
                    found_combinator = Some(Combinator::Child);
                    i += 1;
                }
                b'+' => {
                    found_combinator = Some(Combinator::Adjacent);
                    i += 1;
                }
                b'~' => {
                    found_combinator = Some(Combinator::General);
                    i += 1;
                }
                _ => break,
            }
        }
        // Skip trailing whitespace after combinator.
        while i < len && bytes[i] == b' ' {
            i += 1;
        }

        // If we found an explicit combinator, record it on the NEXT part.
        if let Some(comb) = found_combinator {
            if i >= len {
                break;
            } // trailing combinator, ignore

            // Read next compound.
            let start2 = i;
            while i < len {
                let b = bytes[i];
                if b == b' ' || b == b'>' || b == b'+' || b == b'~' {
                    if in_brackets(bytes, start2, i) {
                        i += 1;
                        continue;
                    }
                    break;
                }
                i += 1;
            }
            if i > start2 {
                parts.push(SelectorPart {
                    combinator: Some(comb),
                    compound: tokenize_compound(&sel[start2..i]),
                });
            }
        }
    }

    parts
}

/// Check if position `pos` is inside a `[...]` block starting from `start`.
fn in_brackets(bytes: &[u8], start: usize, pos: usize) -> bool {
    let mut depth = 0i32;
    for j in start..pos {
        if matches!(bytes[j], b'[' | b'(') {
            depth += 1;
        } else if matches!(bytes[j], b']' | b')') {
            depth -= 1;
        }
    }
    depth > 0
}

// ---------------------------------------------------------------------------
// Matching engine (right-to-left)
// ---------------------------------------------------------------------------

/// Match a node against a parsed selector chain.
fn matches_parsed(dom: &Dom, node_id: usize, parts: &[SelectorPart<'_>]) -> bool {
    if parts.is_empty() {
        return false;
    }

    // The rightmost part must match the candidate node itself.
    let last = parts.len() - 1;
    if !matches_compound(dom, node_id, &parts[last].compound) {
        return false;
    }

    // Walk left through the chain, verifying each combinator. The combinator is
    // stored on the right-hand part because it describes how that part connects
    // to the previous one (`div > p` => `p.combinator = Child`).
    let mut current = node_id;
    let mut right_idx = last;

    while right_idx > 0 {
        let left_idx = right_idx - 1;
        let part = &parts[left_idx];
        let comb = parts[right_idx]
            .combinator
            .unwrap_or(Combinator::Descendant);

        match comb {
            Combinator::Descendant => {
                // Walk up ancestors until one matches.
                let mut found = false;
                let mut ancestor = dom.nodes[current].parent;
                while let Some(anc_id) = ancestor {
                    if matches_compound(dom, anc_id, &part.compound) {
                        current = anc_id;
                        found = true;
                        break;
                    }
                    ancestor = dom.nodes[anc_id].parent;
                }
                if !found {
                    return false;
                }
            }
            Combinator::Child => {
                // Direct parent must match.
                match dom.nodes[current].parent {
                    Some(pid) if matches_compound(dom, pid, &part.compound) => {
                        current = pid;
                    }
                    _ => return false,
                }
            }
            Combinator::Adjacent => {
                // Previous element sibling must match.
                match prev_element_sibling(dom, current) {
                    Some(sib) if matches_compound(dom, sib, &part.compound) => {
                        current = sib;
                    }
                    _ => return false,
                }
            }
            Combinator::General => {
                // Any earlier element sibling must match.
                let mut found = false;
                let mut sib = prev_element_sibling(dom, current);
                while let Some(sid) = sib {
                    if matches_compound(dom, sid, &part.compound) {
                        current = sid;
                        found = true;
                        break;
                    }
                    sib = prev_element_sibling(dom, sid);
                }
                if !found {
                    return false;
                }
            }
        }
        right_idx = left_idx;
    }

    true
}

/// Find the previous element sibling of a node (skipping text nodes).
fn prev_element_sibling(dom: &Dom, node_id: usize) -> Option<usize> {
    let parent_id = dom.nodes[node_id].parent?;
    let siblings = &dom.nodes[parent_id].children;
    let pos = siblings.iter().position(|&c| c == node_id)?;
    // Walk backwards from pos-1 to find an element.
    let mut j = pos;
    while j > 0 {
        j -= 1;
        if matches!(&dom.nodes[siblings[j]].node_type, NodeType::Element { .. }) {
            return Some(siblings[j]);
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Compound selector matching (handles tag, #id, .class, [attr], :not(...), *)
// ---------------------------------------------------------------------------

/// Match a single compound selector against a node.
/// A compound selector is e.g. `div.cls#id[attr=val]:not([hidden])`.
fn matches_compound(dom: &Dom, node_id: usize, parts: &[CompoundPart<'_>]) -> bool {
    if node_id >= dom.nodes.len() {
        return false;
    }

    let node = &dom.nodes[node_id];
    let attrs = match &node.node_type {
        NodeType::Element { attrs, .. } => attrs,
        _ => return false,
    };

    if parts.is_empty() {
        return false;
    }

    for part in parts {
        match part {
            CompoundPart::Universal => continue,
            CompoundPart::Tag(name) => {
                if !dom.has_tag_name(node_id, name) {
                    return false;
                }
            }
            CompoundPart::Id(id_val) => {
                if !attrs.iter().any(|a| a.name == "id" && a.value == *id_val) {
                    return false;
                }
            }
            CompoundPart::Class(cls) => {
                if !attrs
                    .iter()
                    .any(|a| a.name == "class" && a.value.split_whitespace().any(|c| c == *cls))
                {
                    return false;
                }
            }
            CompoundPart::Attr(name, val) => match val {
                Some(v) => {
                    if !attrs.iter().any(|a| a.name == *name && a.value == *v) {
                        return false;
                    }
                }
                None => {
                    if !attrs.iter().any(|a| a.name == *name) {
                        return false;
                    }
                }
            },
            CompoundPart::Position(formula, reverse) => {
                let Some(parent) = node.parent else { return false };
                let siblings = &dom.get(parent).children;
                let mut count = 0i64;
                let mut found = false;
                for offset in 0..siblings.len() {
                    let index = if *reverse { siblings.len() - 1 - offset } else { offset };
                    let sibling = siblings[index];
                    if dom.tag(sibling).is_none() {
                        continue;
                    }
                    count += 1;
                    if sibling == node_id {
                        found = true;
                        break;
                    }
                }
                if !found || !nth_matches(count, formula) {
                    return false;
                }
            }
            CompoundPart::Not(inner) => {
                if matches_compound(dom, node_id, &tokenize_compound(inner.trim())) {
                    return false;
                }
            }
        }
    }
    true
}

/// CSS An+B, with n restricted to non-negative integers.
fn nth_matches(index: i64, formula: &str) -> bool {
    let formula = formula.trim();
    if formula.eq_ignore_ascii_case("odd") {
        return index % 2 == 1;
    }
    if formula.eq_ignore_ascii_case("even") {
        return index % 2 == 0;
    }
    let Some((a, b)) = formula.split_once(['n', 'N']) else {
        return formula.parse::<i64>() == Ok(index);
    };
    let a = match a {
        "" | "+" => 1,
        "-" => -1,
        text => match text.parse::<i32>() {
            Ok(value) => value as i64,
            Err(_) => return false,
        },
    };
    let b = match b.trim() {
        "" => 0,
        text => {
            let sign = match text.as_bytes()[0] {
                b'-' => -1,
                b'+' => 1,
                _ => return false,
            };
            let Ok(value) = text[1..].trim().parse::<u32>() else { return false };
            sign * value as i64
        }
    };
    a == 0 && b == index || a != 0 && (index - b) % a == 0 && (index - b) / a >= 0
}

/// Sub-parts of a compound selector.
enum CompoundPart<'a> {
    Universal,
    Tag(&'a str),
    Id(&'a str),
    Class(&'a str),
    Attr(&'a str, Option<&'a str>),
    Not(&'a str),
    Position(&'a str, bool),
}

/// Tokenize a compound selector like `div.cls#id[href]` into parts.
fn tokenize_compound(s: &str) -> Vec<CompoundPart<'_>> {
    let mut parts = Vec::new();
    let bytes = s.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    // Leading tag name (if doesn't start with #, ., [, :, or *).
    if i < len
        && bytes[i] != b'#'
        && bytes[i] != b'.'
        && bytes[i] != b'['
        && bytes[i] != b':'
        && bytes[i] != b'*'
    {
        let start = i;
        while i < len
            && bytes[i] != b'#'
            && bytes[i] != b'.'
            && bytes[i] != b'['
            && bytes[i] != b':'
        {
            i += 1;
        }
        parts.push(CompoundPart::Tag(&s[start..i]));
    } else if i < len && bytes[i] == b'*' {
        if len == 1 {
            parts.push(CompoundPart::Universal);
        }
        i += 1;
    }

    while i < len {
        match bytes[i] {
            b'#' => {
                i += 1;
                let start = i;
                while i < len
                    && bytes[i] != b'#'
                    && bytes[i] != b'.'
                    && bytes[i] != b'['
                    && bytes[i] != b':'
                {
                    i += 1;
                }
                if i > start {
                    parts.push(CompoundPart::Id(&s[start..i]));
                }
            }
            b'.' => {
                i += 1;
                let start = i;
                while i < len
                    && bytes[i] != b'#'
                    && bytes[i] != b'.'
                    && bytes[i] != b'['
                    && bytes[i] != b':'
                {
                    i += 1;
                }
                if i > start {
                    parts.push(CompoundPart::Class(&s[start..i]));
                }
            }
            b'[' => {
                i += 1;
                let start = i;
                while i < len && bytes[i] != b']' {
                    i += 1;
                }
                let inner = &s[start..i];
                if i < len {
                    i += 1;
                } // skip ']'
                if let Some(eq_pos) = inner.find('=') {
                    let name = inner[..eq_pos].trim();
                    let val = inner[eq_pos + 1..]
                        .trim()
                        .trim_matches('"')
                        .trim_matches('\'');
                    parts.push(CompoundPart::Attr(name, Some(val)));
                } else {
                    parts.push(CompoundPart::Attr(inner.trim(), None));
                }
            }
            b':' => {
                i += 1;
                let name_start = i;
                while i < len && is_ident_byte(bytes[i]) {
                    i += 1;
                }
                let name = &s[name_start..i];
                if matches!(name, "first-child" | "last-child") {
                    parts.push(CompoundPart::Position("1", name == "last-child"));
                } else if matches!(name, "not" | "nth-child" | "nth-last-child")
                    && i < len && bytes[i] == b'('
                {
                    let inner_start = i + 1;
                    let mut depth = 1i32;
                    i += 1;
                    while i < len && depth > 0 {
                        match bytes[i] {
                            b'(' => depth += 1,
                            b')' => depth -= 1,
                            _ => {}
                        }
                        i += 1;
                    }
                    let inner_end = if depth == 0 { i.saturating_sub(1) } else { len };
                    if inner_end > inner_start {
                        let inner = &s[inner_start..inner_end];
                        parts.push(if name == "not" {
                            CompoundPart::Not(inner)
                        } else {
                            CompoundPart::Position(inner, name == "nth-last-child")
                        });
                    }
                } else if i < len && bytes[i] == b'(' {
                    let mut depth = 1i32;
                    i += 1;
                    while i < len && depth > 0 {
                        match bytes[i] {
                            b'(' => depth += 1,
                            b')' => depth -= 1,
                            _ => {}
                        }
                        i += 1;
                    }
                }
            }
            _ => {
                i += 1; // skip unexpected characters
            }
        }
    }

    parts
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-' || b == b'_'
}

#[cfg(test)]
mod tests {
    use super::{find_all, matches_selector, query_nodes};
    use crate::dom::{Attr, Dom, NodeType, Tag};
    use alloc::string::String;
    use alloc::vec;
    use alloc::vec::Vec;

    fn attr(name: &str, value: &str) -> Attr {
        Attr {
            name: String::from(name),
            value: String::from(value),
        }
    }

    fn el(dom: &mut Dom, tag: Tag, attrs: Vec<Attr>, parent: Option<usize>) -> usize {
        dom.add_node(NodeType::Element { tag, attrs }, parent)
    }

    #[cfg(feature = "host")]
    #[test]
    #[ignore = "manual timing, run in release mode"]
    fn repeated_queries_over_nested_lists() {
        let mut dom = Dom::new();
        let body = el(&mut dom, Tag::Body, Vec::new(), None);
        let list = el(&mut dom, Tag::Ul, vec![attr("class", "items")], Some(body));
        for n in 0..2000 {
            let item = el(&mut dom, Tag::Li, vec![attr("class", "row")], Some(list));
            let classes = if n % 20 == 0 { "action active" } else { "action" };
            el(&mut dom, Tag::Button, vec![attr("class", classes)], Some(item));
            el(&mut dom, Tag::Span, Vec::new(), Some(item));
        }
        let query = "ul.items > li.row > button.action.active";
        for (root, all) in [(None, true), (Some(list), true), (Some(list), false)] {
            for _ in 0..5 {
                let start = std::time::Instant::now();
                for _ in 0..100 {
                    let ids = query_nodes(&dom, root, query, all, false);
                    assert_eq!(ids.first(), Some(&3));
                    if all {
                        assert_eq!(ids.len(), 100);
                    }
                }
                std::eprintln!("nested root={root:?} all={all} {:?}", start.elapsed());
            }
        }
    }

    #[test]
    fn scoped_queries_follow_live_order_and_exclude_the_receiver() {
        let mut dom = Dom::new();
        let body = el(&mut dom, Tag::Body, Vec::new(), None);
        let root = el(&mut dom, Tag::Div, vec![attr("class", "hit")], Some(body));
        let a = el(&mut dom, Tag::P, vec![attr("class", "hit")], Some(root));
        let b = el(&mut dom, Tag::Span, vec![attr("class", "hit")], Some(root));
        let query = "span, .hit, p";
        // An element matching more than one group appears only once.
        assert_eq!(query_nodes(&dom, Some(root), query, false, false), vec![a]);
        assert_eq!(query_nodes(&dom, Some(root), query, true, false), vec![a, b]);
        dom.append_child(root, a);
        assert_eq!(query_nodes(&dom, Some(root), query, false, false), vec![b]);
        dom.remove_child(root, b);
        dom.set_attr(a, "class", "hidden");
        assert!(query_nodes(&dom, Some(root), ".hit", true, false).is_empty());
        assert_eq!(query_nodes(&dom, None, ".hit", false, false), vec![root]);
    }

    #[test]
    fn scoped_queries_respect_shadow_boundaries_and_literal_ids() {
        let mut dom = Dom::new();
        let body = el(&mut dom, Tag::Body, Vec::new(), None);
        let shadow = el(
            &mut dom,
            Tag::Div,
            vec![attr(crate::js::element::components::SHADOW, "open")],
            Some(body),
        );
        let id = "menu.1:part";
        let inner = el(&mut dom, Tag::P, vec![attr("id", id)], Some(shadow));
        let outer = el(&mut dom, Tag::P, vec![attr("id", id)], Some(body));
        assert_eq!(query_nodes(&dom, None, id, false, true), vec![outer]);
        assert_eq!(query_nodes(&dom, Some(shadow), id, false, true), vec![inner]);
        assert_eq!(query_nodes(&dom, Some(body), "*", true, false), vec![outer]);
        assert_eq!(query_nodes(&dom, Some(shadow), "*", true, false), vec![inner]);
        assert!(query_nodes(&dom, None, "  ", false, false).is_empty());
    }

    #[test]
    fn child_positions_skip_text_and_select_distinct_descendants() {
        let dom = crate::html::parse("<ul> <li><b>1</b></li> <li><b>2</b></li> <li><b>3</b></li></ul>");
        let rows = find_all(&dom, "li b");
        assert_eq!(rows.len(), 3);
        assert_eq!(find_all(&dom, "li:nth-child(2) b"), vec![rows[1]]);
        assert_eq!(find_all(&dom, "li:nth-child(2n + 1) b"), vec![rows[0], rows[2]]);
        assert_eq!(find_all(&dom, "li:nth-child(-n + 2) b"), rows[..2]);
        assert_eq!(find_all(&dom, "li:nth-last-child(1) b"), vec![rows[2]]);
        assert_eq!(find_all(&dom, "li:last-child b"), vec![rows[2]]);
        assert!(find_all(&dom, "li:nth-child(0) b").is_empty());
    }

    #[test]
    fn not_attribute_selector_excludes_processed_nodes() {
        let mut dom = Dom::new();
        let html = el(&mut dom, Tag::Html, Vec::new(), None);
        let body = el(&mut dom, Tag::Body, Vec::new(), Some(html));
        let unprocessed = el(
            &mut dom,
            Tag::Script,
            vec![attr("data-sjs", "1")],
            Some(body),
        );
        let _processed = el(
            &mut dom,
            Tag::Script,
            vec![attr("data-sjs", "1"), attr("data-processed", "1")],
            Some(body),
        );

        let ids = find_all(&dom, "script[data-sjs]:not([data-processed])");
        assert_eq!(ids, vec![unprocessed]);
    }

    #[test]
    fn explicit_combinators_use_the_right_hand_part() {
        let mut dom = Dom::new();
        let root = el(&mut dom, Tag::Div, vec![attr("id", "root")], None);
        let child = el(
            &mut dom,
            Tag::Section,
            vec![attr("class", "child")],
            Some(root),
        );
        let grandchild = el(
            &mut dom,
            Tag::Span,
            vec![attr("class", "leaf")],
            Some(child),
        );
        let sibling = el(&mut dom, Tag::P, vec![attr("class", "after")], Some(root));

        assert!(matches_selector(&dom, child, "div > section.child"));
        assert!(!matches_selector(&dom, grandchild, "div > span.leaf"));
        assert!(matches_selector(&dom, grandchild, "div span.leaf"));
        assert!(matches_selector(&dom, sibling, "section + p.after"));
        assert!(matches_selector(&dom, sibling, "section ~ p.after"));
    }
}
