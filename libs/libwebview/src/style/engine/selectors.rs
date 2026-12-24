// Selector matching
// ---------------------------------------------------------------------------

// The renderer stores each shadow root as a private container. Its marker
// defines CSS tree scope even though layout traverses it as a normal box.
fn shadow_root(dom: &Dom, mut node: NodeId) -> Option<NodeId> {
    for _ in 0..dom.nodes.len() {
        let current = dom.nodes.get(node)?;
        if dom.attr(node, "\0shadow").is_some() {
            return Some(node);
        }
        node = current.parent?;
    }
    None
}

/// Compute scope from parent links once. Node IDs need not follow tree order.
fn tree_scopes(dom: &Dom) -> Vec<Option<NodeId>> {
    if !(0..dom.nodes.len()).any(|id| dom.attr(id, "\0shadow").is_some()) {
        return Vec::new();
    }
    let mut scopes = vec![None; dom.nodes.len()];
    let mut visited = vec![false; dom.nodes.len()];
    let mut pending = Vec::new();
    for id in 0..dom.nodes.len() {
        if visited[id] {
            continue;
        }
        let mut cursor = Some(id);
        let scope = loop {
            let Some(node) = cursor.filter(|&node| node < dom.nodes.len()) else { break None };
            if visited[node] {
                break scopes[node];
            }
            visited[node] = true;
            pending.push(node);
            if dom.attr(node, "\0shadow").is_some() {
                break Some(node);
            }
            cursor = dom.nodes[node].parent;
        };
        for node in pending.drain(..) {
            scopes[node] = scope;
        }
    }
    scopes
}

// Only live during one pass over an immutable DOM, selector tree and event
// state. No entry survives a mutation, a focus change or a new stylesheet.
struct SelectorContext<'a> {
    state: &'a SelectorState,
    positions: Vec<ElementPosition>,
    scopes: Vec<Option<NodeId>>,
    scope: core::cell::Cell<RuleScope>,
    slots: crate::layout::flat::Slots,
    chains: Vec<core::cell::Cell<(usize, NodeId, bool)>>,
    /// Rules without a required key by index and tree: those for its own
    /// elements, and those for its host and slots.
    general: core::cell::RefCell<Vec<(usize, BTreeMap<Option<NodeId>, [Vec<usize>; 3]>)>>,
    /// The ancestors of the last element, each with the names from there up.
    above: core::cell::RefCell<Vec<(NodeId, Names)>>,
}

/// Stands for the style sheet of the browser, which applies in every tree.
const NO_TREE: NodeId = NodeId::MAX;

#[derive(Clone, Copy)]
struct ElementPosition {
    previous: NodeId,
    index: u32,
    total: u32,
}

impl<'a> SelectorContext<'a> {
    fn new(
        dom: &Dom,
        state: &'a SelectorState,
        flags: &AttrRecalcFeatures,
        budgeted: bool,
    ) -> Self {
        let mut positions = Vec::new();
        // Keep initial, budgeted layout proportional to the resolved prefix.
        // Never number only part of a sibling list for :nth-last-child.
        if flags.needs_positions && !budgeted && dom.nodes.len() >= 32 {
            let empty = ElementPosition {
                previous: usize::MAX,
                index: 0,
                total: 0,
            };
            positions.resize(dom.nodes.len(), empty);
            for (parent, node) in dom.nodes.iter().enumerate() {
                let mut previous = usize::MAX;
                let mut index = 0;
                for &child in &node.children {
                    if dom.nodes[child].parent == Some(parent) && dom.tag(child).is_some() {
                        index += 1;
                        positions[child] = ElementPosition {
                            previous,
                            index,
                            total: 0,
                        };
                        previous = child;
                    }
                }
                for &child in &node.children {
                    positions[child].total = index;
                }
            }
        }
        let chains = if flags.needs_chain && dom.nodes.len() >= 32 {
            let count = dom.nodes.len().min(1024).next_power_of_two();
            vec![core::cell::Cell::new((0, 0, false)); count]
        } else {
            Vec::new()
        };
        let scopes = tree_scopes(dom);
        Self {
            state,
            positions,
            slots: if scopes.is_empty() { Default::default() } else { crate::layout::flat::Slots::new(dom) },
            scopes,
            scope: core::cell::Cell::new(RuleScope::Document),
            chains,
            general: Default::default(),
            above: Default::default(),
        }
    }

    fn matches_scoped(&self, selector: &Selector, dom: &Dom, node: NodeId, scope: RuleScope, pseudo: bool) -> bool {
        self.scope.set(scope);
        if pseudo {
            selector_matches_base(selector, dom, node, self)
        } else {
            selector_matches(selector, dom, node, self)
        }
    }

    fn host(&self, dom: &Dom) -> Option<NodeId> {
        if let RuleScope::Shadow(root) = self.scope.get() {
            dom.nodes[root].parent
        } else {
            None
        }
    }

    /// Whether rules of one of these shadow trees may match `node`: it is in
    /// the tree, its host, or in one of its slots.
    fn within_reach(&self, dom: &Dom, node: NodeId, trees: &BTreeSet<NodeId>) -> bool {
        let near = |root: Option<NodeId>| root.is_some_and(|root| trees.contains(&root));
        let home = |node: NodeId| self.scopes.get(node).copied().flatten();
        if near(home(node)) || near(self.slots.root(node)) {
            return true;
        }
        let mut slotted = self.slots.slot(node);
        while let Some(slot) = slotted {
            if near(home(slot)) {
                return true;
            }
            slotted = self.slots.slot(slot);
        }
        self.hosts_of_part(dom, node).any(|host| near(home(host)))
    }

