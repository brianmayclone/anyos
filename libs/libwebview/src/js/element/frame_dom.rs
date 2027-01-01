//! DOM for locally constructed frame documents. Keep these objects separate
//! from the parent document's node IDs and event listeners.
use super::{
    arg_string, iframe_append_child_ref, iframe_doc_create_text_node, iframe_set_attribute_on,
    make_array, make_synthetic_frame_element_with_tag, refresh_element_children_metadata, selector,
};
use crate::dom::{Attr, Dom, NodeType, Tag};
use alloc::{collections::BTreeSet, format, rc::Rc, string::String, vec::Vec};
use libjs::{JsValue, Vm};

fn element(vm: &mut Vm, document: &JsValue, tag: &str) -> JsValue {
    make_synthetic_frame_element_with_tag(
        vm,
        document.clone(),
        &[JsValue::String(String::from(tag).into())],
        0,
    )
}

/// Use the HTML parser for srcdoc, with the same implicit html/body structure
/// as an empty browsing context. Scripts are inert in these local documents.
pub(super) fn populate(vm: &mut Vm, document: &JsValue, source: &str) {
    let html = element(vm, document, "html");
    let head = element(vm, document, "head");
    let body = element(vm, document, "body");
    document.set_property("documentElement".into(), html.clone());
    document.set_property("head".into(), head.clone());
    document.set_property("body".into(), body.clone());
    document.set_property("readyState".into(), JsValue::String("complete".into()));
    document.set_property("children".into(), make_array(alloc::vec![html.clone()]));
    refresh_element_children_metadata(document);
    iframe_append_child_ref(&html, head.clone());
    iframe_append_child_ref(&html, body.clone());
    if source.is_empty() {
        return;
    }
    let dom = crate::html::parse(source);
    let mut nodes = Vec::with_capacity(dom.nodes.len());
    for (id, node) in dom.nodes.iter().enumerate() {
        let target = match &node.node_type {
            NodeType::Element { tag, attrs } => {
                let el = match tag {
                    Tag::Html => html.clone(),
                    Tag::Head => head.clone(),
                    Tag::Body => body.clone(),
                    _ => element(vm, document, dom.raw_tag_name(id).unwrap_or(tag.tag_name())),
                };
                for attr in attrs {
                    iframe_set_attribute_on(&el, &attr.name, &attr.value);
                }
                el.set_property("textContent".into(), JsValue::String(dom.text_content(id).into()));
                el
            }
            NodeType::Comment(text) => {
                let el = iframe_doc_create_text_node(vm, &[JsValue::String(text.clone().into())]);
                el.set_property("nodeType".into(), JsValue::Number(8.0));
                el.set_property("nodeName".into(), JsValue::String("#comment".into()));
                el.set_property("ownerDocument".into(), document.clone());
                el
            }
            NodeType::Text(text) => {
                let el = iframe_doc_create_text_node(vm, &[JsValue::String(text.clone().into())]);
                el.set_property("ownerDocument".into(), document.clone());
                el
            }
        };
        if ![&html, &head, &body].iter().any(|known| target.strict_eq(known)) {
            let parent = node.parent.and_then(|pid| nodes.get(pid)).unwrap_or(&body);
            if let JsValue::Array(children) = parent.get_property("children") {
                children.borrow_mut().push(target.clone());
            }
        }
        nodes.push(target);
    }
    for target in nodes {
        if matches!(target.get_property("children"), JsValue::Array(_)) {
            refresh_element_children_metadata(&target);
        }
    }
}

