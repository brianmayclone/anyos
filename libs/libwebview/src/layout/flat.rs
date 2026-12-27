//! The tree that layout works on.
//!
//! It differs from the document in two places. A host shows its shadow tree,
//! whose slots take in the children of the host, see
//! https://drafts.csswg.org/css-scoping/#flattening. Elements with
//! `display: contents` make way for their children.

use super::is_svg;
use crate::{
    dom::{Dom, NodeId, NodeType},
    style::{ComputedStyle, Display, PseudoStyles},
};
use alloc::{collections::BTreeMap, vec::Vec};

/// Which nodes the slots of all shadow trees take in.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct Slots {
    roots: BTreeMap<NodeId, NodeId>,
    slots: BTreeMap<NodeId, Vec<NodeId>>,
    assigned: BTreeMap<NodeId, NodeId>,
    /// Whether the document has shadow roots at all.
    shadows: bool,
}

impl Slots {
    pub fn new(dom: &Dom) -> Self {
        let shadows = dom.shadow_roots();
        let mut found = Self { shadows: !shadows.is_empty(), ..Self::default() };
        for root in shadows {
            let Some(host) = dom.nodes[root].parent.filter(|&host| dom.nodes[host].children.contains(&root)) else {
                continue;
            };
            found.roots.insert(host, root);
            // The first slot of a name in tree order gets the nodes.
            let mut names: BTreeMap<&str, NodeId> = BTreeMap::new();
            let mut pending: Vec<NodeId> = dom.nodes[root].children.iter().rev().copied().collect();
            while let Some(id) = pending.pop() {
                if dom.raw_tag_name(id) == Some("slot") {
                    found.slots.insert(id, Vec::new());
                    names.entry(dom.attr(id, "name").unwrap_or("")).or_insert(id);
                }
                // Shadow trees below have slots of their own.
                pending.extend(dom.nodes[id].children.iter().rev().filter(|&&child| !dom.is_shadow_root(child)));
            }
            for &child in dom.nodes[host].children.iter().filter(|&&child| child != root) {
                let name = match &dom.nodes[child].node_type {
                    NodeType::Element { .. } => dom.attr(child, "slot").unwrap_or(""),
                    NodeType::Text(_) => "",
                    NodeType::Comment(_) => continue,
                };
                if let Some(&slot) = names.get(name) {
                    found.slots.entry(slot).or_default().push(child);
                    found.assigned.insert(child, slot);
                }
            }
        }
        found
    }

    pub fn is_empty(&self) -> bool {
        self.roots.is_empty()
    }

    /// The slot around an assigned node, otherwise its parent.
    pub fn parent(&self, dom: &Dom, id: NodeId) -> Option<NodeId> {
        self.assigned.get(&id).copied().or(dom.nodes.get(id)?.parent)
    }

    /// The node that styles are inherited from. Shadow roots have no style, so
    /// it is the host for what stands directly in one.
    pub fn style_parent(&self, dom: &Dom, id: NodeId) -> Option<NodeId> {
        if !self.shadows {
            return dom.nodes.get(id)?.parent;
        }
        let parent = self.parent(dom, id)?;
        if dom.is_shadow_root(parent) { dom.nodes[parent].parent } else { Some(parent) }
    }

    /// The element whose box is around that of `id`: slots, shadow roots and
    /// others with `display: contents` have none.
    pub fn box_parent(&self, dom: &Dom, styles: &[crate::style::ComputedStyle], id: NodeId) -> Option<NodeId> {
        let mut above = self.parent(dom, id);
        while let Some(id) = above.filter(|&id| styles.get(id).is_some_and(|style| style.display == crate::style::Display::Contents)) {
            above = self.parent(dom, id);
        }
        above
    }

    /// Like `parent`, for a single node without the slots of the document.
    pub fn parent_of(dom: &Dom, id: NodeId) -> Option<NodeId> {
        let host = dom.nodes.get(id)?.parent?;
        let Some(&root) = dom.nodes[host].children.iter().find(|&&child| dom.is_shadow_root(child)).filter(|&&root| root != id) else {
            return Some(host);
        };
        let name = dom.attr(id, "slot").unwrap_or("");
        let mut pending = alloc::vec![root];
        while let Some(node) = pending.pop() {
            if dom.raw_tag_name(node) == Some("slot") && dom.attr(node, "name").unwrap_or("") == name {
                return Some(node);
            }
            pending.extend(dom.nodes[node].children.iter().rev().filter(|&&child| !dom.is_shadow_root(child)));
        }
        Some(host)
    }

    pub fn slot(&self, id: NodeId) -> Option<NodeId> {
        self.assigned.get(&id).copied()
    }

    pub fn nodes(&self, slot: NodeId) -> &[NodeId] {
        self.slots.get(&slot).map_or(&[], Vec::as_slice)
    }

    /// The shadow tree of a host.
    pub fn root(&self, host: NodeId) -> Option<NodeId> {
        self.roots.get(&host).copied()
    }

    /// What a slot takes in, which its own node does not tell.
    pub fn assigned(&self) -> impl Iterator<Item = (NodeId, &[NodeId])> {
        self.slots.iter().map(|(&slot, nodes)| (slot, nodes.as_slice()))
    }

    fn children<'a>(&'a self, dom: &'a Dom, id: NodeId) -> &'a [NodeId] {
        if let Some(&root) = self.roots.get(&id) {
            return &dom.nodes[root].children;
        }
        match self.slots.get(&id) {
            Some(nodes) if !nodes.is_empty() => nodes,
            _ => &dom.nodes[id].children,
        }
    }
}

/// Child lists that differ from the document.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct FlatTree {
    pub(super) slots: Slots,
    lists: BTreeMap<NodeId, Vec<NodeId>>,
}

impl FlatTree {
    pub fn new(dom: &Dom, styles: &[ComputedStyle], pseudo: &PseudoStyles) -> Self {
        let slots = Slots::new(dom);
        let mut lists = BTreeMap::new();
        // Generated content keeps the element in the tree. SVG markup is
        // stored as text, which must not become visible.
        let vanishes = |id: NodeId| {
            styles.get(id).is_some_and(|style| style.display == Display::Contents)
                && dom.tag(id).is_some() && !is_svg(dom, id)
                && [&pseudo.before, &pseudo.after].iter().all(|made| made.get(id).is_none_or(Option::is_none))
        };
        let mut changed: Vec<NodeId> = slots.roots.keys().chain(slots.slots.keys()).copied().collect();
        changed.extend((0..styles.len().min(dom.nodes.len())).filter(|&id| vanishes(id))
            .filter_map(|id| slots.parent(dom, id)));
        for parent in changed {
            lists.entry(parent).or_insert_with(|| {
                let mut list = Vec::new();
                let mut pending: Vec<NodeId> = slots.children(dom, parent).iter().rev().copied().collect();
                while let Some(id) = pending.pop() {
                    if vanishes(id) {
                        pending.extend(slots.children(dom, id).iter().rev());
                    } else {
                        list.push(id);
                    }
                }
                list
            });
        }
        Self { slots, lists }
    }

    pub fn children<'a>(&'a self, dom: &'a Dom, id: NodeId) -> &'a [NodeId] {
        if self.lists.is_empty() {
            return &dom.nodes[id].children;
        }
        self.lists.get(&id).map_or(&dom.nodes[id].children, |list| list)
    }
}