    /// The hosts around an element that has part names, from the inside out.
    fn hosts_of_part<'s>(&'s self, dom: &'s Dom, node: NodeId) -> impl Iterator<Item = NodeId> + 's {
        let host = move |node: NodeId| dom.nodes[self.scopes.get(node).copied().flatten()?].parent;
        let named = !self.scopes.is_empty() && dom.attr(node, "part").is_some();
        core::iter::successors(named.then(|| host(node)).flatten(), move |&outer| host(outer))
    }

    /// The host whose part `node` is for the rules of the current tree. Hosts
    /// in between pass names on with `exportparts`.
    fn part_host(&self, dom: &Dom, node: NodeId, wanted: &[String]) -> Option<NodeId> {
        let mut names: Vec<&str> = dom.attr(node, "part")?.split_ascii_whitespace().collect();
        for host in self.hosts_of_part(dom, node) {
            if self.allows(host) || self.host(dom) == Some(host) {
                return wanted.iter().all(|name| names.contains(&name.as_str())).then_some(host);
            }
            let exported = dom.attr(host, "exportparts")?;
            names = exported.split(',').filter_map(|entry| {
                let (inner, outer) = entry.split_once(':').unwrap_or((entry, entry));
                names.contains(&inner.trim()).then(|| outer.trim())
            }).collect();
        }
        None
    }

    /// The selectors that may match `node`. Style sheets that cannot reach it
    /// are left out: every component of a page brings its own, often with the
    /// same names. Without `named` only those that ask for no name.
    fn candidates(&self, dom: &Dom, node: NodeId, index: &RuleIndex, rules: &[RuleScope], named: bool, found: &mut Vec<usize>) {
        found.clear();
        let NodeType::Element { tag, attrs } = &dom.nodes[node].node_type else { return };
        let home = self.scopes.get(node).copied().flatten();
        // The trees of a host and of the slots around the node: `:host`, `::slotted()`.
        let mut others = Vec::new();
        if !self.scopes.is_empty() {
            others.extend(self.slots.root(node));
            let mut slotted = self.slots.slot(node);
            while let Some(slot) = slotted {
                others.extend(self.scopes.get(slot).copied().flatten());
                slotted = self.slots.slot(slot);
            }
        }
        if named {
            index.keyed_candidates(*tag, attrs, found);
        }
        found.retain(|&key| match rules[index.selectors[key].rule] {
            RuleScope::UserAgent => true,
            RuleScope::Document => home.is_none(),
            RuleScope::Shadow(root) => home == Some(root) || others.contains(&root),
            RuleScope::Inactive => false,
        });
        if found.iter().any(|&key| index.selectors[key].needs.above[0] != 0) {
            let mut above = self.above.borrow_mut();
            let none = Names([0; 64]);
            let names = Self::names_above(&mut above, dom, node).unwrap_or(&none);
            found.retain(|&key| names.may_have(&index.selectors[key].needs.above));
        }
        if index.wildcard.is_empty() && index.outside.is_empty() && index.parts.is_empty() {
            return;
        }
        // Thousands of components with a rule for `*` each would come up at
        // every single element, so these are kept apart by tree.
        let mut general = self.general.borrow_mut();
        let address = index.selectors.as_ptr() as usize;
        let at = general.iter().position(|(known, _)| *known == address).unwrap_or_else(|| {
            let mut trees: BTreeMap<Option<NodeId>, [Vec<usize>; 3]> = BTreeMap::new();
            for (kind, keys) in [&index.wildcard, &index.outside, &index.parts].into_iter().enumerate() {
                for &key in keys {
                    let tree = match rules[index.selectors[key].rule] {
                        RuleScope::UserAgent => Some(NO_TREE),
                        RuleScope::Document => None,
                        RuleScope::Shadow(root) => Some(root),
                        RuleScope::Inactive => continue,
                    };
                    trees.entry(tree).or_default()[kind].push(key);
                }
            }
            general.push((address, trees));
            general.len() - 1
        });
        let trees = &general[at].1;
        let kinds = if others.is_empty() { 1 } else { 2 };
        for (at, tree) in [Some(NO_TREE), home].into_iter().chain(others.iter().copied().map(Some)).enumerate() {
            // Several slots may belong to one tree.
            if at >= 2 && (tree == home || others[..at - 2].contains(&others[at - 2])) {
                continue;
            }
            for keys in trees.get(&tree).into_iter().flat_map(|lists| &lists[..kinds]) {
                found.extend_from_slice(keys);
            }
        }
        if !index.parts.is_empty() {
            let homes = self.hosts_of_part(dom, node).map(|host| self.scopes.get(host).copied().flatten());
            for (at, tree) in core::iter::once(home).chain(homes).enumerate() {
                // An element outside of all shadow trees is no part.
                if at > 0 || home.is_some() {
                    found.extend(trees.get(&tree).into_iter().flat_map(|lists| &lists[2]));
                }
            }
        }
    }

