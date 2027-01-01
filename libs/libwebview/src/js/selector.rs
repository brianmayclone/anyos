//! CSS selector matching for querySelector / querySelectorAll.
//!
//! Supports compound selectors with combinators:
//!   - Descendant (space): `div p`
//!   - Child (`>`): `div > p`
//!   - Adjacent sibling (`+`): `h1 + p`
//!   - General sibling (`~`): `h1 ~ p`
//!
//! Simple selectors: `#id`, `.class`, `tag`, `[attr=val]`, `*`, states such
//! as `:checked`, positions, `:is()`, `:not()`, `:has()`, and groups. Texts
//! outside the grammar are errors, which libraries rely on to try their own.

mod names;
mod validity;
pub(crate) use names::is_valid;

use crate::css::{AttrOp, Nth};
use crate::dom::{Dom, NodeType, Tag};
use alloc::borrow::Cow;
use alloc::string::String;
use alloc::vec::Vec;
use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use core::cell::RefCell;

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

/// The nodes between the root and the candidates. A walk that keeps to them
/// finds the candidates in tree order without looking at the other elements.
struct Branches(Vec<u64>);

impl Branches {
    fn new(dom: &Dom, root: usize, candidates: impl IntoIterator<Item = usize>) -> Self {
        let mut marks = alloc::vec![0u64; dom.nodes.len() / 64 + 1];
        // Whether this is the first time.
        let mut mark = |id: usize| {
            let (group, bit) = (&mut marks[id / 64], 1 << (id % 64));
            let new = *group & bit == 0;
            *group |= bit;
            new
        };
        mark(root);
        for id in candidates {
            let mut at = Some(id);
            while let Some(id) = at.filter(|&id| mark(id)) {
                at = dom.get(id).parent;
            }
        }
        Self(marks)
    }

    fn contains(&self, id: usize) -> bool {
        self.0[id / 64] >> (id % 64) & 1 != 0
    }
}

pub(super) fn tree_order(
    dom: &Dom,
    root: usize,
    include_shadow: bool,
) -> impl Iterator<Item = usize> + '_ {
    tree_order_along(dom, root, include_shadow, None)
}

fn tree_order_along(
    dom: &Dom,
    root: usize,
    include_shadow: bool,
    branches: Option<Branches>,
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
        if branches.as_ref().is_some_and(|branches| !branches.contains(id)) {
            continue;
        }
        if id != root
            && !include_shadow
            && dom.is_shadow_root(id)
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
    scope: i64,
    focus: Option<i64>,
    positions: RefCell<Vec<[u32; 2]>>,
    pub(super) pending: Rc<Pending>,
}

/// What the script changed since the last commit, as queries need it. Long
/// tasks query and change in turns, so the bridge extends one of these
/// instead of going through all changes for each query.
#[derive(Clone, Default)]
pub(super) struct Pending {
    seen: usize,
    /// Nodes were inserted, moved or removed.
    moved: bool,
    /// All attributes of the committed nodes with a changed one.
    attributes: BTreeMap<usize, Vec<crate::dom::Attr>>,
    /// The last parent of moved nodes and the change that set it.
    pub(super) parents: BTreeMap<i64, (Option<i64>, usize)>,
    /// Nodes that got new contents, and the change that did it.
    pub(super) cleared: BTreeMap<i64, usize>,
    /// Some of these nodes are part of the arena under another number.
    pub(super) renamed: bool,
}

impl Query {
    pub(super) fn live(bridge: &super::DomBridge, scope: i64) -> Self {
        let mut shared = bridge.pending.borrow_mut();
        // The changes of a turn are only ever added to.
        if shared.seen != bridge.mutations.len() {
            let pending = Rc::make_mut(&mut shared);
            for index in pending.seen..bridge.mutations.len() {
                pending.observe(bridge, &bridge.mutations[index], index);
            }
            pending.seen = bridge.mutations.len();
        }
        Self { scope, focus: bridge.focus, pending: shared.clone(), ..Self::default() }
    }
}

impl Pending {
    /// The attributes of a committed node as the script sees them.
    pub(super) fn attr<'a>(&'a self, dom: &'a Dom, node: usize, name: &str) -> Option<&'a str> {
        match self.attributes.get(&node) {
            Some(attrs) => attrs.iter().find(|a| a.name.eq_ignore_ascii_case(name)).map(|a| a.value.as_str()),
            None => dom.attr(node, name),
        }
    }

    /// All attributes of a committed node as the script sees them.
    pub(super) fn attributes<'a>(&'a self, dom: &'a Dom, node: usize) -> &'a [crate::dom::Attr] {
        match (self.attributes.get(&node), dom.nodes.get(node).map(|node| &node.node_type)) {
            (Some(attrs), _) | (None, Some(NodeType::Element { attrs, .. })) => attrs,
            _ => &[],
        }
    }

    /// The committed nodes with changed attributes.
    pub(super) fn changed(&self) -> impl Iterator<Item = usize> + '_ {
        self.attributes.keys().copied()
    }

    /// All committed nodes are still where they were.
    pub(super) fn is_in_place(&self) -> bool {
        !self.moved && self.parents.is_empty() && self.cleared.is_empty()
    }

    // Edits apply in script order. Only changed, committed nodes need an
    // overlay. Virtual nodes already have live attributes.
    fn observe(&mut self, bridge: &super::DomBridge, change: &super::DomMutation, index: usize) {
        use super::DomMutation::*;
        match change {
            AppendChild { parent_id, child_id }
            | InsertBefore { parent_id, new_child_id: child_id, .. } => {
                self.parents.insert(*child_id, (Some(*parent_id), index));
            }
            ReplaceChild { parent_id, new_child_id, old_child_id } => {
                self.parents.insert(*old_child_id, (None, index));
                self.parents.insert(*new_child_id, (Some(*parent_id), index));
            }
            RemoveNode { node_id } | RemoveChild { child_id: node_id, .. } | SetOuterHTML { node_id, .. } => {
                self.parents.insert(*node_id, (None, index));
            }
            SetTextContent { node_id, .. } | SetInnerHTML { node_id, .. } => {
                self.cleared.insert(*node_id, index);
            }
            _ => {}
        }
        let (id, name, value) = match change {
            SetAttribute { node_id, name, value } => (*node_id, name, Some(value)),
            RemoveAttribute { node_id, name } => (*node_id, name, None),
            AppendChild { .. } | InsertBefore { .. } | RemoveChild { .. } | ReplaceChild { .. }
            | RemoveNode { .. } | SetOuterHTML { .. } | SetInnerHTML { .. } | SetTextContent { .. } => {
                self.moved = true;
                let known = |id: i64| id >= 0 || bridge.resolve_node_id(id).is_none();
                self.renamed |= match change {
                    AppendChild { parent_id, child_id } | RemoveChild { parent_id, child_id }
                    | InsertBefore { parent_id, new_child_id: child_id, .. } => !known(*parent_id) || !known(*child_id),
                    ReplaceChild { parent_id, new_child_id, old_child_id } =>
                        !known(*parent_id) || !known(*new_child_id) || !known(*old_child_id),
                    RemoveNode { node_id } | SetOuterHTML { node_id, .. } | SetInnerHTML { node_id, .. }
                    | SetTextContent { node_id, .. } => !known(*node_id),
                    _ => false,
                };
                return;
            }
            _ => return,
        };
        let Some(real) = bridge.resolve_node_id(id) else { return };
        let Some(node) = bridge.dom().nodes.get(real) else { return };
        let NodeType::Element { attrs, .. } = &node.node_type else { return };
        let attrs = self.attributes.entry(real).or_insert_with(|| attrs.clone());
        let known = attrs.iter().position(|a| a.name.eq_ignore_ascii_case(name));
        match (known, value) {
            // A new value keeps the attribute's place.
            (Some(known), Some(value)) => attrs[known].value.clone_from(value),
            (Some(known), None) => { attrs.remove(known); }
            (None, Some(value)) => attrs.push(crate::dom::Attr { name: name.clone(), value: value.clone() }),
            (None, None) => {}
        }
    }
}