/// Project the current JS tree into the common selector matcher. A preorder
/// walk preserves selector order and object identity after moves and removals.
/// Visited references protect against cycles in script-writable child arrays.
fn tree(root: &JsValue) -> (Dom, Vec<JsValue>) {
    let mut dom = Dom::new();
    let mut nodes = Vec::new();
    let mut visited = BTreeSet::new();
    let mut pending = alloc::vec![(root.clone(), None)];
    while let Some((node, parent)) = pending.pop() {
        let JsValue::Object(reference) = &node else {
            continue;
        };
        if !visited.insert(Rc::as_ptr(reference)) {
            continue;
        }
        let tag = node
            .get_property("tagName")
            .to_js_string()
            .to_ascii_lowercase();
        let mut attrs = Vec::new();
        if let JsValue::Object(values) = node.get_property("__frameAttrs") {
            for (name, value) in &values.borrow().properties {
                if name != "id" && name != "class" {
                    attrs.push(Attr {
                        name: name.clone().into(),
                        value: value.value.to_js_string(),
                    });
                }
            }
        }
        for (name, property) in [("id", "id"), ("class", "className")] {
            if let JsValue::String(value) = node.get_property(property) {
                if !value.is_empty() {
                    attrs.push(Attr {
                        name: name.into(),
                        value: value.into(),
                    });
                }
            }
        }
        let id = dom.add_node(
            NodeType::Element {
                tag: Tag::from_str(&tag),
                attrs,
            },
            parent,
        );
        if let JsValue::Array(children) = node.get_property("children") {
            for child in children.borrow().elements.values().rev() {
                if child.get_property("nodeType").to_number() == 1.0 {
                    pending.push((child.clone(), Some(id)));
                }
            }
        }
        nodes.push(node);
    }
    (dom, nodes)
}

pub(super) fn query_selector(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let argument = arg_string(vm, args, 0);
    if let Some(result) = super::live_frame::query(vm, &argument, false, false) {
        return result;
    }
    let (dom, nodes) = tree(&vm.current_this);
    let query = arg_string(vm, args, 0);
    selector::find_all(&dom, &query)
        .into_iter()
        .filter(|&id| id != 0)
        .min()
        .map_or(JsValue::Null, |id| nodes[id].clone())
}

pub(super) fn query_selector_all(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let argument = arg_string(vm, args, 0);
    if let Some(result) = super::live_frame::query(vm, &argument, true, false) {
        return result;
    }
    let (dom, nodes) = tree(&vm.current_this);
    let mut ids = selector::find_all(&dom, &arg_string(vm, args, 0));
    ids.sort_unstable();
    make_array(
        ids.into_iter()
            .filter(|&id| id != 0)
            .map(|id| nodes[id].clone())
            .collect(),
    )
}

/// Tag names and `*` are selectors already.
pub(super) fn get_elements_by_tag_name(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = arg_string(vm, args, 0);
    if name != "*" && !name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-') {
        return make_array(Vec::new());
    }
    query_selector_all(vm, args)
}

pub(super) fn get_element_by_id(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let argument = arg_string(vm, args, 0);
    if let Some(result) = super::live_frame::query(vm, &argument, false, true) {
        return result;
    }
    let id = arg_string(vm, args, 0);
    if id.is_empty() {
        return JsValue::Null;
    }
    let (dom, nodes) = tree(&vm.current_this);
    (1..nodes.len())
        .find(|&n| dom.attr(n, "id") == Some(&id))
        .map_or(JsValue::Null, |n| nodes[n].clone())
}

fn listeners(node: &JsValue, name: &str) -> Vec<JsValue> {
    match node.get_property(&format!("__listeners:{name}")) {
        JsValue::Array(a) => a.borrow().values_vec(),
        _ => Vec::new(),
    }
}

fn update_listener(vm: &mut Vm, args: &[JsValue], add: bool) -> JsValue {
    let Some(callback) = args.get(1) else {
        return JsValue::Undefined;
    };
    let name = arg_string(vm, args, 0);
    let mut callbacks = listeners(&vm.current_this, &name);
    if add {
        if !callbacks.iter().any(|c| c.strict_eq(callback)) {
            callbacks.push(callback.clone());
        }
    } else {
        callbacks.retain(|c| !c.strict_eq(callback));
    }
    vm.current_this
        .set_hidden_property(format!("__listeners:{name}"), make_array(callbacks));
    JsValue::Undefined
}