    /// The names of the ancestors of `node`. Elements come in tree order, so
    /// most ancestors are those of the element before.
    fn names_above<'n>(known: &'n mut Vec<(NodeId, Names)>, dom: &Dom, node: NodeId) -> Option<&'n Names> {
        let mut missing = Vec::new();
        let mut next = dom.nodes[node].parent;
        while let Some(id) = next.filter(|&id| id < dom.nodes.len()) {
            if let Some(at) = known.iter().rposition(|(other, _)| *other == id) {
                known.truncate(at + 1);
                break;
            }
            missing.push(id);
            next = dom.nodes[id].parent;
        }
        if next.is_none() {
            known.clear();
        }
        let mut keys = Vec::new();
        for id in missing.into_iter().rev() {
            let mut names = known.last().map_or(Names([0; 64]), |(_, names)| names.clone());
            if let NodeType::Element { tag, attrs } = &dom.nodes[id].node_type {
                element_keys(*tag, attrs, &mut keys);
                keys.iter().for_each(|&key| names.insert(key));
            }
            known.push((id, names));
        }
        known.last().map(|(_, names)| names)
    }

    /// The slot of the current shadow tree that takes in `node`.
    fn slot(&self, mut node: NodeId) -> Option<NodeId> {
        // A slot may itself be assigned to one further in.
        while let Some(slot) = self.slots.slot(node) {
            if self.allows(slot) && matches!(self.scope.get(), RuleScope::Shadow(_)) {
                return Some(slot);
            }
            node = slot;
        }
        None
    }

    /// The element the parts left of a compound relate to.
    fn subject(&self, leaf: &SimpleSelector, dom: &Dom, node: NodeId) -> NodeId {
        if leaf.pseudo_classes.iter().any(|class| matches!(class, PseudoClass::Slotted(_))) {
            self.slot(node).unwrap_or(node)
        } else {
            leaf.pseudo_classes.iter().find_map(|class| {
                if let PseudoClass::Part(names) = class { self.part_host(dom, node, names) } else { None }
            }).unwrap_or(node)
        }
    }

    /// Match in the tree that `node` is part of.
    fn matches_at_home(&self, list: &[Selector], dom: &Dom, node: NodeId) -> bool {
        let home = self.scopes.get(node).copied().flatten().map_or(RuleScope::Document, RuleScope::Shadow);
        let rule = self.scope.replace(home);
        let matched = list.iter().any(|selector| selector_matches(selector, dom, node, self));
        self.scope.set(rule);
        matched
    }

    fn allows(&self, node: NodeId) -> bool {
        let scope = self.scopes.get(node).copied().flatten();
        match self.scope.get() {
            RuleScope::UserAgent => true,
            RuleScope::Document => scope.is_none(),
            RuleScope::Shadow(root) => scope == Some(root) && node != root,
            RuleScope::Inactive => false,
        }
    }

    fn parent(&self, dom: &Dom, node: NodeId) -> Option<NodeId> {
        if self.host(dom) == Some(node) {
            return None;
        }
        let parent = dom.nodes[node].parent?;
        if self.scope.get() == RuleScope::Shadow(parent) {
            self.host(dom)
        } else if self.allows(parent) {
            Some(parent)
        } else {
            None
        }
    }

    fn previous(&self, dom: &Dom, node: NodeId) -> Option<NodeId> {
        if let Some(pos) = self.positions.get(node) {
            (pos.previous != usize::MAX).then_some(pos.previous)
        } else {
            preceding_element_sibling(dom, node)
        }
    }

    /// Memoize inclusive prefixes, not just individual matches. For A ~ B
    /// the search at the next B can reuse the answer for all earlier siblings.
    /// For A B the same applies to the ancestor path shared by descendants.
    fn any_predecessor(
        &self,
        dom: &Dom,
        subject: NodeId,
        selector: &Selector,
        ancestors: bool,
    ) -> bool {
        let previous = |id: usize| {
            if ancestors {
                self.parent(dom, id)
            } else {
                self.previous(dom, id)
            }
        };
        let Some(start) = previous(subject) else {
            return false;
        };
        // Nested selector objects are immovable throughout resolution and
        // each belongs to one combinator. A collision is always a miss.
        let key = selector as *const Selector as usize;
        let mask = self.chains.len().saturating_sub(1);
        let slot = |id: usize| self.chains.get(((key >> 4) ^ (key >> 14) ^ id) & mask);
        let mut cur = start;
        let found = loop {
            if let Some(entry) = slot(cur) {
                let (s, n, matched) = entry.get();
                if s == key && n == cur {
                    break matched;
                }
            }
            if selector_matches_base(selector, dom, cur, self) {
                break true;
            }
            let Some(next) = previous(cur) else {
                break false;
            };
            cur = next;
        };
        if let Some(entry) = slot(start) {
            entry.set((key, start, found));
        }
        found
    }
}

/// Check if a CSS selector matches a DOM element node.
fn selector_matches(
    selector: &Selector,
    dom: &Dom,
    node_id: NodeId,
    selector_state: &SelectorContext,
) -> bool {
    // Skip selectors that target ::before/::after — those are handled separately.
    if selector.pseudo_element().is_some() {
        return false;
    }
    selector_matches_base(selector, dom, node_id, selector_state)
}

