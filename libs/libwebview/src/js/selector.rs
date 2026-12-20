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

use crate::css::AttrOp;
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

pub(super) fn tree_order(
    dom: &Dom,
    root: usize,
    include_shadow: bool,
) -> impl Iterator<Item = usize> + '_ {
    // Keep only iterators along the active branch. A querySelector hit near
    // the front of a long list must not touch the rest of the siblings.
    let mut stack: Vec<core::slice::Iter<usize>> = Vec::new();
    let mut first = (root < dom.nodes.len()).then_some(root);
    core::iter::from_fn(move || loop {
        let id = if let Some(id) = first.take() {
            id
        } else if let Some(&id) = stack.last_mut()?.next() {
            id
        } else {
            stack.pop();
            continue;
        };
        if id != root
            && !include_shadow
            && dom.attr(id, super::element::components::SHADOW).is_some()
        {
            continue;
        }
        let children = &dom.get(id).children;
        if !children.is_empty() && (dom.tag(id) != Some(Tag::Template) || id == root) {
            stack.push(children.iter());
        }
        return Some(id);
    })
}

/// Per-query scratch data. Only requests for positions in wide lists need
/// the index. Never reuse positions after a move, attribute edit or removal.
#[derive(Default)]
pub(super) struct Query {
    scope: usize,
    positions: Vec<[u32; 2]>,
    attributes: alloc::collections::BTreeMap<usize, Vec<crate::dom::Attr>>,
}

impl Query {
    pub(super) fn live(bridge: &super::DomBridge, scope: i64) -> Self {
        let mut query = Self { scope: bridge.resolve_node_id(scope).unwrap_or(usize::MAX), ..Self::default() };
        for change in &bridge.mutations {
            query.observe(bridge, change);
        }
        query
    }

    // Apply edits in script order once per query. Only changed, committed
    // nodes need an overlay. Virtual nodes already have live attributes.
    pub(super) fn observe(&mut self, bridge: &super::DomBridge, change: &super::DomMutation) {
        use super::DomMutation::*;
        let (id, name, value) = match change {
            SetAttribute { node_id, name, value } => (*node_id, name, Some(value)),
            RemoveAttribute { node_id, name } => (*node_id, name, None),
            _ => return,
        };
        let Some(real) = bridge.resolve_node_id(id) else { return };
        let Some(node) = bridge.dom().nodes.get(real) else { return };
        let NodeType::Element { attrs, .. } = &node.node_type else { return };
        let attrs = self.attributes.entry(real).or_insert_with(|| attrs.clone());
        attrs.retain(|a| !a.name.eq_ignore_ascii_case(name));
        if let Some(value) = value {
            attrs.push(crate::dom::Attr { name: name.to_ascii_lowercase(), value: value.clone() });
        }
    }

    fn position(&mut self, dom: &Dom, node: usize, reverse: bool) -> Option<i64> {
        let children = &dom.get(dom.get(node).parent?).children;
        let element = |&id: &usize| {
            dom.tag(id).is_some() && dom.attr(id, super::element::components::SHADOW).is_none()
        };
        if children.len() <= 16 {
            let ids = children.iter().copied().filter(element);
            let pos = if reverse {
                ids.rev().position(|id| id == node)
            } else {
                ids.into_iter().position(|id| id == node)
            };
            return pos.map(|n| n as i64 + 1);
        }
        if self.positions.is_empty() {
            self.positions.resize(dom.nodes.len(), [0; 2]);
        }
        if self.positions[node][0] == 0 {
            let mut count = 0;
            for id in children.iter().copied().filter(element) {
                count += 1;
                self.positions[id][0] = count;
            }
            for &id in children {
                self.positions[id][1] = count;
            }
        }
        let [n, count] = self.positions[node];
        (n > 0).then(|| if reverse { count - n + 1 } else { n } as i64)
    }
}

/// Keep compiled groups local to this query. Nested selectors in :not(),
/// :is() and :where() are parsed once, even on large lists.
pub(super) struct Selector<'a>(Vec<Vec<SelectorPart<'a>>>);

impl<'a> Selector<'a> {
    pub(super) fn new(selector: &'a str) -> Self {
        Self::compile(selector, 0)
    }

    fn compile(mut selector: &'a str, depth: u8) -> Self {
        let mut groups = Vec::new();
        while !selector.is_empty() {
            let n = boundary(selector, |b| b == b',');
            let parts = parse_selector(selector[..n].trim(), depth);
            if !parts.is_empty() {
                groups.push(parts);
            }
            selector = selector.get(n + 1..).unwrap_or("");
        }
        Self(groups)
    }