pub(super) fn add_listener(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    update_listener(vm, args, true)
}
pub(super) fn remove_listener(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    update_listener(vm, args, false)
}

pub(super) fn dispatch(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(event) = args.first() else {
        return JsValue::Bool(false);
    };
    let JsValue::String(name) = event.get_property("type") else {
        return JsValue::Bool(false);
    };
    let allowed = super::live_frame::dispatch(vm, &name, event);
    let mut node = vm.current_this.clone();
    event.set_property("target".into(), node.clone());
    let mut visited = BTreeSet::new();
    while let JsValue::Object(reference) = &node {
        if !visited.insert(Rc::as_ptr(reference)) {
            break;
        }
        event.set_property("currentTarget".into(), node.clone());
        let mut callbacks = listeners(&node, &name);
        callbacks.push(node.get_property(&format!("on{name}")));
        for callback in callbacks {
            super::super::call_event_listener(vm, &callback, event, &node);
        }
        if !event.get_property("bubbles").to_boolean()
            || event.get_property("cancelBubble").to_boolean()
        {
            break;
        }
        node = node.get_property("parentNode");
    }
    event.set_property("currentTarget".into(), JsValue::Null);
    JsValue::Bool(allowed && !event.get_property("defaultPrevented").to_boolean())
}

pub(super) fn focus(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let owner = vm.current_this.get_property("ownerDocument");
    owner.set_property("activeElement".into(), vm.current_this.clone());
    let event = super::super::build_event_object(
        vm,
        "focus",
        &super::super::EventData::None,
        vm.current_this.clone(),
        false,
        false,
    );
    dispatch(vm, &[event]);
    JsValue::Undefined
}

pub(super) fn click(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let event = super::super::build_event_object(
        vm,
        "click",
        &super::super::EventData::None,
        vm.current_this.clone(),
        true,
        true,
    );
    dispatch(vm, &[event]);
    JsValue::Undefined
}

/// Only allocate main-document nodes once a detached tree is inserted.
/// Parent and child references are translated together, keeping the parsed
/// document isolated until appendChild/replaceChildren is called.
pub(super) fn adopt(vm: &mut Vm, args: &[JsValue]) {
    use super::{extract_node_id, get_bridge, DomMutation};
    let owner = vm.get_global("document");
    for arg in args {
        if extract_node_id(arg) != -9999 {
            continue;
        }
        let Some(bridge) = get_bridge(vm) else { return };
        let mut pending = alloc::vec![(arg.clone(), None)];
        while let Some((node, parent)) = pending.pop() {
            if extract_node_id(&node) != -9999 {
                continue;
            }
            let text = node.get_property("nodeType").to_number() == 3.;
            let attributes = node.get_property("__frameAttrs");
            if !text && !matches!(attributes, JsValue::Object(_)) {
                continue;
            }
            let virtual_id = bridge.alloc_virtual_id();
            node.set_hidden_property("__nodeId".into(), JsValue::Number(virtual_id as f64));
            node.set_property("ownerDocument".into(), owner.clone());
            if let JsValue::Object(attrs) = attributes {
                let tag = node.get_property("tagName").to_js_string();
                bridge
                    .mutations
                    .push(DomMutation::CreateElement { virtual_id, tag });
                for (name, value) in &attrs.borrow().properties {
                    bridge.mutations.push(DomMutation::SetAttribute {
                        node_id: virtual_id,
                        name: name.clone().into(),
                        value: value.value.to_js_string(),
                    });
                }
                if let JsValue::Array(children) = node.get_property("children") {
                    for child in children.borrow().elements.values().rev() {
                        pending.push((child.clone(), Some(virtual_id)));
                    }
                }
            } else {
                bridge.mutations.push(DomMutation::CreateTextNode {
                    virtual_id,
                    text: node.get_property("data").to_js_string(),
                });
            }
            if let Some(parent_id) = parent {
                bridge.mutations.push(DomMutation::AppendChild {
                    parent_id,
                    child_id: virtual_id,
                });
            }
        }
    }
}
