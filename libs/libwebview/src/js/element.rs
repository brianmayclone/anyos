//! Native Element host object — all DOM Element methods.
//!
//! Each method is a native Rust function that reads `vm.current_this`
//! to get the element's `__nodeId`, then accesses the DOM via the bridge.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use libjs::prepared::Prepared;
use libjs::value::{JsObject, Property};
use libjs::vm::{accessor_fn, native_fn};
use libjs::JsValue;
use libjs::Vm;

mod attributes;
mod boxes;
mod children;
mod dispatch;
mod input_selection;
mod links;
mod reflected;
mod script_elements;
mod synthetic_frame;
pub(super) use attributes::*;
pub(super) use boxes::*;
pub(super) use children::*;
pub(super) use dispatch::*;
pub(super) use links::*;
pub(super) use reflected::*;
pub(super) use script_elements::*;
pub(super) use synthetic_frame::*;
pub(super) mod popover;
mod dialog;
pub(super) use dialog::{cancel_dialog, finish_dialog_form};
use super::classlist;
use super::lists::List;
use super::selector;
use super::{
    arg_string, dataset_property_hook, dom_property_hook, get_bridge, make_array,
    push_pending_timer, read_all_child_node_ids, read_attribute, read_child_ids, read_inner_html,
    read_node_type, read_parent_id, read_tag_name, read_text_content, this_node_id, DomMutation,
    PendingTimer, StyleAnimation,
};

// ═══════════════════════════════════════════════════════════
// Sibling helpers
// ═══════════════════════════════════════════════════════════

/// Convert a `data-*` attribute suffix to camelCase for the `dataset` API.
/// e.g. "foo-bar" → "fooBar", "my-value" → "myValue".
fn data_attr_to_camel(s: &str) -> String {
    let mut result = String::with_capacity(s.len());
    let mut capitalize_next = false;
    for c in s.chars() {
        if c == '-' {
            capitalize_next = true;
        } else if capitalize_next {
            result.push(c.to_ascii_uppercase());
            capitalize_next = false;
        } else {
            result.push(c);
        }
    }
    result
}

fn constructor_prototype(vm: &mut Vm, name: &str) -> Option<Rc<RefCell<JsObject>>> {
    let ctor = vm.get_global(name);
    match vm.get_property_with_proto(&ctor, "prototype") {
        JsValue::Object(proto) => Some(proto),
        _ => None,
    }
}

/// Compute the previous and next sibling node IDs for the given real DOM node.
/// Returns `(prev_element_id, next_element_id, prev_any_id, next_any_id)`,
/// where `*_element_id` skips text nodes and `*_any_id` includes all node types.
/// Returns `None` when no such sibling exists.
fn compute_sibling_ids(
    vm: &mut Vm,
    node_id: usize,
) -> (Option<usize>, Option<usize>, Option<usize>, Option<usize>) {
    if let Some(bridge) = get_bridge(vm) {
        let dom = bridge.dom();
        if let Some(parent_id) = dom.nodes.get(node_id).and_then(|n| n.parent) {
            let siblings = &dom.nodes[parent_id].children;
            if let Some(pos) = siblings.iter().position(|&id| id == node_id) {
                // A shadow root hangs below its host here, but is no sibling.
                let mut before = siblings[..pos].iter().rev().copied().filter(|&id| !dom.is_shadow_root(id));
                let mut after = siblings[pos + 1..].iter().copied().filter(|&id| !dom.is_shadow_root(id));
                let element = |id: &usize| dom.tag(*id).is_some();
                let prev_el = before.clone().find(element);
                let next_el = after.clone().find(element);
                let (prev_any, next_any) = (before.next(), after.next());

                return (prev_el, next_el, prev_any, next_any);
            }
        }
    }
    (None, None, None, None)
}

// ═══════════════════════════════════════════════════════════
// Element factory
// ═══════════════════════════════════════════════════════════

/// Populate an Element/Node prototype object with the standard DOM methods.
///
/// Called once during window initialisation so that `Element.prototype.replaceWith`
/// etc. are visible to polyfill / framework code that feature-detects via the
/// prototype rather than per-instance.  The methods read `vm.current_this`
/// at call time, so they work identically whether found on instance or prototype.
pub fn populate_element_prototype(proto: &JsValue) {
    if let JsValue::Object(obj) = proto {
        install_tree_getters(&mut obj.borrow_mut(), true, true);
    }
    use libjs::vm::native_fn;
    install_event_handler_accessors_value(proto);
    install_reflected_accessors_value(proto, INSTANCE_REFLECTED_PROPERTIES);
    if let JsValue::Object(o) = proto {
        install_element_views(&mut o.borrow_mut());
    }
    proto.set_property("scrollIntoView".into(), native_fn("scrollIntoView", super::box_scroll::into_view));
    proto.set_property("setTextContent".into(), native_fn("setTextContent", el_set_text_content));
    proto.set_property("setInnerHTML".into(), native_fn("setInnerHTML", el_set_inner_html));
    proto.set_property("setStyle".into(), native_fn("setStyle", el_set_style));
    // Node interface
    proto.set_property(
        String::from("appendChild"),
        native_fn("appendChild", el_append_child),
    );
    proto.set_property(
        String::from("removeChild"),
        native_fn("removeChild", el_remove_child),
    );
    proto.set_property(
        String::from("insertBefore"),
        native_fn("insertBefore", el_insert_before),
    );
    proto.set_property(
        String::from("replaceChild"),
        native_fn("replaceChild", el_replace_child),
    );
    proto.set_property(
        String::from("cloneNode"),
        native_fn("cloneNode", el_clone_node),
    );
    proto.set_property(String::from("contains"), native_fn("contains", el_contains));
    proto.set_property(String::from("remove"), native_fn("remove", el_remove));
    proto.set_property(
        String::from("getRootNode"),
        native_fn("getRootNode", el_get_root_node),
    );
    // Element interface
    proto.set_property("attachShadow".into(), native_fn("attachShadow", components::attach_shadow));
    proto.set_property("getAttributeNS".into(), native_fn("getAttributeNS", el_get_attribute_ns));
    proto.set_property("setAttributeNS".into(), native_fn("setAttributeNS", el_set_attribute_ns));
    proto.set_property("hasAttributeNS".into(), native_fn("hasAttributeNS", el_has_attribute_ns));
    proto.set_property("removeAttributeNS".into(), native_fn("removeAttributeNS", el_remove_attribute_ns));
    proto.set_property("hasAttributes".into(), native_fn("hasAttributes", el_has_attributes));
    proto.set_property("removeAttributeNode".into(), native_fn("removeAttributeNode", el_remove_attribute_node));
    if let JsValue::Object(o) = &proto {
        o.borrow_mut().properties.insert("attributes".into(),
            Property::accessor(Some(native_fn("get attributes", el_attributes)), None));
    }
    proto.set_property("getAttributeNode".into(), native_fn("getAttributeNode", el_attribute_node));
    proto.set_property("getAttributeNames".into(), native_fn("getAttributeNames", el_attribute_names));
    proto.set_property(
        String::from("getAttribute"),
        native_fn("getAttribute", el_get_attribute),
    );
    proto.set_property(
        String::from("setAttribute"),
        native_fn("setAttribute", el_set_attribute),
    );
    proto.set_property(
        String::from("setAttributeNode"),
        native_fn("setAttributeNode", el_set_attribute_node),
    );
    proto.set_property("toggleAttribute".into(), native_fn("toggleAttribute", el_toggle_attribute));
    proto.set_property(
        String::from("removeAttribute"),
        native_fn("removeAttribute", el_remove_attribute),
    );
    proto.set_property(
        String::from("hasAttribute"),
        native_fn("hasAttribute", el_has_attribute),
    );
    proto.set_property(
        String::from("querySelector"),
        native_fn("querySelector", el_query_selector),
    );
    proto.set_property(
        String::from("querySelectorAll"),
        native_fn("querySelectorAll", el_query_selector_all),
    );
    proto.set_property(
        String::from("getElementsByTagName"),
        native_fn("getElementsByTagName", el_get_elements_by_tag_name),
    );
    proto.set_property(
        String::from("getElementsByClassName"),
        native_fn("getElementsByClassName", el_get_elements_by_class_name),
    );
    proto.set_property(
        String::from("getBoundingClientRect"),
        native_fn("getBoundingClientRect", el_get_bounding_rect),
    );
    proto.set_property(
        String::from("getClientRects"),
        native_fn("getClientRects", el_get_client_rects),
    );
    proto.set_property(String::from("matches"), native_fn("matches", el_matches));
    proto.set_property(
        String::from("matchesSelector"),
        native_fn("matchesSelector", el_matches),
    );
    proto.set_property(
        String::from("webkitMatchesSelector"),
        native_fn("webkitMatchesSelector", el_matches),
    );
    proto.set_property(
        String::from("mozMatchesSelector"),
        native_fn("mozMatchesSelector", el_matches),
    );
    proto.set_property(
        String::from("msMatchesSelector"),
        native_fn("msMatchesSelector", el_matches),
    );
    proto.set_property(String::from("closest"), native_fn("closest", el_closest));
    proto.set_property("setPointerCapture".into(), native_fn("setPointerCapture", el_set_pointer_capture));
    proto.set_property("hasPointerCapture".into(), native_fn("hasPointerCapture", el_has_pointer_capture));
    proto.set_property("releasePointerCapture".into(), native_fn("releasePointerCapture", el_release_pointer_capture));
    // ParentNode interface
    proto.set_property(String::from("prepend"), native_fn("prepend", el_prepend));
    proto.set_property(String::from("append"), native_fn("append", el_append));
    proto.set_property(
        String::from("replaceChildren"),
        native_fn("replaceChildren", el_replace_children),
    );
    // ChildNode interface
    proto.set_property(String::from("before"), native_fn("before", el_before));
    proto.set_property(String::from("after"), native_fn("after", el_after));
    proto.set_property(
        String::from("replaceWith"),
        native_fn("replaceWith", el_replace_with),
    );
    // insertAdjacent family
    proto.set_property(
        String::from("insertAdjacentHTML"),
        native_fn("insertAdjacentHTML", el_insert_adjacent_html),
    );
    proto.set_property(
        String::from("insertAdjacentElement"),
        native_fn("insertAdjacentElement", el_insert_adjacent_element),
    );
    proto.set_property(
        String::from("insertAdjacentText"),
        native_fn("insertAdjacentText", el_insert_adjacent_text),
    );
    // Scrolling
    proto.set_property(
        String::from("scrollTo"),
        native_fn("scrollTo", super::box_scroll::to),
    );
    proto.set_property(
        String::from("scrollBy"),
        native_fn("scrollBy", super::box_scroll::by),
    );
    proto.set_property(String::from("scroll"), native_fn("scroll", super::box_scroll::to));
    proto.set_property(String::from("animate"), native_fn("animate", el_animate));
    // Misc stubs
    proto.set_property(String::from("focus"), native_fn("focus", el_focus));
    proto.set_property(String::from("blur"), native_fn("blur", el_blur));
    proto.set_property(String::from("click"), native_fn("click", el_click));
    proto.set_property(
        String::from("toString"),
        native_fn("toString", el_to_string),
    );
}

/// EventTarget is shared by all nodes. Frameworks that instrument events
/// install their wrappers on this prototype, including for existing nodes.
pub(super) fn install_event_target(obj: &mut JsObject) {
    for (name, method) in [
        ("addEventListener", native_fn("addEventListener", el_add_event_listener)),
        ("removeEventListener", native_fn("removeEventListener", el_remove_event_listener)),
        ("dispatchEvent", native_fn("dispatchEvent", el_dispatch_event)),
    ] {
        obj.set(alloc::format!("__shady_native_{}", name), method.clone());
        obj.set(name.into(), method);
    }
}