/// The document as scripts see it: committed nodes with their pending
/// attribute writes and, while nodes are on the move, the live links.
struct Tree<'t> {
    dom: &'t Dom,
    bridge: Option<&'t super::DomBridge>,
    query: &'t Query,
    live: bool,
}

/// Why a chain failed, so that callers do not repeat hopeless searches.
#[derive(Clone, Copy, PartialEq)]
enum Outcome {
    Match,
    Local,
    Siblings,
    Completely,
}

impl<'t> Tree<'t> {
    fn real(&self, id: i64) -> Option<usize> {
        let real = match self.bridge {
            Some(bridge) => bridge.resolve_node_id(id)?,
            None => usize::try_from(id).ok()?,
        };
        (real < self.dom.nodes.len()).then_some(real)
    }

    fn node(&self, id: i64) -> Option<&'t super::VirtualNode> {
        self.bridge?.get_virtual(id)
    }

    /// Committed nodes keep the handle scripts created them with.
    fn same(&self, a: i64, b: i64) -> bool {
        a == b || self.live && self.real(a).is_some_and(|real| self.real(b) == Some(real))
    }

    fn any_attr(&self, id: i64, mut test: impl FnMut(&str, &str) -> bool) -> bool {
        let mut visible = |name: &str, value: &str| !name.starts_with('\0') && test(name, value);
        match self.real(id) {
            Some(real) => match self.query.pending.attributes.get(&real) {
                Some(attrs) => attrs.iter().any(|a| visible(&a.name, &a.value)),
                None => matches!(&self.dom.nodes[real].node_type, NodeType::Element { attrs, .. }
                    if attrs.iter().any(|a| visible(&a.name, &a.value))),
            },
            None => self.node(id).is_some_and(|node| node.attrs.iter().any(|(k, v)| visible(k, v))),
        }
    }

    fn attr(&self, id: i64, name: &str) -> Option<&'t str> {
        match self.real(id) {
            Some(real) => match self.query.pending.attributes.get(&real) {
                Some(attrs) => attrs.iter().find(|a| a.name.eq_ignore_ascii_case(name)).map(|a| a.value.as_str()),
                None => self.dom.attr(real, name),
            },
            None => self.node(id)?.attrs.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str()),
        }
    }

    fn has(&self, id: i64, name: &str) -> bool {
        self.attr(id, name).is_some()
    }

    fn is_tag(&self, id: i64, name: &str) -> bool {
        match self.real(id) {
            Some(real) => self.dom.has_tag_name(real, name),
            None => self.node(id).is_some_and(|node| node.tag.eq_ignore_ascii_case(name)),
        }
    }

    fn one_of(&self, id: i64, names: &[&str]) -> bool {
        names.iter().any(|name| self.is_tag(id, name))
    }

    fn name(&self, id: i64) -> &'t str {
        match self.real(id) {
            Some(real) => self.dom.raw_tag_name(real)
                .or_else(|| self.dom.tag(real).map(|tag| tag.tag_name())).unwrap_or(""),
            None => self.node(id).map_or("", |node| node.tag.as_str()),
        }
    }

    /// Shadow containers are no elements of the page.
    fn is_element(&self, id: i64) -> bool {
        match self.real(id) {
            Some(real) => self.dom.tag(real).is_some() && !self.dom.is_shadow_root(real),
            None => self.node(id).is_some_and(|node| !node.tag.starts_with('#')
                && node.attrs.iter().all(|(name, _)| name != super::element::components::SHADOW)),
        }
    }

    fn parent(&self, id: i64) -> Option<i64> {
        self.container(id).filter(|&parent| self.is_element(parent))
    }

    /// The outermost element of a document. Only documents made by scripts
    /// have a node of their own.
    fn is_root(&self, id: i64) -> bool {
        match self.container(id).and_then(|parent| self.node(parent)) {
            Some(parent) => parent.tag == "#document",
            None => self.is_tag(id, "html") && self.parent(id).is_none(),
        }
    }

    /// The parent, whether or not it is an element.
    fn container(&self, id: i64) -> Option<i64> {
        let parent = self.live.then(|| self.bridge?.element_wrappers.get(&id)).flatten()
            .map(|handle| handle.get_property("parentNode"))
            .filter(|link| !link.is_undefined())
            .map(|link| super::element::extract_node_id_pub(&link));
        match (parent, self.real(id)) {
            (Some(parent), _) => Some(parent),
            (None, Some(real)) => self.dom.nodes[real].parent.map(|parent| parent as i64),
            (None, None) => self.node(id)?.parent_id,
        }
    }

    /// Child elements in document order, until `each` returns false.
    fn children(&self, id: i64, mut each: impl FnMut(i64) -> bool) {
        if self.live {
            let nodes = self.bridge.and_then(|bridge| bridge.element_wrappers.get(&id))
                .map(|handle| handle.get_property("childNodes"));
            if let Some(super::JsValue::Array(nodes)) = nodes {
                for child in nodes.borrow().elements.values() {
                    let child = super::element::extract_node_id_pub(child);
                    if self.is_element(child) && !each(child) {
                        return;
                    }
                }
                return;
            }
        }
        if let Some(real) = self.real(id) {
            for &child in &self.dom.nodes[real].children {
                if self.is_element(child as i64) && !each(child as i64) {
                    return;
                }
            }
        } else if let Some(node) = self.node(id) {
            for &child in &node.child_ids {
                if self.is_element(child) && !each(child) {
                    return;
                }
            }
        }
    }

    /// The element among its siblings, in order. Fragments have no node of
    /// their own; their children are connected by links only.
    fn siblings(&self, id: i64, mut each: impl FnMut(i64) -> bool) {
        if let Some(parent) = self.parent(id) {
            return self.children(parent, each);
        }
        let step = |id: i64, link: &str| {
            let next = self.bridge?.element_wrappers.get(&id)?.get_property(link);
            next.is_object().then(|| super::element::extract_node_id_pub(&next)).filter(|&id| self.is_element(id))
        };
        let mut first = id;
        for _ in 0..4096 {
            let Some(before) = step(first, "previousElementSibling") else { break };
            first = before;
        }
        let mut at = Some(first);
        while let Some(id) = at {
            if !each(id) {
                return;
            }
            at = step(id, "nextElementSibling");
        }
    }

    /// Preceding siblings, nearest first.
    fn preceding(&self, id: i64) -> Vec<i64> {
        let mut found = Vec::new();
        self.siblings(id, |sibling| {
            let before = !self.same(sibling, id);
            if before { found.push(sibling); }
            before
        });
        found.reverse();
        found
    }

    fn previous(&self, id: i64) -> Option<i64> {
        if self.live || self.real(id).is_none() {
            return self.preceding(id).first().copied();
        }
        let node = id as usize;
        let siblings = &self.dom.nodes[self.dom.nodes[node].parent?].children;
        let at = siblings.iter().position(|&child| child == node)?;
        siblings[..at].iter().rev().map(|&child| child as i64).find(|&child| self.is_element(child))
    }

    fn position(&self, id: i64, nth: &Nth, of: Option<&Selector>, scope: i64) -> Option<u32> {
        let parent = self.parent(id);
        if parent.is_none() || of.is_some() || nth.of_type || self.live || self.real(id).is_none() {
            let (mut before, mut after, mut found) = (0u32, 0u32, false);
            self.siblings(id, |child| {
                let own = self.same(child, id);
                found |= own;
                if own || (!nth.of_type || self.name(child).eq_ignore_ascii_case(self.name(id)))
                    && of.map_or(true, |of| of.matches_in(self, child, scope))
                {
                    before += u32::from(!found);
                    after += u32::from(found && !own);
                }
                true
            });
            return (found || parent.is_none()).then_some(1 + if nth.from_end { after } else { before });
        }
        let node = id as usize;
        let children = &self.dom.nodes[parent? as usize].children;
        let element = |&id: &usize| self.is_element(id as i64);
        if children.len() <= 16 {
            let ids = children.iter().copied().filter(element);
            let at = if nth.from_end { ids.rev().position(|id| id == node) } else { ids.into_iter().position(|id| id == node) };
            return at.map(|at| at as u32 + 1);
        }
        let mut positions = self.query.positions.borrow_mut();
        if positions.is_empty() {
            positions.resize(self.dom.nodes.len(), [0; 2]);
        }
        if positions[node][0] == 0 {
            let mut count = 0;
            for id in children.iter().copied().filter(element) {
                count += 1;
                positions[id][0] = count;
            }
            for &id in children {
                positions[id][1] = count;
            }
        }
        let [n, count] = positions[node];
        (n > 0).then(|| if nth.from_end { count - n + 1 } else { n })
    }

    fn chain(&self, parts: &[SelectorPart<'_>], id: i64, scope: i64) -> Outcome {
        let Some((part, left)) = parts.split_last() else { return Outcome::Completely };
        if !part.compound.iter().all(|test| self.compound(test, id, scope)) {
            return Outcome::Local;
        }
        if left.is_empty() {
            return Outcome::Match;
        }
        match part.combinator.unwrap_or(Combinator::Descendant) {
            Combinator::Descendant => {
                let mut at = id;
                while let Some(parent) = self.parent(at) {
                    let found = self.chain(left, parent, scope);
                    if matches!(found, Outcome::Match | Outcome::Completely) {
                        return found;
                    }
                    at = parent;
                }
                Outcome::Completely
            }
            Combinator::Child => self.parent(id)
                .map_or(Outcome::Siblings, |parent| self.chain(left, parent, scope)),
            Combinator::Adjacent => self.previous(id)
                .map_or(Outcome::Siblings, |before| self.chain(left, before, scope)),
            Combinator::General => {
                for before in self.preceding(id) {
                    let found = self.chain(left, before, scope);
                    if found != Outcome::Local {
                        return found;
                    }
                }
                Outcome::Siblings
            }
        }
    }

    fn compound(&self, test: &CompoundPart<'_>, id: i64, scope: i64) -> bool {
        match test {
            CompoundPart::Universal => true,
            CompoundPart::Tag(name) => self.is_tag(id, name),
            CompoundPart::Id(value) => self.attr(id, "id") == Some(&**value),
            CompoundPart::Class(class) => self.attr(id, "class")
                .is_some_and(|value| value.split_ascii_whitespace().any(|c| c == &**class)),
            CompoundPart::Attr(test) => self.any_attr(id, |name, value| test.matches(name, value)),
            CompoundPart::Scope => self.same(id, scope),
            CompoundPart::Position(nth, of) => {
                of.as_ref().map_or(true, |of| of.matches_in(self, id, scope))
                    && self.position(id, nth, of.as_ref(), scope).is_some_and(|at| nth.matches(at))
            }
            CompoundPart::List(inner, negated) => inner.matches_in(self, id, scope) != *negated,
            CompoundPart::Has(inner) => self.has_relative(inner, id),
            CompoundPart::Lang(ranges) => {
                crate::css::language_matches(ranges, core::iter::successors(Some(id), |&node| self.parent(node))
                    .filter_map(|node| self.attr(node, "lang")))
            }
            CompoundPart::State(state) => self.state(*state, id),
        }
    }

    /// `:has()`: some descendant or following sibling matches, anchored here.
    fn has_relative(&self, inner: &Selector<'_>, anchor: i64) -> bool {
        inner.0.iter().any(|parts| {
            let beside = matches!(parts.get(1).and_then(|part| part.combinator),
                Some(Combinator::Adjacent | Combinator::General));
            let mut pending = Vec::new();
            if beside {
                let mut after = false;
                self.siblings(anchor, |child| {
                    if after { pending.push(child); }
                    after |= self.same(child, anchor);
                    true
                });
            } else {
                self.children(anchor, |child| { pending.push(child); true });
            }
            pending.reverse();
            while let Some(id) = pending.pop() {
                if self.chain(parts, id, anchor) == Outcome::Match {
                    return true;
                }
                let from = pending.len();
                self.children(id, |child| { pending.push(child); true });
                pending[from..].reverse();
            }
            false
        })
    }

    fn input_type(&self, id: i64) -> &'t str {
        self.attr(id, "type").unwrap_or("text")
    }

    fn typed(&self, id: i64, kinds: &[&str]) -> bool {
        self.is_tag(id, "input") && kinds.iter().any(|kind| self.input_type(id).eq_ignore_ascii_case(kind))
    }

    /// HTML 4.10.18.5: own attribute, optgroup, or a disabled fieldset
    /// unless the control sits in that fieldset's first legend.
    fn disabled(&self, id: i64) -> bool {
        if !self.one_of(id, &["button", "input", "select", "textarea", "fieldset", "option", "optgroup"]) {
            return false;
        }
        if self.has(id, "disabled") {
            return true;
        }
        if self.is_tag(id, "optgroup") {
            return false;
        }
        if self.is_tag(id, "option") {
            return self.parent(id).is_some_and(|parent| self.is_tag(parent, "optgroup") && self.has(parent, "disabled"));
        }
        let mut at = id;
        while let Some(parent) = self.parent(at) {
            if self.is_tag(parent, "fieldset") && self.has(parent, "disabled") {
                let mut legend = None;
                self.children(parent, |child| {
                    if self.is_tag(child, "legend") { legend = Some(child); }
                    legend.is_none()
                });
                if !legend.is_some_and(|legend| self.same(legend, at)) {
                    return true;
                }
            }
            at = parent;
        }
        false
    }

    fn selected(&self, id: i64) -> bool {
        if self.has(id, "selected") {
            return true;
        }
        let Some(mut select) = self.parent(id) else { return false };
        if self.is_tag(select, "optgroup") {
            let Some(parent) = self.parent(select) else { return false };
            select = parent;
        }
        if !self.is_tag(select, "select") || self.has(select, "multiple") || self.has(select, crate::dom::SELECT_EMPTY)
            || self.attr(select, "size").and_then(|size| size.trim().parse::<u32>().ok()).is_some_and(|size| size > 1)
        {
            return false;
        }
        // A drop-down without a choice shows its first enabled option.
        let (mut first, mut chosen) = (None, false);
        let mut visit = |option: i64| if self.is_tag(option, "option") {
            chosen |= self.has(option, "selected");
            if first.is_none() && !self.disabled(option) { first = Some(option); }
        };
        self.children(select, |child| {
            if self.is_tag(child, "optgroup") {
                self.children(child, |option| { visit(option); true });
            } else {
                visit(child);
            }
            true
        });
        !chosen && first.is_some_and(|first| self.same(first, id))
    }

    fn editable(&self, id: i64) -> bool {
        const PLAIN: [&str; 11] = ["hidden", "range", "color", "checkbox", "radio", "file", "submit",
            "image", "reset", "button", "\0"];
        if self.is_tag(id, "textarea") || self.is_tag(id, "input") && !self.typed(id, &PLAIN) {
            return !self.has(id, "readonly") && !self.disabled(id);
        }
        let mut at = Some(id);
        while let Some(node) = at {
            if let Some(value) = self.attr(node, "contenteditable") {
                if !value.eq_ignore_ascii_case("inherit") {
                    return !value.eq_ignore_ascii_case("false");
                }
            }
            at = self.parent(node);
        }
        false
    }

    fn is_empty(&self, id: i64) -> bool {
        let live = if self.live { self.bridge.and_then(|b| b.element_wrappers.get(&id)) } else { None };
        if let Some(super::JsValue::Array(nodes)) = live.map(|handle| handle.get_property("childNodes")) {
            return nodes.borrow().elements.values().all(|child| {
                let id = super::element::extract_node_id_pub(child);
                !self.is_element(id) && match self.real(id) {
                    Some(real) => self.blank(real),
                    None => self.node(id).map_or(true, |node| node.tag != "#text" || node.text_content.is_empty()),
                }
            });
        }
        match self.real(id) {
            Some(real) => self.dom.nodes[real].children.iter().all(|&child| self.blank(child)),
            None => self.node(id).map_or(true, |node| node.text_content.is_empty() && node.child_ids.iter().all(|&child| {
                self.node(child).is_some_and(|node| node.tag == "#comment" || node.tag == "#text" && node.text_content.is_empty())
            })),
        }
    }

    /// Comments, empty text and shadow roots do not fill an element.
    fn blank(&self, node: usize) -> bool {
        match &self.dom.nodes[node].node_type {
            NodeType::Comment(_) => true,
            NodeType::Text(text) => text.is_empty(),
            NodeType::Element { .. } => self.dom.is_shadow_root(node),
        }
    }

    fn state(&self, state: State, id: i64) -> bool {
        const FIELDS: [&str; 3] = ["input", "select", "textarea"];
        match state {
            State::Never => false,
            State::Root => self.is_root(id),
            State::Empty => self.is_empty(id),
            State::Link => self.one_of(id, &["a", "area"]) && self.has(id, "href"),
            State::Checked => if self.is_tag(id, "option") { self.selected(id) } else {
                self.typed(id, &["checkbox", "radio"]) && self.has(id, "checked")
            },
            State::Disabled => self.disabled(id),
            State::Enabled => self.one_of(id, &["button", "input", "select", "textarea", "fieldset", "option", "optgroup"])
                && !self.disabled(id),
            State::Required => self.one_of(id, &FIELDS) && self.has(id, "required"),
            State::Optional => self.one_of(id, &FIELDS) && !self.has(id, "required"),
            State::ReadWrite => self.editable(id),
            State::ReadOnly => !self.editable(id),
            State::PlaceholderShown => self.one_of(id, &["input", "textarea"]) && self.has(id, "placeholder")
                && match self.attr(id, "value") {
                    Some(value) => value.is_empty(),
                    None => !self.is_tag(id, "textarea") || self.is_empty(id),
                },
            State::Defined => !self.name(id).contains('-') || self.has(id, crate::dom::DEFINED),
            State::Focus => self.query.focus.is_some_and(|focus| self.same(focus, id)),
            State::FocusWithin => {
                let mut at = self.query.focus;
                while let Some(node) = at {
                    if self.same(node, id) {
                        return true;
                    }
                    at = self.parent(node);
                }
                false
            }
            State::Modal => self.real(id).is_some_and(|real| self.dom.is_modal(real)),
            State::PopoverOpen => self.has(id, crate::dom::POPOVER),
            State::Indeterminate => self.is_tag(id, "progress") && !self.has(id, "value")
                || self.typed(id, &["checkbox"]) && self.has(id, "indeterminate"),
            State::Default => self.is_tag(id, "option") && self.has(id, "selected")
                || self.typed(id, &["checkbox", "radio"]) && self.has(id, "checked"),
            State::Valid | State::Invalid | State::InRange | State::OutOfRange => {
                if matches!(state, State::Valid | State::Invalid)
                    && (self.live || !self.query.pending.attributes.is_empty())
                {
                    if self.is_tag(id, "select") && !self.has(id, "multiple") {
                        return self.select_valid(id) == (state == State::Valid);
                    }
                    if self.one_of(id, &["form", "fieldset"]) {
                        return self.form_valid(id) == (state == State::Valid);
                    }
                }
                let Some(real) = self.real(id) else { return false };
                let field = |id: usize| matches!(self.dom.tag(id), Some(Tag::Input | Tag::Select | Tag::Textarea));
                if field(real) {
                    let result = crate::dom::validate_with_attrs(self.dom, real, |key| self.attr(id, key));
                    let outside = result.range_underflow || result.range_overflow;
                    return match state {
                        State::Valid => result.is_valid(),
                        State::Invalid => !result.is_valid(),
                        State::InRange => self.dom.tag(real) == Some(Tag::Input) && !outside,
                        _ => outside,
                    };
                }
                if !matches!(state, State::Valid | State::Invalid) || !self.one_of(id, &["form", "fieldset"]) {
                    return false;
                }
                let valid = tree_order(self.dom, real, false)
                    .filter(|&id| field(id)).all(|id| crate::dom::validate_form_control(self.dom, id).is_valid());
                valid == (state == State::Valid)
            }
        }
    }
}