    /// Reuse the compiled groups when traversing a mixture of committed
    /// nodes and detached components still held by the JS bridge.
    pub(super) fn matches_live(&self, bridge: &super::DomBridge, id: i64, scratch: &mut Query) -> bool {
        if let Some(real) = bridge.resolve_node_id(id) {
            return self.matches(bridge.dom(), real, scratch);
        }
        bridge.get_virtual(id).is_some_and(|node| self.matches_virtual(bridge, node))
    }

    fn matches_virtual(&self, bridge: &super::DomBridge, node: &super::VirtualNode) -> bool {
        self.0.iter().any(|parts| {
            let Some((right, left)) = parts.split_last() else { return false };
            if !matches_virtual_compound(bridge, node, right) {
                return false;
            }
            if left.is_empty() {
                return true;
            }
            // Detached nodes are absent from the committed DOM. Walk only
            // their virtual links and keep alternative ancestors for chains
            // such as "section > .group span" with nested groups.
            let mut pending = alloc::vec![(node, left.len())];
            let mut seen = alloc::collections::BTreeSet::new();
            while let Some((current, i)) = pending.pop() {
                if i == 0 { return true; }
                if !seen.insert((current.id, i)) { continue; }
                // Moves and fragment transfers update wrapper links
                // immediately. Unmaterialized nodes use the parser links.
                let wrapper = bridge.element_wrappers.get(&current.id);
                let live_link = |key| wrapper.and_then(|obj| {
                    let link = obj.get_property(key);
                    (!link.is_undefined()).then(|| super::element::extract_node_id_pub(&link))
                });
                let relation = parts[i].combinator.unwrap_or(Combinator::Descendant);
                let candidate = match relation {
                    Combinator::Descendant | Combinator::Child => {
                        live_link("parentNode").or(current.parent_id).and_then(|id| bridge.get_virtual(id))
                    }
                    Combinator::Adjacent | Combinator::General => {
                        if let Some(id) = live_link("previousElementSibling") {
                            bridge.get_virtual(id)
                        } else {
                            let Some(parent) = current.parent_id.and_then(|id| bridge.get_virtual(id)) else {
                                continue;
                            };
                            let Some(pos) = parent.child_ids.iter().position(|&id| id == current.id) else {
                                continue;
                            };
                            parent.child_ids[..pos].iter().rev()
                                .filter_map(|&id| bridge.get_virtual(id))
                                .find(|n| !n.tag.starts_with('#'))
                        }
                    }
                };
                let Some(candidate) = candidate else { continue };
                if matches!(relation, Combinator::Descendant | Combinator::General) {
                    pending.push((candidate, i));
                }
                if matches_virtual_compound(bridge, candidate, &parts[i - 1]) {
                    pending.push((candidate, i - 1));
                }
            }
            false
        })
    }

    pub(super) fn matches(&self, dom: &Dom, node: usize, query: &mut Query) -> bool {
        self.0
            .iter()
            .any(|parts| matches_parsed(dom, node, parts, query))
    }
}

fn matches_virtual_compound(
    bridge: &super::DomBridge,
    node: &super::VirtualNode,
    part: &SelectorPart<'_>,
) -> bool {
    if node.tag.starts_with('#') {
        return false;
    }
    let attr = |name: &str| node.attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str());
    !part.compound.is_empty() && part.compound.iter().all(|test| match test {
        CompoundPart::Universal => true,
        CompoundPart::Tag(name) => node.tag.eq_ignore_ascii_case(name),
        CompoundPart::Id(id) => attr("id") == Some(*id),
        CompoundPart::Class(class) => attr("class").is_some_and(|s| {
            s.split_ascii_whitespace().any(|c| c == *class)
        }),
        CompoundPart::Attr(test) => node.attrs.iter().any(|(k, v)| test.matches(k, v)),
        CompoundPart::List(inner, negated) => inner.matches_virtual(bridge, node) != *negated,
        CompoundPart::Position(..) | CompoundPart::Scope => false,
    })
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
    query_with_scratch(dom, root, sel, all, by_id, Query::default())
}

