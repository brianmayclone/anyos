//! The nodes of a document, each with a mark of its last change.

use crate::dom::DomNode;
use alloc::vec::Vec;
use core::{
    ops::{Deref, Index, IndexMut},
    sync::atomic::{AtomicU64, Ordering},
};

/// Every way to change a node goes through this list and gives the node a new
/// mark. No mark is ever used twice, in no document. Nodes with the same mark
/// therefore have the same content, also in a copy of the document.
#[derive(Default)]
pub struct Nodes {
    list: Vec<DomNode>,
    marks: Vec<u64>,
}

fn new_mark() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

impl Nodes {
    pub const fn new() -> Self {
        Self { list: Vec::new(), marks: Vec::new() }
    }

    pub fn push(&mut self, node: DomNode) {
        self.list.push(node);
        self.marks.push(new_mark());
    }

    pub fn truncate(&mut self, count: usize) {
        self.list.truncate(count);
        self.marks.truncate(count);
    }

    pub fn get_mut(&mut self, id: usize) -> Option<&mut DomNode> {
        let node = self.list.get_mut(id)?;
        self.marks[id] = new_mark();
        Some(node)
    }

    pub(crate) fn marks(&self) -> &[u64] {
        &self.marks
    }

    /// The node has become equal to the one with this mark.
    pub(crate) fn set_mark(&mut self, id: usize, mark: u64) {
        self.marks[id] = mark;
    }
}

impl Deref for Nodes {
    type Target = [DomNode];

    #[inline]
    fn deref(&self) -> &[DomNode] {
        &self.list
    }
}

impl Index<usize> for Nodes {
    type Output = DomNode;

    #[inline]
    fn index(&self, id: usize) -> &DomNode {
        &self.list[id]
    }
}

impl IndexMut<usize> for Nodes {
    #[inline]
    fn index_mut(&mut self, id: usize) -> &mut DomNode {
        let node = &mut self.list[id];
        self.marks[id] = new_mark();
        node
    }
}

impl<'a> IntoIterator for &'a Nodes {
    type Item = &'a DomNode;
    type IntoIter = core::slice::Iter<'a, DomNode>;

    fn into_iter(self) -> Self::IntoIter {
        self.list.iter()
    }
}

/// Which nodes changed since someone looked at them.
#[derive(Clone, Default)]
pub(crate) struct Seen {
    marks: Vec<u64>,
    modal: Vec<usize>,
}

impl Seen {
    /// The changed nodes, or None if all of them have to be looked at.
    pub fn update(&mut self, dom: &crate::dom::Dom) -> Option<Vec<usize>> {
        let marks = dom.nodes.marks();
        let whole = self.marks.is_empty() || self.marks.len() > marks.len() || self.modal != dom.modal_dialogs;
        let changed = (!whole).then(|| {
            (0..marks.len()).filter(|&id| self.marks.get(id) != Some(&marks[id])).collect()
        });
        if whole || changed.as_ref().is_some_and(|changed: &Vec<usize>| !changed.is_empty()) {
            self.marks.clear();
            self.marks.extend_from_slice(marks);
            self.modal.clone_from(&dom.modal_dialogs);
        }
        changed
    }
}

/// The shadow roots of a document.
#[derive(Default)]
pub(crate) struct ShadowRoots {
    marks: Vec<u64>,
    known: alloc::collections::BTreeSet<usize>,
}

impl ShadowRoots {
    pub fn update(&mut self, dom: &crate::dom::Dom) -> Vec<usize> {
        let marks = dom.nodes.marks();
        if self.marks != marks {
            self.known.split_off(&marks.len());
            for (id, mark) in marks.iter().enumerate() {
                if self.marks.get(id) == Some(mark) {
                    continue;
                }
                if dom.is_shadow_root(id) {
                    self.known.insert(id);
                } else if !self.known.is_empty() {
                    self.known.remove(&id);
                }
            }
            self.marks.clear();
            self.marks.extend_from_slice(marks);
        }
        self.known.iter().copied().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::Seen;
    use crate::dom::{Dom, NodeType};

    fn text(dom: &mut Dom, text: &str) -> usize {
        dom.add_node(NodeType::Text(text.into()), None)
    }

    #[test]
    fn only_changed_nodes_are_reported() {
        let (mut dom, mut seen) = (Dom::new(), Seen::default());
        let first = text(&mut dom, "a");
        let second = text(&mut dom, "b");
        assert_eq!(seen.update(&dom), None);
        assert_eq!(seen.update(&dom), Some(vec![]));
        dom.set_text(second, "c");
        let third = text(&mut dom, "d");
        assert_eq!(seen.update(&dom), Some(vec![second, third]));
        dom.modal_dialogs.push(first);
        assert_eq!(seen.update(&dom), None);
    }

    #[test]
    fn shadow_roots_follow_the_document() {
        let mut dom = Dom::new();
        let element = |attrs| NodeType::Element { tag: crate::dom::Tag::Div, attrs };
        let shadow = || vec![crate::dom::Attr { name: "\0shadow".into(), value: "open".into() }];
        let host = dom.add_node(element(vec![]), None);
        assert_eq!(dom.shadow_roots(), []);
        let root = dom.add_node(element(shadow()), Some(host));
        let last = dom.add_node(element(shadow()), Some(root));
        assert_eq!(dom.shadow_roots(), [root, last]);
        dom.nodes[root].node_type = element(vec![]);
        assert_eq!(dom.shadow_roots(), [last]);
        dom.nodes.truncate(last);
        assert_eq!(dom.shadow_roots(), []);
        dom.nodes[host].node_type = element(shadow());
        assert_eq!(dom.shadow_roots(), [host]);
    }

    #[test]
    fn documents_that_went_apart_have_different_marks() {
        let (mut a, mut b, mut seen) = (Dom::new(), Dom::new(), Seen::default());
        for dom in [&mut a, &mut b] {
            text(dom, "a");
            text(dom, "b");
        }
        for id in 0..2 {
            let mark = a.nodes.marks()[id];
            b.nodes.set_mark(id, mark);
        }
        seen.update(&a);
        assert_eq!(seen.update(&b), Some(vec![]));
        b.set_text(0, "x");
        a.set_text(1, "y");
        assert_eq!(seen.update(&b), Some(vec![0]));
        assert_eq!(seen.update(&a), Some(vec![0, 1]));
    }
}
