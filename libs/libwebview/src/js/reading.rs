//! What scripts read from the document, with changes that wait to be applied.
use super::*;

/// Live reads for content attribute accessors. Avoid scanning the mutation
/// list for every default property when constructing a new element wrapper.
pub(super) fn live_attribute(vm: &mut Vm, node_id: i64, name: &str) -> JsValue {
    get_bridge(vm).map_or(JsValue::Null, |bridge| attribute_in(bridge, node_id, name))
}

/// The attribute with everything that scripts have changed so far.
pub(super) fn attribute_in(bridge: &DomBridge, node_id: i64, name: &str) -> JsValue {
    let value = written_attribute(bridge, node_id, name);
    if name.eq_ignore_ascii_case("style") {
        let raw = if let JsValue::String(text) = &value { text.as_str() } else { "" };
        if let Some(css) = bridge.resolve_node_id(node_id).and_then(|id| element::inline_style::with_writes(bridge, id, raw)) {
            return JsValue::String(css.into());
        }
    }
    value
}

/// Without the properties that scripts set in the style attribute.
pub(super) fn written_attribute(bridge: &DomBridge, node_id: i64, name: &str) -> JsValue {
    if let Some(nid) = bridge.resolve_node_id(node_id) {
        // Parsed nodes and already committed wrappers read from a snapshot.
        // Consult pending writes newest-first, including a virtual alias
        // that may have been assigned an arena ID in an earlier batch.
        for change in bridge.mutations.iter().rev() {
            match change {
                DomMutation::SetAttribute { node_id, name: key, value }
                    if key.eq_ignore_ascii_case(name) && bridge.resolve_node_id(*node_id) == Some(nid) =>
                {
                    return JsValue::String(value.clone().into());
                }
                DomMutation::RemoveAttribute { node_id, name: key }
                    if key.eq_ignore_ascii_case(name) && bridge.resolve_node_id(*node_id) == Some(nid) =>
                {
                    return JsValue::Null;
                }
                _ => {}
            }
        }
    }
    committed_attribute(bridge, node_id, name)
}

/// Read an attribute from a real DOM node or virtual node.
pub(super) fn read_attribute(vm: &mut Vm, node_id: i64, name: &str) -> JsValue {
    get_bridge(vm).map_or(JsValue::Null, |bridge| committed_attribute(bridge, node_id, name))
}

pub(super) fn committed_attribute(bridge: &DomBridge, node_id: i64, name: &str) -> JsValue {
    let value = if let Some(nid) = bridge.resolve_node_id(node_id) {
        let dom = bridge.dom();
        if nid < dom.nodes.len() { dom.attr(nid, name).map(String::from) } else { None }
    } else {
        bridge.get_virtual(node_id).and_then(|node| node.attrs.iter().find(|(key, _)| key == name)).map(|(_, value)| value.clone())
    };
    value.map_or(JsValue::Null, |value| JsValue::String(value.into()))
}

/// Read the text content of a real or virtual node.
pub(super) fn read_text_content(vm: &mut Vm, node_id: i64) -> String {
    if let Some(bridge) = get_bridge(vm) {
        if let Some(nid) = bridge.resolve_node_id(node_id) {
            let dom = bridge.dom();
            if nid < dom.nodes.len() {
                return dom.text_content(nid);
            }
        } else if let Some(vn) = bridge.get_virtual(node_id) {
            return vn.text_content.clone();
        }
    }
    String::new()
}

/// The text of a text or comment node with the changes scripts have made.
/// Those stay at the node's object until the next commit, and for good in the
/// content of a template.
pub(super) fn live_text(vm: &mut Vm, node_id: i64) -> libjs::value::JsStr {
    let changed = get_bridge(vm)
        .and_then(|bridge| bridge.element_wrappers.get(&node_id))
        .map(|node| node.get_property("__dom_prop_textContent"));
    match changed {
        Some(JsValue::String(text)) => text,
        _ => read_text_content(vm, node_id).into(),
    }
}

/// Read the tag name of a real or virtual node.
pub(super) fn read_tag_name(vm: &mut Vm, node_id: i64) -> String {
    if let Some(bridge) = get_bridge(vm) {
        if let Some(nid) = bridge.resolve_node_id(node_id) {
            let dom = bridge.dom();
            if nid < dom.nodes.len() {
                return match dom.tag(nid) {
                    Some(tag) => dom.raw_tag_name(nid).unwrap_or(tag.tag_name()).to_ascii_uppercase(),
                    None if matches!(dom.nodes[nid].node_type, NodeType::Comment(_)) => String::from("#comment"),
                    None => String::from("#text"),
                };
            }
        } else if let Some(vn) = bridge.get_virtual(node_id) {
            return vn.tag.clone();
        }
    }
    String::from("UNKNOWN")
}

