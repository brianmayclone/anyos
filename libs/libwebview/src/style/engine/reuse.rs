// SPDX-License-Identifier: MIT
// Reuse of the previous cascade for elements whose inputs did not change.
//
// A selector looks at an element, its ancestors and the preceding siblings
// of both. Each node therefore gets a fingerprint of everything selectors
// and presentational hints read from it. A changed class, ID or attribute
// restyles the node, and of its descendants and following siblings those that
// a selector with this name further up can match, see `Invalidation`. The
// selectors that look elsewhere, such as :has(), are evaluated in every pass
// and restyle a node only if one of them changed its answer.

#[derive(Clone, Default)]
pub struct StyleReuse {
    prepared: Option<alloc::sync::Arc<PreparedStylesheets>>,
    viewport: (i32, i32),
    state: SelectorState,
    scopes: Vec<RuleScope>,
    /// Shadow roots with style sheets and their hosts.
    hosts: BTreeMap<NodeId, NodeId>,
    prints: Vec<Fingerprint>,
    /// What each node itself contributes to `prints`.
    basis: Vec<Fingerprint>,
    seen: crate::nodes::Seen,
    /// Where the elements are that `:has()` looks for.
    holders: Option<alloc::sync::Arc<Holders>>,
    tokens: Vec<Tokens>,
    /// Nodes without anything the `distant_index` asks for.
    near: Vec<bool>,
    /// The same for the `forms_index`.
    formless: Vec<bool>,
    /// What each node answered as an anchor.
    anchored: Vec<u64>,
    styles: alloc::sync::Arc<Vec<ComputedStyle>>,
    flags: Vec<u32>,
    custom: Vec<Variables>,
    /// The custom properties the rules of each node refer to.
    uses: Vec<u64>,
    /// Inline styles define custom properties by others. The style sheets
    /// alone do not tell what depends on what.
    inline_definitions: bool,
    pseudo: Option<PseudoStyles>,
    root_font: FontSize,
    containers: Containers,
    /// The width of 100vw.
    unit_width: i32,
    /// Elements whose generated content has lengths in `ch` or `lh`.
    measured: BTreeSet<NodeId>,
    /// Which fonts the line heights come from.
    fonts: u64,
    /// Number of the last pass, never zero after one.
    pass: u64,
    /// Entries the last pass replaced, unless it started from nothing.
    replaced: Option<Vec<(NodeId, ComputedStyle)>>,
    /// Line heights followed other fonts, which `replaced` does not tell.
    other_lines: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Fingerprint {
    /// What selectors see of this node itself.
    own: u64,
    /// The parent and attributes that may concern all descendants.
    wide: u64,
    /// The position among the siblings, and whether there is any content.
    place: u64,
    /// The inline style and the slot only take effect through this node's
    /// own style.
    inline: u64,
    /// Which selectors matched because of nodes elsewhere in the tree.
    distant: u64,
    /// The same for the state of forms.
    forms: u64,
    /// The same because of what is inside or beside the node.
    inner: u64,
}

/// What selectors can name of a node.
#[derive(Clone, Default)]
struct Tokens {
    /// Classes, ID and attributes, each with a hash of its value, in order.
    names: Vec<(u64, u64)>,
    /// For the selectors that look for a part of it.
    class: Option<alloc::boxed::Box<str>>,
}

fn tokens(dom: &Dom, id: NodeId) -> Tokens {
    let NodeType::Element { tag, attrs } = &dom.nodes[id].node_type else { return Tokens::default() };
    let mut found = Vec::with_capacity(attrs.len() * 2 + 1);
    let mut class = None;
    found.push((mix(BY_TAG, *tag as u64), 0));
    for attr in attrs {
        if attr.name.eq_ignore_ascii_case("id") {
            found.push((mix_text(BY_ID, &attr.value), 0));
        } else if attr.name.eq_ignore_ascii_case("class") {
            found.extend(attr.value.split_ascii_whitespace().map(|class| (mix_text(BY_CLASS, class), 0)));
            class = Some(attr.value.as_str().into());
        }
        found.push((mix_folded(BY_PRESENCE, &attr.name), 0));
        found.push((mix_folded(BY_ATTRIBUTE, &attr.name), mix_text(0, &attr.value)));
    }
    found.sort_unstable();
    found.dedup();
    Tokens { names: found, class }
}

/// Whether an attribute only acts through the selectors that name it. Others
/// have a meaning of their own, for some of them in the whole subtree.
fn acts_by_name(dom: &Dom, id: NodeId, name: &str) -> bool {
    matches!(name, "class" | "id" | "role" | "title" | "tabindex" | "alt" | "src" | "srcset"
        | "hidden" | "href" | "target" | "rel" | "\0defined")
        || name.starts_with("data-") || name.starts_with("aria-")
        || !matches!(name, "dir" | "lang") && !name.starts_with('\0')
            && dom.raw_tag_name(id).is_some_and(|tag| tag.contains('-'))
}

/// The elements concerned by the changes above and before them. None are all.
type Concerned = Option<alloc::rc::Rc<Vec<u64>>>;

fn also(set: &Concerned, keys: impl Iterator<Item = u64>) -> Concerned {
    let known = set.as_ref()?;
    let mut more: Vec<u64> = keys.filter(|key| known.binary_search(key).is_err()).collect();
    if more.contains(&0) {
        return None;
    }
    if more.is_empty() {
        return Some(alloc::rc::Rc::clone(known));
    }
    more.extend_from_slice(known);
    more.sort_unstable();
    more.dedup();
    Some(alloc::rc::Rc::new(more))
}

/// What this pass has to do for each node.
struct ReusePlan {
    /// The previous results are valid wherever `restyle` is not set.
    usable: bool,
    restyle: Vec<bool>,
    /// The style may differ from the previous one, so children must check.
    changed: Vec<bool>,
    /// A container changed for the whole subtree.
    subtree: Vec<bool>,
    /// Custom properties that changed for the subtree.
    variables: Vec<u64>,
    prints: Vec<Fingerprint>,
    tokens: Vec<Tokens>,
    near: Vec<bool>,
    formless: Vec<bool>,
    /// What each node answered as an anchor.
    anchored: Vec<u64>,
}

fn mix(hash: u64, value: u64) -> u64 {
    (hash ^ value).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29)
}

fn mix_text(mut hash: u64, text: &str) -> u64 {
    let mut chunks = text.as_bytes().chunks_exact(8);
    for chunk in &mut chunks {
        hash = mix(hash, u64::from_le_bytes(chunk.try_into().unwrap()));
    }
    let mut tail = [0u8; 8];
    tail[..chunks.remainder().len()].copy_from_slice(chunks.remainder());
    mix(mix(hash, u64::from_le_bytes(tail)), text.len() as u64)
}

fn fingerprint(dom: &Dom, id: NodeId, features: &AttrRecalcFeatures) -> Fingerprint {
    let node = &dom.nodes[id];
    let mut own = 0x51;
    let mut wide = mix(0x51, node.parent.map_or(u64::MAX, |parent| parent as u64));
    let mut inline = 0;
    match &node.node_type {
        NodeType::Element { tag, attrs } => {
            own = mix(own, 1 + *tag as u64);
            for attr in attrs {
                let name = attr.name.as_str();
                if eq_ignore_ascii_case(name, "style") {
                    inline = mix_text(mix(inline, 7), &attr.value);
                    for (at, test) in features.style_tests.iter().enumerate() {
                        if attribute_matches(test, Some(&attr.value)) {
                            wide = mix(wide, 0x5e00 + at as u64);
                        }
                    }
                    continue;
                }
                // Frameworks toggle many attributes that no rule refers to.
                if (name.starts_with("aria-") || name.starts_with("data-"))
                    && *tag != Tag::Img
                    && name != "data-collapse-target"
                    && !name.bytes().any(|b| b.is_ascii_uppercase())
                    && !features.attr_names.contains(name)
                {
                    continue;
                }
                own = mix_text(mix_text(own, name), &attr.value);
                if !acts_by_name(dom, id, name) {
                    wide = mix_text(mix_text(wide, name), &attr.value);
                }
            }
        }
        NodeType::Text(_) => own = mix(own, u64::MAX),
        NodeType::Comment(_) => own = mix(own, u64::MAX - 1),
    }
    if dom.modal_dialogs.contains(&id) {
        wide = mix(wide, 3);
    }
    if dom.is_closed_details_content(id) {
        wide = mix(wide, 5);
    }
    // Controls in the first legend stay enabled.
    if dom.tag(id) == Some(Tag::Legend) && node.parent.is_some_and(|parent| {
        dom.nodes[parent].children.iter().find(|&&child| dom.tag(child) == Some(Tag::Legend)) == Some(&id)
    }) {
        wide = mix(wide, 11);
    }
    // The parent's child list decides :empty here and the position of each
    // child in `place_children`. A textarea also reads its own text.
    let textarea = matches!(node.node_type, NodeType::Element { tag: Tag::Textarea, .. });
    let mut empty = true;
    for &child in &node.children {
        match dom.nodes.get(child).map(|n| &n.node_type) {
            Some(NodeType::Text(text)) => {
                empty &= text.is_empty();
                if textarea {
                    own = mix_text(own, text);
                }
            }
            Some(NodeType::Element { .. }) if !dom.is_shadow_root(child) => empty = false,
            _ => {}
        }
    }
    Fingerprint { own, wide, place: empty as u64, inline, distant: 0, forms: 0, inner: 0 }
}