pub(super) fn query_with_scratch(
    dom: &Dom,
    root: Option<usize>,
    sel: &str,
    all: bool,
    by_id: bool,
    mut scratch: Query,
) -> Vec<usize> {
    let selector = (!by_id).then(|| Selector::new(sel));
    if selector.as_ref().is_some_and(|query| query.0.is_empty()) {
        return Vec::new();
    }
    let limit = if all { usize::MAX } else { 1 };
    scratch.scope = root.unwrap_or(0);
    tree_order(dom, scratch.scope, false)
        .skip(usize::from(root.is_some()))
        .filter(|&id| match &selector {
            Some(query) => query.matches(dom, id, &mut scratch),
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
    let mut scratch = Query::default();
    document_order(dom).find(|&id| query.matches(dom, id, &mut scratch))
}

pub fn find_all(dom: &Dom, selector: &str) -> Vec<usize> {
    query_nodes(dom, None, selector, true, false)
}

pub fn matches_selector(dom: &Dom, node_id: usize, selector: &str) -> bool {
    Selector::new(selector).matches(
        dom,
        node_id,
        &mut Query {
            scope: node_id,
            ..Query::default()
        },
    )
}

// ---------------------------------------------------------------------------
// Selector parser
// ---------------------------------------------------------------------------

/// Find the first delimiter outside attribute values and pseudo-class
/// arguments. Delimiters are ASCII, so every returned offset is a UTF-8 boundary.
fn boundary(text: &str, stop: impl Fn(u8) -> bool) -> usize {
    let mut depth = 0usize;
    let mut quote = None;
    let mut escaped = false;
    for (i, b) in text.bytes().enumerate() {
        if escaped {
            escaped = false;
        } else if b == b'\\' {
            escaped = true;
        } else if let Some(q) = quote {
            if b == q {
                quote = None;
            }
        } else if depth == 0 && stop(b) {
            return i;
        } else {
            match b {
                b'\'' | b'"' => quote = Some(b),
                b'(' | b'[' => depth += 1,
                b')' | b']' => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
    }
    text.len()
}

fn parse_selector(mut sel: &str, depth: u8) -> Vec<SelectorPart<'_>> {
    let mut parts = Vec::new();
    let mut combinator = None;
    while !sel.is_empty() {
        let n = boundary(sel, |b| {
            b.is_ascii_whitespace() || matches!(b, b'>' | b'+' | b'~')
        });
        if n == 0 {
            return Vec::new();
        }
        parts.push(SelectorPart {
            combinator,
            compound: tokenize_compound(&sel[..n], depth),
        });
        sel = sel[n..].trim_start();
        let op = match sel.as_bytes().first() {
            None => break,
            Some(b'>') => Combinator::Child,
            Some(b'+') => Combinator::Adjacent,
            Some(b'~') => Combinator::General,
            _ => Combinator::Descendant,
        };
        combinator = Some(op);
        if op == Combinator::Descendant {
            continue;
        }
        sel = sel[1..].trim_start();
        if sel.is_empty() {
            return Vec::new();
        }
    }
    parts
}

// ---------------------------------------------------------------------------
// Matching engine (right-to-left)
// ---------------------------------------------------------------------------

/// Match a node against a parsed selector chain.
fn matches_parsed(
    dom: &Dom,
    node_id: usize,
    parts: &[SelectorPart<'_>],
    query: &mut Query,
) -> bool {
    if parts.is_empty() {
        return false;
    }

    // The rightmost part must match the candidate node itself.
    let last = parts.len() - 1;
    if !matches_compound(dom, node_id, &parts[last].compound, query) {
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
                    if matches_compound(dom, anc_id, &part.compound, query) {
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
                    Some(pid) if matches_compound(dom, pid, &part.compound, query) => {
                        current = pid;
                    }
                    _ => return false,
                }
            }
            Combinator::Adjacent => {
                // Previous element sibling must match.
                match prev_element_sibling(dom, current) {
                    Some(sib) if matches_compound(dom, sib, &part.compound, query) => {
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
                    if matches_compound(dom, sid, &part.compound, query) {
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
fn matches_compound(
    dom: &Dom,
    node_id: usize,
    parts: &[CompoundPart<'_>],
    query: &mut Query,
) -> bool {
    if node_id >= dom.nodes.len() {
        return false;
    }

    let node = &dom.nodes[node_id];
    let initial = match &node.node_type {
        NodeType::Element { attrs, .. } => attrs,
        _ => return false,
    };

    if parts.is_empty() {
        return false;
    }

    for part in parts {
        let attrs = query.attributes.get(&node_id).unwrap_or(initial);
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
            CompoundPart::Attr(test) => {
                if !attrs.iter().any(|a| test.matches(&a.name, &a.value)) {
                    return false;
                }
            }
            CompoundPart::Scope => {
                if node_id != query.scope {
                    return false;
                }
            }
            CompoundPart::Position(formula, reverse) => {
                if !query
                    .position(dom, node_id, *reverse)
                    .is_some_and(|n| nth_matches(n, formula))
                {
                    return false;
                }
            }
            CompoundPart::List(inner, negated) => {
                if inner.matches(dom, node_id, query) == *negated {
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
            let Ok(value) = text[1..].trim().parse::<u32>() else {
                return false;
            };
            sign * value as i64
        }
    };
    a == 0 && b == index || a != 0 && (index - b) % a == 0 && (index - b) / a >= 0
}

/// Parse once for both the committed DOM and pending JS-created nodes.
struct AttributeTest<'a> {
    name: &'a str,
    op: AttrOp,
    value: &'a str,
    insensitive: bool,
}

impl<'a> AttributeTest<'a> {
    fn parse(inner: &'a str) -> Self {
        let Some((lhs, rhs)) = inner.split_once('=') else {
            return Self { name: inner.trim(), op: AttrOp::Exists, value: "", insensitive: false };
        };
        let op = match lhs.as_bytes().last() {
            Some(b'*') => AttrOp::Substring,
            Some(b'^') => AttrOp::Prefix,
            Some(b'$') => AttrOp::Suffix,
            Some(b'~') => AttrOp::Contains,
            Some(b'|') => AttrOp::DashMatch,
            _ => AttrOp::Exact,
        };
        let name = if op == AttrOp::Exact { lhs } else { &lhs[..lhs.len()-1] };
        let mut value = rhs.trim();
        let mut insensitive = false;
        if let Some((raw, flag)) = value.rsplit_once(char::is_whitespace) {
            if flag.eq_ignore_ascii_case("i") || flag.eq_ignore_ascii_case("s") {
                insensitive = flag.eq_ignore_ascii_case("i");
                value = raw.trim_end();
            }
        }
        if value.len() >= 2 && matches!(value.as_bytes()[0], b'"' | b'\'')
            && value.as_bytes().first() == value.as_bytes().last()
        {
            value = &value[1..value.len()-1];
        }
        Self { name: name.trim(), op, value, insensitive }
    }

    fn matches(&self, name: &str, actual: &str) -> bool {
        if !self.name.eq_ignore_ascii_case(name) { return false; }
        let expected = self.value.as_bytes();
        let eq = |v: &[u8]| if self.insensitive { v.eq_ignore_ascii_case(expected) } else { v == expected };
        let bytes = actual.as_bytes();
        match self.op {
            AttrOp::Exists => true,
            AttrOp::Exact => eq(bytes),
            AttrOp::DashMatch => eq(bytes) || (bytes.get(expected.len()) == Some(&b'-')
                && eq(&bytes[..expected.len()])),
            _ if expected.is_empty() || expected.len() > bytes.len() => false,
            AttrOp::Contains => actual.split_ascii_whitespace().any(|word| eq(word.as_bytes())),
            AttrOp::Prefix => eq(&bytes[..expected.len()]),
            AttrOp::Suffix => eq(&bytes[bytes.len()-expected.len()..]),
            AttrOp::Substring if !self.insensitive => actual.contains(self.value),
            AttrOp::Substring => bytes.windows(expected.len()).any(eq),
        }
    }
}

/// Sub-parts of a compound selector.
enum CompoundPart<'a> {
    Universal,
    Tag(&'a str),
    Id(&'a str),
    Class(&'a str),
    Attr(AttributeTest<'a>),
    Scope,
    List(Selector<'a>, bool),
    Position(&'a str, bool),
}

/// Tokenize a compound selector like `div.cls#id[href]` into parts.
fn tokenize_compound(s: &str, depth: u8) -> Vec<CompoundPart<'_>> {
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
                i += boundary(&s[i..], |b| b == b']');
                let inner = &s[start..i];
                if i < len {
                    i += 1;
                } // skip ']'
                parts.push(CompoundPart::Attr(AttributeTest::parse(inner)));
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
                } else if name == "scope" {
                    parts.push(CompoundPart::Scope);
                } else if i < len && bytes[i] == b'(' {
                    let start = i + 1;
                    i = start + boundary(&s[start..], |b| b == b')');
                    if i == len || start == i {
                        return Vec::new();
                    }
                    let inner = &s[start..i];
                    i += 1;
                    if matches!(name, "not" | "is" | "where") {
                        if depth >= 16 {
                            return Vec::new();
                        }
                        let list = Selector::compile(inner, depth + 1);
                        if list.0.is_empty() {
                            return Vec::new();
                        }
                        parts.push(CompoundPart::List(list, name == "not"));
                    } else if matches!(name, "nth-child" | "nth-last-child") {
                        parts.push(CompoundPart::Position(inner, name == "nth-last-child"));
                    } else {
                        return Vec::new();
                    }
                } else {
                    return Vec::new();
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
            let classes = if n % 20 == 0 {
                "action active"
            } else {
                "action"
            };
            el(
                &mut dom,
                Tag::Button,
                vec![attr("class", classes)],
                Some(item),
            );
            el(&mut dom, Tag::Span, Vec::new(), Some(item));
        }
        for query in [
            "li:nth-child(odd):not(.hidden)",
            "li.row:not([hidden]) > button.active",
        ] {
            for _ in 0..3 {
                let start = std::time::Instant::now();
                for _ in 0..25 {
                    let ids = query_nodes(&dom, Some(list), query, true, false);
                    assert_eq!(
                        ids.len(),
                        if query.ends_with(".active") {
                            100
                        } else {
                            1000
                        }
                    );
                }
                std::eprintln!("list {query} {:?}", start.elapsed());
            }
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
        assert_eq!(
            query_nodes(&dom, Some(root), query, true, false),
            vec![a, b]
        );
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
        assert_eq!(
            query_nodes(&dom, Some(shadow), id, false, true),
            vec![inner]
        );
        assert_eq!(query_nodes(&dom, Some(body), "*", true, false), vec![outer]);
        assert_eq!(
            query_nodes(&dom, Some(shadow), "*", true, false),
            vec![inner]
        );
        assert!(query_nodes(&dom, None, "  ", false, false).is_empty());
    }

    #[test]
    fn scoped_groups_keep_quoted_delimiters_and_child_chains() {
        let dom = crate::html::parse(
            r#"<section><div><p title="ö, ] > )">one</p><p hidden>two</p></div><p>three</p></section>"#,
        );
        let scope = find_all(&dom, "section")[0];
        let rows = find_all(&dom, "p");
        assert_eq!(rows.len(), 3);
        assert_eq!(
            query_nodes(&dom, Some(scope), ":scope > p", true, false),
            vec![rows[2]]
        );
        assert_eq!(
            query_nodes(
                &dom,
                Some(scope),
                ":scope > div > p:not([hidden], .skip)",
                true,
                false
            ),
            vec![rows[0]]
        );
        assert_eq!(
            find_all(
                &dom,
                r#"p:is([title="ö, ] > )"], section > p), p:where(.none, [title])"#
            ),
            vec![rows[0], rows[2]]
        );
        assert!(matches_selector(
            &dom,
            rows[1],
            ":scope:not(:where(.skip, [title]))"
        ));
        assert!(find_all(&dom, "div:unsupported(.skip)").is_empty());
        assert!(find_all(&dom, "p:nth-child(").is_empty());
    }

    #[test]
    fn wide_lists_rebuild_positions_after_moves_and_ignore_text_and_shadow() {
        let mut dom = Dom::new();
        let root = el(&mut dom, Tag::Ul, Vec::new(), None);
        let mut rows = Vec::new();
        for _ in 0..40 {
            dom.add_node(NodeType::Text(String::from(" ")), Some(root));
            rows.push(el(&mut dom, Tag::Li, Vec::new(), Some(root)));
        }
        el(
            &mut dom,
            Tag::Div,
            vec![attr("\0shadow", "open")],
            Some(root),
        );
        assert_eq!(
            find_all(&dom, "li:nth-child(2), li:nth-last-child(2)"),
            vec![rows[1], rows[38]]
        );
        dom.get_mut(root).children.swap(1, 79);
        assert_eq!(
            find_all(&dom, "li:first-child, li:last-child"),
            vec![rows[39], rows[0]]
        );
    }

    #[test]
    fn child_positions_skip_text_and_select_distinct_descendants() {
        let dom =
            crate::html::parse("<ul> <li><b>1</b></li> <li><b>2</b></li> <li><b>3</b></li></ul>");
        let rows = find_all(&dom, "li b");
        assert_eq!(rows.len(), 3);
        assert_eq!(find_all(&dom, "li:nth-child(2) b"), vec![rows[1]]);
        assert_eq!(
            find_all(&dom, "li:nth-child(2n + 1) b"),
            vec![rows[0], rows[2]]
        );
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