/// Match a selector against a node, ignoring the pseudo-element part.
/// Used both for normal matching (via selector_matches) and pseudo-element resolution.
fn selector_matches_base(
    selector: &Selector,
    dom: &Dom,
    node_id: NodeId,
    selector_state: &SelectorContext,
) -> bool {
    // Bounds check to prevent crashes from corrupted node indices.
    if node_id >= dom.nodes.len() {
        return false;
    }
    match selector {
        Selector::Universal => {
            selector_state.allows(node_id) && matches!(dom.nodes[node_id].node_type, NodeType::Element { .. })
        }
        Selector::Simple(simple) => simple_matches(simple, dom, node_id, selector_state),
        Selector::Descendant(ancestor_sel, leaf) => {
            if !simple_matches(leaf, dom, node_id, selector_state) {
                return false;
            }
            let node_id = selector_state.subject(leaf, dom, node_id);
            selector_state.any_predecessor(dom, node_id, ancestor_sel, true)
        }
        Selector::Child(parent_sel, leaf) => {
            if !simple_matches(leaf, dom, node_id, selector_state) {
                return false;
            }
            let node_id = selector_state.subject(leaf, dom, node_id);
            if let Some(pid) = selector_state.parent(dom, node_id) {
                if pid >= dom.nodes.len() {
                    return false;
                }
                selector_matches_base(parent_sel, dom, pid, selector_state)
            } else {
                false
            }
        }
        Selector::AdjacentSibling(prev_sel, leaf) => {
            if !simple_matches(leaf, dom, node_id, selector_state) {
                return false;
            }
            let node_id = selector_state.subject(leaf, dom, node_id);
            // Find preceding sibling element
            if let Some(sib) = selector_state.previous(dom, node_id) {
                selector_matches_base(prev_sel, dom, sib, selector_state)
            } else {
                false
            }
        }
        Selector::GeneralSibling(prev_sel, leaf) => {
            if !simple_matches(leaf, dom, node_id, selector_state) {
                return false;
            }
            let node_id = selector_state.subject(leaf, dom, node_id);
            selector_state.any_predecessor(dom, node_id, prev_sel, false)
        }
    }
}

/// Find the immediately preceding element sibling of `node_id`.
fn preceding_element_sibling(dom: &Dom, node_id: NodeId) -> Option<NodeId> {
    let parent = dom.nodes[node_id].parent?;
    let children = &dom.nodes[parent].children;
    let pos = children.iter().position(|&c| c == node_id)?;
    // Walk backwards from pos-1 to find first element
    for i in (0..pos).rev() {
        if matches!(dom.nodes[children[i]].node_type, NodeType::Element { .. }) {
            return Some(children[i]);
        }
    }
    Option::None
}

fn attribute_matches(test: &crate::css::AttrSelector, value: Option<&str>) -> bool {
    let Some(value) = value else { return false };
    if test.op == AttrOp::Exists {
        return true;
    }
    let Some(wanted) = test.value.as_deref() else { return false };
    match test.op {
        AttrOp::Exists => true,
        AttrOp::Exact => eq_ignore_ascii_case(value, wanted),
        // [attr~=val]: word in space-separated list
        AttrOp::Contains => has_class(value, wanted),
        AttrOp::Prefix => starts_with_ignore_case(value, wanted),
        AttrOp::Suffix => ends_with_ignore_case(value, wanted),
        AttrOp::Substring => contains_ignore_case(value, wanted),
        // [attr|=val]: exact or starts with val-
        AttrOp::DashMatch => {
            starts_with_ignore_case(value, wanted)
                && matches!(value.as_bytes().get(wanted.len()), None | Some(b'-'))
        }
    }
}

fn simple_matches(
    sel: &SimpleSelector,
    dom: &Dom,
    node_id: NodeId,
    selector_state: &SelectorContext,
) -> bool {
    if node_id >= dom.nodes.len() {
        return false;
    }
    let mut slotted = None;
    let mut part = None;
    let mut host = false;
    for (at, pc) in sel.pseudo_classes.iter().enumerate() {
        match pc {
            PseudoClass::Part(names) => part = Some((at, names)),
            PseudoClass::Slotted(list) => slotted = slotted.or(Some(list)),
            PseudoClass::Host | PseudoClass::HostMatches(_) => host = true,
            _ => {}
        }
    }
    let node_id = match slotted {
        Some(list) => match selector_state.slot(node_id) {
            Some(slot) if selector_state.matches_at_home(list, dom, node_id) => slot,
            _ => return false,
        },
        None => node_id,
    };
    let inner = node_id;
    let node_id = match part {
        Some((_, names)) => match selector_state.part_host(dom, node_id, names) {
            Some(host) => host,
            None => return false,
        },
        None => node_id,
    };
    if host {
        if selector_state.host(dom) != Some(node_id) {
            return false;
        }
    } else if !selector_state.allows(node_id) {
        return false;
    }
    let node = &dom.nodes[node_id];
    let (tag, attrs) = match &node.node_type {
        NodeType::Element { tag, attrs } => (tag, attrs),
        NodeType::Text(_) | NodeType::Comment(_) => return false,
    };

    // Tag check.
    if let Some(sel_tag) = sel.tag {
        if sel_tag != *tag {
            return false;
        }
        // For custom/unknown elements, additionally verify that the raw tag name
        // matches. This prevents e.g. `a-analytics { }` from matching all unknown
        // elements — it should only match `<a-analytics>` nodes.
        if sel_tag == Tag::Unknown {
            if let Some(ref custom) = sel.custom_tag {
                let node_custom = attrs
                    .iter()
                    .find(|a| a.name == "\x00")
                    .map(|a| a.value.as_str());
                if node_custom != Some(custom.as_str()) {
                    return false;
                }
            }
        }
    }

    // ID check.
    if let Some(ref sel_id) = sel.id {
        let node_id_attr = attrs.iter().find(|a| eq_ignore_ascii_case(&a.name, "id"));
        match node_id_attr {
            Some(a) if &a.value == sel_id => {}
            _ => return false,
        }
    }

    // Class check: every selector class must be present on the node.
    if !sel.classes.is_empty() {
        let class_attr = attrs
            .iter()
            .find(|a| eq_ignore_ascii_case(&a.name, "class"));
        let class_str = match class_attr {
            Some(a) => &a.value,
            Option::None => return false,
        };
        for sc in &sel.classes {
            if !class_str.split_ascii_whitespace().any(|token| token == sc) {
                return false;
            }
        }
    }

    // Attribute selector check.
    for attr_sel in &sel.attrs {
        let node_attr = attrs
            .iter()
            .find(|a| eq_ignore_ascii_case(&a.name, &attr_sel.name));
        if !attribute_matches(attr_sel, node_attr.map(|a| a.value.as_str())) {
            return false;
        }
    }

    // Pseudo-class check.
    for (at, pc) in sel.pseudo_classes.iter().enumerate() {
        let node_id = if part.is_some_and(|(part, _)| at > part) { inner } else { node_id };
        if !pseudo_class_matches(pc, dom, node_id, selector_state) {
            return false;
        }
    }

    true
}