/// Conditions that depend on the element rather than on its markup.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum State {
    Root,
    Empty,
    Link,
    Checked,
    Disabled,
    Enabled,
    Required,
    Optional,
    ReadOnly,
    ReadWrite,
    PlaceholderShown,
    Defined,
    Focus,
    FocusWithin,
    Modal,
    PopoverOpen,
    Indeterminate,
    Default,
    Valid,
    Invalid,
    InRange,
    OutOfRange,
    /// Understood, but no element is ever in this state here.
    Never,
}

/// Style sheets and scripts agree on the state of committed elements.
pub(crate) fn in_state(dom: &Dom, node: usize, state: State) -> bool {
    let query = Query::default();
    Tree { dom, bridge: None, query: &query, live: false }.state(state, node as i64)
}

fn state_named(name: &str) -> Option<State> {
    Some(match name {
        "root" => State::Root,
        "empty" => State::Empty,
        "link" | "any-link" | "-webkit-any-link" => State::Link,
        "checked" => State::Checked,
        "disabled" => State::Disabled,
        "enabled" => State::Enabled,
        "required" => State::Required,
        "optional" => State::Optional,
        "read-only" => State::ReadOnly,
        "read-write" => State::ReadWrite,
        "placeholder-shown" => State::PlaceholderShown,
        "defined" => State::Defined,
        "focus" | "focus-visible" => State::Focus,
        "focus-within" => State::FocusWithin,
        "modal" => State::Modal,
        "popover-open" => State::PopoverOpen,
        "indeterminate" => State::Indeterminate,
        "default" => State::Default,
        "valid" => State::Valid,
        "invalid" => State::Invalid,
        "in-range" => State::InRange,
        "out-of-range" => State::OutOfRange,
        _ if names::is_idle_state(name) => State::Never,
        _ => return None,
    })
}

