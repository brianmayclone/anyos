//! Elements as properties of the window (HTML, 7.2.2.3) and of the document
//! (HTML, 3.1.6): `document.order` is the form with this name.
use super::*;
use super::query::Query;
use crate::js::{lists, live_attribute, read_tag_name, DomBridge};

#[derive(Clone, Copy, PartialEq)]
pub(in crate::js) enum Of {
    Window,
    Document,
}

impl Of {
    fn shows(self, tag: &str, id: Option<&str>, name: Option<&str>, wanted: &str) -> bool {
        let tag = |names: &[&str]| names.iter().any(|name| tag.eq_ignore_ascii_case(name));
        if name == Some(wanted) && tag(&["form", "img", "iframe", "embed", "object"]) {
            return true;
        }
        id == Some(wanted) && match self {
            Self::Window => true,
            Self::Document => tag(&["object"]) || tag(&["img"]) && name.is_some_and(|name| !name.is_empty()),
        }
    }

    /// With each node whether it is in the document, if the queued changes tell.
    fn nodes(self, bridge: &DomBridge, wanted: &str) -> Vec<(i64, Option<bool>)> {
        let dom = bridge.dom();
        let committed = dom.nodes_with_name(wanted);
        if committed.is_empty() && bridge.mutations.is_empty() {
            return Vec::new();
        }
        let scratch = selector::Query::live(bridge, 0);
        let pending = &scratch.pending;
        let mut nodes: Vec<usize> = committed.into_iter().chain(pending.changed()).filter(|&node| {
            let Some(tag) = dom.tag(node) else { return false };
            self.shows(tag.tag_name(), pending.attr(dom, node, "id"), pending.attr(dom, node, "name"), wanted)
        }).collect();
        nodes.sort_unstable();
        nodes.dedup();
        let created = bridge.virtual_nodes.open(&bridge.real_node_ids, usize::MAX, |node| {
            let attr = |wanted: &str| {
                node.attrs.iter().find(|(name, _)| name.eq_ignore_ascii_case(wanted)).map(|(_, value)| value.as_str())
            };
            self.shows(&node.tag, attr("id"), attr("name"), wanted)
        }).unwrap_or_default();
        nodes.into_iter().map(|node| node as i64).chain(created)
            .map(|node| (node, Query::in_document(bridge, pending, node)))
            .collect()
    }

    /// The element of this name, the window of a frame, or for the document
    /// a collection of several elements.
    pub(in crate::js) fn find(self, vm: &mut Vm, wanted: &str) -> Option<JsValue> {
        if wanted.is_empty() || wanted.starts_with(['\0', '#']) || wanted.starts_with("__") {
            return None;
        }
        let nodes: Vec<i64> = self.nodes(get_bridge(vm)?, wanted).into_iter().filter(|&(node, inside)| {
            inside.unwrap_or_else(|| {
                let element = element::make_element(vm, node);
                vm.get_property_invoking_getter(&element, "isConnected").to_boolean()
            })
        }).map(|(node, _)| node).collect();
        let first = *nodes.first()?;
        if self == Self::Document && nodes.len() > 1 {
            let elements = nodes.into_iter().map(|node| element::make_element(vm, node)).collect();
            return Some(lists::make(vm, lists::List::Collection, elements));
        }
        let element = element::make_element(vm, first);
        let frame = read_tag_name(vm, first).eq_ignore_ascii_case("iframe")
            && !matches!(live_attribute(vm, first, "id"), JsValue::String(id) if id == wanted && self == Self::Window);
        Some(if frame { vm.get_property_invoking_getter(&element, "contentWindow") } else { element })
    }
}