fn pseudo_class_matches(
    pc: &PseudoClass,
    dom: &Dom,
    node_id: NodeId,
    selector_state: &SelectorContext,
) -> bool {
    match pc {
        PseudoClass::Host => selector_state.host(dom) == Some(node_id),
        PseudoClass::HostMatches(list) => {
            selector_state.host(dom) == Some(node_id) && selector_state.matches_at_home(list, dom, node_id)
        }
        // `simple_matches` already went on to the slot.
        PseudoClass::Slotted(_) | PseudoClass::Part(_) => true,
        PseudoClass::Root => {
            // The tree starts with <html>. There is no node for the document.
            dom.nodes[node_id].parent.is_none()
        }
        PseudoClass::FirstChild => {
            if let Some(pid) = dom.nodes[node_id].parent {
                let children = &dom.nodes[pid].children;
                children
                    .iter()
                    .find(|&&c| matches!(dom.nodes[c].node_type, NodeType::Element { .. }))
                    == Some(&node_id)
            } else {
                false
            }
        }
        PseudoClass::LastChild => {
            if let Some(pid) = dom.nodes[node_id].parent {
                let children = &dom.nodes[pid].children;
                children
                    .iter()
                    .rev()
                    .find(|&&c| matches!(dom.nodes[c].node_type, NodeType::Element { .. }))
                    == Some(&node_id)
            } else {
                false
            }
        }
        PseudoClass::Nth(nth) => {
            if let (Some(pos), false) = (selector_state.positions.get(node_id), nth.of_type) {
                let place = if nth.from_end { pos.total + 1 - pos.index } else { pos.index };
                return pos.index != 0 && nth.matches(place);
            }
            sibling_place(dom, node_id, nth.from_end, nth.of_type).is_some_and(|at| nth.matches(at))
        }
        PseudoClass::FirstOfType => sibling_place(dom, node_id, false, true) == Some(1),
        PseudoClass::LastOfType => sibling_place(dom, node_id, true, true) == Some(1),
        PseudoClass::OnlyChild => [false, true]
            .iter()
            .all(|&end| sibling_place(dom, node_id, end, false) == Some(1)),
        PseudoClass::OnlyOfType => [false, true]
            .iter()
            .all(|&end| sibling_place(dom, node_id, end, true) == Some(1)),
        PseudoClass::Empty => in_state(dom, node_id, State::Empty),
        PseudoClass::Not(selectors) => {
            // :not(a, b, c) — matches if NONE of the listed selectors match.
            !selectors
                .iter()
                .any(|sel| selector_matches(sel, dom, node_id, selector_state))
        }
        PseudoClass::Checked => in_state(dom, node_id, State::Checked),
        PseudoClass::Disabled => in_state(dom, node_id, State::Disabled),
        PseudoClass::Enabled => in_state(dom, node_id, State::Enabled),
        // :is() — matches if any selector in the list matches.
        PseudoClass::Is(selectors) | PseudoClass::Where(selectors) => selectors
            .iter()
            .any(|sel| selector_matches(sel, dom, node_id, selector_state)),
        PseudoClass::Has(list) => list.iter().any(|chain| {
            relative_matches(dom, node_id, chain, selector_state)
        }),
        PseudoClass::FocusVisible => selector_state.state.focus_visible_node == Some(node_id),
        PseudoClass::FocusWithin => {
            selector_state.state.focused_node == Some(node_id)
                || has_descendant_node(dom, node_id, selector_state.state.focused_node)
        }
        PseudoClass::Modal => dom.modal_dialogs.contains(&node_id),
        PseudoClass::Defined => in_state(dom, node_id, State::Defined),
        PseudoClass::PlaceholderShown => in_state(dom, node_id, State::PlaceholderShown),
        PseudoClass::Hover => {
            selector_state.state.hovered_node == Some(node_id)
                || has_descendant_node(dom, node_id, selector_state.state.hovered_node)
        }
        PseudoClass::Active => {
            selector_state.state.active_node == Some(node_id)
                || has_descendant_node(dom, node_id, selector_state.state.active_node)
        }
        PseudoClass::Focus => selector_state.state.focused_node == Some(node_id),
        // Browsers restrict :visited matching for privacy; until we have a
        // history model, treat it as not matched.
        PseudoClass::Visited => false,
        PseudoClass::Link => in_state(dom, node_id, State::Link),
        // ── Form validation pseudo-classes (HTML §4.10.21) ──────────────────
        PseudoClass::Required => in_state(dom, node_id, State::Required),
        PseudoClass::Optional => in_state(dom, node_id, State::Optional),
        PseudoClass::ReadOnly => in_state(dom, node_id, State::ReadOnly),
        PseudoClass::ReadWrite => in_state(dom, node_id, State::ReadWrite),
        PseudoClass::Valid => {
            let tag = dom.tag(node_id);
            if !matches!(
                tag,
                Some(Tag::Input) | Some(Tag::Select) | Some(Tag::Textarea)
            ) {
                return false;
            }
            crate::dom::validate_form_control(dom, node_id).is_valid()
        }
        PseudoClass::Invalid => {
            let tag = dom.tag(node_id);
            if !matches!(
                tag,
                Some(Tag::Input) | Some(Tag::Select) | Some(Tag::Textarea)
            ) {
                return false;
            }
            !crate::dom::validate_form_control(dom, node_id).is_valid()
        }
        PseudoClass::InRange => {
            let tag = dom.tag(node_id);
            if tag != Some(Tag::Input) {
                return false;
            }
            let r = crate::dom::validate_form_control(dom, node_id);
            // :in-range matches if neither underflow nor overflow.
            !r.range_underflow && !r.range_overflow
        }
        PseudoClass::OutOfRange => {
            let tag = dom.tag(node_id);
            if tag != Some(Tag::Input) {
                return false;
            }
            let r = crate::dom::validate_form_control(dom, node_id);
            r.range_underflow || r.range_overflow
        }
        PseudoClass::Default => {
            // :default matches the default submit button or initially-checked checkbox/radio.
            let tag = dom.tag(node_id);
            if tag == Some(Tag::Input) {
                if let NodeType::Element { attrs, .. } = &dom.nodes[node_id].node_type {
                    let is_submit = attrs.iter().any(|a| {
                        eq_ignore_ascii_case(&a.name, "type")
                            && eq_ignore_ascii_case(&a.value, "submit")
                    });
                    let is_checked_default = attrs
                        .iter()
                        .any(|a| eq_ignore_ascii_case(&a.name, "checked"));
                    is_submit || is_checked_default
                } else {
                    false
                }
            } else if tag == Some(Tag::Button) {
                // First submit button is :default.
                true
            } else {
                false
            }
        }
        PseudoClass::Indeterminate => {
            let tag = dom.tag(node_id);
            if tag == Some(Tag::Progress) {
                // <progress> without value attribute is indeterminate.
                if let NodeType::Element { attrs, .. } = &dom.nodes[node_id].node_type {
                    !attrs.iter().any(|a| eq_ignore_ascii_case(&a.name, "value"))
                } else {
                    false
                }
            } else if tag == Some(Tag::Input) {
                if let NodeType::Element { attrs, .. } = &dom.nodes[node_id].node_type {
                    let input_type = attrs
                        .iter()
                        .find(|a| eq_ignore_ascii_case(&a.name, "type"))
                        .map(|a| a.value.as_str())
                        .unwrap_or("text");
                    if input_type == "checkbox" {
                        // Checkbox: indeterminate if has `indeterminate` attribute (set via JS).
                        attrs
                            .iter()
                            .any(|a| eq_ignore_ascii_case(&a.name, "indeterminate"))
                    } else if input_type == "radio" {
                        // Radio: indeterminate if no radio in the same name group is checked.
                        let name = attrs
                            .iter()
                            .find(|a| eq_ignore_ascii_case(&a.name, "name"))
                            .map(|a| a.value.as_str())
                            .unwrap_or("");
                        if name.is_empty() {
                            // No name group — check just this one.
                            !attrs
                                .iter()
                                .any(|a| eq_ignore_ascii_case(&a.name, "checked"))
                        } else {
                            // Check all radios with same name in the form.
                            !radio_group_has_checked(dom, node_id, name)
                        }
                    } else {
                        false
                    }
                } else {
                    false
                }
            } else {
                false
            }
        }
        PseudoClass::Unsupported => false,
    }
}