/// Add what sibling selectors can see of each child's position. Everything
/// about earlier siblings follows from the chain of previous elements.
fn place_children(dom: &Dom, parent: NodeId, features: &AttrRecalcFeatures, prints: &mut [Fingerprint]) {
    let mut next: Option<(NodeId, u64)> = None;
    let mut behind = 0u64;
    // Last element of each type with the number of its type from the end.
    let mut types: Vec<(NodeId, u64)> = Vec::new();
    // An added element must not concern siblings that no rule can tell from
    // their old position. Otherwise every item restyles the whole list.
    let reach = features.reverse.max(1);
    let mut place = |child: NodeId, previous: Option<NodeId>, behind: u64, of_type: u64| {
        let print = &mut prints[child].place;
        *print = mix(*print, previous.map_or(u64::MAX, |id| id as u64));
        *print = mix(mix(*print, behind.min(reach)), of_type);
    };
    for &child in dom.nodes[parent].children.iter().rev() {
        if child >= dom.nodes.len() || dom.nodes[child].parent != Some(parent) || !dom.counts_as_child(child) {
            continue;
        }
        let mut of_type = 0;
        if features.reverse_of_type != 0 {
            match types.iter_mut().find(|(other, _)| same_type(dom, *other, child)) {
                Some((_, count)) => {
                    *count += 1;
                    of_type = (*count).min(features.reverse_of_type);
                }
                None => types.push((child, 0)),
            }
        }
        if let Some((next, of_type)) = next.replace((child, of_type)) {
            place(next, Some(child), behind, of_type);
            behind += 1;
        }
    }
    if let Some((first, of_type)) = next {
        place(first, None, behind, of_type);
    }
}

fn has_form_state(tag: Tag) -> bool {
    matches!(tag, Tag::Form | Tag::Fieldset | Tag::Input | Tag::Select | Tag::Textarea | Tag::Button
        | Tag::Option | Tag::Progress | Tag::Unknown)
}

fn distant_matches(
    dom: &Dom,
    id: NodeId,
    prepared: &PreparedStylesheets,
    index: &RuleIndex,
    scopes: &[RuleScope],
    context: &SelectorContext,
    named: bool,
    candidates: &mut Vec<usize>,
) -> u64 {
    let NodeType::Element { tag, attrs } = &dom.nodes[id].node_type else {
        return 0;
    };
    context.candidates(dom, id, index, scopes, named, candidates);
    let mut hash = 0;
    for &key in candidates.iter() {
        let item = index.selectors[key];
        let selector = &prepared.rules[item.rule].0.selectors[item.branch];
        // Of all elements, `:invalid` alone still concerns only a few.
        if leaf_simple(selector).is_some_and(|leaf| leaf.pseudo_classes.iter().any(is_form_state)) && !has_form_state(*tag) {
            continue;
        }
        if context.matches_scoped(selector, dom, id, scopes[item.rule], true) {
            // Shared rules keep their address while either sheet list lives.
            hash = mix(hash, selector as *const Selector as u64);
        }
    }
    hash
}

/// Rules that joined or left the cascade since the last pass. The remaining
/// rules kept their relative order, so they still produce the same result.
struct SheetDelta<'a> {
    added: [RuleIndex; 2],
    added_rules: Vec<(&'a Rule, usize)>,
    added_scopes: Vec<RuleScope>,
    removed: [RuleIndex; 2],
    removed_scopes: Vec<RuleScope>,
    /// Hosts of the trees that lost rules. The document may no longer tell.
    removed_hosts: BTreeSet<NodeId>,
    /// The shadow trees these rules belong to. None if some apply elsewhere.
    trees: Option<BTreeSet<NodeId>>,
}

/// The rules of several sheets with an index for elements and one for their
/// generated parts.
#[derive(Default)]
struct SheetGroup<'a> {
    indexes: [RuleIndex; 2],
    rules: Vec<(&'a Rule, usize)>,
    scopes: Vec<RuleScope>,
}

impl<'a> SheetGroup<'a> {
    fn push(&mut self, sheets: &'a PreparedStylesheets, run: &SheetRun, scopes: &[RuleScope]) {
        let Some(&scope) = scopes.get(run.start).filter(|scope| **scope != RuleScope::Inactive) else { return };
        let first = self.rules.len();
        self.indexes[0].append(&run.parts.main, first);
        self.indexes[1].append(&run.parts.pseudo, first);
        let range = run.start..run.start + run.parts.rules.len();
        self.rules.extend(range.map(|at| (&sheets.rules[at].0, at)));
        self.scopes.resize(self.rules.len(), scope);
    }

    fn finish(&mut self) {
        self.indexes.iter_mut().for_each(RuleIndex::finish);
    }
}

impl<'a> SheetDelta<'a> {
    /// None if the sheets differ in a way that concerns every element.
    fn new(
        old: &'a PreparedStylesheets,
        old_scopes: &[RuleScope],
        old_hosts: &BTreeMap<NodeId, NodeId>,
        new: &'a PreparedStylesheets,
        new_scopes: &[RuleScope],
    ) -> Option<Self> {
        if old.has_utility_css != new.has_utility_css
            || old.layer_count != new.layer_count
            || old.rules.len() != old_scopes.len()
        {
            return None;
        }
        let same_layers = old.layer_order == new.layer_order;
        let mut added = SheetGroup::default();
        let mut removed = SheetGroup::default();
        // The old sheets are still alive, so equal addresses mean one sheet.
        let key = |run: &SheetRun| (run.owner, alloc::sync::Arc::as_ptr(&run.parts) as usize);
        let mut positions = BTreeMap::new();
        if !core::ptr::eq(old, new) {
            positions.extend(old.runs.iter().enumerate().map(|(at, run)| (key(run), at)));
        }
        let mut cursor = 0;
        for run in &new.runs {
            let previous = if old.runs.get(cursor).is_some_and(|old| key(old) == key(run)) {
                Some(cursor)
            } else {
                positions.get(&key(run)).copied().filter(|&previous| previous >= cursor)
            };
            if let Some(previous) = previous {
                for run in &old.runs[cursor..previous] {
                    removed.push(old, run, old_scopes);
                }
                cursor = previous + 1;
                let before = &old.runs[previous];
                if old_scopes.get(before.start) == new_scopes.get(run.start)
                    && (same_layers || run.parts.rules.iter().all(|rule| rule.layer_name.is_none()))
                {
                    continue;
                }
                removed.push(old, before, old_scopes);
            }
            added.push(new, run, new_scopes);
        }
        for run in &old.runs[cursor..] {
            removed.push(old, run, old_scopes);
        }
        added.finish();
        removed.finish();
        let trees = added.scopes.iter().chain(&removed.scopes).map(|scope| match scope {
            RuleScope::Shadow(root) => Some(*root),
            _ => None,
        }).collect();
        Some(Self {
            trees,
            added: added.indexes,
            added_rules: added.rules,
            added_scopes: added.scopes,
            removed: removed.indexes,
            removed_hosts: removed.scopes.iter().filter_map(|scope| match scope {
                RuleScope::Shadow(root) => old_hosts.get(root).copied(),
                _ => None,
            }).collect(),
            removed_scopes: removed.scopes,
        })
    }

    /// The same rules as before.
    fn is_empty(&self) -> bool {
        self.added_scopes.is_empty() && self.removed_scopes.is_empty()
    }