fn has_child_nodes(vm:&mut Vm,_:&[JsValue])->JsValue {
    let node = vm.current_this.clone();
    let children = vm.get_property_invoking_getter(&node, "childNodes");
    JsValue::Bool(matches!(children, JsValue::Array(a) if a.borrow().len() != 0))
}

/// Reads the property a node carries itself. The name is bound, because a
/// getter called by hand has no property name.
pub(super) fn named_getter(name: &str) -> JsValue {
    Vm::make_bound_native_callback("get", |vm, args| {
        let JsValue::String(name) = &args[0] else { return JsValue::Undefined };
        match &vm.current_this {
            JsValue::Object(node) => node.borrow().properties.get(name.as_str()).map_or(JsValue::Undefined, |p| p.value.clone()),
            _ => JsValue::Undefined,
        }
    }, alloc::vec![JsValue::String(name.into())])
}

/// Text and comments. Attributes have a `nodeValue` of their own, all other
/// nodes have none (DOM §4.4).
fn has_data(node: &JsValue) -> bool {
    matches!(node.get_property("nodeType").to_number() as i32, 3 | 8)
}

pub fn populate_node_prototype(proto: &JsValue) {
    if let JsValue::Object(o) = proto {
        o.borrow_mut().properties.insert("baseURI".into(), Property::accessor(
            Some(native_fn("get baseURI", super::document::base_uri)), None,
        ));
    }
    if let JsValue::Object(object) = proto {
        object.borrow_mut().properties.insert("ownerDocument".into(), Property::accessor(
            Some(native_fn("get ownerDocument", |vm, args| {
                if vm.current_this.get_property("nodeType").to_number() == 9. { JsValue::Null } else { parsed::owner(vm, args) }
            })), None,
        ));
    }
    if let JsValue::Object(object) = proto {
        // Nodes carry these as properties of their own; scripts look the
        // accessors up on the prototypes and call them on any node.
        let mut object = object.borrow_mut();
        for name in ["nodeName", "nodeType"] {
            object.properties.insert(name.into(), Property::accessor(Some(named_getter(name)), None));
        }
        object.properties.insert("nodeValue".into(), Property::accessor(
            Some(native_fn("get nodeValue", |vm, _| match has_data(&vm.current_this) {
                true => reflected_get(vm, "nodeValue".into()),
                false => JsValue::Null,
            })),
            Some(native_fn("set nodeValue", |vm, args| match has_data(&vm.current_this) {
                true => reflected_set(vm, args, "nodeValue".into()),
                false => JsValue::Undefined,
            })),
        ));
    }
    proto.set_property("compareDocumentPosition".into(), native_fn("compareDocumentPosition", position::compare));
    proto.set_property("hasChildNodes".into(), native_fn("hasChildNodes", has_child_nodes));
    if let JsValue::Object(obj) = proto {
        install_tree_getters(&mut obj.borrow_mut(), false, true);
    }
    proto.set_property("contains".into(), native_fn("contains", el_contains));
    proto.set_property("getRootNode".into(), native_fn("getRootNode", el_get_root_node));
    proto.set_property("isEqualNode".into(), native_fn("isEqualNode", el_is_equal_node));
    proto.set_property("isSameNode".into(), native_fn("isSameNode", |vm, args| {
        JsValue::Bool(args.first().is_some_and(|rhs| vm.current_this.strict_eq(rhs)))
    }));
    proto.set_property(
        String::from("appendChild"),
        native_fn("appendChild", el_append_child),
    );
    proto.set_property(
        String::from("removeChild"),
        native_fn("removeChild", el_remove_child),
    );
    proto.set_property(
        String::from("insertBefore"),
        native_fn("insertBefore", el_insert_before),
    );
    proto.set_property(
        String::from("replaceChild"),
        native_fn("replaceChild", el_replace_child),
    );
    proto.set_property(
        String::from("cloneNode"),
        native_fn("cloneNode", el_clone_node),
    );
    install_reflected_accessors_value(proto, NODE_REFLECTED_PROPERTIES);
}

// DOM libraries save descriptors before installing their own accessors.
// getter.call(node) has no current property name, so bind it per descriptor.
fn install_tree_getters(obj: &mut JsObject, element: bool, parent: bool) {
    macro_rules! getter {
        ($name:literal, $read:ident) => {{
            let f = native_fn(concat!("get ", $name), |vm, _| {
                let current = vm.current_this.get_property($name);
                if !current.is_undefined() {
                    return current;
                }
                let saved = core::mem::replace(&mut vm.current_property_name, $name.into());
                let result = $read(vm, &[]);
                vm.current_property_name = saved;
                result
            });
            obj.properties.insert($name.into(), Property::accessor(Some(f), None));
        }};
    }
    if element {
        getter!("previousElementSibling", el_tree_link);
        getter!("nextElementSibling", el_tree_link);
        if !parent {
            obj.invalidate_shape();
            return;
        }
        getter!("children", el_lazy_children);
        getter!("childElementCount", el_lazy_children);
        getter!("firstElementChild", el_lazy_children);
        getter!("lastElementChild", el_lazy_children);
    } else {
        getter!("childNodes", el_lazy_children);
        getter!("firstChild", el_lazy_children);
        getter!("lastChild", el_lazy_children);
        getter!("parentNode", el_tree_link);
        getter!("parentElement", el_tree_link);
        getter!("previousSibling", el_tree_link);
        getter!("nextSibling", el_tree_link);
        install_connection(obj);
    }
    obj.invalidate_shape();
}

/// Connected nodes have the document as their shadow-including root.
fn install_connection(obj: &mut JsObject) {
    let get = native_fn("get isConnected", |vm, _| {
        let mut node = vm.current_this.clone();
        for _ in 0..4096 {
            let above = shadow_including_parent(vm, &node);
            if !above.is_object() {
                break;
            }
            node = above;
        }
        JsValue::Bool(node.get_property("nodeType").to_number() == 9.)
    });
    obj.properties.insert("isConnected".into(), Property::accessor(Some(get), None));
}