/// Check if any radio button with the given name in the form is checked.
fn radio_group_has_checked(dom: &Dom, radio_node: NodeId, name: &str) -> bool {
    // Find the parent <form> (or document root).
    let mut form_root = 0;
    let mut cur = dom.nodes[radio_node].parent;
    while let Some(pid) = cur {
        if dom.tag(pid) == Some(Tag::Form) {
            form_root = pid;
            break;
        }
        cur = dom.nodes[pid].parent;
    }
    // Walk all descendants of form_root looking for radio inputs with matching name.
    let mut stack = dom.nodes[form_root].children.clone();
    while let Some(nid) = stack.pop() {
        if dom.tag(nid) == Some(Tag::Input) {
            if let NodeType::Element { ref attrs, .. } = dom.nodes[nid].node_type {
                let is_radio = attrs.iter().any(|a| {
                    eq_ignore_ascii_case(&a.name, "type") && eq_ignore_ascii_case(&a.value, "radio")
                });
                if is_radio {
                    let n = attrs
                        .iter()
                        .find(|a| eq_ignore_ascii_case(&a.name, "name"))
                        .map(|a| a.value.as_str())
                        .unwrap_or("");
                    if n == name {
                        if attrs
                            .iter()
                            .any(|a| eq_ignore_ascii_case(&a.name, "checked"))
                        {
                            return true;
                        }
                    }
                }
            }
        }
        for &cid in dom.nodes[nid].children.iter().rev() {
            stack.push(cid);
        }
    }
    false
}