    fn affects(
        &self,
        dom: &Dom,
        id: NodeId,
        context: &SelectorContext,
        candidates: &mut Vec<usize>,
    ) -> bool {
        let NodeType::Element { tag, attrs } = &dom.nodes[id].node_type else {
            return false;
        };
        // `:host` and `::slotted()` reach the host and what is in its slots.
        let near = |id: Option<NodeId>| id.is_some_and(|id| self.removed_hosts.contains(&id));
        if !self.removed_hosts.is_empty() {
            let mut slotted = context.slots.slot(id);
            if near(Some(id)) || near(dom.nodes[id].parent) {
                return true;
            }
            while let Some(slot) = slotted {
                if near(dom.nodes[slot].parent) {
                    return true;
                }
                slotted = context.slots.slot(slot);
            }
        }
        if self.trees.as_ref().is_some_and(|trees| trees.is_empty() || !context.within_reach(dom, id, trees)) {
            return false;
        }
        for index in &self.removed {
            if !index.selectors.is_empty() {
                context.candidates(dom, id, index, &self.removed_scopes, true, candidates);
                if !candidates.is_empty() {
                    return true;
                }
            }
        }
        for (pseudo, index) in self.added.iter().enumerate() {
            if index.selectors.is_empty() {
                continue;
            }
            context.candidates(dom, id, index, &self.added_scopes, true, candidates);
            if candidates.iter().any(|&key| {
                let item = index.selectors[key];
                let selector = &self.added_rules[item.rule].0.selectors[item.branch];
                context.matches_scoped(selector, dom, id, self.added_scopes[item.rule], pseudo == 1)
            }) {
                return true;
            }
        }
        false
    }
}

impl StyleReuse {
    /// Replace `var()` by the values the last pass found for a node. None if
    /// one of them has neither a value nor a fallback.
    pub(crate) fn resolve_variables(&self, dom: &Dom, node: NodeId, text: &str) -> Option<String> {
        dom.nodes.get(node)?;
        let own = self.custom.get(node).map_or(&[][..], |own| own);
        resolve_nested_vars(text, dom, node, own, &self.custom)
    }

    /// Custom properties of each node after the last pass.
    pub(crate) fn variables(&self) -> &[Variables] {
        &self.custom
    }

    pub fn clear(&mut self) {
        // Numbers of earlier passes must not become valid again.
        *self = Self { pass: self.pass, ..Self::default() };
    }

    /// Number of the last pass and the previous styles of the nodes it
    /// changed. None if it did not build on the pass before.
    pub fn last_pass(&self) -> (u64, Option<&[(NodeId, ComputedStyle)]>) {
        (self.pass, self.replaced.as_deref().filter(|_| !self.other_lines))
    }

    /// The same without what other fonts did to the height of lines. That is
    /// no reason for a transition.
    pub fn replaced(&self) -> Option<&[(NodeId, ComputedStyle)]> {
        self.replaced.as_deref()
    }

    /// Whether these are the styles the next pass wants to build on.
    pub fn holds(&self, styles: &alloc::sync::Arc<Vec<ComputedStyle>>) -> bool {
        !styles.is_empty() && alloc::sync::Arc::ptr_eq(&self.styles, styles)
    }

    /// Fonts have changed since the last pass, and line heights with them.
    pub fn misses_fonts(&self) -> bool {
        !self.styles.is_empty() && self.fonts != crate::font_generation()
    }

    /// The complete previous styles, if the pass did not build on them.
    pub fn previous(&self) -> alloc::sync::Arc<Vec<ComputedStyle>> {
        alloc::sync::Arc::clone(&self.styles)
    }

    /// The caller shares the finished styles with its own caches.
    pub fn keep(&mut self, styles: &alloc::sync::Arc<Vec<ComputedStyle>>) {
        self.styles = alloc::sync::Arc::clone(styles);
    }

    /// Bring `basis` up to date. A node also tells about its parent and about
    /// its children: the first and the last level around a changed node have
    /// to be looked at again, and the places of all siblings there. Returns the
    /// changed nodes, None if they are unknown.
    fn look(&mut self, dom: &Dom, features: &AttrRecalcFeatures, same_features: bool) -> Option<Vec<NodeId>> {
        let count = dom.nodes.len();
        let all = self.seen.update(dom);
        let Some(changed) = all.as_ref().filter(|changed| same_features && changed.len() * 4 < count) else {
            self.basis.clear();
            self.basis.extend((0..count).map(|id| fingerprint(dom, id, features)));
            for id in 0..count {
                place_children(dom, id, features, &mut self.basis);
            }
            return all;
        };
        self.basis.resize(count, Fingerprint::default());
        let mut lists = Vec::with_capacity(changed.len() * 3);
        let mut again = changed.clone();
        for &id in changed {
            let parent = dom.nodes[id].parent;
            again.extend(parent);
            lists.extend([Some(id), parent, parent.and_then(|parent| dom.nodes[parent].parent)].into_iter().flatten());
        }
        lists.sort_unstable();
        lists.dedup();
        for &list in &lists {
            again.extend(dom.nodes[list].children.iter().copied().filter(|&child| child < count));
        }
        again.sort_unstable();
        again.dedup();
        for id in again {
            self.basis[id] = fingerprint(dom, id, features);
        }
        for list in lists {
            place_children(dom, list, features, &mut self.basis);
        }
        all
    }