/// A name that leads to the elements a query can find.
pub(super) enum Key<'a> {
    Id(&'a str),
    Class(&'a str),
    /// An attribute with exactly this value.
    Attribute(&'a str, &'a str),
    /// The name of the element itself.
    Tag(&'a str),
}

impl Key<'_> {
    /// The committed nodes with this name. Changes that wait for a commit
    /// are not among them.
    pub(super) fn nodes(&self, dom: &Dom) -> Vec<usize> {
        match self {
            Self::Id(id) => dom.nodes_with_id(id),
            Self::Class(class) => dom.nodes_with_class(class),
            Self::Attribute(name, value) => dom.nodes_with(name, value),
            Self::Tag(name) => dom.nodes_with_tag(name),
        }
    }

    /// At most that many nodes have this name.
    pub(super) fn count(&self, dom: &Dom) -> usize {
        match self {
            Self::Id(name) | Self::Class(name) => dom.count_called(name),
            Self::Attribute(name, value) => dom.count_with(name, value),
            Self::Tag(name) => dom.count_tag(name),
        }
    }

    pub(super) fn is_on(&self, node: &super::VirtualNode) -> bool {
        if let Self::Tag(tag) = self {
            return node.tag.eq_ignore_ascii_case(tag);
        }
        node.attrs.iter().any(|(name, value)| match self {
            Self::Id(id) => name.eq_ignore_ascii_case("id") && value == id,
            Self::Class(class) => name.eq_ignore_ascii_case("class")
                && value.split_ascii_whitespace().any(|own| own == *class),
            Self::Attribute(known, wanted) => name.eq_ignore_ascii_case(known) && value == wanted,
            Self::Tag(_) => false,
        })
    }
}

/// Compiled groups of a selector list. Nested lists in :not(), :is() and
/// :has() are parsed once, even on large documents. No groups at all means
/// that the text is not a valid selector.
pub(super) struct Selector<'a>(Vec<Vec<SelectorPart<'a>>>);

