// SPDX-License-Identifier: MIT
//! Script objects of DOM nodes by node ID.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use alloc::string::String;
use libjs::value::{JsObject, Property};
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
    /// The names under which nodes refer to each other. Every node shares
    /// the text of its names with these.
    links: Option<JsObject>,
    /// Scripts that can still start and have not been in the document yet.
    pub waiting_scripts: Vec<i64>,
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

    /// Give `node` those of `names` that it does not have yet, all empty.
    /// The caller sets them next.
    pub fn add_links(&mut self, node: &mut JsObject, names: &[&str]) {
        let links = self.links.get_or_insert_with(JsObject::new);
        for name in names {
            if node.properties.contains_key(name) {
                continue;
            }
            if !links.properties.contains_key(name) {
                links.properties.insert(String::from(*name), Property::hidden(JsValue::Null));
            }
            if let Some((shared, _)) = links.properties.get_key_value(name) {
                node.properties.insert_key(shared.clone(), Property::hidden(JsValue::Null));
            }
        }
        node.invalidate_shape();
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn into_values(self) -> impl Iterator<Item = JsValue> {
        self.others.into_values().chain(self.nodes.into_iter().flatten())
    }
}

#[cfg(all(test, feature = "host"))]
#[test]
fn copied_nodes_and_events_do_not_know_each_other() {
    let mut page = crate::WebView::new_headless(300, 200);
    page.set_html_no_js("<body><p id=a></p><p id=b></p></body>");
    page.execute_js(&[String::from(r#"
        const [a, b] = ['a', 'b'].map(id => document.getElementById(id)), seen = [];
        for (const p of [a, b]) p.addEventListener('click', e => { seen.push(e); e.mark = p.id; });
        a.click(); b.click();
        console.log(seen[0] !== seen[1], seen[0].target === a, seen[1].target === b, seen[0].mark, seen[1].mark,
                    seen[1] instanceof MouseEvent);
        const one = document.createTextNode('one'); one.own = 1; a.append(one);
        const two = document.createTextNode('second');
        console.log(one.parentNode === a, two.parentNode, two.own, one.data, two.data, two.length, two instanceof Text);
        const i = document.createElement('i'), last = document.createTextNode('x');
        a.append(i, two, last);
        console.log(one.nextSibling === i, i.previousSibling === one, i.nextElementSibling, i.nextSibling === two,
                    last.previousElementSibling === i, a.lastChild === last, Object.keys(i).length);
        i.remove();
        console.log(i.parentNode, i.nextSibling, one.nextSibling === two, a.childElementCount);
    "#)]);
    assert_eq!(page.js_console(), [
        "true true true a b true",
        "true null undefined one second 6 true",
        "true true null true true true 0",
        "null null true 0",
    ]);
}