    fn plan(
        &mut self,
        dom: &Dom,
        prepared: &PreparedStylesheets,
        viewport: (i32, i32),
        state: &SelectorState,
        scopes: &[RuleScope],
        context: &SelectorContext,
    ) -> ReusePlan {
        let count = dom.nodes.len();
        let features = &prepared.attr_features;
        let mut candidates = Vec::new();
        let same_sheets = self.prepared.as_deref().is_some_and(|old| core::ptr::eq(old, prepared));
        let modified = self.look(dom, features, same_sheets);
        if !features.within.is_empty() {
            let known = self.holders.take().filter(|known| known.asked == Holders::in_order(&features.within));
            let holders = match (known, &modified) {
                (Some(mut known), Some(modified)) => {
                    if !modified.is_empty() {
                        alloc::sync::Arc::make_mut(&mut known).update(dom, modified);
                    }
                    known
                }
                _ => alloc::sync::Arc::new(Holders::new(dom, &features.within)),
            };
            self.holders = Some(alloc::sync::Arc::clone(&holders));
            let _ = context.inside.set(Inside::new(holders));
        } else {
            self.holders = None;
        }
        let mut prints = self.basis.clone();
        for (slot, nodes) in context.slots.assigned() {
            // A node in a slot inherits from there.
            for &id in nodes {
                prints[id].inline = mix(prints[id].inline, slot as u64);
            }
        }
        let mut old_tokens = core::mem::take(&mut self.tokens);
        old_tokens.resize_with(count, Tokens::default);
        // Those of the last pass only differ where the node does.
        let mut new_tokens = BTreeMap::new();
        for id in 0..count {
            if self.prints.get(id).is_none_or(|old| old.own != prints[id].own) {
                new_tokens.insert(id, tokens(dom, id));
            }
        }
        let mut near = vec![true; count];
        let (distant, forms) = (&prepared.distant_index, &prepared.forms_index);
        let general = !distant.wildcard.is_empty() || !distant.outside.is_empty() || !distant.parts.is_empty();
        let mut asked = true;
        let mut anchored = core::mem::take(&mut self.anchored);
        let same_sheets = same_sheets && self.near.len() == self.prints.len();
        // Another sheet does not matter as long as it brings none of these.
        let same = |index: fn(&PreparedStylesheets) -> &RuleIndex| same_sheets && self.scopes == scopes
            || self.near.len() == self.prints.len() && self.prepared.as_deref().is_some_and(|old| {
                same_selectors((old, index(old), &self.scopes), (prepared, index(prepared), scopes))
            });
        let same_distant = same(|sheets| &sheets.distant_index);
        // Nodes that are certainly the same as in the last pass.
        let mut still = vec![modified.is_some(); count];
        for &id in modified.iter().flatten() {
            still[id] = false;
        }
        let moved = |id: NodeId| self.prints.get(id).is_none_or(|old| old.wide != self.basis[id].wide);
        let inner = &prepared.inner_index;
        // Those whose answers have to be looked up again.
        let mut again = Vec::new();
        if !inner.selectors.is_empty() {
            again = match &modified {
                Some(modified) if self.state == *state && same(|sheets| &sheets.inner_index) => {
                    around(dom, modified, prepared.inner_beside, moved)
                }
                _ => vec![true; count],
            };
            for id in 0..count {
                match self.prints.get(id) {
                    Some(old) if !again[id] => prints[id].inner = old.inner,
                    _ => prints[id].inner = distant_matches(dom, id, prepared, inner, scopes, context, true, &mut candidates),
                }
            }
        }
        if !distant.selectors.is_empty() {
            // The answer of a `:has()` only changes with an element that has
            // one of the names it asks for, or that had one before.
            let within = &prepared.invalidation.within;
            let named = |tokens: &Tokens| tokens.names.iter().any(|token| within.binary_search(&token.0).is_ok());
            let concerns = |id: NodeId| {
                named(&old_tokens[id]) || new_tokens.get(&id).is_some_and(named)
            };
            let any_place = within.binary_search(&ANY_PLACE).is_ok();
            let settled = modified.as_deref().filter(|_| same_distant && self.state == *state);
            asked = prepared.anchors.update(&mut anchored, settled, dom, scopes, context, moved);
            asked |= !same_distant || self.state != *state || within.first() == Some(&0)
                || (0..count).any(|id| {
                    let Some(old) = self.prints.get(id) else { return any_place || concerns(id) };
                    let new = &prints[id];
                    if any_place && (old.wide, old.place) != (new.wide, new.place) {
                        return true;
                    }
                    if old.wide == new.wide {
                        return (old.own != new.own || old.place != new.place) && concerns(id);
                    }
                    // Moved, along with all that is inside.
                    let mut open = vec![id];
                    while let Some(id) = open.pop() {
                        if concerns(id) {
                            return true;
                        }
                        open.extend(dom.nodes[id].children.iter().copied().filter(|&child| child < count));
                    }
                    false
                });
            for id in 0..count {
                let old = self.prints.get(id);
                let known = self.near[..].get(id) == Some(&true)
                    && (same_sheets && old.is_some_and(|old| old.own == prints[id].own) || same_distant && still[id]);
                near[id] = known || !distant.concerns(dom, id, &mut candidates);
                if !asked {
                    prints[id].distant = old.map_or(0, |old| old.distant);
                } else if !near[id] || general {
                    prints[id].distant = distant_matches(dom, id, prepared, distant, scopes, context, !near[id], &mut candidates);
                }
            }
        }
        let mut formless = vec![true; count];
        if !forms.selectors.is_empty() {
            let general = !forms.wildcard.is_empty() || !forms.outside.is_empty() || !forms.parts.is_empty();
            for id in 0..count {
                let known = same_sheets && self.formless.get(id) == Some(&true) && self.prints[id].own == prints[id].own;
                formless[id] = known || !forms.concerns(dom, id, &mut candidates);
                if general || !formless[id] {
                    prints[id].forms = distant_matches(dom, id, prepared, forms, scopes, context, !formless[id], &mut candidates);
                }
            }
        }
        let mut plan = ReusePlan {
            usable: false,
            restyle: vec![true; count],
            changed: vec![false; count],
            subtree: vec![false; count],
            variables: vec![0; count],
            prints,
            tokens: Vec::new(),
            near,
            formless,
            anchored,
        };
        let known = self.styles.len();
        let usable = self.viewport == viewport
            && self.prepared.as_ref().is_some_and(|old| old.registered == prepared.registered)
            && self.state == *state
            && known != 0
            && [self.prints.len(), self.flags.len(), self.custom.len(), self.uses.len()]
                .iter()
                .all(|&len| len == known)
            && self.pseudo.as_ref().is_some_and(|p| p.before.len() == known);
        let delta = self
            .prepared
            .as_deref()
            .filter(|_| usable)
            .and_then(|old| SheetDelta::new(old, &self.scopes, &self.hosts, prepared, scopes));
        let Some(delta) = delta else {
            for (id, tokens) in new_tokens {
                old_tokens[id] = tokens;
            }
            plan.tokens = old_tokens;
            return plan;
        };
        plan.usable = true;
        // Branches without any change need no visit, unless a change around
        // them or another rule concerns them.
        let mut touched = vec![!delta.is_empty(); count];
        for id in 0..count {
            let altered = self.prints.get(id) != Some(&plan.prints[id]);
            plan.restyle[id] = altered;
            let mut at = altered.then_some(id);
            while let Some(id) = at.filter(|&id| !touched[id]) {
                touched[id] = true;
                at = dom.nodes[id].parent.filter(|&parent| parent < count);
            }
        }
        let rules = &prepared.invalidation;
        // What the change of a node means for those at one place around it.
        let spread = |id: NodeId, set: &Concerned, place: u8| -> Concerned {
            let new = plan.prints[id];
            let Some(old) = self.prints.get(id) else {
                return also(set, rules.counting(place));
            };
            let mut set = set.clone();
            if old.wide != new.wide || old.place != new.place {
                set = also(&set, rules.counting(place));
            }
            if let Some(now) = new_tokens.get(&id) {
                set = also(&set, rules.renamed(&old_tokens[id], now, place).into_iter());
            }
            set
        };
        let nobody: Concerned = Some(Default::default());
        // Each node with those concerned in its subtree, itself included, and
        // those concerned only among its siblings.
        let mut stack: Vec<(NodeId, Concerned, Concerned)> = (0..count)
            .filter(|&id| dom.nodes[id].parent.is_none())
            .map(|id| (id, nobody.clone(), nobody.clone()))
            .collect();
        let mut keys = Vec::new();
        while let Some((id, concerned, beside)) = stack.pop() {
            let old = self.prints.get(id).copied();
            let new = plan.prints[id];
            // A new or moved node has other ancestors, and so have all below.
            let anew = old.is_none_or(|old| old.wide != new.wide);
            let named = match (&concerned, &beside, &dom.nodes[id].node_type) {
                (Some(set), Some(beside), NodeType::Element { tag, attrs }) if !set.is_empty() || !beside.is_empty() => {
                    element_keys(*tag, attrs, &mut keys);
                    keys.iter().any(|key| set.binary_search(key).is_ok() || beside.binary_search(key).is_ok())
                }
                (Some(_), Some(_), _) => false,
                _ => true,
            };
            plan.restyle[id] = anew || named || old != Some(new)
                || delta.affects(dom, id, context, &mut candidates);
            let (mut below, mut beside) = if anew { (None, None) } else {
                (spread(id, &concerned, BELOW), spread(id, &nobody, CHILD))
            };
            for &child in &dom.nodes[id].children {
                if child >= count || dom.nodes[child].parent != Some(id) {
                    continue;
                }
                let quiet = |set: &Concerned| set.as_ref().is_some_and(|set| set.is_empty());
                if touched[child] || !quiet(&below) || !quiet(&beside) {
                    stack.push((child, below.clone(), beside.clone()));
                }
                if self.prints.get(child) != Some(&plan.prints[child]) {
                    below = spread(child, &below, BELOW_BESIDE);
                    beside = spread(child, &beside, BESIDE);
                }
            }
        }
        for id in (0..again.len()).filter(|&id| plan.restyle[id] && !again[id]) {
            // The rest of these selectors may have altered the answers for these.
            plan.prints[id].inner = distant_matches(dom, id, prepared, inner, scopes, context, true, &mut candidates);
        }
        if !asked {
            // Other changes may have altered the answers for these.
            for id in (0..count).filter(|&id| plan.restyle[id] && (general || !plan.near[id])) {
                plan.prints[id].distant = distant_matches(dom, id, prepared, distant, scopes, context, !plan.near[id], &mut candidates);
            }
        }
        for (id, tokens) in new_tokens {
            old_tokens[id] = tokens;
        }
        plan.tokens = old_tokens;
        plan
    }
}

impl ReusePlan {
    /// Note what a new style means for the nodes below.
    fn settle(
        &mut self,
        id: NodeId,
        known: usize,
        style: &ComputedStyle,
        styles: &[ComputedStyle],
        same_flags: bool,
        changed_variables: impl FnOnce() -> u64,
        inline_definitions: bool,
    ) {
        let same_style = id < known && same_flags && styles[id] == *style;
        self.changed[id] = !same_style;
        // Everything below a new node is new to its place as well.
        if self.usable && id < known {
            self.variables[id] |= match changed_variables() {
                0 => 0,
                _ if inline_definitions => u64::MAX,
                bits => bits,
            };
        }
        self.subtree[id] |= !same_style && [style, &styles[id]].iter().any(|style| {
            matches!(style.container_type, ContainerTypeVal::InlineSize | ContainerTypeVal::Size)
        });
    }
}

/// Nodes that look alike to all rules, below parents that do as well. Lists
/// repeat the same few elements hundreds of times. Their styles are equal.
struct Twins {
    /// The first node of its kind for each node, by default the node itself.
    stands_for: Vec<NodeId>,
    /// By the parent and everything the style depends on.
    known: BTreeMap<(NodeId, u64), NodeId>,
    /// The sheets of each shadow tree, by its root and by its host. Instances
    /// of a component have the same.
    sheets: BTreeMap<NodeId, u64>,
}

impl Twins {
    fn new(dom: &Dom, prepared: &PreparedStylesheets, scopes: &[RuleScope]) -> Self {
        let mut sheets = BTreeMap::new();
        for run in &prepared.runs {
            let Some(&RuleScope::Shadow(root)) = scopes.get(run.start) else { continue };
            let sheet = alloc::sync::Arc::as_ptr(&run.parts) as usize as u64;
            for node in [Some(root), dom.nodes[root].parent].into_iter().flatten() {
                let hash = sheets.entry(node).or_insert(0x51);
                *hash = mix(*hash, sheet);
            }
        }
        Self { stands_for: (0..dom.nodes.len()).collect(), known: BTreeMap::new(), sheets }
    }

