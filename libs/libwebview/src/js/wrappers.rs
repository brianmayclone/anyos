// SPDX-License-Identifier: MIT
//! Script objects of DOM nodes by node ID.

use super::element::parsed::NodeMembers;
use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use alloc::string::String;
use libjs::value::JsObject;
use libjs::JsValue;

/// Every access from script to a node ends here, and replacing markup visits
/// each removed node. IDs of committed nodes are positions in the DOM arena,
/// so they address their object directly. Nodes that a script has created
/// but not yet committed have negative IDs.
#[derive(Default)]
pub(crate) struct Wrappers {
    nodes: Vec<Option<JsValue>>,
    others: BTreeMap<i64, JsValue>,
    len: usize,
    /// The first element of each tag, see `element_from_template`.
    templates: BTreeMap<String, JsObject>,
    parsed: Option<NodeMembers>,
}

/// Larger IDs do not come from a DOM arena.
const MAX_NODES: usize = 1 << 24;

fn position(id: i64) -> Option<usize> {
    usize::try_from(id).ok().filter(|&at| at < MAX_NODES)
}

impl Wrappers {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    pub fn get(&self, id: &i64) -> Option<&JsValue> {
        match position(*id) {
            Some(at) => self.nodes.get(at)?.as_ref(),
            None => self.others.get(id),
        }
    }

    #[cfg(test)]
    pub fn contains_key(&self, id: &i64) -> bool {
        self.get(id).is_some()
    }

    pub fn insert(&mut self, id: i64, wrapper: JsValue) -> Option<JsValue> {
        let previous = match position(id) {
            Some(at) => {
                if at >= self.nodes.len() {
                    self.nodes.resize(at + 1, None);
                }
                self.nodes[at].replace(wrapper)
            }
            None => self.others.insert(id, wrapper),
        };
        self.len += usize::from(previous.is_none());
        previous
    }

    pub fn remove(&mut self, id: &i64) -> Option<JsValue> {
        let previous = match position(*id) {
            Some(at) => self.nodes.get_mut(at)?.take(),
            None => self.others.remove(id),
        };
        self.len -= usize::from(previous.is_some());
        previous
    }

    pub fn add_template(&mut self, tag_name: String, element: JsObject) {
        self.templates.entry(tag_name).or_insert(element);
    }

    pub fn template(&self, tag_name: &str) -> Option<JsObject> {
        let mut element = self.templates.get(tag_name)?.clone();
        // Cached lookups must not take the copy for the original.
        element.invalidate_shape();
        Some(element)
    }

    /// Members of nodes in documents without a browsing context.
    pub fn parsed_members(&mut self, create: impl FnOnce() -> NodeMembers) -> NodeMembers {
        self.parsed.get_or_insert_with(create).clone()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn into_values(self) -> impl Iterator<Item = JsValue> {
        self.others.into_values().chain(self.nodes.into_iter().flatten())
    }
}