#[cfg(all(test, feature = "host"))]
#[test]
fn tree_getters_are_callable_on_parsed_and_live_nodes() {
    let mut page = crate::WebView::new(300, 200);
    page.set_html_no_js("<main>text<span></span></main>");
    page.execute_js(&[String::from(r#"
        const first = Object.getOwnPropertyDescriptor(Node.prototype, "firstChild");
        const last = Object.getOwnPropertyDescriptor(Node.prototype, "lastChild").get;
        const next = Object.getOwnPropertyDescriptor(Node.prototype, "nextSibling").get;
        const parent = Object.getOwnPropertyDescriptor(Node.prototype, "parentNode").get;
        const element = Object.getOwnPropertyDescriptor(Element.prototype, "firstElementChild").get;
        const m = document.querySelector("main");
        const s = document.querySelector("span");
        console.log(first.configurable, next.call(first.get.call(m)) === s,
                    element.call(m) === s, parent.call(s) === m);
        const child = document.createElement("section");
        m.appendChild(child);
        console.log(last.call(m) === child, next.call(s) === child, parent.call(child) === m);
    "#)]);
    assert_eq!(page.js_console().join(" "), "true true true true true true true");
}

#[cfg(all(test, feature = "host"))]
#[test]
fn shadow_roots_are_no_children_in_later_turns() {
    let mut page = crate::WebView::new(300, 200);
    page.set_html_no_js("<div id=a><b></b>t<i></i></div><div id=e></div>");
    page.execute_js(&[String::from(r#"
        window.a = document.getElementById("a"); window.e = document.getElementById("e");
        a.attachShadow({ mode: "open" }).innerHTML = "<u></u><slot></slot>";
        e.attachShadow({ mode: "open" }).innerHTML = "<s></s>";
    "#)]);
    page.eval_js_for_devtools(r#"[a.firstChild, a.lastChild, a.firstElementChild, a.lastElementChild,
        a.lastChild.nextSibling, a.lastElementChild.nextElementSibling, e.firstChild, e.lastChild,
        e.firstElementChild, e.lastElementChild, a.shadowRoot.previousSibling, a.shadowRoot.nextSibling]
        .map(n => n && n.nodeName).join() + a.childElementCount + e.childElementCount"#);
    let last = page.js_console().last().cloned().unwrap_or_default();
    assert!(last.ends_with("B,I,B,I,,,,,,,,20"), "{last}");
}

const CHILD_PROPERTIES: &[&str] = &[
    "children", "childNodes", "childElementCount", "firstChild", "lastChild",
    "firstElementChild", "lastElementChild",
];

pub(super) fn defer_children(obj: &mut JsObject) {
    let get = native_fn("get children", el_lazy_children);
    for &name in CHILD_PROPERTIES {
        obj.properties.insert(name.into(), Property::accessor(Some(get.clone()), None));
    }
    obj.invalidate_shape();
}

/// Resolve only direct children on first access, sharing node identity across
/// both collections and selectors. Mutations can splice these arrays in place.
pub(super) fn ensure_children(vm: &mut Vm, parent: &JsValue) {
    let JsValue::Object(obj) = parent else { return };
    {
        // Nodes inherit the collections until something materializes them.
        let obj = obj.borrow();
        let lazy = match obj.properties.get("childNodes") {
            Some(property) => property.is_accessor(),
            None => obj.has_own("__nodeId") && obj.prototype.is_some(),
        };
        if !lazy {
            return;
        }
    }
    let ids = read_all_child_node_ids(vm, extract_node_id(parent));
    let nodes: Vec<_> = ids.into_iter().map(|id| make_element(vm, id)).collect();
    let elements: Vec<_> = nodes.iter().filter(|v| is_element(v)).cloned().collect();
    let links = [
        ("childElementCount", JsValue::Number(elements.len() as f64)),
        ("firstChild", nodes.first().cloned().unwrap_or(JsValue::Null)),
        ("lastChild", nodes.last().cloned().unwrap_or(JsValue::Null)),
        ("firstElementChild", elements.first().cloned().unwrap_or(JsValue::Null)),
        ("lastElementChild", elements.last().cloned().unwrap_or(JsValue::Null)),
        ("children", super::lists::make(vm, List::Collection, elements)),
        ("childNodes", super::lists::make(vm, List::Nodes, nodes)),
    ];
    let mut obj = obj.borrow_mut();
    if let Some(bridge) = get_bridge(vm) {
        bridge.element_wrappers.add_links(&mut obj, &links.each_ref().map(|(name, _)| *name));
    }
    for (name, value) in links {
        match obj.properties.get_mut(name) {
            Some(link) => *link = Property::hidden(value),
            None => { obj.properties.insert(name.into(), Property::hidden(value)); }
        }
    }
    obj.invalidate_shape();
}

fn el_lazy_children(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let name = vm.current_property_name.clone();
    let parent = vm.current_this.clone();
    // Reading a single endpoint must not allocate wrappers for all its
    // siblings. Splices still materialize the live collections before the
    // mutation, replacing these accessors with updated links.
    if matches!(name.as_str(), "firstChild" | "lastChild" | "firstElementChild" | "lastElementChild" | "childElementCount") {
        let id = extract_node_id(&parent);
        if let Some(dom) = get_bridge(vm).map(|bridge| bridge.dom()) {
            if let Some(node) = usize::try_from(id).ok().and_then(|id| dom.nodes.get(id)) {
                // A shadow root hangs below its host here, but is no child.
                let template = dom.tag(id as usize) == Some(crate::dom::Tag::Template);
                let mut nodes = node.children.iter().copied().filter(|&id| !template && !dom.is_shadow_root(id));
                let mut elements = nodes.clone().filter(|&id| dom.tag(id).is_some());
                let child = match name.as_str() {
                    "firstChild" => nodes.next(),
                    "lastChild" => nodes.next_back(),
                    "firstElementChild" => elements.next(),
                    "lastElementChild" => elements.next_back(),
                    _ => return JsValue::Number(elements.count() as f64),
                };
                return child.map_or(JsValue::Null, |id| make_element(vm, id as i64));
            }
        }
    }
    ensure_children(vm, &parent);
    parent.get_property(&name)
}

/// Follow ancestor/sibling links without constructing sibling subtrees or
/// retaining a full bidirectional reference graph for selector-only callers.
fn el_tree_link(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let name = vm.current_property_name.clone();
    let assigned = vm.current_this.get_property(&name);
    if !assigned.is_undefined() {
        return assigned;
    }
    if let Some(key) = match name.as_str() {
        "previousElementSibling" => Some("previousSibling"),
        "nextElementSibling" => Some("nextSibling"),
        _ => None,
    } {
        // What scripts have moved around only knows its direct neighbours.
        let mut beside = vm.current_this.get_property(key);
        while beside.is_object() {
            if is_element(&beside) {
                return beside;
            }
            beside = vm.get_property_invoking_getter(&beside, key);
        }
        if beside.is_null() {
            return JsValue::Null;
        }
    }
    let id = this_node_id(vm);
    if id == 0 && get_bridge(vm).is_some_and(|b| b.dom().tag(0) == Some(crate::dom::Tag::Html)) {
        let doc = vm.get_global("document");
        return match name.as_str() {
            "parentNode" => doc,
            "previousSibling" => doc.get_property("doctype"),
            _ => JsValue::Null,
        };
    }
    if name == "parentNode" || name == "parentElement" {
        let parent = read_parent_id(vm, id);
        let parent = if parent == -9999 { JsValue::Null } else { make_element(vm, parent) };
        return if name == "parentElement" && !is_element(&parent) { JsValue::Null } else { parent };
    }
    if id < 0 {
        let parent = read_parent_id(vm, id);
        let ids = read_all_child_node_ids(vm, parent);
        let Some(index) = ids.iter().position(|&child| child == id) else {
            return JsValue::Null;
        };
        let mut accept = |&&child: &&i64| !name.contains("Element") || read_node_type(vm, child) == 1.0;
        let sibling = if name.starts_with("previous") {
            ids[..index].iter().rev().find(&mut accept)
        } else {
            ids[index + 1..].iter().find(&mut accept)
        };
        return sibling.map(|&child| make_element(vm, child)).unwrap_or(JsValue::Null);
    }
    if get_bridge(vm).is_some_and(|bridge| bridge.dom().is_shadow_root(id as usize)) {
        return JsValue::Null;
    }
    let (pe, ne, pa, na) = compute_sibling_ids(vm, id as usize);
    let sibling = match name.as_str() {
        "previousElementSibling" => pe,
        "nextElementSibling" => ne,
        "previousSibling" => pa,
        "nextSibling" => na,
        _ => None,
    };
    sibling.map(|id| make_element(vm, id as i64)).unwrap_or(JsValue::Null)
}

/// Text and Comment wrappers used to allocate a complete set of native
/// functions and reflected accessors per node. These functions read their
/// receiver at call time, so one set belongs to the realm's prototype.
pub(super) fn populate_character_data_prototype(obj: &mut JsObject) {
    install_tree_getters(obj, true, false);
    install_element_views(obj);
    install_direct_node_methods(obj);
    install_reflected_accessors(obj, INSTANCE_REFLECTED_PROPERTIES);
    install_reflected_accessors(obj, &["data"]);
}

fn install_direct_node_methods(obj: &mut JsObject) {
    obj.set("getAttributeNode".into(), native_fn("getAttributeNode", el_attribute_node));
    obj.set("getAttributeNS".into(), native_fn("getAttributeNS", el_get_attribute_ns));
    obj.set("setAttributeNS".into(), native_fn("setAttributeNS", el_set_attribute_ns));
    obj.set("hasAttributeNS".into(), native_fn("hasAttributeNS", el_has_attribute_ns));
    obj.set("removeAttributeNS".into(), native_fn("removeAttributeNS", el_remove_attribute_ns));
    // ── Native methods ──
    obj.set(
        String::from("getAttribute"),
        native_fn("getAttribute", el_get_attribute),
    );
    obj.set(
        String::from("setAttribute"),
        native_fn("setAttribute", el_set_attribute),
    );
    obj.set("toggleAttribute".into(), native_fn("toggleAttribute", el_toggle_attribute));
    obj.set(
        String::from("removeAttribute"),
        native_fn("removeAttribute", el_remove_attribute),
    );
    obj.set(
        String::from("hasAttribute"),
        native_fn("hasAttribute", el_has_attribute),
    );
    if obj.prototype.is_none() {
        install_event_target(obj);
    }

    // Query.
    obj.set(
        String::from("querySelector"),
        native_fn("querySelector", el_query_selector),
    );
    obj.set(
        String::from("querySelectorAll"),
        native_fn("querySelectorAll", el_query_selector_all),
    );
    obj.set(
        String::from("getElementsByTagName"),
        native_fn("getElementsByTagName", el_get_elements_by_tag_name),
    );
    obj.set(
        String::from("getElementsByClassName"),
        native_fn("getElementsByClassName", el_get_elements_by_class_name),
    );
    obj.set(String::from("matches"), native_fn("matches", el_matches));
    obj.set(
        String::from("matchesSelector"),
        native_fn("matchesSelector", el_matches),
    );
    obj.set(
        String::from("webkitMatchesSelector"),
        native_fn("webkitMatchesSelector", el_matches),
    );
    obj.set(
        String::from("mozMatchesSelector"),
        native_fn("mozMatchesSelector", el_matches),
    );
    obj.set(
        String::from("msMatchesSelector"),
        native_fn("msMatchesSelector", el_matches),
    );
    obj.set(String::from("closest"), native_fn("closest", el_closest));
    obj.set("setPointerCapture".into(), native_fn("setPointerCapture", el_set_pointer_capture));
    obj.set("hasPointerCapture".into(), native_fn("hasPointerCapture", el_has_pointer_capture));
    obj.set("releasePointerCapture".into(), native_fn("releasePointerCapture", el_release_pointer_capture));

    // Tree manipulation (Node interface).
    obj.set(
        String::from("appendChild"),
        native_fn("appendChild", el_append_child),
    );
    obj.set(
        String::from("removeChild"),
        native_fn("removeChild", el_remove_child),
    );
    obj.set(
        String::from("insertBefore"),
        native_fn("insertBefore", el_insert_before),
    );
    obj.set(
        String::from("replaceChild"),
        native_fn("replaceChild", el_replace_child),
    );
    obj.set(
        String::from("cloneNode"),
        native_fn("cloneNode", el_clone_node),
    );
    obj.set(String::from("contains"), native_fn("contains", el_contains));
    obj.set(String::from("remove"), native_fn("remove", el_remove));

    // ParentNode interface (W3C DOM §4.2.6).
    obj.set(String::from("prepend"), native_fn("prepend", el_prepend));
    obj.set(String::from("append"), native_fn("append", el_append));
    obj.set(
        String::from("replaceChildren"),
        native_fn("replaceChildren", el_replace_children),
    );

    // ChildNode interface (W3C DOM §4.2.7).
    obj.set(String::from("before"), native_fn("before", el_before));
    obj.set(String::from("after"), native_fn("after", el_after));
    obj.set(
        String::from("replaceWith"),
        native_fn("replaceWith", el_replace_with),
    );

    // insertAdjacentHTML / insertAdjacentElement (W3C DOM Parsing §4).
    obj.set(
        String::from("insertAdjacentHTML"),
        native_fn("insertAdjacentHTML", el_insert_adjacent_html),
    );
    obj.set(
        String::from("insertAdjacentElement"),
        native_fn("insertAdjacentElement", el_insert_adjacent_element),
    );
    obj.set(
        String::from("insertAdjacentText"),
        native_fn("insertAdjacentText", el_insert_adjacent_text),
    );

    // Content setters (since we can't intercept property writes).
    obj.set(
        String::from("setTextContent"),
        native_fn("setTextContent", el_set_text_content),
    );
    obj.set(
        String::from("setInnerHTML"),
        native_fn("setInnerHTML", el_set_inner_html),
    );
    obj.set(
        String::from("setStyle"),
        native_fn("setStyle", el_set_style),
    );

    obj.set(
        String::from("getRootNode"),
        native_fn("getRootNode", el_get_root_node),
    );
    // Misc.
    obj.set(String::from("matches"), native_fn("matches", el_matches));
    obj.set(String::from("closest"), native_fn("closest", el_closest));
    obj.set(String::from("focus"), native_fn("focus", el_focus));
    obj.set(String::from("blur"), native_fn("blur", el_blur));
    obj.set(String::from("click"), native_fn("click", el_click));
    obj.set(
        String::from("scrollIntoView"),
        native_fn("scrollIntoView", super::box_scroll::into_view),
    );
    obj.set(
        String::from("scrollTo"),
        native_fn("scrollTo", super::box_scroll::to),
    );
    obj.set(
        String::from("scrollBy"),
        native_fn("scrollBy", super::box_scroll::by),
    );
    obj.set(String::from("animate"), native_fn("animate", el_animate));
    obj.set(
        String::from("getBoundingClientRect"),
        native_fn("getBoundingClientRect", el_get_bounding_rect),
    );
    obj.set(
        String::from("getClientRects"),
        native_fn("getClientRects", el_get_client_rects),
    );
    obj.set(
        String::from("toString"),
        native_fn("toString", el_to_string),
    );
}

/// Build one wrapper. Children, parent and sibling links are resolved on
/// demand, so a selector never needs to wrap the rest of the DOM.
pub fn make_element(vm: &mut Vm, node_id: i64) -> JsValue {
    if let Some(existing) = get_bridge(vm).and_then(|b| b.element_wrappers.get(&node_id).cloned()) {
        return existing;
    }
    let element = new_wrapper(vm, node_id);
    components::adopt_declared_shadow(vm, &element, node_id);
    element
}

fn new_wrapper(vm: &mut Vm, node_id: i64) -> JsValue {
    // Read properties from DOM or virtual node store.
    let tag_name = read_tag_name(vm, node_id);
    let is_template = tag_name.eq_ignore_ascii_case("template");
    let node_type = read_node_type(vm, node_id);
    if node_type == 1.0 {
        if let Some(element) = element_from_template(vm, node_id, &tag_name) {
            return element;
        }
    }
    // Helper to read a string attribute or empty string.
    let attr_or_empty = |vm: &mut Vm, name: &str| -> String {
        match read_attribute(vm, node_id, name) {
            JsValue::String(s) => s.into(),
            _ => String::new(),
        }
    };

    // Build the element object.
    let mut obj = JsObject::new();
    let prototype_ctor = match node_type as u32 {
        1 => vm.get_global(html_constructor_for_tag_name(&tag_name)),
        3 => vm.get_global("Text"),
        8 => vm.get_global("Comment"),
        _ => vm.get_global("Node"),
    };
    if let JsValue::Function(func) = prototype_ctor {
        obj.prototype = func.borrow().prototype.clone();
    }
    // Element inherits its event handlers from the DOM prototype chain.
    // The initial document wrappers can predate window initialisation.
    if obj.prototype.is_none() {
        install_event_handler_accessors(&mut obj);
    }

    // Identity.
    obj.set(String::from("__nodeId"), JsValue::Number(node_id as f64));

    // Properties.
    obj.set(String::from("nodeType"), JsValue::Number(node_type));
    let svg_name = crate::inline_svg::element_name(&tag_name).filter(|_| node_type == 1.0);
    // Only elements of HTML documents report capitals (DOM, 4.9).
    let shown = svg_name.map_or_else(|| tag_name.clone(), String::from);
    obj.set(String::from("tagName"), JsValue::String(shown.clone().into()));
    let shared_methods = matches!(node_type as u32, 1 | 3 | 8) && obj.prototype.is_some();
    if node_type == 1.0 {
        if !shared_methods {
            obj.set("attachShadow".into(), native_fn("attachShadow", components::attach_shadow));
            obj.set("shadowRoot".into(), JsValue::Null);
        }
    }
    // nodeName: W3C DOM §4.4 — Element→tagName, Text→"#text", Comment→"#comment",
    // Document→"#document", DocumentFragment→"#document-fragment".
    let node_name = match node_type as u32 {
        1 => shown,                               // Element
        3 => String::from("#text"),               // Text
        8 => String::from("#comment"),            // Comment
        9 => String::from("#document"),           // Document
        11 => String::from("#document-fragment"), // DocumentFragment
        _ => tag_name.clone(),
    };
    obj.set(String::from("nodeName"), JsValue::String(node_name.into()));
    obj.set(
        String::from("localName"),
        match svg_name {
            Some(name) => JsValue::String(name.into()),
            None => JsValue::String(tag_name.to_ascii_lowercase().into()),
        },
    );
    // Reflected getters read the current DOM on demand. In particular,
    // creating a collection must not serialize every descendant's subtree.
    // The muted attribute supplies the initial state. Script may subsequently
    // unmute playback without removing that attribute.
    if tag_name == "DIALOG" { dialog::install(&mut obj); }
    if tag_name == "DETAILS" { dialog::install_open(&mut obj); }
    if matches!(tag_name.as_str(), "VIDEO" | "AUDIO") {
        install_reflected_accessors(&mut obj, &["loop"]);
        super::media::install_volume(&mut obj, !read_attribute(vm, node_id, "muted").is_null());
    }
    if tag_name == "INPUT" {
        obj.set("setSelectionRange".into(), native_fn("setSelectionRange", input_selection::set_range));
    }
    // Additional form properties (HTML §4.10).
    if matches!(tag_name.as_str(), "INPUT" | "SELECT" | "TEXTAREA" | "BUTTON" | "FORM") {
        if matches!(tag_name.as_str(), "INPUT" | "TEXTAREA") {
            install_reflected_accessors(&mut obj, &["placeholder"]);
        }
    }
    if tag_name.eq_ignore_ascii_case("select") {
        obj.properties.insert("options".into(), Property::accessor(
            Some(native_fn("get options", |vm, _| {
                el_get_elements_by_tag_name(vm, &[JsValue::String("option".into())])
            })), None));
    }
    // selectedIndex for <select> (reflects DOM `selected` attr on <option> children).
    let selected_index = read_attribute(vm, node_id, "selectedIndex");
    if !matches!(selected_index, JsValue::Null) {
        obj.set(String::from("selectedIndex"), selected_index);
    }
    if matches!(node_type as u32, 3 | 8) {
        let text = read_text_content(vm, node_id);
        obj.set(String::from("length"), JsValue::Number(text.encode_utf16().count() as f64));
    }

    // Tree links, geometry and constant defaults are inherited from the DOM
    // prototypes. Copies on each node made large collections expensive.
    if !shared_methods {
        defer_children(&mut obj);
        for name in [
            "parentNode", "parentElement", "previousSibling", "nextSibling",
            "previousElementSibling", "nextElementSibling",
        ] {
            obj.properties.insert(name.into(), Property::accessor(Some(accessor_fn(name, false, el_tree_link)), None));
        }
    }
    if matches!(
        tag_name.as_str(),
        "INPUT" | "TEXTAREA" | "SELECT" | "BUTTON" | "FIELDSET" | "OUTPUT"
    ) {
        obj.set(String::from("form"), form_owner_element(vm, node_id));
    }

    // Early bootstrap wrappers can predate the DOM prototypes.
    if !shared_methods {
        install_element_views(&mut obj);
        install_direct_node_methods(&mut obj);
    }

    // Node properties (W3C DOM §4.4).
    if !shared_methods {
        install_connection(&mut obj);
        let document = vm.get_global("document");
        install_node_defaults(&mut obj);
    }

    if svg_name.is_some() {
        obj.set_hidden("namespaceURI".into(), JsValue::String("http://www.w3.org/2000/svg".into()));
    }

    // outerHTML (W3C DOM Parsing §3) is a reflected property — see
    // INSTANCE_REFLECTED_PROPERTIES / el_reflected_property_get.

    // Intrinsic canvas dimensions are independent of CSS presentation size.
    if tag_name == "CANVAS" {
        for (name, default) in [("width",300),("height",150)] {
            let value=parse_dimension_attr(vm,node_id,name).unwrap_or(default);
            obj.set(name.into(),JsValue::Number(value as f64));
        }
        obj.set(
            String::from("getContext"),
            native_fn("getContext", el_get_context),
        );
        obj.set(
            String::from("toDataURL"),
            native_fn("toDataURL", super::canvas::to_data_url),
        );
    }

    // <form> element: add submit(), reset(), elements, checkValidity().
    if tag_name == "FORM" {
        obj.set(
            String::from("submit"),
            native_fn("submit", |vm, _args| {
                let this = vm.current_this.clone();
                let nid = extract_node_id(&this);
                if dialog::script_submit(vm, nid, None, false) {
                    return JsValue::Undefined;
                }
                if nid >= 0 {
                    if let Some(bridge) = get_bridge(vm) {
                        bridge.mutations.push(crate::js::DomMutation::FormSubmit {
                            form_node_id: nid as usize,
                        });
                    }
                }
                JsValue::Undefined
            }),
        );
        obj.set(
            String::from("requestSubmit"),
            native_fn("requestSubmit", |vm, args| {
                let this = vm.current_this.clone();
                let nid = extract_node_id(&this);
                let submitter = args.first().map(extract_node_id).filter(|&id| id != -9999);
                if dialog::script_submit(vm, nid, submitter, true) {
                    return JsValue::Undefined;
                }
                let source = submitter.unwrap_or(nid);
                if source >= 0 {
                    if let Some(bridge) = get_bridge(vm) {
                        bridge.mutations.push(crate::js::DomMutation::FormSubmit {
                            form_node_id: source as usize,
                        });
                    }
                }
                JsValue::Undefined
            }),
        );
        obj.set(
            String::from("reset"),
            native_fn("reset", |vm, _args| {
                let this = vm.current_this.clone();
                let nid = extract_node_id(&this);
                if nid >= 0 {
                    if let Some(bridge) = get_bridge(vm) {
                        bridge.mutations.push(crate::js::DomMutation::FormReset {
                            form_node_id: nid as usize,
                        });
                    }
                }
                JsValue::Undefined
            }),
        );
    }

    // Set property-write interception hook so that assignments like
    // el.textContent = "x" record DOM mutations.
    obj.set_hook = Some(dom_property_hook);
    obj.set_hook_data = node_id as usize as *mut u8;
    if !shared_methods {
        install_reflected_accessors(&mut obj, INSTANCE_REFLECTED_PROPERTIES);
        if matches!(node_type as u32, 3 | 8) {
            install_reflected_accessors(&mut obj, &["data"]);
        }
    }
    if matches!(tag_name.as_str(), "STYLE" | "LINK") {
        obj.properties.insert("sheet".into(), Property::accessor(
            Some(native_fn("get sheet", super::document::stylesheets::element_sheet)), None));
    }
    if tag_name == "IFRAME" {
        // Iframe has live browsing-context properties. Install this after the
        // generic reflected properties so src/contentDocument/contentWindow
        // are not overwritten by plain attribute accessors.
        let src_val = attr_or_empty(vm, "src");
        let srcdoc_val = attr_or_empty(vm, "srcdoc");
        install_iframe_shim(vm, &mut obj, &src_val, &srcdoc_val);
    }

    let result = JsValue::Object(Rc::new(RefCell::new(obj)));

    // HTML <template> element: expose .content as a DocumentFragment-like
    // object whose children are the template's DOM children.  This allows
    // `template.content.cloneNode(true)` to work as specified in the HTML
    // Living Standard (§4.12.3).
    if is_template {
        let content_obj = make_template_content(vm, node_id);
        if let JsValue::Object(ref obj_rc) = result {
            // HTMLTemplateElement.content is a DocumentFragment. The generic
            // reflected content attribute installed above belongs to <meta>.
            obj_rc.borrow_mut().properties.insert(
                String::from("content"), Property::data(content_obj),
            );
        }
    }

    // Native DOM members normally live on prototypes. Keep the instance
    // implementation out of Object.keys and JSON while allowing new expandos.
    if let JsValue::Object(instance) = &result {
        for property in instance.borrow_mut().properties.values_mut() {
            property.enumerable = false;
        }
    }

    if node_id != -9999 {
        if let Some(bridge) = get_bridge(vm) {
            if let (true, JsValue::Object(instance)) = (node_type == 1.0 && shared_methods, &result) {
                let instance = instance.borrow();
                if has_template(&tag_name) && !instance.properties.contains_key("selectedIndex") {
                    bridge.element_wrappers.add_template(tag_name, instance.clone());
                }
            }
            bridge.element_wrappers.insert(node_id, result.clone());
        }
    }

    result
}

/// Elements whose own properties depend only on the tag, apart from those
/// that `element_from_template` sets again.
fn has_template(tag_name: &str) -> bool {
    !matches!(
        tag_name,
        "TEMPLATE" | "DIALOG" | "DETAILS" | "VIDEO" | "AUDIO" | "FORM" | "CANVAS" | "STYLE" | "LINK" | "IFRAME"
    )
}

/// Set a property that usually exists already.
pub(super) fn put(obj: &mut JsObject, name: &str, value: JsValue) {
    match obj.properties.get_mut(name) {
        Some(property) => property.value = value,
        None => obj.set(name.into(), value),
    }
}

/// Collections and re-rendered lists create many equal elements. Copy the
/// first one of its kind instead of assembling every property again.
fn element_from_template(vm: &mut Vm, node_id: i64, tag_name: &str) -> Option<JsValue> {
    if node_id == -9999 || !read_attribute(vm, node_id, "selectedIndex").is_null() {
        return None;
    }
    let mut obj = get_bridge(vm)?.element_wrappers.template(tag_name)?;
    let JsValue::Function(constructor) = vm.get_global(html_constructor_for_tag_name(tag_name)) else {
        return None;
    };
    obj.prototype = Some(constructor.borrow().prototype.clone()?);
    obj.set_hook = None;
    put(&mut obj, "__nodeId", JsValue::Number(node_id as f64));
    if matches!(tag_name, "INPUT" | "SELECT" | "TEXTAREA" | "BUTTON") {
    }
    if matches!(tag_name, "INPUT" | "TEXTAREA" | "SELECT" | "BUTTON" | "FIELDSET" | "OUTPUT") {
        let form = form_owner_element(vm, node_id);
        put(&mut obj, "form", form);
    }
    obj.set_hook = Some(dom_property_hook);
    obj.set_hook_data = node_id as usize as *mut u8;
    let element = JsValue::Object(Rc::new(RefCell::new(obj)));
    get_bridge(vm)?.element_wrappers.insert(node_id, element.clone());
    Some(element)
}

fn html_constructor_for_tag_name(tag_name: &str) -> &'static str {
    match tag_name {
        "A" => "HTMLAnchorElement",
        "AREA" => "HTMLAreaElement",
        "BUTTON" => "HTMLButtonElement",
        "CANVAS" => "HTMLCanvasElement",
        "DIV" => "HTMLDivElement",
        "FORM" => "HTMLFormElement",
        "HEAD" => "HTMLHeadElement",
        "HTML" => "HTMLHtmlElement",
        "IFRAME" => "HTMLIFrameElement",
        "IMG" => "HTMLImageElement",
        "INPUT" => "HTMLInputElement",
        "LABEL" => "HTMLLabelElement",
        "LINK" => "HTMLLinkElement",
        "AUDIO" => "HTMLAudioElement",
        "BODY" => "HTMLBodyElement",
        "BR" => "HTMLBRElement",
        "VIDEO" => "HTMLVideoElement",
        "SOURCE" => "HTMLSourceElement",
        "PICTURE" => "HTMLPictureElement",
        "H1" | "H2" | "H3" | "H4" | "H5" | "H6" => "HTMLHeadingElement",
        "LI" => "HTMLLIElement",
        "META" => "HTMLMetaElement",
        "OPTION" => "HTMLOptionElement",
        "P" => "HTMLParagraphElement",
        "SCRIPT" => "HTMLScriptElement",
        "SELECT" => "HTMLSelectElement",
        "SLOT" => "HTMLSlotElement",
        "SPAN" => "HTMLSpanElement",
        "STYLE" => "HTMLStyleElement",
        "TABLE" => "HTMLTableElement",
        "TEMPLATE" => "HTMLTemplateElement",
        "TITLE" => "HTMLTitleElement",
        "TEXTAREA" => "HTMLTextAreaElement",
        "UL" => "HTMLUListElement",
        "SVG" => "SVGSVGElement",
        "CIRCLE" => "SVGCircleElement",
        "DEFS" => "SVGDefsElement",
        "ELLIPSE" => "SVGEllipseElement",
        "G" => "SVGGElement",
        "LINE" => "SVGLineElement",
        "PATH" => "SVGPathElement",
        "POLYGON" => "SVGPolygonElement",
        "POLYLINE" => "SVGPolylineElement",
        "RECT" => "SVGRectElement",
        "SYMBOL" => "SVGSymbolElement",
        "TEXT" => "SVGTextElement",
        "TSPAN" => "SVGTSpanElement",
        "IMAGE" => "SVGImageElement",
        "USE" => "SVGUseElement",
        _ if crate::inline_svg::element_name(tag_name).is_some() => "SVGElement",
        _ => super::webapi::interface_of(tag_name).unwrap_or("HTMLElement"),
    }
}

const NODE_REFLECTED_PROPERTIES: &[&str] = &["textContent"];

// DOM collection queries create many wrappers whose style, classList and
// dataset are never read. Instantiate each live view on first use and keep
// the same object on subsequent reads, even after a virtual node is committed.
pub(super) mod inline_style;
pub(super) use inline_style::{edited_rule_text, of_rule as style_of_rule, set_rule_text};
mod style_writes;
use style_writes::{style_get_priority, style_remove_property, style_set_property};
mod style_names;

fn install_element_views(obj: &mut JsObject) {
    inline_style::install(obj);
    obj.properties.insert("classList".into(), Property::accessor(
        Some(accessor_fn("classList", false, el_view)), Some(accessor_fn("classList", true, set_class_list)),
    ));
    obj.properties.insert("dataset".into(), Property::accessor(Some(accessor_fn("dataset", false, el_view)), None));
}

/// The list of an element that somebody asked for.
const CLASS_LIST: &str = "\0classList";

/// `classList` is [SameObject, PutForwards=value].
fn set_class_list(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let value = arg_string(vm, args, 0);
    el_set_attribute(vm, &[JsValue::String("class".into()), JsValue::String(value.into())])
}

fn el_view(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let name = vm.current_property_name.as_str();
    let node_id = this_node_id(vm);
    if node_id == -9999 {
        return JsValue::Undefined;
    }
    let view = match name {
        "classList" => {
            // The setter stays, so the list has a place of its own.
            let known = vm.current_this.get_property(CLASS_LIST);
            if known.is_object() {
                return known;
            }
            let value = vm.current_this.get_property("__dom_prop_className");
            let class = match value {
                JsValue::String(s) => s,
                _ => match read_attribute(vm, node_id, "class") {
                    JsValue::String(s) => s,
                    _ => String::new().into(),
                },
            };
            let list = classlist::make_class_list(vm, node_id, &class);
            vm.current_this.set_hidden_property(CLASS_LIST.into(), list.clone());
            return list;
        }
        "dataset" => make_dataset(vm, node_id),
        _ => return JsValue::Undefined,
    };
    vm.current_this.set_hidden_property(vm.current_property_name.clone().into(), view.clone());
    view
}

/// Keep a dataset object handed out earlier in step with the attribute.
fn update_dataset(element: &JsValue, name: &str, value: Option<&str>) {
    let Some(suffix) = name.get(..5).filter(|p| p.eq_ignore_ascii_case("data-")).map(|_| &name[5..]) else {
        return;
    };
    let JsValue::Object(dataset) = element.get_property("dataset") else { return };
    let mut dataset = dataset.borrow_mut();
    let hook = dataset.set_hook.take();
    let key = data_attr_to_camel(&suffix.to_ascii_lowercase());
    match value {
        Some(value) => dataset.set(key, JsValue::String(value.into())),
        None => {
            dataset.delete(&key);
        }
    }
    dataset.set_hook = hook;
}

fn make_dataset(vm: &mut Vm, node_id: i64) -> JsValue {
    let mut dataset = JsObject::new();
    dataset.prototype = constructor_prototype(vm, "DOMStringMap");
    let mut add = |name: &str, value: &str| {
        if let Some(suffix) = name.strip_prefix("data-") {
            dataset.set(data_attr_to_camel(suffix), JsValue::String(value.into()));
        }
    };
    if let Some(bridge) = get_bridge(vm) {
        if let Some(id) = bridge.resolve_node_id(node_id) {
            if let Some(node) = bridge.dom().nodes.get(id) {
                if let crate::dom::NodeType::Element { attrs, .. } = &node.node_type {
                    for attr in attrs {
                        add(&attr.name, &attr.value);
                    }
                }
            }
        } else if let Some(node) = bridge.get_virtual(node_id) {
            for (name, value) in &node.attrs {
                add(name, value);
            }
        }
    }
    dataset.set_hook = Some(dataset_property_hook);
    dataset.stores_text = true;
    dataset.set_hook_data = node_id as usize as *mut u8;
    JsValue::Object(Rc::new(RefCell::new(dataset)))
}

const INSTANCE_REFLECTED_PROPERTIES: &[&str] = &[
    "lang",
    "dir",
    "className",
    "innerHTML",
    "outerHTML",
    "textContent",
    "innerText",
    "value",
    "src",
    "srcdoc",
    "href",
    "content",
    "httpEquiv",
    "id",
    "name",
    "type",
    "alt",
    "target",
    "rel",
    "title",
    "download",
];

/// Follow the live collection, including detached nodes and edits queued
/// for the next layout. Comments do not contribute to descendant text.
pub(super) fn live_descendant_text(vm: &mut Vm, root: &JsValue) -> String {
    let mut ids = match fragment_children(root) {
        Some(nodes) => nodes.iter().map(extract_node_id).collect(),
        None => read_all_child_ids(vm, extract_node_id(root)),
    };
    ids.reverse();
    let mut seen = alloc::collections::BTreeSet::new();
    let mut text = String::new();
    while let Some(id) = ids.pop() {
        if !seen.insert(id) {
            continue;
        }
        match read_node_type(vm, id) as i32 {
            1 => ids.extend(read_all_child_ids(vm, id).into_iter().rev()),
            3 => text.push_str(&super::live_text(vm, id)),
            _ => {}
        }
    }
    text
}

// ═══════════════════════════════════════════════════════════
// HTML <template> element — DocumentFragment .content
// ═══════════════════════════════════════════════════════════

/// Build a DocumentFragment-like JsObject for `<template>.content`.
///
/// The fragment exposes `children`, `childNodes`, `firstChild`, `lastChild`,
/// `querySelector`, `querySelectorAll`, `getElementById`, and `cloneNode`.
/// The contents of a parsed template live in a fragment of their own
/// (HTML, 4.12.3). They are no children of the template element.
fn make_template_content(vm: &mut Vm, template: i64) -> JsValue {
    let fragment = super::document::doc_create_document_fragment(vm, &[]);
    fragment.set_hidden_property(components::INERT.into(), JsValue::Bool(true));
    let Some(bridge) = get_bridge(vm) else { return fragment };
    let dom = bridge.dom();
    let Some(id) = bridge.resolve_node_id(template).filter(|&id| dom.tag(id) == Some(crate::dom::Tag::Template)) else {
        return fragment;
    };
    let children: Vec<usize> = dom.nodes[id].children.iter().copied().filter(|&child| !dom.is_shadow_root(child)).collect();
    if !children.is_empty() {
        let dom: *const crate::dom::Dom = dom;
        // SAFETY: the committed document outlives this call into the bridge,
        // and building detached nodes only queues changes to it.
        let dom = unsafe { &*dom };
        for child in components::build(vm, dom, &mut |id| dom.nodes[id].node_type.clone(), children, None, &mut Default::default(), false) {
            let handle = make_element(vm, child);
            js_append_child(vm, &fragment, handle);
        }
        mark_template_scripts(vm, &fragment);
    }
    fragment
}

/// Read ALL child node IDs of a real DOM node (elements + text nodes).
/// Unlike `read_child_ids` which filters to elements only, this returns
/// every child so that deep cloning preserves text nodes.
pub(super) fn read_all_child_ids(vm: &mut Vm, node_id: i64) -> Vec<i64> {
    if let Some(bridge) = get_bridge(vm) {
            // Fragment insertions and moves update the live collections
            // synchronously, before virtual nodes are committed to the DOM.
            if let Some(handle) = bridge.element_wrappers.get(&node_id) {
                if let JsValue::Array(nodes) = handle.get_property("childNodes") {
                    return nodes.borrow().elements.values().map(extract_node_id).collect();
                }
            }
        if node_id >= 0 {
            let dom = bridge.dom();
            let nid = node_id as usize;
            if dom.tag(nid) == Some(crate::dom::Tag::Template) {
                return Vec::new();
            }
            if nid < dom.nodes.len() {
                return dom.nodes[nid]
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

// ═══════════════════════════════════════════════════════════
// Element native methods
// ═══════════════════════════════════════════════════════════

mod choice;
pub(super) mod components;
mod slots;
pub(super) mod markup;
#[cfg(all(test, feature = "host"))]
mod live_tests;
pub(super) mod placement;
mod position;
mod frame_dom;
mod inner_text;
pub(super) mod live_frame;
pub(crate) use live_frame::nested::Waiting as WaitingFrame;
pub(super) mod parsed;

/// Compare live children and attributes without serializing an entire tree.
/// Attribute order is immaterial, while child order and text are significant.
fn el_is_equal_node(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(rhs @ JsValue::Object(_)) = args.first() else { return JsValue::Bool(false) };
    let mut pending = alloc::vec![(vm.current_this.clone(), rhs.clone())];
    let mut seen = alloc::collections::BTreeSet::new();
    while let Some((a, b)) = pending.pop() {
        if a.strict_eq(&b) { continue; }
        let kind = a.get_property("nodeType").to_number();
        if kind != b.get_property("nodeType").to_number() ||
            !a.get_property("nodeName").strict_eq(&b.get_property("nodeName")) {
            return JsValue::Bool(false);
        }
        let pair = (extract_node_id(&a), extract_node_id(&b));
        if !seen.insert(pair) { continue; }
        if kind == 3.0 || kind == 8.0 {
            if !vm.get_property_invoking_getter(&a, "data").strict_eq(&vm.get_property_invoking_getter(&b, "data")) {
                return JsValue::Bool(false);
            }
            continue;
        }
        let mut left = node_attributes(vm, pair.0);
        let mut right = node_attributes(vm, pair.1);
        left.sort_unstable();
        right.sort_unstable();
        if left != right { return JsValue::Bool(false); }
        ensure_children(vm, &a);
        ensure_children(vm, &b);
        if let (JsValue::Array(l), JsValue::Array(r)) =
            (a.get_property("childNodes"), b.get_property("childNodes")) {
            let l = l.borrow();
            let r = r.borrow();
            if l.len() != r.len() { return JsValue::Bool(false); }
            pending.extend(l.elements.values().cloned().zip(r.elements.values().cloned()));
        }
    }
    JsValue::Bool(true)
}

// ── Query methods ──

/// Compile a selector for a script. None after raising a SyntaxError.
pub(super) fn parse_selector<'a>(vm: &mut Vm, text: &'a str) -> Option<selector::Selector<'a>> {
    let parsed = selector::Selector::new(text);
    if !parsed.is_valid() {
        let message = alloc::format!("'{text}' is not a valid selector.");
        let error = super::window::exception::make(vm, &message, "SyntaxError");
        vm.throw_native(error);
        return None;
    }
    if text.contains(":focus") {
        let active = vm.get_global("document").get_property("__activeElement");
        let focus = active.is_object().then(|| extract_node_id(&active));
        if let Some(bridge) = get_bridge(vm) { bridge.focus = focus; }
    }
    Some(parsed)
}

fn el_query_selector(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let sel = arg_string(vm, args, 0);
    let Some(query) = parse_selector(vm, &sel) else { return JsValue::Undefined };
    let root = this_node_id(vm);
    let found = find_descendants(vm, root, ElementQuery::Selector(&query), true);
    found.first().map_or(JsValue::Null, |&id| make_element(vm, id))
}

fn el_query_selector_all(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let sel = arg_string(vm, args, 0);
    let Some(query) = parse_selector(vm, &sel) else { return JsValue::Undefined };
    let root = this_node_id(vm);
    let found = find_descendants(vm, root, ElementQuery::Selector(&query), false);
    let elements = found.into_iter().map(|id| make_element(vm, id)).collect();
    super::lists::make(vm, List::Nodes, elements)
}

pub(super) fn el_get_elements_by_tag_name(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = arg_string(vm, args, 0);
    let root = this_node_id(vm);
    let ids = find_descendants(vm, root, ElementQuery::Tag(&name), false);
    {
        let nodes = ids.into_iter().map(|id| make_element(vm, id)).collect();
        super::lists::make(vm, List::Collection, nodes)
    }
}

pub(super) fn find_first_descendant_matching(vm: &mut Vm, root_id: i64, sel: &str) -> Option<i64> {
    find_descendants(vm, root_id, ElementQuery::Selector(&selector::Selector::new(sel)), true).into_iter().next()
}

enum ElementQuery<'a> {
    Tag(&'a str),
    Classes(&'a str),
    Selector(&'a selector::Selector<'a>),
}

fn matches_classes(classes: &str, required: &str) -> bool {
    !required.trim().is_empty() && required.split_ascii_whitespace()
        .all(|name| classes.split_ascii_whitespace().any(|token| name == token))
}

// Element queries exclude the receiver and must never leak unrelated nodes
// into the result. Libraries use these lists to remove listeners on children
// about to be replaced, including children of still-detached elements.
fn find_descendants(vm: &mut Vm, root: i64, query: ElementQuery, first: bool) -> Vec<i64> {
    let mut ids = Vec::new();
    if let Some(bridge) = get_bridge(vm) {
        // Committed links hold while no pending edit reaches into the subtree.
        let within = |id: i64| id == root || match (bridge.resolve_node_id(id), bridge.resolve_node_id(root)) {
            (Some(id), Some(root)) => bridge.dom().within(id, root),
            _ => false,
        };
        let changed = bridge.mutations.iter().rev().any(|mutation| match mutation {
            DomMutation::AppendChild{parent_id,..} | DomMutation::InsertBefore{parent_id,..}
            | DomMutation::RemoveChild{parent_id,..} | DomMutation::ReplaceChild{parent_id,..} => within(*parent_id),
            DomMutation::RemoveNode{node_id} | DomMutation::SetOuterHTML{node_id,..}
            | DomMutation::SetInnerHTML{node_id,..} | DomMutation::SetTextContent{node_id,..} => within(*node_id),
            _ => false,
        });
        if let Some(real) = bridge.resolve_node_id(root).filter(|_|!changed) {
            let dom = bridge.dom();
            if let ElementQuery::Selector(query) = query {
                let scratch = selector::Query::live(bridge, root);
                // Queued attributes are not in the index.
                let keys = || query.keys().filter(|_| scratch.pending.changed().next().is_none());
                let test = |id: usize| query.matches_live(bridge, id as i64, &scratch);
                return selector::find_below(dom, real, keys, test, if first { 1 } else { usize::MAX })
                    .into_iter().map(|id| id as i64).collect();
            }
            let root = real;
            for id in selector::tree_order(dom, root, false).skip(1) {
                if dom.tag(id).is_none() {
                    continue;
                }
                let matches = match query {
                    ElementQuery::Tag(name) => name == "*" || dom.has_tag_name(id, name),
                    ElementQuery::Classes(required) => dom.attr(id, "class")
                        .is_some_and(|classes| matches_classes(classes, required)),
                    ElementQuery::Selector(_) => unreachable!(),
                };
                if matches {
                    ids.push(id as i64);
                    if first { break; }
                }
            }
            return ids;
        }
    }

    // Before the next DOM commit virtual child links may change several
    // times, so traverse iteratively and guard against cycles.
    let scratch = get_bridge(vm).map(|bridge| selector::Query::live(bridge, root)).unwrap_or_default();
    let mut pending = read_all_child_ids(vm, root);
    pending.reverse();
    let mut seen = alloc::collections::BTreeSet::new();
    seen.insert(root);
    while let Some(id) = pending.pop() {
        if !seen.insert(id) || read_node_type(vm, id) != 1.0 {
            continue;
        }
        let matches = match query {
            ElementQuery::Tag(name) => name == "*" || read_tag_name(vm, id).eq_ignore_ascii_case(name),
            ElementQuery::Classes(required) => matches!(read_attribute(vm, id, "class"),
                JsValue::String(classes) if matches_classes(&classes, required)),
            ElementQuery::Selector(query) => get_bridge(vm)
                .is_some_and(|bridge| query.matches_live(bridge, id, &scratch)),
        };
        if matches {
            ids.push(id);
            if first {break;}
        }
        pending.extend(read_all_child_ids(vm, id).into_iter().rev());
    }
    ids
}

fn el_get_elements_by_class_name(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let classes = arg_string(vm, args, 0);
    let root = this_node_id(vm);
    let ids = find_descendants(vm, root, ElementQuery::Classes(&classes), false);
    let nodes = ids.into_iter().map(|id| make_element(vm, id)).collect();
    super::lists::make(vm, List::Collection, nodes)
}

/// Internal traversal must not call a page's parentNode override. DOM
/// polyfills can implement that getter using contains() itself.
pub(super) fn live_parent(vm: &mut Vm, node: &JsValue) -> JsValue {
    let assigned = node.get_property("parentNode");
    if !assigned.is_undefined() {
        return assigned;
    }
    let id = extract_node_id(node);
    if id == -9999 {
        return JsValue::Null;
    }
    if id == 0 && get_bridge(vm).is_some_and(|b| b.dom().tag(0) == Some(crate::dom::Tag::Html)) {
        return vm.get_global("document");
    }
    let parent = read_parent_id(vm, id);
    if parent == -9999 { JsValue::Null } else { make_element(vm, parent) }
}

/// The parent, or the host of a shadow root.
fn shadow_including_parent(vm: &mut Vm, node: &JsValue) -> JsValue {
    let host = node.get_property("__shadowHost");
    if host.is_object() { host } else { live_parent(vm, node) }
}

fn el_contains(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let mut node = args.first().cloned().unwrap_or(JsValue::Null);
    let target = vm.current_this.clone();
    // Pending JS mutations precede the layout DOM. Use the same live links
    // exposed by parentNode, including the lazy links on parsed wrappers.
    for _ in 0..4096 {
        if !node.is_object() {
            break;
        }
        if node.strict_eq(&target) {
            return JsValue::Bool(true);
        }
        node = live_parent(vm, &node);
    }
    JsValue::Bool(false)
}

pub(super) fn el_remove(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let nid = this_node_id(vm);
    if let Some(bridge) = get_bridge(vm) {
        bridge
            .mutations
            .push(DomMutation::RemoveNode { node_id: nid });
    }
    let node = vm.current_this.clone();
    parsed::remember(vm, &node, &node);
    js_detach_from_old_parent(vm, &node);
    components::removed(vm, &node);
    JsValue::Undefined
}

// ── Content setters ──

fn el_set_text_content(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let nid = this_node_id(vm);
    let text = arg_string(vm, args, 0);

    if let Some(bridge) = get_bridge(vm) {
        if nid < 0 {
            if let Some(vn) = bridge.get_virtual_mut(nid) {
                vn.text_content = text.clone();
            }
        }
        bridge.mutations.push(DomMutation::SetTextContent {
            node_id: nid,
            text: text.clone(),
        });
    }

    if let JsValue::Object(obj) = &vm.current_this {
        let mut o = obj.borrow_mut();
        o.set(String::from("textContent"), JsValue::String(text.clone().into()));
        o.set(String::from("innerText"), JsValue::String(text.into()));
    }
    JsValue::Undefined
}

fn el_set_inner_html(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let nid = this_node_id(vm);
    let html = arg_string(vm, args, 0);

    if let Some(bridge) = get_bridge(vm) {
        bridge.mutations.push(DomMutation::SetInnerHTML {
            node_id: nid,
            html: html.clone(),
        });
    }

    if let JsValue::Object(obj) = &vm.current_this {
        obj.borrow_mut()
            .set(String::from("innerHTML"), JsValue::String(html.into()));
    }
    JsValue::Undefined
}

fn el_set_style(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let nid = this_node_id(vm);
    let prop = arg_string(vm, args, 0);
    let val = arg_string(vm, args, 1);

    if let Some(bridge) = get_bridge(vm) {
        bridge.mutations.push(DomMutation::SetStyleProperty {
            node_id: nid,
            property: prop.clone(),
            value: val.clone(),
        });
    }

    // Updating the view must not queue the mutation a second time.
    let view = inline_style::get(vm, &[]);
    view.set_hidden_property(prop, JsValue::String(val.into()));
    JsValue::Undefined
}

// ── Misc ──

/// State every node starts with. Script and layout writes create own
/// properties that take precedence.
pub(super) fn install_node_defaults(obj: &mut JsObject) {
    // React 19 relies on ownerDocument.defaultView to find the window object.
    let mut owner = Property::accessor(Some(native_fn("get ownerDocument", parsed::owner)), None);
    owner.enumerable = false;
    obj.properties.insert("ownerDocument".into(), owner);
    for name in ["offsetParent", "offsetTop", "offsetLeft", "clientTop", "clientLeft"] {
        obj.properties.insert(name.into(), Property::accessor(Some(accessor_fn(name, false, el_offset)), None));
    }
    for name in ["scrollTop", "scrollLeft"] {
        obj.properties.insert(name.into(), Property::accessor(
            Some(accessor_fn(name, false, super::box_scroll::get)), Some(accessor_fn(name, true, super::box_scroll::set))));
    }
    obj.properties.insert("shadowRoot".into(), Property::hidden(JsValue::Null));
    // Elements of other namespaces have a value of their own.
    let namespace = native_fn("get namespaceURI", |vm, _| match &vm.current_this {
        JsValue::Object(node) => match node.borrow().properties.get("namespaceURI") {
            Some(own) if own.accessors.is_none() => own.value.clone(),
            _ => JsValue::String("http://www.w3.org/1999/xhtml".into()),
        },
        _ => JsValue::Undefined,
    });
    obj.properties.insert("namespaceURI".into(), Property::accessor(Some(namespace), None));
    // A cached wrapper outlives its first layout, so reads consult the
    // committed layout.
    for name in ["offsetWidth", "offsetHeight", "clientWidth", "clientHeight", "scrollWidth", "scrollHeight"] {
        obj.properties.insert(name.into(), Property::accessor(Some(accessor_fn(name, false, el_dimension)), None));
    }
    obj.invalidate_shape();
}

fn el_to_string(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let this = vm.current_this.clone();
    // Links stringify to their address (HTMLHyperlinkElementUtils).
    if matches!(this.get_property("localName").to_js_string().as_str(), "a" | "area") {
        return vm.get_property_invoking_getter(&this, "href");
    }
    let interface = vm.get_property_with_proto(&this, libjs::vm::native_symbol::WELL_KNOWN_TO_STRING_TAG);
    let interface = match interface {
        JsValue::String(name) if !name.is_empty() => name.into(),
        _ => String::from("HTMLElement"),
    };
    JsValue::String(alloc::format!("[object {interface}]").into())
}

// ── matches / closest (W3C DOM §4.4) ──

fn el_matches(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let id = this_node_id(vm);
    let sel = arg_string(vm, args, 0);
    let Some(query) = parse_selector(vm, &sel) else { return JsValue::Undefined };
    JsValue::Bool(get_bridge(vm)
        .is_some_and(|bridge| query.matches_live(bridge, id, &selector::Query::live(bridge, id))))
}

fn el_closest(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let sel = arg_string(vm, args, 0);
    let Some(query) = parse_selector(vm, &sel) else { return JsValue::Undefined };
    // Newly created nodes can have negative IDs. Walk their live parent
    // links so detached subtrees work before the next layout commit.
    let mut node = vm.current_this.clone();
    let start = extract_node_id(&node);
    let scratch = get_bridge(vm).map(|bridge| selector::Query::live(bridge, start)).unwrap_or_default();
    for _ in 0..4096 {
        let id = extract_node_id(&node);
        if id == -9999 || read_node_type(vm, id) != 1.0 || node.get_property("__shadowHost").is_object() {
            break;
        }
        if get_bridge(vm).is_some_and(|bridge| query.matches_live(bridge, id, &scratch)) {
            return node;
        }
        node = live_parent(vm, &node);
    }
    JsValue::Null
}

// ── getRootNode (W3C DOM §4.4.3) ──

fn el_get_root_node(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let composed = args.first().is_some_and(|o| o.get_property("composed").to_boolean());
    let mut node = vm.current_this.clone();
    for _ in 0..4096 {
        let host = node.get_property("__shadowHost");
        let parent = if composed && host.is_object() { host } else { live_parent(vm, &node) };
        if !parent.is_object() || parent.strict_eq(&node) {
            break;
        }
        node = parent;
    }
    node
}

fn el_noop(_vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    JsValue::Undefined
}

pub(super) mod animation;
use animation::animate as el_animate;

fn parse_animation_options(options: Option<&JsValue>) -> (u64, u64, u32, bool) {
    match options {
        Some(JsValue::Number(n)) => (n.max(0.0) as u64, 0, 1, false),
        Some(JsValue::Object(obj)) => {
            let o = obj.borrow();
            let duration = o.get("duration").to_number().max(0.0) as u64;
            let delay = o.get("delay").to_number().max(0.0) as u64;
            let iterations_val = o.get("iterations");
            let iterations = if iterations_val.to_number().is_infinite()
                || matches!(iterations_val, JsValue::String(ref s) if s.eq_ignore_ascii_case("infinity"))
            {
                0
            } else {
                iterations_val.to_number().max(1.0) as u32
            };
            let fill_forwards = match o.get("fill") {
                JsValue::String(s) => s == "forwards" || s == "both",
                _ => false,
            };
            (duration, delay, iterations, fill_forwards)
        }
        _ => (0, 0, 1, false),
    }
}

fn read_keyframe_number(keyframes: &JsValue, name: &str, last: bool) -> Option<f32> {
    match read_keyframe_value(keyframes, name, last)? {
        JsValue::Number(n) => Some(n as f32),
        JsValue::String(s) => s.parse::<f32>().ok(),
        other => Some(other.to_number() as f32).filter(|n| n.is_finite()),
    }
}

fn read_keyframe_string(keyframes: &JsValue, name: &str, last: bool) -> Option<String> {
    match read_keyframe_value(keyframes, name, last)? {
        JsValue::String(s) if !s.is_empty() => Some(s.into()),
        JsValue::Number(n) => Some(alloc::format!("{}", n)),
        _ => None,
    }
}

fn read_keyframe_value(keyframes: &JsValue, name: &str, last: bool) -> Option<JsValue> {
    match keyframes {
        JsValue::Array(arr) => {
            let a = arr.borrow();
            if a.length == 0 {
                return None;
            }
            Some(
                a.get(if last { a.length - 1 } else { 0 })
                    .get_property(name),
            )
        }
        JsValue::Object(obj) => {
            let value = obj.borrow().get(name);
            match value {
                JsValue::Array(arr) => {
                    let a = arr.borrow();
                    if a.length == 0 {
                        None
                    } else {
                        Some(a.get(if last { a.length - 1 } else { 0 }))
                    }
                }
                JsValue::Undefined => None,
                other => Some(other),
            }
        }
        _ => None,
    }
}

// ═══════════════════════════════════════════════════════════
// CSSStyleDeclaration (W3C CSSOM §6.7.2)
// ═══════════════════════════════════════════════════════════

/// Inline declarations and computed styles implement the same CSSOM
/// interface. Share method objects across every declaration in a realm.
pub(super) fn css_declaration_constructor(vm: &mut Vm) -> JsValue {
    let ctor = super::window::make_native_constructor(
        vm,
        "CSSStyleDeclaration",
        super::window::illegal_constructor,
        None,
    );
    let prototype = vm.get_property_with_proto(&ctor, "prototype");
    style_names::install(&prototype);
    prototype.set_property(
        "setProperty".into(),
        native_fn("setProperty", style_set_property),
    );
    if let JsValue::Object(prototype) = &prototype {
        inline_style::install_text(&mut prototype.borrow_mut());
        super::lists::iterate_by_index(&mut prototype.borrow_mut(), "CSSStyleDeclaration");
    }
    prototype.set_property(
        "getPropertyValue".into(),
        native_fn("getPropertyValue", style_get_property_value),
    );
    prototype.set_property(
        "removeProperty".into(),
        native_fn("removeProperty", style_remove_property),
    );
    prototype.set_property(
        "getPropertyPriority".into(),
        native_fn("getPropertyPriority", style_get_priority),
    );
    prototype.set_property(
        "item".into(),
        native_fn("item", inline_style::item),
    );
    ctor
}

pub(super) fn attach_style_prototype(vm: &mut Vm, style: &mut JsObject, computed: bool) {
    style.prototype = constructor_prototype(vm, "CSSStyleDeclaration");
    style.internal_tag = Some(
        if computed {
            "ComputedStyle"
        } else {
            "CSSStyleDeclaration"
        }
        .into(),
    );
}

fn check_style_receiver(vm: &mut Vm, mutate: bool) -> bool {
    let computed = match &vm.current_this {
        JsValue::Object(o) => match o.borrow().internal_tag.as_deref() {
            Some("CSSStyleDeclaration") => return true,
            Some("ComputedStyle") => true,
            _ => false,
        },
        _ => false,
    };
    if computed && !mutate {
        return true;
    }
    let error = if computed {
        let err = vm.make_error("Computed styles are read-only");
        err.set_property(
            "name".into(),
            JsValue::String("NoModificationAllowedError".into()),
        );
        err
    } else {
        vm.make_type_error("Illegal invocation")
    };
    vm.throw_native(error);
    false
}

/// Create a CSSStyleDeclaration object for an element.
///
/// This object acts like `element.style` with:
/// - `setProperty(name, value)` / `getPropertyValue(name)` / `removeProperty(name)`
/// - `cssText` getter
/// - Direct property assignment (`style.color = "red"`) via set_hook
fn make_css_style_declaration(vm: &mut Vm, node_id: i64) -> JsValue {
    let mut sobj = JsObject::new();
    attach_style_prototype(vm, &mut sobj, false);

    // `__nodeId` so native methods can find the element.
    sobj.set(String::from("__nodeId"), JsValue::Number(node_id as f64));

    sobj.set_hidden("\0index".into(), native_fn("get index", inline_style::indexed));
    // Common CSSOM properties return an empty string on inline style objects
    // until explicitly set. Animation libraries probe these directly.
    for prop in [
        "transform",
        "transformOrigin",
        "translate",
        "scale",
        "rotate",
        "opacity",
        "transition",
        "willChange",
        "display",
    ] {
        sobj.set(String::from(prop), JsValue::String(String::new().into()));
    }
    // set_hook: intercepts `style.color = "red"` and generates SetStyleProperty mutations.
    sobj.set_hook = Some(|_, _, _| {});
    sobj.filter = Some(style_writes::filter);
    sobj.stores_text = true;
    sobj.set_hook_data = node_id as usize as *mut u8;

    JsValue::Object(Rc::new(RefCell::new(sobj)))
}

/// The element whose computed style an object shows.
pub(super) const COMPUTED_NODE: &str = "\0node";

/// getPropertyValue(name) — returns the current value of a CSS property.
fn style_get_property_value(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if !check_style_receiver(vm, false) {
        return JsValue::Undefined;
    }
    let prop = css_prop_from_camel(&arg_string(vm, args, 0));
    let camel = camel_case(&prop);
    if prop.starts_with("--") {
        if let JsValue::Number(node) = vm.current_this.get_property(COMPUTED_NODE) {
            if let Some(value) = super::get_bridge(vm).and_then(|bridge| bridge.variable(node as i64, &prop)) {
                return JsValue::String(value.into());
            }
        }
    }
    if let JsValue::Object(obj) = &vm.current_this {
        let obj = obj.borrow();
        for key in [&camel, &prop] {
            if let Some(JsValue::String(value)) = obj.properties.get(key).map(|property| &property.value) {
                return JsValue::String(value.clone());
            }
        }
    }
    JsValue::String(String::new().into())
}

/// Convert camelCase CSS property name to kebab-case.
/// e.g. `backgroundColor` → `background-color`, `cssFloat` → `float`
fn css_prop_from_camel(name: &str) -> String {
    if name == "cssFloat" {
        return String::from("float");
    }
    if name.starts_with("--") {
        return String::from(name);
    }
    let mut out = String::with_capacity(name.len() + 4);
    if name.strip_prefix("webkit").is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_uppercase())) {
        out.push('-');
    }
    for ch in name.chars() {
        if ch.is_ascii_uppercase() && !name.contains('-') {
            out.push('-');
        }
        out.push(ch.to_ascii_lowercase());
    }
    match out.strip_prefix("-webkit-") {
        Some(plain) if crate::css::is_webkit_alias(plain) => String::from(plain),
        _ => out,
    }
}

/// Convert kebab-case CSS property to camelCase.
/// e.g. `background-color` → `backgroundColor`, `float` → `cssFloat`
fn camel_case(name: &str) -> String {
    if name == "float" {
        return String::from("cssFloat");
    }
    if !name.contains('-') || name.starts_with("--") {
        return String::from(name);
    }
    let mut out = String::with_capacity(name.len());
    let mut capitalize_next = false;
    for ch in name.chars() {
        if ch == '-' {
            capitalize_next = true;
        } else if capitalize_next {
            out.push(ch.to_ascii_uppercase());
            capitalize_next = false;
        } else {
            out.push(ch);
        }
    }
    out
}

// ═══════════════════════════════════════════════════════════
// Helpers
// ═══════════════════════════════════════════════════════════

/// Extract `__nodeId` from a JsValue element object (public for sibling modules).
pub fn extract_node_id_pub(val: &JsValue) -> i64 {
    extract_node_id(val)
}

/// Extract __nodeId from a JsValue (element object).
pub(super) fn extract_node_id(val: &JsValue) -> i64 {
    if let JsValue::Object(obj) = val {
        if let Some(prop) = obj.borrow().properties.get("__nodeId") {
            return prop.value.to_number() as i64;
        }
    }
    -9999
}

pub(super) fn fragment_children(value: &JsValue) -> Option<Vec<JsValue>> {
    if value.get_property("nodeType").to_number() as i32 != 11 {
        return None;
    }
    match value.get_property("childNodes") {
        JsValue::Array(arr) => Some(arr.borrow().values_vec()),
        _ => Some(Vec::new()),
    }
}

fn parse_dimension_attr(vm: &mut Vm, node_id: i64, name: &str) -> Option<u32> {
    match read_attribute(vm, node_id, name) {
        JsValue::String(s) => parse_dimension_str(&s),
        JsValue::Number(n) if n > 0.0 => Some(n as u32),
        _ => None,
    }
}

fn parse_dimension_str(s: &str) -> Option<u32> {
    let trimmed = s.trim().trim_end_matches("px").trim();
    trimmed.parse::<u32>().ok().filter(|v| *v > 0)
}

fn estimate_box_size(
    vm: &mut Vm,
    node_id: i64,
    tag_name: &str,
    class_name: &str,
    child_count: usize,
    type_val: &str,
) -> (u32, u32) {
    if let Some([_, _, w, h]) = committed_rect(vm, node_id) {
        return (w as u32, h as u32);
    }
    let width = parse_dimension_attr(vm, node_id, "width").unwrap_or_else(|| {
        if matches!(tag_name, "IMG" | "SVG" | "CANVAS") {
            64
        } else if tag_name == "INPUT" && matches!(type_val, "checkbox" | "radio") {
            16
        } else if child_count > 0 {
            (child_count as u32).saturating_mul(120).clamp(24, 640)
        } else {
            let text_len = read_text_content(vm, node_id).chars().count() as u32;
            (text_len.saturating_mul(8) + 16).clamp(8, 480)
        }
    });
    let height = parse_dimension_attr(vm, node_id, "height").unwrap_or_else(|| {
        if matches!(tag_name, "IMG" | "SVG" | "CANVAS") {
            32
        } else if tag_name == "INPUT" && matches!(type_val, "checkbox" | "radio") {
            16
        } else if class_name.contains("hidden") {
            0
        } else if child_count > 0 {
            (child_count as u32).saturating_mul(18).clamp(18, 320)
        } else {
            18
        }
    });
    (width.max(1), height.max(1))
}

// ═══════════════════════════════════════════════════════════
// Canvas 2D API
// ═══════════════════════════════════════════════════════════

/// `canvas.getContext('2d')` — returns a CanvasRenderingContext2D object.
fn el_get_context(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let context_type = args.first().map(|v| v.to_js_string()).unwrap_or_default();
    if context_type != "2d" {
        return JsValue::Null; // Only 2D context supported
    }
    let canvas = vm.current_this.clone();
    let cached=canvas.get_property("__context2d");
    if cached.is_object() { return cached; }
    let ctx=make_canvas_2d_context(canvas.clone());
    canvas.set_hidden_property("__context2d".into(),ctx.clone());
    ctx
}

/// Create a CanvasRenderingContext2D object with all W3C Canvas 2D API methods.
fn make_canvas_2d_context(canvas: JsValue) -> JsValue {
    let ctx = JsValue::new_object();

    // Back-reference to the canvas element
    ctx.set_property(String::from("canvas"), canvas);

    // ── State ──
    ctx.set_property(
        String::from("fillStyle"),
        JsValue::String(String::from("#000000").into()),
    );
    ctx.set_property(
        String::from("strokeStyle"),
        JsValue::String(String::from("#000000").into()),
    );
    ctx.set_property(String::from("lineWidth"), JsValue::Number(1.0));
    ctx.set_property(
        String::from("lineCap"),
        JsValue::String(String::from("butt").into()),
    );
    ctx.set_property(
        String::from("lineJoin"),
        JsValue::String(String::from("miter").into()),
    );
    ctx.set_property(String::from("miterLimit"), JsValue::Number(10.0));
    ctx.set_property(String::from("lineDashOffset"), JsValue::Number(0.0));
    ctx.set_property(
        String::from("font"),
        JsValue::String(String::from("10px sans-serif").into()),
    );
    ctx.set_property(
        String::from("textAlign"),
        JsValue::String(String::from("start").into()),
    );
    ctx.set_property(
        String::from("textBaseline"),
        JsValue::String(String::from("alphabetic").into()),
    );
    ctx.set_property(
        String::from("direction"),
        JsValue::String(String::from("ltr").into()),
    );
    ctx.set_property(String::from("globalAlpha"), JsValue::Number(1.0));
    ctx.set_property(
        String::from("globalCompositeOperation"),
        JsValue::String(String::from("source-over").into()),
    );
    ctx.set_property(String::from("imageSmoothingEnabled"), JsValue::Bool(true));
    ctx.set_property(String::from("shadowBlur"), JsValue::Number(0.0));
    ctx.set_property(
        String::from("shadowColor"),
        JsValue::String(String::from("rgba(0,0,0,0)").into()),
    );
    ctx.set_property(String::from("shadowOffsetX"), JsValue::Number(0.0));
    ctx.set_property(String::from("shadowOffsetY"), JsValue::Number(0.0));
    ctx.set_property(
        String::from("filter"),
        JsValue::String(String::from("none").into()),
    );

    super::canvas::install(&ctx);
    ctx.set_property("measureText".into(),native_fn("measureText",ctx_measure_text));

    // Gradients & Patterns
    ctx.set_property(
        String::from("createLinearGradient"),
        native_fn("createLinearGradient", super::canvas::create_gradient),
    );
    ctx.set_property(
        String::from("createRadialGradient"),
        native_fn("createRadialGradient", super::canvas::create_gradient),
    );
    ctx.set_property(
        String::from("createConicGradient"),
        native_fn("createConicGradient", super::canvas::create_gradient),
    );
    ctx.set_property(
        String::from("createPattern"),
        native_fn("createPattern", super::canvas::create_pattern),
    );

    ctx
}

fn ctx_measure_text(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let text = args.first().map(|v| v.to_js_string()).unwrap_or_default();
    let (width, height) = super::canvas::measure_text(&_vm.current_this, &text);
    let metrics = JsValue::new_object();
    metrics.set_property(String::from("width"), JsValue::Number(width));
    metrics.set_property(String::from("actualBoundingBoxLeft"), JsValue::Number(0.0));
    metrics.set_property(
        String::from("actualBoundingBoxRight"),
        JsValue::Number(width),
    );
    metrics.set_property(
        String::from("actualBoundingBoxAscent"),
        JsValue::Number(height*0.8),
    );
    metrics.set_property(
        String::from("actualBoundingBoxDescent"),
        JsValue::Number(height*0.2),
    );
    metrics.set_property(String::from("fontBoundingBoxAscent"), JsValue::Number(height*0.8));
    metrics.set_property(String::from("fontBoundingBoxDescent"), JsValue::Number(height*0.2));
    metrics.set_property(String::from("emHeightAscent"), JsValue::Number(height*0.8));
    metrics.set_property(String::from("emHeightDescent"), JsValue::Number(height*0.2));
    metrics
}

#[cfg(all(test, feature = "host"))]
mod input_attribute_tests {
    use crate::{html, js::JsRuntime};

    #[test]
    fn placeholder_reads_pending_writes_and_removal() {
        let mut dom = html::parse(r#"<input placeholder="Old"><textarea></textarea>"#);
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            const input = document.querySelector("input");
            const r = [input.placeholder];
            input.placeholder = "Search";
            r.push(input.getAttribute("placeholder"));
            input.setAttribute("placeholder", "Type");
            r.push(input.placeholder);
            input.removeAttribute("placeholder");
            r.push(input.placeholder.length);
            document.querySelector("textarea").placeholder = "Notes";
            window.values = r.join("/");
        "#)]);
        runtime.apply_mutations(&mut dom);
        assert_eq!(runtime.eval_with_dom(
            "window.values + '/' + document.querySelector('textarea').getAttribute('placeholder')",
            &dom,
        ).to_js_string(), "Old/Search/Type/0/Notes");
    }

    #[test]
    fn search_input_direction_reflects_only_known_local_values() {
        let mut dom = html::parse(
            r#"<html dir="rtl"><body><input id="q" type="search"><textarea dir="Auto"></textarea>"#,
        );
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            const q = document.getElementById("q");
            const r = [q.dir.length, document.querySelector("textarea").dir];
            q.dir = "RTL";
            r.push(q.dir, q.getAttribute("dir"));
            q.setAttribute("DIR", "other");
            r.push(q.dir, q.getAttribute("dir"));
            q.setAttribute("dir", " LTR ");
            r.push(q.dir);
            q.removeAttribute("dir");
            r.push(q.dir, q.hasAttribute("dir"));
            window.values = r.join("/");
        "#)]);
        runtime.apply_mutations(&mut dom);
        assert_eq!(
            runtime.eval_with_dom("window.values", &dom).to_js_string(),
            "0/auto/rtl/RTL//other///false"
        );
    }
}

#[cfg(all(test, feature = "host"))]
mod external_script_tests;

#[cfg(all(test, feature = "host"))]
#[test]
fn svg_namespace_attributes_survive_layout() {
    let mut page = crate::WebView::new(200, 150);
    page.set_html_no_js("<body></body>");
    page.execute_js(&[String::from(r#"
        const link = "http://www.w3.org/1999/xlink";
        const a = document.createElementNS("http://www.w3.org/2000/svg","use");
        a.setAttribute("id","a");
        a.setAttributeNS(null, "href", '#local');
        document.body.appendChild(a);
        a.setAttributeNS(link,"xlink:href",'#icon');
        console.log("before", a.getAttributeNS(link,"href"), a.getAttributeNS(null,"href"));
    "#)]);
    page.relayout();
    page.execute_js(&[String::from(r#"
        var b = document.getElementById("a"), xl = "http://www.w3.org/1999/xlink";
        console.log("after", b.hasAttributeNS(xl,"href"), b.getAttributeNS(xl,"href"));
        b.removeAttributeNS(xl,"href");
        console.log("removed", b.hasAttributeNS(xl,"href"), b.getAttributeNS(null,"href"));
    "#)]);
    let out = page.js_console().join(" ");
    assert!(out.contains("before #icon #local") && out.contains("after true #icon") &&
        out.contains("removed false #local"), "{out}");
}