    /// A node before this one in the same pass with the same style.
    fn find(
        &mut self,
        dom: &Dom,
        id: NodeId,
        parent: NodeId,
        print: &Fingerprint,
        prepared: &PreparedStylesheets,
        scopes: &[RuleScope],
        context: &SelectorContext,
        candidates: &mut Vec<usize>,
    ) -> Option<NodeId> {
        // What is in a slot has its rules from one place and inherits from
        // another.
        if context.slots.slot(id).is_some() {
            return None;
        }
        let mut key = mix(print.own, print.inline);
        if let Some(&sheets) = self.sheets.get(&id) {
            key = mix(key, sheets);
        }
        // The top of a shadow tree inherits from the host like the children
        // of the host, but has other rules.
        if dom.nodes[id].parent != Some(parent) {
            key = mix(key, 9);
        }
        if let NodeType::Element { tag, attrs } = &dom.nodes[id].node_type {
            // Images look at the sources beside them.
            if *tag == Tag::Img || context.state.focused_node == Some(id) || dom.modal_dialogs.contains(&id) {
                return None;
            }
            if print.inline != 0 && dom.attr(id, "style").is_some_and(|style| style.contains('(')) {
                return None;
            }
            if prepared.shows_attributes {
                key = attrs.iter().fold(key, |key, attr| mix_text(mix_text(key, &attr.name), &attr.value));
            }
            key = mix(key, dom.is_closed_details_content(id) as u64);
            // Selectors made of names give the same answers. Ask the others.
            key = mix(key, distant_matches(dom, id, prepared, &prepared.beyond_index, scopes, context, true, candidates));
        }
        match self.known.entry((self.stands_for[parent], key)) {
            alloc::collections::btree_map::Entry::Occupied(twin) => {
                self.stands_for[id] = *twin.get();
                Some(*twin.get())
            }
            alloc::collections::btree_map::Entry::Vacant(place) => {
                place.insert(id);
                None
            }
        }
    }
}

/// Like `resolve_styles_prepared_with_state`, sharing work with the last call.
pub fn resolve_styles_reusing(
    dom: &Dom,
    prepared: &alloc::sync::Arc<PreparedStylesheets>,
    viewport_width: i32,
    viewport_height: i32,
    inline_style_cache: &mut Vec<Option<Vec<Declaration>>>,
    selector_state: &SelectorState,
    reuse: &mut StyleReuse,
) -> (Vec<ComputedStyle>, PseudoStyles) {
    let result = resolve_styles_prepared_impl(
        dom, prepared, viewport_width, viewport_height, inline_style_cache,
        None, selector_state, None, Some(reuse), &BTreeMap::new(),
    );
    reuse.prepared = Some(alloc::sync::Arc::clone(prepared));
    reuse.pass += 1;
    #[cfg(feature = "host")]
    if cfg!(test) || std::env::var_os("LIBWEBVIEW_VERIFY_STYLES").is_some() {
        let full = resolve_styles_prepared_impl(
            dom, prepared, viewport_width, viewport_height, inline_style_cache,
            None, selector_state, None, None, &reuse.containers.measured,
        );
        let wrong: Vec<usize> = (0..result.0.len())
            .filter(|&id| {
                result.0[id] != full.0[id]
                    || result.1.before[id] != full.1.before[id]
                    || result.1.after[id] != full.1.after[id]
                    || result.1.part(id) != full.1.part(id)
                    || result.1.letters.styles.get(&id) != full.1.letters.styles.get(&id)
            })
            .collect();
        if !wrong.is_empty() {
            let first = wrong[0];
            std::eprintln!("[style] reuse differs for {} of {} nodes, first {:?} (style {}, before {}, after {})",
                wrong.len(), result.0.len(), &wrong[..wrong.len().min(8)], result.0[first] != full.0[first],
                result.1.before[first] != full.1.before[first], result.1.after[first] != full.1.after[first]);
            assert!(!cfg!(test), "reused styles differ from a full cascade");
        }
    }
    result
}

#[cfg(test)]
mod reuse_tests {
    use super::*;
    use alloc::sync::Arc;

    const SHEETS: [&str; 22] = [
        ".a { color: red } .b .c { width: 7px } li:last-child { height: 3px } \
         li:nth-last-child(2) { height: 4px } .a ~ .b { margin-left: 5px } \
         .c + li { padding-left: 2px } ul:empty { height: 9px } \
         li:first-of-type { top: 1px } li:last-of-type { top: 2px }",
        "ul:has(.c) { width: 50px } *:has(> .a) { left: 3px } .b::before { content: 'x'; color: var(--x) }",
        ".a { --x: #123456; font-size: 2em } .b { --x: blue } .c { color: var(--x); width: 2em }",
        ".b { container-type: inline-size; width: 200px } @container (min-width: 100px) { li { right: 6px } }",
        "[data-on] { opacity: 0.5 } [data-on=y] .c { bottom: 8px } .a { color: green !important } #r { font-size: 30px }",
        "li:nth-child(2n+1) { width: 11px } li:nth-last-child(-n+3) .c { height: 6px } p:nth-last-of-type(2) { top: 8px } \
         li:nth-last-of-type(3n) { left: 9px } .a:only-child, li:only-of-type { right: 2px } .b:nth-last-child(3) + li { top: 4px }",
        ".c { --y: var(--x, 3px) } ul { --z: calc(var(--y) * 2) } li { width: var(--z, 4px); color: var(--y) } \
         .b::after { content: 'y'; color: var(--y); width: var(--z) }",
        "[style*=em] .c { height: 12px } .a { --x: 9px !important } [style] + li { left: 6px } .b { padding-left: var(--w, 2px) }",
        ".a:not(.b) > li { margin-top: 1px } :is(.b, #r) .c:not([data-on]) { margin-top: 2px } ul:where(.c .a) * { left: 4px } \
         :not(.a .b) > .c { bottom: 3px } #r li { text-indent: 5px } #r ~ * > * { text-indent: 6px }",
        "li:empty + .b { bottom: 1px } ul:first-child .a { bottom: 2px } .c:nth-child(2) ~ li ul { bottom: 4px } \
         [data-on=n] ~ [data-on] li { top: 5px } ul:not(:has(.a)) .b { top: 6px } li:has(> :not(:empty)) { z-index: 3 } ul:has(+ :where(.b, [data-on])) { z-index: 4 } \
         ul:has(:not(.a)) > .c { z-index: 5 } [class=a] > :last-child::before { content: 'z' }",
        ".a:has(:where(:checked, .b)) { width: 11px } :has(> :not(:disabled, .c)) { height: 12px }",
    "li:has(button:disabled) { width: 13px } ul:has(:required) .b { height: 14px } :has(:placeholder-shown) { width: 15px }",
    ".b:has(+ :where(:read-only)) { width: 16px } :has(option:checked) { height: 17px } .c:has(:not(:enabled)) { width: 18px }",
    ".a > .b + li { width: 31px } .b + ul > .c { width: 32px } .a ~ ul > li .c { width: 33px } .c + .b ~ li ul > li { width: 34px } \
     li:first-child > .a { width: 35px } ul:last-child > li + .c { width: 36px } .a > ul > .b { width: 37px } .c > * { left: 12px }",
    ":not(.a > .b) > li { height: 31px } :is(.b + .c) > ul { height: 32px } :is(.a ~ .c .b) + li { height: 33px } \
     li:nth-child(2) > .c ~ .a { height: 34px } ul:empty ~ ul > .b { height: 35px } #r + li > li { height: 36px } [data-on=y] > .b { height: 37px }",
    "[class*=b] li { bottom: 21px } [class~=a] > li { bottom: 22px } [class$=c] + li { bottom: 23px } [class] ul { bottom: 24px } \
     :link li { bottom: 25px } :link > .b { top: 26px } [hidden] .c { top: 27px } [hidden=x] ~ li { top: 28px } :not([class]) > li { top: 29px }",
    ":has(+ .a ~ .c .b) { width: 41px } li:not(:has(li:last-child)) { width: 42px } .b:is(.a, :has(:nth-child(2))) { height: 41px } \
     li:has(input:checked) { height: 42px } :has(> :first-child:empty) > .a { height: 43px } .a .b:not(:has(> .c)) { left: 41px }",
    ":where(:has(~ .c:last-of-type)) { bottom: 41px } .c ~ :has([data-on=y]) { bottom: 42px } ul > :has(> li + .b) { top: 41px } \
     :has(:not([class])):not(:has(.a))::before { content: 'h' } #r:has(:nth-last-child(2)) { top: 42px }",
    ":is(.a .b, li.c) { width: 61px } :where(.a, #r):not(.b) { height: 61px } :is(ul, :where(.b > .c)):first-child { width: 62px } \
     .a > :is(:is(.b .c), [data-on]) { left: 61px } :root { --x: 6px } :root > :is(body, .a) > ul { left: 62px } .c > :last-child { top: 61px } \
     :is(.a, *) > .b { top: 62px } .b :is(:first-child, .a) { right: 61px } :is(:root, .c) { z-index: 6 } .a + :not(.c) { z-index: 7 }",
    ":is(:where(.a):has(:checked) *) { width: 71px } :where(.b, #r):has(:disabled) li { width: 72px } .c:has(:enabled) > ul { width: 73px } \
     :is(:where(.a):not(:has(:is(:where(.b):not([data-on]) ~ *))) *) { left: 71px } .b:has(> :is(.a + .c:checked, input ~ li)) { left: 72px } \
     ul:has(option:checked) + li { left: 73px } .c:has(+ :disabled) li { right: 71px } :where(.a.b, .c):has(:not(:checked, :disabled)) .a { right: 72px }",
    ".a:has(.c) li { width: 51px } ul:has(> .b) + ul .c { width: 52px } :is(.b :has(.a), .c:has(+ .b)) > li { height: 53px } \
     .c:not(:has(.a)) ~ .b { height: 54px } li:has(~ .a) * { top: 55px } .a:where(:has(.c):not(:has(.b))) li { left: 56px } \
     :not(.b:has(> li:nth-child(2)) *) > .a { right: 57px } ul:has(.a, + .c) > li:has(.b)::before { content: 'g' }",
    "ul:has(:invalid) { width: 19px } .a:valid { height: 20px } :indeterminate { width: 21px } input.b:invalid { width: 22px }",
];