impl<'a> Selector<'a> {
    pub(super) fn new(selector: &'a str) -> Self {
        Self::compile(selector, 0, false).unwrap_or(Self(Vec::new()))
    }

    pub(super) fn is_valid(&self) -> bool {
        !self.0.is_empty()
    }

    /// What a match must have, one name for each group. None if a group does
    /// not end with an ID or a class.
    pub(super) fn keys(&self) -> Option<Vec<Key<'_>>> {
        self.0.iter().map(|group| {
            let own = &group.last()?.compound;
            let id = own.iter().find_map(|part| match part {
                CompoundPart::Id(id) => Some(Key::Id(id)),
                _ => None,
            });
            id.or_else(|| own.iter().find_map(|part| match part {
                CompoundPart::Class(class) => Some(Key::Class(class)),
                _ => None,
            })).or_else(|| own.iter().find_map(|part| match part {
                CompoundPart::Attr(test) if matches!(test.op, AttrOp::Exact) && !test.insensitive
                    && Dom::can_look_up(&test.name) =>
                    Some(Key::Attribute(&test.name, &test.value)),
                _ => None,
            })).or_else(|| own.iter().find_map(|part| match part {
                CompoundPart::Tag(tag) => Some(Key::Tag(tag)),
                _ => None,
            }))
        }).collect()
    }

    fn compile(selector: &'a str, depth: u8, relative: bool) -> Option<Self> {
        let mut groups = Vec::new();
        for group in split_groups(selector) {
            groups.push(parse_selector(group, depth, relative)?);
        }
        Some(Self(groups))
    }

    /// :is() and :where() skip what they do not understand.
    fn forgiving(selector: &'a str, depth: u8) -> Self {
        Self(split_groups(selector).into_iter().filter_map(|group| parse_selector(group, depth, false)).collect())
    }

    /// Match a node in its live position, committed or still detached.
    pub(super) fn matches_live(&self, bridge: &super::DomBridge, id: i64, query: &Query) -> bool {
        let live = query.pending.moved || bridge.resolve_node_id(id).is_none();
        let tree = Tree { dom: bridge.dom(), bridge: Some(bridge), query, live };
        tree.is_element(id) && self.matches_in(&tree, id, query.scope)
    }

    pub(super) fn matches(&self, dom: &Dom, node: usize, query: &Query) -> bool {
        let tree = Tree { dom, bridge: None, query, live: false };
        node < dom.nodes.len() && dom.tag(node).is_some() && self.matches_in(&tree, node as i64, query.scope)
    }

    fn matches_in(&self, tree: &Tree<'_>, id: i64, scope: i64) -> bool {
        self.0.iter().any(|parts| tree.chain(parts, id, scope) == Outcome::Match)
    }
}

/// A scoped query starts at the receiver's children. Document queries
/// include every connected element.
pub(super) fn query_nodes(
    dom: &Dom,
    root: Option<usize>,
    sel: &str,
    all: bool,
    by_id: bool,
) -> Vec<usize> {
    let selector = (!by_id).then(|| Selector::new(sel));
    if selector.as_ref().is_some_and(|selector| !selector.is_valid()) {
        return Vec::new();
    }
    let limit = if all { usize::MAX } else { 1 };
    let query = Query { scope: root.unwrap_or(0) as i64, ..Query::default() };
    let test = |id: usize| match &selector {
        Some(selector) => selector.matches(dom, id, &query),
        None => dom.attr(id, "id") == Some(sel),
    };
    let keys = || match &selector {
        Some(selector) => selector.keys(),
        None => Some(alloc::vec![Key::Id(sel)]),
    };
    match root {
        Some(root) => find_below(dom, root, keys, test, limit),
        None => find_along(dom, 0, keys(), &[], test).take(limit).collect(),
    }
}