/// Walk forward from the subject. Matching an ordinary selector against
/// arbitrary descendants would also admit ancestors outside the subject.
fn relative_matches(
    dom: &Dom,
    anchor: NodeId,
    steps: &[(crate::css::Combinator, SimpleSelector)],
    state: &SelectorContext,
) -> bool {
    use crate::css::Combinator::*;
    if steps.is_empty() {
        return false;
    }
    let mut pending = vec![(anchor, 0usize)];
    // Overlapping ancestor and sibling chains can reach the same suffix
    // many times. Visit each (anchor, step) just once for complex arguments.
    let mut visited = BTreeSet::new();
    while let Some((node, index)) = pending.pop() {
        if steps.len() > 1 && !visited.insert((node, index)) {
            continue;
        }
        let (axis, selector) = &steps[index];
        let mut candidate = |child| {
            if !state.allows(child) {
                return false;
            }
            if simple_matches(selector, dom, child, state) {
                if index + 1 == steps.len() {
                    return true;
                }
                pending.push((child, index + 1));
            }
            if *axis == Descendant && !dom.nodes[child].children.is_empty() {
                pending.push((child, index));
            }
            false
        };
        match axis {
            Child | Descendant => {
                for &child in &dom.nodes[node].children {
                    if dom.tag(child).is_some() && candidate(child) {
                        return true;
                    }
                }
            }
            AdjacentSibling | GeneralSibling => {
                let Some(parent) = dom.nodes[node].parent else { continue };
                for &sibling in dom.nodes[parent].children.iter().skip_while(|&&n| n != node).skip(1) {
                    if dom.tag(sibling).is_none() {
                        continue;
                    }
                    if candidate(sibling) {
                        return true;
                    }
                    if *axis == AdjacentSibling {
                        break;
                    }
                }
            }
        }
    }
    false
}

fn has_descendant_node(dom: &Dom, root_id: NodeId, target: Option<NodeId>) -> bool {
    let Some(target_id) = target else {
        return false;
    };
    target_id != root_id && is_ancestor_or_self(dom, root_id, target_id)
}

fn element_has_attr(dom: &Dom, node_id: NodeId, name: &str) -> bool {
    let Some(node) = dom.nodes.get(node_id) else {
        return false;
    };
    let NodeType::Element { attrs, .. } = &node.node_type else {
        return false;
    };
    attrs.iter().any(|a| eq_ignore_ascii_case(&a.name, name))
}

fn element_has_screen_reader_only_class(dom: &Dom, node_id: NodeId) -> bool {
    let Some(class_attr) = dom.attr(node_id, "class") else {
        return false;
    };
    for class_name in [
        "sr-only",
        "visually-hidden",
        "screen-reader-only",
        "screenreader-only",
        "u-hidden-visually",
        "a11y-hidden",
    ] {
        if has_class(class_attr, class_name) {
            return true;
        }
    }
    false
}

fn ancestor_has_attr(dom: &Dom, node_id: NodeId, name: &str) -> bool {
    let mut cur = dom.nodes.get(node_id).and_then(|n| n.parent);
    while let Some(pid) = cur {
        if element_has_attr(dom, pid, name) {
            return true;
        }
        cur = dom.nodes.get(pid).and_then(|n| n.parent);
    }
    false
}

fn starts_with_ignore_case(haystack: &str, needle: &str) -> bool {
    if haystack.len() < needle.len() {
        return false;
    }
    haystack
        .get(..needle.len())
        .is_some_and(|prefix| eq_ignore_ascii_case(prefix, needle))
}

fn ends_with_ignore_case(haystack: &str, needle: &str) -> bool {
    if haystack.len() < needle.len() {
        return false;
    }
    haystack
        .get(haystack.len() - needle.len()..)
        .is_some_and(|suffix| eq_ignore_ascii_case(suffix, needle))
}

fn contains_ignore_case(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    if haystack.len() < needle.len() {
        return false;
    }
    for (i, _) in haystack.char_indices() {
        if i + needle.len() > haystack.len() {
            break;
        }
        if haystack
            .get(i..i + needle.len())
            .is_some_and(|part| eq_ignore_ascii_case(part, needle))
        {
            return true;
        }
    }
    false
}

/// Check if `class_str` (space-separated class list) contains `needle`
/// (case-insensitive).
fn has_class(class_str: &str, needle: &str) -> bool {
    for tok in class_str.split(|c: char| c == ' ' || c == '\t' || c == '\n') {
        if eq_ignore_ascii_case(tok, needle) {
            return true;
        }
    }
    false
}