    /// Every pass below is compared with a full cascade inside
    /// `resolve_styles_reusing`, for all nodes and pseudo-elements.
    #[test]
    fn random_changes_match_a_full_cascade() {
        for seed in 1..=24 {
            change_at_random(seed * 7919, None);
        }
    }

    /// Lists and fieldsets decide about elements far from the change.
    #[test]
    fn form_states_match_a_full_cascade() {
        let sheet = SHEETS.iter().position(|css| css.contains(":has(:checked) *"));
        for seed in 1..=24 {
            change_at_random(seed * 7919, sheet);
        }
    }

    /// The same as single cases, as chance rarely builds them.
    #[test]
    fn states_from_elsewhere_reach_a_has() {
        let sheets = [crate::css::parse_stylesheet(
            ".a:has(:checked) { width: 5px } .a:has(:disabled) { height: 5px } .a:has(:checked) + b { width: 6px } .a:has(:disabled) + b { height: 6px } \
             :is(:where(.a):has(:checked) *) { left: 5px } :is(:where(.a):has(:disabled) *) { top: 5px }")];
        let prepared = Arc::new(PreparedStylesheets::prepare(&sheets.iter().collect::<Vec<_>>(), 800, 600));
        let find = |dom: &Dom, id: &str| (0..dom.nodes.len()).find(|&node| dom.attr(node, "id") == Some(id)).unwrap();
        let move_to = |dom: &mut Dom, node: &str, target: &str| {
            let (node, target) = (find(dom, node), find(dom, target));
            let old = dom.nodes[node].parent.replace(target).unwrap();
            dom.nodes[old].children.retain(|&child| child != node);
            dom.nodes[target].children.push(node);
        };
        let changes: [&dyn Fn(&mut Dom); 15] = [
            &|dom| dom.set_attr(find(dom, "two"), "selected", ""),
            &|dom| dom.remove_attr(find(dom, "two"), "selected"),
            &|dom| dom.set_attr(find(dom, "f"), "disabled", ""),
            &|dom| move_to(dom, "box", "free"),
            &|dom| move_to(dom, "box", "f"),
            &|dom| dom.remove_attr(find(dom, "f"), "disabled"),
            &|dom| move_to(dom, "two", "free"),
            // An answer that is out of date hides the next change.
            &|dom| dom.set_attr(find(dom, "f"), "disabled", ""),
            &|dom| move_to(dom, "in", "free"),
            &|dom| move_to(dom, "in", "item"),
            &|dom| move_to(dom, "box", "free"),
            &|dom| dom.set_attr(find(dom, "in"), "disabled", ""),
            &|dom| move_to(dom, "first", "free"),
            &|dom| dom.set_attr(find(dom, "last"), "disabled", ""),
            &|dom| move_to(dom, "second", "free"),
        ];
        let mut dom = crate::html::parse("<select><optgroup class=a id=o><option id=one></optgroup><b></b><optgroup><option id=two></optgroup></select>\
            <fieldset id=f><div id=box><ul class=a><li id=item><input id=in><i></i></ul><b></b></div><legend id=first></legend><legend id=second><p class=a><input id=last><i></i></p><b></b></legend></fieldset><div id=free></div>");
        let mut reuse = StyleReuse::default();
        let mut inline = Vec::new();
        for change in core::iter::once(None).chain(changes.iter().map(Some)) {
            if let Some(change) = change {
                change(&mut dom);
            }
            let (styles, _) = resolve_styles_reusing(&dom, &prepared, 800, 600, &mut inline, &SelectorState::default(), &mut reuse);
            reuse.keep(&Arc::new(styles));
        }
    }