/// Whether following the keys is less work than a walk through the tree. A
/// page that makes its lists anew all the time leaves thousands of nodes with
/// the same class behind.
fn is_shorter(dom: &Dom, root: usize, keys: &[Key<'_>]) -> bool {
    let count: usize = keys.iter().map(|key| key.count(dom)).sum();
    // A walk soon comes to the first element of a frequent kind.
    count <= 32 || !keys.iter().any(|key| matches!(key, Key::Tag(_))) && tree_order(dom, root, false).nth(4 * count).is_some()
}

/// The matching nodes in tree order, the root among them. `keys` lead to all
/// of them except for those in `more`.
pub(super) fn find_along<'a>(
    dom: &'a Dom,
    root: usize,
    keys: Option<Vec<Key<'_>>>,
    more: &[usize],
    test: impl Fn(usize) -> bool + 'a,
) -> impl Iterator<Item = usize> + 'a {
    let branches = keys.filter(|keys| root < dom.nodes.len() && is_shorter(dom, root, keys)).map(|keys| {
        let nodes = keys.iter().flat_map(|key| key.nodes(dom));
        Branches::new(dom, root, nodes.chain(more.iter().copied()))
    });
    tree_order_along(dom, root, false, branches).filter(move |&id| test(id))
}

/// The matching nodes below the root. Most searches below an element see a
/// few nodes, while its classes may be all over the page.
pub(super) fn find_below<'k>(
    dom: &Dom,
    root: usize,
    keys: impl FnOnce() -> Option<Vec<Key<'k>>>,
    test: impl Fn(usize) -> bool,
    limit: usize,
) -> Vec<usize> {
    const FEW: usize = 64;
    let mut found = Vec::new();
    for (count, id) in tree_order(dom, root, false).skip(1).enumerate() {
        if count == FEW {
            if let Some(keys) = keys() {
                return find_along(dom, root, Some(keys), &[], |id| id != root && test(id)).take(limit).collect();
            }
            return found.into_iter()
                .chain(tree_order(dom, root, false).skip(1 + FEW).filter(|&id| test(id)))
                .take(limit).collect();
        }
        if test(id) {
            found.push(id);
            if found.len() == limit {
                break;
            }
        }
    }
    found
}

pub fn find_first(dom: &Dom, selector: &str) -> Option<usize> {
    query_nodes(dom, None, selector, false, false).into_iter().next()
}

pub fn find_all(dom: &Dom, selector: &str) -> Vec<usize> {
    query_nodes(dom, None, selector, true, false)
}

#[cfg(test)]
pub fn matches_selector(dom: &Dom, node_id: usize, selector: &str) -> bool {
    Selector::new(selector).matches(dom, node_id, &Query { scope: node_id as i64, ..Query::default() })
}

// ---------------------------------------------------------------------------
// Selector parser
// ---------------------------------------------------------------------------

/// Bytes of the escape sequence at `at`: a backslash with one character, or
/// with up to six hexadecimal digits and a space that ends them.
fn escape_len(text: &str, at: usize) -> usize {
    let rest = &text[at + 1..];
    let digits = rest.bytes().take(6).take_while(u8::is_ascii_hexdigit).count();
    if digits > 0 {
        return 1 + digits + usize::from(rest.as_bytes().get(digits).is_some_and(u8::is_ascii_whitespace));
    }
    1 + rest.chars().next().map_or(0, char::len_utf8)
}

fn unescape(text: &str) -> Cow<'_, str> {
    if !text.contains('\\') {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        if c != '\\' {
            out.push(c);
            at += c.len_utf8();
            continue;
        }
        let end = at + escape_len(text, at);
        let body = &text[at + 1..end];
        if body.as_bytes().first().is_some_and(u8::is_ascii_hexdigit) {
            let code = u32::from_str_radix(body.trim_end(), 16).unwrap_or(0);
            out.push(char::from_u32(code).filter(|&c| c != '\0').unwrap_or('\u{FFFD}'));
        } else {
            out.push_str(body);
        }
        at = end;
    }
    Cow::Owned(out)
}

/// The CSS identifier at `at` and where it ends.
fn ident(text: &str, at: usize) -> Option<(Cow<'_, str>, usize)> {
    let bytes = text.as_bytes();
    let mut end = at;
    while let Some(&b) = bytes.get(end) {
        end += match b {
            b'\\' if end + 1 < bytes.len() => escape_len(text, end),
            b'-' | b'_' | 0x80.. => 1,
            b if b.is_ascii_alphanumeric() => 1,
            _ => break,
        };
    }
    let raw = text.get(at..end)?;
    let first = raw.strip_prefix('-').unwrap_or(raw);
    if first.is_empty() || first.as_bytes()[0].is_ascii_digit() {
        return None;
    }
    Some((unescape(raw), end))
}

/// Find the first delimiter outside attribute values and pseudo-class
/// arguments. Delimiters are ASCII, so every returned offset is a UTF-8 boundary.
fn boundary(text: &str, stop: impl Fn(u8) -> bool) -> usize {
    let bytes = text.as_bytes();
    let mut depth = 0usize;
    let mut quote = None;
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        if b == b'\\' {
            i += escape_len(text, i);
            continue;
        }
        if let Some(q) = quote {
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
        i += 1;
    }
    text.len()
}

fn split_groups(mut text: &str) -> Vec<&str> {
    let mut groups = Vec::new();
    loop {
        let n = boundary(text, |b| b == b',');
        groups.push(text[..n].trim());
        match text.get(n + 1..) {
            Some(rest) => text = rest,
            None => return groups,
        }
    }
}

/// None if the text is not a complex selector. Relative selectors, as in
/// :has(), are anchored by a leading :scope.
fn parse_selector(mut sel: &str, depth: u8, relative: bool) -> Option<Vec<SelectorPart<'_>>> {
    fn combinator(sel: &mut &str) -> Option<Combinator> {
        let op = match sel.as_bytes().first()? {
            b'>' => Combinator::Child,
            b'+' => Combinator::Adjacent,
            b'~' => Combinator::General,
            _ => return Some(Combinator::Descendant),
        };
        *sel = sel[1..].trim_start();
        Some(op)
    }
    let mut parts = Vec::new();
    let mut before = None;
    if relative {
        parts.push(SelectorPart { combinator: None, compound: alloc::vec![CompoundPart::Scope] });
        before = combinator(&mut sel);
    }
    loop {
        let n = boundary(sel, |b| b.is_ascii_whitespace() || matches!(b, b'>' | b'+' | b'~'));
        if n == 0 {
            return None;
        }
        let (compound, ended) = tokenize_compound(&sel[..n], depth)?;
        parts.push(SelectorPart { combinator: before, compound });
        sel = sel[n..].trim_start();
        before = combinator(&mut sel);
        if before.is_none() {
            return Some(parts);
        }
        // Nothing stands below a pseudo-element.
        if ended {
            return None;
        }
    }
}

/// Parse once for both the committed DOM and pending JS-created nodes.
struct AttributeTest<'a> {
    name: Cow<'a, str>,
    op: AttrOp,
    value: Cow<'a, str>,
    insensitive: bool,
}

