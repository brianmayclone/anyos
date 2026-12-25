//! The few nodes of a document that can hold style sheets, found without
//! visiting the whole document again after each change.

use crate::dom::{Dom, Tag};
use alloc::{collections::{BTreeMap, BTreeSet}, vec::Vec};

#[derive(Default)]
pub(crate) struct SheetNodes {
    seen: crate::nodes::Seen,
    /// `<style>` and `<link>` elements, connected or not.
    owners: BTreeSet<usize>,
    /// Shadow roots, which scripts can give sheets.
    roots: BTreeSet<usize>,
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

    /// The connected owners in tree order.
    pub fn places(&self, dom: &Dom) -> Vec<usize> {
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