/// Read child node IDs.
pub(super) fn read_child_ids(vm: &mut Vm, node_id: i64) -> Vec<i64> {
    if let Some(bridge) = get_bridge(vm) {
        if let Some(nid) = bridge.resolve_node_id(node_id) {
            let dom = bridge.dom();
            if nid < dom.nodes.len() && dom.tag(nid) == Some(crate::dom::Tag::Template) {
                return Vec::new();
            }
            if nid < dom.nodes.len() {
                return dom
                    .get(nid)
                    .children
                    .iter()
                    .filter(|&&cid| matches!(&dom.nodes[cid].node_type, NodeType::Element { .. })
                        && !dom.is_shadow_root(cid))
                    .map(|&cid| cid as i64)
                    .collect();
            }
        } else if let Some(vn) = bridge.get_virtual(node_id) {
            return vn.child_ids.clone();
        }
    }
    Vec::new()
}

/// Read all direct child node IDs, including text nodes.
pub(super) fn read_all_child_node_ids(vm: &mut Vm, node_id: i64) -> Vec<i64> {
    if let Some(bridge) = get_bridge(vm) {
        if let Some(nid) = bridge.resolve_node_id(node_id) {
            let dom = bridge.dom();
            if nid < dom.nodes.len() && dom.tag(nid) == Some(crate::dom::Tag::Template) {
                return Vec::new();
            }
            if nid < dom.nodes.len() {
                return dom
                    .get(nid)
                    .children
                    .iter()
                    .filter(|&&cid| !dom.is_shadow_root(cid))
                    .map(|&cid| cid as i64)
                    .collect();
            }
        } else if let Some(vn) = bridge.get_virtual(node_id) {
            return vn.child_ids.clone();
        }
    }
    Vec::new()
}

#[allow(dead_code)]
/// Read the parent node ID.
pub(super) fn read_parent_id(vm: &mut Vm, node_id: i64) -> i64 {
    if let Some(bridge) = get_bridge(vm) {
        if let Some(nid) = bridge.resolve_node_id(node_id) {
            let dom = bridge.dom();
            if nid < dom.nodes.len() {
                return match dom.get(nid).parent {
                    Some(pid) => pid as i64,
                    None => -9999,
                };
            }
        } else if let Some(vn) = bridge.get_virtual(node_id) {
            return vn.parent_id.unwrap_or(-9999);
        }
    }
    -9999
}

/// Read the node type (1 = element, 3 = text).
pub(super) fn read_node_type(vm: &mut Vm, node_id: i64) -> f64 {
    if let Some(bridge) = get_bridge(vm) {
        if let Some(nid) = bridge.resolve_node_id(node_id) {
            let dom = bridge.dom();
            if nid < dom.nodes.len() {
                return match &dom.nodes[nid].node_type {
                    NodeType::Element { .. } => 1.0,
                    NodeType::Comment(_) => 8.0,
                    NodeType::Text(_) => 3.0,
                };
            }
        }
        if let Some(node) = bridge.get_virtual(node_id) {
            return match node.tag.as_str() {
                "#text" => 3.0,
                "#comment" => 8.0,
                _ => 1.0,
            };
        }
    }
    1.0
}

/// Read innerHTML for a real node.
pub(super) fn read_inner_html(vm: &mut Vm, node_id: i64) -> String {
    if let Some(bridge) = get_bridge(vm) {
        let Some(nid) = bridge.resolve_node_id(node_id) else {
            return String::new();
        };
        let dom = bridge.dom();
        if nid < dom.nodes.len() {
            return element::markup::contents(dom, nid);
        }
    }
    String::new()
}

pub(super) fn read_outer_html(vm: &mut Vm, node_id: i64) -> String {
    if let Some(bridge) = get_bridge(vm) {
        let Some(nid) = bridge.resolve_node_id(node_id) else {
            return String::new();
        };
        let dom = bridge.dom();
        if nid < dom.nodes.len() {
            let mut html = String::new();
            element::markup::serialize(dom, nid, &mut html);
            return html;
        }
    }
    String::new()
}