    /// With `only` that sheet stays alone, for mostly controls and their states.
    fn change_at_random(mut seed: u32, only: Option<usize>) {
        let sheets: Vec<_> = SHEETS.iter().map(|css| crate::css::parse_stylesheet(css)).collect();
        let mut random = |limit: usize| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) as usize % limit
        };
        let mut dom = crate::html::parse("<body><ul class=a><li class=b></ul><ul class=b><li><li class=c></ul>");
        let mut active = vec![only.unwrap_or(0)];
        let mut known = SheetCache::default();
        let mut prepare = |active: &[usize]| {
            let list: Vec<_> = active.iter().map(|&sheet| &sheets[sheet]).collect();
            Arc::new(PreparedStylesheets::prepare_with(&mut known, &list, 800, 600))
        };
        let mut prepared = prepare(&active);
        let mut reuse = StyleReuse::default();
        for _ in 0..600 {
            let id = 1 + random(dom.nodes.len() - 1);
            let element = dom.tag(id).is_some();
            let class = ["a", "b", "c", "a b", "b c", ""][random(6)];
            let mut inline = Vec::new();
            let kind = random(12);
            match if only.is_some() { [0, 1, 4, 5, 4, 6, 6, 10, 10, 10, 10, 3][kind] } else { kind } {
                // The place of a removed node is used again.
                8 if id > 3 && element && dom.nodes[id].children.is_empty() && random(4) == 0 => {
                    dom.nodes[id].node_type = NodeType::Text(String::from("t"));
                }
                0 | 1 if element => dom.set_attr(id, "class", class),
                9 if element => dom.set_attr(id, "id", ["r", ""][random(2)]),
                2 if element => dom.set_attr(id, "style", ["", "--x: red", "width: 3em", "--x: 5px; width: var(--y)", "--w: var(--x)", "--y: 8px"][random(6)]),
                10 if element => {
                    let name = ["checked", "disabled", "selected", "required", "placeholder", "readonly", "type"]
                        [random(if only.is_some() { 3 } else { 7 })];
                    if random(2) == 0 {
                        dom.set_attr(id, name, if name == "type" { ["checkbox", "text"][random(2)] } else { "" });
                    } else {
                        dom.remove_attr(id, name);
                    }
                }
                11 if element => match random(4) {
                    0 => dom.set_attr(id, "hidden", ["", "x"][random(2)]),
                    1 => dom.set_attr(id, "href", "/"),
                    2 => dom.remove_attr(id, "hidden"),
                    _ => dom.remove_attr(id, "href"),
                },
                3 if element => dom.set_attr(id, "data-on", ["y", "n"][random(2)]),
                4 | 5 if element && dom.nodes.len() < 160 => {
                    let child = dom.nodes.len();
                    let tag = [Tag::Li, Tag::Ul, Tag::Li, Tag::Ul, Tag::Input, Tag::Fieldset, Tag::Button, Tag::Select,
                        Tag::Option, Tag::A, Tag::Optgroup, Tag::Option, Tag::Select, Tag::Fieldset, Tag::Input]
                        [if only.is_some() { random(15) } else { random(10) }];
                    let attrs = vec![crate::dom::Attr { name: "class".into(), value: class.into() }];
                    dom.nodes.push(crate::dom::DomNode {
                        node_type: NodeType::Element { tag, attrs },
                        parent: Some(id),
                        children: Vec::new(),
                    });
                    let at = random(dom.nodes[id].children.len() + 1);
                    dom.nodes[id].children.insert(at, child);
                }
                6 if element && !matches!(dom.tag(id), Some(Tag::Html | Tag::Body)) => {
                    // Detach, or move to any place outside its own subtree.
                    if let Some(old) = dom.nodes[id].parent.take() {
                        dom.nodes[old].children.retain(|&child| child != id);
                    }
                    let target = random(dom.nodes.len());
                    let mut up = Some(target);
                    while up.is_some_and(|node| node != id) {
                        up = dom.nodes[up.unwrap()].parent;
                    }
                    if up.is_none() && dom.tag(target).is_some() {
                        let at = random(dom.nodes[target].children.len() + 1);
                        dom.nodes[target].children.insert(at, id);
                        dom.nodes[id].parent = Some(target);
                    }
                }
                7 => {
                    let sheet = random(SHEETS.len());
                    match active.iter().position(|&other| other == sheet) {
                        Some(at) => drop(active.remove(at)),
                        None => active.insert(random(active.len() + 1), sheet),
                    }
                    prepared = prepare(&active);
                }
                _ => {}
            }
            check_candidates(&dom, &prepared);
            let (styles, _) = resolve_styles_reusing(
                &dom, &prepared, 800, 600, &mut inline, &SelectorState::default(), &mut reuse,
            );
            reuse.keep(&Arc::new(styles));
        }
    }

    /// Many instances of a few components, each with its own copy of the
    /// sheets. Every pass is compared with a full cascade.
    #[test]
    fn components_match_a_full_cascade() {
        const OUTSIDE: [&str; 3] = [
            ".a { width: 11px; --x: 3px } section > p { height: 12px } .c .a { color: red } section::part(p) { height: 13px }",
            "section.b::part(p) { width: 14px } .b p { font-size: 2em } p:last-child { height: 15px } i { width: 16px }",
            "section:nth-child(3n) { --x: 8px } section:has(.c) { height: 17px } .a + p { width: 18px } li { height: 99px }",
        ];
        const INSIDE: [&str; 6] = [
            ":host { width: 21px } :host(.a) .b { height: 22px } .a { width: var(--x) } ::slotted(.a) { height: 23px }",
            "p { color: blue } .b > li, li.b { width: 24px } li:last-child { height: 25px } ::slotted(p) { width: 26px }",
            ":is(:host .a, .b) { height: 28px } :where(:host(.a)) p { left: 1px } :root { top: 9px } ul > :is(li, .c) { left: 2px }",
            "ul:has(.c) { height: 27px } p + ul { width: 28px } .a::before { content: 'x'; width: 29px } * { --y: 1px }",
            ":host(.b) { color: green } :host(:not(.a)) p { height: 31px } slot { color: red } ul.a .c { width: 32px }",
            "p { height: 33px; font-size: 3em } li { width: 1em }",
        ];
        let instance = "<section><div class=root><style></style><p class=a>t</p><slot></slot><ul><li class=b part=p></li>\
            <li>u</li></ul><slot name=s></slot></div><p class=a>v</p><i slot=s class=c></i><p>w</p></section>";
        for start in (1..=12u32).chain([146]) {
            let mut seed = start * 7919;
            let mut random = |limit: usize| {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                (seed >> 16) as usize % limit
            };
            let mut dom = crate::html::parse(&format!("<body>{}", instance.repeat(9)));
            let roots: Vec<_> = (0..dom.nodes.len()).filter(|&id| dom.attr(id, "class") == Some("root")).collect();
            roots.iter().for_each(|&root| dom.set_attr(root, "\0shadow", "open"));
            let owner = |dom: &Dom, root: usize| *dom.nodes[root].children.iter().find(|&&id| dom.tag(id) == Some(Tag::Style)).unwrap();
            let owners: Vec<_> = roots.iter().map(|&root| owner(&dom, root)).collect();
            let outside = OUTSIDE.map(crate::css::parse_stylesheet);
            let inside = INSIDE.map(crate::css::parse_stylesheet);
            let mut uses: Vec<Vec<usize>> = owners.iter().map(|_| vec![random(6), random(6)]).collect();
            let mut known = SheetCache::default();
            let mut prepare = |uses: &[Vec<usize>]| {
                let own: Vec<_> = owners.iter().zip(uses).flat_map(|(&owner, uses)| uses.iter().map(move |&at| (owner, at)))
                    .map(|(owner, at)| {
                        let mut sheet = inside[at].clone();
                        sheet.source_order = vec![owner, usize::MAX];
                        sheet
                    }).collect();
                let list: Vec<_> = outside.iter().chain(&own).collect();
                Arc::new(PreparedStylesheets::prepare_with(&mut known, &list, 800, 600))
            };
            let mut prepared = prepare(&uses);
            let (mut inline, mut reuse) = (Vec::new(), StyleReuse::default());
            for _ in 0..150 {
                for _ in 0..1 + random(3) {
                    let id = 1 + random(dom.nodes.len() - 1);
                    if dom.tag(id).is_none() || roots.contains(&id) || owners.contains(&id) {
                        continue;
                    }
                    match random(9) {
                        0..=3 => dom.set_attr(id, "class", ["a", "b", "c", "a b", ""][random(5)]),
                        4 => dom.set_attr(id, "slot", ["", "s", "none"][random(3)]),
                        5 => dom.set_attr(id, "part", ["p", "q"][random(2)]),
                        6 => {
                            let at = random(uses.len());
                            uses[at] = (0..random(4)).map(|_| random(6)).collect();
                            prepared = prepare(&uses);
                        }
                        7 => dom.set_attr(id, "style", ["", "--x: 5px", "width: 3em"][random(3)]),
                        _ => {
                            let tag = [Tag::P, Tag::Li, Tag::I][random(3)];
                            let attrs = vec![crate::dom::Attr { name: "class".into(), value: ["a", "b", "c"][random(3)].into() }];
                            dom.add_node(NodeType::Element { tag, attrs }, Some(id));
                        }
                    }
                }
                check_candidates(&dom, &prepared);
                let (styles, _) = resolve_styles_reusing(
                    &dom, &prepared, 800, 600, &mut inline, &SelectorState::default(), &mut reuse,
                );
                reuse.keep(&Arc::new(styles));
            }
        }
    }

    /// The index leaves out no rule that applies.
    fn check_candidates(dom: &Dom, prepared: &PreparedStylesheets) {
        let scopes = prepared.rule_scopes(dom, Some);
        let state = SelectorState::default();
        let context = SelectorContext::new(dom, &state, &prepared.attr_features, false);
        let mut found = Vec::new();
        for id in (0..dom.nodes.len()).filter(|&id| dom.tag(id).is_some()) {
            context.candidates(dom, id, &prepared.rule_index, &scopes, true, &mut found);
            for (key, item) in prepared.rule_index.selectors.iter().enumerate() {
                let selector = &prepared.rules[item.rule].0.selectors[item.branch];
                assert!(found.contains(&key) || !context.matches_scoped(selector, dom, id, scopes[item.rule], false),
                    "rule {} of node {id} is missing", item.rule);
            }
        }
    }

    #[test]
    fn a_host_concerns_the_top_of_its_tree() {
        let mut dom = crate::html::parse("<body><div></div>");
        let host = (0..dom.nodes.len()).find(|&id| dom.tag(id) == Some(Tag::Div)).unwrap();
        let shadow = crate::dom::Attr { name: "\0shadow".into(), value: "open".into() };
        let mut add = |tag, attrs, parent| dom.add_node(NodeType::Element { tag, attrs }, Some(parent));
        let root = add(Tag::Div, vec![shadow], host);
        let style = add(Tag::Style, Vec::new(), root);
        let text = add(Tag::P, Vec::new(), root);
        for css in [":host(.on) > p { width: 77px }", ":host(.on) p { width: 77px }", ":host(:not(.on)) > style + p { width: 77px }"] {
            let mut sheet = crate::css::parse_stylesheet(css);
            sheet.source_order = vec![style, usize::MAX];
            let prepared = Arc::new(PreparedStylesheets::prepare_with(&mut SheetCache::default(), &[&sheet], 800, 600));
            let (mut inline, mut reuse) = (Vec::new(), StyleReuse::default());
            let widths = ["", "on", ""].map(|class| {
                dom.set_attr(host, "class", class);
                let (styles, _) = resolve_styles_reusing(&dom, &prepared, 800, 600, &mut inline, &SelectorState::default(), &mut reuse);
                let width = styles[text].width;
                reuse.keep(&Arc::new(styles));
                width
            });
            assert!(widths[0] != widths[1] && widths[0] == widths[2], "{css}");
        }
    }

    /// Each change is compared with a full cascade, and must have an effect.
    #[test]
    fn states_inside_has_follow_their_attributes() {
        let cases = [
            ("<fieldset><p><button>x</button></p></fieldset>", "p:has(button:disabled)", Tag::Fieldset, "disabled"),
            ("<fieldset><p><button>x</button></p></fieldset>", "p:has(> :where(:disabled))", Tag::Fieldset, "disabled"),
            ("<p><input type=checkbox></p>", "p:has(:checked)", Tag::Input, "checked"),
            ("<p><select><option disabled>a<option>b</select></p>", "p:has(option:checked:last-child)", Tag::Option, "selected"),
            ("<p><input></p>", "p:has(:not(:optional))", Tag::Input, "required"),
            ("<p><input></p>", "p:has(> input:is(:read-only))", Tag::Input, "readonly"),
            ("<p><input></p>", "p:has(:placeholder-shown)", Tag::Input, "placeholder"),
            ("<p><input></p>", "p:has(:invalid)", Tag::Input, "required"),
            ("<p><input></p>", "input:invalid", Tag::Input, "required"),
        ];
        for (markup, selector, tag, attribute) in cases {
            let mut dom = crate::html::parse(&alloc::format!("<body>{markup}"));
            let find = |dom: &Dom, tag| (0..dom.nodes.len()).find(|&id| dom.tag(id) == Some(tag)).unwrap();
            let subject = find(&dom, if selector.starts_with('p') { Tag::P } else { Tag::Input });
            let node = find(&dom, tag);
            let sheet = crate::css::parse_stylesheet(&alloc::format!("{selector} {{ width: 77px }}"));
            let prepared = Arc::new(PreparedStylesheets::prepare_with(&mut SheetCache::default(), &[&sheet], 800, 600));
            let (mut inline, mut reuse) = (Vec::new(), StyleReuse::default());
            let mut width = |dom: &Dom| {
                let (styles, _) = resolve_styles_reusing(
                    dom, &prepared, 800, 600, &mut inline, &SelectorState::default(), &mut reuse,
                );
                let width = styles[subject].width;
                reuse.keep(&Arc::new(styles));
                width
            };
            let before = width(&dom);
            dom.set_attr(node, attribute, "");
            assert_ne!(width(&dom), before, "{selector}");
            dom.remove_attr(node, attribute);
            assert_eq!(width(&dom), before, "{selector}");
        }
    }

    #[test]
    fn a_replaced_shadow_tree_takes_its_host_rules_along() {
        let mut dom = crate::html::parse("<body><p>x</p><div></div>");
        let find = |dom: &Dom, tag| (0..dom.nodes.len()).find(|&id| dom.tag(id) == Some(tag)).unwrap();
        let host = find(&dom, Tag::Div);
        let attach = |dom: &mut Dom| {
            let shadow = crate::dom::Attr { name: "\0shadow".into(), value: "open".into() };
            let root = dom.add_node(NodeType::Element { tag: Tag::Div, attrs: vec![shadow] }, Some(host));
            let style = dom.add_node(NodeType::Element { tag: Tag::Style, attrs: Vec::new() }, Some(root));
            (root, style)
        };
        let sheet = |css: &str, style| {
            let mut sheet = crate::css::parse_stylesheet(css);
            sheet.source_order = vec![style, usize::MAX];
            sheet
        };
        let (root, style) = attach(&mut dom);
        let first = sheet(":host { width: 9px }", style);
        let mut reuse = StyleReuse::default();
        let mut pass = |dom: &Dom, sheet: &Stylesheet| {
            let prepared = Arc::new(PreparedStylesheets::prepare(&[sheet], 800, 600));
            let state = SelectorState::default();
            let (styles, _) = resolve_styles_reusing(dom, &prepared, 800, 600, &mut Vec::new(), &state, &mut reuse);
            let width = styles[host].width;
            reuse.keep(&Arc::new(styles));
            width
        };
        assert_eq!(pass(&dom, &first), Some(9));
        dom.remove_child(host, root);
        let (_, style) = attach(&mut dom);
        let second = sheet(":host { height: 4px }", style);
        assert_eq!(pass(&dom, &second), None);
    }

    #[test]
    fn children_created_before_their_parent_see_its_values() {
        let mut dom = crate::html::parse("<body><b></b><p></p><i></i>");
        let find = |dom: &Dom, tag| (0..dom.nodes.len()).find(|&id| dom.tag(id) == Some(tag)).unwrap();
        let (child, middle, parent) = (find(&dom, Tag::B), find(&dom, Tag::P), find(&dom, Tag::I));
        dom.append_child(middle, child);
        dom.append_child(parent, middle);
        let sheet = crate::css::parse_stylesheet(
            "i { font-size: 40px; --w: 7px } p { font-size: 0.5em } b { font-size: 2em; width: var(--w); height: 1em }",
        );
        let (styles, _) = resolve_styles(&dom, &[&sheet], 800, 600, &mut Vec::new());
        assert_eq!(styles[middle].font_size.px(), 20);
        assert_eq!(styles[child].font_size.px(), 40);
        assert_eq!((styles[child].width, styles[child].height), (Some(7), Some(40)));
    }

    #[test]
    fn small_changes_stay_local() {
        let mut dom = crate::html::parse(&format!(
            "<body><ul>{}</ul>", "<li class=a><b class=c></b></li>".repeat(200),
        ));
        let sheet = crate::css::parse_stylesheet(SHEETS[0]);
        let prepared = Arc::new(PreparedStylesheets::prepare(&[&sheet], 800, 600));
        let mut reuse = StyleReuse::default();
        let state = SelectorState::default();
        let (styles, _) =
            resolve_styles_reusing(&dom, &prepared, 800, 600, &mut Vec::new(), &state, &mut reuse);
        reuse.keep(&Arc::new(styles));
        let last = (0..dom.nodes.len()).rev().find(|&id| dom.tag(id) == Some(Tag::Li)).unwrap();
        dom.set_attr(last, "class", "b");
        let scopes = prepared.rule_scopes(&dom, Some);
        let context = SelectorContext::new(&dom, &state, &prepared.attr_features, false);
        let plan = reuse.plan(&dom, &prepared, (800, 600), &state, &scopes, &context);
        assert_eq!(plan.restyle.iter().filter(|&&node| node).count(), 2);
    }

    /// Matching items of six, as a list of positions.
    fn matching(selector: &str) -> Vec<usize> {
        let sheet = crate::css::parse_stylesheet(&alloc::format!("{selector} {{ width: 7px }}"));
        let dom = crate::html::parse("<body><p>1<i>x</i></p><p>2</p><x-a>3</x-a><p>4</p><x-b>5</x-b><x-a>6</x-a>");
        let prepared = PreparedStylesheets::prepare(&[&sheet], 500, 500);
        let body = dom.find_body().unwrap();
        let state = SelectorState::default();
        let (styles, _) = resolve_styles_prepared_budgeted_with_state(
            &dom, &prepared, 500, 500, &mut Vec::new(), usize::MAX, &state,
        );
        dom.nodes[body].children.iter().enumerate()
            .filter(|(_, &id)| styles[id].width == Some(7)).map(|(at, _)| at + 1).collect()
    }

    #[test]
    fn counted_positions_follow_the_selectors_specification() {
        for (selector, expected) in [
            (":nth-child(even)", &[2, 4, 6][..]), (":nth-child( ODD )", &[1, 3, 5]), (":nth-child(3n+1)", &[1, 4]),
            (":nth-child(3n - 1)", &[2, 5]), (":nth-child(-n+2)", &[1, 2]), (":nth-child(n+5)", &[5, 6]),
            (":nth-child(+4)", &[4]), (":nth-child(n)", &[1, 2, 3, 4, 5, 6]), (":nth-last-child(2)", &[5]),
            (":nth-last-child(-2n+3)", &[4, 6]), ("p:nth-of-type(2n+1)", &[1, 4]), (":nth-last-of-type(2)", &[2, 3]),
            (":only-of-type", &[5]), (":only-child", &[]), (":last-of-type", &[4, 5, 6]), (":first-of-type", &[1, 3, 5]),
            (":nth-child(3 n)", &[]), (":nth-child(n 2)", &[]), (":nth-child(- 1)", &[]), (":nth-child()", &[]),
            (":not(:nth-child(-n+4))", &[5, 6]),
        ] {
            assert_eq!(matching(&alloc::format!("body > {selector}")), expected, "{selector}");
        }
    }
}