/// Attribute values that HTML compares without regard to case in selectors.
const CASELESS: [&str; 18] = ["align", "charset", "checked", "dir", "disabled", "enctype", "hreflang", "http-equiv",
    "lang", "media", "method", "multiple", "readonly", "rel", "scope", "selected", "shape", "type"];

impl<'a> AttributeTest<'a> {
    fn parse(inner: &'a str) -> Option<Self> {
        let inner = inner.trim();
        // Attributes in HTML documents have no namespace.
        let inner = inner.strip_prefix("*|").or_else(|| inner.strip_prefix('|')).unwrap_or(inner);
        let (name, end) = ident(inner, 0)?;
        let rest = inner[end..].trim_start();
        if rest.is_empty() {
            return Some(Self { name, op: AttrOp::Exists, value: Cow::Borrowed(""), insensitive: false });
        }
        let (op, len) = match rest.as_bytes() {
            [b'=', ..] => (AttrOp::Exact, 1),
            [b'*', b'=', ..] => (AttrOp::Substring, 2),
            [b'^', b'=', ..] => (AttrOp::Prefix, 2),
            [b'$', b'=', ..] => (AttrOp::Suffix, 2),
            [b'~', b'=', ..] => (AttrOp::Contains, 2),
            [b'|', b'=', ..] => (AttrOp::DashMatch, 2),
            _ => return None,
        };
        let rest = rest[len..].trim_start();
        let (value, flag) = match rest.as_bytes().first()? {
            &quote @ (b'"' | b'\'') => {
                let bytes = rest.as_bytes();
                let mut end = 1;
                while end < bytes.len() && bytes[end] != quote {
                    end += if bytes[end] == b'\\' { escape_len(rest, end) } else { 1 };
                }
                let end = end.min(bytes.len());
                (unescape(&rest[1..end]), rest.get(end + 1..).unwrap_or(""))
            }
            _ => {
                let (value, end) = ident(rest, 0)?;
                (value, &rest[end..])
            }
        };
        let insensitive = match flag.trim() {
            "" => CASELESS.iter().any(|known| known.eq_ignore_ascii_case(&name)),
            "i" | "I" => true,
            "s" | "S" => false,
            _ => return None,
        };
        Some(Self { name, op, value, insensitive })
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
            AttrOp::Substring if !self.insensitive => actual.contains(&*self.value),
            AttrOp::Substring => bytes.windows(expected.len()).any(eq),
        }
    }
}