fn has_skip_link_class(class_str: &str) -> bool {
    for tok in class_str.split(|c: char| c == ' ' || c == '\t' || c == '\n') {
        if eq_ignore_ascii_case(tok, "skip-link")
            || eq_ignore_ascii_case(tok, "skiplink")
            || eq_ignore_ascii_case(tok, "skip-to-content")
        {
            return true;
        }
    }
    false
}

fn has_visually_hidden_class(class_str: &str) -> bool {
    for tok in class_str.split_ascii_whitespace() {
        if eq_ignore_ascii_case(tok, "sr-only")
            || eq_ignore_ascii_case(tok, "visually-hidden")
            || eq_ignore_ascii_case(tok, "screen-reader-text")
            || eq_ignore_ascii_case(tok, "u-hidden-visually")
        {
            return true;
        }
    }
    false
}

fn is_unfocused_skip_link(
    tag: Tag,
    attrs: &[crate::dom::Attr],
    node_id: NodeId,
    selector_state: &SelectorState,
) -> bool {
    if tag != Tag::A || selector_state.focused_node == Some(node_id) {
        return false;
    }

    let mut has_skip_class = false;
    let mut has_fragment_href = false;
    for attr in attrs {
        if eq_ignore_ascii_case(&attr.name, "class") && has_skip_link_class(&attr.value) {
            has_skip_class = true;
        } else if eq_ignore_ascii_case(&attr.name, "href")
            && attr.value.trim_start().starts_with('#')
        {
            has_fragment_href = true;
        }
    }

    has_skip_class && has_fragment_href
}

#[derive(Clone)]
struct ActiveContainer {
    /// In the tree. All that follows deeper is inside.
    depth: u32,
    names: Vec<String>,
    inline_size: i32,
    block_size: i32,
}

fn is_ancestor_or_self(dom: &Dom, ancestor: NodeId, node_id: NodeId) -> bool {
    let mut cur = Some(node_id);
    while let Some(id) = cur {
        if id == ancestor {
            return true;
        }
        cur = dom.nodes.get(id).and_then(|n| n.parent);
    }
    false
}

fn estimated_content_inline_size(style: &ComputedStyle, available_inline_size: i32) -> i32 {
    let border_pad = style.padding_left
        + style.padding_right
        + style.border_left.width
        + style.border_right.width;
    let margin = style.margin_left.max(0) + style.margin_right.max(0);
    let base = if let Some(width) = style.width {
        width
    } else if let Some(pct) = style.width_pct {
        crate::css::deferred::percent_of(available_inline_size.max(0), pct)
    } else if let Some((px, pct)) = style.mixed.width_calc {
        px / 100 + crate::css::deferred::percent_of(available_inline_size.max(0), pct)
    } else {
        (available_inline_size - margin).max(0)
    };
    if style.box_sizing == BoxSizing::BorderBox {
        (base - border_pad).max(0)
    } else {
        base.max(0)
    }
}

fn estimated_content_block_size(style: &ComputedStyle, available_block_size: i32) -> i32 {
    let border_pad = style.padding_top
        + style.padding_bottom
        + style.border_top.width
        + style.border_bottom.width;
    let base = if let Some(height) = style.height {
        height
    } else if let Some(pct) = style.height_pct {
        crate::css::deferred::percent_of(available_block_size.max(0), pct)
    } else if let Some((px, pct)) = style.mixed.height_calc {
        px / 100 + crate::css::deferred::percent_of(available_block_size.max(0), pct)
    } else {
        available_block_size.max(0)
    };
    if style.box_sizing == BoxSizing::BorderBox {
        (base - border_pad).max(0)
    } else {
        base.max(0)
    }
}

fn container_query_matches(query: &ContainerQuery, containers: &[ActiveContainer]) -> bool {
    let container = containers.iter().rev().find(|container| {
        if let Some(ref wanted_name) = query.name {
            container
                .names
                .iter()
                .any(|name| eq_ignore_ascii_case(name, wanted_name))
        } else {
            true
        }
    });
    container.is_some_and(|container| {
        query.condition.evaluate(container.inline_size as f32, container.block_size as f32) == Some(true)
    }) && query.outer.as_ref().is_none_or(|outer| container_query_matches(outer, containers))
}

// ---------------------------------------------------------------------------

/// Elements without a tag of their own keep their name in an attribute.
fn same_type(dom: &Dom, a: NodeId, b: NodeId) -> bool {
    dom.tag(a) == dom.tag(b)
        && (dom.tag(a) != Some(Tag::Unknown) || dom.attr(a, "\0") == dom.attr(b, "\0"))
}

/// Position among the sibling elements, counted from one.
fn sibling_place(dom: &Dom, id: NodeId, from_end: bool, of_type: bool) -> Option<u32> {
    let children = &dom.nodes[dom.nodes[id].parent?].children;
    let mut place = 0;
    let mut reached = |&&child: &&NodeId| {
        place += (dom.tag(child).is_some() && (!of_type || same_type(dom, child, id))) as u32;
        child == id
    };
    let found = if from_end { children.iter().rev().find(&mut reached) } else { children.iter().find(&mut reached) };
    found.map(|_| place)
}
