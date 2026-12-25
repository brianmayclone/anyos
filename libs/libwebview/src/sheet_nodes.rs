//! The few nodes of a document that can hold style sheets, found without
//! visiting the whole document again after each change.

use crate::dom::{Dom, NodeType, Tag};
use alloc::{collections::{BTreeMap, BTreeSet}, vec::Vec};

#[derive(Default)]
pub(crate) struct SheetNodes {
    seen: crate::nodes::Seen,
    /// `<style>` and `<link>` elements, connected or not.
    owners: BTreeSet<usize>,
    /// Shadow roots, which scripts can give sheets.
    roots: BTreeSet<usize>,
    /// Marks of the `<style>` elements and their text when it was last read.
    texts: BTreeMap<usize, u64>,
    /// Marks of everything above the owners, and the order they had.
    placed: (u64, Vec<usize>),
}

fn mix(hash: u64, value: u64) -> u64 {
    (hash ^ value).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29)
}

impl SheetNodes {
    pub fn update(&mut self, dom: &Dom) {
        match self.seen.update(dom) {
            Some(changed) => changed.into_iter().for_each(|id| self.look_at(dom, id)),
            None => {
                self.owners.clear();
                self.roots.clear();
                (0..dom.nodes.len()).for_each(|id| self.look_at(dom, id));
            }
        }
    }

    fn look_at(&mut self, dom: &Dom, id: usize) {
        for (set, member) in [
            (&mut self.owners, matches!(dom.tag(id), Some(Tag::Style | Tag::Link))),
            (&mut self.roots, dom.is_shadow_root(id)),
        ] {
            if member {
                set.insert(id);
            } else if !set.is_empty() {
                set.remove(&id);
            }
        }
    }

    /// In the order of their numbers.
    pub fn owners(&self) -> impl Iterator<Item = usize> + '_ {
        self.owners.iter().copied()
    }

    /// Whether a `<style>` element has the same attributes and text as at the
    /// last call. Only counts for sheets that are `untouched` by scripts.
    pub fn keeps_text(&mut self, dom: &Dom, id: usize, untouched: bool) -> bool {
        let marks = dom.nodes.marks();
        let children = &dom.nodes[id].children;
        if !untouched || !children.iter().all(|&child| matches!(dom.nodes[child].node_type, NodeType::Text(_))) {
            self.texts.remove(&id);
            return false;
        }
        // Mixed from the start: two neighbouring numbers alone cancel out.
        let print = children.iter().fold(mix(1, marks[id]), |print, &child| mix(print, marks[child]));
        self.texts.insert(id, print) == Some(print)
    }

    /// The connected owners in tree order.
    pub fn places(&mut self, dom: &Dom) -> Vec<usize> {
        let marks = dom.nodes.marks();
        let mut print = 0;
        for id in self.owners() {
            print = mix(print, id as u64);
            let mut at = dom.nodes[id].parent;
            while let Some(id) = at {
                print = mix(print, marks[id]);
                at = dom.nodes[id].parent;
            }
        }
        if self.placed.0 != print {
            self.placed = (print, self.find_places(dom));
        }
        #[cfg(test)]
        assert_eq!(self.placed.1, self.find_places(dom));
        self.placed.1.clone()
    }

    fn find_places(&self, dom: &Dom) -> Vec<usize> {
        let mut index = BTreeMap::new();
        let mut path = |mut id: usize| {
            let mut path = Vec::new();
            while let Some(parent) = dom.nodes[id].parent {
                path.push(*index.entry(id).or_insert_with(|| {
                    dom.nodes[parent].children.iter().position(|&child| child == id).unwrap_or(usize::MAX)
                }));
                id = parent;
            }
            path.reverse();
            path
        };
        let mut owners: Vec<_> = self.owners().filter(|&id| dom.is_connected(id)).map(|id| (path(id), id)).collect();
        owners.sort_unstable();
        owners.into_iter().map(|(_, id)| id).collect()
    }

    pub fn roots(&self) -> Vec<usize> {
        self.roots.iter().copied().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::SheetNodes;
    use crate::dom::{Attr, Dom, NodeType, Tag};

    fn element(tag: Tag, attr: Option<&str>) -> NodeType {
        let attrs = attr.map(|name| Attr { name: name.into(), value: "open".into() });
        NodeType::Element { tag, attrs: attrs.into_iter().collect() }
    }

    #[test]
    fn a_new_text_is_noticed_whatever_the_marks_are() {
        for (old, new) in (0..64u64).flat_map(|old| (0..64u64).map(move |new| (old, new))) {
            if old == new {
                continue;
            }
            let (mut dom, mut known) = (Dom::new(), SheetNodes::default());
            let style = dom.add_node(element(Tag::Style, None), None);
            let text = dom.add_node(NodeType::Text("a{}".into()), Some(style));
            dom.nodes.set_mark(style, old);
            dom.nodes.set_mark(text, old + 1);
            assert!(!known.keeps_text(&dom, style, true));
            assert!(known.keeps_text(&dom, style, true));
            dom.nodes.set_mark(style, new);
            dom.nodes.set_mark(text, new + 1);
            assert!(!known.keeps_text(&dom, style, true), "{old} {new}");
        }
    }

    #[test]
    fn follows_new_and_changed_nodes_and_other_documents() {
        let (mut dom, mut known) = (Dom::new(), SheetNodes::default());
        let check = |known: &mut SheetNodes, dom: &Dom, owners: &[usize], roots: &[usize]| {
            known.update(dom);
            assert_eq!(known.owners().collect::<Vec<_>>(), owners);
            assert_eq!(known.roots(), roots);
        };
        dom.add_node(element(Tag::Html, None), None);
        dom.add_node(element(Tag::Style, None), Some(0));
        check(&mut known, &dom, &[1], &[]);
        dom.add_node(element(Tag::Template, Some("\0shadow")), Some(0));
        dom.add_node(element(Tag::Link, None), Some(0));
        check(&mut known, &dom, &[1, 3], &[2]);
        dom.set_node_type(1, element(Tag::Div, None));
        check(&mut known, &dom, &[3], &[2]);
        let mut other = Dom::new();
        other.add_node(element(Tag::Link, None), None);
        check(&mut known, &other, &[0], &[]);
    }
}