/// Sub-parts of a compound selector.
enum CompoundPart<'a> {
    Universal,
    Tag(Cow<'a, str>),
    Id(Cow<'a, str>),
    Class(Cow<'a, str>),
    Attr(AttributeTest<'a>),
    Scope,
    List(Selector<'a>, bool),
    Has(Selector<'a>),
    Position(Nth, Option<Selector<'a>>),
    Lang(Vec<String>),
    State(State),
}

/// Tokenize a compound selector like `div.cls#id[href]` into parts.
/// Also tells whether they end in a pseudo-element.
fn tokenize_compound(s: &str, depth: u8) -> Option<(Vec<CompoundPart<'_>>, bool)> {
    let mut parts = Vec::new();
    let bytes = s.as_bytes();
    let mut i = match bytes {
        [b'*', b'|', ..] => 2,
        [b'|', ..] => 1,
        _ => 0,
    };
    if bytes.get(i) == Some(&b'*') {
        i += 1;
        parts.push(CompoundPart::Universal);
    } else if let Some((name, end)) = ident(s, i) {
        i = end;
        parts.push(CompoundPart::Tag(name));
    } else if i > 0 {
        return None;
    }
    // The pseudo-element that the rest is about.
    let mut inside: Option<String> = None;
    while let Some(&b) = bytes.get(i) {
        i += 1;
        if inside.is_some() && b != b':' {
            return None;
        }
        match b {
            // Outside of a nested rule this is the same as `:scope`.
            b'&' => parts.push(CompoundPart::Scope),
            b'#' | b'.' => {
                let (name, end) = ident(s, i)?;
                i = end;
                parts.push(if b == b'#' { CompoundPart::Id(name) } else { CompoundPart::Class(name) });
            }
            b'[' => {
                let end = i + boundary(&s[i..], |b| b == b']');
                parts.push(CompoundPart::Attr(AttributeTest::parse(&s[i..end])?));
                i = end + 1;
            }
            b':' => {
                let element = bytes.get(i) == Some(&b':');
                let (name, end) = ident(s, i + usize::from(element))?;
                let name = name.to_ascii_lowercase();
                i = end;
                let argument = (bytes.get(i) == Some(&b'(')).then(|| {
                    let start = i + 1;
                    let end = start + boundary(&s[start..], |b| b == b')');
                    i = end + 1;
                    s[start..end].trim()
                });
                if inside.as_deref().is_some_and(|before| !names::may_follow(before, element, &name)) {
                    return None;
                }
                if element {
                    // Lists of other selectors take elements only.
                    if depth > 0 || !names::is_element(&name, argument.is_some()) {
                        return None;
                    }
                    parts.push(CompoundPart::State(State::Never));
                    inside = Some(name);
                } else {
                    parts.extend(pseudo_class(&name, argument, depth)?);
                }
            }
            _ => return None,
        }
    }
    (!parts.is_empty()).then_some((parts, inside.is_some()))
}

fn pseudo_class<'a>(name: &str, argument: Option<&'a str>, depth: u8) -> Option<Vec<CompoundPart<'a>>> {
    let place = |from_end, of_type| CompoundPart::Position(Nth { a: 0, b: 1, from_end, of_type }, None);
    let Some(argument) = argument else {
        return Some(match name {
            "scope" => alloc::vec![CompoundPart::Scope],
            "first-child" | "last-child" => alloc::vec![place(name == "last-child", false)],
            "first-of-type" | "last-of-type" => alloc::vec![place(name == "last-of-type", true)],
            "only-child" => alloc::vec![place(false, false), place(true, false)],
            "only-of-type" => alloc::vec![place(false, true), place(true, true)],
            _ => alloc::vec![CompoundPart::State(state_named(name)?)],
        });
    };
    if argument.is_empty() && !matches!(name, "is" | "where") || depth >= 16 {
        return None;
    }
    let part = match name {
        "not" => CompoundPart::List(Selector::compile(argument, depth + 1, false)?, true),
        "is" | "where" | "-webkit-any" => CompoundPart::List(Selector::forgiving(argument, depth + 1), false),
        "has" => CompoundPart::Has(Selector::compile(argument, depth + 1, true)?),
        "lang" => CompoundPart::Lang(crate::css::language_ranges(argument)),
        _ if names::is_idle_function(name) => CompoundPart::State(State::Never),
        "nth-child" | "nth-last-child" => {
            // An+B may be followed by "of" and a selector list.
            let lower = argument.to_ascii_lowercase();
            let of = lower.match_indices("of").map(|(at, _)| at).find(|&at| {
                at > 0 && lower.as_bytes()[at - 1].is_ascii_whitespace()
                    && lower.as_bytes().get(at + 2).is_some_and(|b| b.is_ascii_whitespace() || matches!(b, b'.' | b'#' | b'[' | b':' | b'*'))
            });
            let list = match of {
                Some(at) => Some(Selector::compile(&argument[at + 2..], depth + 1, false)?),
                None => None,
            };
            CompoundPart::Position(Nth::parse(name, &argument[..of.unwrap_or(argument.len())])?, list)
        }
        _ => CompoundPart::Position(Nth::parse(name, argument)?, None),
    };
    Some(alloc::vec![part])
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
    fn states_relations_and_errors_follow_the_selectors_standard() {
        let dom = crate::html::parse(r#"<body><form id=f><fieldset disabled><legend><input id=l></legend><input id=i0></fieldset>
            <input type=checkbox id=c checked><input id=t required placeholder=x><select id=s><option id=o1>1<option id=o2>2</select>
            <button id=b disabled>x</button></form><div id=e><!-- --></div>
            <div id=p><span id=s1>a</span><b id=b1>b</b><span id=s2><i id=i1>c</i></span><a id="a:1" href=x>l</a></div>"#);
        let ids = |selector: &str| -> Vec<&str> {
            find_all(&dom, selector).into_iter().filter_map(|id| dom.attr(id, "id")).collect()
        };
        for (selector, expected) in [
            (":checked", "c,o1"), ("input:disabled", "i0"), ("input:enabled", "l,c,t"), (":required", "t"),
            (":placeholder-shown", "t"), ("div:empty", "e"), (":any-link", "a:1"), ("div:has(> span > i)", "p"),
            ("#p :has(> i)", "s2"), ("span:has(+ b)", "s1"), ("div:not(:has(i))", "e"),
            ("#p > :nth-child(2 of span)", "s2"), ("#p span:nth-of-type(2)", "s2"), ("#p > :only-of-type", "b1,a:1"),
            ("#a\\:1", "a:1"), ("#\\61 \\:1", "a:1"), ("[id='a:1']", "a:1"), ("[type=CHECKBOX]", "c"), ("*|div", "e,p"),
            ("#p:is(:unknown, div)", "p"), ("b ~ span i", "i1"), (".x::before", ""),
        ] {
            assert_eq!(ids(selector).join(","), expected, "{selector}");
        }
        for selector in ["", " ", "[", "a,,b", "a,", "div >", "#1", "p:visible", "div:eq(0)", "a[href=#x]", ":not()", "a:nth-child(x)", "$a"] {
            assert!(!super::Selector::new(selector).is_valid(), "{selector}");
        }
        assert_eq!(ids("section b, form > fieldset input:not([id=l])"), ["i0"]);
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

#[cfg(test)]
#[test]
fn the_index_finds_what_a_walk_finds() {
    let mut seed = 7u32;
    let mut random = move |below: usize| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        (seed >> 16) as usize % below
    };
    let names = ["a", "b", "c", "a b", "c  a", "b\tc", ""];
    let selectors = [".a", "#b", ".a.b", ".a .b", ".c > .a, #a", "div.c", ".a:not(.b)", ".b, span", ":is(.a, .b)", "#c.a",
        "[data-x=a]", "[DATA-X='']", ".a [data-x=b], #a", "div[data-y=a]", "[title=a], [data-y=b]", "[data-x=a i]", "[data-x^=a]",
        "[id=b]", "[name=a]", "[class='a b']", "[data-x=c]:not([title=a])", "[value=a]", "[title=b] > [data-x=a]",
        "span", "MARK", "x-own", "base", "mark, x-own", "div > mark", "x-own[data-x=a], #b", "img:not(.a)", "unknown"];
    let mut dom = Dom::new();
    for _ in 0..4 {
        dom.add_node(NodeType::Element { tag: Tag::Div, attrs: Vec::new() }, None);
    }
    for round in 0..3000 {
        let node = random(dom.nodes.len());
        match random(8) {
            0 => {
                let tag = [Tag::Div, Tag::Span, Tag::Template][random(3)];
                let name = ["class", "data-x", "Data-Y"][random(3)];
                let attrs = alloc::vec![crate::dom::Attr { name: name.into(), value: names[random(7)].into() }];
                dom.add_node(NodeType::Element { tag, attrs }, Some(node));
            }
            // Rare elements, some with a name of their own. A node can also
            // become another element.
            7 if round % 4 == 0 && node > 3 => {
                let (tag, own) = [(Tag::Mark, None), (Tag::Unknown, Some("x-own")), (Tag::Img, Some("image")), (Tag::Div, None)][random(4)];
                let attrs = own.map(|name| crate::dom::Attr { name: "\0".into(), value: name.into() }).into_iter().collect();
                if random(2) == 0 {
                    dom.set_node_type(node, NodeType::Element { tag, attrs });
                } else {
                    dom.add_node(NodeType::Element { tag, attrs }, Some(node));
                }
            }
            1 => dom.set_attr(node, "class", names[random(7)]),
            2 => dom.set_attr(node, "id", names[random(3)]),
            3 => dom.remove_attr(node, ["id", "class", "data-x", "title"][random(4)]),
            4 | 5 => dom.set_attr(node, ["data-x", "data-y", "title", "name"][random(4)], names[random(7)]),
            6 => if let NodeType::Element { attrs, .. } = &mut dom.get_mut(node).node_type {
                // Like the form controls.
                attrs.retain(|own| own.name != "value");
                attrs.push(crate::dom::Attr { name: "value".into(), value: names[random(7)].into() });
            },
            _ => {}
        }
        if round % 3 != 0 {
            continue;
        }
        let text = selectors[random(selectors.len())];
        let root = (random(2) == 0).then(|| random(dom.nodes.len()));
        let (selector, query) = (Selector::new(text), Query { scope: root.unwrap_or(0) as i64, ..Query::default() });
        let expected: Vec<usize> = tree_order(&dom, root.unwrap_or(0), false)
            .skip(usize::from(root.is_some()))
            .filter(|&id| selector.matches(&dom, id, &query)).collect();
        assert_eq!(query_nodes(&dom, root, text, true, false), expected, "{text} below {root:?}");
        assert_eq!(query_nodes(&dom, root, text, false, false), expected[..expected.len().min(1)]);
    }
}

#[cfg(test)]
#[test]
fn elements_left_behind_do_not_get_in_the_way() {
    let mut dom = Dom::new();
    let element = |class: &str| {
        let attr = crate::dom::Attr { name: "class".into(), value: class.into() };
        crate::dom::NodeType::Element { tag: Tag::Div, attrs: [attr].into_iter().collect() }
    };
    let root = dom.add_node(element("root"), None);
    let mut old: Vec<usize> = Vec::new();
    for round in 0..40 {
        for id in old.drain(..) {
            dom.nodes[id].parent = None;
        }
        dom.nodes[root].children.clear();
        for item in 0..50 {
            let id = dom.add_node(element(if item % 7 == 0 { "item odd" } else { "item" }), Some(root));
            old.push(id);
        }
        assert_eq!(query_nodes(&dom, None, ".item", true, false), old, "{round}");
        let odd: Vec<usize> = old.iter().copied().step_by(7).collect();
        assert_eq!(query_nodes(&dom, Some(root), ".odd", true, false), odd);
        assert_eq!(dom.count_called("odd"), 8 * (round + 1));
    }
}
